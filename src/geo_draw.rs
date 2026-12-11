//! Drawing and editing on the GeoJSON map with the mouse and keys: the tools (select, point, line, polygon,
//! rectangle, circle, hole, ruler), selection (click, shift-click, box), handles on the selected features to drag a
//! vertex, add one at a segment's middle or delete one, moving by drag, snapping to other vertices, and the keys.
//! Nothing is changed here: what the user did comes out as `Action`s (see `geo_actions`), which the host puts into
//! the text. The overlay is painted over the map by `paint`.

use crate::geo_actions::Action;
use crate::geo_calc as calc;
use crate::geo_math as gm;
use crate::geo_scene::{Part, Scene, VertexHit, pick_vertex};
use crate::geo_view::Frame;
use crate::geojson::{Geo, Pos};
use crate::i18n::tr;
use eframe::egui::{self, Color32, Key, Modifiers, Pos2, Rect, Shape, Stroke, Ui, vec2};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tool {
    #[default]
    Select,
    Point,
    Line,
    Polygon,
    Rectangle,
    Circle,
    Hole,
    Ruler,
    /// Draw a line across polygons to cut them in two along it.
    Split,
}

impl Tool {
    pub fn label(self) -> String {
        match self {
            Tool::Select => tr("Select"),
            Tool::Point => tr("Point"),
            Tool::Line => tr("Line"),
            Tool::Polygon => tr("Polygon"),
            Tool::Rectangle => tr("Rectangle"),
            Tool::Circle => tr("Circle"),
            Tool::Hole => tr("Hole"),
            Tool::Ruler => tr("Ruler"),
            Tool::Split => tr("Split"),
        }
        .to_string()
    }
}

/// A vertex picked out: feature, shape, ring, index.
pub type Vertex = (usize, usize, usize, usize);

#[derive(Clone, Debug)]
enum Drag {
    Vertex(VertexHit),
    /// A new vertex pulled out of a segment: feature, shape, ring, after which position.
    Middle(usize, usize, usize, usize),
    /// The selection, from this place in the world square.
    Move(gm::P),
    Box(Pos2),
    Shape(Pos),
    /// The selection turned about the middle of its box: the middle in the world square, and where the pointer's
    /// angle from it was when the handle was taken.
    Rotate { centre: gm::P, start: f64 },
}

pub struct Draw {
    pub tool: Tool,
    pub selection: BTreeSet<usize>,
    pub vertex: Option<Vertex>,
    pub draft: Vec<Pos>,
    pub ruler: Vec<Pos>,
    pub snap: bool,
    /// Features can't be moved by dragging or the arrow keys; their vertices can still be dragged, and new ones pulled
    /// out of the middle of a side.
    pub lock: bool,
    pub sides: usize,
    pub keep_circle: bool,
    drag: Option<Drag>,
    drag_at: Option<Pos>,
    box_end: Option<Pos2>,
    /// Where the pointer is on the screen (what the handle being turned follows).
    pointer: Option<Pos2>,
    /// While Shift is down over a selected line: the end it would grow from and where it would go, on the screen.
    extend_hint: Option<(Pos2, Pos2)>,
    /// A vertex whose altitude was asked for in its menu; the window opens a box for it.
    pub ask_altitude: Option<VertexHit>,
    /// Where the pointer was when the right button went down (what a context menu is about).
    menu_vertex: Option<VertexHit>,
    pub snapped: bool,
}

impl Default for Draw {
    fn default() -> Self {
        Draw { tool: Tool::Select, selection: BTreeSet::new(), vertex: None, draft: Vec::new(), ruler: Vec::new(), snap: true, lock: false, sides: 64, keep_circle: false, drag: None, drag_at: None, box_end: None, pointer: None, extend_hint: None, ask_altitude: None, menu_vertex: None, snapped: false }
    }
}

/// What came of the frame.
#[derive(Default)]
pub struct Result {
    pub actions: Vec<Action>,
    /// The mouse is busy with an edit, so the map isn't to pan.
    pub captured: bool,
    /// A message for the status line.
    pub note: Option<String>,
    /// Text pasted with Ctrl+V while the map had the keys.
    pub pasted: Option<String>,
}

const HANDLE_LIMIT: usize = 4000;
const SNAP_PX: f32 = 10.0;

fn lon_lat(frame: &Frame, p: gm::P) -> Pos {
    frame.proj.lon_lat(p)
}

/// The turning handle of the selection: the middle of its box and the handle above it, on the screen. None if nothing
/// with any size is selected, or the features can't be moved.
fn rotate_handle(frame: &Frame, geo: &Geo, draw: &Draw) -> Option<(Pos2, Pos2, gm::P)> {
    if draw.lock || draw.selection.is_empty() {
        return None;
    }
    let mut b: Option<[f64; 4]> = None;
    for i in &draw.selection {
        let fb = geo.features.get(*i)?.bbox?;
        b = Some(b.map_or(fb, |o| [o[0].min(fb[0]), o[1].min(fb[1]), o[2].max(fb[2]), o[3].max(fb[3])]));
    }
    let b = b?;
    if b[2] - b[0] <= 0.0 && b[3] - b[1] <= 0.0 {
        return None;
    }
    // The turn is about the middle of the box of positions, as the Rotate operation turns it.
    let centre_world = frame.proj.world((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let centre = frame.to_screen(centre_world);
    // Above the top of the box on the screen, however the map is laid out.
    let mut top = f32::INFINITY;
    for i in &draw.selection {
        let f = geo.features.get(*i)?;
        let fb = f.bbox?;
        for (lon, lat) in [(fb[0], fb[3]), (fb[2], fb[3]), ((fb[0] + fb[2]) / 2.0, fb[3]), (fb[0], fb[1]), (fb[2], fb[1])] {
            top = top.min(frame.lon_lat_to_screen(lon, lat).y);
        }
    }
    // Kept on the map: a box up against the top still gets a handle to take hold of.
    let handle = Pos2::new(centre.x, (top.min(centre.y - 10.0) - 28.0).max(frame.rect.top() + 12.0));
    Some((centre, handle, centre_world))
}

/// How far round the pointer is from a place on the screen, clockwise from east, in radians.
fn angle_from(centre: Pos2, p: Pos2) -> f64 {
    f64::from(p.y - centre.y).atan2(f64::from(p.x - centre.x))
}

/// The turn a drag of the handle makes, in degrees clockwise on the screen: with Shift, whole steps of 15.
pub fn turn_degrees(start: f64, now: f64, snap: bool) -> f64 {
    let mut deg = (now - start).to_degrees();
    while deg > 180.0 {
        deg -= 360.0;
    }
    while deg <= -180.0 {
        deg += 360.0;
    }
    if snap { (deg / 15.0).round() * 15.0 } else { deg }
}

/// Counterclockwise, as an outer ring is in GeoJSON.
pub fn counterclockwise(mut ring: Vec<Pos>) -> Vec<Pos> {
    let area: f64 = ring.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum();
    if area < 0.0 {
        ring.reverse();
    }
    ring
}

fn closed(mut pts: Vec<Pos>) -> Vec<Pos> {
    if pts.first() != pts.last() {
        pts.push(pts[0]);
    }
    pts
}

impl Draw {
    pub fn select_only(&mut self, i: usize) {
        self.selection.clear();
        self.selection.insert(i);
        self.vertex = None;
    }

    fn handle_count(&self, geo: &Geo) -> usize {
        self.selection.iter().filter_map(|i| geo.features.get(*i)).map(|f| f.shapes.iter().map(shape_len).sum::<usize>()).sum()
    }

    fn stop(&mut self) {
        self.draft.clear();
        self.drag = None;
        self.tool = Tool::Select;
    }

    /// What finishing the drawn line or polygon makes.
    fn finish(&mut self, geo: &Geo, out: &mut Result) {
        let mut pts = std::mem::take(&mut self.draft);
        pts.dedup();
        match self.tool {
            Tool::Split if pts.len() >= 2 => {
                // The polygons selected, or any the line's box touches when nothing is.
                let mut hit: Vec<usize> = self.selection.iter().copied().collect();
                if hit.is_empty() {
                    let b = pts.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
                    hit = geo.features.iter().enumerate().filter(|(_, f)| f.bbox.is_some_and(|fb| fb[2] >= b[0] && fb[0] <= b[2] && fb[3] >= b[1] && fb[1] <= b[3])).map(|(i, _)| i).collect();
                }
                out.actions.push(Action::Op(crate::geo_actions::Op::SplitPolygon(pts), hit));
            }
            Tool::Line if pts.len() >= 2 => out.actions.push(Action::Add(vec![(crate::geo_ops::Geom::Line(pts), Vec::new())])),
            Tool::Polygon if pts.len() >= 3 => out.actions.push(Action::Add(vec![(crate::geo_ops::Geom::Polygon(vec![counterclockwise(closed(pts))]), Vec::new())])),
            Tool::Hole if pts.len() >= 3 => {
                let ring = closed(pts);
                let found = self.selection.iter().find_map(|i| {
                    let f = geo.features.get(*i)?;
                    f.shapes.iter().enumerate().find_map(|(s, shape)| match shape {
                        crate::geojson::Shape::Polygon(rings) if gm::inside_polygon(ring[0], &rings[..1]) => Some((*i, s)),
                        _ => None,
                    })
                });
                match found {
                    Some((feature, shape)) => out.actions.push(Action::AddHole { feature, shape, ring }),
                    None => out.note = Some(tr("Select the polygon first, and start the hole inside it.").to_string()),
                }
            }
            _ => out.note = Some(tr("Not enough points; the drawing was dropped.").to_string()),
        }
    }
}

fn shape_len(s: &crate::geojson::Shape) -> usize {
    match s {
        crate::geojson::Shape::Point(_) => 1,
        crate::geojson::Shape::Line(l) => l.len(),
        crate::geojson::Shape::Polygon(r) => r.iter().map(Vec::len).sum(),
    }
}

/// The places of a shape as rings of positions, with whether the last position closes the ring.
fn rings_of(s: &crate::geojson::Shape) -> Vec<(&[Pos], bool)> {
    match s {
        crate::geojson::Shape::Point(_) => Vec::new(),
        crate::geojson::Shape::Line(l) => vec![(&l[..], false)],
        crate::geojson::Shape::Polygon(r) => r.iter().map(|r| (&r[..], true)).collect(),
    }
}

/// A middle of a segment under the pointer: feature, shape, ring, after which position, and where it is.
fn pick_middle(geo: &Geo, draw: &Draw, frame: &Frame, pointer: Pos2) -> Option<(usize, usize, usize, usize, Pos)> {
    let mut best: Option<(f32, (usize, usize, usize, usize, Pos))> = None;
    for i in &draw.selection {
        let Some(f) = geo.features.get(*i) else { continue };
        for (s, shape) in f.shapes.iter().enumerate() {
            for (r, (ring, _)) in rings_of(shape).into_iter().enumerate() {
                for k in 0..ring.len().saturating_sub(1) {
                    let (a, b) = (frame.lon_lat_to_screen(ring[k][0], ring[k][1]), frame.lon_lat_to_screen(ring[k + 1][0], ring[k + 1][1]));
                    if (a - b).length() < 14.0 {
                        continue;
                    }
                    let mid = a + (b - a) * 0.5;
                    let d = (mid - pointer).length();
                    if d <= 7.0 && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                        let w = frame.proj.world(ring[k][0], ring[k][1]);
                        let v = frame.proj.world(ring[k + 1][0], ring[k + 1][1]);
                        best = Some((d, (*i, s, r, k, lon_lat(frame, [(w[0] + v[0]) / 2.0, (w[1] + v[1]) / 2.0]))));
                    }
                }
            }
        }
    }
    best.map(|(_, b)| b)
}

/// The end of the selected line a Shift-click carries on from, if one line alone is selected and the pointer isn't on
/// some other feature: the feature, its shape, and whether it's the shape's start. The end nearer the pointer.
fn extension_end(geo: &Geo, draw: &Draw, frame: &Frame, pointer: Pos2, hovered: Option<usize>) -> Option<(usize, usize, bool)> {
    let mut only = draw.selection.iter();
    let (&feature, None) = (only.next()?, only.next()) else { return None };
    if hovered.is_some_and(|h| h != feature) {
        return None;
    }
    let mut best: Option<(f32, (usize, usize, bool))> = None;
    for (shape, s) in geo.features.get(feature)?.shapes.iter().enumerate() {
        let crate::geojson::Shape::Line(l) = s else { continue };
        let (first, last) = (l.first()?, l.last()?);
        for (p, at_start) in [(first, true), (last, false)] {
            let d = (frame.lon_lat_to_screen(p[0], p[1]) - pointer).length();
            if best.as_ref().is_none_or(|(b, _)| d < *b) {
                best = Some((d, (feature, shape, at_start)));
            }
        }
    }
    best.map(|(_, b)| b)
}

/// The screen place of the end `extension_end` chose.
fn end_on_screen(geo: &Geo, frame: &Frame, (feature, shape, at_start): (usize, usize, bool)) -> Option<Pos2> {
    let crate::geojson::Shape::Line(l) = geo.features.get(feature)?.shapes.get(shape)? else { return None };
    let p = if at_start { l.first()? } else { l.last()? };
    Some(frame.lon_lat_to_screen(p[0], p[1]))
}

/// Handles the mouse and keys for one frame. `hovered` is the feature under the pointer.
pub fn interact(ui: &Ui, response: &egui::Response, frame: Frame, geo: &Geo, scene: &mut Scene, draw: &mut Draw, hovered: Option<usize>) -> Result {
    calc::set_radius(frame.proj.body_radius());
    let mut out = Result::default();
    let mods = ui.input(|i| i.modifiers);
    let per_pixel = 1.0 / frame.scale;
    let pointer = response.hover_pos().or_else(|| response.interact_pointer_pos());
    // Where the pointer is, snapped to a vertex if that's on and Shift isn't down.
    draw.snapped = false;
    let mut cursor: Option<Pos> = pointer.map(|p| frame.screen_to_lon_lat(p));
    if let Some(p) = pointer
        && draw.snap
        && !mods.shift
        && draw.tool != Tool::Select
        && let Some(hit) = pick_vertex(&scene.full, frame.to_world(p), per_pixel, f64::from(SNAP_PX))
    {
        cursor = Some(lon_lat(&frame, hit.at));
        draw.snapped = true;
    }
    // Moving a vertex snaps as well, to the others.
    if let (Some(Drag::Vertex(own)), Some(p)) = (&draw.drag, pointer)
        && draw.snap
        && !mods.shift
        && let Some(hit) = pick_vertex(&scene.full, frame.to_world(p), per_pixel, f64::from(SNAP_PX))
        && !(hit.feature == own.feature && hit.shape == own.shape && hit.ring == own.ring && hit.index == own.index)
    {
        cursor = Some(lon_lat(&frame, hit.at));
        draw.snapped = true;
    }
    draw.drag_at = cursor;
    draw.pointer = pointer;
    draw.extend_hint = None;
    // Carrying a line on moves nothing that is there, so Lock doesn't stop it (as it doesn't stop a new vertex pulled from a side).
    if mods.shift
        && draw.tool == Tool::Select
        && draw.drag.is_none()
        && let Some(p) = pointer
        && let Some(end) = extension_end(geo, draw, &frame, p, hovered)
    {
        draw.extend_hint = end_on_screen(geo, &frame, end).map(|from| (from, p));
    }

    let handles = draw.handle_count(geo) <= HANDLE_LIMIT;
    let tool = draw.tool;

    // ----- Starting a drag -----
    // A drag is noticed after the pointer has moved a little: what was under it is where it went down.
    let origin = ui.input(|i| i.pointer.press_origin());
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(p) = origin.or(pointer)
    {
        let world = frame.to_world(p);
        let under_origin = crate::geo_scene::pick(&scene.full, world, per_pixel, 6.0).or(hovered);
        match tool {
            Tool::Select if handles => {
                let near = pick_vertex(&scene.full, world, per_pixel, 7.0).filter(|h| draw.selection.contains(&h.feature));
                let turning = rotate_handle(&frame, geo, draw).filter(|(_, handle, _)| (*handle - p).length() <= 9.0);
                if let Some((centre, _, centre_world)) = turning {
                    draw.drag = Some(Drag::Rotate { centre: centre_world, start: angle_from(centre, p) });
                } else if let Some(h) = near {
                    draw.vertex = Some((h.feature, h.shape, h.ring, h.index));
                    draw.drag = Some(Drag::Vertex(h));
                } else if let Some((f, s, r, k, _)) = pick_middle(geo, draw, &frame, p) {
                    draw.drag = Some(Drag::Middle(f, s, r, k));
                } else if !draw.lock && under_origin.is_some_and(|h| draw.selection.contains(&h)) {
                    draw.drag = Some(Drag::Move(world));
                } else if mods.shift {
                    draw.drag = Some(Drag::Box(p));
                }
            }
            Tool::Select => {
                let turning = rotate_handle(&frame, geo, draw).filter(|(_, handle, _)| (*handle - p).length() <= 9.0);
                if let Some((centre, _, centre_world)) = turning {
                    draw.drag = Some(Drag::Rotate { centre: centre_world, start: angle_from(centre, p) });
                } else if !draw.lock && under_origin.is_some_and(|h| draw.selection.contains(&h)) {
                    draw.drag = Some(Drag::Move(world));
                } else if mods.shift {
                    draw.drag = Some(Drag::Box(p));
                }
            }
            Tool::Rectangle | Tool::Circle => draw.drag = Some(Drag::Shape(frame.screen_to_lon_lat(p))),
            _ => {}
        }
    }
    out.captured = draw.drag.is_some();
    if matches!(draw.drag, Some(Drag::Box(_))) {
        draw.box_end = pointer;
    }

    // ----- Ending it -----
    if response.drag_stopped()
        && let Some(drag) = draw.drag.take()
    {
        let end_world = pointer.map(|p| frame.to_world(p));
        match drag {
            Drag::Vertex(h) => {
                if let Some(to) = draw.drag_at {
                    out.actions.push(Action::MoveVertex { feature: h.feature, shape: h.shape, ring: h.ring, index: h.index, to });
                }
            }
            Drag::Middle(feature, shape, ring, after) => {
                if let Some(at) = draw.drag_at {
                    out.actions.push(Action::InsertVertex { feature, shape, ring, after, at });
                    draw.vertex = Some((feature, shape, ring, after + 1));
                }
            }
            Drag::Rotate { centre, start } => {
                if let Some(p) = pointer {
                    let degrees = turn_degrees(start, angle_from(frame.to_screen(centre), p), mods.shift);
                    if degrees.abs() >= 0.5 {
                        out.actions.push(Action::Op(crate::geo_actions::Op::Rotate(degrees), draw.selection.iter().copied().collect()));
                    }
                }
            }
            Drag::Move(start) => {
                if let Some(end) = end_world {
                    let by = [end[0] - start[0], end[1] - start[1]];
                    if by[0].abs() + by[1].abs() > per_pixel * 2.0 {
                        out.actions.push(Action::Move { features: draw.selection.iter().copied().collect(), by });
                    }
                }
            }
            Drag::Box(from) => {
                if let Some(to) = pointer {
                    let rect = Rect::from_two_pos(from, to);
                    let (a, b) = (frame.to_world(rect.min), frame.to_world(rect.max));
                    for (i, items) in scene.full.features.iter().enumerate() {
                        if items.iter().any(|it| it.bounds[2] >= a[0] && it.bounds[0] <= b[0] && it.bounds[3] >= a[1] && it.bounds[1] <= b[1]) {
                            draw.selection.insert(i);
                        }
                    }
                    draw.vertex = None;
                }
            }
            Drag::Shape(from) => {
                if let Some(to) = draw.drag_at {
                    let item = if tool == Tool::Rectangle {
                        (crate::geo_ops::Geom::Polygon(vec![calc::rectangle_ring(from, to)]), Vec::new())
                    } else {
                        let radius = calc::distance_m(from, to);
                        let ring = counterclockwise(calc::circle_ring(from, radius, draw.sides));
                        let props = if draw.keep_circle {
                            vec![("radius".to_string(), crate::geo_edit::fmt_num(radius, 2)), ("center".to_string(), format!("[{}, {}]", crate::geo_edit::fmt_num(from[0], 6), crate::geo_edit::fmt_num(from[1], 6)))]
                        } else {
                            Vec::new()
                        };
                        (crate::geo_ops::Geom::Polygon(vec![ring]), props)
                    };
                    let flat = matches!(&item.0, crate::geo_ops::Geom::Polygon(r) if r[0].iter().all(|p| *p == r[0][0]) || calc::ring_area_m2(&r[0]) < 0.01);
                    if !flat {
                        out.actions.push(Action::Add(vec![item]));
                    }
                }
            }
        }
        draw.box_end = None;
    }

    // ----- Clicks -----
    if response.clicked_by(egui::PointerButton::Primary)
        && let Some(p) = pointer
    {
        let click = cursor.unwrap_or_else(|| frame.screen_to_lon_lat(p));
        match tool {
            Tool::Select => {
                let near = if handles { pick_vertex(&scene.full, frame.to_world(p), per_pixel, 7.0).filter(|h| draw.selection.contains(&h.feature)) } else { None };
                if mods.shift
                    && let Some((feature, shape, at_start)) = extension_end(geo, draw, &frame, p, hovered)
                {
                    // Shift and a click carry the selected line on from its end.
                    out.actions.push(Action::ExtendLine { feature, shape, at_start, to: frame.screen_to_lon_lat(p) });
                } else if let Some(h) = near {
                    if mods.alt {
                        out.actions.push(Action::DeleteVertex { feature: h.feature, shape: h.shape, ring: h.ring, index: h.index });
                    } else {
                        draw.vertex = Some((h.feature, h.shape, h.ring, h.index));
                    }
                } else if let Some((feature, shape, ring, after, at)) = if handles { pick_middle(geo, draw, &frame, p) } else { None } {
                    out.actions.push(Action::InsertVertex { feature, shape, ring, after, at });
                } else {
                    draw.vertex = None;
                    match hovered {
                        Some(i) if mods.shift => {
                            if !draw.selection.remove(&i) {
                                draw.selection.insert(i);
                            }
                        }
                        Some(i) => draw.select_only(i),
                        None if !mods.shift => draw.selection.clear(),
                        None => {}
                    }
                }
            }
            Tool::Point => out.actions.push(Action::Add(vec![(crate::geo_ops::Geom::Point(click), Vec::new())])),
            Tool::Line | Tool::Polygon | Tool::Hole | Tool::Split => {
                let finishing = response.double_clicked() || {
                    let near = |q: Pos| (frame.lon_lat_to_screen(q[0], q[1]) - p).length() < 8.0;
                    draw.draft.last().is_some_and(|l| near(*l)) || (!matches!(tool, Tool::Line | Tool::Split) && draw.draft.len() >= 3 && near(draw.draft[0]))
                };
                if finishing {
                    draw.finish(geo, &mut out);
                } else {
                    draw.draft.push(click);
                }
            }
            Tool::Ruler => {
                if response.double_clicked() {
                    // The second click of a double click only ends it.
                } else {
                    draw.ruler.push(click);
                }
            }
            Tool::Rectangle | Tool::Circle => {}
        }
    }
    if response.secondary_clicked() {
        draw.menu_vertex = pointer.and_then(|p| pick_vertex(&scene.full, frame.to_world(p), per_pixel, 8.0));
        if tool == Tool::Ruler {
            draw.ruler.clear();
        }
    }

    // ----- Ctrl+V: GeoJSON, WKT or coordinates pasted on the map itself -----
    // Only when no other box has the keys, so the editor beside the map isn't pasted into as well.
    let nobody_else = ui.ctx().memory(|m| m.focused().is_none_or(|f| f == response.id));
    if (response.hovered() || response.has_focus()) && nobody_else {
        let text = ui.input_mut(|i| {
            let at = i.events.iter().position(|e| matches!(e, egui::Event::Paste(_)))?;
            match i.events.remove(at) {
                egui::Event::Paste(t) => Some(t),
                _ => None,
            }
        });
        if text.is_some() {
            out.pasted = text;
        }
    }

    // ----- Keys: only with the pointer over the map and no text box wanting them -----
    if (response.hovered() || response.has_focus()) && !ui.ctx().egui_wants_keyboard_input() {
        let pressed = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        for (k, t) in [(Key::Num1, Tool::Point), (Key::Num2, Tool::Line), (Key::Num3, Tool::Polygon), (Key::Num4, Tool::Rectangle), (Key::Num5, Tool::Circle)] {
            if pressed(Modifiers::NONE, k) {
                draw.draft.clear();
                draw.tool = t;
            }
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            if !draw.draft.is_empty() || draw.drag.is_some() {
                draw.draft.clear();
                draw.drag = None;
            } else if draw.tool != Tool::Select {
                draw.stop();
            } else {
                draw.selection.clear();
                draw.vertex = None;
            }
        }
        if pressed(Modifiers::NONE, Key::Enter) && !draw.draft.is_empty() {
            draw.finish(geo, &mut out);
        }
        if pressed(Modifiers::NONE, Key::Backspace) && !draw.draft.is_empty() {
            draw.draft.pop();
        } else if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
            if let Some((feature, shape, ring, index)) = draw.vertex.take() {
                out.actions.push(Action::DeleteVertex { feature, shape, ring, index });
            } else if !draw.selection.is_empty() {
                out.actions.push(Action::Delete(draw.selection.iter().copied().collect()));
            }
        }
        if pressed(Modifiers::COMMAND, Key::D) && !draw.selection.is_empty() {
            out.actions.push(Action::Duplicate(draw.selection.iter().copied().collect()));
        }
        if pressed(Modifiers::COMMAND, Key::A) {
            draw.selection = (0..geo.features.len()).collect();
            draw.vertex = None;
        }
        if !draw.selection.is_empty() && !draw.lock {
            for (key, dx, dy) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)] {
                for (m, px) in [(Modifiers::NONE, 1.0), (Modifiers::COMMAND, 10.0), (Modifiers::SHIFT, 1.0)] {
                    if pressed(m, key) {
                        out.actions.push(Action::Move { features: draw.selection.iter().copied().collect(), by: [dx * px * per_pixel, dy * px * per_pixel] });
                    }
                }
            }
        }
    }

    // ----- The right-click menu -----
    let menu_vertex = draw.menu_vertex;
    let mut selection_now: Vec<usize> = draw.selection.iter().copied().collect();
    if let Some(i) = hovered
        && !selection_now.contains(&i)
        && response.secondary_clicked()
    {
        draw.select_only(i);
        selection_now = vec![i];
    }
    crate::fit::context_menu(response, |ui| {
        if let Some(h) = menu_vertex.filter(|h| selection_now.contains(&h.feature)) {
            if ui.button(tr("Delete this vertex")).clicked() {
                out.actions.push(Action::DeleteVertex { feature: h.feature, shape: h.shape, ring: h.ring, index: h.index });
                ui.close();
            }
            if ui.button(tr("Split the line here")).clicked() {
                out.actions.push(Action::Op(crate::geo_actions::Op::Split(h.feature, h.shape, h.index), vec![h.feature]));
                ui.close();
            }
            if ui.button(tr("Altitude\u{2026}")).on_hover_text(tr("Give this position a third number, its height in metres, or take it away")).clicked() {
                draw.ask_altitude = Some(h);
                ui.close();
            }
            if h.ring > 0 && ui.button(tr("Remove this hole")).clicked() {
                out.actions.push(Action::RemoveHole { feature: h.feature, shape: h.shape, ring: h.ring });
                ui.close();
            }
        }
        if !selection_now.is_empty() {
            if ui.button(tr("Duplicate")).clicked() {
                out.actions.push(Action::Duplicate(selection_now.clone()));
                ui.close();
            }
            if ui.button(tr("Delete")).clicked() {
                out.actions.push(Action::Delete(selection_now.clone()));
                ui.close();
            }
        } else {
            ui.label(tr("Nothing selected"));
        }
    });
    out.captured |= draw.drag.is_some();
    out
}

const BLUE: Color32 = Color32::from_rgb(0, 150, 255);

/// Paints the selection, its handles, what's being dragged or drawn and the ruler, over the map.
pub fn paint(painter: &egui::Painter, frame: &Frame, geo: &Geo, scene: &Scene, draw: &Draw) {
    calc::set_radius(frame.proj.body_radius());
    let at = |p: Pos| frame.lon_lat_to_screen(p[0], p[1]);
    let line = |pts: Vec<Pos2>, w: f32, c: Color32| painter.add(Shape::line(pts, Stroke::new(w, c)));
    let handles = draw.handle_count(geo) <= HANDLE_LIMIT;
    let drag_to = draw.drag_at;
    // The selected features' outlines.
    for i in &draw.selection {
        let Some(items) = scene.full.features.get(*i) else { continue };
        let shifted = |p: gm::P| -> Pos2 {
            let mut w = p;
            if let (Some(Drag::Rotate { centre, start }), Some(now)) = (&draw.drag, draw.pointer) {
                let turn = turn_degrees(*start, angle_from(frame.to_screen(*centre), now), false).to_radians();
                let (s, co) = turn.sin_cos();
                let (dx, dy) = (p[0] - centre[0], p[1] - centre[1]);
                return frame.to_screen([centre[0] + dx * co - dy * s, centre[1] + dx * s + dy * co]);
            }
            if let Some(Drag::Move(start)) = &draw.drag
                && let Some(now) = frame.rect.contains(painter.clip_rect().center()).then_some(()).and(drag_world(draw, frame))
            {
                w = [p[0] + now[0] - start[0], p[1] + now[1] - start[1]];
            }
            frame.to_screen(w)
        };
        for item in items {
            match &item.part {
                Part::Point(p) => {
                    painter.circle_stroke(shifted(*p), 10.0, Stroke::new(2.5, BLUE));
                }
                Part::Line(l) => {
                    line(l.iter().map(|p| shifted(*p)).collect(), 4.0, BLUE.gamma_multiply(0.6));
                }
                Part::Polygon(rings) => {
                    for r in rings {
                        painter.add(Shape::closed_line(r.iter().map(|p| shifted(*p)).collect(), Stroke::new(3.0, BLUE)));
                    }
                }
            }
        }
    }
    // The handle to turn the selection by, and the line from Shift to the end it would carry on from.
    if handles
        && draw.tool == Tool::Select
        && !matches!(draw.drag, Some(Drag::Move(_) | Drag::Vertex(_) | Drag::Middle(..)))
        && let Some((centre, handle, _)) = rotate_handle(frame, geo, draw)
    {
        let turning = matches!(draw.drag, Some(Drag::Rotate { .. }));
        let at_handle = if let (true, Some(now)) = (turning, draw.pointer) { now } else { handle };
        painter.line_segment([centre, at_handle], Stroke::new(1.0, BLUE.gamma_multiply(0.6)));
        painter.circle(at_handle, 6.0, if turning { Color32::from_rgb(255, 196, 0) } else { Color32::WHITE }, Stroke::new(1.5, BLUE));
        painter.circle_stroke(at_handle, 2.5, Stroke::new(1.0, BLUE));
        if let (true, Some(Drag::Rotate { centre: c, start }), Some(now)) = (turning, &draw.drag, draw.pointer) {
            let degrees = turn_degrees(*start, angle_from(frame.to_screen(*c), now), false);
            painter.text(now + vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, format!("{degrees:.0}\u{B0}"), egui::FontId::proportional(12.0), Color32::from_rgb(255, 196, 0));
        }
    }
    if let Some((from, to)) = draw.extend_hint {
        let colour = Color32::from_rgb(255, 196, 0);
        painter.extend(Shape::dashed_line(&[from, to], Stroke::new(2.0, colour), 6.0, 4.0));
        painter.circle(to, 4.0, Color32::WHITE, Stroke::new(1.5, colour));
    }
    // Handles.
    if handles && !matches!(draw.drag, Some(Drag::Move(_) | Drag::Rotate { .. })) {
        for i in &draw.selection {
            let Some(f) = geo.features.get(*i) else { continue };
            for (s, shape) in f.shapes.iter().enumerate() {
                if let crate::geojson::Shape::Point(_) = shape {
                    continue;
                }
                for (r, (ring, is_ring)) in rings_of(shape).into_iter().enumerate() {
                    let n = if is_ring { ring.len().saturating_sub(1) } else { ring.len() };
                    for (k, p) in ring.iter().take(n).enumerate() {
                        let c = at(*p);
                        if !frame.rect.contains(c) {
                            continue;
                        }
                        let picked = draw.vertex == Some((*i, s, r, k));
                        let sq = Rect::from_center_size(c, vec2(8.0, 8.0));
                        painter.rect(sq, 1.0, if picked { Color32::from_rgb(255, 196, 0) } else { Color32::WHITE }, Stroke::new(1.5, BLUE), egui::StrokeKind::Middle);
                        if k + 1 < ring.len() {
                            let b = at(ring[k + 1]);
                            if (c - b).length() >= 14.0 {
                                painter.circle(c + (b - c) * 0.5, 3.5, BLUE.gamma_multiply(0.35), Stroke::new(1.0, BLUE));
                            }
                        }
                    }
                }
            }
        }
    }
    // A vertex being moved.
    match (&draw.drag, drag_to) {
        (Some(Drag::Vertex(h)), Some(to)) => {
            if let Some(f) = geo.features.get(h.feature)
                && let Some(shape) = f.shapes.get(h.shape)
                && let Some((ring, is_ring)) = rings_of(shape).into_iter().nth(h.ring)
            {
                let n = if is_ring { ring.len() - 1 } else { ring.len() };
                let mut ends = Vec::new();
                if h.index > 0 {
                    ends.push(ring[h.index - 1]);
                } else if is_ring {
                    ends.push(ring[n - 1]);
                }
                if h.index + 1 < n {
                    ends.push(ring[h.index + 1]);
                } else if is_ring {
                    ends.push(ring[0]);
                }
                for e in ends {
                    line(vec![at(e), at(to)], 2.0, Color32::from_rgb(255, 196, 0));
                }
                painter.circle(at(to), 6.0, Color32::from_rgb(255, 196, 0), Stroke::new(1.5, Color32::BLACK));
            }
        }
        (Some(Drag::Middle(f, s, r, k)), Some(to)) => {
            if let Some(shape) = geo.features.get(*f).and_then(|f| f.shapes.get(*s))
                && let Some((ring, _)) = rings_of(shape).into_iter().nth(*r)
            {
                line(vec![at(ring[*k]), at(to), at(ring[k + 1])], 2.0, Color32::from_rgb(255, 196, 0));
            }
        }
        (Some(Drag::Shape(from)), Some(to)) => {
            let ring = if draw.tool == Tool::Rectangle { calc::rectangle_ring(*from, to) } else { calc::circle_ring(*from, calc::distance_m(*from, to), draw.sides) };
            painter.add(Shape::closed_line(ring.iter().map(|p| at(*p)).collect(), Stroke::new(2.0, Color32::from_rgb(255, 196, 0))));
            if draw.tool == Tool::Circle {
                painter.text(at(to) + vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, calc::length_text(calc::distance_m(*from, to)), egui::FontId::proportional(12.0), Color32::from_rgb(255, 196, 0));
            }
        }
        _ => {}
    }
    if let (Some(Drag::Box(from)), Some(to)) = (&draw.drag, draw.box_end) {
        let r = Rect::from_two_pos(*from, to);
        painter.rect(r, 0.0, BLUE.gamma_multiply(0.12), Stroke::new(1.0, BLUE), egui::StrokeKind::Middle);
    }
    // A line or polygon being drawn.
    if !draw.draft.is_empty() {
        let mut pts: Vec<Pos2> = draw.draft.iter().map(|p| at(*p)).collect();
        if let Some(c) = draw.drag_at {
            pts.push(at(c));
        }
        let colour = Color32::from_rgb(255, 196, 0);
        line(pts.clone(), 2.0, colour);
        if !matches!(draw.tool, Tool::Line | Tool::Split) && draw.draft.len() >= 2 {
            line(vec![*pts.last().unwrap_or(&pts[0]), pts[0]], 1.0, colour.gamma_multiply(0.5));
        }
        for p in draw.draft.iter() {
            painter.circle(at(*p), 4.0, Color32::WHITE, Stroke::new(1.5, colour));
        }
    }
    // The ruler.
    if !draw.ruler.is_empty() {
        let colour = Color32::from_rgb(255, 80, 80);
        let mut pts = draw.ruler.clone();
        if draw.tool == Tool::Ruler
            && let Some(c) = draw.drag_at
        {
            pts.push(c);
        }
        line(pts.iter().map(|p| at(*p)).collect(), 2.0, colour);
        let mut total = 0.0;
        for (k, p) in pts.iter().enumerate() {
            painter.circle(at(*p), 3.5, Color32::WHITE, Stroke::new(1.5, colour));
            if k > 0 {
                let d = calc::distance_m(pts[k - 1], *p);
                total += d;
                let mid = (at(pts[k - 1]) + at(*p).to_vec2()) * 0.5;
                painter.text(mid + vec2(4.0, -4.0), egui::Align2::LEFT_BOTTOM, calc::length_text(d), egui::FontId::proportional(11.5), colour);
            }
        }
        if pts.len() >= 3 {
            painter.add(Shape::closed_line(pts.iter().map(|p| at(*p)).collect(), Stroke::new(1.0, colour.gamma_multiply(0.45))));
        }
        let mut text = crate::i18n::tf!("Length {}", calc::length_text(total));
        if pts.len() >= 3 {
            text.push_str(&crate::i18n::tf!(", area {}, perimeter {}", calc::area_text(calc::ring_area_m2(&pts)), calc::length_text(total + calc::distance_m(pts[pts.len() - 1], pts[0]))));
        }
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.5), colour);
        let pos = frame.rect.left_top() + vec2(10.0, 10.0);
        painter.rect_filled(Rect::from_min_size(pos, galley.size()).expand(4.0), 3.0, Color32::from_black_alpha(190));
        painter.galley(pos, galley, colour);
    }
    // Where it would snap.
    if draw.snapped
        && let Some(c) = draw.drag_at
    {
        painter.circle_stroke(at(c), 9.0, Stroke::new(2.0, Color32::from_rgb(80, 220, 120)));
    }
}

/// The place in the world square the pointer is at, for the selection being dragged.
fn drag_world(draw: &Draw, frame: &Frame) -> Option<gm::P> {
    let c = draw.drag_at?;
    Some(frame.proj.world(c[0], c[1]))
}

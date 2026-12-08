//! The editor's brushes, selections and free transform: picking a brush up (rectangle or polygon, copying or
//! cutting), stamping it in the three modes, the airbrush, the Brush menu's operations, selections that painting
//! stays inside, the system clipboard's side of copy and paste, and the transform handles. The gestures of the tools
//! come in from `press`, `drag` and `release` in the parent module.

use super::*;
use crate::paint::editor::PlacedPicture;
use crate::paint::format::{self, Clash, Kind};
use crate::paint::page::{Layer, Surface};
use crate::paint::brush::{CBrush, Grid, PaintMode, Spacing, next_random, spray};
use crate::paint::select::{Join, Selection};
use crate::paint::transform::{Floating, Handle};

/// What the Brush menu and the keys do to the brush in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushOp {
    Restore,
    Halve,
    Double,
    DoubleWide,
    DoubleHigh,
    FlipX,
    FlipY,
    Rotate90,
    Outline,
    Trim,
    HandleCentre,
    /// 0 top left, 1 top right, 2 bottom left, 3 bottom right.
    HandleCorner(u8),
    /// Choose the handle by clicking on the brush.
    HandlePlace,
    /// Turn the brush's own palette into the picture's.
    Remap,
    /// Everything of the background colour takes the foreground.
    BackgroundToForeground,
    SwapColours,
    /// The background colour is the one that doesn't paint.
    MakeBackgroundSeeThrough,
    /// Copy the brush to the spare, and swap it with the spare.
    ToSpare,
    SwapSpare,
    /// The handles for stretching, turning and skewing.
    Transform,
    /// The brush bent (columns up and down, or rows sideways), by the amount in the Bend box.
    BendColumns,
    BendRows,
    /// Smaller or larger, a pixel or two at a time (`-`, `=`, `_`, `+`).
    Smaller,
    Larger,
}

/// Two lists of cells with their colours, joined so each pixel is once, the last to be put on winning, and grouped by
/// colour in the order each first appears.
fn grouped(cells: Vec<(Pt, Ink)>) -> Paint {
    let mut at: std::collections::HashMap<Pt, usize> = std::collections::HashMap::new();
    let mut last: Vec<(Pt, Ink)> = Vec::new();
    for (p, ink) in cells {
        match at.get(&p) {
            Some(&i) => last[i].1 = ink,
            None => {
                at.insert(p, last.len());
                last.push((p, ink));
            }
        }
    }
    let mut out: Paint = Vec::new();
    for (p, ink) in last {
        match out.iter_mut().find(|(_, i)| *i == ink) {
            Some((points, _)) => points.push(p),
            None => out.push((vec![p], ink)),
        }
    }
    out
}

impl Editor {
    // ---------- Colours as inks ----------

    pub fn fg_ink(&self) -> Ink {
        if let Some(ink) = self.mask_button_ink(Button::Left) {
            return ink;
        }
        if self.page.plane.is_some() {
            return self.ink(Button::Left);
        }
        self.page.resolve(Ink::Index(self.fg)).unwrap_or(Ink::Index(0))
    }

    pub fn bg_ink(&self) -> Ink {
        if let Some(ink) = self.mask_button_ink(Button::Right) {
            return ink;
        }
        if self.page.plane.is_some() {
            return self.ink(Button::Right);
        }
        self.page.resolve(Ink::Index(self.bg)).unwrap_or(Ink::Index(0))
    }

    // ---------- Stamping ----------

    /// The brush stamped at each of these points, in the colours the mode and the button give.
    pub(super) fn stamps(&self, centres: &[Pt], button: Button) -> Paint {
        let ink = self.ink(button);
        match &self.custom {
            None => vec![(raster::stamp_path(&self.brush(), centres, 1), ink)],
            Some(cb) => {
                let ink = self.page.resolve(ink).unwrap_or(ink);
                if let Some(paint) = cb.stamp_many(centres, self.mode, ink) {
                    return paint;
                }
                grouped(centres.iter().flat_map(|&c| cb.stamp(c, self.mode, ink)).collect())
            }
        }
    }

    /// The brush put along a path as the Spacing says (the line, the curve and the unfilled shapes).
    pub(super) fn dab(&self, path: &[Pt], button: Button) -> Paint {
        let centres = self.spacing.centres(path);
        if let Spacing::Airbrush(n) = self.spacing {
            let mut state = path.first().map_or(1, |p| (p.0 as u64) << 32 ^ p.1 as u64 ^ 0x5DEECE66D);
            let sprayed: Vec<Pt> = centres.iter().flat_map(|&c| spray(c, self.nozzle, n, &mut state)).collect();
            return self.stamps(&sprayed, button);
        }
        self.stamps(&centres, button)
    }

    /// Whether painting may change this pixel: all of them but where a selection leaves it out.
    pub fn inside(&self, p: Pt) -> bool {
        self.selection.as_ref().is_none_or(|s| s.contains(p.0, p.1))
    }

    pub(super) fn confined(&self, points: &[Pt]) -> Vec<Pt> {
        match &self.selection {
            Some(s) => points.iter().copied().filter(|p| s.contains(p.0, p.1)).collect(),
            None => points.to_vec(),
        }
    }

    // ---------- The airbrush ----------

    /// A spray at a point: the brush stamped at `flow` places in the nozzle's circle.
    fn spray_at(&mut self, centre: Pt, button: Button) {
        let (r, dots) = (self.nozzle, self.flow.max(0) as u32);
        let mut state = self.rng;
        let at = spray(centre, r, dots, &mut state);
        self.rng = state;
        // Each dot carried to its copies, when the symmetry is on, as the other tools' strokes are.
        let at: Vec<Pt> = self.images(centre).iter().flat_map(|image| at.iter().map(move |&p| image.at(p))).collect();
        let paint = self.stamps(&at, button);
        self.paint_into_stroke(&paint);
    }

    /// Sprays again where the pointer is, while the button is held: holding still builds the paint up. The screen
    /// calls it once a frame.
    pub fn tick(&mut self) {
        if let Gesture::Freehand { button, .. } = self.gesture
            && self.tool == Tool::Airbrush
        {
            let p = self.pointer;
            self.spray_at(p, button);
        }
    }

    // ---------- The pointer with the brush tools ----------

    /// A press with the Brush Selector, a selection tool or the airbrush.
    pub(super) fn press_brush_tool(&mut self, p: Pt, button: Button, m: Mods) {
        match self.tool {
            Tool::PickBrush(false) | Tool::Select(SelectShape::Rectangle | SelectShape::Ellipse) => self.gesture = Gesture::Drag { button, start: p, cur: p, traces: false, mods: m },
            Tool::PickBrush(true) => self.gesture = Gesture::Polygon { button, corners: vec![p], cur: p },
            Tool::Select(SelectShape::Lasso) => self.gesture = Gesture::Freehand { button, first: p, last: p, path: vec![p], axis: None },
            Tool::Select(SelectShape::Wand) => self.wand(p, m),
            Tool::Airbrush => {
                self.begin(self.tool.step_name());
                self.spray_at(p, button);
                self.gesture = Gesture::Freehand { button, first: p, last: p, path: vec![p], axis: None };
            }
            _ => {}
        }
    }

    /// The pointer moved with a brush tool's gesture under way. Gives whether it was all done here.
    pub(super) fn brush_drag(&mut self, p: Pt, m: Mods) -> bool {
        if self.lasso_drag(p) {
            return true;
        }
        if self.float_drag(p) {
            return true;
        }
        match (self.gesture.clone(), self.tool) {
            (Gesture::Drag { button, start, .. }, Tool::PickBrush(false) | Tool::Select(SelectShape::Rectangle | SelectShape::Ellipse)) => {
                self.gesture = Gesture::Drag { button, start, cur: p, traces: false, mods: m };
                true
            }
            // The lasso follows the pointer anywhere: Shift there means "add", not "keep to a line".
            (Gesture::Freehand { button, first, mut path, .. }, Tool::Select(SelectShape::Lasso)) => {
                path.push(p);
                self.gesture = Gesture::Freehand { button, first, last: p, path, axis: None };
                true
            }
            (Gesture::Freehand { button, last, first, mut path, .. }, Tool::Airbrush) => {
                // Along the way, a spray every few pixels so a quick stroke has no gaps.
                let step = (self.nozzle / 2).max(1) as usize;
                for q in raster::line(last, p).into_iter().skip(1).step_by(step) {
                    self.spray_at(q, button);
                }
                path.push(p);
                self.gesture = Gesture::Freehand { button, first, last: p, path, axis: None };
                true
            }
            _ => false,
        }
    }

    /// A button let go with a brush tool's gesture under way. Gives whether it was all done here.
    pub(super) fn brush_release(&mut self, p: Pt, m: Mods) -> bool {
        if self.lasso_release() {
            return true;
        }
        if self.float_release() {
            return true;
        }
        let join = Self::join_of(m);
        match (self.gesture.clone(), self.tool) {
            (Gesture::Drag { button, start, .. }, Tool::PickBrush(false)) => {
                self.gesture = Gesture::Idle;
                let b = Self::squared(start, p, m);
                let rect = Rect::new(start.0.min(b.0), start.1.min(b.1), start.0.max(b.0) + 1, start.1.max(b.1) + 1);
                self.pick_up(rect, None, button == Button::Right, m.ctrl);
                true
            }
            (Gesture::Drag { start, .. }, Tool::Select(shape @ (SelectShape::Rectangle | SelectShape::Ellipse))) => {
                self.gesture = Gesture::Idle;
                self.select_shape(shape, start, p, join);
                true
            }
            (Gesture::Freehand { path, .. }, Tool::Select(SelectShape::Lasso)) => {
                self.gesture = Gesture::Idle;
                if path.len() >= 3 {
                    // Its points can be dragged afterwards.
                    self.lasso_closed(&path, join);
                }
                true
            }
            (Gesture::Freehand { .. }, Tool::Airbrush) => {
                self.gesture = Gesture::Idle;
                self.finish_stroke();
                true
            }
            _ => false,
        }
    }

    /// Shift adds to the selection there is and Alt takes from it.
    fn join_of(m: Mods) -> Join {
        if m.shift {
            Join::Add
        } else if m.alt {
            Join::Subtract
        } else {
            Join::Replace
        }
    }

    // ---------- Picking a brush up ----------

    /// The brush in hand is this one, as picked up (Restore returns to it).
    pub fn take_up(&mut self, b: CBrush, switch_tool: bool) {
        self.original = Some(b.clone());
        self.custom = Some(b);
        // Picking up a brush sets Matte, as Deluxe Paint does.
        self.mode = PaintMode::Matte;
        if switch_tool {
            self.gesture = Gesture::Idle;
            self.tool = Tool::Dotted;
            self.before_pick = Tool::Dotted;
        }
    }

    /// Takes the pixels of a rectangle (inside a polygon, if given) of the layer, or of what is seen, as the brush;
    /// with `cut` they are replaced by the background. Gives whether there was anything to take.
    pub fn pick_up(&mut self, rect: Rect, polygon: Option<&[Pt]>, cut: bool, seen: bool) -> bool {
        let grid = Grid::of(&self.page, seen);
        let Some(b) = CBrush::pick(&grid, rect, polygon, self.bg_ink(), self.auto_transp) else { return false };
        let r = rect.intersect(self.page.rect());
        let cells: Vec<Pt> = (0..b.height).flat_map(|y| (0..b.width).map(move |x| (x, y))).filter(|&(x, y)| b.shape[(y * b.width + x) as usize]).map(|(x, y)| (r.x0 + x, r.y0 + y)).collect();
        self.take_up(b, true);
        if cut {
            self.cut_points(&cells, tr("Cut brush"));
        }
        true
    }

    /// The pixels replaced by the background on the bottom layer, taken off the others, as one step.
    fn cut_points(&mut self, points: &[Pt], name: &str) {
        let points = self.confined(points);
        self.stroke_open = false;
        self.begin(name);
        if self.page.current == 0 {
            let bg = self.bg_ink();
            self.page.plot_all(&points, bg);
        } else {
            for &(x, y) in &points {
                self.page.erase(x, y);
            }
        }
        let rect = points.iter().fold(Rect::empty(), |r, &(x, y)| r.union(Rect::new(x, y, x + 1, y + 1)));
        self.refresh_rect(rect);
        self.finish_stroke();
    }

    /// The polygon's second click on its first corner, Enter or Space: the brush is what it encloses.
    pub(super) fn finish_pick_polygon(&mut self) {
        if let Gesture::Polygon { button, corners, .. } = std::mem::replace(&mut self.gesture, Gesture::Idle)
            && corners.len() >= 3
        {
            let xs = corners.iter().map(|c| c.0);
            let ys = corners.iter().map(|c| c.1);
            let rect = Rect::new(xs.clone().min().unwrap_or(0), ys.clone().min().unwrap_or(0), xs.max().unwrap_or(0) + 1, ys.max().unwrap_or(0) + 1);
            let seen = false;
            self.pick_up(rect, Some(&corners), button == Button::Right, seen);
        }
    }

    // ---------- Operations on the brush in hand ----------

    /// Does a Brush menu operation to the brush. Gives whether there was a brush to do it to.
    pub fn brush_op(&mut self, op: BrushOp) -> bool {
        if op == BrushOp::Restore {
            return match &self.original {
                Some(b) => {
                    self.custom = Some(b.clone());
                    true
                }
                None => false,
            };
        }
        if op == BrushOp::SwapSpare {
            return match (self.custom.take(), self.spare.take()) {
                (Some(c), Some(s)) => {
                    self.custom = Some(s);
                    self.spare = Some(c);
                    true
                }
                (Some(c), None) => {
                    self.custom = Some(c);
                    false
                }
                (None, Some(s)) => {
                    self.custom = Some(s);
                    true
                }
                (None, None) => false,
            };
        }
        let Some(b) = self.custom.clone() else { return false };
        let fg = self.fg_ink();
        let bg = self.bg_ink();
        let new = match op {
            BrushOp::Halve => b.halve(),
            BrushOp::Double => b.double(),
            BrushOp::DoubleWide => b.double_wide(),
            BrushOp::DoubleHigh => b.double_high(),
            BrushOp::FlipX => b.flip_x(),
            BrushOp::FlipY => b.flip_y(),
            BrushOp::Rotate90 => b.rotate90(),
            BrushOp::Outline => b.outline(fg),
            BrushOp::Trim => b.trim(),
            BrushOp::HandleCentre => {
                let mut n = b;
                n.handle_centre();
                n
            }
            BrushOp::HandleCorner(c) => {
                let mut n = b;
                n.handle_corner(c);
                n
            }
            BrushOp::HandlePlace => {
                // The brush is held still where the pointer is; the next click chooses the handle on it.
                let at = self.pointer;
                self.placing = Some((at.0 - b.handle.0, at.1 - b.handle.1));
                return true;
            }
            BrushOp::Remap => {
                let mut n = b;
                n.remap(&self.page.palette);
                n
            }
            BrushOp::BackgroundToForeground => {
                let mut n = b;
                n.recolour(bg, fg);
                n
            }
            BrushOp::SwapColours => {
                let mut n = b;
                n.exchange(fg, bg);
                n
            }
            BrushOp::MakeBackgroundSeeThrough => {
                let mut n = b;
                n.transparent = Some(bg);
                n
            }
            BrushOp::ToSpare => {
                self.spare = Some(b);
                return true;
            }
            BrushOp::Transform => return self.begin_transform(),
            BrushOp::BendColumns => b.bend_columns(self.bend, 0.5),
            BrushOp::BendRows => b.bend_rows(self.bend, 0.5),
            BrushOp::Smaller | BrushOp::Larger => {
                let by = if op == BrushOp::Smaller { -1 } else { 1 };
                let (w, h) = (b.width, b.height);
                let nw = (w + by).max(1);
                b.resize(nw, ((h * nw) as f32 / w as f32).round().max(1.0) as i32)
            }
            BrushOp::Restore | BrushOp::SwapSpare => return false,
        };
        self.custom = Some(new);
        true
    }

    /// The custom brush as a plain brush for the cursor, or the built-in one.
    pub fn has_custom(&self) -> bool {
        self.custom.is_some()
    }

    /// A built-in brush is chosen: the custom one is put away (Restore brings it back).
    pub(super) fn put_custom_away(&mut self) {
        self.custom = None;
        self.placing = None;
    }

    /// The handle placing's click: the pixel of the brush held still that was clicked becomes its handle.
    fn place_handle_click(&mut self, p: Pt) -> bool {
        let Some(top_left) = self.placing.take() else { return false };
        if let Some(b) = &mut self.custom {
            b.handle_place((p.0 - top_left.0, p.1 - top_left.1));
        }
        true
    }

    // ---------- Selections ----------

    pub fn set_selection(&mut self, s: Selection, join: Join) {
        let new = match (&self.selection, join) {
            (Some(old), Join::Add | Join::Subtract) => old.join(&s, join),
            (None, Join::Subtract) => Selection::empty(s.width, s.height),
            _ => s,
        };
        self.selection = (!new.is_empty()).then_some(new);
    }

    pub fn select_shape(&mut self, shape: SelectShape, a: Pt, b: Pt, join: Join) {
        let (a, b) = self.cell_corners(a, b);
        let (w, h) = (self.page.width, self.page.height);
        let s = match shape {
            SelectShape::Ellipse => Selection::ellipse(w, h, a, b),
            _ => Selection::rectangle(w, h, a, b),
        };
        self.set_selection(s, join);
    }

    pub fn select_all(&mut self) {
        self.selection = Some(Selection::all(self.page.width, self.page.height));
    }

    pub fn deselect(&mut self) {
        self.selection = None;
    }

    pub fn invert_selection(&mut self) {
        self.selection = match &self.selection {
            Some(s) => Some(s.invert()).filter(|n| !n.is_empty()),
            None => Some(Selection::all(self.page.width, self.page.height)),
        };
    }

    /// The magic wand: the pixels of the clicked colour on the layer (or with Ctrl, as seen), joined to it or not.
    pub fn wand(&mut self, p: Pt, m: Mods) {
        if self.wand_tolerant(p, m) {
            return;
        }
        let grid = Grid::of(&self.page, m.ctrl);
        let key = |x: i32, y: i32| {
            grid.at((x, y)).map(|ink| match ink {
                Ink::Index(i) => u32::from(i),
                Ink::Rgb(c) => 0x100_0000 | u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]),
            })
        };
        let s = Selection::wand(self.page.width, self.page.height, p, self.wand_contiguous, key);
        self.set_selection(s, Self::join_of(m));
    }

    /// Delete: what is selected is cleared (to the background on the bottom layer). Gives whether anything was.
    pub fn delete_selection(&mut self) -> bool {
        let Some(s) = &self.selection else { return false };
        let points = s.points();
        self.cut_points(&points, tr("Clear selection"));
        true
    }

    /// The selection's pixels become the brush in hand (and with `cut` are cleared).
    pub fn copy_selection(&mut self, cut: bool) -> bool {
        let Some(s) = self.selection.clone() else { return false };
        let grid = Grid::of(&self.page, false);
        let Some(b) = CBrush::pick_selection(&grid, &s, self.bg_ink()) else { return false };
        self.take_up(b, false);
        if cut {
            self.delete_selection();
        }
        true
    }

    // ---------- The clipboard ----------

    /// Ctrl+C and Ctrl+X: the selection (or the brush in hand) becomes the brush and what goes on the system
    /// clipboard as a picture, as width, height and red, green, blue and alpha for each pixel. Limoniter keeps the
    /// exact brush too.
    pub fn clipboard_copy(&mut self, cut: bool) -> Option<(usize, usize, Vec<u8>)> {
        if self.selection.is_some() && !self.copy_selection(cut) {
            return None;
        }
        let b = self.custom.clone()?;
        let rgba = b.to_rgba(&self.page.palette);
        self.clip = Some((b.clone(), rgba.clone()));
        Some((b.width as usize, b.height as usize, rgba))
    }

    /// Ctrl+V: the clipboard's picture (if the system has one) or the brush last copied is the brush in hand. A
    /// picture that is the one Limoniter copied gives back that exact brush; any other is mapped to the palette by
    /// nearest colour.
    pub fn clipboard_paste(&mut self, system: Option<(usize, usize, Vec<u8>)>) -> bool {
        let brush = match (system, &self.clip) {
            (Some((w, h, rgba)), Some((b, mine))) if w as i32 == b.width && h as i32 == b.height && rgba == *mine => b.clone(),
            (Some((w, h, rgba)), _) => match CBrush::from_rgba(w, h, &rgba, &self.page) {
                Some(b) => b,
                None => return false,
            },
            (None, Some((b, _))) => b.clone(),
            (None, None) => return false,
        };
        let switch = matches!(self.tool, Tool::PickBrush(_) | Tool::Select(_) | Tool::Fill | Tool::Eyedropper);
        self.take_up(brush, switch);
        true
    }

    // ---------- Loading and saving ----------

    pub fn load_brush(&mut self, bytes: &[u8]) -> Result<(), String> {
        let b = if bytes.starts_with(b"FORM") { CBrush::from_iff(bytes, &self.page)? } else { CBrush::from_png(bytes, &self.page)? };
        self.take_up(b, true);
        Ok(())
    }

    pub fn brush_iff(&self) -> Result<Vec<u8>, String> {
        self.custom.as_ref().ok_or_else(|| tr("There is no brush to save: pick one up first.").to_string())?.to_iff(&self.page)
    }

    pub fn brush_png(&self) -> Result<Vec<u8>, String> {
        self.custom.as_ref().ok_or_else(|| tr("There is no brush to save: pick one up first.").to_string())?.to_png(&self.page.palette)
    }

    // ---------- Free transform ----------

    /// Ctrl+T: the selection (lifted off the layer) or else the brush in hand gets handles. Gives whether either was
    /// there.
    pub fn begin_transform(&mut self) -> bool {
        self.cancel();
        if let Some(s) = self.selection.clone() {
            let grid = Grid::of(&self.page, false);
            let Some(b) = CBrush::pick_selection(&grid, &s, self.bg_ink()) else { return false };
            let r = s.bounds;
            let origin = (r.x0 + b.handle.0, r.y0 + b.handle.1);
            let points = s.points();
            // The pixels come off the picture in a step that stays open until the transform is placed or given up.
            self.cut_open(&points, tr("Free transform"));
            self.float = Some(Floating::new(b, origin, true));
            return true;
        }
        match self.custom.clone() {
            Some(b) => {
                self.float = Some(Floating::new(b, self.pointer, false));
                true
            }
            None => false,
        }
    }

    /// Like `cut_points`, but the step is left open.
    fn cut_open(&mut self, points: &[Pt], name: &str) {
        self.begin(name);
        if self.page.current == 0 {
            let bg = self.bg_ink();
            self.page.plot_all(points, bg);
        } else {
            for &(x, y) in points {
                self.page.erase(x, y);
            }
        }
        let rect = points.iter().fold(Rect::empty(), |r, &(x, y)| r.union(Rect::new(x, y, x + 1, y + 1)));
        self.refresh_rect(rect);
    }

    /// Enter: the transform is placed. A lifted selection is put down where it now is, as one step; a brush in hand is
    /// replaced by the transformed brush.
    pub fn place_transform(&mut self) -> bool {
        let Some(f) = self.float.take() else { return false };
        let (b, at) = f.result();
        if let Some(placed) = self.placed.take() {
            self.keep_placed(&placed.name, &b, at);
            return true;
        }
        if f.lifted {
            let cells = b.stamp(at, PaintMode::Matte, self.fg_ink());
            let cells: Vec<(Pt, Ink)> = cells.into_iter().filter(|(p, _)| self.page.rect().contains(p.0, p.1)).collect();
            let paint = grouped(cells);
            // The pixels go on whatever the selection was; the old selection is the one that was lifted.
            let keep = self.selection.take();
            self.paint_plain(&paint);
            self.finish_stroke();
            let (w, h) = (self.page.width, self.page.height);
            let r = b.rect_at(at);
            let moved = Selection::from_fn(w, h, |x, y| r.contains(x, y) && b.opaque(x - r.x0, y - r.y0));
            self.selection = Some(moved).filter(|s| !s.is_empty()).or(keep);
        } else {
            self.custom = Some(b);
        }
        true
    }

    /// Layer, Place a picture: `brush` (the picture, its handle in its middle) is held in Free transform with its handle
    /// at `at`, to be moved, scaled and turned. Keeping it makes a layer named `name`; giving it up leaves no trace.
    pub fn begin_placed(&mut self, name: &str, brush: CBrush, at: Pt) {
        self.cancel();
        self.float = Some(Floating::new(brush, at, false));
        self.placed = Some(PlacedPicture { name: name.to_string() });
    }

    /// The pixels of the picture being placed as the page will have them, for a preview made elsewhere (a skin's
    /// windows). None when no picture is being placed.
    pub fn placed_pixels(&self) -> Option<Vec<(Pt, Ink)>> {
        self.placed.as_ref()?;
        let (b, at) = self.float.as_ref()?.result();
        Some(b.stamp(at, PaintMode::Replace, self.fg_ink()))
    }

    /// The placed picture made a new layer above the current one: one step.
    fn keep_placed(&mut self, name: &str, b: &CBrush, at: Pt) {
        let (w, h) = (self.page.width, self.page.height);
        let mut layer = Layer::transparent(w, h, self.page.is_indexed(), name);
        for ((x, y), ink) in b.stamp(at, PaintMode::Replace, self.fg_ink()) {
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                continue;
            }
            let i = y as usize * w + x as usize;
            match (&mut layer.surface, ink) {
                (Surface::Indexed(v), Ink::Index(c)) => v[i] = c,
                (Surface::Rgb(v), Ink::Rgb(c)) => v[i] = c,
                (Surface::Rgb(v), Ink::Index(c)) => v[i] = self.page.palette.get(c),
                (Surface::Indexed(_), Ink::Rgb(_)) => continue,
            }
            layer.mask[i] = 255;
        }
        // On a machine with cells the colours the layer's cells hold are made to follow the machine's rule.
        if let Some(rule) = self.page.format.cells.filter(|_| self.page.format.kind != Kind::TrueColour)
            && let Surface::Indexed(v) = &mut layer.surface
        {
            for (c, &m) in v.iter_mut().zip(&layer.mask) {
                if m == 0 {
                    *c = self.page.background;
                }
            }
            let before = vec![self.page.background; w * h];
            format::enforce(&rule, Clash::Recolour, &self.page.palette, self.page.background, (w, h), &before, v, Rect::new(0, 0, w as i32, h as i32));
        }
        self.page.place_layer(layer, "Place a picture");
        self.layers_changed();
    }

    fn float_point(p: Pt) -> (f32, f32) {
        (p.0 as f32, p.1 as f32)
    }

    /// A press while a transform is up: a handle is taken. Gives whether the transform took it.
    pub(super) fn float_press(&mut self, p: Pt, m: Mods) -> bool {
        if self.place_handle_click(p) {
            return true;
        }
        let radius = self.snap as f32 + 1.0;
        let Some(f) = &mut self.float else { return false };
        let at = Self::float_point(p);
        match f.hit(at, radius) {
            Some(h) => f.begin_drag(h, at, m.ctrl, m.shift),
            // A click outside a picture being placed keeps it.
            None if self.placed.is_some() => {
                self.place_transform();
            }
            None => {}
        }
        true
    }

    fn float_drag(&mut self, p: Pt) -> bool {
        match &mut self.float {
            Some(f) => {
                if f.dragging() {
                    f.drag_to(Self::float_point(p));
                }
                true
            }
            None => false,
        }
    }

    fn float_release(&mut self) -> bool {
        match &mut self.float {
            Some(f) => {
                f.end_drag();
                true
            }
            None => false,
        }
    }

    // ---------- What the screen shows ----------

    /// The brush on the cursor, the transform in hand and the like, as pixels to show over the page. None when the
    /// tool has nothing of this kind to show.
    pub(super) fn brushing_preview(&self) -> Option<Paint> {
        if let Some(f) = &self.float {
            let (b, at) = f.result();
            return Some(grouped(b.stamp(at, PaintMode::Matte, self.fg_ink())));
        }
        if let (Some(top_left), Some(b)) = (self.placing, &self.custom) {
            let at = (top_left.0 + b.handle.0, top_left.1 + b.handle.1);
            return Some(grouped(b.stamp(at, PaintMode::Replace, self.fg_ink())));
        }
        if matches!(self.tool, Tool::PickBrush(_) | Tool::Select(_)) {
            return Some(Vec::new());
        }
        if self.custom.is_some() && matches!(self.gesture, Gesture::Idle) && !self.sizing && !matches!(self.tool, Tool::Fill | Tool::Eyedropper) {
            return Some(self.stamps(&[self.pointer], Button::Left));
        }
        None
    }

    /// Keys for the brush and the modes with the picture in front. Gives whether the key was one of them.
    pub fn key_brush(&mut self, c: char) -> bool {
        let op = match c {
            'B' => BrushOp::Restore,
            'h' => BrushOp::Halve,
            'H' => BrushOp::Double,
            'X' => BrushOp::DoubleWide,
            'Y' => BrushOp::DoubleHigh,
            'x' => BrushOp::FlipX,
            'y' => BrushOp::FlipY,
            'z' => BrushOp::Rotate90,
            'o' => BrushOp::Outline,
            'O' => BrushOp::Trim,
            'Z' => BrushOp::Transform,
            _ => return false,
        };
        self.brush_op(op);
        true
    }

    /// Alt with a letter, for the brush: Alt-n and Alt-b the spare, Alt-s, Alt-x and Alt-y and Alt-z the handle.
    pub fn key_alt_brush(&mut self, c: char) -> bool {
        let op = match c {
            'n' => BrushOp::ToSpare,
            'b' => BrushOp::SwapSpare,
            's' => BrushOp::HandleCentre,
            'x' => BrushOp::HandleCorner(0),
            'y' => BrushOp::HandleCorner(3),
            'z' => BrushOp::HandlePlace,
            _ => return false,
        };
        self.brush_op(op);
        true
    }

    /// F1, F2 and F3.
    pub fn set_mode(&mut self, mode: PaintMode) {
        self.mode = mode;
    }

    /// The random state's next number, for the airbrush's screen use.
    pub fn random(&mut self) -> u64 {
        let mut s = self.rng;
        let n = next_random(&mut s);
        self.rng = s;
        n
    }

    pub fn float_handles(&self) -> Option<Vec<(Handle, (f32, f32))>> {
        self.float.as_ref().map(Floating::handles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Format;
    use crate::paint::palette::starting_colours;

    fn editor() -> Editor {
        let mut f = Format::custom(40, 30, 8);
        f.palette = starting_colours(8);
        Editor::new(Page::new(f))
    }

    fn mods() -> Mods {
        Mods::default()
    }

    fn at(e: &Editor, x: i32, y: i32) -> Option<Ink> {
        e.page.layers[e.page.current].ink_at(x, y)
    }

    /// A page with a small figure drawn on a background of colour 0, in colours 2, 3 and 4.
    fn drawn() -> Editor {
        let mut e = editor();
        e.page.stroke("art", |p| {
            p.plot_all(&[(10, 10), (11, 10), (12, 10), (10, 11), (12, 11)], Ink::Index(2));
            p.plot_all(&[(11, 11)], Ink::Index(3));
            p.plot_all(&[(10, 12), (11, 12), (12, 12)], Ink::Index(4));
        });
        e
    }

    fn pick(e: &mut Editor, rect: Rect, cut: bool) {
        assert!(e.pick_up(rect, None, cut, false));
    }

    #[test]
    fn picking_up_then_stamping_at_the_same_place_changes_nothing() {
        let mut e = drawn();
        let before = e.page.layers[0].clone();
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        assert_eq!(e.mode, PaintMode::Matte, "picking up sets Matte");
        assert_eq!(e.tool, Tool::Dotted);
        let b = e.custom.clone().unwrap();
        assert_eq!((b.width, b.height, b.handle), (3, 3, (1, 1)));
        e.press((11, 11), Button::Left, mods());
        e.release((11, 11), mods());
        assert_eq!(e.page.layers[0], before);
    }

    #[test]
    fn stamping_elsewhere_copies_the_pixels_and_leaves_the_see_through_colour_alone() {
        let mut e = drawn();
        e.page.stroke("sentinel", |p| {
            p.plot_all(&[(19, 19)], Ink::Index(6));
        });
        // The box takes a border of background round the figure, which is see-through.
        pick(&mut e, Rect::new(9, 9, 14, 14), false);
        e.press((21, 21), Button::Left, mods());
        e.release((21, 21), mods());
        assert_eq!(at(&e, 21, 21), Some(Ink::Index(3)));
        assert_eq!(at(&e, 20, 20), Some(Ink::Index(2)));
        assert_eq!(at(&e, 21, 22), Some(Ink::Index(4)));
        assert_eq!(at(&e, 19, 19), Some(Ink::Index(6)), "colour 0 is the see-through colour: the page's pixel stays");
        assert_eq!(e.page.undo_names().last().copied(), Some("Dotted freehand"));
    }

    #[test]
    fn the_right_button_cuts_and_leaves_the_background() {
        let mut e = drawn();
        e.bg = 5;
        e.select_tool(Tool::PickBrush(false));
        e.press((10, 10), Button::Right, mods());
        e.drag((12, 12), mods());
        e.release((12, 12), mods());
        assert!(e.custom.is_some());
        for (x, y) in [(10, 10), (11, 11), (12, 12)] {
            assert_eq!(at(&e, x, y), Some(Ink::Index(5)), "cut to the background at {x},{y}");
        }
        assert_eq!(at(&e, 13, 13), Some(Ink::Index(0)), "outside is untouched");
        assert_eq!(e.page.undo_names().last().copied(), Some("Cut brush"));
        assert!(e.undo());
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(3)));
    }

    #[test]
    fn the_left_button_copies_and_leaves_the_picture() {
        let mut e = drawn();
        e.select_tool(Tool::PickBrush(false));
        e.press((10, 10), Button::Left, mods());
        e.drag((12, 12), mods());
        e.release((12, 12), mods());
        assert!(e.custom.is_some());
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(3)));
        assert!(!e.page.can_undo() || e.page.undo_names().last().copied() == Some("art"));
    }

    #[test]
    fn shift_makes_the_pickup_square() {
        let mut e = drawn();
        e.select_tool(Tool::PickBrush(false));
        let m = Mods { shift: true, ..mods() };
        e.press((10, 10), Button::Left, m);
        e.drag((14, 12), m);
        e.release((14, 12), m);
        let b = e.custom.unwrap();
        assert_eq!((b.width, b.height), (5, 5));
    }

    #[test]
    fn a_polygon_pickup_takes_the_inside_and_the_second_click_on_the_start_closes_it() {
        let mut e = drawn();
        e.select_tool(Tool::PickBrush(true));
        for p in [(10, 10), (14, 10), (10, 14)] {
            e.press(p, Button::Left, mods());
            e.release(p, mods());
        }
        assert!(e.custom.is_none(), "not closed yet");
        e.press((10, 10), Button::Left, mods());
        e.release((10, 10), mods());
        let b = e.custom.clone().unwrap();
        assert_eq!((b.width, b.height), (5, 5));
        assert!(b.shape[0] && !b.shape[4 * 5 + 4], "a triangle: the far corner is out");
        assert!(matches!(e.gesture, Gesture::Idle));
    }

    #[test]
    fn auto_transparency_and_the_background_colour_choose_what_is_see_through() {
        let mut e = editor();
        e.page.stroke("block", |p| {
            p.plot_all(&(5..9).flat_map(|y| (5..9).map(move |x| (x, y))).collect::<Vec<_>>(), Ink::Index(6));
            p.plot_all(&[(6, 6)], Ink::Index(2));
        });
        e.bg = 3;
        pick(&mut e, Rect::new(5, 5, 9, 9), false);
        assert_eq!(e.custom.as_ref().unwrap().transparent, Some(Ink::Index(3)), "the background, with AutoTransp off");
        e.auto_transp = true;
        pick(&mut e, Rect::new(5, 5, 9, 9), false);
        assert_eq!(e.custom.as_ref().unwrap().transparent, Some(Ink::Index(6)), "the corner colour, with AutoTransp on");
        // Matte then leaves the corner colour out; Replace puts every pixel down.
        e.press((20, 20), Button::Left, mods());
        e.release((20, 20), mods());
        assert_eq!(at(&e, 19, 19), Some(Ink::Index(0)), "the corner colour left the page alone");
        assert_eq!(at(&e, 20, 20), Some(Ink::Index(2)));
        e.set_mode(PaintMode::Replace);
        e.press((30, 20), Button::Left, mods());
        e.release((30, 20), mods());
        assert_eq!(at(&e, 29, 19), Some(Ink::Index(6)));
    }

    #[test]
    fn transparency_stays_on_the_brush_after_the_background_changes() {
        let mut e = drawn();
        e.bg = 0;
        pick(&mut e, Rect::new(9, 9, 14, 14), false);
        e.bg = 4;
        assert_eq!(e.custom.as_ref().unwrap().transparent, Some(Ink::Index(0)));
        e.brush_op(BrushOp::MakeBackgroundSeeThrough);
        assert_eq!(e.custom.as_ref().unwrap().transparent, Some(Ink::Index(4)));
    }

    #[test]
    fn matte_color_and_replace_differ() {
        let mut e = drawn();
        e.fg = 7;
        pick(&mut e, Rect::new(9, 9, 14, 14), false);
        for (mode, (x, expect_corner, expect_mid)) in [(PaintMode::Matte, (0, 0, 3)), (PaintMode::Color, (1, 0, 7)), (PaintMode::Replace, (2, 0, 3))] {
            e.set_mode(mode);
            let cx = 10 + x * 10;
            e.page.stroke("paper", |p| {
                p.plot_all(&(cx - 2..cx + 3).flat_map(|px| (19..24).map(move |py| (px, py))).collect::<Vec<_>>(), Ink::Index(5));
            });
            e.press((cx, 21), Button::Left, mods());
            e.release((cx, 21), mods());
            assert_eq!(at(&e, cx, 21), Some(Ink::Index(expect_mid)), "{mode:?} in the middle");
            // The corner of the box is the background (colour 0), see-through except in Replace.
            let corner = at(&e, cx - 2, 19);
            assert_eq!(corner, Some(Ink::Index(if mode == PaintMode::Replace { expect_corner } else { 5 })), "{mode:?} at the corner");
        }
        e.set_mode(PaintMode::Color);
        e.press((35, 5), Button::Right, mods());
        e.release((35, 5), mods());
        assert_eq!(at(&e, 35, 5), Some(Ink::Index(e.bg)), "the right button paints the background in Color");
    }

    #[test]
    fn restore_brings_back_the_picked_up_brush_after_a_built_in_or_a_change() {
        let mut e = drawn();
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        let original = e.custom.clone().unwrap();
        e.brush_op(BrushOp::Double);
        assert_ne!(e.custom, Some(original.clone()));
        e.brush_op(BrushOp::Restore);
        assert_eq!(e.custom, Some(original.clone()));
        e.select_brush(3);
        assert!(e.custom.is_none());
        assert_eq!(e.brush().width, 8);
        e.key_char('B');
        assert_eq!(e.custom, Some(original));
    }

    #[test]
    fn the_spare_brush_copies_and_swaps() {
        let mut e = drawn();
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        let first = e.custom.clone().unwrap();
        e.key_alt_brush('n');
        pick(&mut e, Rect::new(10, 10, 12, 12), false);
        let second = e.custom.clone().unwrap();
        assert_ne!(first, second);
        e.key_alt_brush('b');
        assert_eq!(e.custom, Some(first));
        e.key_alt_brush('b');
        assert_eq!(e.custom, Some(second));
    }

    #[test]
    fn keys_do_the_brush_operations_and_flipping_twice_is_the_identity() {
        let mut e = drawn();
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        let b = e.custom.clone().unwrap();
        e.key_char('x');
        e.key_char('x');
        assert_eq!(e.custom, Some(b.clone()));
        e.key_char('y');
        assert_ne!(e.custom, Some(b.clone()), "the rows swap");
        assert_eq!(e.custom.as_ref().unwrap().pix[0], Ink::Index(4));
        e.key_char('y');
        assert_eq!(e.custom, Some(b.clone()));
        for _ in 0..4 {
            e.key_char('z');
        }
        assert_eq!(e.custom, Some(b.clone()));
        e.key_char('H');
        assert_eq!(e.custom.as_ref().map(|b| b.width), Some(6));
        e.key_char('h');
        assert_eq!(e.custom, Some(b.clone()), "double then halve keeps the size and the pixels");
        e.key_char('X');
        assert_eq!(e.custom.as_ref().map(|b| (b.width, b.height)), Some((6, 3)));
        e.key_char('Y');
        assert_eq!(e.custom.as_ref().map(|b| (b.width, b.height)), Some((6, 6)));
    }

    #[test]
    fn outline_uses_the_foreground_and_trim_takes_it_off() {
        let mut e = drawn();
        e.fg = 6;
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        e.custom.as_mut().unwrap().transparent = Some(Ink::Index(7));
        let b = e.custom.clone().unwrap();
        e.key_char('o');
        let o = e.custom.clone().unwrap();
        assert_eq!((o.width, o.height), (5, 5));
        assert_eq!(o.pix[0], Ink::Index(6));
        e.key_char('O');
        assert_eq!(e.custom, Some(b));
    }

    #[test]
    fn the_handle_keys_and_the_stamp_follow_the_handle() {
        let mut e = drawn();
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        e.key_alt_brush('x');
        assert_eq!(e.custom.as_ref().unwrap().handle, (0, 0));
        e.set_mode(PaintMode::Replace);
        e.press((20, 20), Button::Left, mods());
        e.release((20, 20), mods());
        assert_eq!(at(&e, 20, 20), Some(Ink::Index(2)), "the top left pixel is under the pointer");
        assert_eq!(at(&e, 22, 22), Some(Ink::Index(4)));
        e.key_alt_brush('y');
        assert_eq!(e.custom.as_ref().unwrap().handle, (2, 2));
        e.key_alt_brush('s');
        assert_eq!(e.custom.as_ref().unwrap().handle, (1, 1));
        // Place: the brush is held still and the click chooses.
        e.pointer = (30, 5);
        e.key_alt_brush('z');
        assert!(e.busy());
        e.press((31, 6), Button::Left, mods());
        assert_eq!(e.custom.as_ref().unwrap().handle, (2, 2), "the click was on the bottom right pixel of the held brush");
        assert!(!e.busy());
        e.pointer = (30, 5);
        e.key_alt_brush('z');
        e.press((28, 3), Button::Left, mods());
        assert_eq!(e.custom.as_ref().unwrap().handle, (0, 0), "and now on its top left pixel");
    }

    #[test]
    fn spacing_stamps_every_nth_dot_along_a_line() {
        let mut e = editor();
        e.spacing = Spacing::Every(4);
        e.select_tool(Tool::Line);
        e.press((2, 5), Button::Left, mods());
        e.release((22, 5), mods());
        let on: Vec<i32> = (0..30).filter(|&x| at(&e, x, 5) == Some(Ink::Index(1))).collect();
        assert_eq!(on, vec![2, 6, 10, 14, 18, 22]);
        let mut f = editor();
        f.spacing = Spacing::Total(3);
        f.select_tool(Tool::Line);
        f.press((0, 5), Button::Left, mods());
        f.release((20, 5), mods());
        let dots: Vec<i32> = (0..30).filter(|&x| at(&f, x, 5) == Some(Ink::Index(1))).collect();
        assert_eq!(dots, vec![0, 10, 20]);
    }

    #[test]
    fn the_airbrush_stays_in_its_circle_and_flow_makes_more() {
        let count = |flow: i32, ticks: usize| {
            let mut e = editor();
            e.nozzle = 6;
            e.flow = flow;
            e.select_tool(Tool::Airbrush);
            e.press((20, 15), Button::Left, mods());
            for _ in 0..ticks {
                e.tick();
            }
            e.release((20, 15), mods());
            let mut n = 0;
            for y in 0..30 {
                for x in 0..40 {
                    if at(&e, x, y) == Some(Ink::Index(1)) {
                        n += 1;
                        assert!((x - 20).pow(2) + (y - 15).pow(2) <= 36, "{x},{y} is outside the nozzle");
                    }
                }
            }
            n
        };
        let light = count(2, 1);
        let heavy = count(30, 1);
        assert!(light > 0 && heavy > light, "{light} then {heavy}");
        assert!(count(2, 40) > light, "holding still builds the paint up");
        // The same again gives the same, so tests and undo are steady.
        assert_eq!(count(5, 3), count(5, 3));
    }

    #[test]
    fn the_airbrush_works_with_a_custom_brush_and_undoes_in_one_step() {
        let mut e = drawn();
        e.bg = 5;
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        e.nozzle = 5;
        e.flow = 6;
        e.select_tool(Tool::Airbrush);
        e.press((30, 20), Button::Left, mods());
        e.tick();
        e.release((30, 20), mods());
        let n = e.page.undo_names().len();
        assert_eq!(e.page.undo_names().last().copied(), Some("Airbrush"));
        e.undo();
        assert_eq!(e.page.undo_names().len(), n - 1);
        assert_eq!(at(&e, 30, 20), Some(Ink::Index(0)));
    }

    // ---------- Selections ----------

    #[test]
    fn a_selection_confines_painting_and_delete_clears_it() {
        let mut e = editor();
        e.select_tool(Tool::Select(SelectShape::Rectangle));
        e.press((5, 5), Button::Left, mods());
        e.drag((14, 14), mods());
        e.release((14, 14), mods());
        assert_eq!(e.selection.as_ref().map(Selection::count), Some(100));
        e.select_tool(Tool::Line);
        e.press((0, 10), Button::Left, mods());
        e.release((30, 10), mods());
        let painted: Vec<i32> = (0..40).filter(|&x| at(&e, x, 10) == Some(Ink::Index(1))).collect();
        assert_eq!(painted, (5..=14).collect::<Vec<_>>());
        // Fill stays inside as well.
        e.select_tool(Tool::Fill);
        e.press((6, 6), Button::Left, mods());
        assert_eq!(at(&e, 4, 6), Some(Ink::Index(0)));
        assert_eq!(at(&e, 6, 6), Some(Ink::Index(1)));
        e.bg = 4;
        assert!(e.delete_selection());
        assert_eq!(at(&e, 6, 6), Some(Ink::Index(4)));
        assert_eq!(at(&e, 6, 10), Some(Ink::Index(4)));
        assert_eq!(at(&e, 3, 10), Some(Ink::Index(0)), "outside is as it was");
        assert_eq!(e.page.undo_names().last().copied(), Some("Clear selection"));
    }

    #[test]
    fn the_wand_selects_a_colour_joined_or_everywhere() {
        let mut e = drawn();
        e.select_tool(Tool::Select(SelectShape::Wand));
        e.press((10, 10), Button::Left, mods());
        e.release((10, 10), mods());
        // The figure's colour 2 pixels: (10,10) (11,10) (12,10) are joined; (10,11) joins (10,10), (12,11) joins (12,10).
        assert_eq!(e.selection.as_ref().unwrap().count(), 5);
        e.wand_contiguous = false;
        e.page.stroke("far", |p| {
            p.plot_all(&[(30, 25)], Ink::Index(2));
        });
        e.press((10, 10), Button::Left, mods());
        e.release((10, 10), mods());
        assert_eq!(e.selection.as_ref().unwrap().count(), 6);
        // The background field: contiguous takes the lot except the figure.
        e.wand_contiguous = true;
        e.press((0, 0), Button::Left, mods());
        assert_eq!(e.selection.as_ref().unwrap().count(), 40 * 30 - 10);
    }

    #[test]
    fn select_all_deselect_invert_and_the_lasso() {
        let mut e = editor();
        e.select_all();
        assert_eq!(e.selection.as_ref().unwrap().count(), 1200);
        e.deselect();
        assert!(e.selection.is_none());
        e.select_shape(SelectShape::Rectangle, (0, 0), (9, 9), Join::Replace);
        e.invert_selection();
        assert_eq!(e.selection.as_ref().unwrap().count(), 1100);
        assert!(!e.inside((3, 3)) && e.inside((20, 20)));
        e.invert_selection();
        e.select_tool(Tool::Select(SelectShape::Lasso));
        let m = Mods { shift: true, ..mods() };
        e.press((20, 20), Button::Left, m);
        for p in [(26, 20), (26, 26), (20, 26)] {
            e.drag(p, m);
        }
        e.release((20, 26), m);
        let s = e.selection.as_ref().unwrap();
        assert_eq!(s.count(), 100 + 49, "shift added the lasso to the rectangle");
        e.select_shape(SelectShape::Ellipse, (22, 22), (24, 24), Join::Subtract);
        assert!(!e.inside((23, 23)));
    }

    // ---------- The clipboard and files ----------

    #[test]
    fn copy_and_paste_go_through_the_brush_and_come_back_exactly() {
        let mut e = drawn();
        e.select_shape(SelectShape::Rectangle, (10, 10), (12, 12), Join::Replace);
        let (w, h, rgba) = e.clipboard_copy(false).unwrap();
        assert_eq!((w, h), (3, 3));
        assert_eq!(rgba.len(), 36);
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(3)), "copy leaves the picture");
        let original = e.custom.clone().unwrap();
        e.custom = None;
        e.select_tool(Tool::Fill);
        assert!(e.clipboard_paste(Some((w, h, rgba.clone()))));
        assert_eq!(e.custom, Some(original), "the exact brush, not a copy mapped through colours");
        assert_eq!(e.tool, Tool::Dotted);
        // A picture from somewhere else is mapped by nearest colour.
        let other = vec![255u8, 0, 0, 255, 0, 0, 0, 0];
        assert!(e.clipboard_paste(Some((2, 1, other))));
        let b = e.custom.clone().unwrap();
        assert_eq!((b.width, b.height), (2, 1));
        assert!(b.shape[0] && !b.shape[1], "the clear pixel is out of the shape");
        let red = e.page.palette.get(match b.pix[0] {
            Ink::Index(i) => i,
            Ink::Rgb(_) => 0,
        });
        assert!(red[0] > red[1] && red[0] > red[2], "the nearest colour to red is reddish: {red:?}");
    }

    #[test]
    fn cut_clears_the_selection_and_paste_with_nothing_on_the_clipboard_does_nothing() {
        let mut e = drawn();
        assert!(!e.clipboard_paste(None));
        e.select_shape(SelectShape::Rectangle, (10, 10), (12, 12), Join::Replace);
        e.bg = 5;
        assert!(e.clipboard_copy(true).is_some());
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(5)));
        assert!(e.clipboard_paste(None));
        e.deselect();
        e.press((25, 25), Button::Left, mods());
        e.release((25, 25), mods());
        assert_eq!(at(&e, 25, 25), Some(Ink::Index(3)));
    }

    #[test]
    fn a_brush_file_keeps_the_handle_and_the_see_through_colour() {
        let mut e = drawn();
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        e.key_alt_brush('x');
        e.custom.as_mut().unwrap().transparent = Some(Ink::Index(0));
        let saved = e.custom.clone().unwrap();
        let bytes = e.brush_iff().unwrap();
        let mut other = editor();
        other.load_brush(&bytes).unwrap();
        let b = other.custom.clone().unwrap();
        assert_eq!(b.handle, saved.handle);
        assert_eq!(b.transparent, saved.transparent);
        assert_eq!(b.pix, saved.pix);
        assert_eq!(other.mode, PaintMode::Matte);
        let png = e.brush_png().unwrap();
        let mut third = editor();
        third.load_brush(&png).unwrap();
        assert_eq!(third.custom.as_ref().map(|b| (b.width, b.height)), Some((3, 3)));
        assert!(editor().brush_iff().is_err() && editor().brush_png().is_err());
    }

    // ---------- Free transform ----------

    #[test]
    fn a_lifted_selection_is_scaled_and_placed_as_one_step_and_cancel_puts_it_back() {
        let mut e = drawn();
        e.bg = 0;
        e.select_shape(SelectShape::Rectangle, (10, 10), (12, 12), Join::Replace);
        assert!(e.begin_transform());
        assert!(e.busy());
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(0)), "lifted off the picture");
        // Cancel: all back.
        let before = e.page.undo_names().len();
        e.cancel();
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(3)));
        assert_eq!(e.page.undo_names().len(), before);
        // Scale to twice the size and place.
        assert!(e.begin_transform());
        e.float.as_mut().unwrap().set_transform(2.0, 2.0, 0.0, 0.0);
        assert!(e.preview().iter().map(|(p, _)| p.len()).sum::<usize>() > 9);
        assert!(e.enter());
        assert_eq!(e.page.undo_names().last().copied(), Some("Free transform"));
        // The 3 by 3 became 6 by 6 about the middle pixel (11, 11): it spans 8..=13 across and down.
        assert_eq!(at(&e, 7, 7), Some(Ink::Index(0)));
        assert_eq!(at(&e, 8, 8), Some(Ink::Index(2)), "the first pixel doubled");
        assert_eq!(at(&e, 10, 10), Some(Ink::Index(3)), "the middle pixel doubled");
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(3)));
        assert_eq!(at(&e, 13, 13), Some(Ink::Index(4)));
        assert_eq!(at(&e, 14, 14), Some(Ink::Index(0)));
        assert!(e.selection.as_ref().unwrap().contains(13, 13) && !e.selection.as_ref().unwrap().contains(14, 14), "the selection follows");
        assert!(e.undo());
        assert_eq!(at(&e, 13, 13), Some(Ink::Index(0)));
        assert_eq!(at(&e, 11, 11), Some(Ink::Index(3)));
    }

    #[test]
    fn free_transform_of_the_brush_in_hand_replaces_it_and_handles_drag() {
        let mut e = drawn();
        pick(&mut e, Rect::new(10, 10, 13, 13), false);
        e.pointer = (20, 20);
        e.key_char('Z');
        let corner = e.float_handles().unwrap().into_iter().find(|(h, _)| *h == Handle::Corner(3)).unwrap().1;
        e.snap = 1;
        e.press((corner.0.round() as i32, corner.1.round() as i32), Button::Left, mods());
        e.drag((corner.0.round() as i32 + 3, corner.1.round() as i32 + 3), mods());
        e.release((corner.0.round() as i32 + 3, corner.1.round() as i32 + 3), mods());
        assert!(e.enter());
        let b = e.custom.clone().unwrap();
        assert!(b.width > 3 && b.height > 3, "{}x{}", b.width, b.height);
        assert!(e.float.is_none());
        // Escape gives up.
        e.key_char('Z');
        e.cancel();
        assert!(e.float.is_none());
        assert_eq!(e.custom.as_ref().map(|b| b.width), Some(b.width));
    }

    #[test]
    fn rotating_a_lifted_selection_ninety_degrees_lands_where_expected() {
        let mut e = editor();
        e.page.stroke("bar", |p| {
            p.plot_all(&[(10, 10), (11, 10), (12, 10)], Ink::Index(2));
        });
        e.select_shape(SelectShape::Rectangle, (10, 10), (12, 10), Join::Replace);
        e.begin_transform();
        e.float.as_mut().unwrap().set_transform(1.0, 1.0, 90.0, 0.0);
        e.place_transform();
        // The bar was a row about the middle pixel (11, 10): now a column.
        for y in 9..=11 {
            assert_eq!(at(&e, 11, y), Some(Ink::Index(2)), "column at {y}");
        }
        assert_eq!(at(&e, 10, 10), Some(Ink::Index(0)));
        assert_eq!(at(&e, 12, 10), Some(Ink::Index(0)));
    }

    #[test]
    fn nothing_to_transform_gives_false() {
        let mut e = editor();
        assert!(!e.begin_transform());
        assert!(!e.place_transform());
        assert!(!e.brush_op(BrushOp::Halve));
    }
}

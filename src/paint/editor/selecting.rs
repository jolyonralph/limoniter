//! More ways to select, and layer masks, as the editor offers them: the wand's tolerance, a closed lasso whose points
//! can still be dragged, selections made from the colours, the see-through pixels or the layer, the selection copied
//! or cut to a new layer, the arrow keys nudging the selection's pixels or the layer, and the Layer menu's mask
//! commands with the inks that paint a mask.

use super::*;
use crate::paint::brush::Grid;
use crate::paint::page::{MaskStart, NUDGE_LAYER};
use crate::paint::select::Join;
use crate::quantise;

/// The editor's settings and state for these.
#[derive(Clone, Debug, Default)]
pub struct SelectAids {
    /// How far a colour may be from the clicked one for the wand to take it, 0 to 100 (Oklab distance in hundredths).
    pub wand_tolerance: u8,
    /// Paint a mask in the brightness of the colours in hand, rather than white with the left button and black with
    /// the right.
    pub mask_brightness: bool,
    lasso: Option<LassoEdit>,
    nudge: Option<Nudge>,
}

/// A closed lasso whose points can still be dragged, until the next click elsewhere.
#[derive(Clone, Debug)]
struct LassoEdit {
    points: Vec<Pt>,
    /// The selection the lasso was joined to, and how.
    base: Option<Selection>,
    join: Join,
    /// The selection it made: the points belong to it only while it is the selection.
    made: Option<Selection>,
    dragging: Option<usize>,
}

/// A run of nudges by the arrow keys, which is one step: each nudge undoes the last and moves from where the run began.
#[derive(Clone, Debug)]
enum Nudge {
    Pixels { start: Selection, by: (i32, i32), layer: usize, left: Option<Selection>, steps: usize },
    Layer { at: usize, start: (i32, i32), by: (i32, i32), steps: usize },
}

/// The names of the steps made here, as the History panel shows them.
pub fn step_name(name: &str) -> String {
    let known = [
        ("Add mask", tr("Add mask")),
        ("Add mask from selection", tr("Add mask from selection")),
        ("Turn the mask off", tr("Turn the mask off")),
        ("Turn the mask on", tr("Turn the mask on")),
        ("Delete mask", tr("Delete mask")),
        ("Apply mask", tr("Apply mask")),
        ("Copy to a new layer", tr("Copy to a new layer")),
        ("Cut to a new layer", tr("Cut to a new layer")),
        (NUDGE_LAYER, tr("Nudge the layer")),
    ];
    known.iter().find(|(e, _)| *e == name).map_or_else(|| name.to_string(), |(_, t)| t.to_string())
}

/// A lasso's path with the points that hardly change its shape left out (Ramer, Douglas and Peucker), so that there
/// are handles only where it turns.
fn simplified(path: &[Pt], tolerance: f32) -> Vec<Pt> {
    fn keep(path: &[Pt], tolerance: f32, out: &mut Vec<bool>, a: usize, b: usize) {
        if b <= a + 1 {
            return;
        }
        let (p, q) = (path[a], path[b]);
        let (dx, dy) = ((q.0 - p.0) as f32, (q.1 - p.1) as f32);
        let length = (dx * dx + dy * dy).sqrt();
        let distance = |r: Pt| {
            let (rx, ry) = ((r.0 - p.0) as f32, (r.1 - p.1) as f32);
            if length < 0.5 { (rx * rx + ry * ry).sqrt() } else { (rx * dy - ry * dx).abs() / length }
        };
        let (far, d) = (a + 1..b).map(|k| (k, distance(path[k]))).fold((a, -1.0f32), |best, now| if now.1 > best.1 { now } else { best });
        if d > tolerance {
            out[far] = true;
            keep(path, tolerance, out, a, far);
            keep(path, tolerance, out, far, b);
        }
    }
    let mut path: Vec<Pt> = path.to_vec();
    path.dedup();
    if path.len() < 3 {
        return path;
    }
    let mut out = vec![false; path.len()];
    out[0] = true;
    let last = path.len() - 1;
    out[last] = true;
    keep(&path, tolerance, &mut out, 0, last);
    path.into_iter().zip(out).filter(|(_, k)| *k).map(|(p, _)| p).collect()
}

fn join_for(m: Mods) -> Join {
    if m.shift {
        Join::Add
    } else if m.alt {
        Join::Subtract
    } else {
        Join::Replace
    }
}

impl Editor {
    // ---------- Masks ----------

    /// While a mask is painted: the left button's white and the right's black (unless the colours' brightness is
    /// asked for).
    pub(super) fn mask_button_ink(&self, button: Button) -> Option<Ink> {
        (self.page.mask_edited().is_some() && !self.select_aids.mask_brightness).then_some(Ink::Rgb(if button == Button::Left { [255; 3] } else { [0; 3] }))
    }

    fn mask_step(&mut self, done: bool) -> bool {
        if done {
            self.layers_changed();
        }
        done
    }

    pub fn add_mask(&mut self, start: MaskStart) -> bool {
        self.cancel();
        let done = self.page.add_mask(start);
        self.mask_step(done)
    }

    /// A mask that shows what is selected and hides the rest.
    pub fn add_mask_from_selection(&mut self) -> bool {
        self.cancel();
        let Some(s) = self.selection.clone() else { return false };
        let done = self.page.add_mask_from(|x, y| s.contains(x, y));
        self.mask_step(done)
    }

    pub fn set_mask_on(&mut self, on: bool) -> bool {
        self.cancel();
        let done = self.page.set_mask_on(on);
        self.mask_step(done)
    }

    pub fn apply_mask(&mut self) -> bool {
        self.cancel();
        let done = self.page.apply_mask();
        self.mask_step(done)
    }

    pub fn delete_mask(&mut self) -> bool {
        self.cancel();
        let done = self.page.delete_mask();
        self.mask_step(done)
    }

    /// Paints the current layer's mask (true) or its pixels.
    pub fn edit_mask(&mut self, on: bool) {
        self.cancel();
        self.page.masking.edit = on;
        if self.page.masking.show {
            self.refresh_all();
        }
    }

    /// Tints what the current layer's mask hides, or stops.
    pub fn toggle_show_mask(&mut self) {
        self.page.masking.show = !self.page.masking.show;
        self.refresh_all();
    }

    // ---------- Selecting ----------

    /// The magic wand with a tolerance: colours as near the clicked one as it allows, by their distance in Oklab. A
    /// picture of palette colours compares the colours of its indexes. Gives false (doing nothing) when the tolerance
    /// is nought, which the plain wand does exactly.
    pub(super) fn wand_tolerant(&mut self, p: Pt, m: Mods) -> bool {
        let tolerance = self.select_aids.wand_tolerance.min(100);
        if tolerance == 0 {
            return false;
        }
        let (w, h) = (self.page.width, self.page.height);
        if p.0 < 0 || p.1 < 0 || p.0 >= w as i32 || p.1 >= h as i32 {
            return true;
        }
        let grid = Grid::of(&self.page, m.ctrl);
        let palette: Vec<[f32; 3]> = self.page.palette.colours.iter().map(|&c| quantise::oklab(quantise::as_f32(c))).collect();
        let lab = |ink: Option<Ink>| -> Option<[f32; 3]> {
            ink.map(|i| match i {
                Ink::Index(k) => palette.get(usize::from(k)).copied().unwrap_or([0.0; 3]),
                Ink::Rgb(c) => quantise::oklab(quantise::as_f32(c)),
            })
        };
        let labs: Vec<Option<[f32; 3]>> = grid.ink.iter().map(|&i| lab(i)).collect();
        let want = labs[p.1 as usize * w + p.0 as usize];
        let limit = f32::from(tolerance) / 100.0;
        let same = |x: i32, y: i32| match (want, labs[y as usize * w + x as usize]) {
            (None, None) => true,
            (Some(a), Some(b)) => ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() <= limit,
            _ => false,
        };
        let s = if self.wand_contiguous {
            let mut inside = vec![false; w * h];
            for (x, y) in raster::flood(w as i32, h as i32, p, same) {
                inside[y as usize * w + x as usize] = true;
            }
            Selection::from_fn(w, h, |x, y| inside[y as usize * w + x as usize])
        } else {
            Selection::from_fn(w, h, same)
        };
        self.set_selection(s, join_for(m));
        true
    }

    /// Selects the pixels whose colour isn't one of the palette's (true colour and HAM pictures), as the layers paint
    /// them. Gives whether any were.
    pub fn select_not_in_palette(&mut self) -> bool {
        if self.page.is_indexed() {
            return false;
        }
        let flat = flatten::composite_all(&self.page);
        let palette: std::collections::HashSet<Rgb> = self.page.palette.colours.iter().copied().collect();
        let w = self.page.width;
        let s = Selection::from_fn(w, self.page.height, |x, y| {
            let i = y as usize * w + x as usize;
            flat.alpha[i] > 0 && !palette.contains(&flat.rgb[i])
        });
        self.set_selection(s, Join::Replace);
        self.selection.is_some()
    }

    /// Selects the pixels nothing is seen at: clear, or the palette's see-through colour.
    pub fn select_see_through(&mut self) -> bool {
        let flat = flatten::flatten(&self.page);
        let transparent = self.page.palette.transparent;
        let w = self.page.width;
        let s = Selection::from_fn(w, self.page.height, |x, y| {
            let i = y as usize * w + x as usize;
            flat.alpha[i] == 0 || (!flat.index.is_empty() && transparent == Some(flat.index[i]))
        });
        self.set_selection(s, Join::Replace);
        self.selection.is_some()
    }

    /// Selects every pixel the current layer has anything on.
    pub fn select_layer_pixels(&mut self) -> bool {
        let layer = &self.page.layers[self.page.current];
        let s = Selection::from_fn(self.page.width, self.page.height, |x, y| layer.alpha_at(x, y) > 0);
        self.set_selection(s, Join::Replace);
        self.selection.is_some()
    }

    /// The selected pixels of the current layer copied (or cut) to a new layer above it: one step.
    pub fn selection_to_layer(&mut self, cut: bool) -> bool {
        self.cancel();
        let Some(s) = self.selection.clone() else { return false };
        let n = self.page.layers.len() + 1;
        let name = crate::i18n::tf!("Layer {n}");
        // The bottom layer keeps the background colour where pixels were cut, as cutting a brush does.
        let fill = (self.page.current == 0).then_some(Ink::Index(self.bg));
        let done = self.page.selection_to_layer(&s.points(), cut, fill, &name);
        self.mask_step(done)
    }

    // ---------- The lasso's points ----------

    /// A lasso has closed on this path, joined to the selection there was: its points stay draggable.
    pub(super) fn lasso_closed(&mut self, path: &[Pt], join: Join) {
        let base = self.selection.clone();
        let s = Selection::polygon(self.page.width, self.page.height, path);
        self.set_selection(s, join);
        let mut tolerance = 0.75;
        let mut points = simplified(path, tolerance);
        while points.len() > 200 {
            tolerance *= 2.0;
            points = simplified(path, tolerance);
        }
        self.select_aids.lasso = Some(LassoEdit { points, base, join, made: self.selection.clone(), dragging: None });
    }

    /// The lasso's points, while they can be dragged: the lasso is the tool and its selection is still the one made.
    pub fn lasso_points(&self) -> Option<&[Pt]> {
        let l = self.select_aids.lasso.as_ref()?;
        (self.tool == Tool::Select(SelectShape::Lasso) && self.selection == l.made).then_some(l.points.as_slice())
    }

    /// A press: takes one of the lasso's points if it is on one. Any other press ends the lasso's points.
    pub(super) fn lasso_press(&mut self, p: Pt) -> bool {
        let Some(points) = self.lasso_points() else {
            self.select_aids.lasso = None;
            return false;
        };
        let reach = self.snap.max(1);
        let near = points.iter().enumerate().filter(|(_, q)| (q.0 - p.0).abs() <= reach && (q.1 - p.1).abs() <= reach).min_by_key(|(_, q)| (q.0 - p.0).abs() + (q.1 - p.1).abs()).map(|(k, _)| k);
        match (near, &mut self.select_aids.lasso) {
            (Some(k), Some(l)) => {
                l.dragging = Some(k);
                true
            }
            _ => {
                self.select_aids.lasso = None;
                false
            }
        }
    }

    /// The pointer moved with a lasso point held: the point follows it and the selection is made again.
    pub(super) fn lasso_drag(&mut self, p: Pt) -> bool {
        let Some(l) = &mut self.select_aids.lasso else { return false };
        let Some(k) = l.dragging else { return false };
        l.points[k] = p;
        let (points, base, join) = (l.points.clone(), l.base.clone(), l.join);
        self.selection = base;
        let s = Selection::polygon(self.page.width, self.page.height, &points);
        self.set_selection(s, join);
        let made = self.selection.clone();
        if let Some(l) = &mut self.select_aids.lasso {
            l.made = made;
        }
        true
    }

    pub(super) fn lasso_release(&mut self) -> bool {
        match &mut self.select_aids.lasso {
            Some(l) if l.dragging.is_some() => {
                l.dragging = None;
                true
            }
            _ => false,
        }
    }

    // ---------- Nudging ----------

    /// An arrow key: the selection's pixels move by (dx, dy) when there is a selection and a selection tool is in
    /// hand; with nothing selected and Ctrl held, the current layer moves. A run of nudges is one step. Gives whether
    /// anything was nudged (if not, the arrow moves the view as before).
    pub fn nudge(&mut self, dx: i32, dy: i32, ctrl: bool) -> bool {
        if self.busy() {
            return false;
        }
        if self.selection.is_some() && matches!(self.tool, Tool::Select(_)) {
            self.nudge_pixels(dx, dy);
            true
        } else if self.selection.is_none() && ctrl {
            self.nudge_layer(dx, dy);
            true
        } else {
            false
        }
    }

    /// Whether the last step is still the nudge this run made, with nothing changed since.
    fn nudge_continues(&self) -> bool {
        let steps = self.page.undo_names();
        match &self.select_aids.nudge {
            Some(Nudge::Pixels { layer, left, steps: n, .. }) => steps.len() == *n && steps.last() == Some(&tr("Nudge")) && *layer == self.page.current && *left == self.selection,
            Some(Nudge::Layer { at, start, by, steps: n }) => {
                steps.len() == *n && steps.last() == Some(&NUDGE_LAYER) && *at == self.page.current && self.page.layers.get(*at).is_some_and(|l| l.props.offset == (start.0 + by.0, start.1 + by.1))
            }
            None => false,
        }
    }

    fn nudge_pixels(&mut self, dx: i32, dy: i32) {
        let (start, by) = match (self.nudge_continues(), &self.select_aids.nudge) {
            (true, Some(Nudge::Pixels { start, by, .. })) => {
                let run = (start.clone(), *by);
                self.page.undo();
                run
            }
            _ => match &self.selection {
                Some(s) => (s.clone(), (0, 0)),
                None => return,
            },
        };
        let by = (by.0 + dx, by.1 + dy);
        let points = start.points();
        let layer = &self.page.layers[self.page.current];
        let on_mask = self.page.mask_edited().is_some();
        let lifted: Vec<(Pt, Ink, u8)> = points
            .iter()
            .filter_map(|&p| {
                let ink = if on_mask { layer.mask_at(p.0, p.1).map(|g| Ink::Rgb([g; 3])) } else { layer.ink_at(p.0, p.1) };
                // A part-transparent pixel keeps how much of it shows, as well as its colour.
                let coverage = if on_mask { 255 } else { layer.alpha_at(p.0, p.1) };
                ink.map(|i| ((p.0 + by.0, p.1 + by.1), i, coverage))
            })
            .collect();
        let fill = self.page.resolve(Ink::Index(self.bg));
        self.page.begin_stroke(tr("Nudge"));
        match fill {
            Some(ink) if self.page.current == 0 && !on_mask => {
                self.page.plot_all(&points, ink);
            }
            _ => {
                for &(x, y) in &points {
                    self.page.erase(x, y);
                }
            }
        }
        for (p, ink, coverage) in lifted {
            if self.page.plot(p.0, p.1, ink) && coverage < 255 {
                self.page.set_coverage(p.0, p.1, coverage);
            }
        }
        self.page.end_stroke();
        let (w, h) = (self.page.width, self.page.height);
        let moved = Selection::from_fn(w, h, |x, y| start.contains(x - by.0, y - by.1));
        self.selection = (!moved.is_empty()).then_some(moved);
        let steps = self.page.undo_names().len();
        self.select_aids.nudge = Some(Nudge::Pixels { start, by, layer: self.page.current, left: self.selection.clone(), steps });
        self.refresh_all();
        self.touch();
    }

    fn nudge_layer(&mut self, dx: i32, dy: i32) {
        let (start, by) = match (self.nudge_continues(), &self.select_aids.nudge) {
            (true, Some(Nudge::Layer { start, by, .. })) => {
                let run = (*start, *by);
                self.page.undo();
                run
            }
            _ => (self.page.layers[self.page.current].props.offset, (0, 0)),
        };
        let by = (by.0 + dx, by.1 + dy);
        let at = self.page.current;
        self.page.nudge_layer_to(at, (start.0 + by.0, start.1 + by.1));
        let steps = self.page.undo_names().len();
        self.select_aids.nudge = Some(Nudge::Layer { at, start, by, steps });
        self.refresh_all();
        self.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lasso_path_keeps_its_corners_and_drops_the_straight_runs() {
        let mut path: Vec<Pt> = (0..=10).map(|x| (x, 0)).collect();
        path.extend((1..=10).map(|y| (10, y)));
        path.extend((0..10).rev().map(|x| (x, 10)));
        assert_eq!(simplified(&path, 0.75), vec![(0, 0), (10, 0), (10, 10), (0, 10)]);
    }
}

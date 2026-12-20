//! Drawing notes, as quickly for a hundred thousand as for ten. Those too narrow to be told apart are run together, so
//! there are never many more shapes than there are points on the screen.

use super::super::time::View;
use eframe::egui::{Color32, CornerRadius, Mesh, Painter, Rect, Shape, Stroke, StrokeKind, pos2};

/// Narrower than this, notes that touch are drawn as one.
const TINY: f32 = 4.0;
/// With more than this many, their corners aren't rounded: that's slow, and they're too small for it to be seen.
const ROUND: usize = 1500;

pub struct Notes<'a> {
    painter: &'a Painter,
    area: Rect,
    view: View,
    mesh: Mesh,
    /// For each key, a run of tiny notes that may go on.
    runs: Vec<Option<(f32, f32, Color32)>>,
    round: usize,
    /// All that have been drawn, for a test.
    pub shapes: usize,
}

impl<'a> Notes<'a> {
    pub fn new(painter: &'a Painter, area: Rect, view: View) -> Notes<'a> {
        Notes { painter, area, view, mesh: Mesh::default(), runs: vec![None; 128], round: 0, shapes: 0 }
    }

    fn plain(&mut self, rect: Rect, colour: Color32) {
        self.mesh.add_colored_rect(rect, colour);
        self.shapes += 1;
    }

    /// A row's top and bottom on the screen, with a line's room between it and the next.
    fn across(&self, key: u8) -> (f32, f32) {
        let top = self.area.top() + self.view.y(key);
        (top + 0.5, top + (self.view.row - 0.5).max(1.5))
    }

    /// One note, from a tick to another. With an edge, it's drawn as a thing of its own.
    pub fn add(&mut self, from: f64, to: f64, key: u8, fill: Color32, edge: Option<Stroke>) {
        let (top, bottom) = self.across(key);
        if bottom < self.area.top() || top > self.area.bottom() {
            return;
        }
        let wide = self.area.width();
        let (x0, x1) = (self.view.x(from).max(-8.0), self.view.x(to).min(wide + 8.0));
        if x1 < 0.0 || x0 > wide {
            return;
        }
        if x1 - x0 < TINY {
            let x1 = x1.max(x0 + 1.5);
            match &mut self.runs[usize::from(key)] {
                Some((_, end, colour)) if x0 <= *end + 0.75 && *colour == fill => *end = end.max(x1),
                run => {
                    if let Some(done) = run.replace((x0, x1, fill)) {
                        self.run(key, done);
                    }
                }
            }
            return;
        }
        let left = self.area.left();
        let rect = Rect::from_min_max(pos2(left + x0, top), pos2((left + x1 - 1.0).max(left + x0 + 2.0), bottom));
        if self.round < ROUND {
            self.round += 1;
            self.shapes += 1;
            self.painter.rect(rect, CornerRadius::same(2), fill, edge.unwrap_or(Stroke::NONE), StrokeKind::Inside);
        } else if let Some(edge) = edge {
            self.plain(rect, edge.color);
            self.plain(rect.shrink(edge.width.min(rect.height() / 3.0)), fill);
        } else {
            self.plain(rect, fill);
        }
    }

    fn run(&mut self, key: u8, (x0, x1, colour): (f32, f32, Color32)) {
        let (top, bottom) = self.across(key);
        self.plain(Rect::from_min_max(pos2(self.area.left() + x0, top), pos2(self.area.left() + x1, bottom)), colour);
    }

    pub fn finish(mut self) -> usize {
        for key in 0..128u8 {
            if let Some(run) = self.runs[usize::from(key)].take() {
                self.run(key, run);
            }
        }
        if !self.mesh.is_empty() {
            self.painter.add(Shape::mesh(std::mem::take(&mut self.mesh)));
        }
        self.shapes
    }
}

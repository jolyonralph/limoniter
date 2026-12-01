//! The drawing aids of Paint that don't draw anything themselves: the grid that points snap to, and symmetry,
//! which says where the copies of a point go. They are plain data and functions of points, so they can be tested
//! with no screen.

use super::editor::{Button, Paint};
use super::page::Rect;
use super::raster::Pt;
use super::text::FontSpec;

/// The most points a symmetry may have (Deluxe Paint's own limit).
pub const MOST_ORDER: i32 = 40;
/// The most copies a tile symmetry makes, so that a tiny tile on a big page can't make drawing crawl.
const MOST_TILES: usize = 4096;

// ---------- The grid ----------

/// Which pattern a grid makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridKind {
    /// Rows and columns of squares (or rectangles).
    #[default]
    Square,
    /// The 2:1 isometric grid of pixel art: diagonal lines that rise one pixel for every two across.
    Isometric,
}

/// A grid of points a cell wide and high, starting from an offset. Showing it draws its lines; with snapping on,
/// every point a tool is given is moved to the nearest grid point. The two are separate, so the lines can stay in
/// view while points go where they are put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// Snapping: points move to the grid.
    pub on: bool,
    /// Whether the grid's lines are drawn.
    pub show: bool,
    pub kind: GridKind,
    pub w: i32,
    pub h: i32,
    pub x: i32,
    pub y: i32,
}

impl Default for Grid {
    fn default() -> Self {
        Grid { on: false, show: false, kind: GridKind::Square, w: 8, h: 8, x: 0, y: 0 }
    }
}

fn nearest_multiple(v: i32, step: i32, from: i32) -> i32 {
    let step = step.max(1);
    from + (v - from + step / 2).div_euclid(step) * step
}

impl Grid {
    /// The point moved to the nearest grid point (unchanged with the grid off).
    pub fn snap(&self, p: Pt) -> Pt {
        if !self.on {
            return p;
        }
        match self.kind {
            GridKind::Square => (nearest_multiple(p.0, self.w, self.x), nearest_multiple(p.1, self.h, self.y)),
            GridKind::Isometric => self.snap_isometric(p),
        }
    }

    /// The steps across and down between the lattice points of an isometric grid: half a diamond's width, and half
    /// its height (which is half its width, so that the lines rise one for every two across).
    pub fn iso_steps(&self) -> (i32, i32) {
        ((self.w / 2).max(1), (self.w / 4).max(1))
    }

    /// The nearest corner of a diamond. The lattice points are `x + i*hx`, `y + j*hy` with i + j even, so of the four
    /// lattice-box corners around the point, the two with the right parity are tried and the nearer one taken.
    fn snap_isometric(&self, p: Pt) -> Pt {
        let (hx, hy) = self.iso_steps();
        let (i0, j0) = ((p.0 - self.x).div_euclid(hx), (p.1 - self.y).div_euclid(hy));
        let mut best = (i64::MAX, p);
        for (i, j) in [(i0, j0), (i0 + 1, j0), (i0, j0 + 1), (i0 + 1, j0 + 1)] {
            if (i + j).rem_euclid(2) != 0 {
                continue;
            }
            let q = (self.x + i * hx, self.y + j * hy);
            let d = i64::from(q.0 - p.0).pow(2) + i64::from(q.1 - p.1).pow(2);
            if d < best.0 {
                best = (d, q);
            }
        }
        best.1
    }

    /// The segments of an isometric grid's lines across a page `pw` by `ph`, clipped to it, as page coordinates.
    pub fn iso_lines(&self, pw: i32, ph: i32) -> Vec<((f32, f32), (f32, f32))> {
        let (hx, hy) = self.iso_steps();
        let (hx, hy, ox, oy) = (hx as f32, hy as f32, self.x as f32, self.y as f32);
        let (pw, ph) = (pw as f32, ph as f32);
        let mut out = Vec::new();
        for s in [1.0f32, -1.0] {
            // A line of this family is where (x - ox)/hx - s*(y - oy)/hy is an even whole number c.
            let value = |x: f32, y: f32| (x - ox) / hx - s * (y - oy) / hy;
            let corners = [value(0.0, 0.0), value(pw, 0.0), value(0.0, ph), value(pw, ph)];
            let (lo, hi) = (corners.iter().cloned().fold(f32::MAX, f32::min), corners.iter().cloned().fold(f32::MIN, f32::max));
            let mut c = (lo / 2.0).ceil() * 2.0;
            let mut n = 0;
            while c <= hi && n < MOST_LINES {
                // y as x runs across the page, then clipped to the page's top and bottom.
                let at = |x: f32| oy + s * hy * ((x - ox) / hx - c);
                if let Some(seg) = clip_segment((0.0, at(0.0)), (pw, at(pw)), ph) {
                    out.push(seg);
                }
                c += 2.0;
                n += 1;
            }
        }
        out
    }

    /// The grid sized by dragging one cell out from `from` to `to` (a cell is at least a pixel each way), with its
    /// offset where the drag began.
    pub fn sized_by_drag(&self, from: Pt, to: Pt) -> Grid {
        let w = (to.0 - from.0).abs().max(1);
        let h = (to.1 - from.1).abs().max(1);
        Grid { w, h, x: from.0.rem_euclid(w), y: from.1.rem_euclid(h), ..*self }
    }

    /// The columns of the grid's lines that fall in `from..to`.
    pub fn columns(&self, from: i32, to: i32) -> Vec<i32> {
        lines(from, to, self.w.max(1), self.x)
    }

    pub fn rows(&self, from: i32, to: i32) -> Vec<i32> {
        lines(from, to, self.h.max(1), self.y)
    }
}

/// The most diagonal lines drawn in one family, so that a tiny cell on a big page can't make drawing crawl.
const MOST_LINES: usize = 4096;

/// The part of a segment (whose ends are at the page's left and right edges) that lies between the page's top (0)
/// and bottom (`ph`), if any.
fn clip_segment(a: (f32, f32), b: (f32, f32), ph: f32) -> Option<((f32, f32), (f32, f32))> {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    let dy = b.1 - a.1;
    for (p, q) in [(-dy, a.1), (dy, ph - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    if t0 >= t1 {
        return None;
    }
    let at = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + dy * t);
    Some((at(t0), at(t1)))
}

fn lines(from: i32, to: i32, step: i32, offset: i32) -> Vec<i32> {
    let first = offset + (from - offset).div_euclid(step) * step;
    let mut out = Vec::new();
    let mut at = if first < from { first + step } else { first };
    while at < to {
        out.push(at);
        at += step;
    }
    out
}

// ---------- Symmetry ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Copies turned about a centre.
    Point,
    /// One cell repeated across the page.
    Tile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symmetry {
    pub on: bool,
    pub kind: Kind,
    /// Point symmetry also turns over each copy, as in a mirror (twice as many copies).
    pub mirror: bool,
    /// How many points a point symmetry has (1 to 40).
    pub order: i32,
    pub centre: Pt,
    pub tile_w: i32,
    pub tile_h: i32,
}

impl Symmetry {
    pub fn new(page_w: i32, page_h: i32) -> Symmetry {
        Symmetry { on: false, kind: Kind::Point, mirror: false, order: 6, centre: (page_w / 2, page_h / 2), tile_w: (page_w / 4).max(1), tile_h: (page_h / 4).max(1) }
    }

    /// How many copies there are of a point, the point itself included.
    pub fn copies(&self) -> usize {
        if !self.on {
            1
        } else if self.kind == Kind::Point {
            self.order.clamp(1, MOST_ORDER) as usize * if self.mirror { 2 } else { 1 }
        } else {
            1
        }
    }

    /// Every way a point is carried to its copies, the first being the point itself. For a tile symmetry the copies
    /// are shifts that put the point into each cell of a page this big, so they depend on where the point is.
    pub fn images(&self, anchor: Pt, page: (i32, i32)) -> Vec<Image> {
        if !self.on {
            return vec![Image::Same];
        }
        match self.kind {
            Kind::Point => {
                let n = self.order.clamp(1, MOST_ORDER);
                let mut out = Vec::new();
                for mirror in if self.mirror { vec![false, true] } else { vec![false] } {
                    for k in 0..n {
                        out.push(Image::Turn { centre: self.centre, k, n, mirror });
                    }
                }
                out
            }
            Kind::Tile => {
                let (tw, th) = (self.tile_w.max(1), self.tile_h.max(1));
                let xs = shifts(anchor.0, tw, page.0);
                let ys = shifts(anchor.1, th, page.1);
                let mut out = vec![Image::Same];
                'all: for &dx in &xs {
                    for &dy in &ys {
                        if (dx, dy) != (0, 0) {
                            out.push(Image::Shift(dx, dy));
                            if out.len() >= MOST_TILES {
                                break 'all;
                            }
                        }
                    }
                }
                out
            }
        }
    }
}

/// The shifts that carry `at` to the same place in each cell of a page `limit` wide.
fn shifts(at: i32, cell: i32, limit: i32) -> Vec<i32> {
    let home = at.rem_euclid(cell);
    (0..).map(|j| home + j * cell).take_while(|&x| x < limit.max(1)).map(|x| x - at).collect()
}

/// One way of carrying a point to a copy of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Image {
    Same,
    /// Turned `k` of `n` whole turns about the centre, after being turned over first when `mirror`.
    Turn { centre: Pt, k: i32, n: i32, mirror: bool },
    Shift(i32, i32),
}

impl Image {
    pub fn at(&self, p: Pt) -> Pt {
        match *self {
            Image::Same => p,
            Image::Shift(dx, dy) => (p.0 + dx, p.1 + dy),
            Image::Turn { centre, k, n, mirror } => {
                let (mut dx, dy) = (f64::from(p.0 - centre.0), f64::from(p.1 - centre.1));
                if mirror {
                    dx = -dx;
                }
                let (sin, cos) = (std::f64::consts::TAU * f64::from(k) / f64::from(n)).sin_cos();
                (centre.0 + (dx * cos - dy * sin).round() as i32, centre.1 + (dx * sin + dy * cos).round() as i32)
            }
        }
    }

    /// How far a shape's own turning is carried round by this copy, in degrees.
    pub fn degrees(&self, shape: f32) -> f32 {
        match *self {
            Image::Turn { k, n, mirror, .. } => {
                let turn = 360.0 * k as f32 / n as f32;
                if mirror { -shape + turn } else { shape + turn }
            }
            _ => shape,
        }
    }
}

// ---------- The state the editor keeps for them ----------

/// Where grid adjusting has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjust {
    Off,
    /// Waiting for a press on the page, which is where a cell's corner goes.
    Waiting,
    /// A cell being dragged out, from here to there.
    Dragging(Pt, Pt),
}

/// Text being typed on the page, before it is pixels.
#[derive(Clone, Debug)]
pub struct TextEdit {
    /// Where the text's top left corner is.
    pub at: Pt,
    pub text: String,
    /// The caret's place as a number of characters from the start.
    pub caret: usize,
    pub button: Button,
    /// The pixels the text comes to, as they will go on the layer.
    pub paint: Paint,
    /// The part of the page it covers, for hitting it with the pointer.
    pub bounds: Rect,
    /// The caret's left, top and height on the page.
    pub caret_at: (i32, i32, i32),
}

/// An ellipse just drawn, which can still be turned by its handle until something else is done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turned {
    pub button: Button,
    pub centre: Pt,
    pub rx: i32,
    pub ry: i32,
    pub angle: f32,
    /// The picture's revision just after it was drawn: when that has moved on, it can't be turned any more.
    pub revision: u64,
}

pub struct Aids {
    pub grid: Grid,
    pub adjust: Adjust,
    pub symmetry: Symmetry,
    /// The next press on the page places the symmetry's centre.
    pub placing: bool,
    pub font: FontSpec,
    pub text: Option<TextEdit>,
    /// Dragging the text about: where in it the pointer holds it.
    pub text_drag: Option<(i32, i32)>,
    pub last_ellipse: Option<Turned>,
    /// Turn an ellipse as Deluxe Paint does: by moving the mouse after setting its size, and a click to set it.
    pub turn_live: bool,
}

impl Aids {
    pub fn new(page_w: i32, page_h: i32) -> Aids {
        Aids { grid: Grid::default(), adjust: Adjust::Off, symmetry: Symmetry::new(page_w, page_h), placing: false, font: FontSpec::default(), text: None, text_drag: None, last_ellipse: None, turn_live: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn a_grid_moves_points_to_the_nearest_crossing() {
        let g = Grid { on: true, w: 10, h: 8, x: 3, y: 0, ..Grid::default() };
        assert_eq!(g.snap((12, 3)), (13, 0));
        assert_eq!(g.snap((7, 5)), (3, 8));
        assert_eq!(g.snap((-1, -5)), (3, -8), "and to the left of the page, too");
        assert_eq!(Grid { on: false, ..g }.snap((12, 3)), (12, 3), "off, it leaves points alone");
    }

    #[test]
    fn an_isometric_grid_snaps_to_the_corners_of_its_diamonds() {
        let g = Grid { on: true, kind: GridKind::Isometric, w: 16, x: 2, y: 1, ..Grid::default() };
        let (hx, hy) = g.iso_steps();
        assert_eq!((hx, hy), (8, 4));
        for x in -20..60 {
            for y in -20..40 {
                let (qx, qy) = g.snap((x, y));
                assert_eq!((qx - g.x).rem_euclid(hx), 0, "{x},{y}");
                assert_eq!((qy - g.y).rem_euclid(hy), 0, "{x},{y}");
                let (i, j) = ((qx - g.x).div_euclid(hx), (qy - g.y).div_euclid(hy));
                assert_eq!((i + j).rem_euclid(2), 0, "{x},{y} must land on a diamond corner, not an edge middle");
                assert_eq!(g.snap((qx, qy)), (qx, qy), "a corner stays put");
            }
        }
        assert_eq!(g.snap((2, 1)), (2, 1));
        assert_eq!(g.snap((10, 5)), (10, 5), "one step across and down is a corner too");
        assert_eq!(g.snap((11, 2)), (10, 5), "the nearest corner, not the nearest edge middle");
    }

    #[test]
    fn the_isometric_lines_rise_one_for_every_two_across_and_stay_on_the_page() {
        let g = Grid { kind: GridKind::Isometric, w: 16, ..Grid::default() };
        let lines = g.iso_lines(64, 32);
        assert!(!lines.is_empty());
        for ((x0, y0), (x1, y1)) in &lines {
            assert!((-0.01..=64.01).contains(x0) && (-0.01..=64.01).contains(x1));
            assert!((-0.01..=32.01).contains(y0) && (-0.01..=32.01).contains(y1));
            assert!(((y1 - y0).abs() * 2.0 - (x1 - x0).abs()).abs() < 0.05, "slope 1:2");
        }
        assert!(lines.iter().any(|((_, y0), (_, y1))| y1 > y0) && lines.iter().any(|((_, y0), (_, y1))| y1 < y0), "both families");
    }

    #[test]
    fn dragging_a_cell_sets_its_size_and_where_the_grid_starts() {
        let g = Grid::default().sized_by_drag((13, 21), (23, 29));
        assert_eq!((g.w, g.h, g.x, g.y), (10, 8, 3, 5));
        assert_eq!(g.snap((13, 21)), (13, 21), "the dragged corner is a grid point");
        assert_eq!(g.columns(0, 40), vec![3, 13, 23, 33]);
        assert_eq!(g.rows(0, 20), vec![5, 13]);
    }

    #[test]
    fn point_symmetry_of_order_six_makes_six_copies_and_mirror_twelve() {
        let mut s = Symmetry::new(100, 100);
        s.on = true;
        s.centre = (50, 50);
        s.order = 6;
        let copies = |s: &Symmetry, p: Pt| -> BTreeSet<Pt> { s.images(p, (100, 100)).iter().map(|i| i.at(p)).collect() };
        assert_eq!(copies(&s, (80, 50)).len(), 6);
        assert_eq!(s.copies(), 6);
        s.mirror = true;
        assert_eq!(copies(&s, (80, 40)).len(), 12);
        assert_eq!(s.copies(), 12);
        // The point itself is the first copy; the mirror of a point on the axis is itself.
        assert_eq!(s.images((80, 40), (100, 100))[0].at((80, 40)), (80, 40));
        s.order = 4;
        s.mirror = false;
        assert_eq!(copies(&s, (60, 50)), [(60, 50), (50, 60), (40, 50), (50, 40)].into_iter().collect());
    }

    #[test]
    fn a_tile_symmetry_puts_a_point_in_every_cell_of_the_page() {
        let mut s = Symmetry::new(40, 30);
        s.on = true;
        s.kind = Kind::Tile;
        s.tile_w = 10;
        s.tile_h = 10;
        let p = (13, 4);
        let at: BTreeSet<Pt> = s.images(p, (40, 30)).iter().map(|i| i.at(p)).collect();
        assert_eq!(at.len(), 4 * 3);
        assert!(at.contains(&(3, 4)) && at.contains(&(33, 24)) && at.contains(&p));
        assert!(at.iter().all(|&(x, y)| x % 10 == 3 && y % 10 == 4));
        // With the symmetry off there's only the point.
        s.on = false;
        assert_eq!(s.images(p, (40, 30)), vec![Image::Same]);
    }
}

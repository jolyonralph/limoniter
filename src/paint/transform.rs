//! Free transform: a brush (or the pixels of a selection, lifted) held over the picture with handles to move, scale,
//! rotate and skew it, placed with Enter. The pixels are only ever picked, never blended: the result of any
//! transform is the nearest-neighbour brush `CBrush::transform` makes, so pixels stay pixels.

use super::brush::CBrush;
use super::page::Rect;
use super::raster::Pt;

/// What a handle does when it is dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// The inside: moves it.
    Move,
    /// A corner: scales (Shift keeps the shape): 0 top left, 1 top right, 2 bottom left, 3 bottom right.
    Corner(u8),
    /// A side's middle: scales one way, or with Ctrl on the top or bottom skews: 0 top, 1 right, 2 bottom, 3 left.
    Edge(u8),
    /// The knob above the top: turns it (Shift in steps of 15 degrees).
    Rotate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Params {
    origin: (f32, f32),
    sx: f32,
    sy: f32,
    angle: f32,
    skew: f32,
}

#[derive(Clone, Debug)]
struct Drag {
    handle: Handle,
    from: (f32, f32),
    start: Params,
    ctrl: bool,
    shift: bool,
    /// A move with Shift held keeps to the way it first went: true across, false up and down.
    axis: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct Floating {
    /// The brush as it was when the transform began.
    pub src: CBrush,
    /// Where the brush's handle pixel sits on the page.
    pub origin: (f32, f32),
    pub sx: f32,
    pub sy: f32,
    /// Degrees, clockwise.
    pub angle: f32,
    /// Pixels slid sideways for each pixel down.
    pub skew: f32,
    /// The pixels came out of the picture (a selection): placing puts them back, cancelling does too.
    pub lifted: bool,
    drag: Option<Drag>,
}

fn matrix(p: &Params) -> [f32; 4] {
    let (s, c) = p.angle.to_radians().sin_cos();
    [c * p.sx, c * p.skew * p.sy - s * p.sy, s * p.sx, s * p.skew * p.sy + c * p.sy]
}

/// Rotation and skew without the scale: (x, y) goes to (c x + (c k - s) y, s x + (s k + c) y).
fn base(p: &Params) -> [f32; 4] {
    let (s, c) = p.angle.to_radians().sin_cos();
    [c, c * p.skew - s, s, s * p.skew + c]
}

fn apply(m: [f32; 4], v: (f32, f32)) -> (f32, f32) {
    (m[0] * v.0 + m[1] * v.1, m[2] * v.0 + m[3] * v.1)
}

/// The inverse of `base`, whose determinant is 1.
fn base_inverse(p: &Params, v: (f32, f32)) -> (f32, f32) {
    let b = base(p);
    (b[3] * v.0 - b[1] * v.1, -b[2] * v.0 + b[0] * v.1)
}

fn at_least(v: f32) -> f32 {
    if v.abs() < 0.05 { 0.05f32.copysign(if v == 0.0 { 1.0 } else { v }) } else { v }
}

impl Floating {
    /// The brush held with its handle at `origin`.
    pub fn new(src: CBrush, origin: Pt, lifted: bool) -> Floating {
        Floating { src, origin: (origin.0 as f32, origin.1 as f32), sx: 1.0, sy: 1.0, angle: 0.0, skew: 0.0, lifted, drag: None }
    }

    fn params(&self) -> Params {
        Params { origin: self.origin, sx: self.sx, sy: self.sy, angle: self.angle, skew: self.skew }
    }

    fn set(&mut self, p: Params) {
        self.origin = p.origin;
        self.sx = p.sx;
        self.sy = p.sy;
        self.angle = p.angle;
        self.skew = p.skew;
    }

    /// Nothing changed yet.
    pub fn is_plain(&self) -> bool {
        (self.sx, self.sy, self.angle, self.skew) == (1.0, 1.0, 0.0, 0.0)
    }

    /// The transformed brush, and the page pixel its handle goes on.
    pub fn result(&self) -> (CBrush, Pt) {
        let out = if self.is_plain() { self.src.clone() } else { self.src.transform(matrix(&self.params())) };
        (out, (self.origin.0.round() as i32, self.origin.1.round() as i32))
    }

    /// The page rectangle the result covers.
    pub fn bounds(&self) -> Rect {
        let (b, at) = self.result();
        b.rect_at(at)
    }

    /// The edges of the box in the brush's own frame, from the handle pixel's middle.
    fn box_local(&self) -> (f32, f32, f32, f32) {
        let (hx, hy) = (self.src.handle.0 as f32, self.src.handle.1 as f32);
        (-hx - 0.5, -hy - 0.5, self.src.width as f32 - hx - 0.5, self.src.height as f32 - hy - 0.5)
    }

    fn to_page(&self, p: &Params, local: (f32, f32)) -> (f32, f32) {
        let v = apply(matrix(p), local);
        (p.origin.0 + v.0, p.origin.1 + v.1)
    }

    /// The corners of the box on the page: top left, top right, bottom left, bottom right.
    pub fn corners(&self) -> [(f32, f32); 4] {
        let (x0, y0, x1, y1) = self.box_local();
        let p = self.params();
        [self.to_page(&p, (x0, y0)), self.to_page(&p, (x1, y0)), self.to_page(&p, (x0, y1)), self.to_page(&p, (x1, y1))]
    }

    fn mid(&self, edge: u8) -> (f32, f32) {
        let (x0, y0, x1, y1) = self.box_local();
        let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let local = match edge {
            0 => (xm, y0),
            1 => (x1, ym),
            2 => (xm, y1),
            _ => (x0, ym),
        };
        self.to_page(&self.params(), local)
    }

    /// Where a handle is on the page. The rotate knob is a little way out beyond the top.
    pub fn handle_at(&self, handle: Handle) -> (f32, f32) {
        let c = self.corners();
        match handle {
            Handle::Corner(i) => c[usize::from(i) & 3],
            Handle::Edge(i) => self.mid(i),
            Handle::Move => ((c[0].0 + c[3].0) / 2.0, (c[0].1 + c[3].1) / 2.0),
            Handle::Rotate => {
                let top = self.mid(0);
                let centre = self.handle_at(Handle::Move);
                let (dx, dy) = (top.0 - centre.0, top.1 - centre.1);
                let len = (dx * dx + dy * dy).sqrt().max(1e-3);
                let out = 3.0 + (self.src.height as f32 * 0.15).min(6.0);
                (top.0 + dx / len * out, top.1 + dy / len * out)
            }
        }
    }

    /// Every handle that can be grabbed.
    pub fn handles(&self) -> Vec<(Handle, (f32, f32))> {
        let mut all: Vec<Handle> = (0..4).map(Handle::Corner).chain((0..4).map(Handle::Edge)).collect();
        all.push(Handle::Rotate);
        all.into_iter().map(|h| (h, self.handle_at(h))).collect()
    }

    /// The handle at a page point (within `radius` pixels), or the inside for moving.
    pub fn hit(&self, p: (f32, f32), radius: f32) -> Option<Handle> {
        for (h, at) in self.handles() {
            if (at.0 - p.0).powi(2) + (at.1 - p.1).powi(2) <= radius * radius {
                return Some(h);
            }
        }
        let local = base_inverse(&self.params(), (p.0 - self.origin.0, p.1 - self.origin.1));
        let (x0, y0, x1, y1) = self.box_local();
        let inside = |v: (f32, f32)| {
            let (u, w) = (v.0 / at_least(self.sx), v.1 / at_least(self.sy));
            u >= x0 && u <= x1 && w >= y0 && w <= y1
        };
        inside(local).then_some(Handle::Move)
    }

    pub fn begin_drag(&mut self, handle: Handle, at: (f32, f32), ctrl: bool, shift: bool) {
        self.drag = Some(Drag { handle, from: at, start: self.params(), ctrl, shift, axis: None });
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    /// The pointer is at `at` with a handle held.
    pub fn drag_to(&mut self, at: (f32, f32)) {
        let Some(d) = self.drag.clone() else { return };
        let s = d.start;
        let mut now = s;
        match d.handle {
            Handle::Move => {
                let (mut dx, mut dy) = (at.0 - d.from.0, at.1 - d.from.1);
                if d.shift {
                    let axis = d.axis.or_else(|| (dx.abs().max(dy.abs()) >= 1.0).then_some(dx.abs() >= dy.abs()));
                    match axis {
                        Some(true) => dy = 0.0,
                        Some(false) => dx = 0.0,
                        None => (dx, dy) = (0.0, 0.0),
                    }
                    if let Some(held) = &mut self.drag {
                        held.axis = axis;
                    }
                }
                now.origin = (s.origin.0 + dx, s.origin.1 + dy);
            }
            Handle::Rotate => {
                let a0 = (d.from.1 - s.origin.1).atan2(d.from.0 - s.origin.0);
                let a1 = (at.1 - s.origin.1).atan2(at.0 - s.origin.0);
                let mut angle = s.angle + (a1 - a0).to_degrees();
                if d.shift {
                    angle = (angle / 15.0).round() * 15.0;
                }
                now.angle = angle.rem_euclid(360.0);
                if now.angle > 180.0 {
                    now.angle -= 360.0;
                }
            }
            Handle::Corner(i) | Handle::Edge(i) => {
                let (x0, y0, x1, y1) = self.box_local();
                let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let corner = matches!(d.handle, Handle::Corner(_));
                // The handle's place in the unscaled box, and the opposite place, which stays where it is.
                let (grab, fixed) = if corner {
                    let (gx, gy) = (if i & 1 == 0 { x0 } else { x1 }, if i & 2 == 0 { y0 } else { y1 });
                    ((gx, gy), (x0 + x1 - gx, y0 + y1 - gy))
                } else {
                    match i & 3 {
                        0 => ((xm, y0), (xm, y1)),
                        1 => ((x1, ym), (x0, ym)),
                        2 => ((xm, y1), (xm, y0)),
                        _ => ((x0, ym), (x1, ym)),
                    }
                };
                let anchor_page = {
                    let v = apply(matrix(&s), fixed);
                    (s.origin.0 + v.0, s.origin.1 + v.1)
                };
                if d.ctrl && !corner && i & 1 == 0 {
                    // Skew: the grabbed edge slides along its own direction while the other stays.
                    let delta = base_inverse(&s, (at.0 - d.from.0, at.1 - d.from.1));
                    let gap = s.sy * (grab.1 - fixed.1);
                    if gap.abs() > 1e-3 {
                        now.skew = s.skew + delta.0 / gap;
                    }
                } else {
                    let rel = base_inverse(&s, (at.0 - anchor_page.0, at.1 - anchor_page.1));
                    let (dx, dy) = (grab.0 - fixed.0, grab.1 - fixed.1);
                    let (mut nx, mut ny) = (s.sx, s.sy);
                    if dx.abs() > 1e-3 && (corner || i & 1 == 1) {
                        nx = at_least(rel.0 / dx);
                    }
                    if dy.abs() > 1e-3 && (corner || i & 1 == 0) {
                        ny = at_least(rel.1 / dy);
                    }
                    if d.shift && corner {
                        let m = (nx.abs() + ny.abs()) / 2.0;
                        nx = m.copysign(nx);
                        ny = m.copysign(ny);
                    }
                    now.sx = nx;
                    now.sy = ny;
                }
                // The other side stays where it was.
                let v = apply(matrix(&now), fixed);
                now.origin = (anchor_page.0 - v.0, anchor_page.1 - v.1);
            }
        }
        self.set(now);
    }

    /// Moves it by whole pixels.
    pub fn nudge(&mut self, dx: i32, dy: i32) {
        self.origin = (self.origin.0 + dx as f32, self.origin.1 + dy as f32);
    }

    /// Scale, rotate and skew set directly (a person typing or a test).
    pub fn set_transform(&mut self, sx: f32, sy: f32, angle: f32, skew: f32) {
        self.sx = at_least(sx);
        self.sy = at_least(sy);
        self.angle = angle;
        self.skew = skew;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::page::Ink;

    fn block(w: i32, h: i32) -> CBrush {
        CBrush::new(w, h, Ink::Index(3))
    }

    #[test]
    fn untouched_the_result_is_the_brush_where_it_was() {
        let f = Floating::new(block(6, 4), (10, 10), false);
        let (b, at) = f.result();
        assert_eq!(b, block(6, 4));
        assert_eq!(at, (10, 10));
        assert_eq!(f.bounds(), Rect::new(10 - 2, 10 - 1, 10 - 2 + 6, 10 - 1 + 4));
    }

    #[test]
    fn scaling_lands_on_the_size_asked_for() {
        let mut f = Floating::new(block(6, 4), (20, 20), false);
        f.set_transform(2.0, 0.5, 0.0, 0.0);
        let (b, _) = f.result();
        assert_eq!((b.width, b.height), (12, 2));
        let mut g = Floating::new(block(6, 4), (20, 20), false);
        g.set_transform(-1.0, 1.0, 0.0, 0.0);
        assert_eq!(g.result().0, block(6, 4).flip_x(), "a negative scale is a flip");
    }

    #[test]
    fn rotating_by_ninety_swaps_the_sides_about_the_handle() {
        let mut b = block(5, 3);
        b.handle = (2, 1);
        let mut f = Floating::new(b, (20, 20), false);
        f.set_transform(1.0, 1.0, 90.0, 0.0);
        let (r, at) = f.result();
        assert_eq!((r.width, r.height), (3, 5));
        assert_eq!(f.bounds(), Rect::new(19, 18, 22, 23));
        assert_eq!(at, (20, 20));
    }

    #[test]
    fn dragging_a_corner_scales_with_the_opposite_corner_fixed() {
        let mut f = Floating::new(block(8, 8), (20, 20), false);
        let before = f.corners();
        // The bottom right corner of the box is at (23.5, 23.5); pull it to (31.5, 27.5).
        f.begin_drag(Handle::Corner(3), before[3], false, false);
        f.drag_to((before[3].0 + 8.0, before[3].1 + 4.0));
        f.end_drag();
        let c = f.corners();
        assert!((c[0].0 - before[0].0).abs() < 1e-3 && (c[0].1 - before[0].1).abs() < 1e-3, "the top left stays");
        assert!((c[3].0 - (before[3].0 + 8.0)).abs() < 1e-3);
        assert!((c[3].1 - (before[3].1 + 4.0)).abs() < 1e-3);
        assert_eq!((f.sx, f.sy), (2.0, 1.5));
        assert_eq!((f.result().0.width, f.result().0.height), (16, 12));
    }

    #[test]
    fn shift_keeps_the_shape_when_scaling() {
        let mut f = Floating::new(block(8, 8), (20, 20), false);
        let c = f.corners();
        f.begin_drag(Handle::Corner(3), c[3], false, true);
        f.drag_to((c[3].0 + 8.0, c[3].1 + 0.0));
        assert!((f.sx - f.sy).abs() < 1e-4);
    }

    #[test]
    fn an_edge_scales_one_way_only() {
        let mut f = Floating::new(block(8, 8), (20, 20), false);
        let right = f.handle_at(Handle::Edge(1));
        f.begin_drag(Handle::Edge(1), right, false, false);
        f.drag_to((right.0 + 8.0, right.1 + 5.0));
        assert_eq!((f.sx, f.sy), (2.0, 1.0));
        assert_eq!(f.result().0.width, 16);
    }

    #[test]
    fn the_rotate_knob_turns_by_the_angle_the_pointer_moves() {
        let mut f = Floating::new(block(8, 8), (20, 20), false);
        let knob = f.handle_at(Handle::Rotate);
        assert!(knob.1 < f.corners()[0].1, "above the box");
        f.begin_drag(Handle::Rotate, (30.0, 20.0), false, false);
        f.drag_to((20.0, 30.0));
        assert!((f.angle - 90.0).abs() < 0.01, "a quarter turn clockwise: {}", f.angle);
        f.begin_drag(Handle::Rotate, (30.0, 20.0), false, true);
        f.drag_to((30.0, 24.0));
        assert_eq!(f.angle % 15.0, 0.0, "shift snaps to 15 degrees");
    }

    #[test]
    fn a_move_with_shift_keeps_to_the_way_it_first_went() {
        let mut f = Floating::new(block(8, 8), (20, 20), false);
        f.begin_drag(Handle::Move, (20.0, 20.0), false, true);
        f.drag_to((24.0, 21.0));
        f.drag_to((26.0, 30.0));
        assert_eq!(f.result().1, (26, 20), "it went across first, so it stays across");
        f.end_drag();
        f.begin_drag(Handle::Move, (26.0, 20.0), false, true);
        f.drag_to((26.5, 25.0));
        f.drag_to((40.0, 27.0));
        assert_eq!(f.result().1, (26, 27), "down first, so down only");
    }

    #[test]
    fn moving_and_skewing() {
        let mut f = Floating::new(block(8, 8), (20, 20), false);
        f.begin_drag(Handle::Move, (20.0, 20.0), false, false);
        f.drag_to((25.0, 18.0));
        f.end_drag();
        assert_eq!(f.result().1, (25, 18));
        // Ctrl on the bottom edge slides it sideways by the drag, the top staying.
        let mut g = Floating::new(block(8, 8), (20, 20), false);
        let top_before = g.handle_at(Handle::Edge(0));
        let bottom = g.handle_at(Handle::Edge(2));
        g.begin_drag(Handle::Edge(2), bottom, true, false);
        g.drag_to((bottom.0 + 4.0, bottom.1));
        let (top, bottom_now) = (g.handle_at(Handle::Edge(0)), g.handle_at(Handle::Edge(2)));
        assert!((top.0 - top_before.0).abs() < 1e-3 && (top.1 - top_before.1).abs() < 1e-3);
        assert!((bottom_now.0 - (bottom.0 + 4.0)).abs() < 1e-3, "{bottom_now:?}");
        assert_eq!(g.skew, 0.5);
    }

    #[test]
    fn a_point_in_the_box_moves_it_and_a_handle_wins_near_it() {
        let f = Floating::new(block(8, 8), (20, 20), false);
        assert_eq!(f.hit((20.0, 20.0), 1.5), Some(Handle::Move));
        let c = f.corners()[0];
        assert_eq!(f.hit((c.0 + 0.5, c.1 + 0.5), 1.5), Some(Handle::Corner(0)));
        assert_eq!(f.hit((60.0, 60.0), 1.5), None);
    }
}

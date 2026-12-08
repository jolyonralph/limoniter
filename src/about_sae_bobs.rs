//! Vector bobs for the hidden About intro (see `about_sae`): red balls placed on the points of a 3D shape (a cube, a sphere, a torus, the letters SAE), turned,
//! squeezed into perspective and drawn back to front, each at the size its distance gives it. Each ball has four
//! drawings, lit from the upper left, the upper right, the left and the top; the one drawn is the one whose light
//! best matches how the scene's light falls on that ball's part of the shape.
//!
//! Shapes have the same number of points, so one turns into the next by moving each ball along its own path.

use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec3 {
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Vec3) -> Vec3 {
        v(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalised(self) -> Vec3 {
        let l = self.length();
        if l < 1e-6 { v(0.0, 0.0, 1.0) } else { self * (1.0 / l) }
    }

    pub fn lerp(self, to: Vec3, t: f32) -> Vec3 {
        self + (to - self) * t
    }
}

impl std::ops::Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        v(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        v(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl std::ops::Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        v(self.x * s, self.y * s, self.z * s)
    }
}

/// A ball on a shape: where it is (in a space about 2 across, y up, z towards whoever's watching) and which way
/// the shape's surface faces there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ball {
    pub at: Vec3,
    pub normal: Vec3,
}

/// How many balls every shape has.
pub const BALLS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Cube,
    Sphere,
    Torus,
    Letters,
}

/// A shape's balls, always `BALLS` of them: a shape with fewer points has some balls on the same points, which
/// can't be told apart until it turns into a shape that parts them.
pub fn shape(shape: Shape) -> Vec<Ball> {
    let mut balls = match shape {
        Shape::Cube => cube(),
        Shape::Sphere => sphere(),
        Shape::Torus => torus(),
        Shape::Letters => letters(),
    };
    // In order round the upright axis, top to bottom within that, so that one shape's balls go to the nearest
    // places in the next rather than criss-crossing.
    balls.sort_by(|a, b| order_key(a).total_cmp(&order_key(b)));
    let points = balls.len();
    (0..BALLS).map(|i| balls[i * points / BALLS]).collect()
}

fn order_key(ball: &Ball) -> f32 {
    let angle = ball.at.z.atan2(ball.at.x);
    (angle + PI) * 10.0 + (1.0 - ball.at.y)
}

/// The edges of a cube: its eight corners and two balls along each of its twelve edges, a third of the way from each end.
fn cube() -> Vec<Ball> {
    let mut balls = Vec::new();
    let corners = |i: usize| v(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 });
    for i in 0..8 {
        let at = corners(i) * 0.85;
        balls.push(Ball { at, normal: at.normalised() });
    }
    for a in 0..8 {
        for bit in [1, 2, 4] {
            let b = a | bit;
            if b == a {
                continue;
            }
            for along in [1.0 / 3.0, 2.0 / 3.0] {
                let at = corners(a).lerp(corners(b), along) * 0.85;
                balls.push(Ball { at, normal: at.normalised() });
            }
        }
    }
    balls
}

/// Points spread evenly over a sphere, on a spiral that winds by the golden angle.
fn sphere() -> Vec<Ball> {
    let golden = PI * (3.0 - 5f32.sqrt());
    (0..BALLS)
        .map(|i| {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / BALLS as f32;
            let r = (1.0 - y * y).sqrt();
            let angle = golden * i as f32;
            let normal = v(r * angle.cos(), y, r * angle.sin());
            Ball { at: normal * 1.05, normal }
        })
        .collect()
}

/// A ring of sixteen circles of two balls round a doughnut.
fn torus() -> Vec<Ball> {
    let (around, tube) = (16, 2);
    let (big, small) = (1.0, 0.36);
    let mut balls = Vec::new();
    for i in 0..around {
        let a = TAU * i as f32 / around as f32;
        for j in 0..tube {
            let b = TAU * j as f32 / tube as f32 + if i % 2 == 0 { 0.0 } else { PI / tube as f32 };
            let normal = v(a.cos() * b.cos(), b.sin(), a.sin() * b.cos());
            let centre = v(a.cos() * big, 0.0, a.sin() * big);
            balls.push(Ball { at: centre + normal * small, normal });
        }
    }
    balls
}

/// S, A and E in balls (in letter-units: x across, y down), standing a little apart: ten, ten and twelve.
const LETTERS: [&[(f32, f32)]; 3] = [
    &[(1.2, 0.2), (0.6, 0.0), (0.05, 0.5), (0.0, 1.2), (0.4, 1.8), (0.8, 2.2), (1.2, 2.8), (1.15, 3.5), (0.6, 4.0), (0.0, 3.8)],
    &[(1.0, 0.0), (0.75, 1.0), (0.5, 2.0), (0.25, 3.0), (0.0, 4.0), (1.25, 1.0), (1.5, 2.0), (1.75, 3.0), (2.0, 4.0), (1.0, 2.6)],
    &[(0.0, 0.0), (0.0, 0.67), (0.0, 1.33), (0.0, 2.0), (0.0, 2.67), (0.0, 3.33), (0.0, 4.0), (0.6, 0.0), (1.2, 0.0), (0.8, 2.0), (0.6, 4.0), (1.2, 4.0)],
];

fn letters() -> Vec<Ball> {
    let mut balls = Vec::new();
    // Across a little over four units, down two: wider than tall, as the letters are.
    let (across, down) = (0.72, 0.55);
    let starts = [-2.0, -0.45, 1.0];
    for (letter, dots) in LETTERS.iter().enumerate() {
        for &(column, row) in *dots {
            let x = starts[letter] + column * across;
            let y = (2.0 - row) * down;
            // The letters bow gently towards whoever's watching, so they catch the light like a banner.
            let z = 0.4 * (1.0 - (x / 2.4).powi(2));
            balls.push(Ball { at: v(x, y, z), normal: v(-x * 0.2, y * 0.15, 1.0).normalised() });
        }
    }
    balls
}

/// Slow at both ends and quick in the middle, as a shape turns into the next.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// One shape turning into another: `t` from 0 (all `from`) to 1 (all `to`), eased.
pub fn morph(from: &[Ball], to: &[Ball], t: f32) -> Vec<Ball> {
    let e = ease(t);
    from.iter()
        .zip(to)
        .map(|(a, b)| {
            // Each ball swells outwards a little on its way, so they fly between the shapes rather than slide.
            let lift = 1.0 + 0.35 * (e * PI).sin();
            Ball { at: a.at.lerp(b.at, e) * lift, normal: a.normal.lerp(b.normal, e).normalised() }
        })
        .collect()
}

/// A shape turned about the x, y and z axes in turn, by angles in radians.
pub fn turn(balls: &[Ball], x: f32, y: f32, z: f32) -> Vec<Ball> {
    let (sx, cx) = x.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sz, cz) = z.sin_cos();
    let rotate = |p: Vec3| {
        let p = v(p.x, p.y * cx - p.z * sx, p.y * sx + p.z * cx);
        let p = v(p.x * cy + p.z * sy, p.y, -p.x * sy + p.z * cy);
        v(p.x * cz - p.y * sz, p.x * sz + p.y * cz, p.z)
    };
    balls.iter().map(|b| Ball { at: rotate(b.at), normal: rotate(b.normal) }).collect()
}

/// Which way each of the four drawings is lit from: upper left, upper right, left and top (y up, z towards
/// whoever's watching), as the highlights sit on them.
const FRAME_LIGHTS: [Vec3; 4] = [v(-0.55, 0.5, 0.67), v(0.55, 0.5, 0.67), v(-0.72, -0.05, 0.69), v(0.05, 0.62, 0.78)];

/// The drawing to use for a ball. The light is seen as that ball's part of the surface sees it: the surface is
/// turned (the shortest way) to face the watcher, the light turned with it, and the drawing lit most nearly from
/// where the light then is is chosen. So as a shape turns, its balls' highlights move with it.
pub fn lighting_frame(normal: Vec3, light: Vec3) -> usize {
    let seen = as_seen_from(normal.normalised(), light.normalised());
    let mut best = 0;
    for (i, frame) in FRAME_LIGHTS.iter().enumerate() {
        if frame.dot(seen) > FRAME_LIGHTS[best].dot(seen) {
            best = i;
        }
    }
    best
}

/// The light turned by the rotation that takes the surface's normal to face the watcher (Rodrigues' formula).
fn as_seen_from(normal: Vec3, light: Vec3) -> Vec3 {
    let towards = v(0.0, 0.0, 1.0);
    let c = normal.dot(towards);
    if c < -0.999 {
        // Facing straight away: half a turn about the upright axis.
        return v(-light.x, light.y, -light.z);
    }
    let axis = normal.cross(towards);
    light + axis.cross(light) + axis.cross(axis.cross(light)) * (1.0 / (1.0 + c))
}

/// A ball as it'll be drawn: its middle on the screen, its size (an index into the sizes drawn), how far away it
/// is, which lit drawing, and how bright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub x: f32,
    pub y: f32,
    pub size: usize,
    pub depth: f32,
    pub frame: usize,
    pub brightness: f32,
}

/// The balls' sizes drawn, smallest first.
pub const SIZES: [usize; 13] = [6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30];

/// The view: where the shape's middle is on the screen, how big it is there, and how far the eye is from it.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub centre_x: f32,
    pub centre_y: f32,
    pub scale: f32,
    pub distance: f32,
    /// A ball's size in pixels at the shape's middle.
    pub ball: f32,
}

/// Each ball placed on the screen, furthest first, so drawing them in order leaves the nearest on top.
pub fn place(balls: &[Ball], view: View, light: Vec3) -> Vec<Placed> {
    let mut placed: Vec<Placed> = balls
        .iter()
        .map(|b| {
            let depth = view.distance - b.at.z;
            let perspective = view.distance / depth.max(0.1);
            let wanted = view.ball * perspective;
            let size = SIZES.iter().enumerate().min_by(|a, b| (*a.1 as f32 - wanted).abs().total_cmp(&(*b.1 as f32 - wanted).abs())).map_or(0, |(i, _)| i);
            // Further balls a little dimmer, as if in haze, and those facing away from the light dimmer still.
            let haze = (1.0 - (depth - view.distance + 1.0) * 0.12).clamp(0.72, 1.0);
            let facing = 0.78 + 0.22 * b.normal.normalised().dot(light.normalised()).max(0.0);
            let brightness = haze * facing;
            Placed { x: view.centre_x + b.at.x * view.scale * perspective, y: view.centre_y - b.at.y * view.scale * perspective, size, depth, frame: lighting_frame(b.normal, light), brightness }
        })
        .collect();
    placed.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    placed
}


/// Where a ball's drawing is on the bob sheet: the left and top of its cell, in pixels, and its width and height.
/// The sheet has a column of `SIZES` for each lit frame, each column `SIZES.last()` wide, sizes stacked smallest first.
pub fn sheet_cell(size: usize, frame: usize) -> (usize, usize, usize) {
    let largest = *SIZES.last().unwrap_or(&30);
    let top: usize = SIZES[..size.min(SIZES.len() - 1)].iter().sum();
    (frame.min(3) * largest, top, SIZES[size.min(SIZES.len() - 1)])
}

/// The sheet's width and height: four columns, every size stacked.
pub const SHEET: (usize, usize) = (4 * 30, 234);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_has_the_same_number_of_balls() {
        for s in [Shape::Cube, Shape::Sphere, Shape::Torus, Shape::Letters] {
            let balls = shape(s);
            assert_eq!(balls.len(), BALLS, "{s:?}");
            for b in &balls {
                assert!(b.at.length() < 2.4, "{s:?} fits the view");
                assert!((b.normal.length() - 1.0).abs() < 1e-3, "{s:?} normals are unit length");
            }
        }
        // The cube's 8 corners and 24 edge balls are all there, none lost to the padding.
        let cube = shape(Shape::Cube);
        let mut distinct: Vec<Vec3> = Vec::new();
        for b in &cube {
            if !distinct.iter().any(|d| (*d - b.at).length() < 1e-4) {
                distinct.push(b.at);
            }
        }
        assert_eq!(distinct.len(), 32);
    }

    /// A morph starts on one shape and ends on the other, eased: it hardly moves at first, and swells out mid-way.
    #[test]
    fn morphing_goes_from_one_shape_to_the_next() {
        let (a, b) = (shape(Shape::Cube), shape(Shape::Sphere));
        for (x, y) in morph(&a, &b, 0.0).iter().zip(&a) {
            assert!((x.at - y.at).length() < 1e-5 && (x.normal - y.normal).length() < 1e-5);
        }
        let end = morph(&a, &b, 1.0);
        for (x, y) in end.iter().zip(&b) {
            assert!((x.at - y.at).length() < 1e-5);
        }
        assert!(ease(0.1) < 0.01 && ease(0.9) > 0.99 && (ease(0.5) - 0.5).abs() < 1e-6);
        let middle = morph(&a, &b, 0.5);
        let straight = a[3].at.lerp(b[3].at, 0.5);
        assert!(middle[3].at.length() > straight.length(), "balls swell outwards between shapes");
    }

    /// A ball facing the watcher is drawn with the light as it is; balls round the side, below and above see it
    /// from elsewhere, so the shape seems lit as a whole.
    #[test]
    fn lighting_follows_the_surface() {
        let upper_left = v(-0.55, 0.5, 0.67).normalised();
        assert_eq!(lighting_frame(v(0.0, 0.0, 1.0), upper_left), 0, "facing us, lit from the upper left");
        assert_eq!(lighting_frame(v(0.0, 0.0, 1.0), v(0.55, 0.5, 0.67)), 1, "facing us, lit from the upper right");
        assert_eq!(lighting_frame(v(0.0, 0.0, 1.0), v(-1.0, 0.0, 0.4)), 2, "facing us, lit from the left");
        assert_eq!(lighting_frame(v(0.0, 0.0, 1.0), v(0.0, 1.0, 0.6)), 3, "facing us, lit from above");
        // A ball on the left of the shape, facing left: turned to face us, the light that was in front of it is
        // on its right, and still above.
        assert_eq!(lighting_frame(v(-1.0, 0.0, 0.0), upper_left), 1);
        // On the top, facing up: the light in front of it falls from its left, and from below the horizontal.
        assert_eq!(lighting_frame(v(0.0, 1.0, 0.0), upper_left), 2);
        // The light is turned, not just compared: facing us is the only way it's seen unchanged.
        assert_eq!(super::as_seen_from(v(0.0, 0.0, 1.0), upper_left), upper_left);
        assert!((super::as_seen_from(v(-1.0, 0.0, 0.0), v(0.0, 0.0, 1.0)) - v(1.0, 0.0, 0.0)).length() < 1e-5);
        // Every drawing is used somewhere on a sphere.
        let mut used = [false; 4];
        for b in shape(Shape::Sphere) {
            used[lighting_frame(b.normal, upper_left)] = true;
        }
        assert_eq!(used, [true; 4]);
    }

    /// Nearer balls are bigger and drawn later; the middle of the shape is at the view's centre.
    #[test]
    fn balls_are_placed_in_perspective_and_sorted_by_depth() {
        let balls = vec![
            Ball { at: v(0.0, 0.0, -1.0), normal: v(0.0, 0.0, 1.0) },
            Ball { at: v(0.0, 0.0, 1.0), normal: v(0.0, 0.0, 1.0) },
            Ball { at: v(1.0, 1.0, 0.0), normal: v(0.0, 0.0, 1.0) },
        ];
        let view = View { centre_x: 160.0, centre_y: 100.0, scale: 60.0, distance: 4.0, ball: 16.0 };
        let placed = place(&balls, view, v(-0.5, 0.5, 0.7));
        assert!(placed.windows(2).all(|w| w[0].depth >= w[1].depth), "furthest first");
        let (far, middle, near) = (placed[0], placed[1], placed[2]);
        assert!(SIZES[far.size] < SIZES[middle.size] && SIZES[middle.size] < SIZES[near.size]);
        assert_eq!(SIZES[middle.size], 16);
        assert_eq!((middle.x, middle.y), (220.0, 40.0), "up is up the screen");
        assert_eq!((far.x, far.y), (160.0, 100.0));
        assert!(far.brightness < near.brightness);
    }

    #[test]
    fn turning_keeps_shapes_whole() {
        let balls = shape(Shape::Torus);
        let turned = turn(&balls, 0.3, 1.1, -0.7);
        for (a, b) in balls.iter().zip(&turned) {
            assert!((a.at.length() - b.at.length()).abs() < 1e-4);
            assert!((a.at.dot(a.normal) - b.at.dot(b.normal)).abs() < 1e-4, "normals turn with the points");
        }
        let quarter = turn(&[Ball { at: v(1.0, 0.0, 0.0), normal: v(1.0, 0.0, 0.0) }], 0.0, PI / 2.0, 0.0);
        assert!((quarter[0].at - v(0.0, 0.0, -1.0)).length() < 1e-5);
    }
}

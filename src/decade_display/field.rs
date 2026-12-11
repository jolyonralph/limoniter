//! The 2020s look's glass under the mouse: where the pointer is (a gravity well the ribbons bend towards), the wake
//! a quick movement leaves, the shockwave a click sends out, the turn a drag gives the whole field in 3D (easing back
//! when it's let go), and how deep the scroll wheel has pushed it. Distances are in strip heights from the middle of
//! the glass, so the same movement does the same at any size. It's the look's own state; the drawing is in
//! `spatial`.

use eframe::egui::{Pos2, Vec2, pos2};

/// How near the pointer has to be for its pull to be half its strongest, in strip heights.
pub const PULL_REACH: f32 = 0.6;
/// How fast the pointer must move to leave a wake, in strip heights a second.
pub const WAKE_SPEED: f32 = 4.0;
/// How long a wake and a shockwave last, in seconds.
pub const WAKE_LIFE: f32 = 1.6;
pub const SHOCK_LIFE: f32 = 1.2;
/// How fast a wake's ripples and a shockwave's ring travel, in strip heights a second.
pub const WAKE_TRAVEL: f32 = 4.0;
pub const SHOCK_TRAVEL: f32 = 3.5;
/// The turn a drag can give, either way, in radians: round the upright axis (yaw) and the level one (pitch).
pub const MOST_YAW: f32 = 0.9;
pub const MOST_PITCH: f32 = 0.55;
/// How far the scroll wheel can push the strands back into the glass (positive) or pull them forward, and how
/// much a notch moves them.
pub const DEEPEST: f32 = 1.0;
pub const NEAREST: f32 = -0.5;
pub const DEPTH_STEP: f32 = 0.15;
/// How far head tracking leans the field towards the pointer, for each strip height it is from the middle.
pub const LEAN_YAW: f32 = 0.12;
pub const LEAN_PITCH: f32 = 0.35;

/// How strongly the pointer pulls at `distance` strip heights: 1 on top of it, falling away with distance.
pub fn gravity(distance: f32) -> f32 {
    1.0 / (1.0 + (distance / PULL_REACH).powi(2))
}

/// How strong a wake is `age` seconds after it was left: fading from 1 to nothing.
pub fn wake_strength(age: f32) -> f32 {
    if age >= WAKE_LIFE { 0.0 } else { (-age / 0.5).exp() }
}

/// How far a shockwave's ring has spread `age` seconds after the click, in strip heights.
pub fn shock_radius(age: f32) -> f32 {
    age * SHOCK_TRAVEL
}

/// How hard a shockwave pushes at `distance` from where it began, `age` seconds after: strongest on its ring, and
/// weaker as it spreads.
pub fn shock_push(distance: f32, age: f32) -> f32 {
    if age >= SHOCK_LIFE {
        return 0.0;
    }
    (-age / 0.4).exp() * (-((distance - shock_radius(age)) / 0.25).powi(2)).exp()
}

/// A wake left by a quick movement of the pointer.
#[derive(Clone, Copy, Debug)]
pub struct Wake {
    pub origin: Vec2,
    pub strength: f32,
    pub age: f32,
}

/// A shockwave from a click.
#[derive(Clone, Copy, Debug)]
pub struct Shock {
    pub origin: Vec2,
    pub age: f32,
}

/// The glass under the mouse.
#[derive(Clone, Debug, Default)]
pub struct Field {
    /// Where the pointer is, from the middle, in strip heights; none when it's away.
    pub pointer: Option<Vec2>,
    /// Where it pulls from: the pointer's place, kept a moment after it leaves, while the pull fades.
    pub well: Vec2,
    /// How much it's there: rising as it arrives, falling away when it leaves.
    pub presence: f32,
    pub dragging: bool,
    /// The field's turn: round the upright axis, and the level one.
    pub yaw: f32,
    pub pitch: f32,
    /// How deep it is (see [`DEEPEST`]), and where the scroll wheel has asked it to go.
    pub depth: f32,
    pub depth_wanted: f32,
    pub wakes: Vec<Wake>,
    pub shocks: Vec<Shock>,
    /// The last frame's length, to tell the pointer's speed.
    dt: f32,
    since_wake: f32,
    /// For a picture: the pointer held at a place, as fractions across and down the strip, and a turn held as if
    /// dragged.
    pub pinned: Option<Vec2>,
    pub held_turn: Option<(f32, f32)>,
}

impl Field {
    /// The pointer's place this frame (none when it's away); a quick movement leaves a wake.
    pub fn point(&mut self, at: Option<Vec2>) {
        if let (Some(now), Some(before)) = (at, self.pointer) {
            let speed = (now - before).length() / self.dt.max(1.0 / 240.0);
            if speed > WAKE_SPEED && self.since_wake > 0.06 {
                self.wakes.push(Wake { origin: now, strength: (speed / 12.0).min(1.0), age: 0.0 });
                if self.wakes.len() > 6 {
                    self.wakes.remove(0);
                }
                self.since_wake = 0.0;
            }
        }
        if let Some(now) = at {
            self.well = now;
        }
        self.pointer = at;
    }

    /// A drag's turn, in radians round each axis.
    pub fn drag(&mut self, yaw: f32, pitch: f32) {
        self.dragging = true;
        self.yaw = (self.yaw + yaw).clamp(-MOST_YAW, MOST_YAW);
        self.pitch = (self.pitch + pitch).clamp(-MOST_PITCH, MOST_PITCH);
    }

    pub fn release(&mut self) {
        self.dragging = false;
    }

    /// A click: a shockwave from that place.
    pub fn click(&mut self, at: Vec2) {
        self.shocks.push(Shock { origin: at, age: 0.0 });
        if self.shocks.len() > 4 {
            self.shocks.remove(0);
        }
    }

    /// The scroll wheel: up pulls the strands forward, down pushes them back, within limits.
    pub fn scroll(&mut self, notches: f32) {
        self.depth_wanted = (self.depth_wanted - notches * DEPTH_STEP).clamp(NEAREST, DEEPEST);
    }

    /// Moves on by `dt` seconds: wakes and shockwaves age and go, the pull eases in or out, and the turn eases back
    /// when the drag is let go (or towards the pointer, with head tracking).
    pub fn advance(&mut self, dt: f32, head_tracking: bool) {
        self.dt = dt;
        self.since_wake += dt;
        for wake in &mut self.wakes {
            wake.age += dt;
        }
        self.wakes.retain(|w| w.age < WAKE_LIFE);
        for shock in &mut self.shocks {
            shock.age += dt;
        }
        self.shocks.retain(|s| s.age < SHOCK_LIFE);
        let here = if self.pointer.is_some() { 1.0 } else { 0.0 };
        let quick = if here > self.presence { 0.12 } else { 0.4 };
        super::ease(&mut self.presence, here, quick, dt);
        if self.presence < 0.002 && here == 0.0 {
            self.presence = 0.0;
        }
        super::ease(&mut self.depth, self.depth_wanted, 0.25, dt);
        if let Some((yaw, pitch)) = self.held_turn {
            (self.yaw, self.pitch) = (yaw, pitch);
        } else if !self.dragging {
            let (yaw, pitch) = self.lean(head_tracking);
            super::ease(&mut self.yaw, yaw, 0.4, dt);
            super::ease(&mut self.pitch, pitch, 0.4, dt);
        }
    }

    /// Where the turn settles with nothing dragging it: level, or leaning towards the pointer with head tracking.
    pub fn lean(&self, head_tracking: bool) -> (f32, f32) {
        match self.pointer.filter(|_| head_tracking) {
            Some(at) => ((at.x * LEAN_YAW).clamp(-MOST_YAW, MOST_YAW), (at.y * LEAN_PITCH).clamp(-MOST_PITCH, MOST_PITCH)),
            None => (0.0, 0.0),
        }
    }

    /// Whether anything is still moving by itself: a wake or a shockwave, the pull fading, the turn or the depth
    /// easing back.
    pub fn settling(&self, head_tracking: bool) -> bool {
        let (yaw, pitch) = if self.dragging || self.held_turn.is_some() { (self.yaw, self.pitch) } else { self.lean(head_tracking) };
        let target = if self.pointer.is_some() { 1.0 } else { 0.0 };
        !self.wakes.is_empty() || !self.shocks.is_empty() || (self.presence - target).abs() > 0.002 || (self.yaw - yaw).abs() > 0.002 || (self.pitch - pitch).abs() > 0.002 || (self.depth - self.depth_wanted).abs() > 0.002
    }

    /// How a point of the glass (`at`, in strip heights from the middle) is moved by the pointer's pull: towards it,
    /// more the nearer it is; and how much brighter it glows there (0 to 1).
    pub fn pull(&self, at: Vec2) -> (Vec2, f32) {
        if self.presence <= 0.0 {
            return (Vec2::ZERO, 0.0);
        }
        let towards = self.well - at;
        let g = gravity(towards.length()) * self.presence;
        (towards * 0.45 * g, g)
    }

    /// How a point is moved by the shockwaves: outwards from where each began, on its ring; and how lit it is by them.
    pub fn shove(&self, at: Vec2) -> (Vec2, f32) {
        let mut moved = Vec2::ZERO;
        let mut lit: f32 = 0.0;
        for shock in &self.shocks {
            let away = at - shock.origin;
            let push = shock_push(away.length(), shock.age);
            moved += away.normalized() * push * 0.25;
            lit = lit.max(push);
        }
        (moved, lit.min(1.0))
    }

    /// How far a point at `at` is rippled across its ribbon by the wakes, in strip heights.
    pub fn ripple(&self, at: Vec2) -> f32 {
        self.wakes
            .iter()
            .map(|w| {
                let along = (at.x - w.origin.x).abs() - w.age * WAKE_TRAVEL;
                let near = (-((at.y - w.origin.y) / 1.0).powi(2)).exp();
                w.strength * wake_strength(w.age) * near * (-(along / 0.5).powi(2)).exp() * (along * 9.0).sin() * 0.12
            })
            .sum()
    }
}

/// How the field is seen: its middle and size on the screen, the perspective, the turn and the depth.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub centre: Pos2,
    pub height: f32,
    pub focal: f32,
    pub yaw: f32,
    pub pitch: f32,
    /// How far back everything is pushed, in points.
    pub push: f32,
}

impl View {
    /// For a strip `width` and `height` points, with the field's turn and depth.
    pub fn new(centre: Pos2, width: f32, height: f32, field: &Field) -> View {
        View { centre, height, focal: width * 0.9, yaw: field.yaw, pitch: field.pitch, push: field.depth * width * 0.4 }
    }

    /// A point of the field (in points from its middle: across, down, and into the glass) on the screen, and how much
    /// nearer (more than 1) or further (less) it looks than the glass itself.
    pub fn project(&self, p: [f32; 3]) -> (Pos2, f32) {
        let (x, y, z) = (p[0], p[1], p[2]);
        let (sy, cy) = self.yaw.sin_cos();
        let (x1, z1) = (x * cy + z * sy, -x * sy + z * cy);
        let (sp, cp) = self.pitch.sin_cos();
        let (y1, z2) = (y * cp - z1 * sp, y * sp + z1 * cp);
        let scale = self.focal / (self.focal + z2 + self.push).max(self.focal * 0.2);
        (pos2(self.centre.x + x1 * scale, self.centre.y + y1 * scale), scale)
    }

    /// A point on the screen in strip heights from the middle, as the field's pointer is kept.
    pub fn to_field(self, at: Pos2) -> Vec2 {
        (at - self.centre) / self.height.max(1.0)
    }

    pub fn to_screen(self, at: Vec2) -> Pos2 {
        self.centre + at * self.height
    }
}

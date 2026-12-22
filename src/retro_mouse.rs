//! Lining a machine's own mouse pointer up with the PC's, for the machines in Limoniter's window that have a mouse
//! (see `retro_host`). The machine's pointer only ever moves by counts, so this keeps what's left over between
//! frames, knows how many screen pixels a count moves it (the scale, found by calibrating: pinning the pointer in the
//! corner, moving it by small steps and finding the pointer's picture in the machine's pictures), and walks the
//! pointer under the PC's when it comes over the screen.

use std::collections::VecDeque;

/// How far each frame's move is while the pointer is pinned in the corner (the machine's pointer stops at the
/// edge, so this only has to add up to more than the screen).
pub const PIN_STEP: i32 = 30;
/// How many frames the pinning moves go on for.
pub const PIN_FRAMES: u32 = 30;
/// Frames waited for the picture to show where the pointer has got to.
const SETTLE: u32 = 4;
/// The two distances measured, in counts, one count a frame so that no pointer acceleration starts.
const FIRST_LEG: u32 = 40;
const SECOND_LEG: u32 = 80;
/// The distance moved when the person points out the pointer by hand.
const MANUAL_LEG: u32 = 60;
/// The most counts a frame that walking the pointer to the PC's takes on an axis.
pub const WALK_STEP: i32 = 2;

/// Where the pointer is and how far a count takes it, in the machine's picture's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cal {
    /// Picture pixels a count moves the pointer across and down.
    pub sx: f32,
    pub sy: f32,
    /// Where the pointer's tip is, in picture pixels, when it's pinned in the corner.
    pub ox: f32,
    pub oy: f32,
}

impl Cal {
    /// A guess from the picture's size: a wide picture is hi-res and a tall one has its lines doubled, while the
    /// machine counts in low-res pixels and lines.
    pub fn guess(width: usize, height: usize) -> Cal {
        Cal { sx: if width >= 600 { 2.0 } else { 1.0 }, sy: if height >= 400 { 2.0 } else { 1.0 }, ox: 0.0, oy: 0.0 }
    }

    pub fn sane(&self) -> bool {
        (0.2..=8.0).contains(&self.sx) && (0.2..=8.0).contains(&self.sy) && self.ox.is_finite() && self.oy.is_finite()
    }
}

/// What's left of the PC's mouse's moves once whole counts are taken, kept for the next frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Carry {
    x: f32,
    y: f32,
}

impl Carry {
    /// Adds a move in counts and gives the whole counts to send, keeping the rest.
    pub fn take(&mut self, dx: f32, dy: f32) -> (i64, i64) {
        let (x, y) = (self.x + dx, self.y + dy);
        let (wx, wy) = (x.trunc(), y.trunc());
        self.x = x - wx;
        self.y = y - wy;
        (wx as i64, wy as i64)
    }

    pub fn clear(&mut self) {
        *self = Carry::default();
    }
}

/// Follows the machine's pointer, counted from the corner it's pinned in, and the walk that brings it under the PC's.
#[derive(Clone, Debug)]
pub struct Tracker {
    pub cal: Cal,
    carry: Carry,
    /// Counts from the corner, when it's known where the pointer is.
    at: Option<(f32, f32)>,
    pin_left: u32,
    walking: bool,
}

impl Tracker {
    pub fn new(cal: Cal) -> Tracker {
        Tracker { cal, carry: Carry::default(), at: None, pin_left: 0, walking: false }
    }

    /// A move of the PC's mouse in picture pixels, as whole counts, with the rest kept.
    pub fn moved(&mut self, px: (f32, f32)) -> (i64, i64) {
        self.moved_raw((px.0 / self.cal.sx, px.1 / self.cal.sy))
    }

    /// A move already in counts (the held mouse's), as whole counts, with the rest kept.
    pub fn moved_raw(&mut self, counts: (f32, f32)) -> (i64, i64) {
        let (x, y) = self.carry.take(counts.0, counts.1);
        if let Some(at) = &mut self.at {
            at.0 = (at.0 + x as f32).max(0.0);
            at.1 = (at.1 + y as f32).max(0.0);
        }
        (x, y)
    }

    /// Sets a new calibration. Where the pointer is, is no longer known.
    pub fn set(&mut self, cal: Cal) {
        self.cal = cal;
        self.line_up();
    }

    /// Starts again: the pointer is pinned in the corner and walked to the PC's next time it's wanted.
    pub fn line_up(&mut self) {
        self.at = None;
        self.pin_left = 0;
        self.carry.clear();
        self.walking = true;
    }

    /// The PC's pointer has come over the screen.
    pub fn entered(&mut self) {
        self.walking = true;
    }

    pub fn walking(&self) -> bool {
        self.walking
    }

    /// One frame of the walk to `target`, a place in picture pixels: the move to send. (0, 0) with the walk over
    /// once it's there.
    pub fn step(&mut self, target: (f32, f32)) -> (i32, i32) {
        let Some((ax, ay)) = self.at else {
            if self.pin_left == 0 {
                self.pin_left = PIN_FRAMES;
            }
            self.pin_left -= 1;
            if self.pin_left == 0 {
                self.at = Some((0.0, 0.0));
            }
            return (-PIN_STEP, -PIN_STEP);
        };
        let want = (((target.0 - self.cal.ox) / self.cal.sx).max(0.0), ((target.1 - self.cal.oy) / self.cal.sy).max(0.0));
        let (dx, dy) = (want.0 - ax, want.1 - ay);
        let part = |d: f32| (d.trunc() as i32).clamp(-WALK_STEP, WALK_STEP);
        let (sx, sy) = (part(dx), part(dy));
        if sx == 0 && sy == 0 {
            self.walking = false;
            self.carry.clear();
            return (0, 0);
        }
        self.at = Some((ax + sx as f32, ay + sy as f32));
        (sx, sy)
    }
}

/// A picture from the machine, as RGBA.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// Where the diff of two pictures finds the pointer's picture: its top left in the first picture and in the second.
/// Only when exactly two like shapes changed, apart from each other.
pub fn find_pair(a: &Picture, b: &Picture) -> Option<([i32; 2], [i32; 2])> {
    const CELL: usize = 6;
    if a.w != b.w || a.h != b.h || a.rgba.len() < a.w * a.h * 4 || b.rgba.len() < a.w * a.h * 4 || a.w == 0 {
        return None;
    }
    let (cw, ch) = (a.w.div_ceil(CELL), a.h.div_ceil(CELL));
    // Each cell: the box and count of its changed pixels.
    let mut cells: Vec<Option<([usize; 4], usize)>> = vec![None; cw * ch];
    for y in 0..a.h {
        for x in 0..a.w {
            let i = (y * a.w + x) * 4;
            let d: i32 = (0..3).map(|c| (i32::from(a.rgba[i + c]) - i32::from(b.rgba[i + c])).abs()).sum();
            if d > 40 {
                let cell = &mut cells[(y / CELL) * cw + x / CELL];
                match cell {
                    Some((bx, n)) => {
                        *bx = [bx[0].min(x), bx[1].min(y), bx[2].max(x), bx[3].max(y)];
                        *n += 1;
                    }
                    None => *cell = Some(([x, y, x, y], 1)),
                }
            }
        }
    }
    let mut seen = vec![false; cells.len()];
    let mut clusters: Vec<([usize; 4], usize)> = Vec::new();
    for start in 0..cells.len() {
        if seen[start] || cells[start].is_none() {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut total: Option<([usize; 4], usize)> = None;
        while let Some(c) = stack.pop() {
            let (bx, n) = cells[c].unwrap_or_default();
            total = Some(match total {
                None => (bx, n),
                Some((t, m)) => ([t[0].min(bx[0]), t[1].min(bx[1]), t[2].max(bx[2]), t[3].max(bx[3])], m + n),
            });
            let (cx, cy) = ((c % cw) as isize, (c / cw) as isize);
            // Cells up to two away join, so a pointer's separate bits stay one shape.
            for ny in cy - 2..=cy + 2 {
                for nx in cx - 2..=cx + 2 {
                    if nx < 0 || ny < 0 || nx >= cw as isize || ny >= ch as isize {
                        continue;
                    }
                    let n = ny as usize * cw + nx as usize;
                    if !seen[n] && cells[n].is_some() {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        if let Some(t) = total {
            clusters.push(t);
        }
    }
    clusters.retain(|(_, n)| *n >= 6);
    let [(p, _), (q, _)] = clusters[..] else { return None };
    let (pw, ph, qw, qh) = ((p[2] - p[0]) as i32, (p[3] - p[1]) as i32, (q[2] - q[0]) as i32, (q[3] - q[1]) as i32);
    let alike = |m: i32, n: i32| (m - n).abs() <= 4.max(m.max(n) * 35 / 100);
    if !alike(pw, qw) || !alike(ph, qh) {
        return None;
    }
    let mut two = [[p[0] as i32, p[1] as i32], [q[0] as i32, q[1] as i32]];
    two.sort_by_key(|t| t[0] + t[1]);
    Some((two[0], two[1]))
}

/// What a calibration found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub cal: Cal,
    /// The machine moved the pointer further for the same count at a longer distance: its pointer speeds up.
    pub accelerated: bool,
    /// The person pointed the pointer out.
    pub manual: bool,
}

/// Measures along one axis from three pictures (the pointer pinned, 40 counts along, 120 along): where the pointer
/// starts, and the pixels a count moved it, and whether it sped up.
fn measure(shots: &[Picture], axis: usize) -> Result<([i32; 2], f32, bool), String> {
    let first = find_pair(&shots[0], &shots[1]).ok_or("the pointer's picture couldn't be told from the rest")?;
    let second = find_pair(&shots[1], &shots[2]).ok_or("the pointer's picture couldn't be told from the rest")?;
    let other = 1 - axis;
    let near = first.1[axis] - first.0[axis];
    let far = second.1[axis] - second.0[axis];
    let slack = |d: i32| 3.max(d / 10);
    if near <= 0 || far <= 0 || (first.1[other] - first.0[other]).abs() > slack(near) || (second.1[other] - second.0[other]).abs() > slack(far) {
        return Err("the pointer didn't move the way it was sent".into());
    }
    let (a, b) = (near as f32 / FIRST_LEG as f32, far as f32 / SECOND_LEG as f32);
    let accelerated = (a - b).abs() > 0.15 * a.max(b);
    let whole = (second.1[axis] - first.0[axis]) as f32 / (FIRST_LEG + SECOND_LEG) as f32;
    Ok((first.0, if accelerated { a } else { whole }, accelerated))
}

/// The calibration worked out from the pictures taken: six, three along and three down, each three from a pinned
/// pointer and two steps along.
pub fn analyse(shots: &[Picture]) -> Result<Outcome, String> {
    if shots.len() < 6 {
        return Err("not enough pictures were taken".into());
    }
    let (across, sx, fast_x) = measure(&shots[0..3], 0)?;
    let (down, sy, fast_y) = measure(&shots[3..6], 1)?;
    let cal = Cal { sx, sy, ox: across[0] as f32, oy: down[1] as f32 };
    if !cal.sane() {
        return Err("the sizes found were not believable".into());
    }
    Ok(Outcome { cal, accelerated: fast_x || fast_y, manual: false })
}

/// What a calibration is doing, for showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Pinning,
    Across,
    Down,
    /// By hand: the pointer is moving along.
    Moving,
    ClickCorner,
    ClickMoved,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
enum Op {
    Pin(u32),
    Wait(u32),
    Shot,
    Move(i32, i32, u32),
    Ask,
    Analyse,
}

/// A calibration under way, paced by the pictures that come: each picture is a frame, and each gives at most one
/// small move, so nothing in the machine speeds the pointer up.
pub struct Calibration {
    ops: VecDeque<Op>,
    shots: Vec<Picture>,
    clicks: Vec<(f32, f32)>,
    manual: bool,
    size: Option<(usize, usize)>,
    frames: u32,
    total: u32,
    result: Option<Result<Outcome, String>>,
    /// Why it went to the person's pointing, when it did.
    pub why_manual: Option<String>,
}

fn automatic() -> VecDeque<Op> {
    let mut ops = VecDeque::new();
    for along in [(1, 0), (0, 1)] {
        ops.extend([Op::Pin(PIN_FRAMES), Op::Wait(SETTLE), Op::Shot]);
        ops.extend([Op::Move(along.0, along.1, FIRST_LEG), Op::Wait(SETTLE), Op::Shot]);
        ops.extend([Op::Move(along.0, along.1, SECOND_LEG), Op::Wait(SETTLE), Op::Shot]);
    }
    ops.push_back(Op::Analyse);
    ops
}

fn by_hand() -> VecDeque<Op> {
    VecDeque::from([Op::Pin(PIN_FRAMES), Op::Wait(SETTLE), Op::Ask, Op::Move(1, 1, MANUAL_LEG), Op::Wait(SETTLE), Op::Ask, Op::Analyse])
}

fn frames_of(ops: &VecDeque<Op>) -> u32 {
    ops.iter().map(|op| match op {
        Op::Pin(n) | Op::Wait(n) | Op::Move(_, _, n) => *n,
        _ => 0,
    }).sum()
}

impl Calibration {
    /// An automatic calibration, or with `by_hand` straight to the person pointing the pointer out.
    pub fn new(by_hand_first: bool) -> Calibration {
        let ops = if by_hand_first { by_hand() } else { automatic() };
        let total = frames_of(&ops);
        Calibration { ops, shots: Vec::new(), clicks: Vec::new(), manual: by_hand_first, size: None, frames: 0, total, result: None, why_manual: None }
    }

    pub fn result(&self) -> Option<&Result<Outcome, String>> {
        self.result.as_ref()
    }

    pub fn stage(&self) -> Stage {
        match self.ops.front() {
            None => Stage::Done,
            Some(Op::Pin(_)) => Stage::Pinning,
            Some(Op::Ask) => if self.clicks.is_empty() { Stage::ClickCorner } else { Stage::ClickMoved },
            Some(_) if self.manual => Stage::Moving,
            Some(_) => if self.shots.len() < 3 { Stage::Across } else { Stage::Down },
        }
    }

    /// Whether the person is wanted to click the pointer's tip.
    pub fn asking(&self) -> bool {
        matches!(self.ops.front(), Some(Op::Ask))
    }

    pub fn progress(&self) -> f32 {
        if self.result.is_some() { 1.0 } else { (self.frames as f32 / self.total.max(1) as f32).min(0.98) }
    }

    /// A click on the picture, in its pixels, while the person's asked.
    pub fn click(&mut self, x: f32, y: f32) {
        if self.asking() {
            self.clicks.push((x, y));
            self.ops.pop_front();
        }
    }

    /// A new picture has come: the move to send for this frame.
    pub fn frame(&mut self, picture: &Picture) -> (i32, i32) {
        match self.size {
            None => self.size = Some((picture.w, picture.h)),
            Some(size) if size != (picture.w, picture.h) && self.result.is_none() => {
                self.ops.clear();
                self.result = Some(Err("the machine's picture changed size".into()));
            }
            _ => {}
        }
        loop {
            let Some(op) = self.ops.front_mut() else { return (0, 0) };
            let (n, send) = match op {
                Op::Pin(n) => (n, (-PIN_STEP, -PIN_STEP)),
                Op::Wait(n) => (n, (0, 0)),
                Op::Move(dx, dy, n) => {
                    let send = (*dx, *dy);
                    (n, send)
                }
                Op::Shot => {
                    self.shots.push(picture.clone());
                    self.ops.pop_front();
                    continue;
                }
                Op::Ask => return (0, 0),
                Op::Analyse => {
                    self.ops.pop_front();
                    self.analyse();
                    continue;
                }
            };
            *n -= 1;
            if *n == 0 {
                self.ops.pop_front();
            }
            self.frames += 1;
            return send;
        }
    }

    fn analyse(&mut self) {
        if self.manual {
            self.result = Some(match self.clicks[..] {
                [(x0, y0), (x1, y1)] => {
                    let cal = Cal { sx: (x1 - x0) / MANUAL_LEG as f32, sy: (y1 - y0) / MANUAL_LEG as f32, ox: x0, oy: y0 };
                    if cal.sane() { Ok(Outcome { cal, accelerated: false, manual: true }) } else { Err("the two clicks didn't show the pointer moving down and right".into()) }
                }
                _ => Err("two clicks were needed".into()),
            });
            return;
        }
        match analyse(&self.shots) {
            Ok(outcome) => self.result = Some(Ok(outcome)),
            Err(why) => {
                self.why_manual = Some(why);
                self.manual = true;
                self.shots.clear();
                self.ops = by_hand();
                self.total = self.frames + frames_of(&self.ops);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A noisy picture with nothing on it that moves.
    fn background(w: usize, h: usize) -> Picture {
        let mut seed = 12345u32;
        let mut rgba = Vec::with_capacity(w * h * 4);
        for _ in 0..w * h {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (seed >> 24) as u8 / 3;
            rgba.extend([v, v / 2, v, 255]);
        }
        Picture { w, h, rgba }
    }

    /// An arrow 12 wide and 20 tall, white, with its tip at (x, y).
    fn arrow(picture: &mut Picture, x: usize, y: usize) {
        for row in 0..20 {
            for col in 0..(row / 2 + 1).min(12) {
                let i = ((y + row) * picture.w + x + col) * 4;
                picture.rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }

    fn with_arrow(x: usize, y: usize) -> Picture {
        let mut p = background(360, 288);
        arrow(&mut p, x, y);
        p
    }

    #[test]
    fn what_is_left_of_slow_moves_is_carried_not_lost() {
        let mut carry = Carry::default();
        let sent: i64 = (0..100).map(|_| carry.take(0.3, -0.3).0).sum();
        assert_eq!(sent, 30, "a hundred moves of 0.3 add up to 30 counts");
        let mut carry = Carry::default();
        let down: i64 = (0..100).map(|_| carry.take(0.0, -0.3).1).sum();
        assert_eq!(down, -30);
        let mut carry = Carry::default();
        assert_eq!(carry.take(1.6, 0.0), (1, 0));
        assert_eq!(carry.take(0.5, 0.0), (1, 0), "0.6 and 0.5 make 1.1");
    }

    #[test]
    fn each_axis_has_its_own_scale() {
        let mut t = Tracker::new(Cal { sx: 2.0, sy: 1.0, ox: 0.0, oy: 0.0 });
        assert_eq!(t.moved((10.0, 10.0)), (5, 10));
        assert_eq!(t.moved((1.0, 0.0)), (0, 0));
        assert_eq!(t.moved((1.0, 0.0)), (1, 0), "the half counts met");
        assert_eq!(Cal::guess(720, 576), Cal { sx: 2.0, sy: 2.0, ox: 0.0, oy: 0.0 });
        assert_eq!(Cal::guess(360, 287).sx, 1.0);
        assert_eq!(Cal::guess(720, 287).sy, 1.0);
    }

    #[test]
    fn the_pointer_is_found_by_the_diff_of_two_pictures() {
        let (a, b) = (with_arrow(0, 0), with_arrow(40, 3));
        assert_eq!(find_pair(&a, &b), Some(([0, 0], [40, 3])));
        // The same either way round.
        assert_eq!(find_pair(&b, &a), Some(([0, 0], [40, 3])));
    }

    #[test]
    fn nothing_changed_or_something_else_changed_is_not_a_pointer() {
        let a = with_arrow(0, 0);
        assert_eq!(find_pair(&a, &a.clone()), None, "nothing moved");
        // A third thing changed as well.
        let mut b = with_arrow(40, 0);
        for y in 100..140 {
            for x in 200..260 {
                let i = (y * b.w + x) * 4;
                b.rgba[i] = 255;
                b.rgba[i + 1] = 255;
            }
        }
        assert_eq!(find_pair(&a, &b), None, "a big patch isn't a pointer, and three shapes are ambiguous");
        // A little noise of a few pixels is ignored.
        let mut c = with_arrow(40, 0);
        for x in 0..3 {
            let i = (150 * c.w + 100 + x * 9) * 4;
            c.rgba[i] = 255;
            c.rgba[i + 1] = 255;
            c.rgba[i + 2] = 255;
        }
        assert!(find_pair(&a, &c).is_some());
    }

    /// The six pictures a machine with this scale gives (the pointer starting at (2, 1)).
    fn shots(scale: (f32, f32), fast: bool) -> Vec<Picture> {
        let at = |counts: f32, s: f32| 2 + if fast && counts > 40.0 { (40.0 * s + (counts - 40.0) * s * 1.5) as usize } else { (counts * s) as usize };
        let mut all = Vec::new();
        for counts in [0.0, 40.0, 120.0] {
            all.push(with_arrow(at(counts, scale.0), 1));
        }
        for counts in [0.0, 40.0, 120.0] {
            all.push(with_arrow(2, 1 + at(counts, scale.1) - 2));
        }
        all
    }

    #[test]
    fn the_scale_is_worked_out_at_two_distances() {
        let found = analyse(&shots((2.0, 1.0), false)).unwrap();
        assert_eq!((found.cal.sx, found.cal.sy, found.cal.ox, found.cal.oy), (2.0, 1.0, 2.0, 1.0));
        assert!(!found.accelerated);
        let found = analyse(&shots((1.5, 1.0), false)).unwrap();
        assert!((found.cal.sx - 1.5).abs() < 0.02 && !found.accelerated, "{found:?}");
    }

    #[test]
    fn a_pointer_that_speeds_up_is_noticed_and_the_small_steps_trusted() {
        let found = analyse(&shots((2.0, 1.0), true)).unwrap();
        assert!(found.accelerated);
        assert!((found.cal.sx - 2.0).abs() < 0.1, "the small-step figure was used: {}", found.cal.sx);
    }

    #[test]
    fn a_picture_with_no_pointer_found_goes_to_the_person() {
        let blank = background(360, 288);
        assert!(analyse(&vec![blank; 6]).is_err());
        let mut c = Calibration::new(false);
        let mut sent = Vec::new();
        for _ in 0..2000 {
            let mv = c.frame(&background(360, 288));
            if mv != (0, 0) {
                sent.push(mv);
            }
            if c.asking() || c.result().is_some() {
                break;
            }
        }
        assert!(c.why_manual.is_some(), "it says why it's asking");
        assert_eq!(c.stage(), Stage::ClickCorner);
        assert_eq!(sent.iter().filter(|m| **m == (-PIN_STEP, -PIN_STEP)).count() as u32, PIN_FRAMES * 3, "pinned for the leg along, down and by hand");
        c.click(3.0, 2.0);
        for _ in 0..200 {
            let mv = c.frame(&background(360, 288));
            assert!(mv.0.abs() <= 1 && mv.1.abs() <= 1, "a count a frame at most");
            if c.asking() {
                break;
            }
        }
        assert_eq!(c.stage(), Stage::ClickMoved);
        c.click(123.0, 62.0);
        c.frame(&background(360, 288));
        let outcome = c.result().unwrap().clone().unwrap();
        assert!(outcome.manual);
        assert_eq!((outcome.cal.sx, outcome.cal.sy, outcome.cal.ox, outcome.cal.oy), (2.0, 1.0, 3.0, 2.0));
    }

    #[test]
    fn a_calibration_moves_one_small_step_a_frame_and_finds_the_scale() {
        // A pretend machine: the pointer's tip at 2 px a count across and 1 down, pinned at (4, 3).
        let mut c = Calibration::new(false);
        let (mut x, mut y) = (0i32, 0i32);
        for _ in 0..3000 {
            let mut p = background(360, 288);
            arrow(&mut p, 4 + (x as f32 * 2.0) as usize, 3 + y as usize);
            let (dx, dy) = c.frame(&p);
            if (dx, dy) != (-PIN_STEP, -PIN_STEP) {
                assert!(dx.abs() <= 1 && dy.abs() <= 1);
            }
            x = (x + dx).clamp(0, 150);
            y = (y + dy).clamp(0, 150);
            if c.result().is_some() {
                break;
            }
        }
        let outcome = c.result().expect("finished").clone().unwrap();
        assert!(!outcome.manual && !outcome.accelerated);
        assert!((outcome.cal.sx - 2.0).abs() < 0.02 && (outcome.cal.sy - 1.0).abs() < 0.02, "{outcome:?}");
        assert_eq!((outcome.cal.ox, outcome.cal.oy), (4.0, 3.0));
    }

    #[test]
    fn a_picture_that_changes_size_stops_the_calibration() {
        let mut c = Calibration::new(false);
        c.frame(&background(360, 288));
        c.frame(&background(720, 576));
        assert!(c.result().unwrap().is_err());
    }

    #[test]
    fn the_pointer_is_pinned_then_walked_under_the_pcs_in_small_steps() {
        let mut t = Tracker::new(Cal { sx: 2.0, sy: 1.0, ox: 0.0, oy: 0.0 });
        t.entered();
        assert!(t.walking());
        let mut moves = Vec::new();
        let (mut ax, mut ay) = (0i32, 0i32);
        for _ in 0..500 {
            if !t.walking() {
                break;
            }
            let m = t.step((100.0, 40.0));
            moves.push(m);
            ax = (ax + m.0).max(0);
            ay = (ay + m.1).max(0);
        }
        assert_eq!(moves.iter().filter(|m| **m == (-PIN_STEP, -PIN_STEP)).count() as u32, PIN_FRAMES);
        assert!(moves.iter().all(|m| m.0.abs() <= PIN_STEP && (m.0 == -PIN_STEP || m.0.abs() <= WALK_STEP && m.1.abs() <= WALK_STEP)));
        assert_eq!((ax, ay), (50, 40), "100 px at 2 a count, 40 at 1");
        assert!(!t.walking());
        // Then it follows by counts, and leaving and coming back walks only the difference.
        assert_eq!(t.moved((4.0, 2.0)), (2, 2));
        t.entered();
        let m = t.step((100.0, 40.0));
        assert_eq!(m, (-2, -2));
        t.step((100.0, 40.0));
        assert!(!t.walking(), "close enough after two steps");
        // Line up starts again from the corner.
        t.line_up();
        assert!(t.walking());
    }
}

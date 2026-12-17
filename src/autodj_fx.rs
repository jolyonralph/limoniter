//! Auto DJ's effects: a three-band equaliser on each deck, the bass swap, echo out, filter sweeps, a short reverb
//! tail, and Crazy mode's spinbacks, brakes and scratches.
//!
//! The thinking part (`design`, `crazy_plan`) has no sound in it: from a transition's plan and what is known of the two
//! tracks it says which effect suits and when the equaliser moves. The doing part (`Eq3`, `Rig`) is run by the lane's
//! feeder (`theme_audio`), so an exported mix has the same effects as the lane plays.
//!
//! The rule over everything holds here too: a good automatic DJ knows when to leave a song alone. Nothing is done to
//! a track that ends naturally, Smooth, Radio and Album never use any of it, and a transition the person has set by
//! hand is left as they set it.

use crate::autodj::{Choice, Kind, Mode, Plan};
use crate::autodj_beats::{Grid, SURE as BEATS_SURE};
use crate::autodj_measure::Ending;
use crate::autodj_store::Analysis;

/// Where the low band ends and the high band begins, in hertz. A kick drum and a bass line live below the first.
pub const LOW_HZ: f32 = 200.0;
pub const HIGH_HZ: f32 = 2500.0;
/// How long the bass takes to hand over: each side's bass moves in this many seconds, one after the other, so the two
/// are never heard together.
const SWAP_SECONDS: f64 = 0.008;
/// A transition's effects are looked for only when the ending was measured at least this surely.
const SURE: u8 = 60;
/// Crazy mode does something with this share of the transitions it can (about two in five), the rest being DJ's.
const CRAZY_IN_FIVE: u64 = 2;

/// What Crazy mode does to the track going out, on a beat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trick {
    /// The record is pulled back: the track runs backwards, slowing to a stop.
    Spinback,
    /// The turntable is switched off: the track slows, falling in pitch, to a stop.
    Brake,
    /// The record is rocked to and fro under the new track.
    Scratch,
}

impl Trick {
    /// How long it takes, in beats.
    pub fn beats(self) -> f64 {
        match self {
            Trick::Spinback | Trick::Scratch => 2.0,
            Trick::Brake => 4.0,
        }
    }
}

/// What is done to the track going out (or between the two) besides the equaliser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The last bar of the track going out is repeated, beat after beat, fading away.
    Echo,
    /// The track going out is filtered down to its bass as the new one is opened up from its treble.
    Sweep,
    /// A short reverb tail rings on from the end of the track going out.
    Reverb,
    Trick(Trick),
}

impl Effect {
    /// Its name, for the person to see.
    pub fn label(self) -> String {
        match self {
            Effect::Echo => crate::i18n::tr("Echo out").to_string(),
            Effect::Sweep => crate::i18n::tr("Filter sweep").to_string(),
            Effect::Reverb => crate::i18n::tr("Reverb tail").to_string(),
            Effect::Trick(Trick::Spinback) => crate::i18n::tr("Spinback").to_string(),
            Effect::Trick(Trick::Brake) => crate::i18n::tr("Brake").to_string(),
            Effect::Trick(Trick::Scratch) => crate::i18n::tr("Scratch").to_string(),
        }
    }
}

/// How the equaliser moves through a beatmatched transition. Times are seconds in the outgoing track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moves {
    /// The transition's start and end.
    pub from: f64,
    pub to: f64,
    /// Where the bass is swapped: a bar of the outgoing track (a beat where bars aren't sure).
    pub swap: f64,
}

fn smooth(x: f64) -> f32 {
    let x = x.clamp(0.0, 1.0);
    (x * x * (3.0 - 2.0 * x)) as f32
}

impl Moves {
    /// The outgoing deck's low, mid and high gains (1 is as it is) at a time. Its bass plays until the swap, and goes
    /// at once, before the other deck's comes (the other deck's bass is held down until then); its highs and
    /// middle thin out in the last half and quarter, as the new track's take over.
    pub fn out_gains(&self, t: f64, speed: f64) -> [f32; 3] {
        let r = SWAP_SECONDS * speed;
        let low = if t < self.swap { 1.0 } else { 1.0 - smooth((t - self.swap) / r) };
        let span = (self.to - self.swap).max(1e-3);
        [low, 1.0 - 0.5 * smooth((t - (self.to - span / 2.0)) / (span / 2.0)), 1.0 - 0.7 * smooth((t - self.swap) / span)]
    }

    /// The incoming deck's gains: its bass held right down until the other's is gone, and its middle opened up over the
    /// first half.
    pub fn in_gains(&self, t: f64, speed: f64) -> [f32; 3] {
        let r = SWAP_SECONDS * speed;
        let low = smooth((t - self.swap - r) / r);
        let span = (self.swap - self.from).max(1e-3);
        [low, 0.4 + 0.6 * smooth((t - self.from) / span), 1.0]
    }
}

/// Everything the decks do to one transition besides the fade.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fx {
    /// The equaliser's moves (and the bass swap), in a beatmatched transition.
    pub moves: Option<Moves>,
    pub effect: Option<Effect>,
    /// A beat of the outgoing track, in its own seconds.
    pub period: f64,
    /// How long after the track going out has ended its effect rings on, in heard seconds.
    pub tail: f64,
}

/// A made-up number from two tracks' names: the same two tracks always get the same luck.
fn luck(a: &Analysis, b: &Analysis) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let (x, y) = if a.hash.is_empty() { (a.file.as_str(), b.file.as_str()) } else { (a.hash.as_str(), b.hash.as_str()) };
    for byte in x.bytes().chain([0]).chain(y.bytes()) {
        h = (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    h ^ (h >> 29)
}

/// Which trick Crazy mode plays between two tracks, if any: about two transitions in five.
pub fn trick_for(out: &Analysis, inc: &Analysis) -> Option<Trick> {
    let h = luck(out, inc);
    if h % 5 >= CRAZY_IN_FIVE {
        return None;
    }
    Some([Trick::Spinback, Trick::Brake, Trick::Scratch][((h / 5) % 3) as usize])
}

/// Whether a track's own ending is one that may be worked on (it is measured surely, and isn't a natural one).
fn leaves_room(a: &Analysis) -> bool {
    let (kind, at) = a.ending();
    at.confidence >= SURE && !kind.natural()
}

/// Crazy mode's plan: where the beats are sure, a spinback, brake or scratch on a bar of the track going out, the new
/// track coming in at full on that beat. None leaves `base` (DJ's plan) as it is.
pub fn crazy_plan(choice: &Choice, base: Plan, out: &Analysis, inc: &Analysis) -> Option<Plan> {
    if choice.mode != Mode::Crazy || base.kind != Kind::Crossfade || !base.fade_out || !leaves_room(out) {
        return None;
    }
    let trick = trick_for(out, inc)?;
    let go = Grid::of(out).filter(|g| g.confidence >= BEATS_SURE)?;
    let len = trick.beats() * go.period_at((base.out_end - 4.0).max(0.0));
    if len <= 0.0 || len > base.out_end / 2.0 {
        return None;
    }
    let at = go.last_start_to(base.out_end - len)?;
    if !go.covers(at) || (choice.whole && at < base.mix_at - 1e-6) || at + 1.0 < base.mix_at {
        return None;
    }
    Some(Plan { kind: Kind::Overlap, mix_at: at, out_end: at + len, fade_out: false, fade_in: 0.0, ..base })
}

/// What the decks do in a transition: the equaliser's moves and the effect, from the plan and what's known of the two
/// tracks (DJ, Club and Crazy). Nothing at all in Off, Radio, Smooth and Album, for a transition set by hand, and (the rule over everything)
/// for an ending that is natural.
pub fn design(choice: &Choice, plan: &Plan, out: Option<&Analysis>, inc: Option<&Analysis>, out_speed: f64) -> Fx {
    let none = Fx::default();
    if !matches!(choice.mode, Mode::Dj | Mode::Club | Mode::Crazy) {
        return none;
    }
    let (Some(out), Some(inc)) = (out, inc) else { return none };
    if out.transition_by_hand().is_some() {
        return none;
    }
    let grid = Grid::of(out).filter(|g| g.confidence >= BEATS_SURE);
    let period = grid.as_ref().map_or(0.0, |g| g.period_at((plan.out_end - 1.0).max(0.0)));
    // Crazy's trick: the plan is the shape `crazy_plan` makes.
    if choice.mode == Mode::Crazy
        && plan.kind == Kind::Overlap
        && !plan.fade_out
        && leaves_room(out)
        && let (Some(trick), Some(_)) = (trick_for(out, inc), &grid)
        && (plan.out_end - plan.mix_at - trick.beats() * period).abs() < 0.05
    {
        return Fx { moves: None, effect: Some(Effect::Trick(trick)), period, tail: 0.0 };
    }
    // A beatmatched blend out of a song that ends naturally (before its last sound rings away) gets the bass swap too;
    // the effects below never touch a natural ending.
    let natural_blend = plan.beat.is_some() && out.ending().0.natural();
    if !plan.fade_out || plan.kind != Kind::Crossfade || !(leaves_room(out) || natural_blend) {
        return none;
    }
    if let (Some(_), Some(grid)) = (plan.beat, &grid) {
        // Beatmatched: the bass swap, on the bar nearest the middle that leaves a beat either side.
        let list = if grid.bars.is_empty() { &grid.beats } else { &grid.bars };
        let middle = (plan.mix_at + plan.out_end) / 2.0;
        let room = period.max(0.0);
        let swap = list.iter().copied().filter(|b| *b > plan.mix_at + room - 1e-6 && *b < plan.out_end - room + 1e-6).min_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs()));
        return match swap {
            Some(swap) => Fx { moves: Some(Moves { from: plan.mix_at, to: plan.out_end, swap }), effect: None, period, tail: 0.0 },
            None => none,
        };
    }
    // Not beatmatched (the beats aren't sure, or the tempos are too far apart): an effect that suits the way the track
    // goes out, never one that would clash with the other.
    if plan.out_end - plan.mix_at < 2.0 {
        return none;
    }
    let (kind, at) = out.ending();
    let abrupt = kind == Ending::Abrupt && at.confidence >= SURE;
    let heard_period = period / out_speed.max(0.1);
    match (abrupt, grid.is_some() && period > 0.0) {
        // Cut off in full swing, with a beat to count by: the last bar echoes away.
        (true, true) => Fx { moves: None, effect: Some(Effect::Echo), period, tail: (ECHO_REPEATS as f64 * heard_period).min(4.0) },
        // Cut off, with no beat to count by: a short reverb tail.
        (true, false) => Fx { moves: None, effect: Some(Effect::Reverb), period, tail: REVERB_TAIL },
        // Two songs that can't be matched: the old one is filtered down as the new one opens up.
        _ => Fx { moves: None, effect: Some(Effect::Sweep), period, tail: 0.0 },
    }
}

/// Echo: how many repeats are heard after the last beat of the track going out, how much of each is left in the next,
/// and how much of the echoes goes into the mix.
pub const ECHO_REPEATS: usize = 6;
const ECHO_FEEDBACK: f32 = 0.5;
const ECHO_LEVEL: f32 = 0.8;
/// The reverb tail, in seconds, and how much of the reverb goes into the mix.
pub const REVERB_TAIL: f64 = 1.8;
const REVERB_LEVEL: f32 = 0.4;

/// A second-order filter, its cutoff changeable as it runs.
#[derive(Clone, Copy, Debug, Default)]
struct Bq {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Bq {
    fn set(&mut self, rate: f32, hz: f32, q: f32, high: bool) {
        let w = std::f32::consts::TAU * hz.clamp(5.0, rate * 0.45) / rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b = if high { [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0] } else { [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0] };
        self.b = [b[0] / a0, b[1] / a0, b[2] / a0];
        self.a = [-2.0 * cos / a0, (1.0 - alpha) / a0];
    }

    fn made(rate: u32, hz: f32, q: f32, high: bool) -> Bq {
        let mut f = Bq::default();
        f.set(rate as f32, hz, q, high);
        f
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

const BUTTERWORTH: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// One channel split into low, middle and high by Linkwitz-Riley crossovers (two Butterworth filters each), the low
/// band passed through the second crossover's all-pass so the three bands add back to the sound's own magnitude.
#[derive(Clone, Copy, Debug)]
struct Split {
    lp1: [Bq; 2],
    hp1: [Bq; 2],
    low_lp2: [Bq; 2],
    low_hp2: [Bq; 2],
    lp2: [Bq; 2],
    hp2: [Bq; 2],
}

impl Split {
    fn new(rate: u32) -> Split {
        let pair = |hz: f32, high: bool| [Bq::made(rate, hz, BUTTERWORTH, high); 2];
        Split { lp1: pair(LOW_HZ, false), hp1: pair(LOW_HZ, true), low_lp2: pair(HIGH_HZ, false), low_hp2: pair(HIGH_HZ, true), lp2: pair(HIGH_HZ, false), hp2: pair(HIGH_HZ, true) }
    }

    fn run(&mut self, x: f32) -> [f32; 3] {
        let cascade = |f: &mut [Bq; 2], v: f32| {
            let v = f[0].run(v);
            f[1].run(v)
        };
        let low = cascade(&mut self.lp1, x);
        let rest = cascade(&mut self.hp1, x);
        let low = cascade(&mut self.low_lp2, low) + cascade(&mut self.low_hp2, low);
        [low, cascade(&mut self.lp2, rest), cascade(&mut self.hp2, rest)]
    }
}

/// How long a deck's equaliser takes to come in or go out of the sound when it is turned on or off.
const ENGAGE_SECONDS: f32 = 0.5;

/// A deck's three-band equaliser. Flat, it is an all-pass (it changes only the phase), so it is brought into the sound
/// and let out of it slowly, where a filter put in at once would be heard; and it is in the sound only for a
/// transition that moves it, so that a song is otherwise left exactly as it is.
#[derive(Clone, Debug)]
pub struct Eq3 {
    rate: u32,
    split: [Split; 2],
    /// How much of the sound is the equaliser's: 1 in use, 0 left out.
    wet: f32,
    want: f32,
    live: bool,
    /// The gains of the last frame it ran.
    last: [f32; 3],
}

impl Eq3 {
    pub fn new(rate: u32) -> Eq3 {
        Eq3 { rate, split: [Split::new(rate); 2], wet: 0.0, want: 0.0, live: false, last: [1.0; 3] }
    }

    /// A track starting on the deck: the filters begin empty and are in the sound from the first frame, so a held-down
    /// bass is held down from the start.
    pub fn restart(&mut self) {
        self.split = [Split::new(self.rate); 2];
        self.wet = 1.0;
        self.want = 1.0;
        self.live = true;
        self.last = [1.0; 3];
    }

    /// Whether it has nothing to do (and costs nothing).
    pub fn idle(&self) -> bool {
        !self.live
    }

    /// Brought into the sound (when a mode that uses the decks is turned on), or let go of.
    pub fn engage(&mut self, on: bool) {
        self.want = if on { 1.0 } else { 0.0 };
        if on && !self.live {
            self.split = [Split::new(self.rate); 2];
            self.wet = 0.0;
            self.live = true;
        }
    }

    pub fn gains(&self) -> [f32; 3] {
        self.last
    }

    /// Runs frames (left and right one after the other); `gains` says the three gains at each frame.
    pub fn run(&mut self, buf: &mut [f32], mut gains: impl FnMut(usize) -> [f32; 3]) {
        if !self.live {
            return;
        }
        let step = 1.0 / (ENGAGE_SECONDS * self.rate as f32).max(1.0);
        for (i, frame) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let g = gains(i);
            self.last = g;
            if self.wet < self.want {
                self.wet = (self.wet + step).min(self.want);
            } else if self.wet > self.want {
                self.wet = (self.wet - step).max(self.want);
            }
            for c in 0..2 {
                let bands = self.split[c].run(frame[c]);
                let y = bands[0] * g[0] + bands[1] * g[1] + bands[2] * g[2];
                frame[c] += (y - frame[c]) * self.wet;
            }
        }
        if self.wet == 0.0 && self.want == 0.0 {
            self.live = false;
        }
    }
}

/// How much of the playing track is kept for a trick to pull back through, in seconds.
pub const RECENT_SECONDS: f64 = 3.0;

/// What the tab shows of a transition's effects, as it is now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub effect: Option<Effect>,
    /// The two decks' equalisers (low, mid, high), the outgoing and the incoming; None where the equaliser isn't being
    /// moved.
    pub out: Option<[f32; 3]>,
    pub inc: Option<[f32; 3]>,
}

/// The delay lines and filters of an effect at work.
#[derive(Clone, Debug)]
enum Kit {
    Echo { line: Vec<[f32; 2]>, at: usize, tone: [f32; 2], send_from: f64, send_to: f64 },
    Sweep { out: [Bq; 2], inc: [Bq; 2], count: usize },
    Reverb { combs: Vec<Comb>, allpasses: Vec<Allpass>, send_from: f64 },
    Warp(Warp),
}

#[derive(Clone, Debug)]
struct Comb {
    line: Vec<f32>,
    at: usize,
    store: f32,
}

#[derive(Clone, Debug)]
struct Allpass {
    line: Vec<f32>,
    at: usize,
}

/// A track pulled about like a record: a history of what it just played and a read point that moves as the trick
/// says, forwards, back, or stopping.
#[derive(Clone, Debug)]
struct Warp {
    trick: Trick,
    history: Vec<[f32; 2]>,
    /// Where the next frame goes in, and how many have gone in (the history is a ring).
    put: usize,
    seen: u64,
    /// How far behind the newest sound the read point is, in frames.
    lag: f64,
    /// How long the trick takes in frames, and how many it has run.
    length: f64,
    ran: f64,
    rate: f32,
}

impl Warp {
    fn new(trick: Trick, length: f64, rate: u32) -> Warp {
        Warp { trick, history: vec![[0.0; 2]; (rate as usize * 6).max(64)], put: 0, seen: 0, lag: 0.0, length: length.max(1.0), ran: 0.0, rate: rate as f32 }
    }

    /// Fills the history with what has just played, so there is something to run back through.
    fn preload(&mut self, recent: &[[f32; 2]]) {
        let n = self.history.len();
        for f in &recent[recent.len().saturating_sub(n - 8)..] {
            self.history[self.put] = *f;
            self.put = (self.put + 1) % n;
            self.seen += 1;
        }
    }

    /// The read point's speed (frames of sound per frame heard; negative is backwards), and the level, as the trick
    /// goes on from 0 to 1.
    fn shape(&self, u: f64) -> (f64, f32) {
        match self.trick {
            Trick::Spinback => {
                // Pulled back at once (in a twentieth of a second), then slowing to a stop.
                let turn = smooth(self.ran / (0.05 * f64::from(self.rate))) as f64;
                let back = -3.5 * (1.0 - u) * (1.0 - u);
                (1.0 + (back - 1.0) * turn, (((1.0 - u) / 0.3).min(1.0)) as f32)
            }
            Trick::Brake => (1.0 - u, (((1.0 - u) / 0.15).min(1.0)) as f32),
            Trick::Scratch => {
                // The record rocked back and forth twice: the read point's lag swings 0.3 s out and back.
                let sway = 0.3 * f64::from(self.rate);
                let speed = 1.0 - sway * std::f64::consts::PI * 2.0 / self.length * (std::f64::consts::TAU * 2.0 * u).sin();
                let tail = ((1.0 - u) * self.length / (0.03 * f64::from(self.rate))).min(1.0);
                (speed, tail as f32)
            }
        }
    }

    fn frame(&mut self, x: [f32; 2]) -> [f32; 2] {
        let n = self.history.len();
        self.history[self.put] = x;
        self.put = (self.put + 1) % n;
        self.seen += 1;
        let u = (self.ran / self.length).min(1.0);
        let (speed, level) = self.shape(u);
        // The newest sound is `put - 1`; the read point is `lag` behind it. It moves `speed` frames while the sound
        // moves on one, so the lag changes by `1 - speed`.
        let reach = (n as f64 - 4.0).min(self.seen as f64 - 1.0).max(0.0);
        self.lag = (self.lag + 1.0 - speed).clamp(0.0, reach);
        self.ran += 1.0;
        let pos = (self.put as f64 - 1.0 - self.lag).rem_euclid(n as f64);
        let (i, f) = (pos.floor() as usize % n, (pos - pos.floor()) as f32);
        let (a, b) = (self.history[i], self.history[(i + 1) % n]);
        [(a[0] + (b[0] - a[0]) * f) * level, (a[1] + (b[1] - a[1]) * f) * level]
    }

    fn done(&self) -> bool {
        self.ran >= self.length
    }
}

/// A transition's effect at work, on the track going out and the one coming in.
#[derive(Clone, Debug)]
pub struct Rig {
    kit: Kit,
    rate: u32,
    plan: Plan,
    /// The outgoing track's speed (its own seconds for each second heard).
    speed: f64,
    tail_left: usize,
}

impl Rig {
    /// None when the transition has no effect (the equaliser alone isn't a rig's).
    /// `recent` is what the track going out has just played (its last seconds), which a spinback or a scratch pulls back
    /// through.
    pub fn new(fx: &Fx, plan: &Plan, rate: u32, out_speed: f64, recent: &[[f32; 2]]) -> Option<Rig> {
        let effect = fx.effect?;
        let speed = out_speed.max(0.1);
        let heard = |s: f64| (s / speed * f64::from(rate)).max(1.0);
        let period_frames = (fx.period / speed * f64::from(rate)).round().max(1.0) as usize;
        let kit = match effect {
            Effect::Echo => {
                let bar = 4.0 * fx.period;
                Kit::Echo { line: vec![[0.0; 2]; period_frames], at: 0, tone: [0.0; 2], send_from: (plan.out_end - bar).max(plan.mix_at), send_to: plan.out_end }
            }
            Effect::Sweep => Kit::Sweep { out: [Bq::made(rate, 18_000.0, 1.2, false); 2], inc: [Bq::made(rate, HIGH_HZ, 1.2, true); 2], count: 0 },
            Effect::Reverb => {
                let scale = rate as f32 / 44_100.0;
                let combs = [1557usize, 1617, 1491, 1422].iter().map(|n| Comb { line: vec![0.0; ((*n as f32 * scale) as usize).max(2)], at: 0, store: 0.0 }).collect();
                let allpasses = [225usize, 556].iter().map(|n| Allpass { line: vec![0.0; ((*n as f32 * scale) as usize).max(2)], at: 0 }).collect();
                Kit::Reverb { combs, allpasses, send_from: (plan.out_end - 1.0).max(plan.mix_at) }
            }
            Effect::Trick(trick) => {
                let mut warp = Warp::new(trick, heard(plan.out_end - plan.mix_at), rate);
                warp.preload(recent);
                Kit::Warp(warp)
            }
        };
        Some(Rig { kit, rate, plan: *plan, speed, tail_left: (fx.tail * f64::from(rate)).round() as usize })
    }

    /// Frames of tail still to ring out after the track going out is over.
    pub fn tail_left(&self) -> usize {
        self.tail_left
    }

    /// The outgoing track at time `t` (seconds in it), one frame, and what the effect makes of it.
    fn out_frame(&mut self, a: [f32; 2], ga: f32, t: f64, over: bool) -> [f32; 2] {
        let rate = self.rate as f32;
        match &mut self.kit {
            Kit::Warp(w) => {
                if w.done() {
                    [0.0, 0.0]
                } else {
                    let y = w.frame(a);
                    [y[0] * ga, y[1] * ga]
                }
            }
            Kit::Echo { line, at, tone, send_from, send_to } => {
                let sending = !over && t >= *send_from && t < *send_to;
                let heard = line[*at];
                // Each repeat a little darker, as an echo is.
                for c in 0..2 {
                    tone[c] += (heard[c] - tone[c]) * 0.6;
                }
                let input = if sending { a } else { [0.0; 2] };
                line[*at] = [input[0] + tone[0] * ECHO_FEEDBACK, input[1] + tone[1] * ECHO_FEEDBACK];
                *at = (*at + 1) % line.len();
                [a[0] * ga + heard[0] * ECHO_LEVEL, a[1] * ga + heard[1] * ECHO_LEVEL]
            }
            Kit::Sweep { out, count, .. } => {
                if (*count).is_multiple_of(32) {
                    let p = ((t - self.plan.mix_at) / (self.plan.out_end - self.plan.mix_at).max(1e-3)).clamp(0.0, 1.0) as f32;
                    let hz = 18_000.0 * (250.0f32 / 18_000.0).powf(p);
                    for f in out.iter_mut() {
                        f.set(rate, hz, 1.2, false);
                    }
                }
                *count += 1;
                [out[0].run(a[0]) * ga, out[1].run(a[1]) * ga]
            }
            Kit::Reverb { combs, allpasses, send_from } => {
                let sending = !over && t >= *send_from && t < self.plan.out_end;
                let input = if sending { (a[0] + a[1]) * 0.5 * 0.06 } else { 0.0 };
                let mut wet = 0.0;
                for c in combs.iter_mut() {
                    let y = c.line[c.at];
                    c.store = y * 0.7 + c.store * 0.3;
                    c.line[c.at] = input + c.store * 0.86;
                    c.at = (c.at + 1) % c.line.len();
                    wet += y;
                }
                for p in allpasses.iter_mut() {
                    let y = p.line[p.at];
                    p.line[p.at] = wet + y * 0.5;
                    p.at = (p.at + 1) % p.line.len();
                    wet = y - wet;
                }
                [a[0] * ga + wet * REVERB_LEVEL, a[1] * ga + wet * REVERB_LEVEL]
            }
        }
    }

    /// The incoming track, one frame.
    fn in_frame(&mut self, b: [f32; 2], gb: f32, t: f64) -> [f32; 2] {
        if let Kit::Sweep { inc, count, .. } = &mut self.kit {
            if (*count).is_multiple_of(32) {
                let p = ((t - self.plan.mix_at) / (self.plan.out_end - self.plan.mix_at).max(1e-3)).clamp(0.0, 1.0) as f32;
                let hz = HIGH_HZ * (10.0f32 / HIGH_HZ).powf((p / 0.95).min(1.0));
                for f in inc.iter_mut() {
                    f.set(self.rate as f32, hz, 1.2, true);
                }
            }
            return [inc[0].run(b[0]) * gb, inc[1].run(b[1]) * gb];
        }
        [b[0] * gb, b[1] * gb]
    }

    /// Mixes a piece of a transition: `left` (the track going out; ignored once `over`) and `right` (the one coming in),
    /// each at its gain, into `mixed`. `t0` is the time in the outgoing track at the piece's start.
    #[allow(clippy::too_many_arguments)]
    pub fn mix(&mut self, left: &[f32], right: &[f32], ga: &[f32], gb: &[f32], t0: f64, over: bool, mixed: &mut Vec<[f32; 2]>) {
        let step = self.speed / f64::from(self.rate);
        let (l, r) = (left.as_chunks::<2>().0, right.as_chunks::<2>().0);
        for (i, b) in r.iter().enumerate() {
            let t = t0 + i as f64 * step;
            let a = if over { [0.0; 2] } else { l.get(i).copied().unwrap_or([0.0; 2]) };
            let x = self.out_frame(a, ga.get(i).copied().unwrap_or(0.0), t, over);
            let y = self.in_frame(*b, gb.get(i).copied().unwrap_or(1.0), t);
            mixed.push([x[0] + y[0], x[1] + y[1]]);
        }
        if over {
            self.tail_left = self.tail_left.saturating_sub(r.len());
        }
    }
}


#[cfg(test)]
#[path = "autodj_fx_tests.rs"]
mod tests;

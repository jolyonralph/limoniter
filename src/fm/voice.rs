//! One note. It's made a tick at a time, always of the same length and counted from its own beginning, and handed out
//! as it's asked for, so the sound is the same whatever the blocks. In each tick the settings, envelopes and slow
//! waves are worked out once, and everything moves evenly from where it was to there.

use super::analogue::{self, Analogue};
use super::down::{Down, Weights};
use super::envelope::{Envelope, SILENT};
use super::phaser::Phaser;
use super::order::{Order, heard, joined};
use super::patch::*;
use super::waves::{Table, Waves, sine};
use super::{BENT, EXPRESSION, LOUDNESS, MOST, PANNED, PRESSED, SENT_CHORUS, SENT_REVERB, STACKS, TICK, TOTAL, WHEEL, simple};

/// Copies worked out side by side.
const LANES: usize = 4;
/// What every note is turned down by, to leave room for many at once: as the SoundFont player does.
const ROOM: f32 = 0.5;
const TURN: f32 = 1.0 / 4_294_967_296.0;
/// How long a change to a setting takes: a third of the way is left after this, in seconds.
const EASE: f32 = 0.006;
/// How much of the way a setting goes in a tick.
pub fn easing(rate: f32) -> f32 {
    1.0 - (-(TICK as f32) / rate / EASE).exp()
}

/// The longest a note is waited for once all its envelopes are done, for a filter to stop ringing.
const LONGEST_RING: f32 = 10.0;

type Sound = [f32; MOST];

/// Room to work in, one for the whole instrument.
pub struct Desk {
    /// What each operator makes in each copy.
    made: Box<[[Sound; LANES]; OPS]>,
    /// How far each is pushed, in turns.
    push: Box<[[Sound; LANES]; OPS]>,
    left: Sound,
    right: Sound,
    /// The copies of notes sounding, in all.
    pub stacks: usize,
}

impl Desk {
    pub fn new() -> Desk {
        Desk { made: Box::new([[[0.0; MOST]; LANES]; OPS]), push: Box::new([[[0.0; MOST]; LANES]; OPS]), left: [0.0; MOST], right: [0.0; MOST], stacks: 0 }
    }
}

/// What every note needs to know that isn't its own.
pub struct Shared {
    pub waves: &'static Waves,
    pub weights: &'static Weights,
    /// The speakers' rate, and how many times that the operators run at.
    pub rate: f32,
    pub over: usize,
    /// The settings and the controllers as they're to be.
    pub wanted: [f32; TOTAL],
    /// Which settings are steps, and how much of its way each of the others goes in a tick.
    pub steps: Vec<usize>,
    pub ease: [f32; TOTAL],
}

/// What an operator's settings come to, apart from its envelope.
#[derive(Clone, Copy, Default)]
struct Slow {
    /// Times the note's pitch, or hertz if it's fixed.
    pitch: f64,
    level: f32,
    speed: f32,
}

#[derive(Clone, Copy)]
struct Wander {
    phase: f32,
    /// Ones gone by, so each of a random wave's steps can be told from the rest.
    round: u32,
    value: f32,
}

#[derive(Clone, Copy)]
struct One {
    phase: [u32; OPS],
    /// What a ring of operators holds back for a sample.
    held: [f32; OPS],
    /// The noise's last two places, and the number they came from.
    noise: [(u32, f32, f32); OPS],
}

/// The filter's two halves of two channels.
type Rings = [[[f32; 2]; 2]; 2];

#[derive(Clone)]
pub struct Voice {
    pub on: bool,
    pub key: u8,
    velocity: f32,
    let_go: bool,
    /// It goes on with its own settings, as the instrument has changed to another sound.
    pub left_behind: bool,
    /// Ticks since it began, and how long that is.
    age: u32,
    seconds: f32,
    seed: u32,

    values: [f32; TOTAL],
    /// With the simple controls worked in.
    worked: [f32; TOTAL],
    pub settled: bool,
    /// The last tick had settings that were only that tick's.
    passing: bool,
    biting: bool,
    /// A change that can't be smooth is made while the note's faded to nothing: how far from that it is.
    showing: f32,
    hiding: bool,
    /// How hard its own key is held, and how hard it's to be taken to be.
    pressure: f32,
    pub pressed: f32,

    slow: [Slow; OPS],
    envelopes: [Envelope; OPS],
    filter_envelope: Envelope,
    pitch_envelope: Envelope,
    wanders: [Wander; LFOS],
    order: Order,
    analogue: Analogue,
    pub copies: usize,
    each: [One; COPIES],
    /// How far from its own pitch it began, in semitones, and how much of that way it's gone.
    pub slide: f32,
    slid: f32,

    // Where everything got to in the last tick.
    levels: [f32; OPS],
    joins: [f32; OPS * OPS],
    steps: [[f64; COPIES]; OPS],
    gains: [[[f32; 2]; COPIES]; OPS],
    to_gains: [[[f32; 2]; COPIES]; OPS],
    drive: f32,
    post: [f32; 2],
    sends: [f32; 2],
    stereo: bool,

    down: [Down; 2],
    steady: [[f32; 2]; 2],
    rings: Rings,
    pub phaser: Phaser,
    /// The numbers of each half, as they were.
    filter: Option<[[f32; 5]; 2]>,

    made: [[f32; TICK]; 2],
    /// What's sent at the tick's start, and how it changes: reverb, then chorus.
    sent: [[f32; 2]; 2],
    given: usize,
    pub loud: f32,
    /// Ticks for which nothing more could come but the filter's ringing, and for which nothing has.
    ending: u32,
    quiet: u32,
}

/// A number that looks like chance but is the same for the same note every time.
pub fn chance(seed: u32) -> u32 {
    let mut x = seed.wrapping_add(0x9E37_79B9);
    x = (x ^ x >> 16).wrapping_mul(0x21F0_AAAD);
    x = (x ^ x >> 15).wrapping_mul(0x735A_2D97);
    x ^ x >> 15
}

/// From 0 to 1.
pub fn share(seed: u32) -> f32 {
    chance(seed) as f32 * TURN
}

/// The filter's numbers: three it works by, how much of the band it takes away, and the gain after.
fn filter_numbers(hertz: f32, k: f32, gain: f32, rate: f32) -> [f32; 5] {
    let g = (std::f32::consts::PI * hertz.clamp(20.0, 0.45 * rate) / rate).tan();
    let a = 1.0 / (1.0 + g * (g + k));
    [a, g * a, g * g * a, k, gain]
}

impl Voice {
    pub fn silent() -> Voice {
        Voice {
            on: false,
            key: 0,
            velocity: 0.0,
            let_go: false,
            left_behind: false,
            age: 0,
            seconds: 0.0,
            seed: 0,
            values: [0.0; TOTAL],
            worked: [0.0; TOTAL],
            settled: true,
            passing: false,
            biting: false,
            showing: 1.0,
            hiding: false,
            pressure: 0.0,
            pressed: 0.0,
            slow: [Slow::default(); OPS],
            envelopes: [Envelope::default(); OPS],
            filter_envelope: Envelope::default(),
            pitch_envelope: Envelope::default(),
            wanders: [Wander { phase: 0.0, round: 0, value: 0.0 }; LFOS],
            order: Order::default(),
            analogue: Analogue::silent(),
            copies: 1,
            each: [One { phase: [0; OPS], held: [0.0; OPS], noise: [(1, 0.0, 0.0); OPS] }; COPIES],
            slide: 0.0,
            slid: 1.0,
            levels: [0.0; OPS],
            joins: [0.0; OPS * OPS],
            steps: [[0.0; COPIES]; OPS],
            gains: [[[0.0; 2]; COPIES]; OPS],
            to_gains: [[[0.0; 2]; COPIES]; OPS],
            drive: 0.0,
            post: [0.0; 2],
            sends: [0.0; 2],
            stereo: false,
            down: [Down::default(); 2],
            steady: [[0.0; 2]; 2],
            rings: [[[0.0; 2]; 2]; 2],
            phaser: Phaser::default(),
            filter: None,
            made: [[0.0; TICK]; 2],
            sent: [[0.0; 2]; 2],
            given: TICK,
            loud: 0.0,
            ending: 0,
            quiet: 0,
        }
    }

    pub fn start(&mut self, shared: &Shared, desk: &mut Desk, (key, velocity): (u8, u8), seed: u32, slide: f32) {
        self.stop(desk);
        *self = Voice { on: true, key, velocity: f32::from(velocity) / 127.0, seed, values: shared.wanted, slide, slid: 0.0, ..Voice::silent() };
        let v = self.values;
        self.take_copies(v[UNISON] as usize, desk);
        for i in 0..OPS {
            self.envelopes[i] = Envelope::new(&v[op_envelope(i, 0)..], true);
        }
        if Synth::of(v[SYNTH]) == Synth::Analogue {
            // The first operator's envelope is the loudness's, as there are no operators.
            self.envelopes[0] = Envelope::new(&v[amp_envelope(0)..], true);
        }
        self.analogue.start(seed, v[DRIFT]);
        self.filter_envelope = Envelope::new(&v[filter_envelope(0)..], false);
        self.pitch_envelope = Envelope::new(&v[pitch_envelope(0)..], false);
        for (i, wander) in self.wanders.iter_mut().enumerate() {
            let synced = v[lfo(i, LFO_SYNC)] >= 0.5;
            wander.phase = if synced { v[lfo(i, LFO_PHASE)].fract() } else { share(seed ^ 0x100 << i) };
        }
    }

    pub fn stop(&mut self, desk: &mut Desk) {
        if std::mem::take(&mut self.on) {
            desk.stacks -= self.copies;
        }
    }

    pub fn release(&mut self) {
        self.let_go = true;
    }

    /// Goes on as another key's note, sliding there from where it is if there's a glide. One that was dying away is
    /// struck again.
    pub fn go_to(&mut self, key: u8, velocity: u8, pressed: f32) {
        self.slide = f32::from(self.key) + self.sliding() - f32::from(key);
        (self.slid, self.key, self.pressed) = (0.0, key, pressed);
        // What goes by the key and the touch is worked out again.
        self.settled = false;
        if std::mem::take(&mut self.let_go) {
            self.velocity = f32::from(velocity) / 127.0;
            for (i, envelope) in self.envelopes.iter_mut().enumerate() {
                let analogue = i == 0 && Synth::of(self.values[SYNTH]) == Synth::Analogue;
                envelope.again(&self.values[if analogue { amp_envelope(0) } else { op_envelope(i, 0) }..]);
            }
            self.filter_envelope.again(&self.values[filter_envelope(0)..]);
            self.pitch_envelope.again(&self.values[pitch_envelope(0)..]);
            // Not from nothing, which is what a new note is known by.
            (self.age, self.ending, self.quiet) = (1, 0, 0);
        }
    }

    /// Goes from however many copies it has to so many, or as many as there's still room for.
    fn take_copies(&mut self, wanted: usize, desk: &mut Desk) {
        let others = if self.age == 0 { desk.stacks } else { desk.stacks - self.copies };
        let from = if self.age == 0 { 0 } else { self.copies };
        self.copies = wanted.min(STACKS.saturating_sub(others)).clamp(1, COPIES);
        desk.stacks = others + self.copies;
        for c in from..self.copies {
            // All but the first begin somewhere else in time, the same for all the operators so that the sound's the same.
            let late = if c == 0 { 0.0 } else { share(self.seed ^ 0x1_0000 << c) };
            for i in 0..OPS {
                let turns = self.values[op(i, PHASE)] + if c == 0 { 0.0 } else { late * self.values[op(i, RATIO)] };
                self.each[c].phase[i] = (f64::from(turns.fract()) * 4_294_967_296.0) as u64 as u32;
                self.each[c].held[i] = 0.0;
                self.each[c].noise[i].0 = chance(self.seed ^ (c * OPS + i) as u32) | 1;
            }
        }
    }

    /// Adds the next stretch to two buffers, and says the note is over when it is.
    pub fn render(&mut self, shared: &Shared, desk: &mut Desk, left: &mut [f32], right: &mut [f32], mut sends: Option<&mut crate::engine::effects::Sends>) -> bool {
        let mut done = 0;
        while done < left.len() {
            if !self.on {
                return false;
            }
            if self.given == TICK {
                if !self.tick(shared, desk) {
                    self.stop(desk);
                    return false;
                }
                self.given = 0;
            }
            let n = (TICK - self.given).min(left.len() - done);
            for i in 0..n {
                let (l, r) = (self.made[0][self.given + i], self.made[1][self.given + i]);
                left[done + i] += l;
                right[done + i] += r;
            }
            if let Some(sends) = &mut sends
                && self.sent != [[0.0; 2]; 2]
            {
                sends.used = true;
                for (to, [from, by]) in [&mut sends.reverb, &mut sends.chorus].into_iter().zip(self.sent) {
                    for i in 0..n {
                        let at = self.given + i;
                        to[done + i] += (self.made[0][at] + self.made[1][at]) * 0.5 * (from + by * at as f32);
                    }
                }
            }
            self.given += n;
            done += n;
        }
        self.on
    }

    /// Takes the settings some of the way to what's wanted; true if any changed.
    fn ease(&mut self, shared: &Shared, desk: &mut Desk) -> bool {
        let mut changed = false;
        self.hiding &= !self.left_behind;
        if self.hiding && self.showing <= 0.0 {
            for step in &shared.steps {
                self.values[*step] = shared.wanted[*step];
            }
            if self.values[UNISON] as usize != self.copies {
                self.take_copies(self.values[UNISON] as usize, desk);
            }
            (self.hiding, changed) = (false, true);
        }
        if self.settled {
            return changed;
        }
        // The controllers are heard by every note.
        let from = if self.left_behind { COUNT } else { 0 };
        let mut moving = 0u32;
        for ((v, to), ease) in self.values[from..].iter_mut().zip(&shared.wanted[from..]).zip(&shared.ease[from..]) {
            let way = to - *v;
            let near = way.abs() <= to.abs() * 1e-4 + 1e-6;
            *v = if near { *to } else { *v + way * ease };
            moving |= u32::from(!near);
        }
        self.settled = moving == 0;
        if moving != 0 && !self.left_behind && shared.steps.iter().any(|s| self.values[*s] != shared.wanted[*s]) {
            self.hiding = true;
        }
        true
    }

    /// Adds what the routes bring to the settings; true if they reach past what's worked out afresh in every tick.
    fn routes(&self, v: &mut [f32; TOTAL]) -> bool {
        let pressure = v[PRESSED].max(self.pressure);
        let key = (f32::from(self.key) - 60.0) / 60.0;
        let from = [0.0, self.wanders[0].value, self.wanders[1].value, self.pitch_envelope.value, self.filter_envelope.value, self.velocity, key, v[WHEEL], pressure, v[BENT], share(self.seed)];
        const { assert!(SOURCES == 11) };
        let joins = (0..ROUTES).filter_map(|r| {
            let of = |what| self.worked[route(r, what)];
            let (source, by, to) = (of(FROM) as usize, of(BY) as usize, of(TO) as usize);
            // Routes don't move routes, and nothing goes smoothly between two steps.
            let on = source > 0 && of(AMOUNT) != 0.0 && to < route(0, 0) && SETTINGS[to].kind != Kind::Step;
            on.then(|| (to, from[source.min(SOURCES - 1)] * if by == 0 { 1.0 } else { from[by.min(SOURCES - 1)] } * of(AMOUNT)))
        });
        let deep = joins.clone().any(|(to, _)| to < WHOLE_FROM || (BRIGHTNESS..=SPACE).contains(&to) || matches!(to, SPREAD | DETUNE));
        if deep {
            *v = self.values;
        }
        for (to, by) in joins {
            let setting = &SETTINGS[to];
            let value = if setting.kind == Kind::Ratio { v[to] * (setting.high / setting.low).powf(by) } else { v[to] + (setting.high - setting.low) * by };
            v[to] = clean(to, value);
        }
        if deep && simple::used(v) {
            simple::apply(v, self.seconds);
        }
        deep
    }

    /// What's the same from tick to tick unless a setting is changed.
    fn work_out(&mut self, v: &[f32; TOTAL]) {
        let key = f32::from(self.key);
        let share = 1.0 / (self.copies as f32).sqrt();
        self.stereo = v[SPREAD] != 0.0 && self.copies > 1 || self.gains.iter().flatten().any(|[l, r]| l != r);
        for i in 0..OPS {
            let s = &v[op(i, 0)..op(i, 0) + KEY_SPEED + 1];
            let octaves = (key - s[KEY_POINT]) / 12.0;
            let scaled = (octaves.max(0.0) * s[KEY_ABOVE] + (-octaves).max(0.0) * s[KEY_BELOW]) / 20.0;
            let touch = if s[TOUCH] == 0.0 { 1.0 } else { self.velocity.max(1e-3).powf(2.0 * s[TOUCH]) };
            self.slow[i] = Slow {
                pitch: f64::from(if s[FIXED] >= 0.5 { s[HERTZ] } else { s[RATIO] }) * if s[FINE] == 0.0 { 1.0 } else { (f64::from(s[FINE]) / 1200.0).exp2() },
                level: s[LEVEL] * touch * if scaled == 0.0 { 1.0 } else { 10f32.powf(scaled).min(4.0) },
                speed: (s[KEY_SPEED] * (key - 60.0) / 12.0 + s[TOUCH_SPEED] * (self.velocity - 0.5) * 4.0).exp2(),
            };
            for c in 0..self.copies {
                let pan = (s[PAN] + v[SPREAD] * self.apart(c)).clamp(-1.0, 1.0);
                self.to_gains[i][c] = panned(pan).map(|g| g * s[HEARD] * share);
                self.stereo |= pan != 0.0 && s[HEARD] != 0.0;
            }
        }
    }

    /// Where a copy is among the others, from -1 to 1.
    fn apart(&self, copy: usize) -> f32 {
        if self.copies == 1 { 0.0 } else { copy as f32 * 2.0 / (self.copies - 1) as f32 - 1.0 }
    }

    /// The slow waves' next values.
    fn wander(&mut self, v: &[f32; TOTAL], seconds: f32) {
        for (i, wander) in self.wanders.iter_mut().enumerate() {
            let s = &v[lfo(i, 0)..];
            let age = self.seconds - s[LFO_DELAY];
            if age < 0.0 {
                wander.value = 0.0;
                continue;
            }
            let phase = wander.phase + s[LFO_RATE] * seconds;
            wander.round = wander.round.wrapping_add(phase as u32);
            wander.phase = phase.fract();
            let p = wander.phase;
            let random = |round: u32| share(self.seed ^ round.wrapping_mul(0x9E37).wrapping_add(i as u32 * 77)) * 2.0 - 1.0;
            let value = match s[LFO_WAVE] as usize {
                0 => sine(p),
                1 => if p < 0.25 { 4.0 * p } else if p < 0.75 { 2.0 - 4.0 * p } else { 4.0 * p - 4.0 },
                2 => 2.0 * p - 1.0,
                3 => 1.0 - 2.0 * p,
                4 => if p < 0.5 { 1.0 } else { -1.0 },
                5 => random(wander.round),
                _ => {
                    let (a, b) = (random(wander.round), random(wander.round.wrapping_add(1)));
                    a + (b - a) * p * p * (3.0 - 2.0 * p)
                }
            };
            wander.value = value * if age < s[LFO_FADE] { age / s[LFO_FADE] } else { 1.0 };
        }
    }

    /// Makes the next tick; false if there's nothing left to make.
    fn tick(&mut self, shared: &Shared, desk: &mut Desk) -> bool {
        let first = self.age == 0;
        let seconds = TICK as f32 / shared.rate;
        self.seconds = self.age as f32 * seconds;
        let mut changed = self.ease(shared, desk) || first;
        let bites = simple::bites(&self.values, self.seconds);
        if changed || bites || self.biting {
            (self.biting, changed) = (bites, true);
            self.worked = self.values;
            if simple::used(&self.values) {
                simple::apply(&mut self.worked, self.seconds);
            }
        }
        self.pressure += (self.pressed - self.pressure) * shared.ease[PRESSED];
        let mut v = self.worked;
        let passing = self.routes(&mut v);
        if changed || passing || self.passing {
            self.work_out(&v);
        }
        self.passing = passing;
        self.wander(&v, seconds);
        self.age += 1;

        let filter_at = self.filter_envelope.tick(&v[filter_envelope(0)..], seconds, self.let_go, false);
        let pitch_at = self.pitch_envelope.tick(&v[pitch_envelope(0)..], seconds, self.let_go, false);

        // The pitches.
        self.slid = if v[GLIDE] > seconds { (self.slid + seconds / v[GLIDE]).min(1.0) } else { 1.0 };
        let semitones = f32::from(self.key) + self.sliding() + v[TUNE] + v[BENT] * v[BEND_RANGE] + v[PITCH_DEPTH] * (pitch_at - v[PITCH_CENTRE]);
        let played = 440.0 * ((f64::from(semitones) - 69.0) / 12.0).exp2();
        let mut detuned = [1f64; COPIES];
        if self.copies > 1 {
            detuned = std::array::from_fn(|c| (f64::from(self.apart(c) * v[DETUNE]) / 1200.0).exp2());
        }

        // The sound, at the fast rate, and whether the note's over but for what still rings.
        let m = TICK * shared.over;
        let analogue = Synth::of(v[SYNTH]) == Synth::Analogue;
        let over = if analogue { self.ladder(shared, desk, &v, (played, &detuned), (filter_at, semitones), m) } else { self.fm(shared, desk, &v, (played, &detuned), first, m) };
        let sides = 1 + usize::from(self.stereo);
        let mut out = [[0f32; TICK]; 2];
        self.down[0].run(shared.weights, &desk.left[..m], &mut out[0]);
        if self.stereo {
            self.down[1].run(shared.weights, &desk.right[..m], &mut out[1]);
        }
        // Without any part that's steady, which would thump as the note came and went.
        let keep = 1.0 - std::f32::consts::TAU * 4.0 / shared.rate;
        for (out, held) in out.iter_mut().zip(&mut self.steady).take(sides) {
            for s in out {
                let now = *s - held[0] + keep * held[1];
                *held = [*s, now];
                *s = now;
            }
        }
        if !analogue {
            self.filter(&mut out[..sides], &v, filter_at, semitones, shared.rate);
        }
        self.phaser.run(&mut out[..sides], (v[PHASER], v[PHASER_RATE], v[PHASER_AGAIN]), shared.rate);
        if !self.stereo {
            self.phaser.as_one();
            out[1] = out[0];
            (self.down[1], self.steady[1], self.rings[1]) = (self.down[0], self.steady[0], self.rings[0]);
        }
        self.finish(&out, &v, first);

        if over {
            self.ending += 1;
            self.quiet = if self.loud < SILENT { self.quiet + 1 } else { 0 };
        } else {
            (self.ending, self.quiet) = (0, 0);
        }
        // Two ticks is longer than the filter down to the speakers' rate takes.
        self.quiet < 2 && self.ending as f32 * seconds < LONGEST_RING
    }

    /// The analogue synthesizer's sound for a tick; true once its envelope is over.
    fn ladder(&mut self, shared: &Shared, desk: &mut Desk, v: &[f32; TOTAL], (played, detuned): (f64, &[f64; COPIES]), (envelope, semitones): (f32, f32), m: usize) -> bool {
        let s = &v[amp_envelope(0)..amp_envelope(0) + LEVEL_4 + 1];
        let value = self.envelopes[0].tick(s, TICK as f32 / shared.rate, self.let_go, true);
        let over = self.envelopes[0].over(s);
        let share = 1.0 / (self.copies as f32).sqrt();
        let was_stereo = self.stereo;
        self.stereo = self.copies > 1 && v[SPREAD] != 0.0;
        if self.stereo && !was_stereo {
            (self.down[1], self.steady[1]) = (self.down[0], self.steady[0]);
        }
        let octaves = v[FOLLOW] * (semitones - 60.0) / 12.0 + v[FILTER_DEPTH] * envelope;
        let now = analogue::Now {
            v,
            waves: shared.waves,
            rate: shared.rate,
            over: shared.over,
            seconds: self.age as f32 * TICK as f32 / shared.rate,
            played,
            detuned: &detuned[..self.copies],
            gains: std::array::from_fn(|c| if c < self.copies { panned((v[SPREAD] * self.apart(c)).clamp(-1.0, 1.0)).map(|g| g * share) } else { [0.0; 2] }),
            loud: value * self.velocity.max(1e-3).powf(2.0 * v[TOUCHED]),
            cutoff: v[CUTOFF] * octaves.exp2(),
            stereo: self.stereo,
        };
        self.analogue.mix(&now, &mut desk.left[..m], &mut desk.right[..m]);
        self.drive(desk, v[DRIVE], m);
        self.analogue.finish(&mut desk.left[..m], &mut desk.right[..m], self.stereo);
        over
    }

    /// The operators' sound for a tick; true once every envelope that's heard is over.
    fn fm(&mut self, shared: &Shared, desk: &mut Desk, v: &[f32; TOTAL], (played, detuned): (f64, &[f64; COPIES]), first: bool, m: usize) -> bool {
        let seconds = TICK as f32 / shared.rate;
        let mut to_levels = [0f32; OPS];
        let mut over = true;
        for i in 0..OPS {
            let s = &v[op_envelope(i, 0)..op_envelope(i, 0) + LEVEL_4 + 1];
            let value = self.envelopes[i].tick(s, seconds * self.slow[i].speed, self.let_go, true);
            to_levels[i] = value * self.slow[i].level;
            over &= v[op(i, HEARD)] == 0.0 || self.envelopes[i].over(s);
        }
        let fast = f64::from(shared.rate) * shared.over as f64;
        let mut hertz = [0f32; OPS];
        let mut to_steps = [[0f64; COPIES]; OPS];
        for i in 0..OPS {
            let pitch = self.slow[i].pitch * if v[op(i, FIXED)] >= 0.5 { 1.0 } else { played };
            hertz[i] = pitch as f32;
            // What's far above hearing is let fade, or it would come round again as something else. It's by the rate
            // while playing live, so that an export has the same.
            to_levels[i] *= ((0.45 - hertz[i] / (2.0 * shared.rate)) * 10.0).clamp(0.0, 1.0);
            for (step, detuned) in to_steps[i].iter_mut().zip(&detuned[..self.copies]) {
                *step = (pitch * detuned / fast).min(0.49);
            }
        }

        // How they're joined.
        let mut to_joins = [0f32; OPS * OPS];
        let mut mask = 0u64;
        for (i, to) in to_joins.iter_mut().enumerate() {
            *to = v[joins(0, 0) + i] / std::f32::consts::TAU;
            mask |= u64::from(*to != 0.0 || self.joins[i] != 0.0) << i;
        }
        for i in 0..OPS {
            mask |= u64::from((0..self.copies).any(|c| self.to_gains[i][c] != [0.0; 2] || self.gains[i][c] != [0.0; 2])) << (OPS * OPS + i);
        }
        if first {
            (self.joins, self.steps, self.gains, self.drive) = (to_joins, to_steps, self.to_gains, v[DRIVE]);
        }
        if mask != self.order.mask {
            self.order = Order::new(mask, &self.joins);
        }

        // The sound.
        let moves = Moves { levels: to_levels, joins: to_joins, steps: to_steps, hertz };
        self.operators(shared, desk, v, &moves, m);
        self.drive(desk, v[DRIVE], m);
        (self.levels, self.joins, self.steps, self.gains) = (to_levels, to_joins, to_steps, self.to_gains);
        over
    }

    /// How far it still is from its own pitch, in semitones.
    pub fn sliding(&self) -> f32 {
        self.slide * (1.0 - self.slid)
    }

    /// Runs the operators, and mixes those that are heard into the desk's two sides.
    fn operators(&mut self, shared: &Shared, desk: &mut Desk, v: &[f32; TOTAL], to: &Moves, m: usize) {
        desk.left[..m].fill(0.0);
        desk.right[..m].fill(0.0);
        let part = 1.0 / m as f32;
        let silent: [bool; OPS] = std::array::from_fn(|i| self.order.needed & 1 << i == 0 || self.levels[i].abs() < SILENT && to.levels[i].abs() < SILENT);
        let waves: [Wave; OPS] = std::array::from_fn(|i| Wave::of(v[op(i, WAVE)]));
        let tables: [Option<&Table>; OPS] = std::array::from_fn(|i| {
            if silent[i] || matches!(waves[i], Wave::Sine | Wave::Noise) {
                return None;
            }
            // Pushed about it goes faster for moments, but nothing that can be heard may be lost.
            let pushed: f32 = (0..OPS).filter(|from| !silent[*from]).map(|from| (to.joins[from * OPS + i] * std::f32::consts::TAU * to.levels[from]).abs() * to.hertz[from]).sum();
            shared.waves.table(waves[i], (to.hertz[i] + pushed).min(to.hertz[i] * 3.0), 1.5 * shared.rate)
        });
        let order = self.order;
        for first in (0..self.copies).step_by(LANES) {
            let lanes = LANES.min(self.copies - first);
            for group in &order.groups[..usize::from(order.count)] {
                let (from, until) = (usize::from(group.from), usize::from(group.to) + 1);
                for j in order.ops[from..until].iter().map(|o| usize::from(*o)).filter(|j| !silent[*j]) {
                    for lane in 0..lanes {
                        let push = &mut desk.push[j][lane][..m];
                        let turned = (to.steps[j][first + lane] - self.steps[j][first + lane]) as f32 * 0.5 * part;
                        if turned == 0.0 {
                            push.fill(0.0);
                        } else {
                            // A pitch on the move: how far that is from going at its middle speed all through.
                            for (n, p) in push.iter_mut().enumerate() {
                                *p = turned * n as f32 * (n as f32 - m as f32);
                            }
                        }
                        for i in order.ops[..from].iter().map(|o| usize::from(*o)).filter(|i| !silent[*i] && joined(order.mask, *i, j)) {
                            let (was, by) = (self.joins[i * OPS + j], (to.joins[i * OPS + j] - self.joins[i * OPS + j]) * part);
                            let made = &desk.made[i][lane][..m];
                            if by == 0.0 {
                                push.iter_mut().zip(made).for_each(|(p, s)| *p += s * was);
                            } else {
                                push.iter_mut().zip(made).enumerate().for_each(|(n, (p, s))| *p += s * (was + by * n as f32));
                            }
                        }
                        if !group.ring || waves[j] == Wave::Noise {
                            let one = &mut self.each[first + lane];
                            let step = step_of(self.steps[j][first + lane], to.steps[j][first + lane]);
                            let level = (self.levels[j], (to.levels[j] - self.levels[j]) * part);
                            let made = &mut desk.made[j][lane][..m];
                            match (waves[j], tables[j]) {
                                (Wave::Noise, _) => noise(made, one.phase[j], step, level, &mut one.noise[j]),
                                (_, Some(table)) => run(made, push, one.phase[j], step, level, |t| table.at(t)),
                                _ => run(made, push, one.phase[j], step, level, sine),
                            }
                        }
                    }
                }
                if group.ring {
                    self.ring(shared, desk, to, &order.ops[from..until], (&silent, &waves, &tables), (first, m));
                }
            }
            for c in first..first + lanes {
                for i in 0..OPS {
                    let step = step_of(self.steps[i][c], to.steps[i][c]);
                    self.each[c].phase[i] = self.each[c].phase[i].wrapping_add(step.wrapping_mul(m as u32));
                    if silent[i] {
                        self.each[c].held[i] = 0.0;
                    }
                    if silent[i] || !heard(order.mask, i) {
                        continue;
                    }
                    let (was, now) = (self.gains[i][c], self.to_gains[i][c]);
                    let made = &desk.made[i][c - first][..m];
                    for (side, out) in [&mut desk.left, &mut desk.right].into_iter().enumerate().take(1 + usize::from(self.stereo)) {
                        let (gain, by) = (was[side], (now[side] - was[side]) * part);
                        if by == 0.0 {
                            out[..m].iter_mut().zip(made).for_each(|(o, s)| *o += s * gain);
                        } else {
                            out[..m].iter_mut().zip(made).enumerate().for_each(|(n, (o, s))| *o += s * (gain + by * n as f32));
                        }
                    }
                }
            }
        }
    }

    /// Operators that push themselves or one another round, a sample at a time, with up to four copies side by side.
    fn ring(&mut self, shared: &Shared, desk: &mut Desk, to: &Moves, ops: &[u8], (silent, waves, tables): Pieces, (first, m): (usize, usize)) {
        struct Join {
            from: usize,
            held: bool,
            by: f32,
            change: f32,
        }
        struct Op<'a> {
            op: usize,
            joins: (usize, usize),
            phase: [u32; LANES],
            step: [u32; LANES],
            level: f32,
            change: f32,
            /// How much of what it makes goes at once into what's held back.
            through: f32,
            table: Option<&'a Table>,
            made_already: bool,
        }
        let part = 1.0 / m as f32;
        let order = self.order;
        let lanes = LANES.min(self.copies - first);
        let mut list: [Join; OPS * OPS] = std::array::from_fn(|_| Join { from: 0, held: false, by: 0.0, change: 0.0 });
        let mut count = 0;
        let mut each: [Option<Op>; OPS] = [const { None }; OPS];
        let mut many = 0;
        for j in ops.iter().map(|o| usize::from(*o)).filter(|j| !silent[*j]) {
            let begun = count;
            let mut hardest = 0f32;
            // Those held back first and the newest last: a processor can be getting on with the rest meanwhile.
            let at_j = usize::from(order.place[j]);
            for i in order.ops[at_j..].iter().chain(&order.ops[..at_j]).filter(|i| ops.contains(i)).map(|o| usize::from(*o)).filter(|i| !silent[*i]) {
                let held = |from: usize, to: usize| order.place[from] >= order.place[to];
                let at = i * OPS + j;
                if joined(order.mask, i, j) {
                    list[count] = Join { from: i, held: held(i, j), by: self.joins[at], change: (to.joins[at] - self.joins[at]) * part };
                    count += 1;
                }
                if joined(order.mask, j, i) && held(j, i) {
                    hardest = hardest.max((to.joins[j * OPS + i] * to.levels[j]).abs() * std::f32::consts::TAU);
                }
            }
            // What's held back is smoothed, more the harder it pushes. Without that, an operator pushing itself hard
            // jumps back and forth with every sample, which is a hiss: past 1.8 / (1 + how hard) it can't, and the
            // rest keeps its wave's own jumps from being so sudden that they fold back. At four times the rate it's
            // as smooth in time.
            let at_two = (1.8 / (1.0 + hardest)).min(1.0) / (1.0 + (hardest - 0.8).max(0.0) * 0.5);
            let lane = |c: usize| (c < lanes).then_some(first + c);
            each[many] = Some(Op {
                op: j,
                joins: (begun, count),
                phase: std::array::from_fn(|c| lane(c).map_or(0, |c| self.each[c].phase[j])),
                step: std::array::from_fn(|c| lane(c).map_or(0, |c| step_of(self.steps[j][c], to.steps[j][c]))),
                level: self.levels[j],
                change: (to.levels[j] - self.levels[j]) * part,
                through: 1.0 - (1.0 - at_two).powf(2.0 / shared.over as f32),
                table: tables[j],
                made_already: waves[j] == Wave::Noise,
            });
            many += 1;
        }
        let mut now = [[0f32; LANES]; OPS];
        let mut held: [[f32; LANES]; OPS] = std::array::from_fn(|i| std::array::from_fn(|c| if c < lanes { self.each[first + c].held[i] } else { 0.0 }));
        for n in 0..m {
            for o in each[..many].iter_mut().flatten() {
                let mut x: [f32; LANES] = std::array::from_fn(|c| desk.push[o.op][c][n] + o.phase[c] as i32 as f32 * TURN);
                for join in &list[o.joins.0..o.joins.1] {
                    let from = if join.held { &held[join.from] } else { &now[join.from] };
                    let by = join.by + join.change * n as f32;
                    for c in 0..LANES {
                        x[c] += from[c] * by;
                    }
                }
                let level = o.level + o.change * n as f32;
                let y: [f32; LANES] = if o.made_already {
                    std::array::from_fn(|c| desk.made[o.op][c][n])
                } else if let Some(table) = o.table {
                    std::array::from_fn(|c| if c < lanes { table.at(x[c]) * level } else { 0.0 })
                } else {
                    x.map(|x| sine(x) * level)
                };
                for c in 0..LANES {
                    o.phase[c] = o.phase[c].wrapping_add(o.step[c]);
                    held[o.op][c] += (y[c] - held[o.op][c]) * o.through;
                    desk.made[o.op][c][n] = y[c];
                }
                now[o.op] = y;
            }
        }
        for c in 0..lanes {
            for i in ops {
                let i = usize::from(*i);
                self.each[first + c].held[i] = held[i][c];
            }
        }
    }

    /// The drive: each note by itself, so that chords stay clear.
    fn drive(&mut self, desk: &mut Desk, to: f32, m: usize) {
        let from = std::mem::replace(&mut self.drive, to);
        if from == 0.0 && to == 0.0 {
            return;
        }
        // How hard it's pushed, what brings it back to about as loud, and how much of the sound goes through it.
        let numbers = |drive: f32| {
            let push = 1.0 + drive * drive * 30.0;
            [push, 0.5 / soft(push * 0.5), (drive * 5.0).min(1.0)]
        };
        let (a, b) = (numbers(from), numbers(to));
        let by: [f32; 3] = std::array::from_fn(|i| (b[i] - a[i]) / m as f32);
        for side in [&mut desk.left, &mut desk.right].into_iter().take(1 + usize::from(self.stereo)) {
            for (n, s) in side[..m].iter_mut().enumerate() {
                let [push, back, share] = [0, 1, 2].map(|i| a[i] + by[i] * n as f32);
                *s += (soft(*s * push) * back - *s) * share;
            }
        }
    }

    fn filter(&mut self, sides: &mut [[f32; TICK]], v: &[f32; TOTAL], envelope: f32, semitones: f32, rate: f32) {
        let kind = v[FILTER] as usize;
        if kind == 0 {
            (self.filter, self.rings) = (None, [[[0.0; 2]; 2]; 2]);
            return;
        }
        let octaves = v[FOLLOW] * (semitones - 60.0) / 12.0 + v[FILTER_DEPTH] * envelope;
        let hertz = (v[CUTOFF] * octaves.exp2()).min(20_000.0);
        let steep = v[STEEP] >= 0.5;
        // With no resonance, as flat as can be. The gentler half of a steep one stays as it is.
        let k = if steep { 0.765 * 0.05f32.powf(v[RESONANCE]) } else { std::f32::consts::SQRT_2 * 0.028f32.powf(v[RESONANCE]) };
        // A peak is loud, so the whole is turned down by some of it.
        let gain = if v[RESONANCE] == 0.0 { 1.0 } else { (k / if steep { 0.765 } else { std::f32::consts::SQRT_2 }).powf(0.35) };
        let to = [filter_numbers(hertz, k, gain, rate), filter_numbers(hertz, 1.848, 1.0, rate)];
        let was = self.filter.replace(to).unwrap_or(to);
        for half in 0..1 + usize::from(steep) {
            let (was, to) = (was[half], to[half]);
            let by: [f32; 5] = std::array::from_fn(|i| (to[i] - was[i]) / TICK as f32);
            for (side, rings) in sides.iter_mut().zip(&mut self.rings) {
                let [mut one, mut two] = rings[half];
                for (n, s) in side.iter_mut().enumerate() {
                    let [a, b, c, k, gain] = [0, 1, 2, 3, 4].map(|i| was[i] + by[i] * (n + 1) as f32);
                    let three = *s - two;
                    let band = a * one + b * three;
                    let low = two + b * one + c * three;
                    (one, two) = (2.0 * band - one, 2.0 * low - two);
                    *s = gain * match kind {
                        1 => low,
                        2 => band * k,
                        3 => *s - k * band - low,
                        _ => *s - k * band,
                    };
                }
                // So small a number takes a processor long to work with.
                let still = |x: f32| if x.abs() < 1e-20 { 0.0 } else { x };
                rings[half] = [still(one), still(two)];
            }
        }
    }

    /// Puts the note's level and place on it, and hands it over.
    fn finish(&mut self, out: &[[f32; TICK]; 2], v: &[f32; TOTAL], first: bool) {
        self.showing = (self.showing + if self.hiding { -0.125 } else { 0.125 }).clamp(0.0, 1.0);
        let level = v[VOLUME] * v[LOUDNESS] * v[EXPRESSION] * self.showing * ROOM;
        let post = panned((v[PANNING] + v[PANNED]).clamp(-1.0, 1.0)).map(|g| g * level);
        let sends = [(v[REVERB] + v[SENT_REVERB]).min(1.0), (v[CHORUS] + v[SENT_CHORUS]).min(1.0)];
        if first {
            (self.post, self.sends) = (post, sends);
        }
        self.loud = 0.0;
        for side in 0..2 {
            let (from, by) = (self.post[side], (post[side] - self.post[side]) / TICK as f32);
            let mut loud = 0f32;
            for (n, (made, s)) in self.made[side].iter_mut().zip(&out[side]).enumerate() {
                *made = s * (from + by * n as f32);
                loud = loud.max(made.abs());
            }
            self.loud = self.loud.max(loud);
            self.sent[side] = [self.sends[side], (sends[side] - self.sends[side]) / TICK as f32];
        }
        (self.post, self.sends) = (post, sends);
    }
}

type Pieces<'a> = (&'a [bool; OPS], &'a [Wave; OPS], &'a [Option<&'a Table>; OPS]);

/// Where everything is to be by the end of a tick.
struct Moves {
    levels: [f32; OPS],
    /// In turns.
    joins: [f32; OPS * OPS],
    steps: [[f64; COPIES]; OPS],
    hertz: [f32; OPS],
}

/// The middle of two speeds, as the phase counts.
pub fn step_of(was: f64, now: f64) -> u32 {
    ((was + now) * 0.5 * 4_294_967_296.0).round() as u32
}

/// One operator by itself.
#[inline(always)]
fn run(made: &mut [f32], push: &[f32], phase: u32, step: u32, (level, change): (f32, f32), wave: impl Fn(f32) -> f32) {
    let mut phase = phase;
    for (n, (made, push)) in made.iter_mut().zip(push).enumerate() {
        *made = wave(phase as i32 as f32 * TURN + push) * (level + change * n as i32 as f32);
        phase = phase.wrapping_add(step);
    }
}

/// Noise, in places 32 to a turn with straight lines between, so a low one is dull and a high one a hiss.
fn noise(made: &mut [f32], phase: u32, step: u32, (level, change): (f32, f32), state: &mut (u32, f32, f32)) {
    const PLACE: u32 = 27;
    let (mut phase, (mut seed, mut from, mut to)) = (phase, *state);
    for (n, made) in made.iter_mut().enumerate() {
        let part = (phase & ((1 << PLACE) - 1)) as f32 / (1u32 << PLACE) as f32;
        *made = (from + (to - from) * part) * (level + change * n as f32);
        let next = phase.wrapping_add(step);
        if next >> PLACE != phase >> PLACE || step >> PLACE != 0 {
            seed = seed.wrapping_mul(0x9E37_79B1).wrapping_add(0x6D2B_79F5);
            (from, to) = (to, chance(seed) as i32 as f32 / 2_147_483_648.0);
        }
        phase = next;
    }
    *state = (seed, from, to);
}

/// The gain of each side for a place from -1 to 1: as much power wherever it is, and 1 in the middle.
fn panned(pan: f32) -> [f32; 2] {
    if pan == 0.0 {
        return [1.0; 2];
    }
    let (right, left) = ((pan + 1.0) * std::f32::consts::FRAC_PI_4).sin_cos();
    [left.max(0.0) * std::f32::consts::SQRT_2, right * std::f32::consts::SQRT_2]
}

/// Rounds off what's loud, never past 1.
#[inline(always)]
pub fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

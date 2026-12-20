//! SoundFonts played as the specification (2.04) has them, as an instrument of the sound engine. A note plays every
//! zone that matches its key and velocity (a `Strand` each), with both envelopes, both slow waves, the filter and the
//! modulators. The samples are read where they are in the `SoundFont`.
//!
//! It runs in the sound thread, so everything is made beforehand. A strand works out its pitch, filter and levels
//! every `TICK` samples of its own life and moves smoothly between, so the sound doesn't depend on the blocks asked
//! for. The volume envelope is exact to the sample.
//!
//! The window chooses a sound as MIDI does, or any at all with `choose`; `Bank::sounds` lists them.

use super::SoundFont;
pub use super::bank::{Bank, Sound};
use super::bank::{GENS, Region, Settings, id, range};
use super::modulators::{PITCH, Sources, convex};
use crate::engine::SLOTS;
use crate::engine::effects::Sends;
use crate::engine::instrument::{Control, Instrument};
use std::sync::{Arc, OnceLock};

/// How many samples a strand goes between working things out.
const TICK: usize = 64;
/// Strands one instrument may have sounding, several to a note. When only `SPARE` are left, the notes least missed
/// are ended early, quickly enough to be ready and slowly enough not to click.
const STRANDS: usize = 512;
const SPARE: usize = 64;
/// The most zones of one note: no real sound has so many.
const LAYERS: usize = 32;
/// What every note is turned down by, to leave room for many at once: about as loud as the module player.
const ROOM: f32 = 0.5;
/// An envelope's fall for its whole time is 100 dB, and 100 dB down is silence.
const SILENT: f64 = 1e-5;
/// The shortest time a note takes to fall the 100 dB, in seconds: less is a click.
const SHORTEST_RELEASE: f64 = 0.01;
/// The same for a note that's cut off by another, as an open hi-hat is.
const CUT: f64 = 0.02;
/// The setting that chooses a sound: no other instrument has one of this number, so one sent to the wrong kind is lost.
const CHOOSE: u16 = 0x5346;
const NONE: u16 = u16::MAX;

/// The order to change an instrument here to one of its SoundFont's sounds (bank 128 is the drum kits). It holds until
/// the song or the keyboard asks for another.
pub fn choose(bank: u16, program: u8) -> Control {
    Control::Setting(CHOOSE, (u32::from(bank.min(0x7FFF)) * 128 + u32::from(program & 127)) as f32)
}

/// Reading between samples: eight of them weighed by a windowed sine wave, for 256 places between two, each with how
/// far it is to the next place's.
type Curve = [([f32; 8], [f32; 8]); 256];

fn curve() -> &'static Curve {
    static CURVE: OnceLock<Box<Curve>> = OnceLock::new();
    CURVE.get_or_init(|| {
        // The Kaiser window's own function.
        let bessel = |x: f64| (1..30).fold((1.0, 1.0), |(sum, term): (f64, f64), k| {
            let term = term * (x / 2.0 / f64::from(k)).powi(2);
            (sum + term, term)
        }).0;
        let weights = |place: usize| {
            let part = place as f64 / 256.0;
            let mut w = [0f64; 8];
            for (i, w) in w.iter_mut().enumerate() {
                let x = i as f64 - 3.0 - part;
                let sine = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                *w = sine * bessel(8.0 * (1.0 - (x / 4.0).powi(2)).max(0.0).sqrt());
            }
            // They add up to one, so a steady level stays as it is.
            let sum: f64 = w.iter().sum();
            w.map(|w| w / sum)
        };
        let mut curve = Box::new([([0.0; 8], [0.0; 8]); 256]);
        for (place, (at, on)) in curve.iter_mut().enumerate() {
            let (a, b) = (weights(place), weights(place + 1));
            for i in 0..8 {
                (at[i], on[i]) = (a[i] as f32, (b[i] - a[i]) as f32);
            }
        }
        curve
    })
}

/// Timecents, as seconds. The least there is means none at all.
fn seconds(timecents: f32) -> f64 {
    if timecents <= -12_000.0 { 0.0 } else { (f64::from(timecents) / 1200.0).exp2() }
}

/// What a strand's settings come to with the modulators, the part that can change as it plays.
#[derive(Clone, Copy, Default)]
struct Live {
    /// As a share of full loudness, with the room left for others.
    level: f32,
    /// -1 to 1.
    pan: f32,
    reverb: f32,
    chorus: f32,
    /// In cents: what's added to the pitch, and the filter's place.
    pitch: f32,
    filter: f32,
    /// In decibels.
    resonance: f32,
    mod_lfo: (f32, f32, f32),
    vib_lfo: f32,
    mod_env: (f32, f32),
    /// Turns in a tick.
    rates: (f32, f32),
    /// In seconds.
    releases: (f64, f64),
}

/// A slow wave: a triangle, starting upwards from the middle after a wait.
#[derive(Clone, Copy, Default)]
struct Wave {
    /// Ticks until it starts.
    wait: f32,
    /// Turns, 0 to 1.
    phase: f32,
}

impl Wave {
    fn on(&mut self, rate: f32) {
        if self.wait >= 1.0 {
            self.wait -= 1.0;
        } else {
            self.phase = (self.phase + rate * (1.0 - self.wait)).fract();
            self.wait = 0.0;
        }
    }

    fn value(self) -> f32 {
        let p = self.phase * 4.0;
        if p < 1.0 { p } else if p < 3.0 { 2.0 - p } else { p - 4.0 }
    }
}

/// The modulation envelope, worked out from the time. In seconds, falls for the whole way from 1 to 0.
#[derive(Clone, Copy, Default)]
struct Slope {
    delay: f64,
    attack: f64,
    hold: f64,
    decay: f64,
    sustain: f64,
}

impl Slope {
    fn height(&self, mut t: f64) -> f64 {
        t -= self.delay;
        if t < 0.0 {
            return 0.0;
        }
        if t < self.attack {
            return convex((t / self.attack) as f32).into();
        }
        t -= self.attack + self.hold;
        if t <= 0.0 { 1.0 } else if self.decay > 0.0 { (1.0 - t / self.decay).max(self.sustain) } else { self.sustain }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Done,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    LetGo,
}

/// The volume envelope, a sample at a time: each stage multiplies and adds.
#[derive(Clone, Copy, Default)]
struct Volume {
    stage: Stage,
    /// Samples of this stage left.
    left: u64,
    now: f64,
    times: f64,
    plus: f64,
    /// Samples the later stages take.
    attack: u64,
    hold: u64,
    decay: u64,
    sustain: f64,
    /// What the decay multiplies by.
    falls: f64,
}

impl Volume {
    fn steady(&mut self, stage: Stage, left: u64, now: f64) {
        (self.stage, self.left, self.now, self.times, self.plus) = (stage, left, now, 1.0, 0.0);
    }

    /// On to the next stage that takes any time.
    fn next(&mut self) {
        while self.left == 0 {
            match self.stage {
                Stage::Delay => {
                    self.steady(Stage::Attack, self.attack, 0.0);
                    self.plus = 1.0 / self.attack.max(1) as f64;
                }
                Stage::Attack => self.steady(Stage::Hold, self.hold, 1.0),
                Stage::Hold => {
                    self.steady(Stage::Decay, self.decay, 1.0);
                    self.times = self.falls;
                }
                Stage::Decay => {
                    let stage = if self.sustain <= SILENT { Stage::Done } else { Stage::Sustain };
                    self.steady(stage, u64::MAX, self.sustain);
                }
                _ => self.steady(Stage::Done, u64::MAX, 0.0),
            }
        }
    }

    /// Dies away at 100 dB in so many samples.
    fn let_go(&mut self, over: f64) {
        if self.stage == Stage::Done || self.now <= SILENT {
            self.steady(Stage::Done, u64::MAX, 0.0);
            return;
        }
        let times = SILENT.powf(1.0 / over.max(1.0));
        // One already going faster keeps on.
        if self.stage != Stage::LetGo || times < self.times {
            self.stage = Stage::LetGo;
            (self.times, self.plus) = (times, 0.0);
            self.left = ((SILENT / self.now).ln() / times.ln()).ceil().max(1.0) as u64;
        }
    }
}

/// The filter: two poles and a peak, in a form that stays steady however it's moved.
#[derive(Clone, Copy, Default)]
struct Filter {
    on: bool,
    /// The three numbers it works by, and how they change for each sample of this tick.
    by: [f32; 3],
    step: [f32; 3],
    held: [f32; 2],
}

impl Filter {
    /// The numbers for a place in cents and a peak in decibels over the level well below it.
    fn numbers(cents: f32, resonance: f32, rate: f64) -> [f32; 3] {
        let hertz = (440.0 * ((f64::from(cents) - 6900.0) / 1200.0).exp2()).min(rate * 0.45);
        let g = (std::f64::consts::PI * hertz / rate).tan();
        // With no peak it's 3 dB down at its place, the flattest there is.
        let k = 10f64.powf(-(f64::from(resonance) - 3.0103) / 20.0);
        let a = 1.0 / (1.0 + g * (g + k));
        [a as f32, (g * a) as f32, (g * g * a) as f32]
    }

    fn run(&mut self, sound: &mut [f32], into: usize) {
        let [mut one, mut two] = self.held;
        for (i, s) in sound.iter_mut().enumerate() {
            let t = (into + i) as f32;
            let [a, b, c] = [0, 1, 2].map(|n| self.by[n] + self.step[n] * t);
            let three = *s - two;
            let band = a * one + b * three;
            let low = two + b * one + c * three;
            one = 2.0 * band - one;
            two = 2.0 * low - two;
            *s = low;
        }
        self.held = [one, two];
    }
}

/// Levels that move evenly through a tick: left, right, reverb and chorus.
type Levels = [f32; 4];

/// One zone of one note.
#[derive(Clone, Copy, Default)]
struct Strand {
    /// The next of the same note, or of those free.
    next: u16,
    region: u32,
    preset: u32,
    class: u8,
    /// The key struck, and the key and velocity it plays as.
    struck: u8,
    key: u8,
    velocity: u8,

    /// The sample's first and the one after its last, and the loop's, in the whole SoundFont's.
    from: usize,
    to: usize,
    round: (usize, usize),
    looping: bool,
    /// It has been round, so what came before the loop's first sample was its last.
    been_round: bool,
    /// Loops only until it's let go.
    until_let_go: bool,
    /// Where it is, in samples and 4,294,967,296ths of one, how far it goes for each made, and how that changes.
    at: u64,
    step: i64,
    step_on: i64,
    /// Samples into the tick, and since it began (counted once its ticks begin).
    into: usize,
    age: u64,
    let_go: Option<(u64, f64)>,

    /// The step with nothing bending it, which is for a cent-free note at the key.
    tuned: f64,
    volume: Volume,
    slope: Slope,
    mod_wave: Wave,
    vib_wave: Wave,
    filter: Filter,
    live: Live,
    /// The controls it last heard.
    heard: u64,
    /// The level and pan on their way to what `live` has, so a controller's jump can't click.
    eased: Levels,
    levels: Levels,
    levels_on: Levels,
    /// The loudest lately, and in this tick.
    loud: f32,
    peak: f32,
}

const WHOLE: f64 = 4_294_967_296.0;

/// What a channel's been told, which its notes all hear.
struct Heard {
    rate: f64,
    controllers: [u8; 128],
    key_pressure: [u8; 128],
    pressure: u8,
    wheel: i16,
    /// Cents the wheel goes to either side, and the channel's own tuning: the part of a semitone, and whole ones.
    range: f32,
    tune: (f32, f32),
    /// The setting that data entry changes.
    setting: (u8, u8),
    /// Counts up with each change.
    version: u64,
}

const NO_SETTING: (u8, u8) = (127, 127);

impl Heard {
    fn new() -> Heard {
        let mut controllers = [0; 128];
        (controllers[7], controllers[10], controllers[11]) = (100, 64, 127);
        Heard { rate: 48_000.0, controllers, key_pressure: [0; 128], pressure: 0, wheel: 0, range: 200.0, tune: (0.0, 0.0), setting: NO_SETTING, version: 0 }
    }

    fn data_entry(&mut self, value: u8, fine: bool) {
        let value = f32::from(value);
        match (self.setting, fine) {
            ((0, 0), false) => self.range = value * 100.0,
            ((0, 0), true) => self.range = (self.range / 100.0).trunc() * 100.0 + value,
            ((0, 1), false) => self.tune.0 = (value - 64.0) / 64.0 * 100.0,
            ((0, 1), true) => self.tune.0 = ((self.tune.0 / 100.0 * 64.0).floor() + value / 128.0) / 64.0 * 100.0,
            ((0, 2), false) => self.tune.1 = (value - 64.0) * 100.0,
            _ => {}
        }
    }
}

/// Where a stretch of sound goes.
struct Out<'a> {
    left: &'a mut [f32],
    right: &'a mut [f32],
    sends: Option<&'a mut Sends>,
}

impl Strand {
    fn settings(&self, bank: &Bank, heard: &Heard) -> Settings {
        let region = bank.region(self.region as usize);
        let mut all = region.settings();
        let now = Sources {
            velocity: self.velocity,
            key: self.key,
            key_pressure: heard.key_pressure[usize::from(self.struck & 127)],
            pressure: heard.pressure,
            wheel: heard.wheel,
            wheel_range: heard.range,
            controllers: &heard.controllers,
        };
        for m in bank.mods(region) {
            all[usize::from(m.to)] += m.value(&now);
        }
        for (i, v) in all.iter_mut().enumerate() {
            let (low, high) = range(i);
            // The wheel may take the pitch further than the tuning goes.
            if i != usize::from(PITCH) {
                *v = v.clamp(low, high);
            }
        }
        all
    }

    /// Hears the controls again if any have changed.
    fn hear(&mut self, bank: &Bank, heard: &Heard) {
        if self.heard != heard.version {
            self.set_live(&self.settings(bank, heard), heard);
        }
    }

    fn set_live(&mut self, all: &Settings, heard: &Heard) {
        self.heard = heard.version;
        let turns = |cents: f32| (8.1758 * (cents / 1200.0).exp2() / heard.rate as f32 * TICK as f32).min(0.5);
        let resonance = all[id::RESONANCE] / 10.0;
        // Half the peak is taken off the whole, as a sharp one would be far louder than the rest of the sound.
        let decibels = all[id::ATTENUATION] / 10.0 + if self.filter.on { resonance / 2.0 } else { 0.0 };
        self.live = Live {
            level: 10f32.powf(-decibels / 20.0) * ROOM,
            pan: all[id::PAN] / 500.0,
            reverb: all[id::REVERB] / 1000.0,
            chorus: all[id::CHORUS] / 1000.0,
            pitch: all[id::COARSE_TUNE] * 100.0 + all[id::FINE_TUNE] + heard.tune.0 + heard.tune.1,
            filter: all[id::FILTER],
            resonance,
            mod_lfo: (all[id::MOD_LFO_PITCH], all[id::MOD_LFO_FILTER], all[id::MOD_LFO_VOLUME] / 10.0),
            vib_lfo: all[id::VIB_LFO_PITCH],
            mod_env: (all[id::MOD_ENV_PITCH], all[id::MOD_ENV_FILTER]),
            rates: (turns(all[id::MOD_LFO_RATE]), turns(all[id::VIB_LFO_RATE])),
            releases: (seconds(all[id::MOD_ENV + 5]), seconds(all[id::VOL_ENV + 5]).max(SHORTEST_RELEASE)),
        };
    }

    /// Begins it, if it has a sample to play.
    fn new(bank: &Bank, at: usize, preset: usize, struck: u8, velocity: u8, heard: &Heard) -> Option<Strand> {
        let region: &Region = bank.region(at);
        let instead = |id: usize, own: u8| u8::try_from(region.gen_(id)).ok().filter(|v| *v < 128).unwrap_or(own);
        let mut s = Strand { region: at as u32, preset: preset as u32, struck, key: instead(id::KEY, struck), velocity: instead(id::VELOCITY, velocity), ..Strand::default() };
        s.class = region.gen_(id::CLASS).clamp(0, 127) as u8;
        let all = s.settings(bank, heard);

        let header = bank.font.headers.get(region.header as usize)?;
        let place = |from: u32, [fine, coarse]: [usize; 2]| (i64::from(from) + all[fine].round() as i64 + 32_768 * all[coarse].round() as i64).clamp(0, bank.font.samples.len() as i64) as usize;
        (s.from, s.to) = (place(header.start, id::START), place(header.end, id::END));
        s.round = (place(header.loop_start, id::LOOP_START), place(header.loop_end, id::LOOP_END));
        if s.from >= s.to || s.to >= u32::MAX as usize {
            return None;
        }
        let mode = region.gen_(id::SAMPLE_MODES) & 3;
        s.looping = mode & 1 == 1 && s.round.0 >= s.from && s.round.1 > s.round.0 + 1;
        s.until_let_go = mode == 3;
        if s.looping {
            // A loop that goes past the sample's end is still the loop.
            s.to = s.to.max(s.round.1);
        }
        s.at = (s.from as u64) << 32;

        let root = match region.gen_(id::ROOT) {
            own @ 0..=127 => own,
            _ if header.pitch < 128 => header.pitch.into(),
            _ => 60,
        };
        let cents = f64::from(all[id::SCALE]) * f64::from(i32::from(s.key) - root) + f64::from(header.correction);
        s.tuned = f64::from(header.rate.clamp(400, 384_000)) / heard.rate * (cents / 1200.0).exp2();

        let key = 60.0 - f32::from(s.key);
        let envelope = |first: usize| {
            let held = seconds(all[first + 2] + key * all[first + 6]);
            let falls = seconds(all[first + 3] + key * all[first + 7]);
            [seconds(all[first]), seconds(all[first + 1]), held.min(200.0), falls.min(200.0)]
        };
        let samples = |seconds: f64| (seconds * heard.rate).round() as u64;
        let [delay, attack, hold, decay] = envelope(id::VOL_ENV);
        let sustain = (f64::from(all[id::VOL_ENV + 4]) / 1000.0).min(1.0);
        // The least an attack takes is a thousandth of a second.
        let attack = samples(attack.max(1.0 / 1024.0)).max(1);
        let falls = SILENT.powf(1.0 / (decay * heard.rate).max(1.0));
        s.volume = Volume { stage: Stage::Delay, left: samples(delay), attack, hold: samples(hold), decay: samples(decay * sustain), sustain: 10f64.powf(-5.0 * sustain), falls, ..Volume::default() };
        s.volume.next();
        let [delay, attack, hold, decay] = envelope(id::MOD_ENV);
        s.slope = Slope { delay, attack, hold, decay, sustain: 1.0 - f64::from(all[id::MOD_ENV + 4]) / 1000.0 };

        let wait = |id: usize| (seconds(all[id]) * heard.rate / TICK as f64) as f32;
        (s.mod_wave.wait, s.vib_wave.wait) = (wait(id::MOD_LFO_DELAY), wait(id::VIB_LFO_DELAY));
        // Wide open and left so, the filter does nothing and isn't run.
        let moved = bank.mods(region).iter().any(|m| m.moves() && (8..=11).contains(&m.to));
        s.filter.on = moved || all[id::FILTER] < 13_500.0 || all[id::RESONANCE] > 0.0 || all[id::MOD_LFO_FILTER] != 0.0 || all[id::MOD_ENV_FILTER] != 0.0;

        s.set_live(&all, heard);
        s.eased = [s.live.level, s.live.pan, s.live.reverb, s.live.chorus];
        // It starts just where its settings have it, not on the way there.
        s.step = s.step_now(heard);
        s.levels = s.levels_now();
        if s.filter.on {
            s.filter.by = s.filter_now(heard);
        }
        s.loud = s.levels[0].max(s.levels[1]);
        Some(s)
    }

    /// The modulation envelope now.
    fn slope_now(&self, heard: &Heard) -> f32 {
        let at = |age: u64| age as f64 / heard.rate;
        match self.let_go {
            None => self.slope.height(at(self.age)) as f32,
            Some((then, from)) => {
                let fall = self.live.releases.0;
                if fall > 0.0 { (from - at(self.age - then) / fall).max(0.0) as f32 } else { 0.0 }
            }
        }
    }

    fn step_now(&self, heard: &Heard) -> i64 {
        let live = &self.live;
        let cents = live.pitch + live.mod_lfo.0 * self.mod_wave.value() + live.vib_lfo * self.vib_wave.value() + live.mod_env.0 * self.slope_now(heard);
        ((self.tuned * (f64::from(cents) / 1200.0).exp2()).clamp(0.0, 1024.0) * WHOLE) as i64
    }

    fn filter_now(&self, heard: &Heard) -> [f32; 3] {
        let live = &self.live;
        let cents = live.filter + live.mod_lfo.1 * self.mod_wave.value() + live.mod_env.1 * self.slope_now(heard);
        Filter::numbers(cents.clamp(1500.0, 13_500.0), live.resonance, heard.rate)
    }

    fn levels_now(&self) -> Levels {
        let [level, pan, reverb, chorus] = self.eased;
        let wave = self.live.mod_lfo.2;
        let level = if wave == 0.0 { level } else { level * 10f32.powf(wave * self.mod_wave.value() / 20.0) };
        // As much power wherever it's put, and as it comes in the middle.
        let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
        let side = level * std::f32::consts::SQRT_2;
        [side * angle.cos(), side * angle.sin(), level * reverb, level * chorus]
    }

    /// Where everything's to be at the end of the tick that's beginning.
    fn tick(&mut self, bank: &Bank, heard: &Heard) {
        self.hear(bank, heard);
        self.loud = self.peak.max(self.loud * 0.8);
        self.peak = 0.0;
        self.age += TICK as u64;
        self.mod_wave.on(self.live.rates.0);
        self.vib_wave.on(self.live.rates.1);
        self.step_on = (self.step_now(heard) - self.step) / TICK as i64;
        // About a third of the way is left after 5 ms.
        let speed = (1.0 - (-(TICK as f64) / (0.005 * heard.rate)).exp()) as f32;
        for (now, to) in self.eased.iter_mut().zip([self.live.level, self.live.pan, self.live.reverb, self.live.chorus]) {
            *now += (to - *now) * speed;
        }
        // From where the last tick ended.
        let to = self.levels_now();
        for ((now, on), to) in self.levels.iter_mut().zip(&mut self.levels_on).zip(to) {
            *now += *on * TICK as f32;
            *on = (to - *now) / TICK as f32;
        }
        if self.filter.on {
            let to = self.filter_now(heard);
            let f = &mut self.filter;
            for ((now, on), to) in f.by.iter_mut().zip(&mut f.step).zip(to) {
                *now += *on * TICK as f32;
                *on = (to - *now) / TICK as f32;
            }
            // Numbers too small to matter are slow to work with.
            f.held = f.held.map(|h| if h.abs() < 1e-15 { 0.0 } else { h });
        }
    }

    fn release(&mut self, bank: &Bank, heard: &Heard) {
        self.hear(bank, heard);
        let over = self.live.releases.1;
        self.end(over, heard);
    }

    fn end(&mut self, over: f64, heard: &Heard) {
        if self.let_go.is_none() {
            self.let_go = Some((self.age, self.slope_now(heard).into()));
            if self.until_let_go {
                self.looping = false;
            }
        }
        self.volume.let_go(over * heard.rate);
    }

    fn done(&self) -> bool {
        self.volume.stage == Stage::Done
    }

    /// Adds its next stretch.
    fn render(&mut self, bank: &Bank, curve: &Curve, heard: &Heard, out: &mut Out) {
        let mut done = 0;
        while done < out.left.len() && !self.done() {
            if self.into == 0 {
                self.tick(bank, heard);
            }
            let n = (out.left.len() - done).min(TICK - self.into);
            let n = u64::min(n as u64, self.volume.left) as usize;
            if self.volume.stage != Stage::Delay {
                let mut sound = [0f32; TICK];
                let n = self.read(&bank.font.samples, curve, &mut sound[..n]);
                // It stops at its very last, so that nothing after it depends on how the stretches fall.
                let sound = &mut sound[..n];
                if self.filter.on {
                    self.filter.run(sound, self.into);
                }
                let mut high = self.volume.now;
                for s in sound.iter_mut() {
                    *s *= high as f32;
                    high = high * self.volume.times + self.volume.plus;
                }
                self.volume.now = high;
                self.mix(sound, done, out);
            }
            self.into = (self.into + n) % TICK;
            done += n;
            if self.volume.left != u64::MAX {
                self.volume.left -= n as u64;
                self.volume.next();
            }
            if (self.at >> 32) as usize >= self.to && !self.looping {
                self.volume.steady(Stage::Done, u64::MAX, 0.0);
            }
        }
    }

    fn mix(&mut self, sound: &[f32], done: usize, out: &mut Out) {
        let into = self.into;
        let n = sound.len();
        let add = |to: &mut [f32], (level, on): (f32, f32)| {
            for (i, (to, s)) in to.iter_mut().zip(sound).enumerate() {
                *to += s * (level + on * (into + i) as f32);
            }
        };
        let of = |which: usize| (self.levels[which], self.levels_on[which]);
        add(&mut out.left[done..done + n], of(0));
        add(&mut out.right[done..done + n], of(1));
        if let Some(sends) = &mut out.sends {
            for (which, to) in [(2, &mut sends.reverb), (3, &mut sends.chorus)] {
                if of(which) != (0.0, 0.0) {
                    add(&mut to[done..done + n], of(which));
                    sends.used = true;
                }
            }
        }
        let loudest = sound.iter().fold(0f32, |most, s| most.max(s.abs()));
        self.peak = self.peak.max(loudest * self.levels[0].max(self.levels[1]));
    }

    /// Reads the sample on from where it is, at its pitch, and says how much there was before its end.
    fn read(&mut self, samples: &[i16], curve: &Curve, sound: &mut [f32]) -> usize {
        let (first, after) = self.round;
        let end = if self.looping { after } else { self.to };
        let whole = sound.len();
        for (made, s) in sound.iter_mut().enumerate() {
            let mut i = (self.at >> 32) as usize;
            if i >= end {
                if !self.looping {
                    return made;
                }
                i = first + (i - first) % (after - first);
                self.at = (i as u64) << 32 | (self.at & 0xFFFF_FFFF);
                self.been_round = true;
            }
            let part = self.at as u32;
            let (at, on) = &curve[(part >> 24) as usize];
            let between = (part & 0xFF_FFFF) as f32 / 16_777_216.0;
            let before = if self.been_round { first } else { self.from };
            let taps: [i16; 8] = match samples.get(i.wrapping_sub(3)..i.wrapping_add(5)).and_then(|t| t.try_into().ok()) {
                Some(taps) if i >= before + 3 && i + 4 < end => taps,
                _ => std::array::from_fn(|n| self.tap(samples, i, n, end)),
            };
            let w: [f32; 8] = std::array::from_fn(|n| f32::from(taps[n]) * (at[n] + on[n] * between));
            // Added four at a time, which the processor can do at once.
            let four: [f32; 4] = std::array::from_fn(|n| w[n] + w[n + 4]);
            *s = ((four[0] + four[2]) + (four[1] + four[3])) * (1.0 / 32_768.0);
            self.at = self.at.wrapping_add_signed(self.step);
            self.step += self.step_on;
        }
        whole
    }

    /// One of the eight samples about a place near an end: round the loop, or nothing outside the sample.
    #[cold]
    fn tap(&self, samples: &[i16], i: usize, n: usize, end: usize) -> i16 {
        let (first, after) = self.round;
        let mut at = (i + n) as i64 - 3;
        if self.looping && at >= after as i64 {
            at = first as i64 + (at - first as i64) % (after - first) as i64;
        } else if self.been_round && at < first as i64 && i < after {
            at = after as i64 - 1 - (first as i64 - 1 - at) % (after - first) as i64;
        }
        if at < self.from as i64 || at >= end as i64 { 0 } else { samples.get(at as usize).copied().unwrap_or(0) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Key {
    #[default]
    Up,
    Down,
    /// Up, and a pedal holds the note.
    Pedal,
}

#[derive(Clone, Copy)]
struct Note {
    key: u8,
    state: Key,
    /// The middle pedal was pressed while it was down, so holds it alone.
    caught: bool,
    /// Its first strand.
    strands: u16,
}

/// A bank and program, with a bank only counting from the next program change.
#[derive(Clone, Copy, Default)]
struct Chosen {
    next_bank: u8,
    bank: u16,
    program: u8,
}

/// One MIDI channel playing a SoundFont.
pub struct Player {
    bank: Arc<Bank>,
    curve: &'static Curve,
    drums: bool,
    heard: Heard,
    chosen: Chosen,
    preset: Option<usize>,
    notes: Vec<Note>,
    strands: Vec<Strand>,
    free: u16,
    in_use: usize,
}

impl Player {
    /// Not for the sound thread. With `drums`, programs choose among the drum kits.
    pub fn new(bank: Arc<Bank>, drums: bool) -> Player {
        let mut strands = vec![Strand::default(); STRANDS];
        for (i, s) in strands.iter_mut().enumerate() {
            s.next = if i + 1 < STRANDS { i as u16 + 1 } else { NONE };
        }
        let notes = vec![Note { key: 0, state: Key::Up, caught: false, strands: NONE }; SLOTS];
        let mut player = Player { bank, curve: curve(), drums, heard: Heard::new(), chosen: Chosen::default(), preset: None, notes, strands, free: 0, in_use: 0 };
        player.find();
        player
    }

    /// Whether the sound chosen has anything on a key.
    pub fn has_key(&self, key: u8) -> bool {
        self.preset.is_some_and(|p| self.bank.has_key(p, key))
    }

    fn find(&mut self) {
        let bank = if self.drums { 128 } else { self.chosen.bank };
        self.preset = self.bank.find(bank, self.chosen.program);
    }

    /// The strands of a note, changed one by one.
    fn each(&mut self, place: usize, mut what: impl FnMut(&mut Strand, &Bank, &Heard)) {
        let mut at = self.notes[place].strands;
        while let Some(s) = self.strands.get_mut(usize::from(at)) {
            what(s, &self.bank, &self.heard);
            at = s.next;
        }
    }

    fn let_go(&mut self, place: usize) {
        self.notes[place].state = Key::Up;
        self.each(place, Strand::release);
    }

    /// Ends a note soon, whatever holds it.
    fn cut(&mut self, place: usize) {
        self.notes[place].state = Key::Up;
        self.each(place, |s, _, heard| s.end(CUT, heard));
    }

    fn let_go_of(&mut self, which: impl Fn(&Note) -> bool) {
        for place in 0..self.notes.len() {
            if which(&self.notes[place]) {
                self.let_go(place);
            }
        }
    }

    fn pedal(&self) -> bool {
        self.heard.controllers[64] >= 64 && !self.drums
    }

    /// Notes nothing holds any longer, after a pedal has moved.
    fn pedals_moved(&mut self) {
        let pedal = self.pedal();
        self.let_go_of(|n| n.state == Key::Pedal && !pedal && !n.caught);
    }

    /// Notes of the same kind (hi-hats) that a new one stops.
    fn stop_class(&mut self, class: u8, preset: u32) {
        for place in 0..self.notes.len() {
            let mut stops = false;
            self.each(place, |s, _, _| stops |= !s.done() && (s.class, s.preset) == (class, preset));
            if stops {
                self.each(place, |s, _, heard| if (s.class, s.preset) == (class, preset) { s.end(CUT, heard) });
            }
        }
    }

    /// Ends notes while few strands are left: the quietest let go, or else the one that has sounded longest.
    fn make_room(&mut self, but: usize) {
        let mut ending = 0;
        for at in 0..self.notes.len() {
            self.each(at, |s, _, _| ending += usize::from(s.volume.stage == Stage::LetGo && s.volume.times <= 0.998));
        }
        while self.in_use - ending.min(self.in_use) > STRANDS - SPARE {
            let mut least: Option<((bool, f64), usize, usize)> = None;
            for place in (0..self.notes.len()).filter(|p| *p != but) {
                let held = self.notes[place].state != Key::Up;
                let (mut loud, mut age, mut count) = (0f32, 0, 0);
                self.each(place, |s, _, _| {
                    if !s.done() && !(s.volume.stage == Stage::LetGo && s.volume.times <= 0.998) {
                        (loud, age, count) = (loud.max(s.loud), s.age, count + 1);
                    }
                });
                let missed = (held, if held { -(age as f64) } else { f64::from(loud) });
                if count > 0 && least.is_none_or(|(l, ..)| missed < l) {
                    least = Some((missed, place, count));
                }
            }
            let Some((_, place, count)) = least else { break };
            self.cut(place);
            ending += count;
        }
    }

    fn data_entry(&mut self, value: u8, fine: bool) {
        self.heard.data_entry(value, fine);
    }

    fn controller(&mut self, number: u8, value: u8) {
        self.heard.controllers[usize::from(number & 127)] = value;
        match number {
            0 => self.chosen.next_bank = value,
            6 => self.data_entry(value, false),
            38 => self.data_entry(value, true),
            64 => self.pedals_moved(),
            66 => {
                for note in &mut self.notes {
                    note.caught = value >= 64 && (note.caught || note.state == Key::Down);
                }
                self.pedals_moved();
            }
            // The other kind of setting, which each make has its own of.
            98 | 99 => self.heard.setting = NO_SETTING,
            100 => self.heard.setting.1 = value,
            101 => self.heard.setting.0 = value,
            // All sound off.
            120 => (0..self.notes.len()).for_each(|place| self.cut(place)),
            // Every controller back, but the volume, the pan, the effects and the sound, which stay (MIDI's RP-015).
            121 => {
                let usual = Heard::new();
                for n in [1, 11].into_iter().chain(64..=67) {
                    self.heard.controllers[n] = usual.controllers[n];
                }
                (self.heard.wheel, self.heard.pressure, self.heard.key_pressure, self.heard.setting) = (0, 0, [0; 128], NO_SETTING);
                self.notes.iter_mut().for_each(|n| n.caught = false);
                self.pedals_moved();
            }
            123..=127 => (0..self.notes.len()).for_each(|place| self.release(place)),
            _ => {}
        }
    }

    fn render_to(&mut self, place: usize, mut out: Out) -> bool {
        let (mut at, mut before) = (self.notes[place].strands, NONE);
        while at != NONE {
            let s = &mut self.strands[usize::from(at)];
            s.render(&self.bank, self.curve, &self.heard, &mut out);
            let (done, next) = (s.done(), s.next);
            if done {
                s.next = std::mem::replace(&mut self.free, at);
                self.in_use -= 1;
                if before == NONE {
                    self.notes[place].strands = next;
                } else {
                    self.strands[usize::from(before)].next = next;
                }
            } else {
                before = at;
            }
            at = next;
        }
        self.notes[place].strands != NONE
    }
}

impl Instrument for Player {
    fn set_rate(&mut self, rate: f64) {
        self.heard.rate = rate.max(1000.0);
    }

    fn start(&mut self, place: usize, key: u8, velocity: u8) {
        self.stop(place);
        // A string that's struck again stops ringing as it was.
        self.let_go_of(|n| n.state == Key::Pedal && n.key == key);
        self.notes[place] = Note { key, state: Key::Down, caught: false, strands: NONE };
        let Some(preset) = self.preset else { return };
        let bank = self.bank.clone();
        let (mut classes, mut layers) = (0u128, 0);
        for at in bank.regions(preset) {
            if layers == LAYERS || self.free == NONE {
                break;
            }
            if !bank.region(at).covers(key, velocity) {
                continue;
            }
            let Some(strand) = Strand::new(&bank, at, preset, key, velocity, &self.heard) else { continue };
            if strand.class != 0 && classes & 1 << strand.class == 0 {
                classes |= 1 << strand.class;
                // This note's own strands aren't on it yet, so they're spared.
                let own = std::mem::replace(&mut self.notes[place].strands, NONE);
                self.stop_class(strand.class, strand.preset);
                self.notes[place].strands = own;
            }
            let n = self.free;
            self.free = self.strands[usize::from(n)].next;
            self.strands[usize::from(n)] = Strand { next: self.notes[place].strands, ..strand };
            self.notes[place].strands = n;
            (self.in_use, layers) = (self.in_use + 1, layers + 1);
        }
        if self.in_use > STRANDS - SPARE {
            self.make_room(place);
        }
    }

    fn release(&mut self, place: usize) {
        if self.notes[place].state != Key::Down {
            return;
        }
        if self.pedal() || self.notes[place].caught {
            self.notes[place].state = Key::Pedal;
        } else {
            self.let_go(place);
        }
    }

    fn stop(&mut self, place: usize) {
        self.notes[place].state = Key::Up;
        let mut at = std::mem::replace(&mut self.notes[place].strands, NONE);
        while at != NONE {
            let s = &mut self.strands[usize::from(at)];
            s.volume.stage = Stage::Done;
            let next = std::mem::replace(&mut s.next, self.free);
            self.free = at;
            self.in_use -= 1;
            at = next;
        }
    }

    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        self.render_to(place, Out { left, right, sends: None })
    }

    fn render_with_sends(&mut self, place: usize, left: &mut [f32], right: &mut [f32], sends: &mut Sends) -> bool {
        self.render_to(place, Out { left, right, sends: Some(sends) })
    }

    fn level(&self, place: usize) -> f32 {
        let (mut at, mut loud) = (self.notes[place].strands, 0f32);
        while let Some(s) = self.strands.get(usize::from(at)) {
            loud = loud.max(s.loud);
            at = s.next;
        }
        loud
    }

    fn control(&mut self, control: Control) {
        match control {
            Control::Controller(number, value) => self.controller(number, value),
            Control::Bend(by) => self.heard.wheel = by,
            Control::Pressure(value) => self.heard.pressure = value,
            Control::KeyPressure(key, value) => self.heard.key_pressure[usize::from(key & 127)] = value,
            Control::Program(program) => {
                (self.chosen.bank, self.chosen.program) = (self.chosen.next_bank.into(), program & 127);
                self.find();
            }
            Control::Setting(CHOOSE, number) => {
                let number = number as u32;
                let (bank, program) = ((number / 128) as u16, (number % 128) as u8);
                (self.chosen.bank, self.chosen.program) = (bank, program);
                // Any bank, whatever the channel's for: the drum kits too.
                self.preset = self.bank.find(bank, program);
            }
            Control::Setting(..) => {}
        }
        self.heard.version += 1;
    }

    fn reset_controls(&mut self) {
        self.chosen = Chosen::default();
        self.find();
        self.heard = Heard { rate: self.heard.rate, version: self.heard.version + 1, ..Heard::new() };
        self.notes.iter_mut().for_each(|n| n.caught = false);
        self.pedals_moved();
    }
}

/// Every sound of a SoundFont, ready for players to share.
pub fn ready(font: Arc<SoundFont>) -> Arc<Bank> {
    Arc::new(Bank::new(font))
}

const _: () = assert!(GENS <= super::COUNT);

#[cfg(test)]
#[path = "player_tests.rs"]
pub mod tests;

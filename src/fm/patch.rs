//! A whole sound of the synthesizer, FM or analogue, as plain numbers, each with a name, a range and the value it has when nobody has
//! said otherwise. A number can't be out of its range or not a number, whatever's put in, so nothing that plays a
//! `Patch` has to check.
//!
//! Every setting has a place in one row. The window, the knobs, the routes and the sound thread all name it by that,
//! so a new setting is a line in a table here and the code that uses it. The places may change from one Limoniter to
//! the next, so a file must use the names.

use crate::engine::instrument::Control;

pub const OPS: usize = 6;
pub const LFOS: usize = 2;
pub const ROUTES: usize = 8;
/// The analogue synthesizer's oscillators.
pub const OSCS: usize = 3;
/// The most copies of a note there can be.
pub const COPIES: usize = 8;
/// The furthest one operator's whole output can push another's wave, in radians: two turns.
pub const DEEPEST: f32 = 12.566_371;

/// How a setting gets from one value to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// By adding.
    Even,
    /// By multiplying, as suits pitches. Its range starts over 0.
    Ratio,
    /// It's one thing or another, with nothing between.
    Step,
}

#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub name: &'static str,
    pub low: f32,
    pub high: f32,
    pub usual: f32,
    pub kind: Kind,
}

macro_rules! settings {
    ($table:ident $places:ident $size:ident; $($(#[$about:meta])* $name:ident $text:literal $low:literal $high:literal $usual:literal $kind:ident;)*) => {
        // Some are reached only by counting on from the one before.
        #[allow(dead_code, non_camel_case_types, clippy::upper_case_acronyms)]
        enum $places { $($name,)* End }
        $($(#[$about])* #[allow(dead_code)] pub const $name: usize = $places::$name as usize;)*
        const $size: usize = $places::End as usize;
        const $table: [Setting; $size] = [$(Setting { name: $text, low: $low, high: $high, usual: $usual, kind: Kind::$kind }),*];
    };
}

settings! { OPERATOR OperatorPlaces OPERATOR_SIZE;
    WAVE "wave" 0.0 11.0 0.0 Step;
    /// Its pitch is `HERTZ` whatever the key.
    FIXED "fixed" 0.0 1.0 0.0 Step;
    /// As high as a DX7 goes: its 31 times, with its fine setting doubling that.
    RATIO "ratio" 0.125 64.0 1.0 Ratio;
    HERTZ "hertz" 0.05 20000.0 440.0 Ratio;
    /// In cents.
    FINE "fine" -100.0 100.0 0.0 Even;
    /// How much it makes, heard or joined to others.
    LEVEL "level" 0.0 1.0 1.0 Even;
    /// How much of that is heard.
    HEARD "heard" 0.0 1.0 0.0 Even;
    PAN "pan" -1.0 1.0 0.0 Even;
    /// Where in its wave a note begins, in turns.
    PHASE "phase" 0.0 1.0 0.0 Even;
    /// How much quieter a softer note is: at 1 the level goes by the square of the velocity.
    TOUCH "touch" 0.0 1.0 0.0 Even;
    /// How much faster a harder note's envelope is.
    TOUCH_SPEED "touch speed" 0.0 1.0 0.0 Even;
    /// The key from which the level changes, by so many dB for each octave below it and above it.
    KEY_POINT "key point" 0.0 127.0 60.0 Even;
    KEY_BELOW "below" -24.0 24.0 0.0 Even;
    KEY_ABOVE "above" -24.0 24.0 0.0 Even;
    /// How much faster the envelope is for each octave up: at 1, twice.
    KEY_SPEED "key speed" 0.0 1.0 0.0 Even;
}

settings! { ENVELOPE EnvelopePlaces ENVELOPE_SIZE;
    /// 0 is delay, attack, hold, decay, sustain and release; 1 is the DX7's four rates and levels.
    FOUR_RATES "four rates" 0.0 1.0 0.0 Step;
    /// Times in seconds.
    DELAY "delay" 0.0 10.0 0.0 Even;
    ATTACK "attack" 0.0 20.0 0.0 Even;
    HOLD "hold" 0.0 10.0 0.0 Even;
    DECAY "decay" 0.0 60.0 0.5 Even;
    SUSTAIN "sustain" 0.0 1.0 1.0 Even;
    RELEASE "release" 0.0 60.0 0.1 Even;
    /// Over 0 most of the way is gone at once, as things in nature die away; under 0, at the end.
    ATTACK_CURVE "attack curve" -1.0 1.0 0.0 Even;
    DECAY_CURVE "decay curve" -1.0 1.0 0.6 Even;
    RELEASE_CURVE "release curve" -1.0 1.0 0.6 Even;
    RATE_1 "rate 1" 0.0 99.0 99.0 Even;
    RATE_2 "rate 2" 0.0 99.0 99.0 Even;
    RATE_3 "rate 3" 0.0 99.0 99.0 Even;
    RATE_4 "rate 4" 0.0 99.0 70.0 Even;
    LEVEL_1 "level 1" 0.0 99.0 99.0 Even;
    LEVEL_2 "level 2" 0.0 99.0 99.0 Even;
    LEVEL_3 "level 3" 0.0 99.0 99.0 Even;
    LEVEL_4 "level 4" 0.0 99.0 0.0 Even;
}

settings! { OSCILLATOR OscillatorPlaces OSCILLATOR_SIZE;
    /// A `Shape`.
    O_WAVE "wave" 0.0 4.0 2.0 Step;
    O_SEMITONES "semitones" -48.0 48.0 0.0 Even;
    /// In cents.
    O_FINE "fine" -100.0 100.0 0.0 Even;
    O_LEVEL "level" 0.0 1.0 0.0 Even;
    /// How much of each turn a pulse is up for.
    O_PULSE "pulse" 0.05 0.95 0.5 Even;
}

settings! { LFO LfoPlaces LFO_SIZE;
    LFO_WAVE "wave" 0.0 6.0 0.0 Step;
    LFO_RATE "rate" 0.01 50.0 5.0 Ratio;
    LFO_DELAY "delay" 0.0 10.0 0.0 Even;
    /// How long it takes to come in after that.
    LFO_FADE "fade" 0.0 10.0 0.0 Even;
    LFO_PHASE "phase" 0.0 1.0 0.0 Even;
    /// It begins at `LFO_PHASE` for every note, and not anywhere.
    LFO_SYNC "sync" 0.0 1.0 1.0 Step;
}

settings! { ROUTE RoutePlaces ROUTE_SIZE;
    /// A `Source`, and another that it's multiplied by (none is the same as 1).
    FROM "from" 0.0 10.0 0.0 Step;
    BY "by" 0.0 10.0 0.0 Step;
    /// The place in this row of what it moves.
    TO "to" 0.0 4095.0 0.0 Step;
    /// How far, as a share of that setting's whole range.
    AMOUNT "amount" -1.0 1.0 0.0 Even;
}

settings! { WHOLE WholePlaces WHOLE_SIZE;
    W_VOLUME "level" 0.0 1.0 0.5 Even;
    W_PAN "pan" -1.0 1.0 0.0 Even;
    /// In semitones.
    W_TUNE "tune" -48.0 48.0 0.0 Even;
    W_PITCH_DEPTH "pitch depth" -48.0 48.0 0.0 Even;
    /// The height of the pitch envelope at which the pitch is as played.
    W_PITCH_CENTRE "pitch centre" 0.0 1.0 0.0 Even;
    W_BEND "bend" 0.0 48.0 2.0 Even;
    W_GLIDE "glide" 0.0 5.0 0.0 Even;
    /// Only from a key that's still down.
    W_LEGATO "legato" 0.0 1.0 0.0 Step;
    W_UNISON "unison" 1.0 8.0 1.0 Step;
    /// How far the outermost copies are from the pitch, in cents, and from the middle.
    W_DETUNE "detune" 0.0 100.0 12.0 Even;
    W_SPREAD "spread" 0.0 1.0 0.7 Even;
    /// Off, low, band, high and notch.
    W_FILTER "filter" 0.0 4.0 0.0 Step;
    W_STEEP "steep" 0.0 1.0 0.0 Step;
    W_CUTOFF "cutoff" 20.0 20000.0 20000.0 Ratio;
    W_RESONANCE "resonance" 0.0 1.0 0.0 Even;
    /// At 1 the filter goes up as the keys do.
    W_FOLLOW "follow" 0.0 1.0 0.0 Even;
    /// How far the filter's envelope moves it, in octaves.
    W_FILTER_DEPTH "filter depth" -10.0 10.0 0.0 Even;
    W_DRIVE "drive" 0.0 1.0 0.0 Even;
    W_CHORUS "chorus" 0.0 1.0 0.0 Even;
    W_REVERB "reverb" 0.0 1.0 0.0 Even;
    W_ECHO "echo" 0.0 1.0 0.0 Even;
    W_ECHO_TIME "echo time" 0.01 2.0 0.35 Even;
    W_ECHO_AGAIN "echo again" 0.0 0.95 0.35 Even;
    W_ECHO_TONE "echo tone" 200.0 20000.0 5000.0 Ratio;
    /// The six simple controls (see `simple`). Half way leaves the sound as it is.
    W_BRIGHTNESS "brightness" 0.0 1.0 0.5 Even;
    W_BITE "bite" 0.0 1.0 0.5 Even;
    W_SIMPLE_ATTACK "simple attack" 0.0 1.0 0.5 Even;
    W_SIMPLE_RELEASE "simple release" 0.0 1.0 0.5 Even;
    W_WIDTH "width" 0.0 1.0 0.5 Even;
    W_SPACE "space" 0.0 1.0 0.5 Even;
    /// Which synthesizer makes it: a `Synth`.
    W_SYNTH "synth" 0.0 1.0 0.0 Step;
    /// One note at a time, the last key pressed, and back to one that's still down when that's let go.
    W_MONO "one note" 0.0 1.0 0.0 Step;
    /// The analogue synthesizer's noise, from a hiss to a rumble; how far its oscillators wander from their pitch; and
    /// how much quieter a softer note is, as an operator's.
    W_NOISE "noise" 0.0 1.0 0.0 Even;
    W_NOISE_SOFT "soft noise" 0.0 1.0 0.0 Even;
    W_DRIFT "drift" 0.0 1.0 0.15 Even;
    W_TOUCHED "touch" 0.0 1.0 0.3 Even;
    /// The analogue synthesizer's second oscillator begins again whenever the first does.
    W_SYNC "sync" 0.0 1.0 0.0 Step;
    /// How much of it, how many times a second it sweeps, and how much goes round again.
    W_PHASER "phaser" 0.0 1.0 0.0 Even;
    W_PHASER_RATE "phaser rate" 0.02 10.0 0.2 Ratio;
    W_PHASER_AGAIN "phaser again" 0.0 0.9 0.3 Even;
}

// Where each part of the row begins.
const OPERATOR_WHOLE: usize = OPERATOR_SIZE + ENVELOPE_SIZE;
/// The operators and the matrix are all before here.
pub const WHOLE_FROM: usize = OPS * OPERATOR_WHOLE + OPS * OPS;
const FILTER_ENVELOPE_FROM: usize = WHOLE_FROM + WHOLE_SIZE;
const PITCH_ENVELOPE_FROM: usize = FILTER_ENVELOPE_FROM + ENVELOPE_SIZE;
const OSCILLATOR_FROM: usize = PITCH_ENVELOPE_FROM + ENVELOPE_SIZE;
const AMP_ENVELOPE_FROM: usize = OSCILLATOR_FROM + OSCS * OSCILLATOR_SIZE;
const LFO_FROM: usize = AMP_ENVELOPE_FROM + ENVELOPE_SIZE;
const ROUTE_FROM: usize = LFO_FROM + LFOS * LFO_SIZE;
pub const COUNT: usize = ROUTE_FROM + ROUTES * ROUTE_SIZE;

/// An operator's setting, such as `RATIO`. Operators count from 0.
pub const fn op(which: usize, setting: usize) -> usize {
    which * OPERATOR_WHOLE + setting
}

/// An operator's envelope's, such as `ATTACK`.
pub const fn op_envelope(which: usize, setting: usize) -> usize {
    which * OPERATOR_WHOLE + OPERATOR_SIZE + setting
}

/// How far one operator pushes another, in radians, or itself.
pub const fn joins(from: usize, to: usize) -> usize {
    OPS * OPERATOR_WHOLE + from * OPS + to
}

/// What there's one of for the whole sound.
const fn whole(setting: usize) -> usize {
    WHOLE_FROM + setting
}

pub const fn filter_envelope(setting: usize) -> usize {
    FILTER_ENVELOPE_FROM + setting
}

pub const fn pitch_envelope(setting: usize) -> usize {
    PITCH_ENVELOPE_FROM + setting
}

/// An analogue oscillator's setting, such as `O_WAVE`. They count from 0.
pub const fn osc(which: usize, setting: usize) -> usize {
    OSCILLATOR_FROM + which * OSCILLATOR_SIZE + setting
}

/// The analogue synthesizer's envelope of loudness.
pub const fn amp_envelope(setting: usize) -> usize {
    AMP_ENVELOPE_FROM + setting
}

pub const fn lfo(which: usize, setting: usize) -> usize {
    LFO_FROM + which * LFO_SIZE + setting
}

pub const fn route(which: usize, setting: usize) -> usize {
    ROUTE_FROM + which * ROUTE_SIZE + setting
}

pub const VOLUME: usize = whole(W_VOLUME);
pub const PANNING: usize = whole(W_PAN);
pub const TUNE: usize = whole(W_TUNE);
pub const PITCH_DEPTH: usize = whole(W_PITCH_DEPTH);
pub const PITCH_CENTRE: usize = whole(W_PITCH_CENTRE);
pub const BEND_RANGE: usize = whole(W_BEND);
pub const GLIDE: usize = whole(W_GLIDE);
pub const LEGATO: usize = whole(W_LEGATO);
pub const UNISON: usize = whole(W_UNISON);
pub const DETUNE: usize = whole(W_DETUNE);
pub const SPREAD: usize = whole(W_SPREAD);
pub const FILTER: usize = whole(W_FILTER);
pub const STEEP: usize = whole(W_STEEP);
pub const CUTOFF: usize = whole(W_CUTOFF);
pub const RESONANCE: usize = whole(W_RESONANCE);
pub const FOLLOW: usize = whole(W_FOLLOW);
pub const FILTER_DEPTH: usize = whole(W_FILTER_DEPTH);
pub const DRIVE: usize = whole(W_DRIVE);
pub const CHORUS: usize = whole(W_CHORUS);
pub const REVERB: usize = whole(W_REVERB);
pub const ECHO: usize = whole(W_ECHO);
pub const ECHO_TIME: usize = whole(W_ECHO_TIME);
pub const ECHO_AGAIN: usize = whole(W_ECHO_AGAIN);
pub const ECHO_TONE: usize = whole(W_ECHO_TONE);
pub const BRIGHTNESS: usize = whole(W_BRIGHTNESS);
pub const BITE: usize = whole(W_BITE);
pub const SIMPLE_ATTACK: usize = whole(W_SIMPLE_ATTACK);
pub const SIMPLE_RELEASE: usize = whole(W_SIMPLE_RELEASE);
pub const WIDTH: usize = whole(W_WIDTH);
pub const SPACE: usize = whole(W_SPACE);
pub const SYNTH: usize = whole(W_SYNTH);
pub const MONO: usize = whole(W_MONO);
pub const NOISE: usize = whole(W_NOISE);
pub const NOISE_SOFT: usize = whole(W_NOISE_SOFT);
pub const DRIFT: usize = whole(W_DRIFT);
pub const TOUCHED: usize = whole(W_TOUCHED);
pub const SYNC: usize = whole(W_SYNC);
pub const PHASER: usize = whole(W_PHASER);
pub const PHASER_RATE: usize = whole(W_PHASER_RATE);
pub const PHASER_AGAIN: usize = whole(W_PHASER_AGAIN);

const fn table() -> [Setting; COUNT] {
    const JOIN: Setting = Setting { name: "to", low: -DEEPEST, high: DEEPEST, usual: 0.0, kind: Kind::Even };
    let mut all = [JOIN; COUNT];
    let mut i = 0;
    while i < COUNT {
        if i < OPS * OPERATOR_WHOLE {
            let within = i % OPERATOR_WHOLE;
            all[i] = if within < OPERATOR_SIZE { OPERATOR[within] } else { ENVELOPE[within - OPERATOR_SIZE] };
        } else if i >= ROUTE_FROM {
            all[i] = ROUTE[(i - ROUTE_FROM) % ROUTE_SIZE];
        } else if i >= LFO_FROM {
            all[i] = LFO[(i - LFO_FROM) % LFO_SIZE];
        } else if i >= AMP_ENVELOPE_FROM {
            all[i] = ENVELOPE[i - AMP_ENVELOPE_FROM];
        } else if i >= OSCILLATOR_FROM {
            all[i] = OSCILLATOR[(i - OSCILLATOR_FROM) % OSCILLATOR_SIZE];
        } else if i >= FILTER_ENVELOPE_FROM {
            all[i] = ENVELOPE[(i - FILTER_ENVELOPE_FROM) % ENVELOPE_SIZE];
        } else if i >= WHOLE_FROM {
            all[i] = WHOLE[i - WHOLE_FROM];
        }
        i += 1;
    }
    all
}

/// Every setting there is, by its place.
pub static SETTINGS: [Setting; COUNT] = table();

/// A setting's whole name, for a file or a list: "operator 2 ratio".
pub fn name(place: usize) -> String {
    let Some(setting) = SETTINGS.get(place) else { return String::new() };
    let own = setting.name;
    if place < OPS * OPERATOR_WHOLE {
        format!("operator {} {own}", place / OPERATOR_WHOLE + 1)
    } else if place < WHOLE_FROM {
        let join = place - OPS * OPERATOR_WHOLE;
        format!("operator {} {own} {}", join / OPS + 1, join % OPS + 1)
    } else if place < FILTER_ENVELOPE_FROM {
        own.to_string()
    } else if place < PITCH_ENVELOPE_FROM {
        format!("filter {own}")
    } else if place < OSCILLATOR_FROM {
        format!("pitch {own}")
    } else if place < AMP_ENVELOPE_FROM {
        format!("oscillator {} {own}", (place - OSCILLATOR_FROM) / OSCILLATOR_SIZE + 1)
    } else if place < LFO_FROM {
        format!("amplifier {own}")
    } else if place < ROUTE_FROM {
        format!("lfo {} {own}", (place - LFO_FROM) / LFO_SIZE + 1)
    } else {
        format!("route {} {own}", (place - ROUTE_FROM) / ROUTE_SIZE + 1)
    }
}

/// What a place in the row is a setting of, and which of its settings (`RATIO`, `ATTACK`, `LFO_RATE` and so on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Belongs {
    Operator(usize, usize),
    Envelope(usize, usize),
    /// How far the first operator pushes the second.
    Join(usize, usize),
    Whole(usize),
    FilterEnvelope(usize),
    PitchEnvelope(usize),
    Oscillator(usize, usize),
    AmpEnvelope(usize),
    Lfo(usize, usize),
    Route(usize, usize),
}

pub fn belongs(place: usize) -> Belongs {
    if place < OPS * OPERATOR_WHOLE {
        let (which, within) = (place / OPERATOR_WHOLE, place % OPERATOR_WHOLE);
        if within < OPERATOR_SIZE { Belongs::Operator(which, within) } else { Belongs::Envelope(which, within - OPERATOR_SIZE) }
    } else if place < WHOLE_FROM {
        let join = place - OPS * OPERATOR_WHOLE;
        Belongs::Join(join / OPS, join % OPS)
    } else if place < FILTER_ENVELOPE_FROM {
        Belongs::Whole(place)
    } else if place < PITCH_ENVELOPE_FROM {
        Belongs::FilterEnvelope(place - FILTER_ENVELOPE_FROM)
    } else if place < OSCILLATOR_FROM {
        Belongs::PitchEnvelope(place - PITCH_ENVELOPE_FROM)
    } else if place < AMP_ENVELOPE_FROM {
        Belongs::Oscillator((place - OSCILLATOR_FROM) / OSCILLATOR_SIZE, (place - OSCILLATOR_FROM) % OSCILLATOR_SIZE)
    } else if place < LFO_FROM {
        Belongs::AmpEnvelope(place - AMP_ENVELOPE_FROM)
    } else if place < ROUTE_FROM {
        Belongs::Lfo((place - LFO_FROM) / LFO_SIZE, (place - LFO_FROM) % LFO_SIZE)
    } else {
        Belongs::Route((place - ROUTE_FROM) / ROUTE_SIZE, (place - ROUTE_FROM) % ROUTE_SIZE)
    }
}

/// A value the setting can have: the nearest to the one given, or the usual one if that isn't a number.
pub fn clean(place: usize, value: f32) -> f32 {
    let s = &SETTINGS[place];
    if !value.is_finite() {
        return s.usual;
    }
    let value = value.clamp(s.low, s.high);
    if s.kind == Kind::Step { value.round() } else { value }
}

/// The waves an operator can have. The eight of the OPL3 chip (the sine is one) come first in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Sine,
    /// The sine's upper half, then nothing.
    Half,
    /// Both halves upwards.
    Humps,
    /// The first quarter of each half.
    Quarters,
    /// A whole sine in half the time, then nothing.
    Double,
    /// Two humps in half the time, then nothing.
    DoubleHumps,
    Square,
    /// Falls quickly from each end, as the OPL3's does.
    Spike,
    Triangle,
    Saw,
    /// On for a quarter of the time.
    Pulse,
    Noise,
}

impl Wave {
    pub const ALL: [Wave; 12] = [
        Wave::Sine,
        Wave::Half,
        Wave::Humps,
        Wave::Quarters,
        Wave::Double,
        Wave::DoubleHumps,
        Wave::Square,
        Wave::Spike,
        Wave::Triangle,
        Wave::Saw,
        Wave::Pulse,
        Wave::Noise,
    ];

    pub fn of(value: f32) -> Wave {
        Wave::ALL.get(value as usize).copied().unwrap_or(Wave::Sine)
    }
}

/// What makes a sound: which synthesizer it's one of. All else in a `Patch` is shared, or left alone by the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Synth {
    #[default]
    Fm,
    Analogue,
}

impl Synth {
    pub const ALL: [Synth; 2] = [Synth::Fm, Synth::Analogue];

    pub fn of(value: f32) -> Synth {
        Synth::ALL.get(value as usize).copied().unwrap_or_default()
    }
}

/// The waves of an analogue oscillator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Triangle,
    /// Half a triangle and half a saw.
    Shark,
    Saw,
    Pulse,
    Sine,
}

impl Shape {
    pub const ALL: [Shape; 5] = [Shape::Triangle, Shape::Shark, Shape::Saw, Shape::Pulse, Shape::Sine];

    pub fn of(value: f32) -> Shape {
        Shape::ALL.get(value as usize).copied().unwrap_or(Shape::Saw)
    }
}

/// What a route can take from. All but the keys, the bend and the slow waves go from 0 to 1, and those from -1 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Some wait for a sound that uses them.
pub enum Source {
    Nothing,
    Lfo1,
    Lfo2,
    PitchEnvelope,
    FilterEnvelope,
    Velocity,
    /// Nothing at middle C, and 1 five octaves up.
    Key,
    Wheel,
    /// How hard the key is held.
    Pressure,
    Bend,
    /// Something else for each note.
    Random,
}

/// How many there are.
pub const SOURCES: usize = Source::Random as usize + 1;

/// A whole sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    values: [f32; COUNT],
}

impl Default for Patch {
    /// One sine.
    fn default() -> Patch {
        let mut values = [0.0; COUNT];
        for (value, setting) in values.iter_mut().zip(&SETTINGS) {
            *value = setting.usual;
        }
        values[op(0, HEARD)] = 1.0;
        Patch { values }
    }
}

impl Patch {
    /// Every setting at its usual value, which is silence: no operator is heard. A sound's file leaves out what's
    /// as it is here, so the usual values must never change.
    pub fn usual() -> Patch {
        let mut patch = Patch::default();
        patch.values[op(0, HEARD)] = 0.0;
        patch
    }

    pub fn synth(&self) -> Synth {
        Synth::of(self.values[SYNTH])
    }

    /// Puts a setting as near to a value as it goes. A place there isn't is left out.
    pub fn set(&mut self, place: usize, value: f32) {
        if place < COUNT {
            self.values[place] = clean(place, value);
        }
    }

    pub fn get(&self, place: usize) -> f32 {
        self.values.get(place).copied().unwrap_or(0.0)
    }

    pub fn values(&self) -> &[f32; COUNT] {
        &self.values
    }
}

/// The engine's numbers for this instrument's settings start here, so that one sent to another kind is lost on it.
const FIRST: u16 = 0x4600;
const CHOOSE: u16 = FIRST - 1;
const AFRESH: u16 = FIRST - 2;
const _: () = assert!(COUNT < 4096);

/// The order to change a setting, heard in the notes that are sounding too.
pub fn change(place: usize, value: f32) -> Control {
    Control::Setting(FIRST + place.min(4095) as u16, value)
}

/// The order to change to another of the instrument's sounds. Notes already sounding keep theirs.
pub fn choose(sound: usize) -> Control {
    Control::Setting(CHOOSE, sound as f32)
}

/// The order to leave the notes already sounding as they are, whatever's changed after it: for a whole sound to be
/// sent a setting at a time.
pub fn afresh() -> Control {
    Control::Setting(AFRESH, 0.0)
}

/// What an engine's setting means here.
pub enum Order {
    Afresh,
    Change(usize, f32),
    Choose(usize),
}

pub fn order(number: u16, value: f32) -> Option<Order> {
    if number == CHOOSE {
        return Some(Order::Choose(value.max(0.0) as usize));
    }
    if number == AFRESH {
        return Some(Order::Afresh);
    }
    let place = usize::from(number.checked_sub(FIRST)?);
    (place < COUNT).then_some(Order::Change(place, value))
}

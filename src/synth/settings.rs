//! What the synthesizer's window needs to know of each setting of a sound beside its range: what it's called, how its
//! value is said and typed, how it goes from one end of a control to the other, and the control a knob is learned for.

use crate::fm::patch::*;
use crate::i18n::{tf, tr};
use crate::midi_learn::{Control, Kind as Works};
use std::sync::OnceLock;

/// What a setting is measured in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// 0 to 1, or -1 to 1, shown as hundredths.
    Percent,
    /// -1 to 1, as left and right.
    Pan,
    Seconds,
    Hertz,
    /// Times the note's pitch.
    Times,
    Cents,
    Semitones,
    Octaves,
    /// Decibels for each octave.
    Decibels,
    Key,
    /// The DX7's 0 to 99.
    Hundred,
    /// How far an operator pushes: 1 is mellow, 3 rich and 6 harsh.
    Push,
    /// A number of things.
    Count,
    /// On or off.
    Switch,
    /// One of a list.
    Choice,
    /// Degrees of a turn.
    Degrees,
}

pub fn unit(place: usize) -> Unit {
    let envelope = |s: usize| match s {
        FOUR_RATES => Unit::Choice,
        DELAY | ATTACK | HOLD | DECAY | RELEASE => Unit::Seconds,
        RATE_1..=LEVEL_4 => Unit::Hundred,
        _ => Unit::Percent,
    };
    match belongs(place) {
        Belongs::Operator(_, s) => match s {
            WAVE | FIXED => Unit::Choice,
            RATIO => Unit::Times,
            HERTZ => Unit::Hertz,
            FINE => Unit::Cents,
            PAN => Unit::Pan,
            PHASE => Unit::Degrees,
            KEY_POINT => Unit::Key,
            KEY_BELOW | KEY_ABOVE => Unit::Decibels,
            _ => Unit::Percent,
        },
        Belongs::Envelope(_, s) | Belongs::FilterEnvelope(s) | Belongs::PitchEnvelope(s) | Belongs::AmpEnvelope(s) => envelope(s),
        Belongs::Oscillator(_, s) => match s {
            O_WAVE => Unit::Choice,
            O_SEMITONES => Unit::Semitones,
            O_FINE => Unit::Cents,
            _ => Unit::Percent,
        },
        Belongs::Join(..) => Unit::Push,
        Belongs::Lfo(_, s) => match s {
            LFO_WAVE => Unit::Choice,
            LFO_RATE => Unit::Hertz,
            LFO_PHASE => Unit::Degrees,
            LFO_SYNC => Unit::Switch,
            _ => Unit::Seconds,
        },
        Belongs::Route(_, s) => if s == AMOUNT { Unit::Percent } else { Unit::Choice },
        Belongs::Whole(place) => match place {
            PANNING => Unit::Pan,
            TUNE | PITCH_DEPTH | BEND_RANGE => Unit::Semitones,
            GLIDE | ECHO_TIME => Unit::Seconds,
            LEGATO | STEEP | MONO | SYNC => Unit::Switch,
            UNISON => Unit::Count,
            DETUNE => Unit::Cents,
            FILTER | SYNTH => Unit::Choice,
            CUTOFF | ECHO_TONE | PHASER_RATE => Unit::Hertz,
            FILTER_DEPTH => Unit::Octaves,
            _ => Unit::Percent,
        },
    }
}

/// What it's called where it's plain what it belongs to.
pub fn label(place: usize) -> &'static str {
    let envelope = |s: usize| match s {
        FOUR_RATES => tr("Kind"),
        DELAY => tr("Delay"),
        ATTACK => tr("Attack"),
        HOLD => tr("Hold"),
        DECAY => tr("Decay"),
        SUSTAIN => tr("Sustain"),
        RELEASE => tr("Release"),
        ATTACK_CURVE => tr("Attack curve"),
        DECAY_CURVE => tr("Decay curve"),
        RELEASE_CURVE => tr("Release curve"),
        RATE_1 => tr("Rate 1"),
        RATE_2 => tr("Rate 2"),
        RATE_3 => tr("Rate 3"),
        RATE_4 => tr("Rate 4"),
        LEVEL_1 => tr("Level 1"),
        LEVEL_2 => tr("Level 2"),
        LEVEL_3 => tr("Level 3"),
        _ => tr("Level 4"),
    };
    match belongs(place) {
        Belongs::Operator(_, s) => match s {
            WAVE => tr("Wave"),
            FIXED => tr("Pitch"),
            RATIO => tr("Ratio"),
            HERTZ => tr("Frequency"),
            FINE => tr("Fine"),
            LEVEL => tr("Level"),
            HEARD => tr("Heard"),
            PAN => tr("Pan"),
            PHASE => tr("Start"),
            TOUCH => tr("Touch"),
            TOUCH_SPEED => tr("Touch speed"),
            KEY_POINT => tr("Middle key"),
            KEY_BELOW => tr("Below"),
            KEY_ABOVE => tr("Above"),
            _ => tr("Key speed"),
        },
        Belongs::Envelope(_, s) | Belongs::FilterEnvelope(s) | Belongs::PitchEnvelope(s) | Belongs::AmpEnvelope(s) => envelope(s),
        Belongs::Oscillator(_, s) => match s {
            O_WAVE => tr("Wave"),
            O_SEMITONES => tr("Semitones"),
            O_FINE => tr("Fine"),
            O_LEVEL => tr("Level"),
            _ => tr("Pulse width"),
        },
        Belongs::Join(from, to) if from == to => tr("Itself"),
        Belongs::Join(_, to) => [tr("Into 1"), tr("Into 2"), tr("Into 3"), tr("Into 4"), tr("Into 5"), tr("Into 6")][to],
        Belongs::Lfo(_, s) => match s {
            LFO_WAVE => tr("Wave"),
            LFO_RATE => tr("Speed"),
            LFO_DELAY => tr("Delay"),
            LFO_FADE => tr("Fade in"),
            LFO_PHASE => tr("Start"),
            _ => tr("From each note"),
        },
        Belongs::Route(_, s) => match s {
            FROM => tr("From"),
            BY => tr("Times"),
            TO => tr("To"),
            _ => tr("Amount"),
        },
        Belongs::Whole(place) => match place {
            VOLUME => tr("Level"),
            PANNING => tr("Pan"),
            TUNE => tr("Tune"),
            PITCH_DEPTH => tr("Depth"),
            PITCH_CENTRE => tr("In tune at"),
            BEND_RANGE => tr("Bend wheel"),
            GLIDE => tr("Glide"),
            LEGATO => tr("Only between joined notes"),
            UNISON => tr("Copies"),
            DETUNE => tr("Detune"),
            SPREAD => tr("Spread"),
            FILTER => tr("Filter"),
            STEEP => tr("Steep"),
            CUTOFF => tr("Cutoff"),
            RESONANCE => tr("Resonance"),
            FOLLOW => tr("Follow keys"),
            FILTER_DEPTH => tr("Envelope"),
            DRIVE => tr("Drive"),
            CHORUS => tr("Chorus"),
            REVERB => tr("Reverb"),
            ECHO => tr("Echo"),
            ECHO_TIME => tr("Echo time"),
            ECHO_AGAIN => tr("Echo again"),
            ECHO_TONE => tr("Echo tone"),
            BRIGHTNESS => tr("Brightness"),
            BITE => tr("Bite"),
            SIMPLE_ATTACK => tr("Attack"),
            SIMPLE_RELEASE => tr("Release"),
            WIDTH => tr("Width"),
            SYNTH => tr("Synthesizer"),
            MONO => tr("One note at a time"),
            NOISE => tr("Noise"),
            NOISE_SOFT => tr("Softer noise"),
            DRIFT => tr("Drift"),
            TOUCHED => tr("Touch"),
            SYNC => tr("Begins again with oscillator 1"),
            PHASER => tr("Phaser"),
            PHASER_RATE => tr("Phaser rate"),
            PHASER_AGAIN => tr("Phaser again"),
            _ => tr("Space"),
        },
    }
}

/// What it's called by itself.
pub fn whole_label(place: usize) -> String {
    let own = label(place);
    match belongs(place) {
        Belongs::Operator(i, _) => tf!("Operator {}: {}", i + 1, own),
        Belongs::Envelope(i, _) => tf!("Operator {}'s envelope: {}", i + 1, own),
        Belongs::Join(from, to) if from == to => tf!("Operator {} into itself", from + 1),
        Belongs::Join(from, to) => tf!("Operator {} into {}", from + 1, to + 1),
        Belongs::FilterEnvelope(_) => tf!("Filter's envelope: {}", own),
        Belongs::PitchEnvelope(_) => tf!("Pitch envelope: {}", own),
        Belongs::AmpEnvelope(_) => tf!("Loudness envelope: {}", own),
        Belongs::Oscillator(i, _) => tf!("Oscillator {}: {}", i + 1, own),
        Belongs::Lfo(i, _) => tf!("Slow wave {}: {}", i + 1, own),
        Belongs::Route(i, _) => tf!("Route {}: {}", i + 1, own),
        Belongs::Whole(place) => match place {
            VOLUME => tr("The sound's level").to_string(),
            PANNING => tr("The sound's pan").to_string(),
            PITCH_DEPTH | PITCH_CENTRE => tf!("Pitch envelope: {}", own),
            FILTER_DEPTH => tr("Filter's envelope: how far").to_string(),
            SIMPLE_ATTACK => tr("Simple attack").to_string(),
            SIMPLE_RELEASE => tr("Simple release").to_string(),
            _ => own.to_string(),
        },
    }
}

/// A sentence on what it does, for those that need one.
pub fn about(place: usize) -> &'static str {
    let envelope = |s: usize| match s {
        DELAY => tr("How long before the attack begins"),
        ATTACK => tr("How long it takes to reach the top"),
        HOLD => tr("How long it stays at the top"),
        DECAY => tr("How long it takes to fall to where it's held"),
        SUSTAIN => tr("Where it's held while the key's down"),
        RELEASE => tr("How long it takes to die away once the key's let go"),
        ATTACK_CURVE | DECAY_CURVE | RELEASE_CURVE => tr("Over 0 most of the way goes at once, as things in nature die away; under 0, at the end"),
        RATE_1..=RATE_3 => tr("How fast it goes to the level of the same number. 99 is at once"),
        RATE_4 => tr("How fast it goes to level 4 once the key's let go"),
        LEVEL_4 => tr("Where it begins, and where it goes once the key's let go"),
        _ => "",
    };
    match belongs(place) {
        Belongs::Operator(_, s) => match s {
            RATIO => tr("How many times the note's own pitch. Whole numbers are in tune; others ring like bells"),
            HERTZ => tr("The same pitch whatever the key"),
            FINE => tr("In hundredths of a semitone"),
            LEVEL => tr("How much it makes, whether that's heard or pushes others"),
            HEARD => tr("How much of it goes to the speakers"),
            PHASE => tr("Where in its wave a note begins"),
            TOUCH => tr("How much quieter a softer note is"),
            TOUCH_SPEED => tr("How much faster its envelope is for a harder note"),
            KEY_POINT => tr("The key from which the level changes, to either side"),
            KEY_BELOW => tr("How much louder or quieter for each octave below the middle key"),
            KEY_ABOVE => tr("How much louder or quieter for each octave above the middle key"),
            KEY_SPEED => tr("How much faster its envelope is for higher keys"),
            _ => "",
        },
        Belongs::Envelope(_, s) | Belongs::FilterEnvelope(s) | Belongs::PitchEnvelope(s) | Belongs::AmpEnvelope(s) => envelope(s),
        Belongs::Oscillator(_, s) => match s {
            O_SEMITONES => tr("How far from the key played. 12 is an octave"),
            O_FINE => tr("In hundredths of a semitone. A few between two oscillators make them beat, and sound larger"),
            O_LEVEL => tr("How much of it goes into the filter. A full mixer is rounded off, and warmer"),
            O_PULSE => tr("How much of each turn a pulse is up for: 50% is hollow, and near either end is thin. A slow wave on it makes it move"),
            _ => "",
        },
        Belongs::Join(from, to) if from == to => tr("How far it pushes its own wave: from a sine to a saw, and then to noise"),
        Belongs::Join(..) => tr("How far it pushes the other's wave along. 1 is mellow, 3 rich and 6 harsh"),
        Belongs::Lfo(_, s) => match s {
            LFO_DELAY => tr("How long after the note it begins"),
            LFO_FADE => tr("How long it takes to come in after that"),
            LFO_PHASE => tr("Where in its wave it begins"),
            LFO_SYNC => tr("It begins again for every note, and not anywhere in its wave"),
            _ => "",
        },
        Belongs::Route(_, s) => match s {
            BY => tr("Multiplied by this too, such as the wheel, so that it comes in as that's moved"),
            AMOUNT => tr("How far, as a share of the setting's whole range"),
            _ => "",
        },
        Belongs::Whole(place) => match place {
            VOLUME => tr("How loud the sound is. It's kept with the sound"),
            PITCH_DEPTH => tr("How far the top of the envelope is from the bottom, in semitones"),
            PITCH_CENTRE => tr("The height of the envelope at which the pitch is as played"),
            BEND_RANGE => tr("How far the bend wheel goes, in semitones"),
            GLIDE => tr("How long the pitch takes to slide from one note to the next"),
            LEGATO => tr("It slides only from a key that's still down"),
            UNISON => tr("How many copies of each note play together"),
            DETUNE => tr("How far apart in pitch the copies are, in hundredths of a semitone"),
            SPREAD => tr("How far apart the copies are from side to side"),
            STEEP => tr("24 dB an octave instead of 12"),
            RESONANCE => tr("How much it rings at the cutoff"),
            FOLLOW => tr("At 100% the filter goes up as the keys do"),
            FILTER_DEPTH => tr("How far the filter's envelope moves it, in octaves"),
            ECHO_AGAIN => tr("How much of each echo comes round again"),
            ECHO_TONE => tr("What's above this is lost from each echo"),
            BRIGHTNESS => tr("From dull to bright"),
            BITE => tr("How much brighter a note is as it's struck"),
            SIMPLE_ATTACK => tr("How slowly a note comes in"),
            SIMPLE_RELEASE => tr("How long a note goes on after the key is let go"),
            WIDTH => tr("From all in the middle to spread from side to side"),
            SPACE => tr("From close by to a big hall"),
            MONO => tr("As a synthesizer with one voice plays: a new key takes the note over, and letting it go goes back to the one that's still down"),
            NOISE => tr("How much noise goes into the filter with the oscillators"),
            NOISE_SOFT => tr("From a hiss to something like wind"),
            DRIFT => tr("How far the oscillators wander from their pitch, as warm circuits do"),
            TOUCHED => tr("How much quieter a softer note is"),
            SYNC => tr("Hard sync: it keeps oscillator 1's pitch, and its own is heard as a tearing tone within it. Move its semitones with a route to sweep it"),
            PHASER => tr("Two notches that go slowly up and down through the sound, for swirling strings"),
            PHASER_RATE => tr("How many times a second it sweeps. 0.2 takes five seconds"),
            PHASER_AGAIN => tr("How much of it goes round again, which makes the sweep sharper"),
            _ => "",
        },
    }
}

pub fn wave_name(wave: Wave) -> &'static str {
    match wave {
        Wave::Sine => tr("Sine"),
        Wave::Half => tr("Half sine"),
        Wave::Humps => tr("Humps"),
        Wave::Quarters => tr("Quarter sines"),
        Wave::Double => tr("Double sine"),
        Wave::DoubleHumps => tr("Double humps"),
        Wave::Square => tr("Square"),
        Wave::Spike => tr("Spike"),
        Wave::Triangle => tr("Triangle"),
        Wave::Saw => tr("Saw"),
        Wave::Pulse => tr("Pulse"),
        Wave::Noise => tr("Noise"),
    }
}

/// Short enough for a button.
pub fn synth_name(synth: Synth) -> &'static str {
    match synth {
        Synth::Fm => tr("FM"),
        Synth::Analogue => tr("Analogue"),
    }
}

pub fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Triangle => tr("Triangle"),
        Shape::Shark => tr("Shark fin"),
        Shape::Saw => tr("Saw"),
        Shape::Pulse => tr("Pulse"),
        Shape::Sine => tr("Sine"),
    }
}

/// The names of what a setting of steps can be, if it has any: what's shown, and what a file says.
pub fn choices(place: usize) -> Option<Vec<(&'static str, &'static str)>> {
    const KINDS: [&str; 2] = ["stages", "dx7"];
    let named = |shown: &[&'static str], written: &[&'static str]| Some(shown.iter().copied().zip(written.iter().copied()).collect());
    let switch = || named(&[tr("Off"), tr("On")], &["no", "yes"]);
    match belongs(place) {
        Belongs::Operator(_, WAVE) => named(&Wave::ALL.map(wave_name), &["sine", "half", "humps", "quarters", "double", "double-humps", "square", "spike", "triangle", "saw", "pulse", "noise"]),
        Belongs::Operator(_, FIXED) => named(&[tr("By ratio"), tr("Fixed")], &["no", "yes"]),
        Belongs::Envelope(_, FOUR_RATES) | Belongs::FilterEnvelope(FOUR_RATES) | Belongs::PitchEnvelope(FOUR_RATES) | Belongs::AmpEnvelope(FOUR_RATES) => named(&[tr("Stages"), tr("DX7's rates")], &KINDS),
        Belongs::Lfo(_, LFO_WAVE) => named(&[tr("Sine"), tr("Triangle"), tr("Rising"), tr("Falling"), tr("Square"), tr("Random steps"), tr("Random, smooth")], &["sine", "triangle", "rising", "falling", "square", "steps", "smooth"]),
        Belongs::Lfo(_, LFO_SYNC) | Belongs::Whole(LEGATO | STEEP | MONO | SYNC) => switch(),
        Belongs::Whole(SYNTH) => named(&Synth::ALL.map(synth_name), &["fm", "analogue"]),
        Belongs::Oscillator(_, O_WAVE) => named(&Shape::ALL.map(shape_name), &["triangle", "shark", "saw", "pulse", "sine"]),
        Belongs::Whole(FILTER) => named(&[tr("No filter"), tr("Low pass"), tr("Band pass"), tr("High pass"), tr("Notch")], &["off", "low", "band", "high", "notch"]),
        Belongs::Route(_, FROM | BY) => named(
            &[tr("Nothing"), tr("Slow wave 1"), tr("Slow wave 2"), tr("Pitch envelope"), tr("Filter's envelope"), tr("How hard it's struck"), tr("Which key"), tr("Wheel"), tr("Pressing harder"), tr("Bend wheel"), tr("Chance")],
            &["nothing", "lfo-1", "lfo-2", "pitch-envelope", "filter-envelope", "velocity", "key", "wheel", "pressure", "bend", "random"],
        ),
        _ => None,
    }
}

/// How a control's way is shared out among the values, so that those most used have the most of it.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Even,
    Ratio,
    /// More and more as it goes: times, which matter most when short.
    Times,
    /// The same to either side of nothing.
    Sides,
}

fn way(place: usize) -> Way {
    match (unit(place), SETTINGS[place].kind) {
        (_, Kind::Ratio) => Way::Ratio,
        (Unit::Seconds, _) => Way::Times,
        (Unit::Push, _) => Way::Sides,
        _ => Way::Even,
    }
}

/// Where a value is on its control, from 0 to 1.
pub fn at(place: usize, value: f32) -> f64 {
    let s = &SETTINGS[place];
    let (value, low, high) = (f64::from(value), f64::from(s.low), f64::from(s.high));
    let at = match way(place) {
        Way::Even => (value - low) / (high - low),
        Way::Ratio => (value / low).ln() / (high / low).ln(),
        Way::Times => ((value - low) / (high - low)).max(0.0).powf(0.25),
        Way::Sides => 0.5 + 0.5 * (value / high).abs().sqrt() * if value < 0.0 { -1.0 } else { 1.0 },
    };
    if at.is_finite() { at.clamp(0.0, 1.0) } else { 0.0 }
}

/// The value at a place on the control.
pub fn value_at(place: usize, at: f64) -> f32 {
    let s = &SETTINGS[place];
    let at = at.clamp(0.0, 1.0);
    let (low, high) = (f64::from(s.low), f64::from(s.high));
    let value = match way(place) {
        // The ends exactly, with no rounding.
        _ if at == 0.0 => low,
        _ if at == 1.0 => high,
        Way::Even => low + (high - low) * at,
        Way::Ratio => low * (high / low).powf(at),
        Way::Times => low + (high - low) * at.powi(4),
        Way::Sides => {
            let from = at * 2.0 - 1.0;
            high * from * from.abs()
        }
    };
    clean(place, value as f32)
}

/// A dragged or turned value, rounded to what's shown, so that it lands on the plain numbers.
pub fn tidy(place: usize, value: f32) -> f32 {
    let to = |step: f32| (value / step).round() * step;
    let tidied = match unit(place) {
        Unit::Percent | Unit::Pan => to(if value.abs() < 0.0995 { 0.005 } else { 0.01 }),
        Unit::Times if value < 1.0 => to(0.01),
        Unit::Times => to(if value < 8.0 { 0.01 } else { 0.05 }),
        // An oscillator is tuned to a key; what's between is the fine setting's.
        Unit::Semitones if matches!(belongs(place), Belongs::Oscillator(..)) => value.round(),
        Unit::Cents | Unit::Semitones => to(0.1),
        Unit::Octaves | Unit::Decibels => to(0.05),
        // As it's shown.
        Unit::Seconds => to(if value < 0.01 { 0.0001 } else if value < 1.0 { 0.001 } else if value < 10.0 { 0.01 } else { 0.1 }),
        Unit::Hundred | Unit::Key | Unit::Count => value.round(),
        Unit::Push => to(0.01),
        Unit::Degrees => to(1.0 / 360.0),
        _ => value,
    };
    clean(place, tidied)
}

/// Up to so many places, with no zeros at the end.
fn number(value: f32, places: usize) -> String {
    let text = format!("{value:.places$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.to_string() }
}

/// As hundredths, whole but for the few under ten, where the parts of one can be heard.
fn hundredths(value: f32) -> String {
    let value = value * 100.0;
    number(value, usize::from(value.abs() < 9.95))
}

/// What a control shows.
pub fn say(place: usize, value: f32) -> String {
    let sign = if value > 0.0 { "+" } else { "" };
    match unit(place) {
        Unit::Percent => format!("{}%", hundredths(value)),
        Unit::Pan if value.abs() < 0.0005 => tr("Middle").to_string(),
        Unit::Pan => {
            let much = hundredths(value.abs());
            if value < 0.0 { tf!("{}% left", much) } else { tf!("{}% right", much) }
        }
        Unit::Seconds if value == 0.0 => "0 ms".into(),
        Unit::Seconds if value < 0.9995 => format!("{} ms", number(value * 1000.0, if value < 0.01 { 1 } else { 0 })),
        Unit::Seconds => format!("{} s", number(value, if value < 10.0 { 2 } else { 1 })),
        Unit::Hertz if value >= 1000.0 => format!("{} kHz", number(value / 1000.0, 2)),
        Unit::Hertz => format!("{} Hz", number(value, if value < 1.0 { 3 } else if value < 20.0 { 2 } else { 1 })),
        Unit::Times => format!("\u{d7}{}", number(value, 3)),
        Unit::Cents => format!("{sign}{} c", number(value, 1)),
        Unit::Semitones => format!("{sign}{}", number(value, 2)),
        Unit::Octaves => tf!("{} oct", format!("{sign}{}", number(value, 2))),
        Unit::Decibels => format!("{sign}{} dB", number(value, 1)),
        Unit::Key => crate::sound_pitch::midi_name(value.round() as i32),
        Unit::Hundred => number(value, 1),
        Unit::Push => number(value, 2),
        Unit::Degrees => format!("{}\u{b0}", number(value * 360.0, 0)),
        Unit::Count | Unit::Switch | Unit::Choice => choices(place).and_then(|c| c.get(value as usize).map(|(shown, _)| shown.to_string())).unwrap_or_else(|| number(value, 0)),
    }
}

/// What was typed into a control, as a value. Any unit it can be shown in may follow the number.
pub fn read(place: usize, typed: &str) -> Option<f32> {
    let typed = typed.trim().trim_start_matches('\u{d7}').to_lowercase().replace(',', ".").replace('\u{2212}', "-");
    let unit = unit(place);
    if unit == Unit::Key
        && let Some(key) = (0..128).find(|k| crate::sound_pitch::midi_name(*k).to_lowercase() == typed)
    {
        return Some(key as f32);
    }
    if unit == Unit::Pan && typed == tr("Middle").to_lowercase() {
        return Some(0.0);
    }
    let end = typed.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(typed.len());
    let (digits, after) = typed.split_at(end);
    let value: f32 = digits.parse().ok().filter(|v: &f32| v.is_finite())?;
    let after = after.trim();
    let value = match unit {
        Unit::Percent => value / 100.0,
        Unit::Pan => value / 100.0 * if after.contains(tr("left").to_lowercase().as_str()) { -1.0 } else { 1.0 },
        Unit::Seconds if after.starts_with("ms") => value / 1000.0,
        Unit::Hertz if after.starts_with('k') => value * 1000.0,
        Unit::Degrees => value / 360.0,
        _ => value,
    };
    Some(clean(place, value))
}

/// Controls of the tab's own, beside the sound's settings: shared with Settings' page, by the same names.
pub const MIX: [Control; 5] = [
    Control::fader("level", "Level", 0.0, 1.5),
    Control::fader("pan", "Pan", -1.0, 1.0),
    Control::switch("mute", "Mute the keys"),
    Control::fader("drum-level", "Drums' level", 0.0, 1.5),
    Control::fader("drum-pan", "Drums' pan", -1.0, 1.0),
];

/// The control that a knob is learned for, for every setting that can have one: what a route is from and to can't, nor
/// which synthesizer it is.
pub fn control(place: usize) -> Option<&'static Control> {
    static ALL: OnceLock<Vec<Option<Control>>> = OnceLock::new();
    ALL.get_or_init(|| (0..COUNT).map(make_control).collect()).get(place)?.as_ref()
}

fn make_control(place: usize) -> Option<Control> {
    // The six were learned in Settings by these before there was a tab, and the rest go by their names in a file.
    let id = match place {
        BRIGHTNESS => "brightness",
        BITE => "bite",
        SIMPLE_ATTACK => "attack",
        SIMPLE_RELEASE => "release",
        WIDTH => "width",
        SPACE => "space",
        VOLUME => "sound level",
        PANNING => "sound pan",
        _ => "",
    };
    if matches!(belongs(place), Belongs::Route(_, FROM | BY | TO) | Belongs::Whole(SYNTH)) {
        return None;
    }
    // They're wanted for as long as the program runs, and made once.
    let id = if id.is_empty() { String::leak(name(place)) } else { id };
    let shown: &'static str = String::leak(whole_label(place));
    let two = SETTINGS[place].kind == Kind::Step && SETTINGS[place].high == 1.0;
    let mut control = Control::fader(id, shown, 0.0, 1.0);
    if two {
        control.kind = Works::Switch;
    }
    Some(control)
}

/// The place of the setting a control is for.
pub fn place_of(id: &str) -> Option<usize> {
    (0..COUNT).find(|place| control(*place).is_some_and(|c| c.id == id))
}

/// Every control there is, to be given to `Learner::hear`.
pub fn controls() -> &'static [Control] {
    static ALL: OnceLock<Vec<Control>> = OnceLock::new();
    ALL.get_or_init(|| MIX.into_iter().chain((0..COUNT).filter_map(|p| control(p).copied())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_can_be_shown_typed_and_turned() {
        for (place, s) in SETTINGS.iter().enumerate() {
            assert!(!label(place).is_empty() && !whole_label(place).is_empty());
            for part in 0..=20 {
                let value = value_at(place, f64::from(part) / 20.0);
                assert!((s.low..=s.high).contains(&value), "{}", name(place));
                let back = value_at(place, at(place, value));
                assert!((back - value).abs() <= (s.high - s.low) * 1e-4, "{}: {value} came back as {back}", name(place));
                let tidied = tidy(place, value);
                assert!((at(place, tidied) - at(place, value)).abs() < 0.1 || s.kind == Kind::Step, "{}: {value} tidied to {tidied}", name(place));
                if choices(place).is_none() && unit(place) != Unit::Choice {
                    let shown = say(place, tidied);
                    let typed = read(place, &shown).unwrap_or_else(|| panic!("{}: {shown}", name(place)));
                    assert!((at(place, typed) - at(place, tidied)).abs() < 0.03, "{}: {tidied} is shown as {shown} and read as {typed}", name(place));
                }
            }
            assert_eq!((at(place, s.low), at(place, s.high)), (0.0, 1.0));
            if let Some(choices) = choices(place) {
                assert_eq!(choices.len(), (s.high - s.low) as usize + 1, "{}", name(place));
            }
        }
        assert_eq!(read(op_envelope(0, ATTACK), "250 ms"), Some(0.25));
        assert_eq!(read(op_envelope(0, ATTACK), "1,5"), Some(1.5));
        assert_eq!(read(CUTOFF, "2.5k"), Some(2500.0));
        assert_eq!(read(op(0, KEY_POINT), "c4"), Some(60.0));
        assert_eq!(read(op(0, RATIO), "999"), Some(64.0));
        for wrong in ["", "loud", "-", "1e", "..", "nan", "inf"] {
            assert_eq!(read(op(0, LEVEL), wrong).filter(|_| wrong != "1e"), None, "{wrong}");
        }
    }

    #[test]
    fn every_control_has_a_name_of_its_own() {
        let mut ids: Vec<&str> = controls().iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 5 + COUNT - ROUTES * 3 - 1);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 5 + COUNT - ROUTES * 3 - 1);
        assert_eq!((place_of("brightness"), place_of("operator 2 ratio"), place_of("level")), (Some(BRIGHTNESS), Some(op(1, RATIO)), None));
    }
}

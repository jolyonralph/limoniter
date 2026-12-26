//! The sounds that come with the synthesizer, all made for Limoniter and free for anyone to use (CC0).
//!
//! To add one, write a function that makes its `Patch` and put it in `ALL` with its name and what it's known by, which
//! mustn't change afterwards. Operators count from 1 here, as on the screen. Their levels when they push others, in
//! radians, are what makes a sound bright: 1 is mellow, 3 rich, and 6 harsh.

use super::patch::*;
use crate::i18n::tr;
use std::sync::{Arc, OnceLock};

pub struct Sound {
    /// What it's known by in a file. Never shown.
    #[allow(dead_code)] // The sounds' own files are the next step.
    pub id: &'static str,
    name: &'static str,
    make: fn() -> Patch,
}

/// The first sound of a synthesizer's, by its place in `ALL`.
pub fn first_of(synth: Synth) -> usize {
    of(synth).next().unwrap_or(0)
}

/// The places in `ALL` of a synthesizer's sounds.
pub fn of(synth: Synth) -> impl Iterator<Item = usize> {
    patches().iter().map(Patch::synth).collect::<Vec<_>>().into_iter().enumerate().filter(move |(_, s)| *s == synth).map(|(i, _)| i)
}

impl Sound {
    pub fn name(&self) -> &'static str {
        tr(self.name)
    }
}

pub static ALL: [Sound; 27] = [
    Sound { id: "electric-piano", name: "Electric piano", make: electric_piano },
    Sound { id: "soft-piano", name: "Soft electric piano", make: soft_piano },
    Sound { id: "bell", name: "Bell", make: bell },
    Sound { id: "marimba", name: "Marimba", make: marimba },
    Sound { id: "plucked", name: "Plucked string", make: plucked },
    Sound { id: "clavinet", name: "Clavinet", make: clavinet },
    Sound { id: "organ", name: "Organ", make: organ },
    Sound { id: "brass", name: "Brass", make: brass },
    Sound { id: "strings", name: "Strings", make: strings },
    Sound { id: "flute", name: "Flute", make: flute },
    Sound { id: "bass", name: "Bass", make: bass },
    Sound { id: "squelch", name: "Squelchy bass", make: squelch },
    Sound { id: "pad", name: "Glass pad", make: pad },
    Sound { id: "lead", name: "Lead", make: lead },
    // The analogue synthesizer's.
    Sound { id: "fat-bass", name: "Fat bass", make: fat_bass },
    Sound { id: "rubber-bass", name: "Rubber bass", make: rubber_bass },
    Sound { id: "round-bass", name: "Round bass", make: round_bass },
    Sound { id: "solo-lead", name: "Solo lead", make: solo_lead },
    Sound { id: "hollow-lead", name: "Hollow lead", make: hollow_lead },
    Sound { id: "whistle", name: "Whistle", make: whistle },
    Sound { id: "warm-pad", name: "Warm pad", make: warm_pad },
    Sound { id: "string-machine", name: "String machine", make: string_machine },
    Sound { id: "synth-brass", name: "Synth brass", make: synth_brass },
    Sound { id: "filter-pluck", name: "Filter pluck", make: filter_pluck },
    Sound { id: "slow-sweep", name: "Slow sweep", make: slow_sweep },
    Sound { id: "phased-strings", name: "Phased strings", make: phased_strings },
    Sound { id: "laser-harp", name: "Laser harp", make: laser_harp },
];

/// Every sound, ready for the instrument, in the order of `ALL`.
pub fn patches() -> Arc<[Patch]> {
    static MADE: OnceLock<Arc<[Patch]>> = OnceLock::new();
    MADE.get_or_init(|| ALL.iter().map(|s| (s.make)()).collect()).clone()
}

/// A sound being made. It begins with every operator silent.
struct Make(Patch);

impl Make {
    /// `level` is how loud the whole is, and `touch` how much the heard operators answer to it.
    fn new(level: f32) -> Make {
        let mut patch = Patch::default();
        patch.set(op(0, HEARD), 0.0);
        patch.set(VOLUME, level);
        Make(patch)
    }

    fn with(mut self, settings: &[(usize, f32)]) -> Make {
        for (place, value) in settings {
            self.0.set(*place, *value);
        }
        self
    }

    /// An operator: its ratio, its level, how much it answers to touch, and more of its settings.
    fn op(mut self, which: usize, ratio: f32, level: f32, touch: f32, settings: &[(usize, f32)]) -> Make {
        for (setting, value) in [(RATIO, ratio), (LEVEL, level), (TOUCH, touch)].iter().chain(settings) {
            self.0.set(op(which - 1, *setting), *value);
        }
        self
    }

    /// Its attack, decay, sustain and release.
    fn envelope(mut self, which: usize, [attack, decay, sustain, release]: [f32; 4]) -> Make {
        for (setting, value) in [(ATTACK, attack), (DECAY, decay), (SUSTAIN, sustain), (RELEASE, release)] {
            self.0.set(op_envelope(which - 1, setting), value);
        }
        self
    }

    /// The analogue synthesizer instead.
    fn analogue(level: f32) -> Make {
        Make::new(level).with(&[(SYNTH, Synth::Analogue as usize as f32)])
    }

    /// An oscillator: its wave, semitones and cents from the key, and level. A pulse's width is by a setting.
    fn osc(mut self, which: usize, wave: Shape, semitones: f32, cents: f32, level: f32) -> Make {
        for (setting, value) in [(O_WAVE, wave as usize as f32), (O_SEMITONES, semitones), (O_FINE, cents), (O_LEVEL, level)] {
            self.0.set(osc(which - 1, setting), value);
        }
        self
    }

    /// The analogue synthesizer's loudness.
    fn amp(mut self, [attack, decay, sustain, release]: [f32; 4]) -> Make {
        for (setting, value) in [(ATTACK, attack), (DECAY, decay), (SUSTAIN, sustain), (RELEASE, release)] {
            self.0.set(amp_envelope(setting), value);
        }
        self
    }

    fn filter_envelope(mut self, [attack, decay, sustain, release]: [f32; 4]) -> Make {
        for (setting, value) in [(ATTACK, attack), (DECAY, decay), (SUSTAIN, sustain), (RELEASE, release)] {
            self.0.set(filter_envelope(setting), value);
        }
        self
    }

    /// How far each pushes another, in radians.
    fn join(mut self, joins_: &[(usize, usize, f32)]) -> Make {
        for (from, to, by) in joins_ {
            self.0.set(joins(from - 1, to - 1), *by);
        }
        self
    }

    /// Moves a setting by so many of its own units (or, for one that goes by ratio, octaves) as the sources do.
    fn route(mut self, which: usize, from: Source, by: Source, to: usize, amount: f32) -> Make {
        let setting = &SETTINGS[to];
        let whole = if setting.kind == Kind::Ratio { (setting.high / setting.low).log2() } else { setting.high - setting.low };
        for (what, value) in [(FROM, from as usize as f32), (BY, by as usize as f32), (TO, to as f32), (AMOUNT, amount / whole)] {
            self.0.set(route(which, what), value);
        }
        self
    }

    /// The first slow wave as vibrato on the wheel, as a player expects, and its speed.
    fn wheel(self, rate: f32) -> Make {
        self.with(&[(lfo(0, LFO_RATE), rate)]).route(7, Source::Lfo1, Source::Wheel, TUNE, 0.5)
    }
}

/// A tine (a note with a high bar struck at its start) over a body.
fn electric_piano() -> Patch {
    Make::new(0.51)
        .op(1, 1.0, 0.8, 0.6, &[(HEARD, 1.0), (KEY_SPEED, 0.35), (KEY_ABOVE, -2.0)])
        .op(2, 14.0, 0.8, 0.9, &[(KEY_SPEED, 0.4), (KEY_ABOVE, -8.0)])
        .op(3, 1.0, 0.75, 0.6, &[(HEARD, 1.0), (KEY_SPEED, 0.35), (FINE, 3.0), (KEY_ABOVE, -2.0)])
        .op(4, 1.0, 0.9, 1.0, &[(KEY_SPEED, 0.35), (FINE, -2.0), (KEY_ABOVE, -4.0)])
        .envelope(1, [0.0, 5.0, 0.0, 0.25])
        .envelope(2, [0.0, 0.5, 0.0, 0.15])
        .envelope(3, [0.0, 6.0, 0.0, 0.3])
        .envelope(4, [0.0, 3.5, 0.1, 0.3])
        .join(&[(2, 1, 0.9), (4, 3, 1.6), (4, 4, 0.2)])
        .with(&[(CHORUS, 0.3), (REVERB, 0.15)])
        .wheel(5.0)
        .0
}

fn soft_piano() -> Patch {
    Make::new(0.61)
        .op(1, 1.0, 1.0, 0.7, &[(HEARD, 1.0), (KEY_SPEED, 0.3)])
        .op(2, 1.0, 0.9, 1.0, &[(KEY_SPEED, 0.3), (KEY_ABOVE, -4.0)])
        .op(3, 4.0, 0.22, 1.0, &[(HEARD, 1.0), (KEY_SPEED, 0.4), (KEY_ABOVE, -6.0)])
        .envelope(1, [0.002, 7.0, 0.0, 0.35])
        .envelope(2, [0.0, 4.0, 0.15, 0.4])
        .envelope(3, [0.0, 0.7, 0.0, 0.2])
        .join(&[(2, 1, 1.1)])
        // Loud and soft by turns, slowly from side to side.
        .with(&[(lfo(1, LFO_RATE), 4.5), (REVERB, 0.2), (CHORUS, 0.2)])
        .route(0, Source::Lfo2, Source::Nothing, PANNING, 0.35)
        .wheel(5.0)
        .0
}

/// Two bells a little apart, whose harmonics aren't whole ones.
fn bell() -> Patch {
    Make::new(0.49)
        .op(1, 1.0, 0.8, 0.5, &[(HEARD, 1.0), (KEY_SPEED, 0.3), (PAN, -0.2)])
        .op(2, 3.5, 0.9, 0.7, &[(KEY_SPEED, 0.3), (KEY_ABOVE, -5.0)])
        .op(3, 2.0, 0.45, 0.5, &[(HEARD, 1.0), (FINE, 5.0), (KEY_SPEED, 0.3), (PAN, 0.2)])
        .op(4, 7.07, 0.7, 0.8, &[(KEY_SPEED, 0.4), (KEY_ABOVE, -8.0)])
        .op(5, 0.5, 0.18, 0.4, &[(HEARD, 1.0), (KEY_SPEED, 0.3)])
        .envelope(1, [0.0, 9.0, 0.0, 3.0])
        .envelope(2, [0.0, 7.0, 0.0, 3.0])
        .envelope(3, [0.0, 5.0, 0.0, 2.0])
        .envelope(4, [0.0, 2.5, 0.0, 1.5])
        .envelope(5, [0.0, 12.0, 0.0, 4.0])
        .join(&[(2, 1, 2.2), (4, 3, 1.4)])
        .with(&[(REVERB, 0.4)])
        .wheel(5.0)
        .0
}

/// A bar over a tube: the fourth harmonic, and a knock.
fn marimba() -> Patch {
    Make::new(0.78)
        .op(1, 1.0, 1.0, 0.7, &[(HEARD, 1.0), (KEY_SPEED, 0.6)])
        .op(2, 4.0, 0.3, 0.9, &[(HEARD, 1.0), (KEY_SPEED, 0.6), (KEY_ABOVE, -4.0)])
        .op(3, 10.0, 0.6, 1.0, &[(KEY_SPEED, 0.5), (KEY_ABOVE, -10.0)])
        .envelope(1, [0.0, 1.1, 0.0, 0.5])
        .envelope(2, [0.0, 0.3, 0.0, 0.2])
        .envelope(3, [0.0, 0.05, 0.0, 0.05])
        .join(&[(3, 1, 1.2)])
        .with(&[(REVERB, 0.25)])
        .wheel(5.0)
        .0
}

fn plucked() -> Patch {
    Make::new(0.61)
        .op(1, 1.0, 0.9, 0.6, &[(HEARD, 1.0), (KEY_SPEED, 0.5)])
        .op(2, 3.0, 0.8, 0.9, &[(KEY_SPEED, 0.6), (KEY_ABOVE, -6.0)])
        .op(3, 1.0, 0.9, 0.8, &[(KEY_SPEED, 0.5), (KEY_ABOVE, -4.0)])
        .op(4, 2.0, 0.3, 0.7, &[(HEARD, 1.0), (FINE, 4.0), (KEY_SPEED, 0.6)])
        .envelope(1, [0.0, 3.0, 0.0, 0.12])
        .envelope(2, [0.0, 0.35, 0.0, 0.1])
        .envelope(3, [0.0, 1.6, 0.05, 0.1])
        .envelope(4, [0.0, 1.5, 0.0, 0.1])
        .join(&[(2, 1, 1.8), (3, 1, 1.7), (3, 3, 0.6), (3, 4, 0.8)])
        .with(&[(REVERB, 0.2), (CHORUS, 0.1)])
        .wheel(5.5)
        .0
}

fn clavinet() -> Patch {
    Make::new(0.49)
        .op(1, 1.0, 0.9, 0.5, &[(HEARD, 1.0), (KEY_SPEED, 0.5)])
        .op(2, 3.0, 0.9, 0.7, &[(KEY_SPEED, 0.4), (KEY_ABOVE, -5.0)])
        .op(3, 1.0, 0.9, 0.7, &[(KEY_SPEED, 0.4), (KEY_ABOVE, -5.0)])
        .op(4, 6.0, 0.7, 0.8, &[(KEY_SPEED, 0.4), (KEY_ABOVE, -8.0)])
        .envelope(1, [0.0, 2.2, 0.0, 0.05])
        .envelope(2, [0.0, 1.2, 0.15, 0.05])
        .envelope(3, [0.0, 1.8, 0.2, 0.05])
        .envelope(4, [0.0, 0.12, 0.0, 0.05])
        .join(&[(2, 1, 1.6), (3, 1, 2.0), (3, 3, 1.1), (4, 1, 1.0)])
        // Thin, as its pickups make it.
        .with(&[(FILTER, 3.0), (CUTOFF, 260.0), (FOLLOW, 0.6), (DRIVE, 0.15), (REVERB, 0.08)])
        .wheel(5.5)
        .0
}

/// Six drawbars, with a click as the key goes down.
fn organ() -> Patch {
    let mut organ = Make::new(0.34);
    for (i, (ratio, level)) in [(0.5, 0.8), (1.5, 0.55), (1.0, 0.9), (2.0, 0.6), (3.0, 0.35), (4.0, 0.3)].into_iter().enumerate() {
        organ = organ.op(i + 1, ratio, level, 0.0, &[(HEARD, 1.0), (KEY_ABOVE, if ratio > 2.0 { -3.0 } else { 0.0 })]).envelope(i + 1, [0.004, 0.0, 1.0, 0.03]);
    }
    // The last is a little louder at first.
    organ
        .envelope(6, [0.0, 0.12, 0.6, 0.03])
        .join(&[(1, 1, 0.15), (3, 3, 0.15)])
        .with(&[(DRIVE, 0.12), (CHORUS, 0.45), (REVERB, 0.2)])
        .wheel(6.6)
        .0
}

/// It brightens as it gets loud, which is what brass does.
fn brass() -> Patch {
    Make::new(0.45)
        .op(1, 1.0, 0.85, 0.5, &[(HEARD, 1.0), (PAN, -0.15)])
        .op(2, 1.0, 0.95, 0.6, &[(KEY_ABOVE, -4.0)])
        .op(3, 1.0, 0.7, 0.5, &[(HEARD, 1.0), (FINE, 7.0), (PAN, 0.15)])
        .op(4, 1.0, 0.9, 0.6, &[(FINE, 5.0), (KEY_ABOVE, -4.0)])
        .envelope(1, [0.03, 0.5, 0.85, 0.12])
        .envelope(2, [0.07, 0.6, 0.7, 0.12])
        .envelope(3, [0.04, 0.5, 0.85, 0.14])
        .envelope(4, [0.1, 0.7, 0.65, 0.14])
        .join(&[(2, 1, 2.6), (4, 3, 2.3), (2, 2, 0.8), (4, 4, 0.8)])
        // A slight scoop up to the note.
        .with(&[(PITCH_DEPTH, 0.5), (PITCH_CENTRE, 1.0), (pitch_envelope(ATTACK), 0.06), (pitch_envelope(RELEASE), 5.0)])
        .with(&[(CHORUS, 0.15), (REVERB, 0.25)])
        .wheel(5.2)
        .0
}

fn strings() -> Patch {
    Make::new(0.34)
        .op(1, 1.0, 0.8, 0.3, &[(HEARD, 1.0)])
        .op(2, 1.0, 0.9, 0.5, &[(KEY_ABOVE, -5.0)])
        .op(3, 2.0, 0.4, 0.3, &[(HEARD, 1.0), (FINE, -6.0)])
        .op(4, 1.0, 0.8, 0.5, &[(KEY_ABOVE, -5.0), (FINE, 4.0)])
        .envelope(1, [0.28, 1.0, 0.9, 0.5])
        .envelope(2, [0.4, 1.0, 0.8, 0.5])
        .envelope(3, [0.35, 1.0, 0.8, 0.45])
        .envelope(4, [0.5, 1.0, 0.7, 0.45])
        .join(&[(2, 1, 1.6), (2, 2, 1.0), (4, 3, 1.3), (4, 4, 0.7)])
        .with(&[(UNISON, 3.0), (DETUNE, 11.0), (SPREAD, 0.8), (FILTER, 1.0), (CUTOFF, 5200.0), (FOLLOW, 0.3)])
        .with(&[(lfo(1, LFO_RATE), 5.1), (lfo(1, LFO_DELAY), 0.5), (lfo(1, LFO_FADE), 0.8), (CHORUS, 0.35), (REVERB, 0.4)])
        .route(0, Source::Lfo2, Source::Nothing, TUNE, 0.06)
        .wheel(5.1)
        .0
}

/// Breath is noise in a narrow band, made by a slow noise pushing a sine about.
fn flute() -> Patch {
    Make::new(0.66)
        .op(1, 1.0, 0.95, 0.3, &[(HEARD, 1.0)])
        .op(2, 1.0, 0.7, 0.5, &[])
        .op(3, 2.0, 0.1, 0.3, &[(HEARD, 1.0)])
        .op(4, 2.0, 0.06, 0.4, &[(HEARD, 1.0), (PHASE, 0.3)])
        .op(5, 1.0, 1.0, 0.0, &[(WAVE, Wave::Noise as usize as f32), (FIXED, 1.0), (HERTZ, 40.0)])
        .envelope(1, [0.06, 0.4, 0.9, 0.12])
        .envelope(2, [0.09, 0.5, 0.6, 0.12])
        .envelope(3, [0.05, 0.3, 0.7, 0.1])
        .envelope(4, [0.02, 0.25, 0.45, 0.08])
        .join(&[(2, 1, 0.5), (5, 4, 6.0)])
        .with(&[(lfo(1, LFO_RATE), 4.8), (lfo(1, LFO_DELAY), 0.4), (lfo(1, LFO_FADE), 0.6), (REVERB, 0.35)])
        .route(0, Source::Lfo2, Source::Nothing, TUNE, 0.08)
        .route(1, Source::Lfo2, Source::Nothing, VOLUME, 0.05)
        .wheel(5.0)
        .0
}

fn bass() -> Patch {
    Make::new(0.70)
        .op(1, 1.0, 1.0, 0.4, &[(HEARD, 1.0)])
        .op(2, 1.0, 0.95, 0.8, &[(KEY_ABOVE, -4.0)])
        .op(3, 2.0, 0.7, 0.9, &[(KEY_ABOVE, -6.0)])
        .op(4, 0.5, 0.35, 0.3, &[(HEARD, 1.0)])
        .envelope(1, [0.0, 2.5, 0.35, 0.08])
        .envelope(2, [0.0, 0.5, 0.25, 0.08])
        .envelope(3, [0.0, 0.12, 0.0, 0.05])
        .envelope(4, [0.0, 2.0, 0.4, 0.08])
        .join(&[(2, 1, 2.3), (2, 2, 0.7), (3, 1, 1.6)])
        .with(&[(DRIVE, 0.1)])
        .wheel(5.5)
        .0
}

/// A saw through a filter that snaps shut, with a glide from a key that's held to the next.
fn squelch() -> Patch {
    Make::new(0.57)
        .op(1, 1.0, 0.8, 0.2, &[(HEARD, 1.0), (WAVE, Wave::Saw as usize as f32)])
        .op(2, 0.5, 0.45, 0.2, &[(HEARD, 1.0), (WAVE, Wave::Square as usize as f32)])
        .envelope(1, [0.0, 1.5, 0.7, 0.06])
        .envelope(2, [0.0, 1.5, 0.7, 0.06])
        .filter_envelope([0.0, 0.35, 0.1, 0.1])
        .with(&[(FILTER, 1.0), (STEEP, 1.0), (CUTOFF, 180.0), (RESONANCE, 0.62), (FOLLOW, 0.5), (FILTER_DEPTH, 3.6), (DRIVE, 0.25)])
        .with(&[(GLIDE, 0.07), (LEGATO, 1.0)])
        .route(0, Source::Velocity, Source::Nothing, FILTER_DEPTH, 1.5)
        .wheel(5.5)
        .0
}

fn pad() -> Patch {
    Make::new(0.33)
        .op(1, 1.0, 0.8, 0.2, &[(HEARD, 1.0), (PAN, -0.3)])
        .op(2, 2.0, 0.8, 0.3, &[(FINE, 3.0), (KEY_ABOVE, -5.0)])
        .op(3, 1.0, 0.7, 0.2, &[(HEARD, 1.0), (FINE, -5.0), (PAN, 0.3)])
        .op(4, 5.0, 0.6, 0.4, &[(KEY_ABOVE, -7.0)])
        .op(5, 4.0, 0.14, 0.3, &[(HEARD, 1.0), (FINE, 8.0)])
        .envelope(1, [0.7, 2.0, 0.85, 1.8])
        .envelope(2, [1.8, 3.0, 0.7, 2.0])
        .envelope(3, [0.9, 2.0, 0.85, 2.0])
        .envelope(4, [2.5, 4.0, 0.5, 2.0])
        .envelope(5, [0.3, 3.0, 0.3, 2.5])
        .join(&[(2, 1, 1.3), (4, 3, 0.8)])
        .with(&[(UNISON, 2.0), (DETUNE, 8.0), (SPREAD, 0.9), (CHORUS, 0.4), (REVERB, 0.6), (lfo(1, LFO_RATE), 0.17), (lfo(1, LFO_SYNC), 0.0)])
        // The two halves brighten and dull against each other, very slowly.
        .route(0, Source::Lfo2, Source::Nothing, joins(1, 0), 0.6)
        .route(1, Source::Lfo2, Source::Nothing, joins(3, 2), -0.5)
        .wheel(4.5)
        .0
}

fn lead() -> Patch {
    Make::new(0.41)
        .op(1, 1.0, 0.85, 0.2, &[(HEARD, 1.0)])
        .op(2, 1.0, 0.9, 0.3, &[(KEY_ABOVE, -4.0)])
        .op(3, 2.0, 0.45, 0.2, &[(HEARD, 1.0), (FINE, 4.0)])
        .envelope(1, [0.004, 0.6, 0.85, 0.12])
        .envelope(2, [0.0, 0.8, 0.75, 0.12])
        .envelope(3, [0.004, 0.6, 0.7, 0.1])
        .join(&[(2, 1, 2.0), (2, 2, 1.3), (2, 3, 1.1)])
        .with(&[(UNISON, 2.0), (DETUNE, 6.0), (SPREAD, 0.5), (DRIVE, 0.2), (GLIDE, 0.06), (LEGATO, 1.0)])
        .with(&[(ECHO, 0.22), (ECHO_TIME, 0.33), (ECHO_AGAIN, 0.35), (ECHO_TONE, 3500.0), (REVERB, 0.2)])
        .wheel(5.6)
        // Pressing the key harder does as the wheel does.
        .route(6, Source::Lfo1, Source::Pressure, TUNE, 0.4)
        .0
}

/// Two saws a little apart over a pulse an octave down.
fn fat_bass() -> Patch {
    Make::analogue(0.5)
        .osc(1, Shape::Saw, 0.0, 0.0, 0.8)
        .osc(2, Shape::Saw, 0.0, 7.0, 0.7)
        .osc(3, Shape::Pulse, -12.0, -3.0, 0.6)
        .amp([0.002, 1.2, 0.75, 0.09])
        .filter_envelope([0.0, 0.4, 0.15, 0.12])
        .with(&[(CUTOFF, 210.0), (RESONANCE, 0.22), (FOLLOW, 0.45), (FILTER_DEPTH, 2.8), (DRIVE, 0.12)])
        .with(&[(MONO, 1.0), (GLIDE, 0.04), (LEGATO, 1.0)])
        .route(0, Source::Velocity, Source::Nothing, FILTER_DEPTH, 1.0)
        .wheel(5.5)
        .0
}

/// One saw, and a filter that nearly whistles as it shuts.
fn rubber_bass() -> Patch {
    Make::analogue(0.5)
        .osc(1, Shape::Saw, 0.0, 0.0, 1.0)
        .amp([0.001, 1.5, 0.6, 0.05])
        .filter_envelope([0.0, 0.26, 0.2, 0.08])
        .with(&[(CUTOFF, 230.0), (RESONANCE, 0.68), (FOLLOW, 0.6), (FILTER_DEPTH, 3.1), (DRIVE, 0.2)])
        .with(&[(MONO, 1.0), (GLIDE, 0.06), (LEGATO, 1.0), (DRIFT, 0.05)])
        .route(0, Source::Velocity, Source::Nothing, FILTER_DEPTH, 1.4)
        .wheel(5.5)
        .0
}

fn round_bass() -> Patch {
    Make::analogue(0.5)
        .osc(1, Shape::Triangle, 0.0, 0.0, 1.0)
        .osc(2, Shape::Pulse, 0.0, 4.0, 0.25)
        .osc(3, Shape::Sine, -12.0, 0.0, 0.5)
        .amp([0.003, 1.8, 0.6, 0.1])
        .filter_envelope([0.0, 0.3, 0.2, 0.1])
        .with(&[(CUTOFF, 420.0), (RESONANCE, 0.05), (FOLLOW, 0.5), (FILTER_DEPTH, 1.6)])
        .with(&[(MONO, 1.0), (GLIDE, 0.05), (LEGATO, 1.0)])
        .wheel(5.0)
        .0
}

/// Three saws, one note at a time, always sliding to the next.
fn solo_lead() -> Patch {
    Make::analogue(0.55)
        .osc(1, Shape::Saw, 0.0, 0.0, 0.8)
        .osc(2, Shape::Saw, 0.0, 9.0, 0.7)
        .osc(3, Shape::Saw, -12.0, -5.0, 0.4)
        .amp([0.004, 0.8, 0.85, 0.16])
        .filter_envelope([0.01, 0.9, 0.5, 0.2])
        .with(&[(CUTOFF, 900.0), (RESONANCE, 0.3), (FOLLOW, 0.6), (FILTER_DEPTH, 2.0), (DRIVE, 0.15)])
        .with(&[(MONO, 1.0), (GLIDE, 0.07), (DRIFT, 0.25)])
        .with(&[(ECHO, 0.24), (ECHO_TIME, 0.36), (ECHO_AGAIN, 0.35), (ECHO_TONE, 3000.0), (REVERB, 0.18)])
        .wheel(5.8)
        .route(6, Source::Lfo1, Source::Pressure, TUNE, 0.4)
        .0
}

/// Two pulses whose widths go in and out against each other.
fn hollow_lead() -> Patch {
    Make::analogue(0.4)
        .osc(1, Shape::Pulse, 0.0, 0.0, 0.8)
        .osc(2, Shape::Pulse, 0.0, 6.0, 0.6)
        .amp([0.01, 0.6, 0.85, 0.2])
        .filter_envelope([0.02, 0.8, 0.6, 0.2])
        .with(&[(CUTOFF, 1300.0), (RESONANCE, 0.15), (FOLLOW, 0.7), (FILTER_DEPTH, 1.4)])
        .with(&[(lfo(1, LFO_RATE), 0.45), (lfo(1, LFO_SYNC), 0.0), (lfo(1, LFO_WAVE), 1.0)])
        .route(0, Source::Lfo2, Source::Nothing, osc(0, O_PULSE), 0.28)
        .route(1, Source::Lfo2, Source::Nothing, osc(1, O_PULSE), -0.22)
        .with(&[(MONO, 1.0), (GLIDE, 0.05), (LEGATO, 1.0), (CHORUS, 0.2), (REVERB, 0.25)])
        .wheel(5.4)
        .0
}

/// The filter by itself, round and round at the key's own pitch, with breath under it.
fn whistle() -> Patch {
    Make::analogue(0.33)
        .osc(1, Shape::Sine, 0.0, 0.0, 0.05)
        .amp([0.05, 0.3, 0.9, 0.15])
        .with(&[(CUTOFF, 261.626), (RESONANCE, 1.0), (FOLLOW, 1.0), (NOISE, 0.03), (NOISE_SOFT, 0.5), (DRIFT, 0.0)])
        .with(&[(lfo(1, LFO_RATE), 5.2), (lfo(1, LFO_DELAY), 0.35), (lfo(1, LFO_FADE), 0.5), (REVERB, 0.35), (ECHO, 0.15)])
        .route(0, Source::Lfo2, Source::Nothing, TUNE, 0.12)
        .with(&[(MONO, 1.0), (GLIDE, 0.09)])
        .wheel(5.2)
        .0
}

fn warm_pad() -> Patch {
    Make::analogue(0.35)
        .osc(1, Shape::Saw, 0.0, -4.0, 0.7)
        .osc(2, Shape::Saw, 0.0, 5.0, 0.7)
        .osc(3, Shape::Triangle, -12.0, 0.0, 0.4)
        .amp([0.6, 2.0, 0.85, 1.4])
        .filter_envelope([1.2, 3.0, 0.6, 1.5])
        .with(&[(CUTOFF, 480.0), (RESONANCE, 0.1), (FOLLOW, 0.4), (FILTER_DEPTH, 1.5), (DRIFT, 0.4)])
        .with(&[(UNISON, 2.0), (DETUNE, 7.0), (SPREAD, 0.8), (CHORUS, 0.4), (REVERB, 0.5), (TOUCHED, 0.15)])
        .wheel(4.6)
        .0
}

fn string_machine() -> Patch {
    Make::analogue(0.35)
        .osc(1, Shape::Saw, 0.0, 0.0, 0.7)
        .osc(2, Shape::Pulse, 0.0, 5.0, 0.35)
        .osc(3, Shape::Saw, 12.0, -4.0, 0.35)
        .amp([0.16, 1.0, 0.95, 0.5])
        .with(&[(CUTOFF, 3200.0), (RESONANCE, 0.0), (FOLLOW, 0.3), (DRIFT, 0.3), (TOUCHED, 0.05)])
        .with(&[(lfo(1, LFO_RATE), 0.7), (lfo(1, LFO_SYNC), 0.0)])
        .route(0, Source::Lfo2, Source::Nothing, osc(1, O_PULSE), 0.3)
        .with(&[(UNISON, 3.0), (DETUNE, 9.0), (SPREAD, 0.9), (CHORUS, 0.7), (REVERB, 0.35)])
        .wheel(5.4)
        .0
}

/// The filter opens as the note comes in, a little late.
fn synth_brass() -> Patch {
    Make::analogue(0.4)
        .osc(1, Shape::Saw, 0.0, 0.0, 0.8)
        .osc(2, Shape::Saw, 0.0, 8.0, 0.8)
        .amp([0.02, 0.5, 0.9, 0.14])
        .filter_envelope([0.07, 0.5, 0.55, 0.16])
        .with(&[(CUTOFF, 380.0), (RESONANCE, 0.12), (FOLLOW, 0.5), (FILTER_DEPTH, 2.8), (DRIFT, 0.25)])
        .with(&[(CHORUS, 0.25), (REVERB, 0.25)])
        .route(0, Source::Velocity, Source::Nothing, FILTER_DEPTH, 1.0)
        .wheel(5.2)
        .0
}

fn filter_pluck() -> Patch {
    Make::analogue(0.5)
        .osc(1, Shape::Saw, 0.0, 0.0, 0.8)
        .osc(2, Shape::Pulse, 0.0, 5.0, 0.5)
        .amp([0.0, 1.4, 0.0, 0.25])
        .filter_envelope([0.0, 0.32, 0.0, 0.25])
        .with(&[(osc(1, O_PULSE), 0.3), (CUTOFF, 320.0), (RESONANCE, 0.35), (FOLLOW, 0.7), (FILTER_DEPTH, 3.6)])
        .with(&[(ECHO, 0.2), (ECHO_TIME, 0.28), (ECHO_AGAIN, 0.3), (REVERB, 0.25), (CHORUS, 0.15)])
        .route(0, Source::Velocity, Source::Nothing, FILTER_DEPTH, 1.2)
        .wheel(5.2)
        .0
}

/// A resonant filter that takes three seconds to open and longer to shut.
fn slow_sweep() -> Patch {
    Make::analogue(0.3)
        .osc(1, Shape::Saw, 0.0, -5.0, 0.7)
        .osc(2, Shape::Pulse, 0.0, 5.0, 0.6)
        .osc(3, Shape::Saw, -12.0, 0.0, 0.4)
        .amp([0.5, 2.0, 0.9, 2.0])
        .filter_envelope([3.0, 5.0, 0.3, 2.5])
        .with(&[(CUTOFF, 230.0), (RESONANCE, 0.55), (FOLLOW, 0.4), (FILTER_DEPTH, 3.4), (DRIFT, 0.35), (TOUCHED, 0.15)])
        .with(&[(UNISON, 2.0), (DETUNE, 8.0), (SPREAD, 0.9), (CHORUS, 0.35), (REVERB, 0.5)])
        .wheel(4.6)
        .0
}

/// A string organ through a slow phaser and a long room.
fn phased_strings() -> Patch {
    Make::analogue(0.6)
        .osc(1, Shape::Saw, 0.0, 0.0, 0.7)
        .osc(2, Shape::Saw, 12.0, 3.0, 0.35)
        .osc(3, Shape::Pulse, 0.0, -4.0, 0.3)
        .amp([0.35, 1.0, 0.95, 1.1])
        .with(&[(CUTOFF, 3600.0), (RESONANCE, 0.0), (FOLLOW, 0.3), (DRIFT, 0.2), (TOUCHED, 0.05)])
        .with(&[(PHASER, 1.0), (PHASER_RATE, 0.16), (PHASER_AGAIN, 0.45)])
        .with(&[(UNISON, 2.0), (DETUNE, 6.0), (SPREAD, 0.8), (CHORUS, 0.3), (REVERB, 0.55), (ECHO, 0.12), (ECHO_TIME, 0.5)])
        .wheel(5.0)
        .0
}

/// The second oscillator torn by the first, and swept down as the note goes on.
fn laser_harp() -> Patch {
    Make::analogue(0.4)
        .osc(1, Shape::Saw, 0.0, 0.0, 0.25)
        .osc(2, Shape::Saw, 7.0, 0.0, 0.9)
        .amp([0.004, 1.0, 0.85, 0.35])
        .filter_envelope([0.01, 1.6, 0.25, 0.4])
        .with(&[(SYNC, 1.0), (CUTOFF, 5000.0), (RESONANCE, 0.1), (FOLLOW, 0.4), (FILTER_DEPTH, 0.8), (DRIFT, 0.05)])
        .route(0, Source::FilterEnvelope, Source::Nothing, osc(1, O_SEMITONES), 22.0)
        .with(&[(CHORUS, 0.3), (REVERB, 0.45), (ECHO, 0.25), (ECHO_TIME, 0.4), (ECHO_AGAIN, 0.4)])
        .wheel(5.5)
        .0
}

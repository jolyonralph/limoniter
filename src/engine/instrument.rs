//! What makes the sound. An instrument has a place for every note the engine may have on the go, all made before
//! playing starts; the engine says which place to start, let go and make sound from.

use super::SLOTS;
use super::effects::Sends;

/// A change that isn't a note, as MIDI has them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// A numbered controller (the pedal is 64) and its value.
    Controller(u8, u8),
    /// The bend wheel, -8192 to 8191.
    Bend(i16),
    /// How hard the keys are held, all together.
    Pressure(u8),
    /// How hard one key is held.
    KeyPressure(u8, u8),
    /// Another sound.
    Program(u8),
    /// One of the instrument's own settings, by its number there, in its own units: not a thing MIDI has, but what a
    /// control on the screen, or the knob that's joined to it, moves.
    Setting(u16, f32),
}

/// Everything but `set_rate` runs in the sound thread: it mustn't allocate, free, wait or touch a file.
pub trait Instrument: Send {
    /// The speakers' samples in a second, told once before playing starts.
    fn set_rate(&mut self, rate: f64);
    /// Starts a note in a place (under `SLOTS`), which may still hold an old one that's done with.
    fn start(&mut self, place: usize, key: u8, velocity: u8);
    /// The key's let go: the note begins to die away.
    fn release(&mut self, place: usize);
    /// Adds a note's next stretch of sound to two silent buffers of one length; false once it has died away. The
    /// sound mustn't depend on how long the stretches are.
    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool;
    /// The same, with what the note sends to the reverb and the chorus added to two more silent buffers.
    fn render_with_sends(&mut self, place: usize, left: &mut [f32], right: &mut [f32], _sends: &mut Sends) -> bool {
        self.render(place, left, right)
    }
    /// What it makes of all its notes together, such as echoes: given their sum, it adds to two silent buffers. Once
    /// it has said true it's asked again, notes or no notes, until it says false.
    fn echo(&mut self, _from: (&[f32], &[f32]), _left: &mut [f32], _right: &mut [f32]) -> bool {
        false
    }
    /// Everything is to be quiet: the engine fades the notes, and this ends what `echo` still has.
    fn hush(&mut self) {}
    /// The note has been faded out by the engine, and its place may be forgotten.
    fn stop(&mut self, _place: usize) {}
    /// How loud a note is at this moment, to choose the one least missed.
    fn level(&self, place: usize) -> f32;
    fn control(&mut self, _control: Control) {}
    /// Puts every controller back as it was at the start.
    fn reset_controls(&mut self) {}
}

/// An instrument and where its sound goes in the mix.
pub struct Part {
    pub instrument: Box<dyn Instrument>,
    /// 1 is as it comes.
    pub level: f32,
    /// -1 (left) to 1 (right).
    pub pan: f32,
    pub mute: bool,
}

impl Part {
    pub fn new(instrument: impl Instrument + 'static) -> Part {
        Part { instrument: Box::new(instrument), level: 1.0, pan: 0.0, mute: false }
    }
}

/// How a plain note grows and dies away. Times are in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub attack: f64,
    /// The time to fall most of the way (to about a third) from the top, and again from where it's held when let go.
    pub decay: f64,
    /// The level it's held at, 0 to 1.
    pub sustain: f64,
    pub release: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Done,
    Attack,
    Held,
    LetGo,
}

#[derive(Clone, Copy, Default)]
struct Tone {
    stage: Stage,
    /// Turns of the wave, 0 to 1, and how much of one a sample is.
    phase: f64,
    step: f64,
    level: f64,
    loudness: f64,
}

/// The plain test instrument: a sine that grows and dies away.
pub struct Sine {
    shape: Shape,
    rate: f64,
    attack: f64,
    decay: f64,
    release: f64,
    bend: f64,
    tones: Vec<Tone>,
}

/// The sine's settings: the time it takes to grow, and to die away once let go, in seconds.
pub const SINE_ATTACK: u16 = 0;
pub const SINE_RELEASE: u16 = 1;

/// Quieter than this (80 dB down) and a note's over.
const SILENT: f64 = 1e-4;

impl Sine {
    pub fn new(shape: Shape) -> Sine {
        let mut sine = Sine { shape, rate: 48_000.0, attack: 0.0, decay: 0.0, release: 0.0, bend: 1.0, tones: vec![Tone::default(); SLOTS] };
        sine.set_rate(48_000.0);
        sine
    }

    /// A note that's held for as long as the key is.
    pub fn held() -> Sine {
        Sine::new(Shape { attack: 0.005, decay: 0.2, sustain: 0.7, release: 0.06 })
    }

    /// A short click, the same however long the key is down.
    pub fn click() -> Sine {
        Sine::new(Shape { attack: 0.001, decay: 0.012, sustain: 0.0, release: 0.012 })
    }
}

impl Instrument for Sine {
    fn set_rate(&mut self, rate: f64) {
        self.rate = rate;
        let fall = |seconds: f64| (-1.0 / (seconds.max(1e-4) * rate)).exp();
        self.attack = 1.0 / (self.shape.attack.max(1e-4) * rate);
        self.decay = fall(self.shape.decay);
        self.release = fall(self.shape.release);
    }

    fn start(&mut self, place: usize, key: u8, velocity: u8) {
        let hertz = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
        self.tones[place] = Tone { stage: Stage::Attack, phase: 0.0, step: hertz / self.rate, level: 0.0, loudness: (f64::from(velocity) / 127.0).powi(2) * 0.5 };
    }

    fn release(&mut self, place: usize) {
        if self.tones[place].stage != Stage::Done {
            self.tones[place].stage = Stage::LetGo;
        }
    }

    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        let tone = &mut self.tones[place];
        let sustain = self.shape.sustain;
        for (l, r) in left.iter_mut().zip(right) {
            match tone.stage {
                Stage::Done => return false,
                Stage::Attack => {
                    tone.level += self.attack;
                    if tone.level >= 1.0 {
                        tone.level = 1.0;
                        tone.stage = Stage::Held;
                    }
                }
                Stage::Held => tone.level = sustain + (tone.level - sustain) * self.decay,
                Stage::LetGo => tone.level *= self.release,
            }
            if tone.level < SILENT && tone.stage != Stage::Attack {
                tone.stage = Stage::Done;
                return false;
            }
            let sample = ((tone.phase * std::f64::consts::TAU).sin() * tone.level * tone.loudness) as f32;
            *l += sample;
            *r += sample;
            tone.phase = (tone.phase + tone.step * self.bend).fract();
        }
        tone.stage != Stage::Done
    }

    fn level(&self, place: usize) -> f32 {
        (self.tones[place].level * self.tones[place].loudness) as f32
    }

    fn control(&mut self, control: Control) {
        match control {
            // Two semitones either way, MIDI's usual range.
            Control::Bend(by) => self.bend = (f64::from(by) / 8192.0 * 2.0 / 12.0).exp2(),
            Control::Setting(which, seconds) if seconds.is_finite() => {
                match which {
                    SINE_ATTACK => self.shape.attack = f64::from(seconds),
                    SINE_RELEASE => self.shape.release = f64::from(seconds),
                    _ => return,
                }
                self.set_rate(self.rate);
            }
            _ => {}
        }
    }

    fn reset_controls(&mut self) {
        self.bend = 1.0;
    }
}

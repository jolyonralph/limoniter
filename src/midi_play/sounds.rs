//! The instruments a MIDI song is played with, for the engine: sounds from the SoundFont that's been chosen, or made
//! by Limoniter in code (`midi_made`), as a module made from the song would have. There's one for each channel, with
//! every sound the song uses on it, so a program change only says which.
//!
//! It's a plain player: one sample to a note, its volume shape, and the channel's volume, expression, pan, bend and
//! pedal. A SoundFont's layers, filters and slow movements need the proper player that's to come.

use crate::engine::SLOTS;
use crate::engine::instrument::{Control, Instrument, Part};
use crate::engine::song::{Song, What};
use crate::midi_made;
use crate::soundfont::{Picked, SoundFont};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A sample, how it's tuned, and how it grows and dies away (in seconds).
struct Sound {
    data: Arc<[i16]>,
    looped: Option<(usize, usize)>,
    rate: f64,
    /// The key it sounds as, read at that rate. A drum has none: it's the same whichever key it's on.
    root: Option<u8>,
    /// Semitones it's tuned up by.
    tune: f64,
    /// Rings for as long as it does, whenever its key's let go.
    rings: bool,
    volume: f32,
    pan: f32,
    attack: f64,
    hold: f64,
    decay: f64,
    sustain: f64,
    release: f64,
    /// How loud each stretch of the sample is, to tell which note would be least missed.
    peaks: Vec<f32>,
}

/// How many samples a stretch of `peaks` is.
const STRETCH: usize = 512;
/// No sound is this one.
const NONE: u16 = u16::MAX;
/// What every note is turned down by, to leave room for many at once: about as loud as the module player.
const ROOM: f32 = 0.3;

/// A bank and program (bank 128 is drums), and which sound each key plays.
type Patch = ((u16, u8), Box<[u16; 128]>);

/// The sounds of a whole song, shared by its parts.
#[derive(Default)]
struct Sounds {
    all: Vec<Sound>,
    patches: Vec<Patch>,
}

impl Sound {
    fn new(data: Vec<i16>, rate: f64, root: Option<u8>) -> Sound {
        let peaks = data.chunks(STRETCH).map(|s| f32::from(s.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0).min(32_767) as i16) / 32_768.0).collect();
        Sound { data: data.into(), looped: None, rate, root, tune: 0.0, rings: false, volume: 0.9, pan: 0.0, attack: 0.0, hold: 0.0, decay: 0.0, sustain: 1.0, release: 0.5, peaks }
    }

    fn made(made: midi_made::Made, drum: bool) -> Sound {
        let release = if made.sustained { 0.15 } else { 0.5 };
        Sound { looped: made.looped, rings: drum && made.looped.is_none(), attack: made.attack.into(), release, ..Sound::new(made.data, made.rate.into(), (!drum).then_some(60)) }
    }

    fn picked(p: Picked, drum: bool) -> Sound {
        let e = p.envelope;
        let shape = if drum { (0.0, 0.0, 0.0, 1.0) } else { (e.attack.into(), e.hold.into(), e.decay.min(8.0).into(), e.sustain.into()) };
        let (attack, hold, decay, sustain) = shape;
        Sound { looped: p.looped, rings: drum && p.looped.is_none(), tune: f64::from(p.tune_cents) / 100.0, volume: p.volume, pan: p.pan, attack, hold, decay, sustain, release: e.release.max(0.02).into(), ..Sound::new(p.data, p.rate.into(), (!drum).then_some(p.root_key)) }
    }

    fn alike(&self, other: &Sound) -> bool {
        let of = |s: &Sound| ((s.looped, s.rate, s.root, s.tune, s.volume, s.pan), (s.attack, s.hold, s.decay, s.sustain, s.release));
        of(self) == of(other) && self.data == other.data
    }
}

/// The instruments for each channel of a song, with `drums` of every sixteen the drums.
pub fn parts(song: &Song, font: Option<&SoundFont>, drums: u8) -> Vec<Part> {
    // What each program is asked for, found by going through the song as it'll be played.
    let mut asked: BTreeMap<(u16, u8), BTreeSet<u8>> = BTreeMap::new();
    let mut channels = [Chosen::default(); crate::engine::MAX_PARTS];
    let mut count = 0;
    for event in &song.events {
        let part = usize::from(event.part);
        let Some(chosen) = channels.get_mut(part) else { continue };
        match event.what {
            What::Control(control) => {
                chosen.hear(control);
            }
            What::Note { key, .. } => {
                asked.entry(chosen.patch(event.part % 16 == drums)).or_default().insert(key);
                count = count.max(part + 1);
            }
        }
    }
    let mut sounds = Sounds::default();
    let mut families: BTreeMap<u8, u16> = BTreeMap::new();
    let mut made_drums: BTreeMap<u8, u16> = BTreeMap::new();
    for (patch, keys) in asked {
        let (bank, program) = patch;
        let mut known: Vec<(u8, u16)> = Vec::new();
        let from = sounds.all.len();
        for key in keys {
            let found = font.filter(|f| f.has(bank, program)).and_then(|f| f.pick(bank, program, key, 100));
            let n = match found {
                Some(p) => sounds.keep(Sound::picked(p, bank == 128), from),
                None if bank == 128 => *made_drums.entry(key).or_insert_with(|| sounds.add(Sound::made(midi_made::drum(key), true))),
                None => {
                    let family = midi_made::family_of(program);
                    *families.entry(family).or_insert_with(|| sounds.add(Sound::made(midi_made::melodic(family), false)))
                }
            };
            known.push((key, n));
        }
        // Keys the song doesn't use play what the nearest does.
        let mut keys = Box::new([NONE; 128]);
        for (key, slot) in (0u8..).zip(keys.iter_mut()) {
            *slot = known.iter().min_by_key(|(k, _)| k.abs_diff(key)).map_or(NONE, |(_, n)| *n);
        }
        sounds.patches.push((patch, keys));
    }
    let sounds = Arc::new(sounds);
    (0..count).map(|part| Part::new(Channel::new(sounds.clone(), part % 16 == usize::from(drums)))).collect()
}

impl Sounds {
    fn add(&mut self, sound: Sound) -> u16 {
        self.all.push(sound);
        (self.all.len() - 1).min(usize::from(NONE)) as u16
    }

    /// Adds one, or finds the same among those from a place on: many keys share a sample.
    fn keep(&mut self, sound: Sound, from: usize) -> u16 {
        match self.all[from..].iter().position(|s| s.alike(&sound)) {
            Some(i) => (from + i).min(usize::from(NONE)) as u16,
            None => self.add(sound),
        }
    }
}

/// The bank and program a channel has chosen. A bank only counts from the next program change.
#[derive(Clone, Copy, Default)]
struct Chosen {
    next_bank: u8,
    bank: u8,
    program: u8,
}

impl Chosen {
    /// Whether it changed the sound.
    fn hear(&mut self, control: Control) -> bool {
        match control {
            Control::Controller(0, bank) => self.next_bank = bank,
            Control::Program(program) => {
                (self.bank, self.program) = (self.next_bank, program);
                return true;
            }
            _ => {}
        }
        false
    }

    fn patch(self, drums: bool) -> (u16, u8) {
        (if drums { 128 } else { self.bank.into() }, self.program)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Done,
    Held,
    /// Its key is up, and the pedal holds it.
    Pedal,
    LetGo,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    stage: Stage,
    sound: u16,
    key: u8,
    /// Where it's reading the sample, how far it moves for each sample made (with no bend), and if it has looped.
    at: f64,
    step: f64,
    looped: bool,
    /// Samples since it began, and since it was let go.
    age: u64,
    going: u64,
    /// How many samples it takes to die away, and the height of its shape when it was let go.
    release: f64,
    from: f64,
    velocity: f32,
    left: f32,
    right: f32,
}

/// One MIDI channel.
struct Channel {
    sounds: Arc<Sounds>,
    drums: bool,
    rate: f64,
    smoothing: f32,
    chosen: Chosen,
    /// Which of the sounds' patches that is.
    patch: usize,
    volume: f32,
    expression: f32,
    pan: f32,
    bend: f64,
    /// Semitones the wheel goes to either side.
    range: f64,
    /// The channel's own tuning, in whole semitones and the part of one.
    tune: (f64, f64),
    /// The setting that data entry changes, if any.
    setting: (u8, u8),
    pedal: bool,
    /// How much faster notes are read for the wheel and the tuning.
    bent: f64,
    voices: Vec<Voice>,
}

const NO_SETTING: (u8, u8) = (127, 127);

impl Channel {
    fn new(sounds: Arc<Sounds>, drums: bool) -> Channel {
        let mut channel = Channel {
            sounds,
            drums,
            rate: 48_000.0,
            smoothing: 1.0,
            chosen: Chosen::default(),
            patch: 0,
            volume: 0.0,
            expression: 0.0,
            pan: 0.0,
            bend: 0.0,
            range: 2.0,
            tune: (0.0, 0.0),
            setting: NO_SETTING,
            pedal: false,
            bent: 1.0,
            voices: vec![Voice::default(); SLOTS],
        };
        channel.as_at_first();
        channel
    }

    fn as_at_first(&mut self) {
        self.chosen = Chosen::default();
        self.find_patch();
        (self.volume, self.expression, self.pan) = (100.0 / 127.0, 1.0, 0.0);
        (self.bend, self.range, self.tune, self.setting) = (0.0, 2.0, (0.0, 0.0), NO_SETTING);
        self.set_pedal(false);
        self.set_bent();
    }

    fn find_patch(&mut self) {
        let wanted = self.chosen.patch(self.drums);
        self.patch = self.sounds.patches.iter().position(|(is, _)| *is == wanted).unwrap_or(usize::MAX);
    }

    fn set_bent(&mut self) {
        self.bent = ((self.bend * self.range + self.tune.0 + self.tune.1) / 12.0).exp2();
    }

    fn set_pedal(&mut self, down: bool) {
        self.pedal = down;
        if !down {
            self.let_go_of(|v| v.stage == Stage::Pedal);
        }
    }

    fn let_go_of(&mut self, which: impl Fn(&Voice) -> bool) {
        for place in 0..self.voices.len() {
            if which(&self.voices[place]) {
                self.let_go(place, None);
            }
        }
    }

    /// Begins a note's dying away, over its own time or one given in seconds.
    fn let_go(&mut self, place: usize, over: Option<f64>) {
        let voice = &mut self.voices[place];
        let sound = &self.sounds.all[usize::from(voice.sound)];
        if over.is_none() && sound.rings {
            return;
        }
        voice.from = height(sound, voice, self.rate);
        voice.stage = Stage::LetGo;
        voice.going = 0;
        voice.release = (over.unwrap_or(sound.release) * self.rate).max(1.0);
    }

    /// How loud a note is to be on each side.
    fn sides(&self, voice: &Voice) -> (f32, f32) {
        let sound = &self.sounds.all[usize::from(voice.sound)];
        let level = voice.velocity * self.volume * self.expression * sound.volume * ROOM;
        let pan = (self.pan + sound.pan).clamp(-1.0, 1.0);
        // As much power wherever it's put, and as it is in the middle.
        let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
        (level * angle.cos() * std::f32::consts::SQRT_2, level * angle.sin() * std::f32::consts::SQRT_2)
    }

    fn data_entry(&mut self, value: u8, fine: bool) {
        let value = f64::from(value);
        match (self.setting, fine) {
            ((0, 0), false) => self.range = value.min(24.0),
            ((0, 0), true) => self.range = self.range.trunc() + value / 100.0,
            // Tuning by parts of a semitone, 64 the middle, then by whole ones.
            ((0, 1), false) => self.tune.1 = (value - 64.0) / 64.0,
            ((0, 2), false) => self.tune.0 = value - 64.0,
            _ => {}
        }
        self.set_bent();
    }
}

/// The height of a note's shape at its age, 0 to 1.
fn height(sound: &Sound, voice: &Voice, rate: f64) -> f64 {
    if voice.stage == Stage::LetGo {
        return voice.from * (1.0 - voice.going as f64 / voice.release).max(0.0);
    }
    let mut t = voice.age as f64 / rate;
    if t < sound.attack {
        return t / sound.attack;
    }
    t -= sound.attack + sound.hold;
    if t < 0.0 {
        1.0
    } else if t < sound.decay {
        1.0 - (1.0 - sound.sustain) * t / sound.decay
    } else {
        sound.sustain
    }
}

/// The sample at a place between two, by the smooth curve through the four around it.
fn read(sound: &Sound, at: f64, looped: bool) -> f32 {
    let i = at as usize;
    let part = (at - i as f64) as f32;
    let one = |i: usize| f32::from(sound.data.get(i).copied().unwrap_or(0)) / 32_768.0;
    let ahead = |i: usize| match sound.looped {
        Some((from, to)) if i >= to => one(from + (i - to) % (to - from)),
        _ => one(i),
    };
    let before = match sound.looped {
        Some((from, to)) if looped && i == from => one(to - 1),
        _ => i.checked_sub(1).map_or(0.0, one),
    };
    let (a, b, c, d) = (before, one(i), ahead(i + 1), ahead(i + 2));
    let (k1, k2, k3) = ((c - a) / 2.0, a - 2.5 * b + 2.0 * c - d / 2.0, (d - a) / 2.0 + 1.5 * (b - c));
    ((k3 * part + k2) * part + k1) * part + b
}

impl Instrument for Channel {
    fn set_rate(&mut self, rate: f64) {
        self.rate = rate;
        self.smoothing = (1.0 - (-1.0 / (0.005 * rate)).exp()) as f32;
    }

    fn start(&mut self, place: usize, key: u8, velocity: u8) {
        // A string that's struck again stops ringing as it was.
        self.let_go_of(|v| v.stage == Stage::Pedal && v.key == key);
        let n = self.sounds.patches.get(self.patch).map_or(NONE, |(_, keys)| keys[usize::from(key & 127)]);
        let Some(sound) = self.sounds.all.get(usize::from(n)) else {
            self.voices[place] = Voice::default();
            return;
        };
        let semitones = sound.tune + sound.root.map_or(0.0, |root| f64::from(key) - f64::from(root));
        let step = sound.rate / self.rate * (semitones / 12.0).exp2();
        let mut voice = Voice { stage: Stage::Held, sound: n, key, step, velocity: f32::from(velocity) / 127.0, ..Voice::default() };
        (voice.left, voice.right) = self.sides(&voice);
        self.voices[place] = voice;
    }

    fn release(&mut self, place: usize) {
        if self.voices[place].stage != Stage::Held {
            return;
        }
        if self.pedal && !self.drums {
            self.voices[place].stage = Stage::Pedal;
        } else {
            self.let_go(place, None);
        }
    }

    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        let mut voice = self.voices[place];
        if voice.stage == Stage::Done {
            return false;
        }
        let sound = &self.sounds.all[usize::from(voice.sound)];
        let (to_left, to_right) = self.sides(&voice);
        let end = sound.looped.map_or(sound.data.len(), |(_, to)| to) as f64;
        for (l, r) in left.iter_mut().zip(right) {
            let high = height(sound, &voice, self.rate);
            let over = match voice.stage {
                Stage::LetGo => high <= 0.0,
                _ => high <= 0.0 && voice.age as f64 / self.rate > sound.attack + sound.hold + sound.decay,
            };
            if over || voice.at >= end {
                voice.stage = Stage::Done;
                break;
            }
            let sample = read(sound, voice.at, voice.looped) * high as f32;
            voice.left += (to_left - voice.left) * self.smoothing;
            voice.right += (to_right - voice.right) * self.smoothing;
            *l += sample * voice.left;
            *r += sample * voice.right;
            voice.age += 1;
            voice.going += 1;
            voice.at += voice.step * self.bent;
            if let Some((from, to)) = sound.looped
                && voice.at >= to as f64
            {
                voice.at = from as f64 + (voice.at - to as f64) % (to - from) as f64;
                voice.looped = true;
            }
        }
        self.voices[place] = voice;
        voice.stage != Stage::Done
    }

    fn level(&self, place: usize) -> f32 {
        let voice = &self.voices[place];
        if voice.stage == Stage::Done {
            return 0.0;
        }
        let sound = &self.sounds.all[usize::from(voice.sound)];
        let peak = sound.peaks.get(voice.at as usize / STRETCH).copied().unwrap_or(0.0);
        peak * voice.left.max(voice.right) * height(sound, voice, self.rate) as f32
    }

    fn control(&mut self, control: Control) {
        if self.chosen.hear(control) {
            self.find_patch();
        }
        match control {
            Control::Bend(by) => {
                self.bend = f64::from(by) / 8192.0;
                self.set_bent();
            }
            Control::Controller(number, value) => {
                let part = f32::from(value) / 127.0;
                match number {
                    6 => self.data_entry(value, false),
                    7 => self.volume = part,
                    10 => self.pan = ((f32::from(value) - 64.0) / 63.0).max(-1.0),
                    11 => self.expression = part,
                    38 => self.data_entry(value, true),
                    64 => self.set_pedal(value >= 64),
                    // The other kind of setting, which each make has its own of.
                    98 | 99 => self.setting = NO_SETTING,
                    100 => self.setting.1 = value,
                    101 => self.setting.0 = value,
                    120 => {
                        for place in 0..self.voices.len() {
                            if self.voices[place].stage != Stage::Done {
                                self.let_go(place, Some(0.005));
                            }
                        }
                    }
                    121 => {
                        (self.expression, self.bend, self.setting) = (1.0, 0.0, NO_SETTING);
                        self.set_pedal(false);
                        self.set_bent();
                    }
                    123..=127 => {
                        for place in 0..self.voices.len() {
                            self.release(place);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn reset_controls(&mut self) {
        self.as_at_first();
    }
}

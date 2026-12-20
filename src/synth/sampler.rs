//! A synthesizer's sound made into samples: for a tracker's song, for the sample library, or as files. Each is played
//! by the sound engine at its best quality, put at the rate it will be played at, and looped if it's one that holds.

use super::looper;
use crate::engine::instrument::Part;
use crate::engine::remote::engine;
use crate::fm::patch::{CHORUS, ECHO, Patch, REVERB, SPACE, UNISON, WIDTH};
use crate::fm::{Fm, Quality};
use crate::i18n::{tf, tr};
use crate::tracker::convert::dither_to_8bit;
use crate::tracker::doc::{Instr, Slot};
use std::sync::atomic::{AtomicBool, Ordering};

const RATE: f64 = 48_000.0;
/// What FastTracker plays a sample at for its C-4, and the Amiga's clock over its periods.
const PC_RATE: f64 = 8363.0;
const PAL: f64 = 3_546_895.0;
/// The most bytes an Amiga song has room for in a sample, and the most samples an instrument has.
pub const AMIGA_MOST: usize = 131_070;
pub const ZONES: usize = 16;
/// The loudest a sample is made.
const PEAK: f32 = 0.95;
/// How long a held sound is listened to, to see whether it dies away.
const LISTENED: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// One sample of 8 bits.
    Amiga,
    /// Several of 16 bits over the keyboard, and an envelope.
    Pc,
    /// Files at a plain rate, for the library or for other programs.
    Files,
}

#[derive(Clone, Debug, PartialEq)]
pub struct How {
    pub shape: Shape,
    /// The lowest and the highest key sampled, and how far apart they are, in semitones. An Amiga song has the first.
    pub low: u8,
    pub high: u8,
    pub apart: u8,
    /// Which of the synthesizer's keys a song's middle C plays (C-2 on the Amiga, C-4 on the PC).
    pub middle: u8,
    pub velocity: u8,
    /// The longest a sample may be, in seconds.
    pub seconds: f32,
    pub rate: u32,
    pub loops: bool,
    /// The chorus, the echo and the reverb are left out; and the detuned copies.
    pub no_effects: bool,
    pub no_copies: bool,
}

impl How {
    /// What suits a song or a file, until something else is chosen.
    pub fn usual(shape: Shape) -> How {
        let pc = How { shape, low: 36, high: 84, apart: 12, middle: 60, velocity: 100, seconds: 4.0, rate: 44_100, loops: true, no_effects: false, no_copies: false };
        match shape {
            // An octave over the song's middle C, which is twice the rate and so twice the brightness.
            Shape::Amiga => How { low: 72, high: 72, seconds: 2.5, rate: 0, ..pc },
            Shape::Pc => pc,
            Shape::Files => How { low: 60, high: 60, ..pc },
        }
    }

    pub fn keys(&self) -> Vec<u8> {
        if self.shape == Shape::Amiga { vec![self.low] } else { (self.low..=self.high.max(self.low)).step_by(usize::from(self.apart.max(1))).take(ZONES).collect() }
    }

    /// The song's own number for the note a key is, if it has it.
    pub fn note_of(&self, key: u8) -> Option<u8> {
        let (middle, most) = if self.shape == Shape::Amiga { (13, 36) } else { (49, 96) };
        u8::try_from(i16::from(key) - i16::from(self.middle) + middle).ok().filter(|n| (1..=most).contains(n))
    }

    /// The rate a key's sample is made at: exactly one that the song plays the note at.
    pub fn rate_of(&self, key: u8) -> f64 {
        match self.shape {
            Shape::Amiga => PAL / f64::from(crate::tracker::doc::PERIODS[usize::from(self.note_of(key).unwrap_or(13)) - 1]),
            Shape::Pc => PC_RATE * (self.semitones() / 12.0).exp2(),
            Shape::Files => self.rate.into(),
        }
    }

    /// The nearest whole number of semitones from FastTracker's rate to the one chosen.
    fn semitones(&self) -> f64 {
        ((f64::from(self.rate) / PC_RATE).log2() * 12.0).round()
    }

    /// Bytes to a sample.
    pub fn width(&self) -> usize {
        if self.shape == Shape::Amiga { 1 } else { 2 }
    }

    /// The most it can come to, in bytes, before it's made.
    pub fn at_most(&self) -> usize {
        let one = |key: &u8| (f64::from(self.seconds) * self.rate_of(*key)) as usize * self.width();
        let all = self.keys().iter().map(one).sum();
        if self.shape == Shape::Amiga { AMIGA_MOST.min(all) } else { all }
    }

    /// The sound as it's to be sampled.
    fn sound(&self, patch: &Patch) -> Patch {
        let mut patch = patch.clone();
        if self.no_effects {
            [CHORUS, REVERB, ECHO, SPACE].into_iter().for_each(|place| patch.set(place, 0.0));
        }
        if self.no_copies {
            patch.set(UNISON, 1.0);
            patch.set(WIDTH, 0.0);
        }
        patch
    }
}

/// How a sample ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// It loops, and how unlike the join's two sides are (`looper::Found`).
    Looped { start: usize, length: usize, cost: f64 },
    /// It dies away, and that's all of it.
    Dies,
    /// It was still sounding, and was faded out at the longest it may be.
    Cut,
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub key: u8,
    pub data: Vec<i16>,
    pub rate: f64,
    /// How far its pitch is from the key's when it's played at its rate, in cents: a loop's a whole number of samples.
    pub cents: f64,
    pub end: End,
}

#[derive(Clone, Debug)]
pub struct Made {
    pub how: How,
    pub name: String,
    pub samples: Vec<Sample>,
    /// How loud it is in each fiftieth of a second after its key's let go, from 1.
    pub release: Vec<f32>,
}

/// One note held, and then let go of for a while if that's wanted: both sides together.
fn played(patch: &Patch, key: u8, velocity: u8, held: usize, after: usize) -> Vec<f32> {
    let part = Part { level: 0.5, ..Part::new(Fm::new([patch.clone()].into(), Quality::Export)) };
    let (mut engine, mut remote) = engine(vec![part], RATE as u32);
    remote.note_on(0, key, velocity);
    let (mut left, mut right) = (vec![0.0; held + after], vec![0.0; held + after]);
    engine.render(&mut left[..held], &mut right[..held]);
    remote.note_off(0, key);
    engine.render(&mut left[held..], &mut right[held..]);
    left.iter().zip(&right).map(|(l, r)| l + r).collect()
}

/// The loudness of each fiftieth of a second.
fn loudness(sound: &[f32]) -> Vec<f32> {
    sound.as_chunks::<{ RATE as usize / 50 }>().0.iter().map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()).collect()
}

/// Whether a sound that's being held is on its way to nothing, and when it's got there, in seconds.
fn dies(sound: &[f32]) -> Option<f64> {
    let loud = loudness(sound);
    let most = loud.iter().fold(0.0f32, |a, b| a.max(*b));
    let silent = most * 0.002;
    let over = loud.iter().rposition(|l| *l > silent).map_or(0, |i| i + 1);
    let mean = |part: &[f32]| part.iter().sum::<f32>() / part.len().max(1) as f32;
    let (third, quarter) = (loud.len() / 3, loud.len() / 4);
    let (middle, late) = (mean(&loud[third..third + quarter]), mean(&loud[loud.len() - quarter..]));
    // Gone already, or half as loud and more as it was some seconds before.
    (over + 25 < loud.len() || late < middle * 0.6).then_some(over as f64 / 50.0)
}

fn hertz(key: u8) -> f64 {
    440.0 * ((f64::from(key) - 69.0) / 12.0).exp2()
}

/// The sound of one key at its rate, and how it ends.
fn one(patch: &Patch, how: &How, key: u8) -> (Vec<f32>, f64, End) {
    let rate = how.rate_of(key);
    let sound = played(patch, key, how.velocity, (RATE * LISTENED) as usize, 0);
    let most = if how.shape == Shape::Amiga { AMIGA_MOST } else { usize::MAX };
    let longest = ((f64::from(how.seconds) * rate) as usize).min(most) & !1;
    let source = RATE / rate;
    let dying = dies(&sound);
    if how.loops && dying.is_none() {
        let heard = ((longest as f64 * source) as usize).min(sound.len());
        // So many that the loop's being a whole number of them, and an even one, is under a cent.
        let least = (2000.0 * source) as usize;
        let room = heard.saturating_sub(least * 2);
        let from = ((looper::settled(&sound, RATE) * RATE) as usize).min(room);
        if let Some(found) = looper::find(&sound[..heard], RATE, hertz(key), from, least) {
            let length = ((found.length / source / 2.0).round() * 2.0) as usize;
            let step = found.length / length as f64;
            let end = ((found.end as f64 / step) as usize).min(longest) & !1;
            let mut data = looper::resample(&sound, step, end);
            if end > length {
                let start = end - length;
                looper::join(&mut data, start, end, (found.blend as f64 / step) as usize);
                return (data, 1200.0 * (step / source).log2(), End::Looped { start, length, cost: found.cost });
            }
        }
    }
    let all = dying.map_or(longest, |over| (((over * rate) as usize + 2) & !1).min(longest));
    let mut data = looper::resample(&sound, source, all.min((sound.len() as f64 / source) as usize));
    // The end's smoothed to nothing: quickly if there's hardly anything there, and over a quarter of it if there is.
    let n = data.len();
    let cut = dying.is_none_or(|over| (over * rate) as usize > longest + 2);
    let fade = if cut { n / 4 } else { (rate * 0.02) as usize }.min(n);
    for (i, s) in data[n - fade..].iter_mut().enumerate() {
        *s *= 0.5 + 0.5 * (std::f32::consts::PI * (i + 1) as f32 / fade as f32).cos();
    }
    (data, 0.0, if cut { End::Cut } else { End::Dies })
}

/// Makes the samples. None if it's told to stop.
pub fn make(patch: &Patch, name: &str, how: &How, stop: &AtomicBool) -> Option<Made> {
    let patch = how.sound(patch);
    let keys = how.keys();
    let (patch, stopped) = (&patch, || stop.load(Ordering::Relaxed));
    // Two at once: it's for the person who's waiting, and the rest of the computer's theirs.
    let mut done = Vec::new();
    for two in keys.chunks(2) {
        if stopped() {
            return None;
        }
        done.extend(std::thread::scope(|s| two.iter().map(|key| s.spawn(move || (*key, one(patch, how, *key)))).collect::<Vec<_>>().into_iter().filter_map(|t| t.join().ok()).collect::<Vec<_>>()));
    }
    let release = if how.shape == Shape::Pc && !stopped() { released(patch, how, keys[keys.len() / 2]) } else { Vec::new() };
    // All as much louder or quieter, so that they're as loud beside each other as the synthesizer has them.
    let peak = done.iter().flat_map(|(_, (data, ..))| data).fold(1e-6f32, |most, s| most.max(s.abs()));
    let samples = done
        .into_iter()
        .map(|(key, (data, cents, end))| {
            let whole: Vec<i16> = data.iter().map(|s| (s / peak * PEAK * 32767.0).round() as i16).collect();
            Sample { key, data: if how.shape == Shape::Amiga { dither_to_8bit(&whole) } else { whole }, rate: how.rate_of(key), cents, end }
        })
        .collect();
    (!stopped()).then(|| Made { how: how.clone(), name: name.to_string(), samples, release })
}

/// How the sound goes after its key's let go, in fiftieths of a second and from 1.
fn released(patch: &Patch, how: &How, key: u8) -> Vec<f32> {
    let (held, after) = ((RATE * 1.2) as usize, (RATE * 6.0) as usize);
    let sound = played(patch, key, how.velocity, held, after);
    let before = loudness(&sound[held - RATE as usize / 5..held]);
    let from = (before.iter().sum::<f32>() / before.len() as f32).max(1e-6);
    let mut loud: Vec<f32> = loudness(&sound[held..]).iter().map(|l| (l / from).min(1.0)).collect();
    // Beating copies go up and down: a release only goes down.
    for i in (1..loud.len()).rev() {
        loud[i - 1] = loud[i - 1].max(loud[i]);
    }
    let over = loud.iter().position(|l| *l < 0.004).unwrap_or(loud.len());
    loud.truncate(over);
    loud
}

/// A volume envelope's points (ticks and 0 to 64) that hold until the key's let go and then go as `release` does, and
/// the fade that goes with them: FastTracker takes the fade from the note as the envelope falls, so the envelope has
/// what the fade leaves to do.
pub fn envelope(release: &[f32], tempo: u8) -> (Vec<(u16, u8)>, u16) {
    let ticks = |fiftieths: f64| fiftieths / 50.0 * f64::from(tempo) * 0.4;
    let last = ticks(release.len().max(1) as f64).ceil().clamp(1.0, 300.0);
    let fade = (32768.0 / (last * 1.5)).round().clamp(1.0, 4095.0);
    let level = |tick: f64| {
        let at = tick / ticks(1.0);
        let heard = release.get(at as usize).copied().unwrap_or(0.0);
        let left = (1.0 - tick * fade / 32768.0).max(0.05);
        (f64::from(heard) / left * 64.0).clamp(0.0, 64.0)
    };
    let mut points = vec![(0u16, 64u8)];
    // Closer together at first, where most of a release is. The envelope has twelve points at most.
    for i in 1..=9 {
        let tick = (last * (f64::from(i) / 10.0).powi(2)).round().max(f64::from(points[points.len() - 1].0) + 1.0);
        if tick < last {
            points.push((tick as u16, level(tick).round() as u8));
        }
    }
    points.push((last as u16 + 1, 0));
    (points, fade as u16)
}

impl Made {
    pub fn bytes(&self) -> usize {
        self.samples.iter().map(|s| s.data.len() * self.how.width()).sum()
    }

    /// For an Amiga song's sample.
    pub fn slot(&self) -> Option<Slot> {
        let sample = self.samples.first()?;
        let mut slot = Slot { data: sample.data.clone(), volume: 64, pan: 128, loop_len: 2, ..Slot::empty() };
        slot.set_name(&self.name);
        if let End::Looped { start, length, .. } = sample.end {
            slot.set_loop(true, start, length);
        }
        Some(slot)
    }

    /// For a PC song's instrument: its samples over the keyboard, each playing the keys nearest its own.
    pub fn instrument(&self, tempo: u8) -> Option<Instr> {
        let slots: Vec<Slot> = self
            .samples
            .iter()
            .map(|sample| {
                let mut slot = Slot { data: sample.data.clone(), wide: true, kind: 16, volume: 64, pan: 128, ..Slot::empty() };
                slot.set_name(&if self.samples.len() > 1 { format!("{} {}", crate::sound_pitch::midi_name(sample.key.into()), self.name) } else { self.name.clone() });
                let own = i32::from(sample.key) - i32::from(self.how.middle) + 49;
                // The loop's being a whole number of samples is made up for by the finetune, in 128ths of a semitone.
                let up = (sample.rate / PC_RATE).log2() * 12.0;
                slot.relative = (up.round() as i32 - (own - 49)).clamp(-96, 95) as i8;
                slot.finetune = ((up - up.round()) * 128.0 - sample.cents * 1.28).round().clamp(-128.0, 127.0) as i8;
                if let End::Looped { start, length, .. } = sample.end {
                    slot.set_loop(false, start, length);
                }
                slot
            })
            .collect();
        let mut instr = Instr::with_sample(slots.first()?.clone());
        instr.set_name(&self.name);
        instr.header[27] = slots.len() as u8;
        for note in 0..96usize {
            let key = note as i32 - 48 + i32::from(self.how.middle);
            let nearest = (0..self.samples.len()).min_by_key(|i| (i32::from(self.samples[*i].key) - key).abs()).unwrap_or(0);
            instr.header[33 + note] = nearest as u8;
        }
        let (points, fade) = envelope(&self.release, tempo);
        for (i, (tick, value)) in points.iter().enumerate() {
            instr.header[129 + i * 4..131 + i * 4].copy_from_slice(&tick.to_le_bytes());
            instr.header[131 + i * 4..133 + i * 4].copy_from_slice(&u16::from(*value).to_le_bytes());
        }
        instr.header[225] = points.len() as u8;
        // It holds at its first point, and is on.
        (instr.header[227], instr.header[233]) = (0, 3);
        instr.header[239..241].copy_from_slice(&fade.to_le_bytes());
        instr.samples = slots;
        Some(instr)
    }

    /// For the library, or a file: one for each sample.
    pub fn files(&self) -> Vec<crate::instrument_library::Instrument> {
        self.samples
            .iter()
            .map(|s| crate::instrument_library::Instrument {
                name: if self.samples.len() > 1 { format!("{} {}", self.name, crate::sound_pitch::midi_name(s.key.into())) } else { self.name.clone() },
                comment: tr("Made by Limoniter's synthesizer").to_string(),
                rate: s.rate.round() as u32,
                bits: 16,
                data: s.data.clone(),
                note: Some(f64::from(s.key) + s.cents / 100.0),
                looped: match s.end {
                    End::Looped { start, length, .. } => Some(crate::instrument_library::InsLoop { pingpong: false, start, end: start + length }),
                    _ => None,
                },
                source: crate::instrument_library::Source { added: crate::instrument_library::Source::today(), ..Default::default() },
            })
            .collect()
    }

    /// What's to be said of how the samples end, and whether it's something to look into.
    pub fn words(&self) -> Vec<(String, bool)> {
        let names = |which: &dyn Fn(&End) -> bool| self.samples.iter().filter(|s| which(&s.end)).map(|s| crate::sound_pitch::midi_name(s.key.into())).collect::<Vec<_>>().join(", ");
        let mut words = Vec::new();
        let mut say = |keys: String, words_for: &dyn Fn(&str) -> String, wrong: bool| {
            if !keys.is_empty() {
                words.push((words_for(&keys), wrong));
            }
        };
        say(names(&|e| matches!(e, End::Looped { cost, .. } if *cost <= looper::GOOD)), &|keys| tf!("Loops well: {}.", keys), false);
        say(names(&|e| matches!(e, End::Looped { cost, .. } if *cost > looper::GOOD && *cost <= looper::FAIR)), &|keys| tf!("Loops with a blended join, which may be heard as a slight change: {}.", keys), false);
        say(names(&|e| matches!(e, End::Looped { cost, .. } if *cost > looper::FAIR)), &|keys| tf!("No good loop was found for {}: the best there is may wobble. It may loop better without the effects or the doubling, or with a longer sample.", keys), true);
        say(names(&|e| *e == End::Dies), &|keys| tf!("Dies away by itself, so it isn't looped: {}.", keys), false);
        say(names(&|e| *e == End::Cut), &|keys| tf!("Still sounding at the longest you chose, so it's faded out there: {}.", keys), false);
        words
    }
}

#[cfg(test)]
#[path = "sampler_tests.rs"]
mod tests;

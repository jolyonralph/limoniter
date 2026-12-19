//! The drums: a short sound for each of General MIDI's drum numbers, made by `midi_made` in the window's thread before
//! the sound thread has them. Each plays to its end however soon the pad is let go.

use super::instrument::Instrument;
use super::{FADE_SECONDS, SLOTS};
use std::sync::{Arc, OnceLock};

/// The drum numbers General MIDI has.
pub const ALL: std::ops::RangeInclusive<u8> = 35..=81;

/// A drum, by General MIDI's number.
#[derive(Clone, Copy)]
struct Drum(u8);

impl Drum {
    /// General MIDI's name for it.
    fn name(self) -> &'static str {
        match self.0 {
            35 => "Acoustic bass drum",
            36 => "Bass drum",
            37 => "Side stick",
            38 => "Acoustic snare",
            39 => "Hand clap",
            40 => "Electric snare",
            41 => "Low floor tom",
            42 => "Closed hi-hat",
            43 => "High floor tom",
            44 => "Pedal hi-hat",
            45 => "Low tom",
            46 => "Open hi-hat",
            47 => "Low-mid tom",
            48 => "Hi-mid tom",
            49 => "Crash cymbal 1",
            50 => "High tom",
            51 => "Ride cymbal 1",
            52 => "Chinese cymbal",
            53 => "Ride bell",
            54 => "Tambourine",
            55 => "Splash cymbal",
            56 => "Cowbell",
            57 => "Crash cymbal 2",
            58 => "Vibraslap",
            59 => "Ride cymbal 2",
            60 => "High bongo",
            61 => "Low bongo",
            62 => "Muted high conga",
            63 => "Open high conga",
            64 => "Low conga",
            65 => "High timbale",
            66 => "Low timbale",
            67 => "High agogo",
            68 => "Low agogo",
            69 => "Cabasa",
            70 => "Maracas",
            71 => "Short whistle",
            72 => "Long whistle",
            73 => "Short guiro",
            74 => "Long guiro",
            75 => "Claves",
            76 => "High wood block",
            77 => "Low wood block",
            78 => "Muted cuica",
            79 => "Open cuica",
            80 => "Muted triangle",
            81 => "Open triangle",
            other => crate::midi_made::drum_name(other),
        }
    }
}

/// The drum's name, in the language chosen.
pub fn name(drum: u8) -> &'static str {
    crate::i18n::tr(Drum(drum).name())
}

struct Sound {
    data: Vec<f32>,
    rate: f64,
}

/// The made sounds, once made, are kept: they're the same every time.
fn sounds() -> Arc<[Arc<Sound>]> {
    static MADE: OnceLock<Arc<[Arc<Sound>]>> = OnceLock::new();
    let make = |key: u8| {
        let made = crate::midi_made::drum(key);
        Arc::new(Sound { data: made.data.iter().map(|s| f32::from(*s) / 32768.0).collect(), rate: f64::from(made.rate) })
    };
    MADE.get_or_init(|| {
        // Outside the numbers that have a drum of their own, all are the same short click.
        let other = make(0);
        (0..128).map(|key| if (27..=87).contains(&key) { make(key) } else { other.clone() }).collect()
    })
    .clone()
}

#[derive(Clone, Copy, Default)]
struct Hit {
    on: bool,
    drum: u8,
    /// How far into the sound it is, in the sound's own samples.
    at: f64,
    loudness: f32,
    /// What's left of it, from 1, while it's being stopped by another.
    left: Option<f32>,
}

pub struct Drums {
    sounds: Arc<[Arc<Sound>]>,
    rate: f64,
    hits: Vec<Hit>,
}

/// The closed hi-hat and the one closed by the pedal stop the open one, as one pair of cymbals does.
fn stops(drum: u8, other: u8) -> bool {
    matches!(drum, 42 | 44) && other == 46
}

impl Drums {
    pub fn new() -> Drums {
        Drums { sounds: sounds(), rate: 48_000.0, hits: vec![Hit::default(); SLOTS] }
    }
}

impl Instrument for Drums {
    fn set_rate(&mut self, rate: f64) {
        self.rate = rate;
    }

    fn start(&mut self, place: usize, key: u8, velocity: u8) {
        for hit in self.hits.iter_mut().filter(|h| h.on && stops(key, h.drum)) {
            hit.left = hit.left.or(Some(1.0));
        }
        self.hits[place] = Hit { on: true, drum: key & 127, at: 0.0, loudness: (f32::from(velocity) / 127.0).powi(2) * 0.8, left: None };
    }

    fn release(&mut self, _place: usize) {}

    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        let hit = &mut self.hits[place];
        let sound = &self.sounds[usize::from(hit.drum)];
        let (step, fade) = (sound.rate / self.rate, (1.0 / (FADE_SECONDS * self.rate)) as f32);
        for (l, r) in left.iter_mut().zip(right) {
            let i = hit.at as usize;
            let Some(&now) = sound.data.get(i).filter(|_| hit.on) else {
                hit.on = false;
                return false;
            };
            let next = sound.data.get(i + 1).copied().unwrap_or(0.0);
            let mut sample = (now + (next - now) * hit.at.fract() as f32) * hit.loudness;
            if let Some(gain) = &mut hit.left {
                *gain -= fade;
                if *gain <= 0.0 {
                    hit.on = false;
                    return false;
                }
                sample *= *gain;
            }
            *l += sample;
            *r += sample;
            hit.at += step;
        }
        true
    }

    fn level(&self, place: usize) -> f32 {
        // It dies away over its length, near enough for choosing which to miss.
        let hit = self.hits[place];
        let length = self.sounds[usize::from(hit.drum)].data.len() as f64;
        if hit.on { hit.loudness * (1.0 - hit.at / length).max(0.0) as f32 } else { 0.0 }
    }
}

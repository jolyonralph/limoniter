//! Sounds for Yamaha's DX7, in the system exclusive files (`.syx`) that people keep them in: one voice of 155 bytes,
//! or a bank of 32 packed into 128 each. The layout is the one in the DX7's manual. How its numbers are heard (speeds,
//! depths and touch) is from Google's open version of it (music-synthesizer-for-android, Apache 2.0).
//!
//! A sound made from one is close, not the same: the DX7's own steps and noise aren't copied.

use super::arrange;
use crate::fm::envelope::octaves;
use crate::fm::patch::*;
use crate::i18n::{tf, tr};
use std::path::Path;

/// Yamaha's number.
const YAMAHA: u8 = 0x43;
const ONE: (u8, usize) = (0, 155);
const BANK: (u8, usize) = (9, 4096);
/// Bigger than any collection of banks in one file that's of use.
const MOST: u64 = 8 << 20;
const MOST_VOICES: usize = 32 * 256;

/// A voice as the DX7 has it being edited: 155 numbers, the operators from 6 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Voice([u8; 155]);

/// The voices of a file.
#[derive(Clone, Debug, Default)]
pub struct Bank {
    /// The file's name.
    pub name: String,
    pub voices: Vec<Voice>,
    /// The dumps whose checksum is wrong, so something in them may be too.
    pub wrong_sums: usize,
    /// Whether the file ends in the middle of one.
    pub cut_short: bool,
}

// Where things are in a voice. An operator's 21 come first.
const EG_RATE: usize = 0;
const EG_LEVEL: usize = 4;
const BREAK: usize = 8;
const LEFT_DEPTH: usize = 9;
const RIGHT_DEPTH: usize = 10;
const LEFT_CURVE: usize = 11;
const RIGHT_CURVE: usize = 12;
const RATE_SCALING: usize = 13;
const LFO_TOUCH: usize = 14;
const VELOCITY: usize = 15;
const OUTPUT: usize = 16;
const FIXED_PITCH: usize = 17;
const COARSE: usize = 18;
const FINE_PITCH: usize = 19;
const TUNING: usize = 20;
const PITCH_RATE: usize = 126;
const PITCH_LEVEL: usize = 130;
const ALGORITHM: usize = 134;
const FEEDBACK: usize = 135;
const KEY_SYNC: usize = 136;
const LFO_SPEED: usize = 137;
const LFO_WAIT: usize = 138;
const LFO_PITCH: usize = 139;
const LFO_LEVEL: usize = 140;
const LFO_KEY_SYNC: usize = 141;
const LFO_SHAPE: usize = 142;
const PITCH_TOUCH: usize = 143;
const TRANSPOSE: usize = 144;
const NAME: usize = 145;

/// The most each of an operator's numbers, and each of the rest, can be.
const OPERATOR_MOST: [u8; 21] = [99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 3, 3, 7, 3, 7, 99, 1, 31, 99, 14];
const REST_MOST: [u8; 19] = [99, 99, 99, 99, 99, 99, 99, 99, 31, 7, 1, 99, 99, 99, 99, 1, 5, 7, 48];

impl Voice {
    /// From the 155 as they're sent, with anything out of its range brought into it, as the DX7 does.
    fn new(bytes: &[u8]) -> Voice {
        let mut v = [0; 155];
        for (i, (v, b)) in v.iter_mut().zip(bytes).enumerate() {
            let most = match i {
                0..PITCH_RATE => OPERATOR_MOST[i % 21],
                PITCH_RATE..NAME => REST_MOST[i - PITCH_RATE],
                _ => 127,
            };
            *v = (*b & 127).min(most);
        }
        Voice(v)
    }

    /// From the 128 it's packed into in a bank.
    fn unpack(b: &[u8; 128]) -> Voice {
        let mut v = [0; 155];
        for i in 0..6 {
            let (from, to) = (&b[i * 17..i * 17 + 17], &mut v[i * 21..i * 21 + 21]);
            to[..11].copy_from_slice(&from[..11]);
            (to[LEFT_CURVE], to[RIGHT_CURVE]) = (from[11] & 3, from[11] >> 2 & 3);
            (to[RATE_SCALING], to[TUNING]) = (from[12] & 7, from[12] >> 3 & 15);
            (to[LFO_TOUCH], to[VELOCITY]) = (from[13] & 3, from[13] >> 2 & 7);
            to[OUTPUT] = from[14];
            (to[FIXED_PITCH], to[COARSE]) = (from[15] & 1, from[15] >> 1 & 31);
            to[FINE_PITCH] = from[16];
        }
        v[PITCH_RATE..PITCH_RATE + 8].copy_from_slice(&b[102..110]);
        v[ALGORITHM] = b[110] & 31;
        (v[FEEDBACK], v[KEY_SYNC]) = (b[111] & 7, b[111] >> 3 & 1);
        v[LFO_SPEED..LFO_SPEED + 4].copy_from_slice(&b[112..116]);
        (v[LFO_KEY_SYNC], v[LFO_SHAPE], v[PITCH_TOUCH]) = (b[116] & 1, b[116] >> 1 & 7, b[116] >> 4 & 7);
        v[TRANSPOSE..].copy_from_slice(&b[117..128]);
        Voice::new(&v)
    }

    pub fn name(&self) -> String {
        // The DX7's letters are ASCII but for a few.
        let name: String = self.0[NAME..].iter().map(|b| match b {
            92 => '\u{a5}',
            126 => '\u{2192}',
            127 => '\u{2190}',
            32..=125 => char::from(*b),
            _ => ' ',
        }).collect();
        let name = name.trim();
        if name.is_empty() { tr("No name").to_string() } else { name.to_string() }
    }

    /// An operator's numbers, counting from 0 for operator 1.
    fn operator(&self, i: usize) -> &[u8] {
        &self.0[(5 - i) * 21..(5 - i) * 21 + 21]
    }

    fn get(&self, at: usize) -> f32 {
        f32::from(self.0[at])
    }

    /// The same sound here, as near as it can be, and what couldn't be matched.
    pub fn patch(&self) -> (Patch, Vec<String>) {
        let mut p = Patch::usual();
        let mut missed = Missed::default();
        let arrangement = &arrange::ALL[usize::from(self.0[ALGORITHM])];
        for i in 0..OPS {
            self.operator_to(i, &mut p, &mut missed);
            if arrangement.heard.contains(&(i as u8 + 1)) {
                p.set(op(i, HEARD), 1.0 / arrangement.heard.len() as f32);
            }
        }
        let (round, others) = arrangement.joins.split_last().unwrap_or((&(1, 1), &[]));
        for (from, to) in others {
            p.set(joins(usize::from(*from) - 1, usize::from(*to) - 1), DEEPEST);
        }
        if self.0[FEEDBACK] > 0 {
            p.set(joins(usize::from(round.0) - 1, usize::from(round.1) - 1), DEEPEST * (self.get(FEEDBACK) - 8.0).exp2());
        }
        self.pitch_envelope_to(&mut p, &mut missed);
        self.lfo_to(&mut p);
        p.set(TUNE, self.get(TRANSPOSE) - 24.0);
        p.set(VOLUME, 0.5);
        if self.0[KEY_SYNC] == 0 {
            missed.free = true;
        }
        (p, missed.words())
    }

    fn operator_to(&self, i: usize, p: &mut Patch, missed: &mut Missed) {
        let o = self.operator(i);
        let get = |at: usize| f32::from(o[at]);
        let used = o[OUTPUT] > 0;
        let mut set = |s: usize, v: f32| p.set(op(i, s), v);
        if o[FIXED_PITCH] == 0 {
            set(RATIO, if o[COARSE] == 0 { 0.5 } else { get(COARSE) } * (1.0 + get(FINE_PITCH) / 100.0));
        } else {
            set(FIXED, 1.0);
            set(HERTZ, 10f32.powf(f32::from(o[COARSE] & 3) + get(FINE_PITCH) / 100.0));
        }
        // About a cent a step.
        set(FINE, get(TUNING) - 7.0);
        // Three quarters of a decibel a step, but for the lowest, which go down faster. The touch is said from the
        // hardest here, and from a little under that there.
        let velocity = get(VELOCITY);
        let level = octaves(get(OUTPUT)).exp2() * 10f32.powf(velocity * 0.7 / 20.0);
        set(LEVEL, if used { level.min(1.0) } else { 0.0 });
        set(TOUCH, velocity * 0.19);
        missed.touch |= used && velocity > 5.0;
        set(KEY_POINT, get(BREAK) + 21.0);
        for (s, curve, depth) in [(KEY_BELOW, LEFT_CURVE, LEFT_DEPTH), (KEY_ABOVE, RIGHT_CURVE, RIGHT_DEPTH)] {
            let bent = matches!(o[curve], 1 | 2);
            missed.bent |= used && bent && o[depth] > 0;
            // A bent one is nothing near the middle key and steeper further off: this is right three octaves away.
            let most = if bent { 4.0 } else { 24.0 };
            set(s, get(depth) / 99.0 * if o[curve] < 2 { -most } else { most });
        }
        set(KEY_SPEED, get(RATE_SCALING) / 8.0);
        let mut set = |s: usize, v: f32| p.set(op_envelope(i, s), v);
        set(FOUR_RATES, 1.0);
        for n in 0..4 {
            // What the key adds at middle C is put into the rates, as ours is said from there.
            set(RATE_1 + n, (get(EG_RATE + n) + get(RATE_SCALING) * 13.0 / 8.0 * 64.0 / 41.0).min(99.0));
            set(LEVEL_1 + n, get(EG_LEVEL + n));
        }
    }

    fn pitch_envelope_to(&self, p: &mut Patch, missed: &mut Missed) {
        let octaves: [f32; 4] = std::array::from_fn(|i| pitch_level(self.0[PITCH_LEVEL + i]));
        if octaves == [0.0; 4] {
            return;
        }
        let low = octaves.iter().fold(0.0f32, |a, b| a.min(*b));
        let all = octaves.iter().fold(0.0f32, |a, b| a.max(*b)) - low;
        // Ours goes four octaves in all, and the DX7's four each way.
        let reach = all.min(4.0);
        missed.pitch |= all > 4.0;
        p.set(PITCH_DEPTH, reach * 12.0);
        p.set(PITCH_CENTRE, -low / all);
        p.set(pitch_envelope(FOUR_RATES), 1.0);
        for (i, octaves) in octaves.iter().enumerate() {
            p.set(pitch_envelope(LEVEL_1 + i), (octaves - low) / all * 99.0);
            // Its speed, in octaves a second, as the rate here that goes as fast.
            let speed = pitch_speed(self.0[PITCH_RATE + i]) / 21.3 / all;
            p.set(pitch_envelope(RATE_1 + i), (speed * 16.0 / 0.042_06).log2() * 4.0 * 64.0 / 41.0);
        }
    }

    fn lfo_to(&self, p: &mut Patch) {
        let levels: [f32; OPS] = std::array::from_fn(|i| p.get(op(i, LEVEL)));
        let mut set = |s: usize, v: f32| p.set(lfo(0, s), v);
        // Triangle, falling, rising, square, sine and steps by chance, in its order.
        set(LFO_WAVE, [1.0, 3.0, 2.0, 4.0, 0.0, 5.0][usize::from(self.0[LFO_SHAPE]).min(5)]);
        let speed = (165 * u32::from(self.0[LFO_SPEED])) >> 6;
        let speed = if speed == 0 { 1 } else { speed * (11 + speed.saturating_sub(160) / 16) };
        // Its unit is a step of a 32-bit circle, 25,190,424 a second.
        let unit = 25_190_424.0 / 4_294_967_296.0;
        set(LFO_RATE, speed as f32 * unit);
        let wait = 99 - u32::from(self.0[LFO_WAIT]);
        if wait < 99 {
            let wait = (16 + (wait & 15)) << (1 + (wait >> 4));
            set(LFO_DELAY, 0.5 / unit / wait as f32);
            set(LFO_FADE, 0.5 / unit / (wait & 0xFF80).max(128) as f32);
        }
        set(LFO_SYNC, self.get(LFO_KEY_SYNC));
        let mut next = 0;
        let mut join = |by: Source, to: usize, amount: f32| {
            for (s, v) in [(FROM, Source::Lfo1 as usize as f32), (BY, by as usize as f32), (TO, to as f32), (AMOUNT, amount)] {
                p.set(route(next, s), v);
            }
            next += 1;
        };
        // An octave at the very most. The wheel brings in as much as the sound's own touch lets it, up to a semitone.
        let reach: f32 = [0.0, 10.0, 20.0, 33.0, 55.0, 92.0, 153.0, 255.0][usize::from(self.0[PITCH_TOUCH])] / 255.0 * 12.0;
        if reach > 0.0 {
            join(Source::Wheel, TUNE, reach.min(1.0) / 96.0);
            if self.0[LFO_PITCH] > 0 {
                join(Source::Nothing, TUNE, reach * self.get(LFO_PITCH) / 99.0 / 96.0);
            }
        }
        let mut lowered = [None; OPS];
        for (i, lowered) in lowered.iter_mut().enumerate() {
            let touch = [0.0, 66.0, 109.0, 255.0][usize::from(self.operator(i)[LFO_TOUCH])] / 255.0;
            let decibels = touch * self.get(LFO_LEVEL) / 99.0 * 48.0;
            if decibels > 0.0 && levels[i] > 0.0 {
                // It only ever takes away, so the middle of its way is half of that down.
                let lost = levels[i] * (1.0 - 10f32.powf(-decibels / 20.0)) / 2.0;
                join(Source::Nothing, op(i, LEVEL), lost);
                *lowered = Some(levels[i] - lost);
            }
        }
        for (i, level) in lowered.into_iter().enumerate() {
            if let Some(level) = level {
                p.set(op(i, LEVEL), level);
            }
        }
    }
}

/// What in a voice has nothing here to match it.
#[derive(Default)]
struct Missed {
    free: bool,
    touch: bool,
    bent: bool,
    pitch: bool,
}

impl Missed {
    fn words(&self) -> Vec<String> {
        [
            (self.touch, tr("It answers to touch more than any sound here can.")),
            (self.bent, tr("Its levels bend across the keyboard, and here they go evenly, so keys far from the middle differ.")),
            (self.pitch, tr("Its pitch envelope goes further than four octaves, and here it's cut down to them.")),
            (self.free, tr("Its waves run on from note to note, and here each note begins them afresh.")),
        ]
        .into_iter()
        .filter(|(missed, _)| *missed)
        .map(|(_, words)| words.to_string())
        .collect()
    }
}

/// A pitch envelope's level, in octaves from the pitch as played.
fn pitch_level(level: u8) -> f32 {
    const LOW: [f32; 19] = [-128.0, -116.0, -104.0, -95.0, -85.0, -76.0, -68.0, -61.0, -56.0, -52.0, -49.0, -46.0, -43.0, -41.0, -39.0, -37.0, -35.0, -33.0, -32.0];
    const HIGH: [f32; 14] = [38.0, 40.0, 43.0, 46.0, 49.0, 53.0, 58.0, 65.0, 73.0, 82.0, 92.0, 103.0, 115.0, 127.0];
    let level = usize::from(level.min(99));
    let steps = match level {
        0..19 => LOW[level],
        19..86 => level as f32 - 50.0,
        _ => HIGH[level - 86],
    };
    steps / 32.0
}

/// And its speed, in steps of a twenty-first of an octave a second or so.
fn pitch_speed(rate: u8) -> f32 {
    const SPEEDS: [u8; 100] = [
        1, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 14, 14, 15, 16, 16, 17, 18, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 30, 31, 33, 34, 36, 37, 38, 39, 41, 42, 44, 46, 47, 49, 51, 53, 54, 56, 58, 60, 62, 64, 66, 68, 70, 72, 74, 76, 79, 82, 85, 88, 91, 94, 98, 102, 106, 110, 115, 120, 125, 130, 135, 141, 147, 153, 159, 165, 171, 178, 185, 193, 202, 211, 232, 243, 254, 255,
    ];
    f32::from(SPEEDS[usize::from(rate.min(99))])
}

/// The voices in a file's bytes. Anything else in it is passed over.
pub fn read(bytes: &[u8], name: &str) -> Result<Bank, String> {
    let mut bank = Bank { name: name.to_string(), ..Bank::default() };
    let mut at = 0;
    while let Some(begins) = bytes[at..].iter().position(|b| *b == 0xF0).map(|i| at + i) {
        at = begins + 1;
        let [_, YAMAHA, channel @ 0..=15, kind, high, low, rest @ ..] = &bytes[begins..] else { continue };
        let _ = channel;
        let length = usize::from(*high) << 7 | usize::from(*low);
        if (*kind, length) != ONE && (*kind, length) != BANK {
            continue;
        }
        let ends = rest.iter().position(|b| *b > 127).unwrap_or(rest.len());
        if ends < length {
            bank.cut_short = true;
            continue;
        }
        let (data, after) = rest.split_at(length);
        let sum = data.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)).wrapping_neg() & 127;
        bank.wrong_sums += usize::from(ends == length || after.first() != Some(&sum));
        if length == ONE.1 {
            bank.voices.push(Voice::new(data));
        } else {
            bank.voices.extend(data.as_chunks().0.iter().map(Voice::unpack));
        }
        if bank.voices.len() >= MOST_VOICES {
            break;
        }
        at = begins + 6 + length;
    }
    match (bank.voices.is_empty(), bank.cut_short) {
        (false, _) => Ok(bank),
        (true, true) => Err(tr("It has a DX7's sounds, but it's cut short before the end of the first.").to_string()),
        (true, false) => Err(tr("There are no DX7 sounds in it. Files from other synthesizers have the same ending.").to_string()),
    }
}

impl Bank {
    /// What's wrong with it, if anything is.
    pub fn trouble(&self) -> Option<String> {
        let mut words = Vec::new();
        if self.wrong_sums > 0 {
            words.push(tr("Its checksum is wrong, so the file may be damaged and some sounds not as they were."));
        }
        if self.cut_short {
            words.push(tr("Part of it is cut short, and that part is left out."));
        }
        (!words.is_empty()).then(|| words.join(" "))
    }
}

pub fn load(path: &Path) -> Result<Bank, String> {
    let wrong = |e: std::io::Error| tf!("{} couldn't be read ({}).", path.display(), e);
    if std::fs::metadata(path).map_err(wrong)?.len() > MOST {
        return Err(tf!("{} is too big to be DX7 sounds.", path.display()));
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    read(&std::fs::read(path).map_err(wrong)?, &name).map_err(|why| format!("{name}: {why}"))
}

#[cfg(test)]
pub mod tests;

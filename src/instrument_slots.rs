//! Instruments and a song's sample slots: an instrument put into a slot (converted to the song's kind, its loop kept,
//! its note written as the relative note and finetune so that each key plays its own note), and a slot taken out as
//! an instrument (with the module and slot it came from).
//!
//! The tracker's middle key (FastTracker's C-4, ProTracker's C-2) is MIDI's 60. A sample plays at its base rate on
//! that key, and each semitone up doubles the speed by 2^(1/12); so a sound of pitch `p` made to sound right on
//! every key has its relative note and finetune set to `60 - p`, whatever its rate.

use crate::audio_out::resample;
use crate::instrument_library::{InsLoop, Instrument, Source};
use crate::tracker::convert::{apply_restored, dither_to_8bit};
use crate::tracker::doc::Slot;

/// The rate a song's format plays a sample at its middle key.
pub fn base_rate(amiga: bool) -> f64 {
    if amiga { 8287.0 } else { 8363.0 }
}

/// The most frames a ProTracker sample holds.
pub const AMIGA_MOST: usize = 131_070;

/// A slot made of an instrument, with what was changed to make it fit said.
pub struct Placed {
    pub slot: Slot,
    pub report: Vec<String>,
}

/// How the instrument is made to fit: the 8-bit ones restored to 16 bits (a song that holds 16 bits), or just widened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fit {
    pub restore: bool,
}

/// Frames at `to` of frames at `from`, rounded.
fn scaled(n: usize, from: usize, to: usize) -> usize {
    if from == 0 { 0 } else { (n as f64 * to as f64 / from as f64).round() as usize }
}

fn to_i16(x: &[f32]) -> Vec<i16> {
    x.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect()
}

/// The slot an instrument makes in a song of this kind.
pub fn to_slot(ins: &Instrument, amiga: bool, fit: Fit) -> Placed {
    let mut report = Vec::new();
    let mut slot = Slot { volume: 64, pan: 128, ..Slot::empty() };
    slot.set_name(&ins.name);
    let rate = f64::from(ins.rate.max(1));
    let base = base_rate(amiga);
    // The semitones from the instrument's pitch up to the middle key's, which a sound that plays right on every key
    // is shifted by (none when the note isn't known).
    let mut shift = ins.note.map_or(0.0, |n| 60.0 - n);
    let mut data = ins.data.clone();
    let mut resampled = false;
    let mut loop_from_to = (data.len(), data.len());
    if amiga {
        // No relative note on the Amiga: the sound itself is moved, so that its note is on the middle key.
        let shift_c = shift.clamp(-36.0, 36.0);
        if (shift_c - shift).abs() > 1e-9 {
            report.push(crate::i18n::tr("The note is too far from the middle for a ProTracker sample; it's tuned as far as it goes.").to_string());
        }
        let to = base / 2f64.powf(shift_c / 12.0);
        if (to - rate).abs() > 0.5 {
            let out = to_i16(&resample(&ins.floats(), rate, to));
            loop_from_to = (data.len(), out.len());
            data = out;
            resampled = true;
        }
    } else {
        // The rate: a sound made at 44.1 kHz would play 2.4 octaves up at the middle key, so the relative note
        // brings it down; when that won't reach, the sound is brought to the song's own rate.
        let mut total = shift + 12.0 * (rate / base).log2();
        if total.abs() > 90.0 {
            let out = to_i16(&resample(&ins.floats(), rate, base));
            loop_from_to = (data.len(), out.len());
            data = out;
            resampled = true;
            total = shift;
            report.push(crate::i18n::tr("The sound was brought to the song's own rate to keep its tuning.").to_string());
        }
        if total.abs() > 95.0 {
            report.push(crate::i18n::tr("The note is further from the middle than a FastTracker sample can be tuned; it's tuned as far as it goes.").to_string());
            total = total.clamp(-95.0, 95.0);
        }
        shift = total;
    }
    if amiga {
        if resampled || ins.bits != 8 {
            data = dither_to_8bit(&data);
            report.push(crate::i18n::tr("The sample is made 8-bit, with dither.").to_string());
        }
        if data.len() > AMIGA_MOST {
            data.truncate(AMIGA_MOST);
            report.push(crate::i18n::tr("The sample is over the 128 KB a module allows and is cut.").to_string());
        }
        if data.len() % 2 == 1 {
            data.push(0);
        }
        slot.wide = false;
        slot.kind = 0;
    } else {
        slot.wide = true;
        slot.kind = 16;
        let relative = shift.round();
        slot.relative = relative as i8;
        slot.finetune = ((shift - relative) * 128.0).round().clamp(-128.0, 127.0) as i8;
    }
    slot.data = data;
    let n = slot.data.len();
    if let Some(l) = ins.looped {
        let start = scaled(l.start, loop_from_to.0, loop_from_to.1).min(n);
        let end = scaled(l.end, loop_from_to.0, loop_from_to.1).min(n);
        if end > start {
            slot.set_loop(amiga, start, end - start);
            if !amiga && slot.loops(false) {
                slot.kind = (slot.kind & !3) | if l.pingpong { 2 } else { 1 };
            }
        }
    }
    if amiga && !slot.loops(true) {
        slot.set_loop(true, 0, 0);
    }
    // An 8-bit instrument in a song of 16 bits: widened exactly (above), or restored.
    if !amiga && ins.bits == 8 && fit.restore {
        let bytes: Vec<i8> = slot.data.iter().map(|&v| (v >> 8) as i8).collect();
        let looped = slot.loops(false).then_some((slot.loop_start, slot.loop_len));
        let options = crate::sample_restore::Options { upsample: 1, ..crate::sample_restore::Options::default() };
        let r = crate::sample_restore::restore(&bytes, looped, &options);
        let pingpong = slot.kind & 3 == 2;
        apply_restored(&mut slot, r);
        if pingpong && slot.loops(false) {
            slot.kind = (slot.kind & !3) | 2;
        }
        report.push(crate::i18n::tr("The 8-bit sample is restored to 16 bits.").to_string());
    }
    Placed { slot, report }
}

/// An instrument made of a song's sample, with where it came from.
pub fn from_slot(slot: &Slot, amiga: bool, module: &str, number: usize) -> Instrument {
    let rate = base_rate(amiga).round() as u32;
    // The note its relative note and finetune say: what a PC sample made to sound right on every key has.
    let shift = f64::from(slot.relative) + f64::from(slot.finetune) / 128.0;
    let note = (!amiga && shift != 0.0).then_some(60.0 - shift);
    let looped = slot.loops(amiga).then(|| InsLoop { pingpong: !amiga && slot.kind & 3 == 2, start: slot.loop_start, end: (slot.loop_start + slot.loop_len).min(slot.data.len()) });
    let name = slot.name_text();
    let n = slot.data.len();
    Instrument {
        name: if name.is_empty() { crate::i18n::tf!("Sample {number}") } else { name.clone() },
        comment: String::new(),
        rate,
        bits: if slot.wide { 16 } else { 8 },
        data: slot.data.clone(),
        note,
        looped,
        source: Source {
            module: module.to_string(),
            slot: number,
            sample_name: name,
            start_frame: 0,
            end_frame: n,
            end_seconds: n as f64 / f64::from(rate),
            format: if amiga { "ProTracker module".into() } else { "FastTracker 2 module".into() },
            rate,
            bits: if slot.wide { 16 } else { 8 },
            channels: 1,
            added: Source::today(),
            ..Source::default()
        },
    }
}

#[cfg(test)]
#[path = "instrument_slots_tests.rs"]
mod tests;

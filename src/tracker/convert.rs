//! Making a song for one target from another's: up from the Amiga's four tracks to eight or the PC's, and back
//! down, with a list of what doesn't fit. And a Scream Tracker or Impulse Tracker module made into FastTracker 2's.

use super::doc::{Instr, KEY_OFF, Module, Pattern, Slot, Step, Target};
use super::{Fx, NOTE_CUT, NOTE_OFF, Song, Vol};
use crate::i18n::{tf, tr};
use crate::sample_restore::{self, Options};

/// What Convert does besides moving the notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Convert {
    /// Each 8-bit sample made 16-bit (going to the PC).
    pub restore: bool,
    pub options: Options,
    /// How far apart the Amiga's left and right tracks are put on the PC: 0 (the middle) to 100 (as hard as Paula).
    pub width: u8,
}

impl Default for Convert {
    fn default() -> Convert {
        // At the sample's own rate: a song converted sounds as it did (a faster rate would change how far ProTracker's
        // slides go in a tick). Restore 8-bit samples can still double or quadruple it.
        Convert { restore: true, options: Options { upsample: 1, ..Options::default() }, width: 50 }
    }
}

/// The new song, and what was done and what didn't fit, one line each.
pub struct Converted {
    pub module: Module,
    pub report: Vec<String>,
}

/// Paula's tracks go left, right, right, left.
fn amiga_left(channel: usize) -> bool {
    matches!(channel % 4, 0 | 3)
}

pub fn convert(from: &Module, to: Target, how: &Convert) -> Converted {
    let mut m = Module::new(to);
    let mut report = Vec::new();
    let channels = to.channels();
    let source = from.channels();
    if source > channels {
        report.push(tf!("{} tracks don't fit in {channels}: the last {} are left out.", source, source - channels));
    }
    m.title = from.title.clone();
    m.length = from.length.min(m.order.len());
    for (i, slot) in m.order.iter_mut().enumerate() {
        *slot = from.order.get(i).copied().unwrap_or(0);
    }
    let amiga_from = from.target.is_amiga();
    let amiga_to = to.is_amiga();
    m.speed = from.speed;
    m.tempo = from.tempo;
    // Patterns.
    let mut dropped_notes = 0;
    let mut dropped_effects = 0;
    let mut dropped_rows = 0;
    m.patterns.clear();
    for p in &from.patterns {
        let rows = if amiga_to { p.rows.min(64) } else { p.rows };
        dropped_rows += p.rows - rows;
        let mut out = Pattern::new(if amiga_to { 64 } else { rows }, channels);
        for r in 0..rows {
            for c in 0..source.min(channels) {
                let mut s = p.steps[r * source + c];
                match (amiga_from, amiga_to) {
                    (true, false) => {
                        if s.note > 0 {
                            s.note += 36;
                        }
                        s.period = 0;
                    }
                    (false, true) => {
                        if s.note == KEY_OFF {
                            dropped_notes += 1;
                            s.note = 0;
                        } else if s.note > 36 && s.note <= 72 {
                            s.note -= 36;
                        } else if s.note > 0 {
                            dropped_notes += 1;
                            s.note = 0;
                        }
                        s.period = 0;
                        // The volume column's "set volume" becomes the effect, if the effect's free.
                        if (0x10..=0x50).contains(&s.volume) {
                            if s.effect == 0 && s.param == 0 {
                                (s.effect, s.param) = (0xC, s.volume - 0x10);
                            } else {
                                dropped_effects += 1;
                            }
                        } else if s.volume != 0 {
                            dropped_effects += 1;
                        }
                        s.volume = 0;
                        if s.effect > 0xF || (s.effect == 0xE && s.param >> 4 == 0 && false) {
                            dropped_effects += 1;
                            (s.effect, s.param) = (0, 0);
                        }
                        if s.sample > 31 {
                            s.sample = 0;
                        }
                    }
                    _ => {}
                }
                out.steps[r * channels + c] = s;
            }
        }
        m.patterns.push(out);
    }
    if dropped_rows > 0 {
        report.push(tf!("{dropped_rows} rows past the 64 an Amiga pattern holds are cut."));
    }
    if dropped_notes > 0 {
        report.push(tf!("{dropped_notes} notes are left out: the Amiga has three octaves and no key off."));
    }
    if dropped_effects > 0 {
        report.push(tf!("{dropped_effects} effects or volume columns have no counterpart and are left out."));
    }
    if from.patterns.len() > 128 && amiga_to {
        m.patterns.truncate(128);
        report.push(tr("Only the first 128 patterns fit.").to_string());
    }
    // Panning, and the restart.
    if amiga_from && to == Target::Aaa {
        // Its tracks are on the sides that Paula's are.
        m.restart = if usize::from(from.restart) < m.length { from.restart } else { 0 };
        m.flags = 0;
        report.push(tr("Pitch slides keep the Amiga's periods; ProTracker's limits on them aren't kept.").to_string());
    } else if amiga_from && !amiga_to {
        let spread = f32::from(how.width.min(100)) / 100.0;
        if let Some(first) = m.patterns.get_mut(usize::from(m.order[0])) {
            for (c, step) in first.steps.iter_mut().enumerate().take(channels) {
                let side = if c < source { if amiga_left(c) { -1.0 } else { 1.0 } } else { 0.0 };
                let pan = (128.0 + side * 127.0 * spread).clamp(0.0, 255.0);
                step.volume = 0xC0 + (pan / 17.0).round() as u8;
            }
        }
        m.restart = if usize::from(from.restart) < m.length { from.restart } else { 0 };
        m.flags = 0;
        report.push(tf!("The left and right tracks are put {}% apart.", how.width));
        report.push(tr("Pitch slides keep the Amiga's periods; ProTracker's limits on them aren't kept.").to_string());
    } else if amiga_from && amiga_to {
        m.restart = from.restart;
    } else if !amiga_from && amiga_to {
        m.restart = 127;
    } else if !amiga_from && !amiga_to {
        m.restart = from.restart;
        m.flags = from.flags;
        m.tracker = from.tracker.clone();
        m.version = from.version;
    }
    // Samples.
    if amiga_to {
        let mut relative_ignored = false;
        for (i, instr) in from.instruments.iter().enumerate().take(31) {
            if instr.samples.len() > 1 {
                report.push(tf!("Instrument {} has {} samples: only the first is kept.", i + 1, instr.samples.len()));
            }
            if instr.header.len() >= 243 && (instr.header[233] & 1 != 0 || instr.header[234] & 1 != 0) {
                report.push(tf!("Instrument {}'s envelopes are left out.", i + 1));
            }
            let Some(s) = instr.samples.first() else {
                m.slots[i].name = instr.name();
                continue;
            };
            relative_ignored |= s.relative != 0;
            m.slots[i] = to_amiga_slot(s, instr, i + 1, &mut report);
        }
        for (i, s) in from.slots.iter().enumerate().take(31) {
            m.slots[i] = s.clone();
        }
        if from.instruments.len() > 31 {
            report.push(tr("Only the first 31 samples fit.").to_string());
        }
        if relative_ignored {
            report.push(tr("A sample's relative note is made into a shift of the notes that play it, as far as the three octaves allow.").to_string());
            shift_notes_by_relative(from, &mut m);
        }
        if source != channels {
            m.tag = Module::new(to).tag;
        }
    } else {
        m.instruments.clear();
        let mut restored = 0;
        if amiga_from {
            for s in &from.slots {
                m.instruments.push(to_pc_instr(s, how, &mut restored, &mut report, m.instruments.len() + 1));
            }
            while m.instruments.len() < 32 {
                m.instruments.push(Instr::empty());
            }
        } else {
            m.instruments = from.instruments.clone();
            if to != Target::Aaa && from.instruments.iter().any(|i| !i.program.is_empty()) {
                m.instruments.iter_mut().for_each(|i| i.program.clear());
                report.push(tr("Instruments' programs are only for the AAA Amiga: their samples play as they are.").to_string());
            }
        }
        if restored > 0 {
            report.push(tf!("{restored} 8-bit samples are restored to 16 bits."));
        }
        if to == Target::Aaa {
            m.instruments.iter_mut().flat_map(|i| &mut i.samples).for_each(|slot| slot.set_rate(slot.rate()));
            if !amiga_from {
                report.push(tr("A sound is on the left, on the right or on both: panning goes to the nearest.").to_string());
            }
        }
    }
    Converted { module: m, report }
}

/// An 8-bit sample for the PC: restored to 16 bits as asked.
fn to_pc_instr(s: &Slot, how: &Convert, restored: &mut usize, report: &mut Vec<String>, number: usize) -> Instr {
    let mut slot = Slot { pan: 128, kind: 0, finetune: (i32::from(s.finetune) * 16).clamp(-128, 127) as i8, relative: 0, extra: 0, reserved: 0, ..s.clone() };
    if s.data.is_empty() {
        let mut i = Instr::empty();
        i.set_name(&s.name_text());
        return i;
    }
    // The restorer takes and gives a loop as (start, length), as `sample_restore` says.
    let looped = s.loops(true).then_some((s.loop_start, s.loop_len));
    if how.restore {
        let bytes: Vec<i8> = s.data.iter().map(|&v| (v >> 8) as i8).collect();
        let r = sample_restore::restore(&bytes, looped, &how.options);
        if r.note_shift != 0 || r.gain_db != 0.0 {
            report.push(tf!("Sample {number}: shifted {} semitones, quieter by {:.1} dB.", r.note_shift, r.gain_db));
        }
        apply_restored(&mut slot, r);
        *restored += 1;
    } else {
        slot.wide = false;
        if let Some((start, len)) = looped {
            (slot.loop_start, slot.loop_len, slot.kind) = (start, len, 1);
        } else {
            (slot.loop_start, slot.loop_len) = (0, 0);
        }
    }
    Instr::with_sample(slot)
}

/// A sample made 16-bit: its new frames and loop, its relative note shifted and its volume lowered as asked.
pub fn apply_restored(slot: &mut Slot, r: sample_restore::Restored) {
    slot.wide = true;
    slot.data = r.data;
    slot.relative = (i32::from(slot.relative) + r.note_shift).clamp(-96, 95) as i8;
    if r.gain_db > 0.0 {
        slot.volume = (f32::from(slot.volume) * 10f32.powf(-r.gain_db / 20.0)).round().clamp(0.0, 64.0) as u8;
    }
    slot.kind = (slot.kind & !3) | 16;
    match r.looped {
        Some((start, len)) if len > 0 => {
            (slot.loop_start, slot.loop_len) = (start, len);
            slot.kind |= 1;
        }
        _ => (slot.loop_start, slot.loop_len) = (0, 0),
    }
}

/// 16-bit values as 8-bit ones (kept as the byte shifted up), dithered with a small triangular noise so quiet parts
/// don't turn to steps.
pub fn dither_to_8bit(data: &[i16]) -> Vec<i16> {
    let mut seed = 0x2545_F491u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as i32
    };
    data.iter()
        .map(|&v| {
            let n = (noise() + noise() - 255) / 2;
            let q = ((i32::from(v) + n).clamp(-32768, 32767) + 128) >> 8;
            (q.clamp(-128, 127) << 8) as i16
        })
        .collect()
}

/// A PC sample for an Amiga slot: 8-bit (dithered from 16), no longer than a MOD allows.
fn to_amiga_slot(s: &Slot, instr: &Instr, number: usize, report: &mut Vec<String>) -> Slot {
    let mut out = Slot::empty();
    out.name = instr.name();
    out.volume = s.volume.min(64);
    out.finetune = (i32::from(s.finetune) / 16).clamp(-8, 7) as i8;
    let mut data = s.data.clone();
    if s.wide {
        data = dither_to_8bit(&s.data);
        report.push(tf!("Sample {number} is made 8-bit, with dither."));
    }
    const MOST: usize = 131_070;
    if data.len() > MOST {
        data.truncate(MOST);
        report.push(tf!("Sample {number} is over the 128 KB a module allows and is cut."));
    }
    if data.len() % 2 == 1 {
        data.push(0);
    }
    out.data = data;
    if s.loops(false) {
        out.set_loop(true, s.loop_start, s.loop_len);
    } else {
        out.set_loop(true, 0, 0);
    }
    out
}

fn shift_notes_by_relative(from: &Module, m: &mut Module) {
    let channels = m.channels();
    let source = from.channels();
    for p in &mut m.patterns {
        for step in &mut p.steps {
            let Some(rel) = usize::from(step.sample).checked_sub(1).and_then(|i| from.instruments.get(i)).and_then(|i| i.samples.first()).map(|s| i32::from(s.relative)) else { continue };
            if step.note > 0 && step.note != KEY_OFF {
                let n = i32::from(step.note) + rel;
                if (1..=36).contains(&n) {
                    step.note = n as u8;
                }
            }
        }
    }
    let _ = (channels, source);
}

/// The notes and rest of a Scream Tracker or Impulse Tracker song, as a FastTracker 2 module.
pub fn from_song(song: &Song) -> Module {
    if song.format == super::Format::Med {
        let mut m = from_song(&Song { format: super::Format::Xm, ..super::load_med::plain(song) });
        m.flags = 0;
        return m;
    }
    let channels = song.channels.clamp(1, 32);
    let mut m = Module::new(Target::Pc(channels));
    m.set_title(&song.title);
    m.speed = song.speed.clamp(1, 31);
    m.tempo = song.tempo.clamp(32, 255);
    m.flags = u16::from(song.linear);
    m.tracker = {
        let mut t = b"Limoniter".to_vec();
        t.resize(20, 0);
        t
    };
    let orders: Vec<u8> = song.orders.iter().copied().take_while(|&p| p != 255).filter(|&p| p != 254).collect();
    m.order = vec![0; 256];
    for (i, &p) in orders.iter().take(256).enumerate() {
        m.order[i] = p;
    }
    m.length = orders.len().clamp(1, 256);
    m.patterns.clear();
    for p in &song.patterns {
        let mut out = Pattern::new(p.rows.clamp(1, 256), channels);
        for r in 0..out.rows {
            for c in 0..channels {
                let cell = song.cell(p, r, c);
                let (effect, param) = fx_to_xm(cell.fx);
                let note = match cell.note {
                    0 => 0,
                    NOTE_OFF | NOTE_CUT => KEY_OFF,
                    n if n > 96 => 0,
                    n => n,
                };
                let volume = match cell.vol {
                    Vol::Set(v) => 0x10 + v.min(64),
                    Vol::Pan(p) => 0xC0 + (p >> 4),
                    _ => 0,
                };
                out.steps[r * channels + c] = Step { note, sample: cell.instrument, volume, effect, param, period: 0 };
            }
        }
        m.patterns.push(out);
    }
    if m.patterns.is_empty() {
        m.patterns.push(Pattern::new(64, channels));
    }
    let count = if song.instruments.is_empty() { song.samples.len() } else { song.instruments.len() };
    m.instruments.clear();
    for i in 0..count.clamp(1, 128) {
        let sample_index = if song.instruments.is_empty() { Some(i) } else { song.instruments[i].keymap.iter().map(|k| k.1).find(|&s| s > 0).map(|s| usize::from(s) - 1) };
        let name = song.instruments.get(i).map(|x| x.name.clone());
        match sample_index.and_then(|s| song.samples.get(s)).filter(|s| !s.data.is_empty()) {
            Some(s) => {
                let semis = 12.0 * (f64::from(s.base_rate.max(1.0)) / 8363.0).log2() + f64::from(s.relative) + f64::from(s.finetune) / 128.0;
                let (rel, fine) = (semis.floor(), ((semis - semis.floor()) * 128.0).round());
                let mut slot = Slot { data: s.data.clone(), wide: true, volume: s.volume.min(64), relative: rel.clamp(-96.0, 95.0) as i8, finetune: fine.clamp(-128.0, 127.0) as i8, pan: s.pan.unwrap_or(128), kind: 16, ..Slot::empty() };
                slot.sustain = s.sustain.filter(|(a, b, _)| b > a).map(|(a, b, kind)| (a, b, kind == super::Loop::PingPong));
                slot.set_name(&name.unwrap_or_else(|| s.name.clone()));
                match s.loop_kind {
                    super::Loop::None => {}
                    kind => {
                        slot.kind |= if kind == super::Loop::PingPong { 2 } else { 1 };
                        (slot.loop_start, slot.loop_len) = (s.loop_start, s.loop_end.saturating_sub(s.loop_start));
                    }
                }
                m.instruments.push(Instr::with_sample(slot));
            }
            None => {
                let mut e = Instr::empty();
                e.set_name(&name.unwrap_or_default());
                m.instruments.push(e);
            }
        }
    }
    m
}

/// A PC effect from a played one (Scream Tracker's, Impulse Tracker's and FastTracker's share the Fx).
pub(crate) fn fx_to_xm(fx: Fx) -> (u8, u8) {
    let bcd = |n: u8| ((n / 10) << 4) | (n % 10);
    match fx {
        Fx::None => (0, 0),
        Fx::Arpeggio(p) => (0, p),
        Fx::PortaUp(p) | Fx::StPortaUp(p) => (1, p),
        Fx::PortaDown(p) | Fx::StPortaDown(p) => (2, p),
        Fx::TonePorta(p) => (3, p),
        Fx::Vibrato(p) | Fx::FineVibrato(p) => (4, p),
        Fx::TonePortaVolSlide(p) => (5, p),
        Fx::VibratoVolSlide(p) => (6, p),
        Fx::Tremolo(p) => (7, p),
        Fx::Pan(p) => (8, p),
        Fx::Offset(p) => (9, p),
        Fx::VolSlide(p) | Fx::StVolSlide(p) => (10, p),
        Fx::Jump(p) => (11, p),
        Fx::SetVolume(p) => (12, p),
        Fx::Break(p) => (13, bcd(p.min(99))),
        Fx::Speed(p) | Fx::Tempo(p) => (15, p),
        Fx::FinePortaUp(p) => (14, 0x10 | p.min(15)),
        Fx::FinePortaDown(p) => (14, 0x20 | p.min(15)),
        Fx::VibratoWave(p) => (14, 0x40 | p.min(15)),
        Fx::Finetune(p) => (14, 0x50 | p.min(15)),
        Fx::PatternLoop(p) => (14, 0x60 | p.min(15)),
        Fx::TremoloWave(p) => (14, 0x70 | p.min(15)),
        Fx::Mark(p) => (14, 0x80 | p.min(15)),
        Fx::Retrig(p) => (14, 0x90 | p.min(15)),
        Fx::Again(ticks) => (14, 0x90 | ticks.trailing_zeros().min(15) as u8),
        Fx::SetPitch => (3, 255),
        Fx::FineVolUp(p) => (14, 0xA0 | p.min(15)),
        Fx::FineVolDown(p) => (14, 0xB0 | p.min(15)),
        Fx::NoteCut(p) => (14, 0xC0 | p.min(15)),
        Fx::NoteDelay(p) => (14, 0xD0 | p.min(15)),
        Fx::PatternDelay(p) => (14, 0xE0 | p.min(15)),
        Fx::GlobalVolume(p) => (16, p.min(128) / 2),
        Fx::GlobalVolSlide(p) => (17, p),
        Fx::KeyOff(p) => (20, p),
        Fx::EnvelopePos(p) => (21, p),
        Fx::PanSlide(p) => (25, p),
        Fx::MultiRetrig(p) => (27, p),
        Fx::Tremor(p) => (29, p),
        _ => (0, 0),
    }
}


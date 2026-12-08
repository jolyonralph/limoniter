//! A chip song for the AY on a Z80 machine: the Spectrum 128 and the Next. The player is Limoniter's own Z80
//! (`asm/ayplay.asm`, Apache-2.0) and does what `replay.rs` does, frame for frame; this file turns a song into the
//! player's data, as `.asm` (labels and `db` lines the person can read and change) or as a compact binary, and builds
//! a Spectrum 128 program (a tape) that plays a song.
//!
//! # The song's data
//!
//! ```text
//! header   db units            AY chips the song uses: 1 (three tracks), 3 on the Next (nine tracks)
//!          db speed            frames to a row, 1 to 255
//!          dw order            the order list: one byte a position (a pattern's number)
//!          db order_length     1 to 128
//!          db restart          the position the song goes back to
//!          dw patterns         a word for each pattern: where it is
//!          dw instruments      a word for each instrument (number 1 first): where it is
//!          db instrument_count
//! pattern  db rows, then the cells row by row, 3 x units cells a row
//!          a cell is a control byte, then the fields it names in this order: bit 0 the note (1 to 96, 97 off),
//!          bit 1 the instrument, bit 2 the volume column, bit 3 the effect and then its parameter;
//!          bit 7 set: empty cells, this one and the control byte's low 7 bits more
//! instrument  db flags         bit 0 envelope on, bit 1 the envelope period is raw (not notes)
//!          db shape            register 13's
//!          dw value            the envelope's period (raw) or its offset in notes (kept to -400 to 400)
//!          dw table x 5        volume, arpeggio, pitch, mix, noise: where, or 0 for an empty table
//! table    db length, loop_start, loop_end (0: no loop), then the steps, one signed byte each
//! ```
//!
//! The player's workspace is `AY_WS_SIZE` bytes (424) that the program gives it; its tables (the divider table of the
//! chip's clock, 192 x 3 bytes; the volume products, 256; the vibrato's sine, 272) follow its code.
//!
//! # What the Z80 keeps the same, and the two limits the reference was brought to
//!
//! The registers the player leaves in the chip after each frame are the ones the replayer's writes leave, for songs
//! of any effects and tables (the tests run both and compare every register after every frame). Two numbers are held to
//! a range in both, so a 16-bit Z80 can follow exactly: a slide (1xx, 2xx) stops at 16384 fine units (a thousand
//! semitones, far past what the chip can sound), and an envelope's note offset is kept to 400 semitones.

use super::replay::divider;
use super::{ChipSong, Family, Machine, Pattern, Table, TableKind};
use crate::i18n::{tf, tr};
use std::fmt::Write;

pub const PLAYER: &str = include_str!("asm/ayplay.asm");

/// What the song is played on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The ZX Spectrum 128's one AY.
    Spectrum128,
    /// The ZX Spectrum Next's three (TurboSound).
    Next,
}

impl Target {
    pub fn machine(self) -> Machine {
        match self {
            Target::Spectrum128 => Machine::Spectrum128,
            Target::Next => Machine::Next,
        }
    }

}

/// The player's workspace, as the assembler's source says it.
#[cfg_attr(not(test), allow(dead_code))]
pub const WORKSPACE_SIZE: usize = 424;

/// A song made ready for the target: the tracks it has room for, the clock of the target's chip, tables and envelope
/// held to what the Z80 does, and what that left out. The song this returns is what the Z80 plays and what the
/// replayer is compared with. The second number is how many AY chips of the target the song uses.
pub fn retarget(song: &ChipSong, target: Target) -> Result<(ChipSong, usize, Vec<String>), String> {
    if song.machine.family() != Family::Ay {
        return Err(tr("Only a song for an AY chip (the Spectrum 128, CPC, MSX, Atari ST or Next) plays on the Spectrum 128's or the Next's AY.").to_string());
    }
    song.check()?;
    let mut notes = Vec::new();
    let from = song.tracks();
    let to = target.machine().tracks();
    let channels = from.min(to);
    if from > to {
        notes.push(tr("The song has nine tracks and the Spectrum 128 has one AY: its first three tracks play, the other six are left out.").to_string());
    }
    if song.hz != 50 {
        notes.push(tf!("The song is made for {} frames a second: the Spectrum plays it at 50.", song.hz));
    }
    let mut out = song.clone();
    out.machine = target.machine();
    out.speed = song.speed.max(1);
    out.hz = 50;
    out.restart = song.restart.min(song.order.len() - 1);
    out.patterns = song
        .patterns
        .iter()
        .map(|p| {
            let mut q = Pattern::new(p.rows, to);
            for row in 0..p.rows {
                for t in 0..channels {
                    q.cells[row * to + t] = p.cells[row * from + t];
                }
            }
            q
        })
        .collect();
    for i in &mut out.instruments {
        for kind in TableKind::ALL {
            let (lo, hi) = kind.range();
            let t = i.table_mut(kind);
            t.values.truncate(64);
            for v in &mut t.values {
                *v = (*v).clamp(lo, hi);
            }
        }
        if !i.envelope.raw {
            i.envelope.value = i.envelope.value.clamp(-super::replay::MAX_ENVELOPE_NOTES, super::replay::MAX_ENVELOPE_NOTES);
        }
        i.envelope.shape &= 15;
    }
    Ok((out, channels / 3, notes))
}

// ---------- Layout: pieces that are written as source or as bytes ----------

enum Piece {
    Label(String),
    Bytes(Vec<u8>),
    Word(String),
    Note(String),
}

/// Data with labels, to be written as assembler source or as bytes at an address.
#[derive(Default)]
pub struct Layout {
    pieces: Vec<Piece>,
}

impl Layout {
    fn label(&mut self, name: &str) {
        self.pieces.push(Piece::Label(name.to_string()));
    }
    fn bytes(&mut self, b: &[u8]) {
        if !b.is_empty() {
            self.pieces.push(Piece::Bytes(b.to_vec()));
        }
    }
    fn word(&mut self, label: &str) {
        self.pieces.push(Piece::Word(label.to_string()));
    }
    fn note(&mut self, text: &str) {
        self.pieces.push(Piece::Note(text.to_string()));
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn len(&self) -> usize {
        self.pieces
            .iter()
            .map(|p| match p {
                Piece::Bytes(b) => b.len(),
                Piece::Word(_) => 2,
                _ => 0,
            })
            .sum()
    }

    /// The source: labels, `db` lines and `dw`s.
    pub fn asm(&self) -> String {
        let mut out = String::new();
        for p in &self.pieces {
            match p {
                Piece::Label(l) => {
                    let _ = writeln!(out, "{l}:");
                }
                Piece::Note(t) => {
                    let _ = writeln!(out, "; {t}");
                }
                Piece::Word(l) => {
                    let _ = writeln!(out, "        dw      {l}");
                }
                Piece::Bytes(b) => {
                    for chunk in b.chunks(16) {
                        let list: Vec<String> = chunk.iter().map(|v| v.to_string()).collect();
                        let _ = writeln!(out, "        db      {}", list.join(","));
                    }
                }
            }
        }
        out
    }

    /// The bytes, as they are when the first is at `base`: the compact binary form, for a program that loads the
    /// song's data apart from its code.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn binary(&self, base: u16) -> Vec<u8> {
        let mut at = usize::from(base);
        let mut labels = std::collections::HashMap::new();
        for p in &self.pieces {
            match p {
                Piece::Label(l) => {
                    labels.insert(l.as_str(), at);
                }
                Piece::Bytes(b) => at += b.len(),
                Piece::Word(_) => at += 2,
                Piece::Note(_) => {}
            }
        }
        let mut out = Vec::new();
        for p in &self.pieces {
            match p {
                Piece::Bytes(b) => out.extend_from_slice(b),
                Piece::Word(l) => out.extend_from_slice(&(labels[l.as_str()] as u16).to_le_bytes()),
                _ => {}
            }
        }
        out
    }
}

fn table_bytes(t: &Table) -> Vec<u8> {
    let looping = t.looping();
    let mut b = vec![t.values.len() as u8, if looping { t.loop_start as u8 } else { 0 }, if looping { t.loop_end as u8 } else { 0 }];
    b.extend(t.values.iter().map(|&v| v as i8 as u8));
    b
}

/// One pattern's cells, `channels` to a row.
fn pattern_bytes(song: &ChipSong, pattern: usize, channels: usize) -> Vec<u8> {
    let p = &song.patterns[pattern];
    let mut b = vec![p.rows as u8];
    let mut empties = 0usize;
    let flush = |b: &mut Vec<u8>, empties: &mut usize| {
        while *empties > 0 {
            let n = (*empties).min(128);
            b.push(0x80 | (n - 1) as u8);
            *empties -= n;
        }
    };
    for row in 0..p.rows {
        for t in 0..channels {
            let c = song.cell(pattern, row, t);
            if c.is_empty() {
                empties += 1;
                continue;
            }
            flush(&mut b, &mut empties);
            let ctl = u8::from(c.note != 0) | u8::from(c.instrument != 0) << 1 | u8::from(c.volume != 0) << 2 | u8::from(c.effect != 0 || c.param != 0) << 3;
            b.push(ctl);
            if c.note != 0 {
                b.push(c.note);
            }
            if c.instrument != 0 {
                b.push(c.instrument);
            }
            if c.volume != 0 {
                b.push(c.volume);
            }
            if ctl & 8 != 0 {
                b.push(c.effect);
                b.push(c.param);
            }
        }
    }
    flush(&mut b, &mut empties);
    b
}

/// The song (already `retarget`ed) as data with labels that start with `name`. The song itself is at `name`.
pub fn layout(song: &ChipSong, units: usize, name: &str) -> Layout {
    let channels = units * 3;
    let mut l = Layout::default();
    l.label(name);
    l.note(&format!("{}: {} chips, speed {}, {} positions", if song.title.is_empty() { "a chip song" } else { &song.title }, units, song.speed, song.order.len()));
    l.bytes(&[units as u8, song.speed]);
    l.word(&format!("{name}_order"));
    l.bytes(&[song.order.len() as u8, song.restart as u8]);
    l.word(&format!("{name}_patterns"));
    l.word(&format!("{name}_instruments"));
    l.bytes(&[song.instruments.len() as u8]);
    l.label(&format!("{name}_order"));
    l.bytes(&song.order);
    l.label(&format!("{name}_patterns"));
    for i in 0..song.patterns.len() {
        l.word(&format!("{name}_p{i}"));
    }
    l.label(&format!("{name}_instruments"));
    for i in 0..song.instruments.len() {
        l.word(&format!("{name}_i{i}"));
    }
    let kinds = [TableKind::Volume, TableKind::Arpeggio, TableKind::Pitch, TableKind::Mix, TableKind::Noise];
    for (n, ins) in song.instruments.iter().enumerate() {
        l.label(&format!("{name}_i{n}"));
        l.note(&format!("instrument {}: {}", n + 1, ins.name));
        let e = ins.envelope;
        l.bytes(&[u8::from(e.on) | u8::from(e.raw) << 1, e.shape & 15]);
        l.bytes(&e.value.to_le_bytes());
        for kind in kinds {
            if ins.table(kind).values.is_empty() {
                l.bytes(&[0, 0]);
            } else {
                l.word(&format!("{name}_i{n}t{}", kind.index()));
            }
        }
    }
    for (n, ins) in song.instruments.iter().enumerate() {
        for kind in kinds {
            let t = ins.table(kind);
            if !t.values.is_empty() {
                l.label(&format!("{name}_i{n}t{}", kind.index()));
                l.bytes(&table_bytes(t));
            }
        }
    }
    for i in 0..song.patterns.len() {
        l.label(&format!("{name}_p{i}"));
        l.bytes(&pattern_bytes(song, i, channels));
    }
    l
}

// ---------- The player's tables ----------

/// 11 bits of fraction in each divider table entry.
const FRACTION: u32 = 11;

/// What the Z80's divider makes of table entry `value` for pitch `192 * octave + r`.
fn decode(value: u32, octave: u32) -> u16 {
    let w = value >> 8;
    let r = w >> (octave + 2);
    let d = (r + 1) >> 1;
    if d >= 4096 { 4095 } else { d.max(1) as u16 }
}

/// The divider table for a clock: 192 entries of three bytes, each chosen so that every octave's result is what
/// `replay::divider` gives (checked here for all of them: a clock that can't be made to agree is an error).
pub fn divider_table(machine: Machine) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(576);
    let c0 = f64::from(machine.clock()) / (16.0 * super::replay::hz(0));
    for r in 0..192u32 {
        let exact = c0 * 2f64.powf(-f64::from(r) / 192.0) * f64::from(1u32 << FRACTION);
        let mut chosen = None;
        'search: for delta in 0..64i64 {
            for sign in [1i64, -1] {
                let v = exact.round() as i64 + delta * sign;
                if !(0..1 << 24).contains(&v) {
                    continue;
                }
                if (0..13u32).all(|o| decode(v as u32, o) == divider(machine, 0, (192 * o + r) as i32)) {
                    chosen = Some(v as u32);
                    break 'search;
                }
            }
        }
        let v = chosen.ok_or_else(|| tf!("The divider table can't be made exactly for this chip's clock (entry {r})."))?;
        out.extend_from_slice(&v.to_le_bytes()[..3]);
    }
    Ok(out)
}

fn db_block(out: &mut String, bytes: &[u8], per_line: usize) {
    for chunk in bytes.chunks(per_line) {
        let list: Vec<String> = chunk.iter().map(|v| v.to_string()).collect();
        let _ = writeln!(out, "        db      {}", list.join(","));
    }
}

/// The player: its code and its tables for a target's clock, ending at `ay_end`. The program that includes it defines
/// `AY_WS` (the workspace, `WORKSPACE_SIZE` bytes, not part of what's assembled) first.
pub fn player_source(target: Target) -> Result<String, String> {
    #[cfg(test)]
    let mut out = std::env::var("AYPLAY_ASM").ok().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_else(|| PLAYER.to_string());
    #[cfg(not(test))]
    let mut out = String::from(PLAYER);
    out.push_str("\nay_amptab:                              ; (instrument volume * track volume * 2 + 15) / 30, indexed volume * 16 + track volume\n");
    let mut amp = Vec::new();
    for iv in 0..16u32 {
        for v in 0..16u32 {
            amp.push(((iv * v * 2 + 15) / 30).min(15) as u8);
        }
    }
    db_block(&mut out, &amp, 16);
    out.push_str("ay_vibtab:                              ; round(sin(i * 2 pi / 64) * depth) for i = 0 to 16, 17 bytes for each depth 0 to 15\n");
    let mut vib = Vec::new();
    for depth in 0..16 {
        for i in 0..17 {
            vib.push(((f64::from(i) * std::f64::consts::TAU / 64.0).sin() * f64::from(depth)).round() as i8 as u8);
        }
    }
    db_block(&mut out, &vib, 17);
    let _ = writeln!(out, "ay_divtab:                              ; round(c * 2^(-r / 192)) with 11 bits of fraction, for {}", target.machine().chip_name());
    db_block(&mut out, &divider_table(target.machine())?, 12);
    out.push_str("ay_end:\n");
    Ok(out)
}

// ---------- A program that plays a song ----------

/// The Spectrum 128 program: sets up the interrupt, starts the song and plays a frame at each interrupt. The song's
/// data follows the code; the player's workspace is after everything.
pub fn program_source(song: &ChipSong, target: Target) -> Result<(String, Vec<String>), String> {
    let (song, units, notes) = retarget(song, target)?;
    let mut s = String::new();
    s.push_str("; A chip song for the ZX Spectrum 128, from Limoniter's chip tracker. Load it and it plays on the AY.\n");
    s.push_str("; The player is Limoniter's own Z80 (Apache-2.0); the song's data is below it, and is yours to change.\n\n");
    s.push_str("        org     32768\n");
    s.push_str("AY_WS           equ     ay_end\n");
    s.push_str("IM2_TABLE       equ     $FE00\n");
    s.push_str("IM2_JUMP        equ     $FDFD\n\n");
    s.push_str("start:  ent\n        di\n        ld      sp,$FD00\n");
    s.push_str("        ld      hl,IM2_TABLE            ; the interrupt: a table of $FD, and a jump there that only waits\n        ld      de,IM2_TABLE+1\n        ld      bc,256\n        ld      (hl),$FD\n        ldir\n");
    s.push_str("        ld      a,$C3\n        ld      (IM2_JUMP),a\n        ld      hl,isr\n        ld      (IM2_JUMP+1),hl\n");
    s.push_str("        ld      a,IM2_TABLE >> 8\n        ld      i,a\n        im      2\n");
    s.push_str("        ld      hl,song\n        call    ay_init\n        ei\n");
    s.push_str("main:   halt\n        call    ay_frame\n        jr      main\n\n");
    s.push_str("isr:    ei\n        reti\n\n");
    s.push_str(&layout(&song, units, "song").asm());
    s.push('\n');
    s.push_str(&player_source(target)?);
    Ok((s, notes))
}

/// A tape that plays the song on a Spectrum 128, and the source it was made from.
pub fn tape(song: &ChipSong, stem: &str) -> Result<(Vec<u8>, String, Vec<String>), String> {
    let (source, notes) = program_source(song, Target::Spectrum128)?;
    let assembled = crate::assemblers::assemble_own(crate::assemblers::Cpu::Z80, std::path::Path::new("song.asm"), &source);
    if !assembled.assembly.ok() {
        let first = assembled.assembly.problems.first().map_or(String::new(), |p| format!("{} (line {})", p.message, p.line + 1));
        return Err(tf!("The player's source didn't assemble: {first}"));
    }
    let tape = crate::asm::output::spectrum_tape(&assembled.assembly, stem)?;
    Ok((tape, source, notes))
}

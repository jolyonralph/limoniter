//! Where a font's glyphs go on a machine, and what a string's codes are there. A font (`lfont`) keys glyphs by
//! character or by name; each machine's map is read from Limoniter's own character set tables (`charset`), both
//! ways: **compiling** puts each glyph at the code the machine uses for its character, named glyphs at free codes (the
//! Spectrum's UDGs, codes the font and the machine's set leave unused, or the codes a glyph pins), and says what went
//! where, what the machine has no place for, and what the font lacks; **importing** a machine's font (from a file or a
//! ROM) gives each glyph its character through the same map. `text_codes` turns a string into the machine's codes the
//! same way, for a game's room names and messages.
#![allow(dead_code)]

use crate::charset::{self, Kind};
use crate::lfont::{Font, Glyph, Key};
use std::collections::BTreeMap;

/// A run of codes that hold glyphs on a machine.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub name: &'static str,
    pub first: u8,
    pub count: u16,
}

impl Region {
    pub fn contains(&self, code: u8) -> bool {
        code >= self.first && u16::from(code) < u16::from(self.first) + self.count
    }
}

/// Which codes a string is turned into: those the screen's memory holds, or those printed to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMode {
    Screen,
    Print,
}

#[derive(Clone, Debug)]
pub struct Machine {
    pub id: &'static str,
    pub name: &'static str,
    /// The character set whose table says which character each code is, and which of its tables.
    pub set: &'static str,
    pub table: usize,
    /// The codes whose glyphs the machine's font holds (the first is the font; the others, such as the Spectrum's
    /// UDGs, are drawn by the program).
    pub regions: &'static [Region],
    /// Codes for named glyphs to take first.
    pub free: &'static [u8],
    /// The set and table that printing to the screen reads, where it isn't the screen's own (the C64's PETSCII).
    pub print: Option<(&'static str, usize)>,
    /// The font's cell on this machine.
    pub cell: (usize, usize),
}

const fn region(name: &'static str, first: u8, count: u16) -> Region {
    Region { name, first, count }
}

static MACHINES: &[Machine] = &[
    Machine { id: "spectrum", name: "ZX Spectrum", set: "zx-spectrum", table: 0, regions: &[region("Font", 32, 96), region("UDGs", 144, 21)], free: &[], print: None, cell: (8, 8) },
    Machine { id: "next", name: "ZX Spectrum Next", set: "zx-spectrum", table: 0, regions: &[region("Font", 32, 96), region("UDGs", 144, 21)], free: &[], print: None, cell: (8, 8) },
    Machine { id: "zx81", name: "Sinclair ZX81", set: "zx81", table: 0, regions: &[region("Font", 0, 64)], free: &[], print: None, cell: (8, 8) },
    Machine { id: "c64-upper", name: "Commodore 64, uppercase and graphics", set: "screen-c64", table: 0, regions: &[region("Screen codes", 0, 128)], free: &[], print: Some(("petscii-c64", 0)), cell: (8, 8) },
    Machine { id: "c64-lower", name: "Commodore 64, lowercase and uppercase", set: "screen-c64", table: 1, regions: &[region("Screen codes", 0, 128)], free: &[], print: Some(("petscii-c64", 1)), cell: (8, 8) },
    Machine { id: "vic20", name: "Commodore VIC-20", set: "screen-vic20", table: 0, regions: &[region("Screen codes", 0, 128)], free: &[], print: Some(("petscii-vic20", 0)), cell: (8, 8) },
    Machine { id: "atari8", name: "Atari 8-bit", set: "atascii-screen", table: 0, regions: &[region("Internal codes", 0, 128)], free: &[], print: Some(("atascii", 0)), cell: (8, 8) },
    Machine { id: "bbc", name: "BBC Micro", set: "bbc-micro", table: 0, regions: &[region("Font", 32, 96), region("User defined", 224, 32)], free: &[], print: None, cell: (8, 8) },
    Machine { id: "cpc", name: "Amstrad CPC", set: "amstrad-cpc", table: 0, regions: &[region("Font", 32, 96), region("User defined", 240, 16)], free: &[], print: None, cell: (8, 8) },
    Machine { id: "msx", name: "MSX", set: "msx", table: 0, regions: &[region("Font", 0, 256)], free: &[], print: None, cell: (8, 8) },
    Machine { id: "apple2", name: "Apple II", set: "apple2", table: 0, regions: &[region("Font", 0, 64)], free: &[], print: None, cell: (7, 8) },
    Machine { id: "pc", name: "PC (code page 437)", set: "cp437", table: 0, regions: &[region("Font", 0, 256)], free: &[], print: None, cell: (8, 16) },
];

pub fn machines() -> &'static [Machine] {
    MACHINES
}

pub fn machine(id: &str) -> Option<&'static Machine> {
    MACHINES.iter().find(|m| m.id == id)
}

impl Machine {
    pub fn set(&self) -> Option<&'static charset::Charset> {
        charset::by_id(self.set)
    }

    /// What character a code is here, if it's one.
    pub fn char_of(&self, code: u8) -> Option<char> {
        let entry = self.set()?.entry(self.table, code)?;
        (entry.kind == Kind::Printable).then_some(entry.unicode).flatten().filter(|c| !c.is_control())
    }

    /// The code that draws a character, if the machine has one (the first in its regions, where the set has
    /// the character twice, as in reverse video).
    pub fn code_of(&self, c: char) -> Option<u8> {
        self.codes().into_iter().find(|code| self.char_of(*code) == Some(c))
    }

    pub fn in_region(&self, code: u8) -> bool {
        self.regions.iter().any(|r| r.contains(code))
    }

    /// Every code that holds a glyph, in order.
    pub fn codes(&self) -> Vec<u8> {
        self.regions.iter().flat_map(|r| (0..r.count).map(move |i| r.first.wrapping_add(i as u8))).collect()
    }
}

/// What compiling a font for a machine did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Each glyph's code.
    pub placed: Vec<(Key, u8)>,
    /// Named glyphs (and others) that went to a code not their own: the code and why.
    pub free_used: Vec<(Key, u8)>,
    /// Glyphs the machine has no place for.
    pub no_place: Vec<Key>,
    /// Codes of the machine's font whose characters the font lacks: left blank, or taken from the machine's own font.
    pub lacking: Vec<(u8, char)>,
    /// Of those, the codes filled from the machine's own font.
    pub filled: Vec<u8>,
}

impl Report {
    /// The report in words, a line a finding.
    pub fn lines(&self, machine: &Machine) -> Vec<String> {
        use crate::i18n::{tf, tr};
        let mut out = vec![tf!("{n} glyphs placed on the {name}.", n = self.placed.len(), name = tr(machine.name))];
        for (key, code) in &self.free_used {
            out.push(tf!("{label} went to code {code}, which it takes as a free place.", label = key.label(), code = *code));
        }
        for key in &self.no_place {
            out.push(tf!("{label} has no place on the {name}.", label = key.label(), name = tr(machine.name)));
        }
        if !self.lacking.is_empty() {
            let list: String = self.lacking.iter().map(|(_, c)| *c).collect();
            out.push(tf!("The font lacks {n} of the machine's characters: {list}", n = self.lacking.len(), list = list));
        }
        if !self.filled.is_empty() {
            out.push(tf!("{n} of them were filled from the machine's own font.", n = self.filled.len()));
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct Compiled {
    pub machine: &'static Machine,
    /// Each code's glyph, by index in the font.
    pub slots: BTreeMap<u8, usize>,
    pub report: Report,
}

/// Places a font on a machine. `base` is the machine's own font (its first region's bytes), which fills the
/// characters the font lacks.
pub fn compile(font: &Font, machine: &'static Machine, base: Option<&[u8]>) -> Compiled {
    let mut slots: BTreeMap<u8, usize> = BTreeMap::new();
    let mut report = Report::default();
    // Pins first, then characters, so that a pin can't be taken by a character.
    for (i, g) in font.glyphs.iter().enumerate() {
        if let Some((_, code)) = g.pins.iter().find(|(m, _)| m == machine.id)
            && machine.in_region(*code)
            && !slots.contains_key(code)
        {
            slots.insert(*code, i);
            report.placed.push((g.key.clone(), *code));
        }
    }
    let mut waiting: Vec<usize> = Vec::new();
    for (i, g) in font.glyphs.iter().enumerate() {
        if slots.values().any(|v| *v == i) {
            continue;
        }
        match &g.key {
            Key::Char(c) => match machine.code_of(*c) {
                Some(code) if !slots.contains_key(&code) => {
                    slots.insert(code, i);
                    report.placed.push((g.key.clone(), code));
                }
                _ => report.no_place.push(g.key.clone()),
            },
            Key::Name(_) => waiting.push(i),
        }
    }
    // Free codes for the named glyphs: the machine's own free codes, then codes of no character the font could fill,
    // then, from the end of the font's region, codes whose character the font lacks.
    let all = machine.codes();
    let mut free: Vec<u8> = machine.free.iter().copied().chain(machine.regions.iter().skip(1).flat_map(|r| (0..r.count).map(move |i| r.first.wrapping_add(i as u8)))).collect();
    free.extend(all.iter().copied().filter(|c| machine.char_of(*c).is_none() && !machine.regions.iter().skip(1).any(|r| r.contains(*c))));
    free.extend(all.iter().rev().copied().filter(|c| machine.regions[0].contains(*c) && machine.char_of(*c).is_some_and(|ch| font.find_char(ch).is_none())));
    for i in waiting {
        match free.iter().copied().find(|c| !slots.contains_key(c)) {
            Some(code) => {
                slots.insert(code, i);
                report.placed.push((font.glyphs[i].key.clone(), code));
                report.free_used.push((font.glyphs[i].key.clone(), code));
            }
            None => report.no_place.push(font.glyphs[i].key.clone()),
        }
    }
    // What the machine has in its first region that the font lacks.
    for code in (0..machine.regions[0].count).map(|i| machine.regions[0].first.wrapping_add(i as u8)) {
        if slots.contains_key(&code) {
            continue;
        }
        if let Some(c) = machine.char_of(code)
            && !c.is_whitespace()
        {
            report.lacking.push((code, c));
            if base.is_some() {
                report.filled.push(code);
            }
        }
    }
    Compiled { machine, slots, report }
}

impl Compiled {
    /// The packed bytes of one region: each code's glyph, or the machine's own where `base` has it and the font doesn't,
    /// or blank.
    pub fn region_bytes(&self, font: &Font, region: usize, base: Option<&[u8]>) -> Vec<u8> {
        let r = self.machine.regions[region];
        let size = font.glyph_bytes();
        let mut out = Vec::with_capacity(size * usize::from(r.count));
        for i in 0..r.count {
            let code = r.first.wrapping_add(i as u8);
            match self.slots.get(&code) {
                Some(g) => out.extend(font.pack(&font.glyphs[*g])),
                None => match base.filter(|_| region == 0).and_then(|b| b.get(usize::from(i) * size..(usize::from(i) + 1) * size)) {
                    Some(own) => out.extend_from_slice(own),
                    None => out.extend(std::iter::repeat_n(0, size)),
                },
            }
        }
        out
    }

    /// The code a glyph came to.
    pub fn code_of(&self, key: &Key, font: &Font) -> Option<u8> {
        self.slots.iter().find(|(_, g)| &font.glyphs[**g].key == key).map(|(c, _)| *c)
    }
}

/// A string as the machine's codes, and the characters it has no code for. Capitals stand in for lowercase and the
/// reverse where only one is there (the C64's uppercase set).
pub fn text_codes(machine: &Machine, text: &str, mode: TextMode) -> (Vec<u8>, Vec<char>) {
    let (set, table) = match (mode, machine.print) {
        (TextMode::Print, Some((set, table))) => (charset::by_id(set), table),
        _ => (machine.set(), machine.table),
    };
    let mut codes = Vec::new();
    let mut missing = Vec::new();
    let Some(t) = set.and_then(|s| s.table(table)) else {
        return (codes, text.chars().collect());
    };
    for c in text.chars() {
        let found = [Some(c), c.to_uppercase().next().filter(|u| *u != c), c.to_lowercase().next().filter(|l| *l != c)].into_iter().flatten().find_map(|candidate| t.byte_of(candidate));
        match found {
            Some(code) => codes.push(code),
            None => missing.push(c),
        }
    }
    (codes, missing)
}

/// The glyph codes the screen needs to show a text (sorted, once each), so a game compiles only those it uses.
pub fn used_codes(machine: &Machine, text: &str) -> Vec<u8> {
    let (mut codes, _) = text_codes(machine, text, TextMode::Screen);
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// A font made from a machine's own bytes (a file or the part of a memory image): each code's character from the
/// machine's map; codes that are no character (UDG slots) are named glyphs that pin their code. `region` says which
/// run of the machine's codes the bytes are.
pub fn import(machine: &'static Machine, region: usize, bytes: &[u8], depth: u8) -> Font {
    let mut font = Font::blank(machine.name, machine.cell.0, machine.cell.1, depth);
    let r = machine.regions[region];
    let size = font.glyph_bytes();
    for i in 0..usize::from(r.count) {
        let code = r.first.wrapping_add(i as u8);
        let Some(chunk) = bytes.get(i * size..(i + 1) * size) else { break };
        let key = match machine.char_of(code) {
            Some(c) if font.find_char(c).is_none() => Key::Char(c),
            Some(_) => continue,
            None => {
                let set = machine.set();
                let is_control = set.and_then(|s| s.entry(machine.table, code)).is_some_and(|e| e.kind == Kind::Control);
                if is_control {
                    continue;
                }
                Key::Name(format!("{}-{code}", machine.id))
            }
        };
        let mut glyph = Glyph { key, pixels: font.unpack(chunk), pins: Vec::new() };
        if matches!(glyph.key, Key::Name(_)) {
            glyph.pins.push((machine.id.to_string(), code));
        }
        font.glyphs.push(glyph);
    }
    font
}

/// A place in a file or memory image that looks like a machine's font: where, and how sure (0 to 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub offset: usize,
    pub score: f32,
}

/// Looks through a file for the machine's first-region font at any offset: the space glyph blank, and the letters and
/// digits drawn, of a sensible weight, and different from each other. 1-bit 8-pixel-wide fonts only.
pub fn find_font(machine: &Machine, bytes: &[u8]) -> Vec<Candidate> {
    let rows = machine.cell.1;
    let size = rows;
    let region = machine.regions[0];
    let total = usize::from(region.count) * size;
    let Some(space) = (0..region.count).find(|i| machine.char_of(region.first.wrapping_add(*i as u8)) == Some(' ')) else {
        return Vec::new();
    };
    let probes: Vec<usize> = (0..region.count).filter(|i| machine.char_of(region.first.wrapping_add(*i as u8)).is_some_and(|c| c.is_ascii_alphanumeric())).map(usize::from).collect();
    if probes.is_empty() || bytes.len() < total {
        return Vec::new();
    }
    let mut found: Vec<Candidate> = Vec::new();
    for offset in 0..=bytes.len() - total {
        if bytes[offset + usize::from(space) * size..offset + (usize::from(space) + 1) * size].iter().any(|b| *b != 0) {
            continue;
        }
        let mut good = 0;
        let mut seen: Vec<&[u8]> = Vec::new();
        for p in &probes {
            let g = &bytes[offset + p * size..offset + (p + 1) * size];
            let weight: u32 = g.iter().map(|b| b.count_ones()).sum();
            if (6..=(size as u32 * 5)).contains(&weight) && !seen.contains(&g) {
                good += 1;
                seen.push(g);
            }
        }
        let score = good as f32 / probes.len() as f32;
        if score >= 0.9 {
            found.push(Candidate { offset, score });
        }
    }
    // Keep the best of any that overlap.
    found.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.offset.cmp(&b.offset)));
    let mut kept: Vec<Candidate> = Vec::new();
    for c in found {
        if kept.iter().all(|k| k.offset.abs_diff(c.offset) >= total) {
            kept.push(c);
        }
    }
    kept.sort_by_key(|c| c.offset);
    kept
}

/// The glyph of a character, drawn in text rows for tests and for a quick look.
pub fn rows_of(font: &Font, c: char) -> Vec<String> {
    let Some(g) = font.find_char(c) else { return Vec::new() };
    (0..font.height).map(|y| (0..font.width).map(|x| if g.pixels[y * font.width + x] != 0 { '#' } else { '.' }).collect()).collect()
}

#[cfg(test)]
#[path = "font_map_tests.rs"]
mod tests;

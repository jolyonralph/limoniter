//! Tape recordings read into tape images: a sound recording of a cassette (a WAV, or any sound Limoniter plays) turned
//! into the edges of its signal, and each machine's decoder finding the blocks on it by their own pilot tones or
//! carriers and reading them with the machine's own timings, following the tape's speed. Every block is checked
//! (a checksum, a CRC, a parity bit or a length) and said good or bad with where it is in the recording; a bad
//! block is kept, never dropped. The blocks are then written out as a tape image (`.tap`, `.tzx`, `.cdt`, `.uef`,
//! `.cas`, `.p`, `.o`, a Commodore `.tap`) or as the files on them.
//!
//! The decoders are written from the machines' documented tape formats: the Spectrum ROM's pulse timings, the TZX
//! format, the Commodore KERNAL's pulse-pair coding, the BBC's cassette filing system, the MSX tape format.

mod acorn;
mod commodore;
mod fsk;
mod images;
mod msx;
mod repair;
mod signal;
mod spectrum;
mod vz;
mod zx81;

#[cfg(test)]
mod tests;

pub use images::{files, image};
pub use repair::repair;
pub use signal::{EdgeFinder, Edges, Recording, better_channel, edges, load};

/// The machines whose tapes can be read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Machine {
    Spectrum,
    Cpc,
    Zx81,
    Zx80,
    Commodore,
    Bbc,
    Msx,
    Vz,
}

impl Machine {
    pub const ALL: [Machine; 8] = [Machine::Spectrum, Machine::Cpc, Machine::Zx81, Machine::Zx80, Machine::Commodore, Machine::Bbc, Machine::Msx, Machine::Vz];

    pub fn name(self) -> &'static str {
        match self {
            Machine::Spectrum => crate::i18n::tr("ZX Spectrum"),
            Machine::Cpc => crate::i18n::tr("Amstrad CPC"),
            Machine::Zx81 => crate::i18n::tr("ZX81"),
            Machine::Zx80 => crate::i18n::tr("ZX80"),
            Machine::Commodore => crate::i18n::tr("Commodore 64 or VIC-20"),
            Machine::Bbc => crate::i18n::tr("BBC Micro or Electron"),
            Machine::Msx => crate::i18n::tr("MSX"),
            Machine::Vz => crate::i18n::tr("VZ200 or VZ300"),
        }
    }
}

/// How a recording is turned into edges and read.
#[derive(Clone, Debug)]
pub struct Options {
    /// Which machine's tape it is; none to find out.
    pub machine: Option<Machine>,
    /// Whether the signal is upside down; none to try both.
    pub invert: Option<bool>,
    /// A share of the loudest recent sound that the signal has to pass to count (0.02 to 0.8).
    pub threshold: f32,
    /// Whether the signal is band-passed for tape first.
    pub filter: bool,
    /// The recording's times multiplied by this, for a deck that was far from the right speed.
    pub speed: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options { machine: None, invert: None, threshold: 0.3, filter: true, speed: 1.0 }
    }
}

/// What a block's kind says beyond its bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Meta {
    #[default]
    None,
    Spectrum,
    Kernal,
    Acorn,
    Msx {
        long_tone: bool,
    },
    Zx81,
    /// A VZ file, kept as a `.vz` file.
    Vz,
    /// A stretch of sound that wasn't a block, kept as it sounded.
    Unknown,
}

/// The measured pulse lengths of a Spectrum-like block, in seconds.
#[derive(Clone, Debug, Default)]
pub struct Timing {
    pub pilot: f64,
    pub sync1: f64,
    pub sync2: f64,
    pub zero: f64,
    pub one: f64,
    /// Pilot pulses heard.
    pub pilots: usize,
    /// Bits used in the last byte (8 if all).
    pub spare_bits: u8,
}

/// One block found on a tape.
#[derive(Clone, Debug, Default)]
pub struct Block {
    /// Where it is in the recording, in seconds.
    pub start: f64,
    pub end: f64,
    pub label: String,
    /// The block as its tape image holds it.
    pub bytes: Vec<u8>,
    pub good: bool,
    /// Why it's bad, or nothing.
    pub problem: String,
    /// Something to say about a good block.
    pub note: String,
    /// The tape's speed here, as a share of the machine's nominal (1.0 right).
    pub speed: f64,
    /// A block with nothing to check it by.
    pub unchecked: bool,
    pub timing: Timing,
    pub meta: Meta,
    /// The block's pulses as heard, kept for a bad block or one that wasn't understood.
    pub pulses: Vec<f64>,
    /// The other copy, of a Commodore block whose two copies both failed.
    pub alternate: Vec<u8>,
    /// How clearly each byte was read, 0 to 255 (a Spectrum block's), for joining two recordings of a tape.
    pub confidence: Vec<u8>,
    pub acorn: acorn::Info,
}

/// A tape read: the machine, its blocks and how it was found.
#[derive(Clone, Debug)]
pub struct Reading {
    pub machine: Machine,
    pub blocks: Vec<Block>,
    /// Whether the rising edges were used (for the decoders that count waves).
    pub rising: bool,
    pub seconds: f64,
    /// The other machines that found something, with how much.
    pub others: Vec<(Machine, usize)>,
    /// Whether the tape is the BBC's 300 baud.
    pub slow: bool,
}

impl Reading {
    #[cfg(test)]
    pub fn good(&self) -> usize {
        self.real().filter(|b| b.good).count()
    }

    pub fn bad(&self) -> usize {
        self.real().filter(|b| !b.good).count()
    }

    pub fn real(&self) -> impl Iterator<Item = &Block> {
        self.blocks.iter().filter(|b| b.meta != Meta::Unknown)
    }

    /// "ZX Spectrum, 7 blocks, 1 bad".
    pub fn summary(&self) -> String {
        let (total, bad) = (self.real().count(), self.bad());
        let name = self.machine.name();
        if total == 0 {
            crate::i18n::tf!("No {name} tape found.")
        } else if bad == 0 {
            crate::i18n::tf!("Looks like {name}: {total} blocks, all good.")
        } else {
            crate::i18n::tf!("Looks like {name}: {total} blocks, {bad} bad.")
        }
    }
}

fn score(blocks: &[Block]) -> usize {
    blocks.iter().filter(|b| b.meta != Meta::Unknown).map(|b| if b.good { if b.unchecked { 300 } else { 1000 + b.bytes.len().min(100_000) } } else { 10 }).sum()
}

/// A decoder's result for one machine family: its blocks, which edges it used, and whether at 300 baud.
struct Attempt {
    machine: Machine,
    blocks: Vec<Block>,
    rising: bool,
    slow: bool,
}

fn attempt(edges: &Edges, family: Machine, invert: Option<bool>) -> Attempt {
    let polarities: Vec<bool> = match invert {
        Some(inv) => vec![!inv],
        None => vec![true, false],
    };
    let mut best = Attempt { machine: family, blocks: Vec::new(), rising: polarities[0], slow: false };
    let mut best_score = 0;
    let mut consider = |machine: Machine, blocks: Vec<Block>, rising: bool, slow: bool, best: &mut Attempt| {
        let s = score(&blocks);
        if s > best_score || (best.blocks.is_empty() && !blocks.is_empty()) {
            best_score = s;
            *best = Attempt { machine, blocks, rising, slow };
        }
    };
    match family {
        Machine::Spectrum | Machine::Cpc => {
            let mut blocks = spectrum::decode(edges);
            if invert.is_none() {
                let flipped = spectrum::decode(&edges.inverted());
                if score(&flipped) > score(&blocks) {
                    blocks = flipped;
                }
            }
            let fast: Vec<&Block> = blocks.iter().filter(|b| b.unchecked).collect();
            let machine = if !fast.is_empty() && fast.len() == blocks.len() && fast.iter().all(|b| matches!(b.bytes.first(), Some(0x2C | 0x16))) { Machine::Cpc } else { Machine::Spectrum };
            let rising = polarities[0];
            consider(machine, blocks, rising, false, &mut best);
        }
        Machine::Zx81 | Machine::Zx80 => {
            for &rising in &polarities {
                let blocks = zx81::decode(edges, rising);
                let machine = if blocks.iter().any(|b| b.label.starts_with("ZX80")) && !blocks.iter().any(|b| b.label.starts_with("ZX81")) { Machine::Zx80 } else { Machine::Zx81 };
                consider(machine, blocks, rising, false, &mut best);
            }
        }
        Machine::Commodore => {
            for &rising in &polarities {
                consider(Machine::Commodore, commodore::decode(edges, rising), rising, false, &mut best);
            }
        }
        Machine::Bbc => {
            for &rising in &polarities {
                for slow in [false, true] {
                    consider(Machine::Bbc, acorn::decode(edges, rising, slow), rising, slow, &mut best);
                }
            }
        }
        Machine::Msx => {
            for &rising in &polarities {
                consider(Machine::Msx, msx::decode(edges, rising), rising, false, &mut best);
            }
        }
        // The VZ's half-cycles are measured between every change of level, so it's the same either way up.
        Machine::Vz => consider(Machine::Vz, vz::decode(edges), polarities[0], false, &mut best),
    }
    best
}

/// The tape on these edges: for the machine asked for, or whichever machine's decoder finds the most.
pub fn read(edges: &Edges, options: &Options) -> Reading {
    let seconds = edges.times.last().copied().unwrap_or(0.0);
    let families = [Machine::Spectrum, Machine::Zx81, Machine::Commodore, Machine::Bbc, Machine::Msx, Machine::Vz];
    let wanted: Vec<Machine> = match options.machine {
        Some(Machine::Cpc) => vec![Machine::Spectrum],
        Some(Machine::Zx80) => vec![Machine::Zx81],
        Some(m) => vec![m],
        None => families.to_vec(),
    };
    let mut attempts: Vec<Attempt> = wanted.into_iter().map(|f| attempt(edges, f, options.invert)).collect();
    attempts.sort_by_key(|a| std::cmp::Reverse(score(&a.blocks)));
    let others = attempts.iter().skip(1).filter(|a| !a.blocks.is_empty()).map(|a| (a.machine, a.blocks.len())).collect();
    let mut best = attempts.swap_remove(0);
    if let Some(m @ (Machine::Cpc | Machine::Zx80)) = options.machine {
        best.machine = m;
    }
    spectrum_gaps(edges, &mut best);
    let mut reading = Reading { machine: best.machine, blocks: best.blocks, rising: best.rising, seconds, others, slow: best.slow };
    reading.blocks.sort_by(|a, b| a.start.total_cmp(&b.start));
    reading
}

/// Stretches of pulses between a Spectrum tape's blocks that weren't a block, kept as they sounded.
fn spectrum_gaps(edges: &Edges, found: &mut Attempt) {
    if !matches!(found.machine, Machine::Spectrum | Machine::Cpc) || found.blocks.is_empty() {
        return;
    }
    let t = &edges.times;
    let mut covered: Vec<(f64, f64)> = found.blocks.iter().map(|b| (b.start, b.end)).collect();
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut extra = Vec::new();
    let mut run: Vec<f64> = Vec::new();
    let mut run_start = 0.0;
    let mut next = 0;
    let flush = |run: &mut Vec<f64>, start: f64, extra: &mut Vec<Block>, end: f64| {
        if run.len() >= 60 {
            extra.push(Block { start, end, label: crate::i18n::tf!("Unrecognised sound, {} pulses", run.len()), pulses: std::mem::take(run), meta: Meta::Unknown, unchecked: true, ..Block::default() });
        }
        run.clear();
    };
    for w in t.windows(2) {
        let (a, p) = (w[0], w[1] - w[0]);
        while next < covered.len() && covered[next].1 < a {
            next += 1;
        }
        if covered.get(next).is_some_and(|c| c.0 <= a + 1e-9 && a <= c.1) || !(0.00002..0.02).contains(&p) {
            flush(&mut run, run_start, &mut extra, a);
            continue;
        }
        if run.is_empty() {
            run_start = a;
        }
        run.push(p);
    }
    flush(&mut run, run_start, &mut extra, t.last().copied().unwrap_or(0.0));
    found.blocks.extend(extra);
}

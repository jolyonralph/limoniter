//! The VZ200's and VZ300's cassette: each bit a short cycle, then two more short cycles for a one or a long one
//! for a nought, the most significant first, a file after a leader of &80s and five &FE (see `vz200`, whose
//! decoder this uses, the same one that hears what the built-in VZ's CSAVE writes). A file read is kept as a
//! `.vz` file.

use super::signal::Edges;
use super::{Block, Meta};

pub fn decode(edges: &Edges) -> Vec<Block> {
    let times = &edges.times;
    if times.len() < 64 {
        return Vec::new();
    }
    // The half-cycles' lengths in microseconds: the decoder only compares them with each other.
    let lengths: Vec<u64> = times.windows(2).map(|w| ((w[1] - w[0]) * 1_000_000.0).round().max(0.0) as u64).collect();
    let bits = crate::vz200::bits_from_half_cycles(&lengths);
    let (first, last) = (times[0], times[times.len() - 1]);
    crate::vz200::files_from_tape(&bits)
        .into_iter()
        .filter_map(|file| {
            let (name, kind, start, bytes) = crate::msbasic_z80::read_vz(&file).ok()?;
            let what = if kind == crate::msbasic_z80::VZ_BASIC { crate::i18n::tr("BASIC program") } else { crate::i18n::tr("Machine code") };
            let label = crate::i18n::tf!("{what}: {name}, {} bytes at &{start:04X}", bytes.len());
            Some(Block { start: first, end: last, label, bytes: file, good: true, unchecked: true, speed: 1.0, meta: Meta::Vz, ..Block::default() })
        })
        .collect()
}

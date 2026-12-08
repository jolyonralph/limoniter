//! The ZX81's and ZX80's tape: no pilot and no checksum. Each bit is a burst of waves, four for a 0 and nine for a 1,
//! then a gap of 1.3 milliseconds; a file starts after some seconds of quiet. A ZX81 file begins with its name,
//! the last letter marked by its top bit, and then the program from &4009; a ZX80's is the program from &4000. What
//! can be checked is the system variable E_LINE, which says where the program ends and so how long the file is.

use super::signal::Edges;
use super::{Block, Meta};

/// A wave, in seconds (1050 T-states at 3.25 MHz).
const WAVE: f64 = 1050.0 / 3_250_000.0;

pub fn decode(edges: &Edges, rising: bool) -> Vec<Block> {
    let t = edges.of_direction(rising);
    if t.len() < 40 {
        return Vec::new();
    }
    let per: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    // The typical wave: the commonest short period.
    let mut shorts: Vec<f64> = per.iter().copied().filter(|p| (WAVE * 0.5..WAVE * 1.7).contains(p)).collect();
    if shorts.len() < 30 {
        return Vec::new();
    }
    shorts.sort_by(f64::total_cmp);
    let wave = shorts[shorts.len() / 2];
    let speed = wave / WAVE;
    // The waves in bursts, each closed by a long period (the gap after a bit).
    struct Group {
        first: usize,
        waves: usize,
        glitch: bool,
        gap: f64,
    }
    let mut groups: Vec<Group> = Vec::new();
    let (mut first, mut waves, mut glitch) = (0usize, 0usize, false);
    for (n, &p) in per.iter().enumerate() {
        if waves == 0 {
            first = n;
            glitch = false;
        }
        waves += 1;
        glitch |= p < wave * 0.5;
        if p > wave * 1.9 {
            groups.push(Group { first, waves, glitch, gap: p });
            waves = 0;
        }
    }
    let valid = |g: &Group| !g.glitch && (g.waves == 4 || g.waves == 9) && g.gap < 0.02;
    let mut blocks = Vec::new();
    let mut s = 0;
    while s + 24 <= groups.len() {
        // A file starts where three bytes' groups in a row are each a 0 or a 1, after something that wasn't.
        if (s > 0 && valid(&groups[s - 1])) || !groups[s..s + 24].iter().all(valid) {
            s += 1;
            continue;
        }
        let mut last = s + 23;
        let mut e = s + 24;
        let mut bad_run = 0;
        while e < groups.len() {
            if valid(&groups[e]) {
                bad_run = 0;
                last = e;
            } else {
                bad_run += 1;
                // Three odd groups in a row are the quiet or the hiss after the file; a long gap ends it.
                if bad_run >= 3 || groups[e].gap >= 0.02 {
                    if groups[e].gap >= 0.02 && bad_run < 3 && groups[e].waves > 0 && !groups[e].glitch && (groups[e].waves == 4 || groups[e].waves == 9) {
                        last = e;
                    }
                    break;
                }
            }
            e += 1;
        }
        let mut bits = Vec::new();
        let mut odd = 0;
        for g in &groups[s..=last] {
            if !valid(g) && !(g.gap >= 0.02 && !g.glitch && (g.waves == 4 || g.waves == 9)) {
                odd += 1;
            }
            bits.push(match g.waves {
                4 => false,
                9 => true,
                n => n > 6,
            });
        }
        let bytes: Vec<u8> = bits.as_chunks::<8>().0.iter().map(|c| c.iter().fold(0u8, |a, b| a << 1 | u8::from(*b))).collect();
        if bytes.len() >= 24 && odd * 8 < bits.len() {
            let start_edge = groups[s].first;
            let end_edge = (groups[last].first + groups[last].waves).min(t.len() - 1);
            let mut block = Block { start: t[start_edge], end: t[end_edge], speed, bytes, good: true, meta: Meta::Zx81, ..Block::default() };
            judge(&mut block, odd, bits.len() % 8);
            blocks.push(block);
            s = last + 1;
        } else {
            s += 1;
        }
    }
    blocks
}

/// A ZX81 file's name, the program after it, and whether the program is as long as E_LINE says.
pub fn split(bytes: &[u8]) -> (Option<String>, &[u8]) {
    if bytes.first() == Some(&0xFF) {
        return (None, bytes);
    }
    let end = bytes.iter().take(33).position(|b| b & 0x80 != 0);
    match end {
        Some(e) => {
            let set = crate::charset::known("zx81");
            let name: String = bytes[..=e].iter().map(|b| set.tables.first().and_then(|table| table.entries.get(usize::from(b & 0x7F)).and_then(|e| e.unicode)).unwrap_or('?')).collect();
            (Some(name), &bytes[e + 1..])
        }
        None => (None, bytes),
    }
}

fn judge(block: &mut Block, odd: usize, spare: usize) {
    let (name, program) = split(&block.bytes);
    let zx80 = name.is_none();
    // E_LINE is at &400A on the ZX80 and &4014 on the ZX81; the program is saved up to it.
    let (at, base) = if zx80 { (0x0A, 0x4000usize) } else { (0x0B, 0x4009usize) };
    let e_line = program.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])));
    let expected = e_line.map(|e| e.saturating_sub(base));
    let mut problems = Vec::new();
    if spare > 0 {
        problems.push(crate::i18n::tf!("{spare} bits are left over after the last whole byte."));
    }
    // The program may be saved with the first byte of the edit line after it, as the ROM does.
    let long_enough = expected.is_some_and(|n| program.len() == n || program.len() == n + 1);
    match expected {
        Some(_) if long_enough => {}
        Some(n) => problems.push(crate::i18n::tf!("The program should be {n} bytes long by its own E_LINE, and it is {}.", program.len())),
        None => problems.push(crate::i18n::tr("The file is too short to have its E_LINE.").to_string()),
    }
    if odd > 0 {
        // With the right length, a few unclear groups were read as the nearest of 0 and 1: said, not held against it.
        if long_enough {
            block.note = crate::i18n::tf!("{odd} groups of waves were unclear, and were read as the nearer of a 0 and a 1.");
        } else {
            problems.push(crate::i18n::tf!("{odd} groups of waves were neither a 0 nor a 1."));
        }
    }
    block.good = problems.is_empty();
    block.problem = problems.join(" ");
    block.label = match name {
        Some(n) => crate::i18n::tf!("ZX81 program {n}, {} bytes", program.len()),
        None => crate::i18n::tf!("ZX80 program, {} bytes", program.len()),
    };
}

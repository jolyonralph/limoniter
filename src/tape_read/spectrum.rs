//! The ZX Spectrum's tape (and the Amstrad CPC's, which is the same kind of thing at other speeds): a pilot tone of
//! equal pulses, two short sync pulses, and then bits as pairs of equal pulses, short for 0 and twice as long for 1.
//! The pilot gives the tape's speed, and each bit is told from its neighbours' lengths, so a deck that runs slow
//! or wanders is followed. A standard block is checked by its checksum, the XOR of all its bytes being zero.

use super::signal::Edges;
use super::{Block, Meta, Timing};

/// The ROM's pilot pulse, in seconds (2168 T-states at 3.5 MHz).
pub const PILOT: f64 = 2168.0 / 3_500_000.0;

const MIN_PILOT: usize = 96;

/// A run of near-equal pairs of pulses from `at` (each pair a pulse and the one after it, so that a wave whose halves
/// are of unequal lengths, as a real tape's often are, still counts): where it ends, and the pair's typical length.
fn pilot_run(q: &[f64], at: usize) -> (usize, f64) {
    let mut reference = q[at];
    let (mut j, mut last_good, mut misses) = (at, at, 0);
    while j < q.len() {
        if (q[j] - reference).abs() <= 0.15 * reference {
            reference += (q[j] - reference) * 0.02;
            last_good = j;
            misses = 0;
        } else {
            // A jittered edge spoils two pairs; a few odd pairs in a row don't end the pilot.
            misses += 1;
            if misses > 3 {
                break;
            }
        }
        j += 1;
    }
    let j = last_good + 1;
    let tail = &q[j.saturating_sub(64).max(at)..j];
    let mean = tail.iter().sum::<f64>() / tail.len().max(1) as f64;
    (j, mean)
}

/// The blocks of a Spectrum or CPC tape found in some edges, and the stretches between them that weren't blocks.
pub fn decode(edges: &Edges) -> Vec<Block> {
    let t = &edges.times;
    let p = edges.pulses();
    let q: Vec<f64> = p.windows(2).map(|w| w[0] + w[1]).collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;
    while i + MIN_PILOT + 8 < q.len() {
        // A pair of pulses of a believable length starts a pilot; anything else is skipped.
        if !(0.0002..0.0032).contains(&q[i]) {
            i += 1;
            continue;
        }
        let (j, pair) = pilot_run(&q, i);
        if j - i < MIN_PILOT || j + 5 >= p.len() {
            i = j.max(i + 1);
            continue;
        }
        // The pilot's pulses are p[i..=j]; the sync pulses are the two after.
        let m = pair / 2.0;
        let (s1, s2) = (p[j + 1], p[j + 2]);
        let (r1, r2) = (s1 / m, s2 / m);
        if r1 + r2 < 0.3 || r1 + r2 > 1.7 || r1 > 1.2 || r2 > 1.2 || r1 < 0.05 || r2 < 0.05 {
            i = j;
            continue;
        }
        let speed = m / PILOT;
        // A real tape's sync pulses come out longer than the ROM's (its edges are slow), so the syncs are judged loosely;
        // what settles it is that the block's flag is a Spectrum's (&00 for a header, &FF for data) or its checksum is right.
        let sync_ratio = (r1 + r2) / 2.0;
        let standard_timing = (0.7..1.4).contains(&speed) && (0.2..0.55).contains(&sync_ratio);
        // The bits: pairs of pulses, up to a pulse too long to be one.
        let start = j + 3;
        let mut k = start;
        let mut lengths: Vec<f64> = Vec::new();
        while k + 1 < p.len() {
            let (a, b) = (p[k], p[k + 1]);
            if a > 2.0 * m || b > 2.0 * m || a < 0.05 * m || b < 0.05 * m || a + b > 2.9 * m {
                break;
            }
            lengths.push((a + b) / 2.0);
            k += 2;
        }
        // A last pulse on its own, long, ends the block; the one left after an odd pulse is dropped.
        if lengths.is_empty() {
            i = j;
            continue;
        }
        // Each bit with how clearly it was a 0 or a 1 (how far its length was from the middle, as a share of it).
        let classify = |zero: f64, one: f64| -> Vec<(bool, f64)> {
            let (mut mid_zero, mut mid_one) = (zero, one);
            lengths
                .iter()
                .map(|&l| {
                    let middle = (mid_zero + mid_one) / 2.0;
                    let is_one = l > middle;
                    if is_one {
                        mid_one += (l - mid_one) * 0.06;
                    } else {
                        mid_zero += (l - mid_zero) * 0.06;
                    }
                    (is_one, ((l - middle).abs() / middle * 2.0).min(1.0))
                })
                .collect()
        };
        let to_bytes = |bits: &[(bool, f64)]| -> Vec<u8> { bits.as_chunks::<8>().0.iter().map(|c| c.iter().fold(0u8, |a, b| a << 1 | u8::from(b.0))).collect() };
        let nominal = bit_lengths(&lengths, m, true);
        let mut bits = classify(nominal.0, nominal.1);
        let mut bytes = to_bytes(&bits);
        let standard = standard_timing && bytes.len() >= 2 && (matches!(bytes[0], 0 | 0xFF) || bytes.iter().fold(0u8, |a, b| a ^ b) == 0);
        let (zero, one) = if standard {
            nominal
        } else {
            let found = bit_lengths(&lengths, m, false);
            bits = classify(found.0, found.1);
            bytes = to_bytes(&bits);
            found
        };
        let spare = bits.len() % 8;
        let confidence: Vec<u8> = bits.as_chunks::<8>().0.iter().map(|c| (c.iter().fold(1.0f64, |a, b| a.min(b.1)) * 255.0) as u8).collect();
        let end_edge = (k).min(t.len() - 1);
        let mut block = Block { start: t[i], end: t[end_edge], bytes: bytes.clone(), good: true, speed, timing: Timing { pilot: m, sync1: s1, sync2: s2, zero, one, pilots: j - i + 1, spare_bits: if spare == 0 { 8 } else { spare as u8 } }, meta: Meta::Spectrum, confidence, ..Block::default() };
        if standard {
            judge_standard(&mut block, spare);
        } else {
            block.label = crate::i18n::tf!("Fast block, {} bytes", bytes.len());
            if bytes.len() < 2 {
                i = j;
                continue;
            }
            if spare != 0 {
                block.problem = crate::i18n::tf!("{spare} bits are left over after the last whole byte.");
            }
            block.unchecked = true;
        }
        if block.bytes.len() < 2 && standard {
            i = j;
            continue;
        }
        if !block.good || block.unchecked {
            block.pulses = p[i..k.min(p.len())].to_vec();
        }
        blocks.push(block);
        i = k + 1;
    }
    blocks
}

/// The lengths of a 0 and a 1 bit in these pairs: from the pilot, if the block is a standard one; otherwise found
/// from the two groups the lengths fall in.
fn bit_lengths(lengths: &[f64], m: f64, standard: bool) -> (f64, f64) {
    let nominal = (855.0 / 2168.0 * m, 1710.0 / 2168.0 * m);
    if standard {
        return nominal;
    }
    let (min, max) = lengths.iter().fold((f64::MAX, 0.0f64), |(a, b), &l| (a.min(l), b.max(l)));
    if max < min * 1.4 {
        // One group only: a 1 if near the pilot, as the CPC's pilot is a run of 1 bits.
        let mean = (min + max) / 2.0;
        return if mean > 0.7 * m { (mean / 2.0, mean) } else { (mean, mean * 2.0) };
    }
    let (mut a, mut b) = (min, max);
    for _ in 0..8 {
        let mid = (a + b) / 2.0;
        let (mut sa, mut na, mut sb, mut nb) = (0.0, 0.0, 0.0, 0.0);
        for &l in lengths {
            if l > mid {
                sb += l;
                nb += 1.0;
            } else {
                sa += l;
                na += 1.0;
            }
        }
        if na > 0.0 {
            a = sa / na;
        }
        if nb > 0.0 {
            b = sb / nb;
        }
    }
    (a, b)
}

/// What a standard block is, and whether its checksum says it was read right.
fn judge_standard(block: &mut Block, spare: usize) {
    let bytes = &block.bytes;
    let sum = bytes.iter().fold(0u8, |a, b| a ^ b);
    block.good = sum == 0;
    block.label = if bytes.len() == 19 && bytes[0] == 0 {
        let kind = match bytes[1] {
            0 => crate::i18n::tr("Program"),
            1 => crate::i18n::tr("Number array"),
            2 => crate::i18n::tr("Character array"),
            3 => crate::i18n::tr("Bytes"),
            _ => crate::i18n::tr("Header"),
        };
        let name = String::from_utf8_lossy(&bytes[2..12]).trim_end().to_string();
        crate::i18n::tf!("{kind}: {name}")
    } else if bytes.first() == Some(&0xFF) {
        crate::i18n::tf!("Data, {} bytes", bytes.len().saturating_sub(2))
    } else {
        crate::i18n::tf!("Block, {} bytes (flag {})", bytes.len().saturating_sub(2), bytes.first().copied().unwrap_or(0))
    };
    if sum != 0 {
        block.problem = crate::i18n::tr("The checksum is wrong.").to_string();
        if spare != 0 {
            block.problem += &crate::i18n::tf!(" {spare} bits are left over after the last whole byte.");
        }
    } else if spare != 0 {
        // The checksum is right, so what came after the last byte was the noise at the end of the block.
        block.note = crate::i18n::tf!("{spare} stray bits after the block were left out.");
    }
}

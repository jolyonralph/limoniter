//! The Commodore KERNAL's tape format (C64, VIC-20 and the like): each bit is two waves, a short (2840 Hz) and a
//! medium (1953 Hz) or the other way about; each byte starts with a long (1488 Hz) and a medium wave and ends with a
//! check bit that makes the number of 1s odd. A block is a leader of short waves, a countdown (&89 down to &81 for
//! the first copy, &09 down to &01 for the second), the data, an XOR checksum and a long and short wave to end it,
//! and every block is on the tape twice, so one copy can make up for the other.

use super::signal::Edges;
use super::{Block, Meta};

/// The three waves, in seconds: short, medium, long.
pub const WAVES: [f64; 3] = [1.0 / 2840.0, 1.0 / 1953.0, 1.0 / 1488.0];

#[derive(PartialEq, Clone, Copy, Debug)]
enum Wave {
    Short,
    Medium,
    Long,
    Odd,
}

struct Copy {
    first: bool,
    start: f64,
    end: f64,
    data: Vec<u8>,
    sum_ok: bool,
    parity_errors: usize,
    complete: bool,
    speed: f64,
}

/// One copy of a block, read from the waves after its leader: its bytes, or why it isn't whole.
fn read_copy(per: &[f64], t: &[f64], mut k: usize, speed: &mut f64) -> (Option<Copy>, usize) {
    let begin = k;
    let classify = |p: f64, speed: f64| -> Wave {
        let r = p / (WAVES[0] * speed);
        if r < 1.23 {
            if r < 0.6 { Wave::Odd } else { Wave::Short }
        } else if r < 1.68 {
            Wave::Medium
        } else if r < 2.3 {
            Wave::Long
        } else {
            Wave::Odd
        }
    };
    let mut bytes: Vec<u8> = Vec::new();
    let mut parity_errors = 0;
    let mut complete = false;
    loop {
        // A byte's marker, or the end of the data's.
        if k + 1 >= per.len() {
            break;
        }
        let (a, b) = (classify(per[k], *speed), classify(per[k + 1], *speed));
        if a == Wave::Long && b == Wave::Short {
            k += 2;
            complete = true;
            break;
        }
        if !(a == Wave::Long && b == Wave::Medium) || bytes.len() > 70_000 {
            break;
        }
        if k + 19 >= per.len() {
            break;
        }
        let mut value = 0u8;
        let mut ones = 0;
        let mut ok = true;
        for bit in 0..9 {
            let (x, y) = (classify(per[k + 2 + 2 * bit], *speed), classify(per[k + 3 + 2 * bit], *speed));
            let one = match (x, y) {
                (Wave::Medium, Wave::Short) => true,
                (Wave::Short, Wave::Medium) => false,
                // A pair that's neither: take it by its longer wave, and count it wrong.
                _ => {
                    ok = false;
                    per[k + 2 + 2 * bit] > per[k + 3 + 2 * bit]
                }
            };
            if bit < 8 {
                value |= u8::from(one) << bit;
            }
            ones += usize::from(one);
            // A short wave is the clock to follow: the tape's speed, slowly.
            if x == Wave::Short {
                *speed += (per[k + 2 + 2 * bit] / WAVES[0] - *speed) * 0.01;
            }
        }
        if ones % 2 != 1 || !ok {
            parity_errors += 1;
        }
        bytes.push(value);
        k += 20;
    }
    if bytes.len() < 10 {
        return (None, k.max(begin + 1));
    }
    let first = bytes[0] & 0x80 != 0;
    let countdown_ok = bytes[..9].iter().enumerate().all(|(n, b)| *b == bytes[0].wrapping_sub(n as u8)) && (bytes[0] == 0x89 || bytes[0] == 0x09);
    if !countdown_ok {
        return (None, k.max(begin + 1));
    }
    let checksum = bytes.last().copied().unwrap_or(0);
    let data: Vec<u8> = bytes[9..bytes.len() - 1].to_vec();
    let sum_ok = data.iter().fold(0u8, |a, b| a ^ b) == checksum && complete;
    let end = t[k.min(t.len() - 1)];
    (Some(Copy { first, start: t[begin], end, data, sum_ok, parity_errors, complete, speed: *speed }), k)
}

/// The blocks of a KERNAL tape found in some edges: each block with both its copies compared.
pub fn decode(edges: &Edges, rising: bool) -> Vec<Block> {
    let t = edges.of_direction(rising);
    if t.len() < 100 {
        return Vec::new();
    }
    let per: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    let mut copies: Vec<Copy> = Vec::new();
    let mut i = 0;
    while i + 40 < per.len() {
        // A leader: a run of short waves at some speed.
        let mut reference = per[i];
        if !(WAVES[0] * 0.7..WAVES[0] * 1.45).contains(&reference) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < per.len() && (per[j] - reference).abs() <= 0.12 * reference {
            reference += (per[j] - reference) * 0.03;
            j += 1;
        }
        if j - i < 40 {
            i = j.max(i + 1);
            continue;
        }
        let leader_start = t[i];
        let mut speed = reference / WAVES[0];
        let (found, next) = read_copy(&per, &t, j, &mut speed);
        match found {
            Some(mut copy) => {
                copy.start = leader_start;
                copies.push(copy);
                i = next;
            }
            None => i = j.max(i + 1),
        }
    }
    // Pair each first copy with the second after it, if that comes before the next first copy.
    let mut blocks = Vec::new();
    let mut n = 0;
    while n < copies.len() {
        let a = &copies[n];
        let (first, second) = if a.first {
            (Some(a), copies.get(n + 1).filter(|b| !b.first && b.start - a.end < 3.0))
        } else {
            (None, Some(a))
        };
        n += if first.is_some() && second.is_some() { 2 } else { 1 };
        let good_of = |c: &Copy| c.sum_ok && c.parity_errors == 0;
        let chosen = match (first, second) {
            (Some(f), Some(s)) => {
                if good_of(f) || !good_of(s) { f } else { s }
            }
            (Some(c), None) | (None, Some(c)) => c,
            (None, None) => continue,
        };
        let good = [first, second].iter().flatten().any(|c| good_of(c));
        let mut problem = String::new();
        let mut note = String::new();
        match (first, second) {
            (Some(f), Some(s)) => {
                if good_of(f) && good_of(s) {
                    if f.data != s.data {
                        note = crate::i18n::tr("Both copies check, but they differ; the first was used.").to_string();
                    }
                } else if good_of(s) {
                    note = crate::i18n::tr("The first copy was bad; the second copy was used.").to_string();
                } else if good_of(f) {
                    note = crate::i18n::tr("The second copy was bad; the first copy was used.").to_string();
                } else {
                    problem = crate::i18n::tr("Both copies are bad.").to_string();
                }
            }
            _ if good => note = crate::i18n::tr("Only one copy of this block was heard.").to_string(),
            _ => {
                problem = if chosen.complete { crate::i18n::tr("The checksum is wrong, and there is no second copy.").to_string() } else { crate::i18n::tr("The block is cut short, and there is no second copy.").to_string() };
            }
        }
        let mut block = Block { start: chosen.start, end: second.map_or(chosen.end, |s| s.end), label: describe(&chosen.data), bytes: chosen.data.clone(), good, problem, note, speed: chosen.speed, meta: Meta::Kernal, ..Block::default() };
        if !good && first.is_some() {
            // Both copies' bytes are kept, for a block that's bad.
            block.alternate = second.map(|s| s.data.clone()).unwrap_or_default();
        }
        blocks.push(block);
    }
    blocks
}

/// What a block is: a header (a program's, or a data file's) or the data after one.
fn describe(data: &[u8]) -> String {
    if data.len() == 192 && matches!(data[0], 1 | 3 | 4 | 5) {
        let name: String = data[5..21].iter().map(|b| if (0x20..0x7F).contains(b) { *b as char } else { ' ' }).collect::<String>().trim_end().to_string();
        let kind = match data[0] {
            1 => crate::i18n::tr("BASIC program"),
            3 => crate::i18n::tr("Machine code"),
            4 => crate::i18n::tr("Data file"),
            _ => crate::i18n::tr("End of tape"),
        };
        crate::i18n::tf!("Header, {kind}: {name}")
    } else {
        crate::i18n::tf!("Data, {} bytes", data.len())
    }
}

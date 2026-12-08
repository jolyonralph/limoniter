//! Repairing a tape from another recording of it: a block that's bad in one is taken from the other if it read right
//! there (matched by its kind, name and length), and a block bad in both is joined byte by byte, taking each byte from
//! the recording that read it more clearly, as long as the checksum then says it's right.

use super::{Block, Meta, Reading};

/// What a repair did.
#[derive(Clone, Debug, Default)]
pub struct Repaired {
    /// Blocks taken whole from the other recording.
    pub replaced: usize,
    /// Blocks joined from both.
    pub joined: usize,
    /// Blocks still bad.
    pub still_bad: usize,
    pub notes: Vec<String>,
}

/// What makes two blocks the same one: a header's type and name, or a data block's flag and length.
fn key(b: &Block) -> Option<(usize, u8, Vec<u8>)> {
    if b.meta != Meta::Spectrum || b.bytes.len() < 2 {
        return None;
    }
    let name = if b.bytes.len() == 19 && b.bytes[0] == 0 { b.bytes[1..12].to_vec() } else { Vec::new() };
    Some((b.bytes.len(), b.bytes[0], name))
}

fn checks(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |a, b| a ^ b) == 0
}

/// Mends the bad blocks of `base` from `other`, which is a reading of the same tape.
pub fn repair(base: &mut Reading, other: &Reading) -> Repaired {
    let mut done = Repaired::default();
    // Blocks of the other recording by their key, in the order they come.
    let theirs: Vec<(usize, Option<(usize, u8, Vec<u8>)>)> = other.blocks.iter().enumerate().map(|(n, b)| (n, key(b))).collect();
    let mut seen: Vec<(usize, u8, Vec<u8>)> = Vec::new();
    let mut counts: Vec<usize> = Vec::new();
    for n in 0..base.blocks.len() {
        let Some(k) = key(&base.blocks[n]) else { continue };
        // How many blocks with this key came before it: the same one in the other recording is the same number along.
        let index = seen.iter().position(|s| *s == k).unwrap_or_else(|| {
            seen.push(k.clone());
            counts.push(0);
            seen.len() - 1
        });
        let occurrence = counts[index];
        counts[index] += 1;
        if base.blocks[n].good {
            continue;
        }
        let candidate = theirs.iter().filter(|(_, tk)| tk.as_ref() == Some(&k)).nth(occurrence).map(|(m, _)| *m);
        let Some(m) = candidate else {
            done.still_bad += 1;
            continue;
        };
        let source = &other.blocks[m];
        let at = source.start;
        let block = &mut base.blocks[n];
        if source.good {
            block.bytes = source.bytes.clone();
            block.good = true;
            block.problem.clear();
            block.pulses.clear();
            block.note = crate::i18n::tf!("Taken from the other recording, where it is at {at:.1} s.");
            done.replaced += 1;
            continue;
        }
        // Both bad: byte by byte.
        let (a, b) = (&block.bytes, &source.bytes);
        if a.len() != b.len() || block.confidence.len() != a.len() || source.confidence.len() != b.len() {
            done.still_bad += 1;
            continue;
        }
        let differ: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
        let mut joined: Vec<u8> = (0..a.len()).map(|i| if source.confidence[i] > block.confidence[i] { b[i] } else { a[i] }).collect();
        let mut found = checks(&joined);
        if !found {
            // The least sure of the bytes that differ, each tried either way.
            let mut weakest = differ.clone();
            weakest.sort_by_key(|&i| block.confidence[i].max(source.confidence[i]));
            weakest.truncate(16);
            for mask in 0u32..(1 << weakest.len()) {
                let mut trial = joined.clone();
                for (bit, &i) in weakest.iter().enumerate() {
                    trial[i] = if mask >> bit & 1 == 1 { b[i] } else { a[i] };
                }
                if checks(&trial) {
                    joined = trial;
                    found = true;
                    break;
                }
            }
        }
        if found {
            block.bytes = joined;
            block.good = true;
            block.problem.clear();
            block.pulses.clear();
            block.note = crate::i18n::tf!("Joined byte by byte from both recordings ({} bytes differed).", differ.len());
            done.joined += 1;
        } else {
            done.still_bad += 1;
        }
    }
    if done.replaced + done.joined > 0 {
        done.notes.push(crate::i18n::tf!("{} blocks taken from the other recording, {} joined from both, {} still bad.", done.replaced, done.joined, done.still_bad));
    } else if done.still_bad > 0 {
        done.notes.push(crate::i18n::tf!("Nothing could be mended: {} blocks are bad in both.", done.still_bad));
    } else {
        done.notes.push(crate::i18n::tr("There was nothing to mend.").to_string());
    }
    done
}

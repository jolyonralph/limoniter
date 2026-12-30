//! Kickstarts in the shapes MAME's ROM sets keep them: inside a zip, and, for the A1200, A3000 and A4000, as two
//! chips (each half the ROM, one holding the high 16 bits of every 32-bit word and the other the low). Whatever is
//! found is opened by amiga_run.rs as any Kickstart is, so a ROM is only taken if its header and, for chips joined
//! here, its checksum are right.

use crate::amiga_run::{OpenedRom, SIZE_256, SIZE_512, open_rom};
use std::path::Path;
use std::sync::Arc;

/// The endings MAME gives the two chips of a ROM, as (one, the other). Either may hold the high half: the
/// names say which chip it is on the board, not which half it is, and sets differ.
const PAIRS: [(&str, &str); 6] = [("u6a", "u6b"), ("u175", "u176"), ("u180", "u181"), ("_hi", "_lo"), (".hi", ".lo"), ("-hi", "-lo")];

/// Whether some bytes are a zip archive, by their start.
pub fn is_zip(start: &[u8]) -> bool {
    start.starts_with(b"PK\x03\x04") || start.starts_with(b"PK\x05\x06")
}

/// Whether a file is a zip: by its name's ending, or by what it starts with.
pub fn file_is_zip(path: &Path) -> bool {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return true;
    }
    use std::io::Read;
    let mut start = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_ok() && is_zip(&start)
}

/// Every Kickstart in a zip, each with where it came from: the member's name, or the two chips' names joined
/// with " + ". Nothing is returned for a zip with none, or for one that can't be read.
pub fn from_zip(bytes: Vec<u8>, keys: &[Vec<u8>]) -> Vec<(String, OpenedRom)> {
    use crate::media::Volume;
    let Ok(zip) = crate::media::zip::Zip::open(Arc::new(bytes)) else { return Vec::new() };
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut folders: Vec<Option<crate::media::Entry>> = vec![None];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = zip.list(folder.as_ref()) else { continue };
        for entry in entries {
            if entry.is_dir {
                folders.push(Some(entry));
            } else if entry.size > 0 && entry.size <= (2 * SIZE_512) as u64 + 64 {
                // Named with its folders, so chips are paired only within one folder.
                let name = folder.as_ref().map_or_else(|| entry.name.clone(), |f| format!("{}/{}", f.open_name, entry.name));
                if let Ok(data) = zip.read(&entry) {
                    files.push((name, data));
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    in_files(&files, keys)
}

/// The Kickstarts in some named files' contents: those that are whole, and those made of two chips. Each once.
pub fn in_files(files: &[(String, Vec<u8>)], keys: &[Vec<u8>]) -> Vec<(String, OpenedRom)> {
    let mut found: Vec<(String, OpenedRom)> = Vec::new();
    let mut add = |label: String, rom: OpenedRom| {
        if !found.iter().any(|(_, f)| f.bytes == rom.bytes) {
            found.push((label, rom));
        }
    };
    for (name, bytes) in files {
        if let Ok(rom) = open_rom(bytes, keys) {
            add(shown(name), rom);
        }
    }
    for (_, label, rom) in pairs_in(files) {
        add(label, rom);
    }
    found
}

/// The Kickstarts the files hold as two chips: the first chip's whole name, what to call the pair, and the ROM.
/// Where a set holds several chips of a kind, each is tried with each of the other kind in its folder.
pub fn pairs_in(files: &[(String, Vec<u8>)]) -> Vec<(String, String, OpenedRom)> {
    let mut found = Vec::new();
    for (one, other) in PAIRS {
        for (first, a) in files.iter().filter(|(n, _)| chip_of(n, one)) {
            for (second, b) in files.iter().filter(|(n, _)| chip_of(n, other)) {
                if parent(first) == parent(second)
                    && let Some(rom) = join(a, b)
                {
                    found.push((first.clone(), format!("{} + {}", shown(first), shown(second)), rom));
                }
            }
        }
    }
    found
}

/// Whether a file's name is one of a pair of chips'.
pub fn is_chip_name(name: &str) -> bool {
    PAIRS.iter().any(|(one, other)| chip_of(name, one) || chip_of(name, other))
}

/// A member's name without its folders.
fn shown(name: &str) -> String {
    name.rsplit(['/', '\\']).next().unwrap_or(name).to_string()
}

fn parent(name: &str) -> &str {
    name.rfind(['/', '\\']).map_or("", |at| &name[..at])
}

/// Whether a name is that chip's: it ends so, or does before its last ending (`u6a.bin`).
fn chip_of(name: &str, chip: &str) -> bool {
    let lower = shown(name).to_lowercase();
    lower.ends_with(chip) || lower.rsplit_once('.').is_some_and(|(stem, _)| stem.ends_with(chip))
}

/// Two chips joined a 16-bit word at a time into a Kickstart, trying each chip first and each byte order, and
/// keeping the one that has a Kickstart's header and checksum. A chip twice the size with the same in both its halves is
/// taken as one of them.
pub fn join(a: &[u8], b: &[u8]) -> Option<OpenedRom> {
    let once = |chip: &'_ [u8]| if chip.len() == SIZE_512 && chip[..SIZE_256] == chip[SIZE_256..] { SIZE_256 } else { chip.len() };
    let (a, b) = (&a[..once(a)], &b[..once(b)]);
    if a.len() != b.len() || !a.len().is_multiple_of(2) || ![SIZE_256 / 2, SIZE_256].contains(&a.len()) {
        return None;
    }
    for (high, low) in [(a, b), (b, a)] {
        let mut joined: Vec<u8> = high.chunks(2).zip(low.chunks(2)).flat_map(|(h, l)| [h[0], h[1], l[0], l[1]]).collect();
        for swapped in [false, true] {
            if swapped {
                joined.as_chunks_mut::<2>().0.iter_mut().for_each(|word| word.swap(0, 1));
            }
            if let Ok(rom) = open_rom(&joined, &[])
                && checksum_good(&rom.bytes)
            {
                return Some(rom);
            }
        }
    }
    None
}

/// A Kickstart's checksum: every 32-bit word added, a carry going round to the bottom, comes to all ones. A ROM
/// cut back from a double is checked as it is now.
fn checksum_good(rom: &[u8]) -> bool {
    let words = |bytes: &[u8]| bytes.as_chunks::<4>().0.iter().fold(0u32, |sum, w| {
        let (next, carry) = sum.overflowing_add(u32::from_be_bytes(*w));
        next.wrapping_add(u32::from(carry))
    });
    words(rom) == u32::MAX
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up ROM with its checksum right, as real ones have.
    pub fn made_up(size: usize, version: u16, revision: u16) -> Vec<u8> {
        let mut rom = vec![0xA5u8; size];
        rom[..4].copy_from_slice(&[0x11, if size == SIZE_256 { 0x11 } else { 0x14 }, 0x4E, 0xF9]);
        rom[12..14].copy_from_slice(&version.to_be_bytes());
        rom[14..16].copy_from_slice(&revision.to_be_bytes());
        let at = size - 0x18;
        rom[at..at + 4].fill(0);
        let sum = rom.as_chunks::<4>().0.iter().fold(0u32, |sum, w| {
            let (next, carry) = sum.overflowing_add(u32::from_be_bytes(*w));
            next.wrapping_add(u32::from(carry))
        });
        rom[at..at + 4].copy_from_slice(&(!sum).to_be_bytes());
        rom
    }

    /// Splits a ROM into its two chips, the high words first, each chip's bytes swapped if asked.
    pub fn chips(rom: &[u8], swapped: bool) -> (Vec<u8>, Vec<u8>) {
        let (mut high, mut low) = (Vec::new(), Vec::new());
        for long in rom.as_chunks::<4>().0 {
            let (h, l) = if swapped { ([long[1], long[0]], [long[3], long[2]]) } else { ([long[0], long[1]], [long[2], long[3]]) };
            high.extend(h);
            low.extend(l);
        }
        (high, low)
    }

    #[test]
    fn made_up_roms_have_the_right_checksum() {
        assert!(checksum_good(&made_up(SIZE_512, 40, 68)));
        let mut bad = made_up(SIZE_512, 40, 68);
        bad[100] ^= 1;
        assert!(!checksum_good(&bad));
    }

    #[test]
    fn two_chips_join_in_either_order_and_byte_order() {
        let rom = made_up(SIZE_512, 40, 68);
        for swapped in [false, true] {
            let (high, low) = chips(&rom, swapped);
            for (a, b) in [(&high, &low), (&low, &high)] {
                let joined = join(a, b).expect("joined");
                assert_eq!(joined.bytes, rom);
                assert_eq!((joined.version, joined.revision), (40, 68));
            }
        }
        // Halves that aren't of one ROM aren't joined.
        let (high, low) = chips(&rom, false);
        let mut damaged = low.clone();
        damaged[500] ^= 1;
        assert!(join(&high, &damaged).is_none());
        assert!(join(&high, &high[..1000]).is_none());
    }

    #[test]
    fn chips_are_paired_by_their_names_and_folders() {
        let (a1200, a4000) = (made_up(SIZE_512, 40, 68), made_up(SIZE_512, 39, 106));
        let (hi, lo) = chips(&a1200, true);
        let (hi4, lo4) = chips(&a4000, false);
        let files = vec![
            ("391773-01.u6a".to_string(), hi.clone()),
            ("391774-01.U6B".to_string(), lo.clone()),
            ("set/a4000_hi".to_string(), hi4.clone()),
            ("set/a4000_lo.bin".to_string(), lo4.clone()),
            // The wrong pair's halves, and a chip with nobody to pair with.
            ("other/x.u175".to_string(), hi4.clone()),
            ("notes.txt".to_string(), b"hello".to_vec()),
        ];
        let found = in_files(&files, &[]);
        let labels: Vec<&str> = found.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["391773-01.u6a + 391774-01.U6B", "a4000_hi + a4000_lo.bin"]);
        assert_eq!(found[0].1.bytes, a1200);
        assert_eq!(found[1].1.bytes, a4000);
        // Where a set holds several, each u6a is tried with each u6b, and only the true pairs are kept.
        let (hi2, lo2) = chips(&made_up(SIZE_512, 37, 175), false);
        let several = vec![("a.u6a".to_string(), hi.clone()), ("b.u6a".to_string(), hi2), ("a.u6b".to_string(), lo), ("b.u6b".to_string(), lo2)];
        assert_eq!(in_files(&several, &[]).len(), 2);
    }

    #[test]
    fn chips_twice_the_size_are_joined() {
        let rom = made_up(SIZE_512, 46, 143);
        let (hi, lo) = chips(&rom, true);
        let files = [("kick-hi.bin".to_string(), hi.repeat(2)), ("kick-lo.bin".to_string(), lo.repeat(2))];
        assert_eq!(pairs_in(&files)[0].2.bytes, rom);
    }
}

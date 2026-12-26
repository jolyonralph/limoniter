//! HP 150 disks whose first sector is damaged. The HP 150's 3.5-inch disks (70 tracks of sixteen 256-byte sectors on one
//! side) are FAT12 with their layout in the first sector, which is the same on every disk it formats: with it lost or
//! overwritten the disk can't be read, though everything else is whole. Here such a disk is known by the rest of it, its
//! two file tables and its directory agreeing in every particular, and the sector is made again.

use super::fat::looks_like_fat;
use std::path::{Path, PathBuf};

const SECTOR: usize = 256;
/// The image's size: all 70 tracks, though the file system has only the first 66.
pub const LENGTH: u64 = 286_720;
/// The first sector's use: the layout, then nothing. Two of these sectors come before the first file table.
const RESERVED: usize = 2;
const FAT_SECTORS: usize = 3;
const ROOT_ENTRIES: usize = 128;
const TOTAL_SECTORS: usize = 1056;
const PER_CLUSTER: usize = 4;
const ROOT: usize = (RESERVED + 2 * FAT_SECTORS) * SECTOR;
const DATA: usize = ROOT + ROOT_ENTRIES * 32;
const CLUSTERS: usize = (TOTAL_SECTORS - DATA / SECTOR) / PER_CLUSTER;

/// The first sector as the HP 150 writes it: a jump, its name, the disk's layout as DOS 2 has it, and HP's own few
/// words after that, as every disk seen has them.
fn first_sector() -> [u8; SECTOR] {
    let mut s = [0xFF; SECTOR];
    s[..54].fill(0);
    s[..11].copy_from_slice(b"\xEB\x1C\x90HP150   ");
    let mut word = |at: usize, n: usize| s[at..at + 2].copy_from_slice(&(n as u16).to_le_bytes());
    word(11, SECTOR);
    word(14, RESERVED);
    word(17, ROOT_ENTRIES);
    word(19, TOTAL_SECTORS);
    word(22, FAT_SECTORS);
    word(24, 16);
    word(26, 2);
    word(30, 0x90);
    word(32, 0x18);
    word(36, 0x0680);
    word(38, 0xFFFF);
    word(42, 0x0680);
    word(44, 0xFFFF);
    word(46, 0xFFFF);
    s[13] = PER_CLUSTER as u8;
    s[16] = 2;
    s[21] = 0xFA;
    s[46..].fill(0xFF);
    s
}

/// The chain of a file from a cluster: how many clusters, if it ends as it should.
fn chain(fat: &[u8], first: usize) -> Option<usize> {
    let mut at = first;
    for n in 1..=CLUSTERS {
        if !(2..CLUSTERS + 2).contains(&at) {
            return None;
        }
        let pair = usize::from(u16::from_le_bytes([fat[at * 3 / 2], fat[at * 3 / 2 + 1]]));
        at = if at.is_multiple_of(2) { pair & 0xFFF } else { pair >> 4 };
        if at >= 0xFF8 {
            return Some(n);
        }
    }
    None
}

/// The files on a disk whose first sector is damaged and the rest whole, by how many there are; None for anything else.
/// `head` is the image's beginning, at least as far as the files' data.
pub fn damaged(head: &[u8], len: u64) -> Option<usize> {
    if len != LENGTH || head.len() < DATA || looks_like_fat(head) {
        return None;
    }
    let (first, second) = head[RESERVED * SECTOR..ROOT].split_at(FAT_SECTORS * SECTOR);
    if first != second || !matches!(first[0], 0xFA | 0xFF) || first[1..3] != [0xFF, 0xFF] {
        return None;
    }
    let mut files = 0;
    for entry in head[ROOT..DATA].as_chunks::<32>().0.iter().take_while(|e| e[0] != 0) {
        if entry[0] == 0xE5 {
            continue;
        }
        let cluster = usize::from(u16::from_le_bytes([entry[26], entry[27]]));
        let size = u32::from_le_bytes([entry[28], entry[29], entry[30], entry[31]]) as usize;
        let named = entry[0] != b' ' && entry[..11].iter().all(|c| (b' '..0x7F).contains(c) && !c.is_ascii_lowercase());
        if !named || entry[11] & 0xC0 != 0 {
            return None;
        }
        // The label and folders have no size to check a chain by.
        if entry[11] & 0x18 != 0 {
            continue;
        }
        let needs = size.div_ceil(PER_CLUSTER * SECTOR);
        if !(cluster == 0 && size == 0) && chain(first, cluster) != Some(needs.max(1)) {
            return None;
        }
        files += 1;
    }
    (files > 0).then_some(files)
}

/// The image with its first sector made again.
pub fn mended(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes[..SECTOR].copy_from_slice(&first_sector());
    bytes
}

/// How many files an image file has that would be readable again: None if it isn't such a disk.
pub fn plan(image: &Path) -> Option<usize> {
    if std::fs::metadata(image).ok()?.len() != LENGTH {
        return None;
    }
    damaged(&std::fs::read(image).ok()?, LENGTH)
}

/// Saves a repaired copy beside the image, which isn't changed; says where.
pub fn save(image: &Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(image).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", image.display()))?;
    if damaged(&bytes, bytes.len() as u64).is_none() {
        return Err(crate::i18n::tr("This isn't an HP 150 disk with only its first sector damaged.").into());
    }
    let (copy, _) = super::write::amiga_repair::repaired_names_as(image, "img");
    std::fs::write(&copy, mended(bytes)).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", copy.display()))?;
    Ok(copy)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A disk as the HP 150 formats it, with two files, the second in two clusters.
    pub fn disk() -> Vec<u8> {
        let mut disk = vec![0xE5u8; LENGTH as usize];
        disk[..RESERVED * SECTOR].fill(0xFF);
        let mut fat = vec![0u8; FAT_SECTORS * SECTOR];
        // Clusters 0 and 1 the table's own, 2 a whole file, 3 leading to 4, the last.
        fat[..8].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0x4F, 0x00, 0xFF, 0x0F]);
        disk[RESERVED * SECTOR..ROOT].copy_from_slice(&[&fat[..], &fat[..]].concat());
        disk[ROOT..DATA].fill(0);
        for (slot, name, cluster, size) in [(0, b"HELLO   TXT", 2u16, 5u32), (1, b"BIG     DAT", 3, 1500)] {
            let at = ROOT + slot * 32;
            disk[at..at + 11].copy_from_slice(name);
            disk[at + 26..at + 28].copy_from_slice(&cluster.to_le_bytes());
            disk[at + 28..at + 32].copy_from_slice(&size.to_le_bytes());
        }
        disk[DATA..DATA + 5].copy_from_slice(b"Hello");
        mended(disk)
    }

    #[test]
    fn a_damaged_first_sector_is_made_again_and_the_files_read() {
        let good = disk();
        assert_eq!(damaged(&good, LENGTH), None, "a good disk has nothing to mend");
        let mut bad = good.clone();
        // A directory's sector in its place, as one of the person's disks had.
        bad[..SECTOR].fill(0xE5);
        bad[..11].copy_from_slice(b"SALES   WKS");
        assert_eq!(damaged(&bad, LENGTH), Some(2));
        assert_eq!(mended(bad.clone()), good);
        let volume = crate::media::open(std::sync::Arc::new(bad.clone()), "bad.img").unwrap();
        let files = volume.list(None).unwrap();
        assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["HELLO.TXT", "BIG.DAT"]);
        assert_eq!((volume.read(&files[0]).unwrap(), volume.read(&files[1]).unwrap().len()), (b"Hello".to_vec(), 1500));
        // With more wrong than that it's left alone: the tables not agreeing, a chain too short, a name that isn't one.
        for (at, value) in [(RESERVED * SECTOR + 20, 1), (ROOT + 32 + 29, 0x30), (ROOT, 0x03)] {
            let mut worse = bad.clone();
            worse[at] = value;
            assert_eq!(damaged(&worse, LENGTH), None, "at {at}");
        }
    }

    /// The person's own disks, in the folder named by LIMONITER_HP150_DISKS: a good one's first sector is ours exactly.
    #[test]
    #[ignore = "needs the person's own HP 150 disks"]
    fn real_disks_have_this_first_sector() {
        let Some(folder) = std::env::var_os("LIMONITER_HP150_DISKS") else { return };
        for path in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "img")) {
            let bytes = std::fs::read(&path).unwrap();
            println!("{}: {} as ours, damaged: {:?}", path.display(), bytes[..SECTOR] == first_sector(), damaged(&bytes, bytes.len() as u64));
        }
    }
}

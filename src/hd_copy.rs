//! Copying a file onto a saved machine's hard disk image while the machine is switched off: a PC's disk (a partition
//! table and one FAT partition, as `hard_disk::make_pc` makes) or an Amiga's .hdf (a Rigid Disk Block and its first
//! partition, or a single partition with no table), or a Macintosh's (a driver and one HFS partition). The file goes into a folder on the disk, made if it isn't there,
//! by the same writers File properties' image browser uses, and only the part of the image that changed is written back.

use crate::media::write::{self, Addition, ImageWriter};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

const BLOCK: u64 = 512;

/// The folder dropped files go into unless the machine says otherwise.
pub const DEFAULT_FOLDER: &str = "DOWNLOADS";

/// Where on an image its file system is: the whole file for a PC's disk (the FAT writer reads the partition table
/// itself), or an Amiga partition's start and length in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Pc,
    Amiga { start: u64, length: u64 },
    /// The HFS writer finds the volume in the partition map itself.
    Mac,
}

/// Finds where the files go on a hard disk image, from its first blocks and its length.
pub fn place_of(head: &[u8], length: u64, name: &str) -> Result<Place, String> {
    let ending = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let long = |b: &[u8], i: usize| b.get(i * 4..i * 4 + 4).map_or(0, |x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]));
    if let Some(rdb) = (0..head.len() / BLOCK as usize).find(|b| head[b * BLOCK as usize..].starts_with(b"RDSK")) {
        let rdb_block = &head[rdb * BLOCK as usize..];
        let block_bytes = u64::from(long(rdb_block, 4)).clamp(256, 32_768);
        let first = u64::from(long(rdb_block, 7));
        let at = (first * block_bytes) as usize;
        let part = head.get(at..at + 256).filter(|p| p.starts_with(b"PART")).ok_or_else(|| crate::i18n::tr("This Amiga hard disk has a partition table but no partition in its first blocks.").to_string())?;
        let env = |i: usize| u64::from(long(part, 32 + i));
        let (sector, surfaces, blocks_per_track, low, high) = (env(1) * 4, env(3), env(5), env(9), env(10));
        let start = low * surfaces * blocks_per_track * sector;
        let length_bytes = (high + 1).saturating_sub(low) * surfaces * blocks_per_track * sector;
        if sector == 0 || length_bytes == 0 || start + length_bytes > length {
            return Err(crate::i18n::tr("This partition's geometry runs past the end of the image.").into());
        }
        return Ok(Place::Amiga { start, length: length_bytes });
    }
    if crate::classic_mac::is_hard_disk(head) {
        return Ok(Place::Mac);
    }
    if ending == "hdf" || head.starts_with(b"DOS") {
        return Ok(Place::Amiga { start: 0, length });
    }
    if head.len() >= 512 && head[510..512] == [0x55, 0xAA] {
        return Ok(Place::Pc);
    }
    Err(crate::i18n::tr("This hard disk image has no partition table Limoniter knows.").into())
}

/// Copies `bytes` onto the disk image at `image` as `name`, in `folder` (made if it isn't there; empty for the top),
/// replacing a file of that name. Says where it went, in the disk's own terms.
pub fn copy_onto(image: &Path, folder: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
    let read_error = |e: std::io::Error| crate::i18n::tf!("{} couldn't be read: {e}", image.display());
    let write_error = |e: std::io::Error| crate::i18n::tf!("{} couldn't be written: {e}", image.display());
    let mut file = std::fs::OpenOptions::new().read(true).write(true).open(image).map_err(read_error)?;
    let length = file.metadata().map_err(read_error)?.len();
    let mut head = vec![0u8; length.min(16 * BLOCK) as usize];
    file.read_exact(&mut head).map_err(read_error)?;
    let place = place_of(&head, length, &image.to_string_lossy())?;
    let (start, part_length) = match place {
        Place::Pc | Place::Mac => (0, length),
        Place::Amiga { start, length } => (start, length),
    };
    let mut part = vec![0u8; part_length as usize];
    file.seek(SeekFrom::Start(start)).and_then(|_| file.read_exact(&mut part)).map_err(read_error)?;
    let changed = copy_into(place, part, folder, name, bytes)?;
    file.seek(SeekFrom::Start(start)).and_then(|_| file.write_all(&changed)).and_then(|_| file.flush()).map_err(write_error)?;
    let shown_folder = folder.trim_matches(|c| c == '/' || c == '\\');
    Ok(match (place, shown_folder.is_empty()) {
        (Place::Pc, true) => format!("C:\\{name}"),
        (Place::Pc, false) => format!("C:\\{shown_folder}\\{name}"),
        (Place::Mac, true) => name.to_string(),
        (Place::Mac, false) => format!("{}:{name}", shown_folder.replace(['/', '\\'], ":")),
        (Place::Amiga { .. }, true) => format!("DH0:{name}"),
        (Place::Amiga { .. }, false) => format!("DH0:{shown_folder}/{name}"),
    })
}

/// The file system's bytes with the file added: the writer for it, the folder found or made, and the file put in.
fn copy_into(place: Place, part: Vec<u8>, folder: &str, name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    // The name the reader is told, so it reads the bytes as the kind they are.
    let as_name = if matches!(place, Place::Amiga { .. }) { "partition.hdf" } else { "disk.img" };
    let mut writer: Box<dyn ImageWriter> = match place {
        Place::Pc | Place::Mac => write::writer(as_name, part)?,
        Place::Amiga { .. } => write::amiga_partition(part)?,
    };
    let mut entry = None;
    for step in folder.split(['/', '\\']).map(str::trim).filter(|s| !s.is_empty()) {
        let found = find(writer.as_ref(), as_name, entry.as_ref(), step)?;
        let found = match found {
            Some(found) if found.is_dir => found,
            Some(_) => return Err(crate::i18n::tf!("{step} is a file on the disk, so it can't be the folder copies go into.")),
            None => {
                writer.make_folder(entry.as_ref(), step)?;
                find(writer.as_ref(), as_name, entry.as_ref(), step)?.ok_or_else(|| crate::i18n::tf!("The folder {step} couldn't be made on the disk."))?
            }
        };
        entry = Some(found);
    }
    writer.add(entry.as_ref(), &Addition { name: name.to_string(), bytes: bytes.to_vec(), replace: true, ..Default::default() })?;
    Ok(writer.bytes().to_vec())
}

/// An entry in a folder of what a writer has made, by name, as the reader lists it (letters' case aside).
fn find(writer: &dyn ImageWriter, as_name: &str, folder: Option<&crate::media::Entry>, name: &str) -> Result<Option<crate::media::Entry>, String> {
    let volume = crate::media::open(Arc::new(writer.bytes().to_vec()), as_name)?;
    Ok(volume.list(folder)?.into_iter().find(|e| e.name.eq_ignore_ascii_case(name)))
}

/// Formats an Amiga hard disk's partition (the first in its table, or the whole of a plain .hdf) with the Fast File
/// System, empty, as the Amiga's Format would; for an image made with a partition table the Amiga hasn't formatted yet.
#[cfg(test)]
pub fn format_amiga(image: &Path, label: &str) -> Result<(), String> {
    let read_error = |e: std::io::Error| crate::i18n::tf!("{} couldn't be read: {e}", image.display());
    let mut file = std::fs::OpenOptions::new().read(true).write(true).open(image).map_err(read_error)?;
    let length = file.metadata().map_err(read_error)?.len();
    let mut head = vec![0u8; length.min(16 * BLOCK) as usize];
    file.read_exact(&mut head).map_err(read_error)?;
    let Place::Amiga { start, length } = place_of(&head, length, "disk.hdf")? else {
        return Err(crate::i18n::tr("This isn't an Amiga hard disk.").into());
    };
    let blocks = u32::try_from(length / BLOCK).map_err(|_| crate::i18n::tr("The partition is too large to format here.").to_string())?;
    let formatted = write::amiga_format(blocks, label, true);
    file.seek(SeekFrom::Start(start)).and_then(|_| file.write_all(&formatted)).and_then(|_| file.flush()).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", image.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hard_disk::{PcDisk, make_hdf, make_pc};

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-hd-copy-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// What's in a folder of a whole image, as the image browser would read it.
    fn listed(bytes: Vec<u8>, name: &str, path: &[&str]) -> Vec<(String, Vec<u8>)> {
        let volume = crate::media::open(Arc::new(bytes), name).unwrap();
        let mut folder: Option<crate::media::Entry> = None;
        for step in path {
            let entries = volume.list(folder.as_ref()).unwrap();
            folder = Some(entries.into_iter().find(|e| e.name.eq_ignore_ascii_case(step)).unwrap_or_else(|| panic!("{step} isn't there")));
        }
        volume.list(folder.as_ref()).unwrap().into_iter().map(|e| (e.name.clone(), if e.is_dir { Vec::new() } else { volume.read(&e).unwrap() })).collect()
    }

    #[test]
    fn a_file_goes_onto_a_macs_hard_disk() {
        let dir = scratch("mac");
        let image = dir.join("hd0.img");
        let volume = crate::media::write::Blank::Mac800.make("Work");
        let mut disk = vec![0; 16 * 512];
        disk[..4].copy_from_slice(b"ER\x02\0");
        disk[512..514].copy_from_slice(b"PM");
        for (at, n) in [(4, 1), (8, 16), (12, (volume.len() / 512) as u32)] {
            disk[512 + at..516 + at].copy_from_slice(&u32::to_be_bytes(n));
        }
        disk[560..569].copy_from_slice(b"Apple_HFS");
        disk.extend(volume);
        std::fs::write(&image, disk).unwrap();
        assert_eq!(copy_onto(&image, DEFAULT_FOLDER, "Note.txt", b"Hi\r").unwrap(), "DOWNLOADS:Note.txt");
        assert_eq!(listed(std::fs::read(&image).unwrap(), "hd0.img", &["DOWNLOADS"]), vec![("Note.txt".to_string(), b"Hi\r".to_vec())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_goes_into_downloads_on_a_pcs_fat_hard_disk() {
        let dir = scratch("fat");
        let image = dir.join("c.img");
        make_pc(&image, 10, PcDisk::Dos331, "WORK").unwrap();
        let before = std::fs::read(&image).unwrap();
        let program: Vec<u8> = (0..3000u32).map(|i| (i % 253) as u8).collect();
        assert_eq!(copy_onto(&image, DEFAULT_FOLDER, "HELLO.COM", &program).unwrap(), "C:\\DOWNLOADS\\HELLO.COM");
        // A second file goes into the same folder, and one dropped again replaces the first.
        copy_onto(&image, DEFAULT_FOLDER, "README.TXT", b"Hi\r\n").unwrap();
        copy_onto(&image, DEFAULT_FOLDER, "HELLO.COM", &program[..100]).unwrap();
        let after = std::fs::read(&image).unwrap();
        assert_eq!(after.len(), before.len());
        assert_eq!(after[..512], before[..512], "the partition table is left alone");
        let mut files = listed(after.clone(), "c.img", &["DOWNLOADS"]);
        files.sort();
        assert_eq!(files, vec![("HELLO.COM".to_string(), program[..100].to_vec()), ("README.TXT".to_string(), b"Hi\r\n".to_vec())]);
        // Into the top, with an empty folder.
        assert_eq!(copy_onto(&image, "", "TOP.BAT", b"@ECHO OFF\r\n").unwrap(), "C:\\TOP.BAT");
        assert!(listed(std::fs::read(&image).unwrap(), "c.img", &[]).iter().any(|(n, b)| n == "TOP.BAT" && b == b"@ECHO OFF\r\n"));
        // When mtools is installed, it agrees.
        if let Some(mdir) = crate::media::write::tests::tool("mdir") {
            let out = crate::platform::command(&mdir).arg("-i").arg(format!("{}@@{}", image.display(), 63 * 512)).arg("::DOWNLOADS").output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && text.contains("HELLO") && text.contains("README"), "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_goes_onto_an_amiga_ffs_hard_disk_with_or_without_a_partition_table() {
        let dir = scratch("ffs");
        for (mb, rdb) in [(16, true), (64, true), (16, false)] {
            let image = dir.join(format!("dh0-{mb}-{rdb}.hdf"));
            make_hdf(&image, mb, rdb, "DH0").unwrap();
            if !rdb {
                // A plain .hdf is the partition alone; it's formatted whole.
                let length = std::fs::metadata(&image).unwrap().len();
                std::fs::write(&image, crate::media::write::amiga_format((length / 512) as u32, "Work", true)).unwrap();
            } else {
                // Unformatted, it's refused, saying why.
                let refused = copy_onto(&image, "", "x", b"x").unwrap_err();
                assert!(refused.contains("isn't formatted"), "{refused}");
                format_amiga(&image, "Work").unwrap();
            }
            let before = std::fs::read(&image).unwrap();
            let big: Vec<u8> = (0..200_000u32).map(|i| (i % 249) as u8).collect();
            assert_eq!(copy_onto(&image, "Downloads/Games", "Game", &big).unwrap(), "DH0:Downloads/Games/Game");
            copy_onto(&image, "Downloads", "ReadMe", b"Hello Amiga\n").unwrap();
            let after = std::fs::read(&image).unwrap();
            assert_eq!(after.len(), before.len());
            if rdb {
                assert_eq!(after[..1024], before[..1024], "the RDB and partition blocks are left alone");
            }
            // Read back through the reader, as the image browser opens the disk (an RDB disk's partitions are its top folders).
            let path: Vec<&str> = if rdb { vec!["DH0", "Downloads"] } else { vec!["Downloads"] };
            let top = listed(after.clone(), "dh0.hdf", &path);
            assert!(top.iter().any(|(n, b)| n == "ReadMe" && b == b"Hello Amiga\n"), "{mb} MB: {:?}", top.iter().map(|t| &t.0).collect::<Vec<_>>());
            let games_path: Vec<&str> = path.iter().copied().chain(["Games"]).collect();
            assert_eq!(listed(after, "dh0.hdf", &games_path), vec![("Game".to_string(), big.clone())], "{mb} MB");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_large_partition_has_bitmap_extension_blocks_and_every_free_block_is_found() {
        // 64 MB is 131,040 blocks: 33 bitmap blocks, 8 of them listed in an extension block.
        let blocks = 131_040u32;
        let bytes = crate::media::write::amiga_format(blocks, "Big", true);
        let long = |block: u32, i: usize| {
            let at = block as usize * 512 + i * 4;
            u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
        };
        let root = blocks.div_ceil(2);
        let extension = long(root, 104);
        assert!(extension > root, "the root lists an extension block");
        assert_ne!(long(extension, 7), 0);
        assert_eq!(long(extension, 8), 0, "33 pages: 25 in the root and 8 in the extension");
        let writer = crate::media::write::amiga_partition(bytes).unwrap();
        // All but the boot blocks, the root, 33 bitmap blocks and one extension.
        assert_eq!(writer.free(), Some(u64::from(blocks - 2 - 1 - 33 - 1) * 512));
    }

    #[test]
    fn places_are_found_from_the_first_blocks() {
        let mut pc = vec![0u8; 512];
        pc[510] = 0x55;
        pc[511] = 0xAA;
        assert_eq!(place_of(&pc, 10 << 20, "c.img"), Ok(Place::Pc));
        assert_eq!(place_of(b"DOS\x01", 1 << 20, "x.img"), Ok(Place::Amiga { start: 0, length: 1 << 20 }));
        assert!(place_of(&[0u8; 512], 1 << 20, "x.img").is_err());
    }
}

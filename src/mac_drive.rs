//! Hard disks made ready for a Macintosh with SCSI: the block that says which driver a disk has, the partition map, a driver
//! of Limoniter's own (`mac_drive.s`) and an HFS volume, which is empty, or one that was an image by itself as Mini vMac and
//! Basilisk II have them. The layout is Inside Macintosh volume V's, "The SCSI Manager".

use std::path::Path;

const BLOCK: usize = 512;
/// The blocks before the volume: the first, the map, and room for the driver.
const BEFORE: usize = 96;
const MAP_BLOCKS: usize = 63;
const DRIVER_AT: usize = 64;

/// The driver for a volume of this many blocks, as it's on the disk.
fn driver(blocks: u32) -> Vec<u8> {
    let source = include_str!("mac_drive.s");
    // One being worked on, for `real_macs_use_the_driver`.
    #[cfg(test)]
    let source = &std::env::var_os("LIMONITER_MAC_DRIVE_S").map_or_else(|| source.to_string(), |path| std::fs::read_to_string(path).expect("it's there"));
    let assembly = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("mac_drive.s"), source, &|_| Err(String::new()));
    assert!(assembly.ok(), "Limoniter's own driver assembles: {:?}", assembly.problems);
    let mut code = assembly.image(0, assembly.highest().expect("it has some"));
    code[4..8].copy_from_slice(&(BEFORE as u32).to_be_bytes());
    code[8..12].copy_from_slice(&blocks.to_be_bytes());
    code
}

/// What goes before a volume of this many bytes to make it a whole hard disk.
pub fn before(volume: u64) -> Vec<u8> {
    let blocks = (volume / BLOCK as u64) as u32;
    let code = driver(blocks);
    let driver_blocks = code.len().div_ceil(BLOCK);
    assert!(DRIVER_AT + driver_blocks <= BEFORE);
    let mut out = vec![0; BEFORE * BLOCK];
    let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
    // The first block: how large the disk is, and its one driver, for the Macintosh's own System.
    put(0, b"ER");
    put(2, &(BLOCK as u16).to_be_bytes());
    put(4, &(BEFORE as u32 + blocks).to_be_bytes());
    put(16, &1u16.to_be_bytes());
    put(18, &(DRIVER_AT as u32).to_be_bytes());
    put(22, &(driver_blocks as u16).to_be_bytes());
    put(24, &1u16.to_be_bytes());
    let parts = [
        ("Apple", "Apple_partition_map", 1, MAP_BLOCKS as u32),
        ("Limoniter", "Apple_Driver", DRIVER_AT as u32, (BEFORE - DRIVER_AT) as u32),
        ("MacOS", "Apple_HFS", BEFORE as u32, blocks),
    ];
    for (n, (name, kind, first, length)) in parts.into_iter().enumerate() {
        let at = (n + 1) * BLOCK;
        put(at, b"PM");
        for (place, long) in [(4, parts.len() as u32), (8, first), (12, length), (84, length), (88, 0x37)] {
            put(at + place, &long.to_be_bytes());
        }
        put(at + 16, name.as_bytes());
        put(at + 48, kind.as_bytes());
        if kind == "Apple_Driver" {
            put(at + 96, &(code.len() as u32).to_be_bytes());
            put(at + 116, &u32::from(checksum(&code)).to_be_bytes());
            put(at + 120, b"68000");
        }
    }
    put(DRIVER_AT * BLOCK, &code);
    out
}

/// The map's sum of a driver's bytes.
fn checksum(code: &[u8]) -> u16 {
    let sum = code.iter().fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)).rotate_left(1));
    if sum == 0 { 0xFFFF } else { sum }
}

/// Makes a hard disk of this many blocks in all with an empty volume on it.
pub fn make(path: &Path, blocks: u32, label: &str) -> Result<(), String> {
    let volume = crate::media::write::mac_format(blocks as usize - BEFORE, label);
    std::fs::write(path, [before(volume.len() as u64), volume].concat()).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac_machine::{Floppy, HardDisk, Mac, Model};

    #[test]
    fn a_disk_has_its_map_driver_and_volume() {
        let dir = std::env::temp_dir().join(format!("limoniter-mac-drive-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hd0.img");
        for blocks in crate::mac_machine::hard_disk::SIZES {
            make(&path, blocks, "Work").unwrap();
            let image = std::fs::read(&path).unwrap();
            assert_eq!(image.len(), blocks as usize * BLOCK);
            assert!(crate::classic_mac::is_hard_disk(&image));
            // The volume's own check passes, and it can be read and added to.
            crate::hd_copy::copy_onto(&path, "Things", "Note", b"Hello").unwrap();
            let volume = crate::media::open(std::sync::Arc::new(std::fs::read(&path).unwrap()), "hd0.img").unwrap();
            assert!(volume.list(None).unwrap().iter().any(|e| e.name == "Things"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The person's own ROMs start from a volume (`LIMONITER_MAC_VOLUME`) with Limoniter's driver before it, or show an empty one
    /// beside a System floppy (`LIMONITER_MAC_DISK`). Pictures go in `LIMONITER_MAC_SHOTS`.
    #[test]
    #[ignore = "needs a Mac's ROMs"]
    fn real_macs_use_the_driver() {
        let var = |name: &str| std::env::var_os(format!("LIMONITER_MAC_{name}")).map(std::path::PathBuf::from);
        let volume = var("VOLUME").map_or_else(|| crate::media::write::mac_format(38_981 - BEFORE, "Work"), |path| std::fs::read(path).unwrap());
        let floppy = var("DISK").map(|path| std::fs::read(path).unwrap());
        let frames = var("FRAMES").and_then(|n| n.to_str()?.parse().ok()).unwrap_or(4000);
        for (rom, image) in crate::mac_roms::find(&[var("ROMS").unwrap()]) {
            for model in rom.models.iter().filter(|m| **m != Model::Mac128 && m.has_scsi()) {
                let mut mac = Mac::new(*model, &image, 4096, None, 0x9000_0000, None);
                mac.board.scsi.drives[0] = Some(HardDisk::in_memory([before(volume.len() as u64), volume.clone()].concat()));
                if let Some(floppy) = &floppy {
                    mac.board.iwm.drives[0].insert(Floppy::new(floppy).unwrap());
                }
                (0..frames).for_each(|_| mac.frame());
                // Where it's got to, a step at a time, for one that waits for something.
                if let Some(steps) = var("STEPS").and_then(|n| n.to_str()?.parse::<usize>().ok()) {
                    for _ in 0..steps {
                        let address = mac.cpu.address();
                        let words = crate::m68k_disasm::line_for(&|a| Some(mac.peek_word(a)), address, crate::m68k_disasm::Processor::M68030).map_or_else(String::new, |l| l.0);
                        println!("{:06X} {words:32} {:08X?}", address, mac.cpu.registers());
                        mac.step();
                    }
                }
                if let Some(path) = var("SAVE") {
                    std::fs::write(path, mac.board.scsi.drives[0].as_ref().unwrap().image().unwrap()).unwrap();
                }
                let disk = mac.board.scsi.drives[0].as_ref().unwrap();
                println!("{} on a {}: {} blocks moved, {} writes, at {:06X}", rom.name, model.name(), mac.board.scsi.used, disk.writes, mac.cpu.address());
                if let Some(shots) = var("SHOTS") {
                    let (width, height) = mac.board.size();
                    let mut picture = [b"P4\n512 342\n".to_vec(), mac.board.picture.rows.to_vec()].concat();
                    if let Some(v8) = &mac.board.v8 {
                        let mut dots = Vec::new();
                        v8.picture(&mut dots);
                        picture = [format!("P6\n{width} {height}\n255\n").into_bytes(), dots.concat()].concat();
                    }
                    std::fs::write(shots.join(format!("{}-{:08X}.pbm", model.id(), rom.sum)), picture).unwrap();
                }
                assert!(mac.board.scsi.used > 0);
            }
        }
    }
}

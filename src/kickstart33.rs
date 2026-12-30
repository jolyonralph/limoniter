//! Kickstart 3.3: what the AAA machine's chips need of the Amiga's system that 3.1 hasn't got. It's an extension ROM of
//! our own, at $F00000, where Kickstart 2 and later look for more of themselves; the 3.1 beside it is the person's own,
//! of which the Amiga gets a copy that says it's 3.3. Its source is in `kickstart/`, and it's assembled when it's first wanted.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::i18n::tf;

/// Where it is in the Amiga.
const AT: u32 = 0xF0_0000;

/// The Kickstarts it goes beside: both 3.1s for the custom chips' machines. It uses what it finds in them, by name and
/// by the published calls.
pub const BESIDE: [&str; 2] = ["kick40063.A600", "kick40068.A1200"];

const SOURCE: [(&str, &str); 11] = [
    ("kick33.s", include_str!("kickstart/kick33.s")),
    ("kick33_pools.s", include_str!("kickstart/kick33_pools.s")),
    ("kick33_modes.s", include_str!("kickstart/kick33_modes.s")),
    ("kick33_view.s", include_str!("kickstart/kick33_view.s")),
    ("kick33_aa.s", include_str!("kickstart/kick33_aa.s")),
    ("kick33_fine.s", include_str!("kickstart/kick33_fine.s")),
    ("kick33_draw.s", include_str!("kickstart/kick33_draw.s")),
    ("kick33_blits.s", include_str!("kickstart/kick33_blits.s")),
    ("kick33_disk.s", include_str!("kickstart/kick33_disk.s")),
    ("kick33_cd.s", include_str!("kickstart/kick33_cd.s")),
    ("kick33_play.s", include_str!("kickstart/kick33_play.s")),
];

/// The ROM's bytes.
pub fn rom() -> Result<&'static [u8], String> {
    static ROM: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    let made = ROM.get_or_init(|| {
        let find = |path: &Path| SOURCE.iter().find(|(name, _)| path.file_name().is_some_and(|n| n == *name)).map(|(_, text)| text.as_bytes().to_vec()).ok_or_else(|| path.display().to_string());
        crate::amiga_bootdisk::assemble(Path::new(SOURCE[0].0), SOURCE[0].1, AT, &find).map(|made| made.bytes)
    });
    made.as_deref().map_err(Clone::clone)
}

/// A 68060 card's own ROM, for a place in memory: the libraries Kickstart needs for that processor, with Motorola's
/// software package in them.
pub fn card_060(at: u32) -> Result<Vec<u8>, String> {
    const CARD: &str = include_str!("kickstart/card060.s");
    // Motorola's files have notes the way its own assembler had them.
    let package = |text: &str| text.lines().map(|line| if line.starts_with('#') { "" } else { line }).collect::<Vec<_>>().join("\n").into_bytes();
    let find = |path: &Path| match path.file_name().and_then(|name| name.to_str()) {
        Some("isp.sa") => Ok(package(include_str!("../vendor/060sp/isp.sa"))),
        Some("fpsp.sa") => Ok(package(include_str!("../vendor/060sp/fpsp.sa"))),
        _ => Err(path.display().to_string()),
    };
    crate::amiga_bootdisk::assemble(Path::new("card060.s"), CARD, at, &find).map(|made| made.bytes)
}

/// What the 3.1 beside it says of itself, and what it says as 3.3, which is as long: what a Shell opens with, and what's
/// on the screen that asks for a disk.
const SAID: [(&[u8], &[u8]); 2] = [(b"AMIGA ROM Operating System and Libraries\0", b"AMIGA ROM Kickstart 3.3 for AAA chipsets\0"), (b"3.1 ROM \0", b"3.3 ROM \0")];
/// Its version and revision, as its own libraries have them in `kick33.s`.
const VERSION: [u8; 4] = [0, 43, 0, 1];

/// Where 3.1's trackdisk.device starts a track's DMA (DSKLEN written twice, and back), and where it ends one's (twice in it).
const TRACK_GO: [u8; 10] = [0x33, 0x40, 0x00, 0x24, 0x33, 0x40, 0x00, 0x24, 0x4E, 0x75];
const TRACK_END: [u8; 6] = [0x33, 0x7C, 0x40, 0x00, 0x00, 0x24];

/// Has the 3.1's trackdisk.device go by way of `TrackGo` and `TrackEnd` in `kick33.s`, which read and write a high-density
/// disk at its full speed. A ROM that isn't as every 3.1 is there is left as it was, at half.
fn full_speed_floppies(rom: &mut [u8]) {
    let places = |what: &[u8]| rom.windows(what.len()).enumerate().filter(|(_, there)| *there == what).map(|(at, _)| at).collect::<Vec<_>>();
    let ([go], [first, second]) = (&places(&TRACK_GO)[..], &places(&TRACK_END)[..]) else { return };
    // JMP and JSR.
    for (at, code, to) in [(*go, 0x4EF9u16, AT + 4), (*first, 0x4EB9, AT + 8), (*second, 0x4EB9, AT + 8)] {
        rom[at..at + 2].copy_from_slice(&code.to_be_bytes());
        rom[at + 2..at + 6].copy_from_slice(&to.to_be_bytes());
    }
}

/// The person's 3.1 as the one beside ours: its name, its version, and the sum that shows it's whole.
pub fn over(mut rom: Vec<u8>) -> Vec<u8> {
    if rom.len() < 0x100 {
        return rom;
    }
    for (old, new) in SAID {
        if let Some(at) = rom.windows(old.len()).position(|there| there == old) {
            rom[at..at + new.len()].copy_from_slice(new);
        }
    }
    full_speed_floppies(&mut rom);
    rom[12..16].copy_from_slice(&VERSION);
    let sum_at = rom.len() - 24;
    rom[sum_at..sum_at + 4].fill(0);
    let sum = rom.as_chunks::<4>().0.iter().fold(0u32, |sum, &long| {
        let (sum, carry) = sum.overflowing_add(u32::from_be_bytes(long));
        sum + u32::from(carry)
    });
    rom[sum_at..sum_at + 4].copy_from_slice(&(!sum).to_be_bytes());
    rom
}

/// The Workbench disk that's kept beside the Kickstarts, for the ROM.
pub const KEPT: &str = "workbench31.adf";
/// A floppy's bytes, and where its name is in them, after how long that is.
const FLOPPY: u64 = 901_120;
const NAMED: u64 = 880 * 512 + 432;

/// Whether a file's a Workbench 3.1 disk, by its size and the name it was given.
fn is_workbench(file: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let name = b"\x0CWorkbench3.1";
    let mut there = [0; 13];
    std::fs::File::open(file).and_then(|mut file| file.seek(SeekFrom::Start(NAMED)).and_then(|_| file.read_exact(&mut there))).is_ok() && there == *name
}

/// The Workbench disk to use if none's been chosen: the one kept, or else one in the places given, which is then kept.
pub fn workbench(system: &Path, places: &[(PathBuf, usize)]) -> Option<PathBuf> {
    let kept = system.join(KEPT);
    if kept.is_file() {
        return Some(kept);
    }
    let found = crate::amiga_run::files_where(places, &|_, length| length == FLOPPY).into_iter().find(|file| is_workbench(file))?;
    Some(if std::fs::copy(&found, &kept).is_ok() { kept } else { found })
}

/// Where a disk is in it, how much there's room for altogether, and what a packed piece holds, as in `kick33_disk.s`.
const DISK: usize = 0xC000;
const ROOM: usize = 0x8_0000;
const PIECE: usize = 0x8000;

/// The ROM with a floppy in it, packed: the person's own Workbench disk, which the Amiga then starts from when no
/// floppy can be started from. The disk's as it was, and can't be written to.
pub fn rom_with_disk(name: &str, floppy: &[u8]) -> Result<Vec<u8>, String> {
    let rom = rom()?;
    let system = crate::media::open(Arc::new(floppy.to_vec()), name).ok().filter(|_| floppy.starts_with(b"DOS")).is_some_and(|disk| {
        let named = |inside: Option<&crate::media::Entry>, name: &str| disk.list(inside).ok().and_then(|all| all.into_iter().find(|entry| entry.name.eq_ignore_ascii_case(name)));
        named(None, "s").is_some_and(|s| named(Some(&s), "startup-sequence").is_some())
    });
    if !system {
        return Err(tf!("{name} isn't a disk an Amiga starts AmigaDOS from, such as Workbench 3.1's."));
    }
    let pieces: Vec<Vec<u8>> = floppy
        .chunks(PIECE)
        .map(|piece| {
            let packed = miniz_oxide::deflate::compress_to_vec(piece, 9);
            // One that's as long as it was is taken to be as it was.
            if packed.len() < PIECE { packed } else { piece.to_vec() }
        })
        .collect();
    let mut made = rom.to_vec();
    if made.len() > DISK {
        return Err("Kickstart 3.3 has grown into its disk".into());
    }
    made.resize(DISK, 0xFF);
    made.extend(b"LIMR");
    made.extend((floppy.len() as u32 / 512).to_be_bytes());
    made.extend(&floppy[..4]);
    let mut at = 12 + 4 * (pieces.len() as u32 + 1);
    for piece in &pieces {
        made.extend(at.to_be_bytes());
        at += piece.len() as u32;
    }
    made.extend(at.to_be_bytes());
    made.extend(pieces.concat());
    if made.len() > ROOM {
        return Err(tf!("{name} is {} KB too large for the ROM when it's packed.", (made.len() - ROOM).div_ceil(1024)));
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_goes_in_the_rom_whole_if_the_amiga_can_start_from_it() {
        let floppy = crate::amiga_machine::floppy_with("Program", &[7; 40_000]).unwrap();
        let made = rom_with_disk("a.adf", &floppy).unwrap();
        assert!(made.len() <= ROOM);
        assert!(made.starts_with(rom().unwrap()));
        let disk = &made[DISK..];
        let long = |at: usize| u32::from_be_bytes(disk[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&disk[..4], long(4), &disk[8..11]), (&b"LIMR"[..], 1760, &b"DOS"[..]));
        let whole: Vec<u8> = (0..floppy.len().div_ceil(PIECE))
            .flat_map(|n| {
                let piece = &disk[long(12 + n * 4)..long(16 + n * 4)];
                if piece.len() == PIECE { piece.to_vec() } else { miniz_oxide::inflate::decompress_to_vec(piece).unwrap() }
            })
            .collect();
        assert!(whole == floppy);
        let empty = crate::media::write::Blank::AmigaDd.make("Empty");
        assert!(rom_with_disk("b.adf", &empty).unwrap_err().contains("b.adf"));
        assert!(rom_with_disk("c.adf", b"DOS").is_err());
    }

    #[test]
    fn a_3_1_says_its_3_3_and_still_adds_up() {
        let mut rom = vec![0x5A; 0x8_0000];
        rom[0x18..0x18 + SAID[0].0.len()].copy_from_slice(SAID[0].0);
        rom[0x90..0x90 + SAID[1].0.len()].copy_from_slice(SAID[1].0);
        let made = over(rom.clone());
        assert_eq!(made.len(), rom.len());
        assert!(made[0x18..].starts_with(b"AMIGA ROM Kickstart 3.3 ") && made[0x90..].starts_with(b"3.3 ROM"));
        assert_eq!(made[12..16], VERSION);
        let sum = made.as_chunks::<4>().0.iter().fold(0u64, |sum, &long| sum + u64::from(u32::from_be_bytes(long)));
        assert_eq!((sum & 0xFFFF_FFFF) + (sum >> 32), 0xFFFF_FFFF);
    }

    #[test]
    fn a_track_starts_and_ends_by_way_of_ours_or_is_left_alone() {
        let mut rom = vec![0x5A; 0x8_0000];
        rom[0x1000..0x100A].copy_from_slice(&TRACK_GO);
        rom[0x2000..0x2006].copy_from_slice(&TRACK_END);
        let before = rom.clone();
        full_speed_floppies(&mut rom);
        assert!(rom == before, "only one end");
        rom[0x3000..0x3006].copy_from_slice(&TRACK_END);
        full_speed_floppies(&mut rom);
        assert_eq!(rom[0x1000..0x1006], [0x4E, 0xF9, 0, 0xF0, 0, 4]);
        assert_eq!((&rom[0x2000..0x2006], &rom[0x3000..0x3006]), (&[0x4E, 0xB9, 0, 0xF0, 0, 8][..], &[0x4E, 0xB9, 0, 0xF0, 0, 8][..]));
        // Both are branches there.
        assert_eq!(super::rom().unwrap()[4..12].iter().step_by(4).copied().collect::<Vec<_>>(), [0x60, 0x60]);
    }

    #[test]
    fn a_workbench_disk_is_found_by_its_name_and_kept() {
        let folder = std::env::temp_dir().join(format!("limoniter-workbench-{}", std::process::id()));
        let (system, disks) = (folder.join("system"), folder.join("disks"));
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&disks).unwrap();
        let places = [(disks.clone(), 1)];
        let mut disk = crate::media::write::Blank::AmigaDd.make("Other");
        std::fs::write(disks.join("a.adf"), &disk).unwrap();
        assert_eq!(workbench(&system, &places), None);
        disk[NAMED as usize..][..13].copy_from_slice(b"\x0CWorkbench3.1");
        std::fs::write(disks.join("b.adf"), &disk).unwrap();
        assert_eq!(workbench(&system, &places), Some(system.join(KEPT)));
        std::fs::remove_file(disks.join("b.adf")).unwrap();
        assert_eq!(workbench(&system, &places), Some(system.join(KEPT)));
        assert!(std::fs::read(system.join(KEPT)).unwrap() == disk);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_68060_card_has_a_library_of_its_own() {
        let rom = card_060(AT).unwrap();
        let long = |at: usize| u32::from_be_bytes(rom[at..at + 4].try_into().unwrap());
        assert_eq!((long(0), &rom[4..6], long(6)), (0x3333_3360, &[0x4A, 0xFC][..], AT + 4));
        let name = (long(4 + 14) - AT) as usize;
        assert!(rom[name..].starts_with(b"68060.library\0") && long(10) as usize == AT as usize + rom.len());
        assert!(rom.len() < 0x2_0000, "{}", rom.len());
        if let Ok(to) = std::env::var("CARD060") {
            std::fs::write(format!("{to}/card-f0.rom"), &rom).unwrap();
            std::fs::write(format!("{to}/card-e0.rom"), card_060(0xE0_0000).unwrap()).unwrap();
            std::fs::write(format!("{to}/k33.rom"), super::rom().unwrap()).unwrap();
        }
    }

    #[test]
    fn it_assembles_to_modules_the_amiga_finds() {
        let rom = rom().unwrap();
        assert!(rom.len() <= DISK, "{}", rom.len());
        let long = |at: usize| u32::from_be_bytes(rom[at..at + 4].try_into().unwrap());
        // Each begins with $4AFC and its own address.
        let modules: Vec<String> = (0..rom.len() - 26)
            .step_by(2)
            .filter(|&at| rom[at..at + 2] == [0x4A, 0xFC] && long(at + 2) == AT + at as u32)
            .map(|at| {
                let name = &rom[(long(at + 14) - AT) as usize..];
                String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap()]).into_owned()
            })
            .collect();
        assert_eq!(modules, ["aaa memory", "68060 card", "graphics.library", "rom.device", "cd.device"]);
    }
}

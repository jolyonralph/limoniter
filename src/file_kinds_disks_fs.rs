//! What a disk image says of itself beyond its files, read from its own bytes for File properties
//! (`file_kinds_disks`): the geometry of the common floppies, an Amiga disk's boot block and free blocks, a FAT
//! disk's parameters and free space, a 1541 disk's name and free blocks. Each reader looks only at the few sectors
//! it needs and says nothing when the bytes don't fit.

use crate::file_kinds_disks::{grouped, size_text};
use crate::i18n::{tf, tr};
use crate::media::Source;

type Rows = Vec<(String, String)>;

pub(crate) fn rows(source: &dyn Source, head: &[u8], ending: &str) -> Rows {
    let len = source.len();
    let mut out = Rows::new();
    match ending {
        "adf" if head.starts_with(b"DOS") && matches!(len, 901_120 | 1_802_240) => amiga(source, head, &mut out),
        "d64" if matches!(len, 174_848 | 175_531 | 196_608 | 197_376) => d64(source, len, &mut out),
        "d71" if matches!(len, 349_696 | 351_062) => out.push((tr("Geometry").into(), geometry(70, 2, "17\u{2013}21", 256))),
        "d81" if len == 819_200 => out.push((tr("Geometry").into(), geometry(80, 2, "20", 256))),
        "ssd" if len >= 2560 => out.push((tr("Geometry").into(), geometry(len / 2560, 1, "10", 256))),
        "dsd" if len >= 5120 => out.push((tr("Geometry").into(), geometry(len / 5120, 2, "10", 256))),
        "trd" if len >= 4096 => out.push((tr("Geometry").into(), geometry((len / 4096 / 2).max(1), 2, "16", 256))),
        "atr" if head.len() >= 16 && head[0] == 0x96 && head[1] == 0x02 => atr(head, len, &mut out),
        "img" | "ima" | "vfd" | "st" => fat(source, head, &mut out),
        _ => {}
    }
    out
}

fn geometry(tracks: u64, sides: u64, sectors: &str, bytes: u64) -> String {
    tf!("{} tracks \u{D7} {} side(s) \u{D7} {} sectors \u{D7} {} bytes", tracks, sides, sectors, bytes)
}

fn be(bytes: &[u8], long: usize) -> u32 {
    bytes.get(long * 4..long * 4 + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The sum of a block's longs with the carry brought round, which is all ones when its checksum is right.
fn carry_sum(bytes: &[u8]) -> u32 {
    let mut sum = 0u32;
    for chunk in bytes.as_chunks::<4>().0 {
        let (next, carried) = sum.overflowing_add(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        sum = if carried { next.wrapping_add(1) } else { next };
    }
    sum
}

/// An Amiga floppy: its geometry, its boot block, and the blocks the bitmap says are in use.
fn amiga(source: &dyn Source, head: &[u8], out: &mut Rows) {
    let blocks = source.len() / 512;
    let sectors = blocks / 160;
    out.push((tr("Geometry").into(), geometry(80, 2, &sectors.to_string(), 512)));
    let flags = head[3];
    let kind = match flags {
        0 => "OFS",
        1 => "FFS",
        2 => "OFS, international",
        3 => "FFS, international",
        4 => "OFS, directory cache",
        5 => "FFS, directory cache",
        6 => "OFS, long names",
        7 => "FFS, long names",
        _ => "",
    };
    if kind.is_empty() {
        out.push((tr("File system").into(), tf!("DOS type 0x{:02X}: not one Limoniter knows", flags)));
    } else {
        out.push((tr("File system").into(), tr(kind).to_string()));
    }
    if head.len() >= 1024 {
        let code = &head[12..1024];
        let has_code = code.iter().any(|b| *b != 0);
        let checksum_ok = carry_sum(&head[..1024]) == u32::MAX;
        if !has_code {
            out.push((tr("Boot block").into(), tr("No boot code: not bootable").into()));
        } else {
            let standard = head[12..20] == [0x43, 0xFA, 0x00, 0x18, 0x4E, 0xAE, 0xFF, 0xA0];
            let kind = if standard { tr("the standard AmigaDOS boot code").to_string() } else { tr("boot code that isn't the standard one").to_string() };
            let sum = if checksum_ok { tr("checksum right").to_string() } else { tr("checksum wrong, so the Amiga won't boot it").to_string() };
            out.push((tr("Boot block").into(), format!("{}; {}", kind, sum)));
            out.push((tr("Bootable").into(), if checksum_ok { tr("Yes").into() } else { tr("No").into() }));
        }
        // Which boot block it is, by the standard ones and the brainfile chosen in Settings.
        let known = crate::amiga_bootblock_id::identify(&head[..1024]);
        if has_code {
            let what = if known.is_virus() { tf!("{}: a known virus", known.name) } else { known.name.clone() };
            out.push((tr("Boot block is").into(), what));
        }
    }
    // The root block is in the middle; its bitmap pages list the free blocks.
    let Ok(root) = source.read_vec(blocks / 2 * 512, 512) else {
        return;
    };
    if be(&root, 0) != 2 || be(&root, 127) != 1 {
        out.push((tr("Root block").into(), tr("Not where it should be: the disk is damaged or isn't an AmigaDOS disk").into()));
        return;
    }
    if carry_sum(&root) != u32::MAX {
        out.push((tr("Root block").into(), tr("Its checksum is wrong").into()));
    }
    if be(&root, 128 - 50) == u32::MAX {
        let mut free = 0u64;
        let mut map_blocks = 0u64;
        let mut first = 2u64;
        for page in 0..25 {
            let at = be(&root, 128 - 49 + page);
            if at == 0 || u64::from(at) >= blocks {
                break;
            }
            let Ok(bitmap) = source.read_vec(u64::from(at) * 512, 512) else {
                break;
            };
            map_blocks += 1;
            for bit in 0..127 * 32 {
                if first + bit >= blocks {
                    break;
                }
                let word = be(&bitmap, 1 + (bit / 32) as usize);
                if word >> (bit % 32) & 1 == 1 {
                    free += 1;
                }
            }
            first += 127 * 32;
        }
        if map_blocks > 0 {
            let used = blocks.saturating_sub(free);
            out.push((tr("Blocks").into(), tf!("{} in all, {} used, {} free", grouped(blocks as usize), grouped(used as usize), grouped(free as usize))));
            out.push((tr("Free space").into(), size_text(free * 512)));
        }
    } else {
        out.push((tr("Bitmap").into(), tr("Marked invalid (the disk wasn't closed properly)").into()));
    }
}

/// PETSCII text as plain characters, up to the padding.
fn petscii(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|b| **b != 0xA0 && **b != 0)
        .map(|b| match *b {
            0x20..=0x5F => char::from(*b),
            0x61..=0x7A => char::from(*b - 0x20),
            0xC1..=0xDA => char::from(*b - 0x80),
            _ => '?',
        })
        .collect()
}

/// A 1541 disk: tracks, the name and ID from the directory track's header, the free blocks its BAM counts.
fn d64(source: &dyn Source, len: u64, out: &mut Rows) {
    let tracks: u64 = if len >= 196_608 { 40 } else { 35 };
    out.push((tr("Geometry").into(), geometry(tracks, 1, "17\u{2013}21", 256)));
    if matches!(len, 175_531 | 197_376) {
        out.push((tr("Error bytes").into(), tr("The image carries an error byte for every sector").into()));
    }
    let Ok(bam) = source.read_vec(17 * 21 * 256, 256) else {
        return;
    };
    if bam[0] != 18 || bam[2] != 0x41 {
        out.push((tr("Directory").into(), tr("The BAM isn't where a 1541 keeps it: the disk isn't a standard one").into()));
        return;
    }
    let name = petscii(&bam[0x90..0xA0]);
    if !name.is_empty() {
        out.push((tr("Disk name").into(), name));
    }
    out.push((tr("Disk ID").into(), petscii(&bam[0xA2..0xA4])));
    out.push((tr("DOS type").into(), petscii(&bam[0xA5..0xA7])));
    // The 1541 counts the blocks free outside the directory track.
    let mut free = 0u64;
    for track in 1..=35usize {
        if track != 18 {
            free += u64::from(bam[4 * track]);
        }
    }
    out.push((tr("Blocks free").into(), tf!("{} (of 664, not counting the directory track)", free)));
}

/// An Atari 8-bit disk's header: the sector size and the sectors it holds.
fn atr(head: &[u8], len: u64, out: &mut Rows) {
    let paragraphs = u64::from(u16::from_le_bytes([head[2], head[3]])) | (u64::from(head[6]) << 16);
    let sector = u64::from(u16::from_le_bytes([head[4], head[5]]));
    if sector == 0 {
        return;
    }
    out.push((tr("Sector size").into(), tf!("{} bytes", sector)));
    out.push((tr("Disk size in the header").into(), size_text(paragraphs * 16)));
    if (len.saturating_sub(16)) < paragraphs * 16 {
        out.push((tr("Cut short").into(), tr("The file is shorter than its header says").into()));
    }
}

/// A FAT disk's boot sector, and the free clusters its FAT counts.
fn fat(source: &dyn Source, head: &[u8], out: &mut Rows) {
    if head.len() < 512 {
        return;
    }
    let word = |at: usize| u64::from(u16::from_le_bytes([head[at], head[at + 1]]));
    let (bps, spc, reserved, fats, root_entries) = (word(11), u64::from(head[13]), word(14), u64::from(head[16]), word(17));
    let total = if word(19) != 0 { word(19) } else { u64::from(u32::from_le_bytes([head[32], head[33], head[34], head[35]])) };
    let fat_size = if word(22) != 0 { word(22) } else { u64::from(u32::from_le_bytes([head[36], head[37], head[38], head[39]])) };
    if !matches!(bps, 512 | 1024 | 2048 | 4096) || spc == 0 || !spc.is_power_of_two() || reserved == 0 || !(1..=2).contains(&fats) || total == 0 || fat_size == 0 || !matches!(head[0], 0xEB | 0xE9) {
        return;
    }
    let root_sectors = (root_entries * 32).div_ceil(bps);
    let data_start = reserved + fats * fat_size + root_sectors;
    if total <= data_start {
        return;
    }
    let clusters = (total - data_start) / spc;
    let width = if clusters < 4085 {
        12
    } else if clusters < 65_525 {
        16
    } else {
        32
    };
    out.push((tr("File system").into(), format!("FAT{width}")));
    let oem: String = head[3..11].iter().filter(|b| (0x20..0x7F).contains(*b)).map(|b| char::from(*b)).collect();
    if !oem.trim().is_empty() {
        out.push((tr("Made by").into(), oem.trim().to_string()));
    }
    let ext = if width == 32 { 64 } else { 36 };
    if head.len() > ext + 26 && head[ext + 2] == 0x29 {
        let label: String = head[ext + 7..ext + 18].iter().map(|b| if (0x20..0x7F).contains(b) { char::from(*b) } else { ' ' }).collect();
        if !label.trim().is_empty() && label.trim() != "NO NAME" {
            out.push((tr("Volume label").into(), label.trim().to_string()));
        }
        out.push((tr("Volume serial").into(), format!("{:04X}-{:04X}", u16::from_le_bytes([head[ext + 5], head[ext + 6]]), u16::from_le_bytes([head[ext + 3], head[ext + 4]]))));
    }
    out.push((tr("Sectors").into(), tf!("{} of {} bytes ({})", grouped(total as usize), bps, size_text(total * bps))));
    let (per_track, heads) = (word(24), word(26));
    if per_track > 0 && heads > 0 {
        out.push((tr("Geometry").into(), geometry(total / (per_track * heads), heads, &per_track.to_string(), bps)));
    }
    out.push((tr("Cluster size").into(), tf!("{} sector(s), {} bytes", spc, spc * bps)));
    out.push((tr("Media descriptor").into(), format!("0x{:02X}", head[21])));
    out.push((tr("Boot sector").into(), if head[510] == 0x55 && head[511] == 0xAA { tr("Has the boot signature (55 AA)").into() } else { tr("No boot signature (not a PC boot disk)").into() }));
    // Count the free clusters in the first FAT, as long as it's a size worth reading here.
    let fat_bytes = fat_size * bps;
    if fat_bytes > 8 * 1024 * 1024 {
        return;
    }
    let Ok(table) = source.read_vec(reserved * bps, fat_bytes as usize) else {
        out.push((tr("Free space").into(), tr("The FAT lies beyond the end of the file").into()));
        return;
    };
    let entry = |cluster: u64| -> u32 {
        match width {
            12 => {
                let at = (cluster * 3 / 2) as usize;
                let pair = u32::from(table.get(at).copied().unwrap_or(0)) | u32::from(table.get(at + 1).copied().unwrap_or(0)) << 8;
                if cluster.is_multiple_of(2) { pair & 0xFFF } else { pair >> 4 }
            }
            16 => table.get(cluster as usize * 2..cluster as usize * 2 + 2).map_or(1, |b| u32::from(u16::from_le_bytes([b[0], b[1]]))),
            _ => table.get(cluster as usize * 4..cluster as usize * 4 + 4).map_or(1, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & 0x0FFF_FFFF),
        }
    };
    let free = (2..2 + clusters).filter(|c| entry(*c) == 0).count() as u64;
    let used = clusters - free;
    out.push((tr("Clusters").into(), tf!("{} in all, {} used, {} free", grouped(clusters as usize), grouped(used as usize), grouped(free as usize))));
    out.push((tr("Free space").into(), size_text(free * spc * bps)));
}

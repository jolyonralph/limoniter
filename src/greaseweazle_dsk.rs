//! The 3-inch disks of the Spectrum +3, the Amstrad PCW and the Amstrad CPC, as `.dsk` files: CPCEMU's format,
//! which every emulator of those machines opens. `gw` reads and writes these disks as plain sectors, one after
//! another (its own `.dsk` is only that), so a read is turned into a DSK here, and a DSK is turned back into
//! plain sectors before it's written.
//!
//! A DSK (the "CPCEMU disk file" description on the CPCWiki) starts with 256 bytes: "MV - CPCEMU Disk-File\r\n
//! Disk-Info\r\n" or "EXTENDED CPC DSK File\r\nDisk-Info\r\n", the maker at &22, the number of tracks at &30 and
//! of sides at &31, then each track's size, one for all (&32, two bytes) or, in the extended kind, one for each
//! track in 256s (from &34). Each track is a 256-byte "Track-Info\r\n" header, with its track and side at &10,
//! the sector size code at &14, the number of sectors at &15, the gap at &16 and the filler at &17, and from &18
//! eight bytes for each sector (its C, H, R and N, two status bytes, and in the extended kind its length), then
//! the sectors in that order.

use std::path::{Path, PathBuf};

/// How one of these disks is laid out: tracks, sides, sectors on a track and the first sector's number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Layout {
    pub tracks: usize,
    pub sides: usize,
    pub sectors: usize,
    pub first: u8,
}

const SECTOR: usize = 512;

/// The layout of a format kept as a DSK, or None for any other.
pub fn layout(format: &str) -> Option<Layout> {
    match format {
        "zx.3dos.ss40" => Some(Layout { tracks: 40, sides: 1, sectors: 9, first: 1 }),
        "zx.3dos.ds80" => Some(Layout { tracks: 80, sides: 2, sectors: 9, first: 1 }),
        "amstrad.cpc.data" => Some(Layout { tracks: 40, sides: 1, sectors: 9, first: 0xC1 }),
        "amstrad.cpc.system" => Some(Layout { tracks: 40, sides: 1, sectors: 9, first: 0x41 }),
        _ => None,
    }
}

/// Whether a file is to be a DSK, by its ending.
pub fn is_dsk(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dsk"))
}

/// Where `gw` reads to, or writes from, the plain sectors of a DSK.
pub fn sectors_file(dsk: &Path) -> PathBuf {
    dsk.with_extension("sectors.img")
}

/// Plain sectors, track by track (side 0, then side 1, of each), as a DSK. A read of only some tracks is shorter:
/// it has the tracks there are.
pub fn from_sectors(sectors: &[u8], layout: Layout) -> Result<Vec<u8>, String> {
    let track = layout.sectors * SECTOR;
    if sectors.is_empty() || !sectors.len().is_multiple_of(track * layout.sides) {
        return Err(crate::i18n::tf!("What gw read ({} bytes) isn't whole tracks of this kind of disk.", sectors.len()));
    }
    let tracks = sectors.len() / (track * layout.sides);
    let mut out = b"MV - CPCEMU Disk-File\r\nDisk-Info\r\n".to_vec();
    out.extend(b"Limoniter     ");
    out.resize(0x30, 0);
    out.extend([u8::try_from(tracks).unwrap_or(u8::MAX), u8::try_from(layout.sides).unwrap_or(1)]);
    out.extend(u16::try_from(256 + track).unwrap_or(u16::MAX).to_le_bytes());
    out.resize(256, 0);
    for (number, data) in sectors.chunks(track).enumerate() {
        let (cylinder, side) = ((number / layout.sides) as u8, (number % layout.sides) as u8);
        let mut header = b"Track-Info\r\n".to_vec();
        header.resize(0x10, 0);
        // Its number and side, 512-byte sectors (size code 2), how many, the gap and the filler.
        header.extend([cylinder, side, 0, 0, 2, layout.sectors as u8, 0x4E, 0xE5]);
        for id in 0..layout.sectors as u8 {
            header.extend([cylinder, side, layout.first + id, 2, 0, 0, 0, 0]);
        }
        header.resize(256, 0);
        out.extend(header);
        out.extend(data);
    }
    Ok(out)
}

/// A DSK as plain sectors, for writing to a disk of this layout. Every sector must be there, the usual size, once:
/// a DSK of a copy-protected disk can't be written this way.
pub fn to_sectors(dsk: &[u8], layout: Layout) -> Result<Vec<u8>, String> {
    let extended = dsk.starts_with(b"EXTENDED CPC DSK");
    if !extended && !dsk.starts_with(b"MV - CPC") || dsk.len() < 256 {
        return Err(crate::i18n::tr("This isn't a DSK file: it doesn't start as one.").to_string());
    }
    let (tracks, sides) = (usize::from(dsk[0x30]), usize::from(dsk[0x31]).max(1));
    if sides != layout.sides {
        return Err(crate::i18n::tf!("This DSK has {sides} sides, and the kind of disk chosen has {}.", layout.sides));
    }
    let size = |n: usize| if extended { usize::from(dsk.get(0x34 + n).copied().unwrap_or(0)) * 256 } else { usize::from(u16::from_le_bytes([dsk[0x32], dsk[0x33]])) };
    let mut out = Vec::with_capacity(layout.tracks * sides * layout.sectors * SECTOR);
    let mut at = 256;
    for n in 0..(tracks * sides).min(layout.tracks * sides) {
        let length = size(n);
        let (cylinder, side) = (n / sides, n % sides);
        let unwritable = || crate::i18n::tf!("Track {cylinder}, side {side} of this DSK isn't laid out as an ordinary disk of this kind (it may be copy protected), so it can't be written as one. Write a raw copy (.scp) of it instead.");
        if length == 0 {
            // An extended DSK leaves out a track that was never formatted.
            out.extend(std::iter::repeat_n(0xE5, layout.sectors * SECTOR));
            continue;
        }
        let block = dsk.get(at..at + length).ok_or_else(|| crate::i18n::tr("This DSK file is cut short.").to_string())?;
        at += length;
        if !block.starts_with(b"Track-Info") {
            return Err(unwritable());
        }
        let count = usize::from(block[0x15]);
        let mut found: Vec<Option<&[u8]>> = vec![None; layout.sectors];
        let mut data = 0x100;
        for s in 0..count {
            let info = block.get(0x18 + s * 8..0x20 + s * 8).ok_or_else(unwritable)?;
            let length = if extended { usize::from(u16::from_le_bytes([info[6], info[7]])) } else { 128 << (info[3] & 7) };
            let bytes = block.get(data..data + length).ok_or_else(unwritable)?;
            data += length;
            let slot = usize::from(info[2].wrapping_sub(layout.first));
            if info[3] != 2 || length != SECTOR || slot >= layout.sectors || found[slot].replace(bytes).is_some() {
                return Err(unwritable());
            }
        }
        for sector in found {
            out.extend(sector.ok_or_else(unwritable)?);
        }
    }
    if out.len() != layout.tracks * sides * layout.sectors * SECTOR {
        return Err(crate::i18n::tf!("This DSK has {tracks} tracks, and the kind of disk chosen has {}.", layout.tracks));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i / SECTOR * 7 + i) as u8).collect()
    }

    #[test]
    fn each_layout_goes_to_a_dsk_and_back_unchanged() {
        for format in ["zx.3dos.ss40", "zx.3dos.ds80", "amstrad.cpc.data", "amstrad.cpc.system"] {
            let layout = layout(format).unwrap();
            let sectors = numbered(layout.tracks * layout.sides * layout.sectors * SECTOR);
            let dsk = from_sectors(&sectors, layout).unwrap();
            assert!(dsk.starts_with(b"MV - CPCEMU Disk-File\r\nDisk-Info\r\n"));
            assert_eq!(dsk.len(), 256 + layout.tracks * layout.sides * (256 + layout.sectors * SECTOR));
            assert_eq!(to_sectors(&dsk, layout).unwrap(), sectors, "{format}");
        }
        assert!(layout("ibm.1440").is_none());
    }

    #[test]
    fn a_cpc_disk_read_is_one_limoniter_opens_and_lists() {
        let blank = crate::cpc_run::blank_data_disk();
        let layout = layout("amstrad.cpc.data").unwrap();
        let sectors = to_sectors(&blank, layout).unwrap();
        let dsk = from_sectors(&sectors, layout).unwrap();
        assert_eq!(dsk, blank, "the same bytes as Limoniter's own blank disk");
        let dir = std::env::temp_dir().join(format!("limoniter-dsk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("disk.dsk");
        std::fs::write(&path, &dsk).unwrap();
        let volume = crate::media::open_file(&path).unwrap();
        assert!(volume.describe().contains("Amstrad CPC"), "{}", volume.describe());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_extended_dsk_with_sectors_out_of_order_is_written_in_order() {
        let layout = layout("zx.3dos.ss40").unwrap();
        let sectors = numbered(layout.tracks * layout.sectors * SECTOR);
        let mut dsk = b"EXTENDED CPC DSK File\r\nDisk-Info\r\n".to_vec();
        dsk.resize(0x30, 0);
        dsk.extend([40, 1, 0, 0]);
        dsk.extend(std::iter::repeat_n(((256 + 9 * SECTOR) / 256) as u8, 40));
        dsk.resize(256, 0);
        // Sectors interleaved on the track, as the +3 formats them: 1, 6, 2, 7, 3, 8, 4, 9, 5.
        let order = [1u8, 6, 2, 7, 3, 8, 4, 9, 5];
        for (cylinder, track) in sectors.chunks(9 * SECTOR).enumerate() {
            let mut header = b"Track-Info\r\n".to_vec();
            header.resize(0x10, 0);
            header.extend([cylinder as u8, 0, 0, 0, 2, 9, 0x4E, 0xE5]);
            for id in order {
                header.extend([cylinder as u8, 0, id, 2, 0, 0, 0, 2]);
            }
            header.resize(256, 0);
            dsk.extend(header);
            for id in order {
                let at = usize::from(id - 1) * SECTOR;
                dsk.extend(&track[at..at + SECTOR]);
            }
        }
        assert_eq!(to_sectors(&dsk, layout).unwrap(), sectors);
        // A sector twice, as copy protection does: refused, and said why.
        let second = 256 + 0x18 + 8 + 2;
        dsk[second] = 1;
        assert!(to_sectors(&dsk, layout).unwrap_err().contains("copy protected"));
        assert!(to_sectors(b"not a disk at all", layout).is_err());
        assert!(to_sectors(&dsk, self::layout("zx.3dos.ds80").unwrap()).unwrap_err().contains("sides"));
    }

    #[test]
    fn a_read_of_some_tracks_is_kept_and_a_broken_one_is_said() {
        let layout = layout("zx.3dos.ss40").unwrap();
        let dsk = from_sectors(&numbered(3 * 9 * SECTOR), layout).unwrap();
        assert_eq!(dsk[0x30], 3);
        assert!(from_sectors(&numbered(100), layout).is_err());
        assert!(from_sectors(&[], layout).is_err());
    }
}

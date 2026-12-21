//! Commodore disk images, as the 1541, 1571 and 1581 drives lay out their disks (D64, D71, D81), and T64 tape
//! archives. A file is a chain of 256-byte sectors, each starting with the track and sector of the next; names are
//! PETSCII, shown here through the Character table's PETSCII set and opened with an ending for their type.

use super::{Entry, Source, Volume, tidy_name};
use crate::charset;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    D64,
    D71,
    D81,
}

pub struct Disk {
    source: Arc<dyn Source>,
    kind: Kind,
    name: String,
    id: String,
    tracks: u8,
}

/// The sectors on a 1541 track: 21 to track 17, 19 to 24, 18 to 30, then 17.
fn sectors_1541(track: u8) -> u64 {
    match track {
        1..=17 => 21,
        18..=24 => 19,
        25..=30 => 18,
        _ => 17,
    }
}

const FILE_TYPES: [&str; 8] = ["DEL", "SEQ", "PRG", "USR", "REL", "CBM", "DIR", "???"];

/// PETSCII as shown in a directory: the capitals and graphics set, with the padding (shifted space, 0xA0) taken off.
pub(super) fn petscii_name(bytes: &[u8]) -> String {
    let set = charset::known("petscii-c64");
    let end = bytes.iter().position(|b| *b == 0xA0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|b| set.entry(0, *b).and_then(|e| e.unicode).filter(|c| !c.is_control()).unwrap_or('?')).collect()
}

impl Disk {
    pub fn open(source: Arc<dyn Source>, kind: Kind) -> Result<Self, String> {
        let len = source.len();
        let tracks = match kind {
            Kind::D64 if len >= 196_608 => 40,
            Kind::D64 => 35,
            Kind::D71 => 70,
            Kind::D81 => 80,
        };
        let mut disk = Self { source, kind, name: String::new(), id: String::new(), tracks };
        let (header, name_at) = match kind {
            Kind::D81 => (disk.sector(40, 0)?, 0x04),
            _ => (disk.sector(18, 0)?, 0x90),
        };
        disk.name = petscii_name(&header[name_at..name_at + 16]);
        // The disk's ID, then its DOS type ("2A", or "3D" on the 1581), with a padding byte between them.
        disk.id = format!("{} {}", petscii_name(&header[name_at + 18..name_at + 20]), petscii_name(&header[name_at + 21..name_at + 23]));
        Ok(disk)
    }

    fn offset(&self, track: u8, sector: u8) -> Option<u64> {
        if track == 0 || track > self.tracks {
            return None;
        }
        let sector = u64::from(sector);
        match self.kind {
            Kind::D81 => (sector < 40).then(|| (u64::from(track - 1) * 40 + sector) * 256),
            _ => {
                // The 1571's second side repeats the first's layout, after all 35 of its tracks.
                let (side, t) = if track > 35 && self.kind == Kind::D71 { (683, track - 35) } else { (0, track) };
                if sector >= sectors_1541(t) {
                    return None;
                }
                let before: u64 = (1..t).map(sectors_1541).sum();
                Some((side + before + sector) * 256)
            }
        }
    }

    fn sector(&self, track: u8, sector: u8) -> Result<Vec<u8>, String> {
        let at = self.offset(track, sector).ok_or_else(|| crate::i18n::tf!("track {track} sector {sector} isn't on the disk"))?;
        self.source.read_vec(at, 256)
    }

    /// A chain of sectors' data: each holds 254 bytes after the link, and the last says how many of its own it uses.
    fn chain(&self, track: u8, sector: u8, limit: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let (mut t, mut s) = (track, sector);
        let mut seen = std::collections::HashSet::new();
        while t != 0 {
            if !seen.insert((t, s)) || out.len() > limit {
                return Err(crate::i18n::tr("The file's chain of sectors loops back on itself.").into());
            }
            let data = self.sector(t, s)?;
            if data[0] == 0 {
                let used = usize::from(data[1]).max(1);
                out.extend_from_slice(&data[2..(used + 1).min(256)]);
                break;
            }
            out.extend_from_slice(&data[2..]);
            (t, s) = (data[0], data[1]);
        }
        Ok(out)
    }
}

impl Disk {
    /// The sectors of a chain, as places in the image, however its data reads.
    fn chain_places(&self, track: u8, sector: u8, out: &mut Vec<(u64, u64)>) {
        let (mut t, mut s) = (track, sector);
        let mut seen = std::collections::HashSet::new();
        while t != 0 && seen.insert((t, s)) {
            let Some(at) = self.offset(t, s) else { break };
            out.push((at, 256));
            let Ok(data) = self.sector(t, s) else { break };
            (t, s) = (data[0], data[1]);
        }
    }
}

/// Marks a directory entry that is a GEOS VLIR file (in `Entry::extra`).
const GEOS_VLIR: u64 = 0x4745_4F53;

/// Whether a 32-byte directory entry is a GEOS file in the VLIR structure (its structure byte is 1, it has a GEOS
/// file type and an information sector).
fn is_geos_vlir(record: &[u8]) -> bool {
    record.len() >= 32 && record[23] == 1 && record[24] != 0 && record[21] != 0
}

impl Disk {
    /// A GEOS VLIR file as a CVT file, the form GEOS files travel in: the 30-byte directory entry and the
    /// "PRG formatted GEOS file" mark in a block of 254 bytes, the information sector without its link (254), a table with
    /// each record's block count and the used bytes of its last block (254), then the records, each padded to whole
    /// blocks. The records are what a document's pages are, so a reader can find them.
    fn geos_cvt(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        let (mut t, mut s) = (18u8, 1u8);
        if self.kind == Kind::D81 {
            (t, s) = (40, 3);
        }
        let mut dirent: Option<[u8; 30]> = None;
        let mut seen = std::collections::HashSet::new();
        'dir: while t != 0 && seen.insert((t, s)) {
            let data = self.sector(t, s)?;
            for record in data.as_chunks::<32>().0.iter() {
                if is_geos_vlir(record) && u64::from(record[3]) << 8 | u64::from(record[4]) == entry.location {
                    let mut d = [0u8; 30];
                    d.copy_from_slice(&record[2..32]);
                    dirent = Some(d);
                    break 'dir;
                }
            }
            (t, s) = (data[0], data[1]);
        }
        let dirent = dirent.ok_or_else(|| crate::i18n::tr("The directory entry of this GEOS file can't be found again.").to_string())?;
        let info = self.sector(dirent[19], dirent[20])?;
        let index = self.sector((entry.location >> 8) as u8, entry.location as u8)?;
        let mut head = vec![0u8; 254];
        head[..30].copy_from_slice(&dirent);
        let mark = b"PRG formatted GEOS file V1.0";
        head[30..30 + mark.len()].copy_from_slice(mark);
        let mut table = vec![0u8; 254];
        let mut records: Vec<u8> = Vec::new();
        for i in 0..127 {
            let (rt, rs) = (index[2 + 2 * i], index[3 + 2 * i]);
            if rt == 0 {
                // Track 0 and sector 255 is a record that exists and is empty; both are shown as an empty one here.
                if rs == 0xFF {
                    table[2 * i] = 0;
                    table[2 * i + 1] = 0xFF;
                }
                continue;
            }
            let data = self.chain(rt, rs, 4 * 1024 * 1024)?;
            let blocks = data.len().div_ceil(254);
            table[2 * i] = blocks.min(255) as u8;
            table[2 * i + 1] = (data.len() - (blocks.max(1) - 1) * 254 + 1).min(255) as u8;
            records.extend_from_slice(&data);
            records.resize(records.len().div_ceil(254) * 254, 0);
            if records.len() > 16 * 1024 * 1024 {
                return Err(crate::i18n::tr("This GEOS file is too big to read.").into());
            }
        }
        let mut out = head;
        out.extend_from_slice(&info[2..]);
        out.extend_from_slice(&table);
        out.extend_from_slice(&records);
        Ok(out)
    }
}

impl Volume for Disk {
    fn label(&self) -> Option<String> {
        Some(self.name.clone()).filter(|l| !l.is_empty())
    }

    fn describe(&self) -> String {
        let drive = match self.kind {
            Kind::D64 => "1541 disk (D64)",
            Kind::D71 => "1571 disk (D71)",
            Kind::D81 => "1581 disk (D81)",
        };
        format!("Commodore {drive} \u{B7} \"{}\" {}", self.name, self.id)
    }

    fn list(&self, dir: Option<&Entry>) -> Result<Vec<Entry>, String> {
        if dir.is_some() {
            return Ok(Vec::new());
        }
        let (mut t, mut s) = match self.kind {
            Kind::D81 => (40, 3),
            _ => (18, 1),
        };
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        while t != 0 && seen.insert((t, s)) {
            let data = self.sector(t, s)?;
            for record in data.as_chunks::<32>().0.iter() {
                let kind = record[2];
                // A scratched file has no type and isn't shown, as the drive doesn't show it.
                if kind & 0x07 == 0 && kind & 0x80 == 0 {
                    continue;
                }
                let name = petscii_name(&record[5..21]);
                let blocks = u64::from(u16::from_le_bytes([record[30], record[31]]));
                let type_name = FILE_TYPES[usize::from(kind & 0x07)];
                let mut entry = Entry::file(tidy_name(&name), blocks * 254, u64::from(record[3]) << 8 | u64::from(record[4]));
                entry.kind = format!("{type_name}{}{}", if kind & 0x80 == 0 { " (not closed)" } else { "" }, if kind & 0x40 != 0 { " (locked)" } else { "" });
                entry.detail = format!("{blocks} blocks");
                entry.open_name = format!("{}.{}", tidy_name(&name), type_name.to_lowercase());
                // A GEOS VLIR file's first sector is its index of records, not text: it's handed out as a CVT file.
                if is_geos_vlir(record) {
                    entry.extra = GEOS_VLIR;
                    entry.kind = format!("{} (GEOS)", entry.kind);
                    entry.open_name = format!("{}.cvt", tidy_name(&name));
                }
                out.push(entry);
            }
            (t, s) = (data[0], data[1]);
        }
        Ok(out)
    }

    fn read(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        // A DEL entry is a scratched file or, on many disks, a line of directory art: it has no file to read.
        if entry.kind.starts_with("DEL") {
            return Err(crate::i18n::tr("A DEL entry holds no file: on this disk it's part of the directory's own layout.").into());
        }
        if entry.extra == GEOS_VLIR {
            return self.geos_cvt(entry);
        }
        self.chain((entry.location >> 8) as u8, entry.location as u8, 16 * 1024 * 1024)
    }

    fn notes(&self) -> Vec<String> {
        vec![crate::i18n::tr("Sizes are the directory's, in 254-byte blocks; a file opened has its exact length.").into()]
    }

    fn extents(&self, entry: &Entry) -> Option<Vec<(u64, u64)>> {
        let (t, s) = ((entry.location >> 8) as u8, entry.location as u8);
        let mut out = Vec::new();
        if entry.extra == GEOS_VLIR {
            // The index of records, then each record's chain.
            let index = self.sector(t, s).ok()?;
            out.extend(self.offset(t, s).map(|at| (at, 256)));
            for i in 0..127 {
                if index[2 + 2 * i] != 0 {
                    self.chain_places(index[2 + 2 * i], index[3 + 2 * i], &mut out);
                }
            }
        } else if !entry.kind.starts_with("DEL") {
            self.chain_places(t, s, &mut out);
        }
        Some(out)
    }

    fn structure(&self) -> Vec<(String, Vec<(u64, u64)>)> {
        let at = |t: u8, s: u8| self.offset(t, s).map(|at| (at, 256));
        let (bam, (t, s)) = match self.kind {
            Kind::D81 => ([at(40, 0), at(40, 1), at(40, 2)].into_iter().flatten().collect::<Vec<_>>(), (40, 3)),
            Kind::D71 => ([at(18, 0), at(53, 0)].into_iter().flatten().collect(), (18, 1)),
            Kind::D64 => (at(18, 0).into_iter().collect(), (18, 1)),
        };
        let mut directory = Vec::new();
        self.chain_places(t, s, &mut directory);
        vec![(crate::i18n::tr("header and block map").to_string(), bam), (crate::i18n::tr("directory").to_string(), directory)]
    }
}

/// A T64 tape archive: a 64-byte header, then 32-byte entries giving each file's load address and offset.
pub struct Tape {
    source: Arc<dyn Source>,
    name: String,
    entries: Vec<Entry>,
}

impl Tape {
    pub fn open(source: Arc<dyn Source>) -> Result<Self, String> {
        let head = source.read_vec(0, 64.min(source.len() as usize))?;
        if head.len() < 64 {
            return Err(crate::i18n::tr("The T64 header is cut short.").into());
        }
        let count = usize::from(u16::from_le_bytes([head[34], head[35]])).clamp(1, 1000);
        let name = String::from_utf8_lossy(&head[40..64]).trim_end_matches(['\0', ' ']).to_string();
        let table = source.read_vec(64, (count * 32).min(source.len().saturating_sub(64) as usize))?;
        let mut records: Vec<(u64, u16, u16, String, u8)> = table
            .as_chunks::<32>().0.iter()
            .filter(|r| r[0] != 0)
            .map(|r| {
                let start = u16::from_le_bytes([r[2], r[3]]);
                let end = u16::from_le_bytes([r[4], r[5]]);
                let offset = u64::from(u32::from_le_bytes([r[8], r[9], r[10], r[11]]));
                (offset, start, end, petscii_name(&r[16..32]).trim_end().to_string(), r[1])
            })
            .collect();
        // Many T64 files give a wrong end address, so a file also ends where the next one starts, or at the end.
        let mut offsets: Vec<u64> = records.iter().map(|r| r.0).chain(std::iter::once(source.len())).collect();
        offsets.sort_unstable();
        records.sort_by_key(|r| r.0);
        let entries = records
            .into_iter()
            .map(|(offset, start, end, name, kind)| {
                let next = offsets.iter().copied().find(|o| *o > offset).unwrap_or(source.len());
                let length = u64::from(end.wrapping_sub(start)).min(next.saturating_sub(offset));
                let mut entry = Entry::file(tidy_name(&name), length + 2, offset);
                entry.extra = u64::from(start);
                entry.kind = if kind == 0x82 || kind == 1 { "PRG".into() } else { format!("type {kind:02X}") };
                entry.detail = format!("loads at ${start:04X}");
                entry.open_name = format!("{}.prg", tidy_name(&name));
                entry
            })
            .collect();
        Ok(Self { source, name, entries })
    }
}

impl Volume for Tape {
    fn describe(&self) -> String {
        crate::i18n::tf!("Commodore tape archive (T64) \u{B7} {}", if self.name.is_empty() { "no name" } else { &self.name })
    }

    fn list(&self, dir: Option<&Entry>) -> Result<Vec<Entry>, String> {
        Ok(if dir.is_some() { Vec::new() } else { self.entries.clone() })
    }

    /// A file is given back as a PRG, its load address first, as the machine would save it.
    fn read(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        let mut out = (entry.extra as u16).to_le_bytes().to_vec();
        out.extend(self.source.read_vec(entry.location, (entry.size - 2) as usize)?);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{find, fixture, names, volume};

    const HELLO: [u8; 14] = [0x01, 0x08, 0x0B, 0x08, 0x0A, 0x00, 0x99, 0x22, 0x48, 0x49, 0x22, 0x00, 0x00, 0x00];

    #[test]
    fn commodore_disks_list_as_the_drive_does_and_give_back_exact_files() {
        for (name, describe) in [("test.d64", "Commodore 1541 disk (D64) \u{B7} \"TEST DISK\" AB 2A"), ("test.d71", "Commodore 1571 disk (D71) \u{B7} \"DOUBLE\" CD 2A"), ("test.d81", "Commodore 1581 disk (D81) \u{B7} \"BIG DISK\" EF 3D")] {
            let disk = volume(name);
            assert_eq!(disk.describe(), describe, "{name}");
            let top = disk.list(None).unwrap();
            let hello = find(&top, "HELLO");
            assert_eq!((hello.kind.as_str(), hello.open_name.as_str()), ("PRG", "HELLO.prg"));
            assert_eq!(disk.read(hello).unwrap(), HELLO, "{name}: c1541 wrote these bytes");
        }
        let disk = volume("test.d64");
        let top = disk.list(None).unwrap();
        assert_eq!(names(&top), ["HELLO", "NOTES"]);
        assert_eq!(disk.read(find(&top, "NOTES")).unwrap(), b"SEQUENTIAL DATA\r");
        assert_eq!(find(&top, "NOTES").kind, "SEQ");
    }

    /// A 1541 disk with one GEOS VLIR file built the way the drive keeps it: a directory entry, an information sector, an
    /// index of records and a chain of sectors for each record.
    fn disk_with_vlir(cvt: &[u8]) -> Vec<u8> {
        let offset = |t: usize, s: usize| (((1..t).map(|x| super::sectors_1541(x as u8) as usize).sum::<usize>()) + s) * 256;
        let mut d = vec![0u8; 174_848];
        d[offset(18, 0)] = 18;
        d[offset(18, 0) + 1] = 1;
        let mut next = (1usize, 0usize);
        let mut alloc = || {
            let here = next;
            next.1 += 1;
            if next.1 >= super::sectors_1541(next.0 as u8) as usize {
                next = (next.0 + 1, 0);
            }
            here
        };
        let info = alloc();
        d[offset(info.0, info.1) + 2..offset(info.0, info.1) + 256].copy_from_slice(&cvt[254..508]);
        let index = alloc();
        let table = &cvt[508..762];
        let mut at = 762;
        for i in 0..127 {
            let (blocks, last) = (usize::from(table[2 * i]), usize::from(table[2 * i + 1]));
            if blocks == 0 {
                continue;
            }
            let sectors: Vec<(usize, usize)> = (0..blocks).map(|_| alloc()).collect();
            let o = offset(index.0, index.1) + 2 + 2 * i;
            d[o] = sectors[0].0 as u8;
            d[o + 1] = sectors[0].1 as u8;
            for (k, (t, s)) in sectors.iter().enumerate() {
                let base = offset(*t, *s);
                if k + 1 < blocks {
                    d[base] = sectors[k + 1].0 as u8;
                    d[base + 1] = sectors[k + 1].1 as u8;
                    d[base + 2..base + 256].copy_from_slice(&cvt[at..at + 254]);
                } else {
                    d[base] = 0;
                    d[base + 1] = last as u8;
                    d[base + 2..base + 256].copy_from_slice(&cvt[at..at + 254]);
                }
                at += 254;
            }
        }
        let dir = offset(18, 1);
        d[dir + 2..dir + 32].copy_from_slice(&cvt[..30]);
        d[dir + 3] = index.0 as u8;
        d[dir + 4] = index.1 as u8;
        d[dir + 21] = info.0 as u8;
        d[dir + 22] = info.1 as u8;
        d
    }

    #[test]
    fn a_geos_vlir_file_comes_back_as_a_cvt_file_a_reader_can_use() {
        use super::super::Volume;
        let cvt = crate::legacy_docs::geowrite_sample();
        let mut image = disk_with_vlir(&cvt);
        // The directory entry's own fields, as GEOS writes them: the file's first sector is the index.
        let dir = (1..18).map(|x| super::sectors_1541(x as u8) as usize).sum::<usize>() * 256 + 256;
        image[dir + 2] = 0x83;
        image[dir + 5..dir + 21].copy_from_slice(&cvt[3..19]);
        let disk = super::Disk::open(std::sync::Arc::new(image), super::Kind::D64).unwrap();
        let top = disk.list(None).unwrap();
        assert_eq!(top.len(), 1);
        assert!(top[0].kind.contains("GEOS"), "{}", top[0].kind);
        assert!(top[0].open_name.ends_with(".cvt"));
        let back = disk.read(&top[0]).unwrap();
        assert_eq!(back.len(), cvt.len());
        assert_eq!(&back[254..], &cvt[254..], "the information block, the table and every record");
        assert_eq!(back[21], 1, "the directory entry says VLIR");
        assert_eq!(crate::legacy_docs::detect(&top[0].open_name, &back), Some(crate::legacy_docs::Kind::GeoWrite));
    }

    #[test]
    fn del_entries_are_listed_as_the_drive_lists_them_but_hold_no_file() {
        use super::super::{Entry, Volume};
        // Directory art: a closed DEL entry of 0 blocks, pointing at the directory track as such entries do.
        let mut bytes = crate::media::tests::fixture("test.d64");
        let entry_at = (357 + 1) * 256 + 64;
        bytes[entry_at + 2] = 0x80;
        bytes[entry_at + 3] = 18;
        bytes[entry_at + 4] = 1;
        bytes[entry_at + 5..entry_at + 21].copy_from_slice(&[0x60; 16]);
        let disk: Box<dyn Volume> = super::super::open(std::sync::Arc::new(bytes), "art.d64").unwrap();
        let top = disk.list(None).unwrap();
        let art: &Entry = &top[2];
        assert_eq!((art.kind.as_str(), art.size), ("DEL", 0));
        assert!(disk.read(art).unwrap_err().contains("DEL"));
    }

    #[test]
    fn a_tape_archive_gives_back_its_files_as_prgs() {
        let tape = volume("test.t64");
        assert!(tape.describe().contains("TEST TAPE"));
        let top = tape.list(None).unwrap();
        assert_eq!(tape.read(find(&top, "HELLO")).unwrap(), HELLO);
        assert!(fixture("test.t64").len() > 64);
    }
}

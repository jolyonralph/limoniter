//! Microsoft's compound files (they start D0 CF 11 E0 A1 B1 1A E1): a little disk inside a file, with sectors, a table
//! of which sector follows which, and a directory of named streams. Excel 5 to 2003 and Word 6 to 2003 keep their
//! documents in one. Written from Microsoft's published description ([MS-CFB]).
//!
//! Only what's needed to read a stream by its name is here. Every chain is followed for no more sectors than the file
//! has, so a damaged file whose chain goes round in a circle ends rather than hangs.

pub const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// The numbers from here up aren't sectors: the end of a chain, a free sector and so on.
const NOT_A_SECTOR: u32 = 0xFFFF_FFFA;

pub fn is_compound(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

struct Entry {
    name: String,
    /// 1 a folder ("storage"), 2 a stream, 5 the root.
    kind: u8,
    start: u32,
    size: u64,
}

pub struct Compound<'a> {
    bytes: &'a [u8],
    /// Sector sizes, as powers of two: the ordinary ones and the small ones inside the root's stream.
    shift: u32,
    mini_shift: u32,
    /// Streams smaller than this are kept in small sectors.
    cutoff: u64,
    table: Vec<u32>,
    mini_table: Vec<u32>,
    mini: Vec<u8>,
    entries: Vec<Entry>,
}

impl<'a> Compound<'a> {
    /// The file's tables and directory, or None if it isn't a compound file or its header makes no sense.
    pub fn open(bytes: &'a [u8]) -> Option<Compound<'a>> {
        if !is_compound(bytes) {
            return None;
        }
        let (shift, mini_shift) = (u32::from(word(bytes, 30)?), u32::from(word(bytes, 32)?));
        if !(7..=16).contains(&shift) || mini_shift >= shift || mini_shift < 2 {
            return None;
        }
        let mut file = Compound { bytes, shift, mini_shift, cutoff: u64::from(long(bytes, 56)?), table: Vec::new(), mini_table: Vec::new(), mini: Vec::new(), entries: Vec::new() };
        let most = file.most_sectors();
        // The sectors holding the table: the first 109 are listed in the header, any more in a chain of their own.
        let mut places: Vec<u32> = (0..109).filter_map(|i| long(bytes, 76 + 4 * i)).collect();
        let (mut next, per) = (long(bytes, 68)?, (1usize << shift) / 4);
        for _ in 0..most {
            let Some(sector) = file.sector(next) else { break };
            places.extend((0..per - 1).filter_map(|i| long(sector, 4 * i)));
            next = long(sector, 4 * (per - 1)).unwrap_or(NOT_A_SECTOR);
        }
        let mut table = Vec::new();
        for place in places.into_iter().filter(|p| *p < NOT_A_SECTOR).take(most) {
            // One that's missing still takes its place, so the ones after it keep theirs.
            match file.sector(place) {
                Some(sector) => table.extend((0..per).map(|i| long(sector, 4 * i).unwrap_or(NOT_A_SECTOR))),
                None => table.extend(std::iter::repeat_n(NOT_A_SECTOR, per)),
            }
        }
        file.table = table;
        file.mini_table = file.chain(long(bytes, 60)?, u64::MAX).as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        file.entries = file.chain(long(bytes, 48)?, u64::MAX).as_chunks::<128>().0.iter().filter_map(|e| entry(e)).collect();
        let root = file.entries.iter().find(|e| e.kind == 5)?;
        file.mini = file.chain(root.start, root.size);
        Some(file)
    }

    fn most_sectors(&self) -> usize {
        (self.bytes.len() >> self.shift) + 1
    }

    /// A sector's bytes. The header takes the first one's place, so sector 0 is the second. The last may be cut short.
    fn sector(&self, n: u32) -> Option<&'a [u8]> {
        if n >= NOT_A_SECTOR {
            return None;
        }
        let from = (n as usize).checked_add(1)?.checked_mul(1 << self.shift)?;
        self.bytes.get(from..(from + (1 << self.shift)).min(self.bytes.len()))
    }

    fn chain(&self, mut n: u32, size: u64) -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..self.most_sectors() {
            let Some(sector) = self.sector(n) else { break };
            out.extend_from_slice(sector);
            if out.len() as u64 >= size {
                break;
            }
            n = self.table.get(n as usize).copied().unwrap_or(NOT_A_SECTOR);
        }
        out.truncate(usize::try_from(size).unwrap_or(usize::MAX));
        out
    }

    fn mini_chain(&self, mut n: u32, size: u64) -> Vec<u8> {
        let (mut out, len) = (Vec::new(), 1usize << self.mini_shift);
        for _ in 0..=self.mini.len() / len {
            let Some(sector) = (n as usize).checked_mul(len).and_then(|from| self.mini.get(from..(from + len).min(self.mini.len()))) else { break };
            out.extend_from_slice(sector);
            if n >= NOT_A_SECTOR || out.len() as u64 >= size {
                break;
            }
            n = self.mini_table.get(n as usize).copied().unwrap_or(NOT_A_SECTOR);
        }
        out.truncate(usize::try_from(size).unwrap_or(usize::MAX));
        out
    }

    /// Whether there's a stream of this name (in any case), wherever in the file's folders it is.
    pub fn has(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.kind == 2 && e.name.eq_ignore_ascii_case(name))
    }

    /// The first stream of this name, as far as it can be read: a damaged file gives what's there. The document's own
    /// streams come before those of anything embedded in it.
    pub fn stream(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.entries.iter().find(|e| e.kind == 2 && e.name.eq_ignore_ascii_case(name))?;
        Some(if e.size < self.cutoff { self.mini_chain(e.start, e.size) } else { self.chain(e.start, e.size) })
    }
}

fn entry(bytes: &[u8]) -> Option<Entry> {
    let len = usize::from(word(bytes, 64)?);
    if !(2..=64).contains(&len) || !matches!(bytes[66], 1 | 2 | 5) {
        return None;
    }
    let units: Vec<u16> = bytes[..len - 2].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    // The size's upper half is only for files with big sectors; older writers left rubbish in it.
    Some(Entry { name: String::from_utf16_lossy(&units), kind: bytes[66], start: long(bytes, 116)?, size: u64::from(long(bytes, 120)?) })
}

/// A compound file holding these streams, for the tests of what's kept in one.
#[cfg(test)]
pub fn build(streams: &[(&str, Vec<u8>)]) -> Vec<u8> {
    const SECTOR: usize = 512;
    let mut sectors: Vec<u8> = Vec::new();
    let mut table: Vec<u32> = Vec::new();
    let mut add = |data: &[u8]| -> u32 {
        if data.is_empty() {
            return 0xFFFF_FFFE;
        }
        let first = table.len() as u32;
        let n = data.len().div_ceil(SECTOR);
        table.extend((1..n as u32).map(|i| first + i));
        table.push(0xFFFF_FFFE);
        sectors.extend_from_slice(data);
        sectors.resize(table.len() * SECTOR, 0);
        first
    };
    // Small streams go in 64-byte sectors in the root's own stream.
    let (mut mini, mut mini_table, mut starts): (Vec<u8>, Vec<u32>, Vec<u32>) = Default::default();
    for (_, data) in streams {
        starts.push(if data.len() >= 4096 {
            add(data)
        } else {
            let first = mini_table.len() as u32;
            let n = data.len().div_ceil(64).max(1);
            mini_table.extend((1..n as u32).map(|i| first + i));
            mini_table.push(0xFFFF_FFFE);
            mini.extend_from_slice(data);
            mini.resize(mini_table.len() * 64, 0);
            first
        });
    }
    let mini_start = add(&mini);
    let mini_count = mini_table.len().div_ceil(128);
    let mini_table_start = add(&mini_table.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>());
    let mut directory = Vec::new();
    let mut put = |name: &str, kind: u8, start: u32, size: usize| {
        let mut e = [0u8; 128];
        for (i, u) in name.encode_utf16().enumerate() {
            e[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
        e[64..66].copy_from_slice(&((name.len() as u16 + 1) * 2).to_le_bytes());
        e[66] = kind;
        e[116..120].copy_from_slice(&start.to_le_bytes());
        e[120..124].copy_from_slice(&(size as u32).to_le_bytes());
        directory.extend_from_slice(&e);
    };
    put("Root Entry", 5, mini_start, mini.len());
    for ((name, data), start) in streams.iter().zip(starts) {
        put(name, 2, start, data.len());
    }
    let directory_start = add(&directory);
    // The table lists its own sectors too.
    let mut count = 1;
    while (table.len() + count).div_ceil(128) > count {
        count += 1;
    }
    let table_start = table.len() as u32;
    table.extend(std::iter::repeat_n(0xFFFF_FFFD, count));
    table.resize(count * 128, 0xFFFF_FFFF);
    sectors.extend(table.iter().flat_map(|n| n.to_le_bytes()));
    let mut out = vec![0u8; SECTOR];
    out[..8].copy_from_slice(&MAGIC);
    let mut put = |at: usize, value: u32| out[at..at + 4].copy_from_slice(&value.to_le_bytes());
    put(24, 0x0003_003E);
    put(28, 0x0009_FFFE);
    put(32, 6);
    put(44, count as u32);
    put(48, directory_start);
    put(56, 4096);
    put(60, mini_table_start);
    put(64, mini_count as u32);
    put(68, 0xFFFF_FFFE);
    for i in 0..109 {
        put(76 + 4 * i, if i < count { table_start + i as u32 } else { 0xFFFF_FFFF });
    }
    out.extend_from_slice(&sectors);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_and_small_streams_come_out_whole() {
        let big: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let small: Vec<u8> = (0..700u32).map(|i| (i % 253) as u8).collect();
        let file = build(&[("Small", small.clone()), ("Workbook", big.clone()), ("Tiny", vec![1, 2, 3])]);
        let open = Compound::open(&file).unwrap();
        assert_eq!(open.stream("Workbook").unwrap(), big);
        assert_eq!(open.stream("small").unwrap(), small);
        assert_eq!(open.stream("Tiny").unwrap(), [1, 2, 3]);
        assert!(open.has("Tiny") && !open.has("Root Entry") && open.stream("Other").is_none());
        assert!(Compound::open(b"PK\x03\x04").is_none());
    }

    #[test]
    fn damage_and_circles_end() {
        let file = build(&[("Small", vec![5; 300]), ("Workbook", vec![9; 9000])]);
        for len in (0..file.len()).step_by(37) {
            if let Some(open) = Compound::open(&file[..len]) {
                let _ = (open.stream("Workbook"), open.stream("Small"));
            }
        }
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 8) as usize
        };
        for _ in 0..2000 {
            let mut bad = file.clone();
            for _ in 0..6 {
                let at = 24 + next() % (bad.len() - 24);
                bad[at] = next() as u8;
            }
            if let Some(open) = Compound::open(&bad) {
                assert!(open.stream("Workbook").is_none_or(|s| s.len() <= bad.len()));
                let _ = open.stream("Small");
            }
        }
    }
}

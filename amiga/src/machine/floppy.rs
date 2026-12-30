//! Floppy disks: their images, and the raw tracks a head sees. Two layouts are known: Commodore's, of eleven sectors to a
//! track, and the IBM PC's, of nine; a high-density disk has twice as many of either. What's written is raw too, and its
//! sectors are looked for in it as a program would, to be kept in the image.

use std::collections::BTreeMap;

const SECTOR: usize = 512;
/// What an extended ADF begins with.
const EXTENDED: &[u8] = b"UAE-1ADF";
/// An ordinary track in words, its gap included: as trackdisk writes it, and a PC's, which is 200 ms of them.
const AMIGA: usize = 6334;
const PC: usize = 6250;
/// What marks a sector's beginning: a pattern no data makes, since a clock bit is missing from it.
const SYNC: u16 = 0x4489;
/// Every other bit: the data's, or a half of them put where they are.
const HALF: u32 = 0x5555_5555;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Layout {
    Amiga,
    Pc,
}

#[derive(Clone, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Disk {
    image: Vec<u8>,
    pub layout: Layout,
    /// Sectors to a track.
    sectors: usize,
    /// Its tab's closed. What's put in from elsewhere is protected.
    pub writable: bool,
    /// Tracks written with something the image has no place for, as they were written.
    strange: BTreeMap<usize, Vec<u16>>,
    /// How many bits long the tracks of an extended ADF are that it has as they were read.
    lengths: BTreeMap<usize, usize>,
    changed: bool,
}

impl Disk {
    pub fn new(image: &[u8]) -> Result<Disk, String> {
        if image.starts_with(EXTENDED) {
            return Disk::extended(image).ok_or_else(|| "this extended ADF is cut short".into());
        }
        let length = image.len();
        let whole = |sectors: usize| length.is_multiple_of(sectors * SECTOR) && (160..=166).contains(&(length / (sectors * SECTOR)));
        let (layout, sectors) = match length {
            737_280 => (Layout::Pc, 9),
            1_474_560 => (Layout::Pc, 18),
            _ if whole(11) => (Layout::Amiga, 11),
            _ if whole(22) => (Layout::Amiga, 22),
            _ => return Err(format!("a floppy's image is 901,120 bytes long, or 1,802,240 for a high-density one, or a PC's 737,280 or 1,474,560, and this is {length}")),
        };
        Ok(Disk { image: image.to_vec(), layout, sectors, writable: false, strange: BTreeMap::new(), lengths: BTreeMap::new(), changed: false })
    }

    /// From an extended ADF, which has a track as AmigaDOS's sectors or as every bit that was read of it. For each
    /// there's a kind (1 for the bits) and the lengths, in bytes in the file and in bits; then they all follow.
    fn extended(file: &[u8]) -> Option<Disk> {
        let number = |at: usize| Some(u32::from_be_bytes(*file.get(at..)?.first_chunk()?) as usize);
        let tracks = number(8)? & 0xFFFF;
        let mut at = 12 + tracks * 12;
        let length = 11 * SECTOR;
        let mut image = vec![0; 160 * length];
        let (mut strange, mut lengths) = (BTreeMap::new(), BTreeMap::new());
        for n in 0..tracks {
            let [kind, bytes, bits] = [number(12 + n * 12)? & 0xFF, number(16 + n * 12)?, number(20 + n * 12)?];
            let body = file.get(at..at.checked_add(bytes)?)?;
            at += bytes;
            if kind == 1 {
                let words: Vec<u16> = body.chunks(2).map(|two| u16::from_be_bytes([two[0], two.get(1).copied().unwrap_or(0)])).collect();
                let bits = bits.min(words.len() * 16);
                // One with nothing on it is as good as one that isn't there.
                if bits > 0 {
                    lengths.insert(n, bits);
                    strange.insert(n, words);
                }
            } else if let Some(place) = image.get_mut(n * length..(n + 1) * length) {
                let whole = bytes.min(length);
                place[..whole].copy_from_slice(&body[..whole]);
            }
        }
        Some(Disk { image, layout: Layout::Amiga, sectors: 11, writable: false, strange, lengths, changed: false })
    }

    /// How many bits long a track is, if it isn't as many words as there are.
    pub fn bits(&self, n: usize) -> Option<usize> {
        self.lengths.get(&n).copied()
    }

    /// It's a high-density one.
    pub fn dense(&self) -> bool {
        self.sectors > 11
    }

    /// The image, if it's been written to since this last said so.
    pub fn written(&mut self) -> Option<&[u8]> {
        std::mem::take(&mut self.changed).then_some(&self.image)
    }

    pub fn image(&self) -> &[u8] {
        &self.image
    }

    /// How many of its tracks have what the image can't.
    pub fn strange(&self) -> usize {
        self.strange.len()
    }

    /// A track's words, as they go under the head.
    pub fn track(&self, n: usize) -> Vec<u16> {
        if let Some(words) = self.strange.get(&n) {
            return words.clone();
        }
        let length = self.sectors * SECTOR;
        let data = self.image.get(n * length..(n + 1) * length);
        let times = if self.dense() { 2 } else { 1 };
        match (self.layout, data) {
            (Layout::Amiga, Some(data)) => encode(n as u8, data),
            (Layout::Pc, Some(data)) => encode_pc(n, data),
            (_, None) => vec![0xAAAA; AMIGA * times],
        }
    }

    /// Keeps a track that's been written: its sectors, and the whole of it too if they aren't all there.
    pub fn keep(&mut self, n: usize, words: &[u16]) {
        self.lengths.remove(&n);
        let mut there = vec![false; self.sectors];
        let start = n * self.sectors * SECTOR;
        for (layout, sector, data) in sectors(n, words) {
            if layout != self.layout || sector >= self.sectors {
                continue;
            }
            if let Some(place) = self.image.get_mut(start + sector * SECTOR..start + (sector + 1) * SECTOR) {
                self.changed |= *place != *data;
                place.copy_from_slice(&data);
                there[sector] = true;
            }
        }
        if there.iter().all(|&is| is) {
            self.strange.remove(&n);
        } else {
            self.strange.insert(n, words.to_vec());
        }
    }
}

/// An Amiga track's words of MFM: eleven sectors, or twenty-two.
pub fn encode(track: u8, data: &[u8]) -> Vec<u16> {
    let sectors = data.len() / SECTOR;
    let track_words = AMIGA * (sectors / 11).max(1);
    let mut words = Vec::with_capacity(track_words);
    /// Each long's odd bits, then each one's even bits; the clock bits are put in after.
    fn split(longs: &[u32], words: &mut Vec<u16>) -> u32 {
        let halves = longs.iter().map(|l| l >> 1 & HALF).chain(longs.iter().map(|l| l & HALF));
        halves.fold(0, |sum, half| {
            words.extend([(half >> 16) as u16, half as u16]);
            sum ^ half
        })
    }
    for (n, sector) in data.as_chunks::<SECTOR>().0.iter().enumerate() {
        words.extend([0, 0, SYNC, SYNC]);
        let header = split(&[u32::from_be_bytes([0xFF, track, n as u8, (sectors - n) as u8])], &mut words);
        split(&[0; 4], &mut words);
        split(&[header], &mut words);
        let longs: Vec<u32> = sector.as_chunks().0.iter().map(|&bytes| u32::from_be_bytes(bytes)).collect();
        let sum = longs.iter().fold(0, |sum, l| sum ^ (l >> 1 & HALF) ^ (l & HALF));
        split(&[sum], &mut words);
        split(&longs, &mut words);
    }
    words.resize(track_words, 0);
    // A clock bit is a 1 between two data bits that are both 0. The sync words break the rule, which is their point.
    let mut last = words[track_words - 1] & 1;
    for word in &mut words {
        if *word != SYNC {
            *word = clocked(*word, last);
        }
        last = *word & 1;
    }
    words
}

/// Data bits with their clock bits, after a word that ended in `last`.
fn clocked(word: u16, last: u16) -> u16 {
    let before = word >> 1 | last << 15;
    word | !(word << 1 | before) & 0xAAAA
}

/// The check both parts of a PC's sector end in, begun with the three marks before it.
fn crc(bytes: impl IntoIterator<Item = u8>) -> u16 {
    [0xA1, 0xA1, 0xA1].into_iter().chain(bytes).fold(0xFFFF, |crc, byte| {
        (0..8).fold(crc ^ u16::from(byte) << 8, |crc: u16, _| crc << 1 ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 })
    })
}

/// A PC track's words of MFM: nine sectors, or eighteen, in order from the index.
fn encode_pc(track: usize, data: &[u8]) -> Vec<u16> {
    let dense = data.len() / SECTOR > 9;
    let (whole, gap) = if dense { (PC * 2, 108) } else { (PC, 80) };
    let mut words: Vec<u16> = Vec::with_capacity(whole);
    let mut byte = |byte: u8, times: usize| {
        for _ in 0..times {
            let spread = (0..8).fold(0u16, |word, bit| word | u16::from(byte >> bit & 1) << (bit * 2));
            let last = words.last().map_or(0, |word| word & 1);
            words.push(clocked(spread, last));
        }
    };
    byte(0x4E, 80);
    byte(0, 12);
    byte(0xC2, 3);
    byte(0xFC, 1);
    byte(0x4E, 50);
    let mut marks = Vec::new();
    let mut at = 80 + 12;
    marks.extend((at..at + 3).map(|at| (at, 0x5224)));
    at += 3 + 1 + 50;
    for (n, sector) in data.as_chunks::<SECTOR>().0.iter().enumerate() {
        let id = [0xFE, (track / 2) as u8, (track % 2) as u8, n as u8 + 1, 2];
        for (part, after) in [(&id[..], 22), (&[&[0xFB][..], sector].concat(), gap)] {
            byte(0, 12);
            byte(0xA1, 3);
            marks.extend((at + 12..at + 15).map(|at| (at, SYNC)));
            part.iter().chain(&crc(part.iter().copied()).to_be_bytes()).for_each(|&part| byte(part, 1));
            byte(0x4E, after);
            at += 12 + 3 + part.len() + 2 + after;
        }
    }
    byte(0x4E, whole - at);
    // The marks' words are the same as their bytes' but for the clock bit that's missing.
    for (at, mark) in marks {
        words[at] = mark;
    }
    words
}

/// The whole sectors found on a raw track, wherever on it each begins, whose checks are right and that say they're of
/// this track: the layout of each, which it is, and its bytes.
fn sectors(track: usize, words: &[u16]) -> Vec<(Layout, usize, Vec<u8>)> {
    let bits = words.len() * 16;
    // Sixteen bits from any of them on, round and round.
    let word = |at: usize| {
        let (n, by) = (at / 16 % words.len(), at % 16);
        ((u32::from(words[n]) << 16 | u32::from(words[(n + 1) % words.len()])) >> (16 - by)) as u16
    };
    let half = |at: usize| (u32::from(word(at)) << 16 | u32::from(word(at + 16))) & HALF;
    // A byte that has its clock bits in between.
    let byte = |at: usize| (0..8).fold(0u8, |byte, bit| byte | ((word(at) >> (bit * 2) & 1) as u8) << bit);
    let mut found = Vec::new();
    let mut id = None;
    // A little more than once round, as a PC sector's heading can be the last thing on a track and its data the first.
    for at in 0..bits + 64 * 16 {
        if word(at) != SYNC || word(at + 16) == SYNC {
            continue;
        }
        let (start, before) = (at + 16, |n: usize| word(at + bits - n * 16) == SYNC);
        if before(1) && before(2) {
            match byte(start) {
                0xFE => {
                    let part: Vec<u8> = (0..7).map(|n| byte(start + n * 16)).collect();
                    let whole = crc(part[..5].iter().copied()).to_be_bytes() == part[5..];
                    id = (whole && usize::from(part[1]) * 2 + usize::from(part[2]) == track && part[4] == 2).then(|| usize::from(part[3]));
                }
                0xF8..=0xFB => {
                    let part: Vec<u8> = (0..515).map(|n| byte(start + n * 16)).collect();
                    if crc(part[..513].iter().copied()).to_be_bytes() == part[513..]
                        && let Some(n) = id.take().filter(|n| *n > 0)
                    {
                        found.push((Layout::Pc, n - 1, part[1..513].to_vec()));
                    }
                }
                _ => {}
            }
        } else if before(1) {
            // Longs whose odd bits all come first, `count` of them.
            let long = |at: usize, count: usize| half(at) << 1 | half(at + count * 32);
            let sum = |at: usize, count: usize| (0..count).fold(0, |sum, n| sum ^ half(at + n * 32));
            let [kind, on, sector, _] = long(start, 1).to_be_bytes();
            let data = start + 14 * 32;
            if kind == 0xFF && usize::from(on) == track && sum(start, 10) == long(start + 10 * 32, 1) && sum(data, 256) == long(start + 12 * 32, 1) {
                found.push((Layout::Amiga, usize::from(sector), (0..128).flat_map(|n| long(data + n * 32, 128).to_be_bytes()).collect()));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(length: usize) -> Vec<u8> {
        (0..length).map(|i| (i * 13 + i / 512) as u8).collect()
    }

    #[test]
    fn what_a_track_says_is_what_was_on_it_wherever_it_begins() {
        assert_eq!(crc([0xFE, 0, 0, 1, 2]), 0xCA6F, "the first sector of every PC disk");
        for length in [901_120, 1_802_240, 737_280, 1_474_560] {
            let image = filled(length);
            let mut to = Disk::new(&vec![0; length]).unwrap();
            let from = Disk::new(&image).unwrap();
            for track in 0..160 {
                let words = from.track(track);
                // Turned by some bits, as one written from anywhere is.
                let by = track * 977 % (words.len() * 16);
                let turned: Vec<u16> = (0..words.len()).map(|n| (0..16).fold(0, |word, bit| {
                    let at = (n * 16 + bit + by) % (words.len() * 16);
                    word << 1 | words[at / 16] >> (15 - at % 16) & 1
                })).collect();
                to.keep(track, &turned);
            }
            assert!(to.strange() == 0 && to.image() == image, "{length}");
            assert!(to.written().is_some() && to.written().is_none());
        }
    }

    #[test]
    fn what_isnt_whole_or_isnt_its_own_kind_stays_on_the_disk_and_out_of_the_image() {
        let image = filled(901_120);
        let mut disk = Disk::new(&image).unwrap();
        let pc = Disk::new(&filled(737_280)).unwrap().track(3);
        disk.keep(3, &pc);
        assert_eq!((disk.strange(), disk.track(3) == pc, disk.written()), (1, true, None));
        // One sector spoilt: the ten others are kept.
        let mut spoilt = Disk::new(&vec![7; 901_120]).unwrap().track(3);
        spoilt[200] ^= 0x10;
        disk.keep(3, &spoilt);
        assert_eq!(disk.image()[33 * 512..34 * 512], image[33 * 512..34 * 512]);
        assert!(disk.image()[34 * 512..44 * 512].iter().all(|&byte| byte == 7));
        // Another track's sectors aren't this one's.
        disk.keep(4, &spoilt);
        assert_eq!(disk.image()[44 * 512..55 * 512], image[44 * 512..55 * 512]);
        assert!(Disk::new(&[0; 512]).is_err());
    }

    #[test]
    fn an_extended_adf_has_its_own_tracks_to_the_bit() {
        // AmigaDOS's sectors on the first track, and 21 bits of a game's own on the second.
        let mut file = b"UAE-1ADF\0\0\0\x02".to_vec();
        for (kind, bytes, bits) in [(0u32, 5632u32, 45_056u32), (1, 4, 21)] {
            file.extend([kind, bytes, bits].iter().flat_map(|n| n.to_be_bytes()));
        }
        file.extend(filled(5632));
        file.extend([0x44, 0x89, 0x55, 0x08]);
        let disk = Disk::new(&file).unwrap();
        assert!(disk.track(0) == encode(0, &filled(5632)) && disk.bits(0).is_none());
        assert_eq!((disk.track(1), disk.bits(1)), (vec![0x4489, 0x5508], Some(21)));
        assert!(Disk::new(&file[..file.len() - 1]).is_err());
    }
}

//! What a Mac's 400K and 800K floppies have on them: each track's sectors in Apple's group code, as the Mac's own
//! disk driver writes them, and back again. A track is kept as its cells, a bit each, so whatever the Mac writes there,
//! a disk it's formatting or a program's own odd format, stays as it was written.
//!
//! The layout is Inside Macintosh's and the Guide to the Macintosh Family Hardware's: an address mark (D5 AA 96) with the track,
//! the sector, the side and the format; then a data mark (D5 AA AD) with the sector's 12 tag bytes and 512 of data,
//! three bytes to four, mixed with three running sums that end the sector.

/// The 64 bytes that six bits can be written as: those with the top bit set, no more than one pair of zeros together, and at
/// least one pair of ones below the top bit, leaving out D5 and AA for the marks.
const CODES: [u8; 64] = [
    0x96, 0x97, 0x9A, 0x9B, 0x9D, 0x9E, 0x9F, 0xA6, 0xA7, 0xAB, 0xAC, 0xAD, 0xAE, 0xAF, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB9, 0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF,
    0xCB, 0xCD, 0xCE, 0xCF, 0xD3, 0xD6, 0xD7, 0xD9, 0xDA, 0xDB, 0xDC, 0xDD, 0xDE, 0xDF, 0xE5, 0xE6, 0xE7, 0xE9, 0xEA, 0xEB, 0xEC, 0xED, 0xEE, 0xEF, 0xF2, 0xF3, 0xF4,
    0xF5, 0xF6, 0xF7, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE, 0xFF,
];
pub const TAG: usize = 12;
const SECTOR: usize = TAG + 512;

/// The tracks on a side.
pub const CYLINDERS: usize = 80;
/// The revolutions a minute in each zone of 16 tracks, at which a track's cells pass at the same rate in all.
pub const RPM: [f64; 5] = [393.3807, 429.1723, 472.1435, 524.5672, 590.1098];
/// Cells that go by in a minute: one each 16 of the processor's clocks.
const CELLS_A_MINUTE: f64 = super::CLOCK as f64 / 16.0 * 60.0;

pub fn sectors_on(cylinder: usize) -> usize {
    12 - (cylinder / 16).min(4)
}

/// Where a track's first sector is in a disk image.
pub fn first_sector(cylinder: usize, side: usize, sides: usize) -> usize {
    let before: usize = (0..cylinder).map(sectors_on).sum();
    before * sides + side * sectors_on(cylinder)
}

/// A track's cells, round and round.
#[derive(Clone)]
pub struct Track {
    bits: Vec<u8>,
    pub cells: usize,
    /// Written to since its sectors were last taken from it.
    pub written: bool,
}

impl Track {
    fn empty(cylinder: usize) -> Track {
        let cells = (CELLS_A_MINUTE / RPM[(cylinder / 16).min(4)]) as usize;
        Track { bits: vec![0; cells.div_ceil(8)], cells, written: false }
    }

    #[inline]
    pub fn cell(&self, at: usize) -> bool {
        self.bits[at >> 3] >> (7 - (at & 7)) & 1 != 0
    }

    #[inline]
    pub fn set_cell(&mut self, at: usize, on: bool) {
        let bit = 0x80 >> (at & 7);
        if on {
            self.bits[at >> 3] |= bit;
        } else {
            self.bits[at >> 3] &= !bit;
        }
    }

    /// A track with its sectors on it, every other one in turn as the Mac lays them, so it has time to deal with one before the
    /// next comes by. `sectors` has each one's tags and data.
    pub fn format(cylinder: usize, side: usize, sides: usize, sectors: &[(&[u8], &[u8])]) -> Track {
        let mut track = Track::empty(cylinder);
        let count = sectors.len();
        let mut at = 0;
        let mut put = |track: &mut Track, byte: u8, bits: usize| {
            for n in 0..bits {
                if at < track.cells {
                    track.set_cell(at, n < 8 && byte >> (7 - n) & 1 != 0);
                    at += 1;
                }
            }
        };
        let format = if sides == 2 { 0x22 } else { 0x02 };
        for place in 0..count {
            let sector = if place % 2 == 0 { place / 2 } else { count.div_ceil(2) + place / 2 };
            // Bytes of ones with two zeros after them, which bring the reader into step.
            for _ in 0..35 {
                put(&mut track, 0xFF, 10);
            }
            let about = [(cylinder & 0x3F) as u8, sector as u8, (side as u8) << 5 | (cylinder >> 6) as u8, format];
            let check = about.iter().fold(0, |sum, b| sum ^ b);
            for byte in [0xD5, 0xAA, 0x96] {
                put(&mut track, byte, 8);
            }
            for six in about.iter().chain([&check]) {
                put(&mut track, CODES[usize::from(six & 0x3F)], 8);
            }
            for byte in [0xDE, 0xAA, 0xFF] {
                put(&mut track, byte, 8);
            }
            for _ in 0..8 {
                put(&mut track, 0xFF, 10);
            }
            for byte in [0xD5, 0xAA, 0xAD, CODES[sector & 0x3F]] {
                put(&mut track, byte, 8);
            }
            let (tags, data) = sectors[sector];
            for byte in encode(tags, data) {
                put(&mut track, byte, 8);
            }
            for byte in [0xDE, 0xAA, 0xFF] {
                put(&mut track, byte, 8);
            }
        }
        for _ in 0..track.cells / 10 {
            put(&mut track, 0xFF, 10);
        }
        track
    }

    /// The bytes as the disk controller would find them, a bit more than once round.
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.cells / 8 + 1000);
        let mut byte = 0u8;
        for n in 0..self.cells + 8000 {
            byte = byte << 1 | u8::from(self.cell(n % self.cells));
            if byte & 0x80 != 0 {
                bytes.push(byte);
                byte = 0;
            }
        }
        bytes
    }

    /// How many sides the disk was formatted with, as the track's first address mark has it.
    pub fn sides(&self) -> Option<usize> {
        let (bytes, back) = (self.bytes(), decoding());
        let mark = bytes.windows(8).find(|w| w[..3] == [0xD5, 0xAA, 0x96] && w[3..].iter().all(|b| back[usize::from(*b)] < 64))?;
        Some(if back[usize::from(mark[6])] & 0x20 != 0 { 2 } else { 1 })
    }

    /// Every sector that can be read on the track: its number, then its tags and data together.
    pub fn sectors(&self, cylinder: usize, side: usize) -> Vec<(usize, Vec<u8>)> {
        let (bytes, back) = (self.bytes(), decoding());
        let mut found: Vec<(usize, Vec<u8>)> = Vec::new();
        for at in 0..bytes.len().saturating_sub(8) {
            if bytes[at..at + 3] != [0xD5, 0xAA, 0x96] {
                continue;
            }
            let six = |n: usize| back[usize::from(bytes[at + 3 + n])];
            let (track, sector, high, format) = (six(0), six(1), six(2), six(3));
            let right = track ^ sector ^ high ^ format == six(4) && [track, sector, high, format].iter().all(|s| *s < 64);
            if !right || usize::from(track) | usize::from(high & 1) << 6 != cylinder || usize::from(high >> 5) != side {
                continue;
            }
            let Some(mark) = (at + 8..(at + 80).min(bytes.len().saturating_sub(4))).find(|n| bytes[*n..*n + 3] == [0xD5, 0xAA, 0xAD]) else { continue };
            if let Some(data) = bytes.get(mark + 4..).and_then(|rest| decode(rest, &back))
                && !found.iter().any(|(n, _)| *n == usize::from(sector))
            {
                found.push((usize::from(sector), data));
            }
        }
        found
    }
}

fn decoding() -> [u8; 256] {
    let mut back = [0xFF; 256];
    for (six, code) in CODES.iter().enumerate() {
        back[usize::from(*code)] = six as u8;
    }
    back
}

/// The three sums that go along with the bytes, each byte being mixed with one of them.
#[derive(Default)]
struct Sums {
    a: u32,
    b: u32,
    c: u32,
}

impl Sums {
    fn turn(&mut self) {
        self.c = (self.c & 0xFF) << 1;
        if self.c & 0x100 != 0 {
            self.c += 1;
        }
    }

    /// Adds a byte to a sum, with the carry from the last (which is the last sum's ninth bit).
    fn add(sum: &mut u32, from: &mut u32, byte: u8) {
        *sum += u32::from(byte);
        if *from & 0x100 != 0 {
            *sum += 1;
            *from &= 0xFF;
        }
    }
}

/// A sector's tags and data as the 703 bytes they're written as: 699 and the sums' four.
fn encode(tags: &[u8], data: &[u8]) -> Vec<u8> {
    let mut plain = [0u8; SECTOR + 1];
    plain[..TAG].copy_from_slice(&tags[..TAG]);
    plain[TAG..SECTOR].copy_from_slice(&data[..512]);
    let mut sums = Sums::default();
    let mut out = Vec::with_capacity(703);
    let mut put = |six: u8| out.push(CODES[usize::from(six & 0x3F)]);
    for (n, three) in plain.chunks(3).enumerate() {
        sums.turn();
        Sums::add(&mut sums.a, &mut sums.c, three[0]);
        let x = three[0] ^ sums.c as u8;
        Sums::add(&mut sums.b, &mut sums.a, three[1]);
        let y = three[1] ^ sums.a as u8;
        let last = n == SECTOR / 3;
        let z = if last {
            0
        } else {
            Sums::add(&mut sums.c, &mut sums.b, three[2]);
            three[2] ^ sums.b as u8
        };
        put((x & 0xC0) >> 2 | (y & 0xC0) >> 4 | (z & 0xC0) >> 6);
        put(x);
        put(y);
        if !last {
            put(z);
        }
    }
    let (a, b, c) = (sums.a as u8, sums.b as u8, sums.c as u8);
    put((a & 0xC0) >> 2 | (b & 0xC0) >> 4 | (c & 0xC0) >> 6);
    put(a);
    put(b);
    put(c);
    out
}

/// The same backwards: None if a byte isn't one of the code's or the sums are wrong.
fn decode(bytes: &[u8], back: &[u8; 256]) -> Option<Vec<u8>> {
    let six: Vec<u8> = bytes.get(..703)?.iter().map(|b| back[usize::from(*b)]).collect();
    if six.iter().any(|s| *s > 63) {
        return None;
    }
    let mut sums = Sums::default();
    let mut out = Vec::with_capacity(SECTOR + 1);
    for group in six[..699].chunks(4) {
        let high = group[0];
        sums.turn();
        let x = (group[1] | high << 2 & 0xC0) ^ sums.c as u8;
        Sums::add(&mut sums.a, &mut sums.c, x);
        let y = (group[2] | high << 4 & 0xC0) ^ sums.a as u8;
        Sums::add(&mut sums.b, &mut sums.a, y);
        out.extend([x, y]);
        if let Some(low) = group.get(3) {
            let z = (low | high << 6) ^ sums.b as u8;
            Sums::add(&mut sums.c, &mut sums.b, z);
            out.push(z);
        }
    }
    let high = six[699];
    let want = [six[700] | high << 2 & 0xC0, six[701] | high << 4 & 0xC0, six[702] | high << 6];
    (want == [sums.a as u8, sums.b as u8, sums.c as u8]).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_comes_back_as_it_went() {
        let data: Vec<u8> = (0..12 * 512u32).map(|n| ((n * 7919) >> 3) as u8).collect();
        let tags: Vec<u8> = (0..12 * 12u32).map(|n| (n * 31) as u8).collect();
        for (cylinder, side) in [(0, 0), (17, 1), (79, 1)] {
            let count = sectors_on(cylinder);
            let sectors: Vec<(&[u8], &[u8])> = (0..count).map(|n| (&tags[n * 12..n * 12 + 12], &data[n * 512..n * 512 + 512])).collect();
            let track = Track::format(cylinder, side, 2, &sectors);
            let mut back = track.sectors(cylinder, side);
            back.sort();
            assert_eq!(back.len(), count);
            for (n, bytes) in back {
                assert!(bytes[..12] == *sectors[n].0 && bytes[12..] == *sectors[n].1, "sector {n} of {cylinder}");
            }
            assert!(track.sectors(cylinder, 1 - side).is_empty(), "the other side's aren't taken for this one's");
        }
    }

    #[test]
    fn a_disk_has_800_sectors_a_side() {
        assert_eq!(first_sector(80, 0, 1), 800);
        assert_eq!(first_sector(80, 0, 2), 1600);
        assert_eq!(first_sector(16, 1, 2), 16 * 24 + 11);
    }
}

//! The tracks of a PC's kind of floppy, which a Mac with a SuperDrive reads too: 720K, and 1.4 MB. They're kept as the bytes the
//! controller gives and takes, those of a mark having a clock bit missing, which the ninth bit here says.

pub const K720: usize = 737_280;
pub const K1440: usize = 1_474_560;
/// The bytes that go by in a turn of a high density disk, at 500,000 bits a second and 300 turns a minute. The others have half.
const LENGTH: usize = 12_500;
pub const MARK: u16 = 0x100;

/// One more byte of a field's check, which begins with all ones.
pub fn check(sum: u16, byte: u8) -> u16 {
    (0..8).fold(sum ^ u16::from(byte) << 8, |sum, _| if sum & 0x8000 != 0 { sum << 1 ^ 0x1021 } else { sum << 1 })
}

#[derive(Clone)]
pub struct MfmTrack {
    pub bytes: Vec<u16>,
    pub written: bool,
}

/// A field with its marks before it and its check after.
fn field(kind: u8, data: &[u8], out: &mut Vec<u16>) {
    out.extend([0; 12]);
    out.extend([MARK | 0xA1; 3]);
    let sum = [0xA1, 0xA1, 0xA1, kind].iter().chain(data).fold(0xFFFF, |sum, byte| check(sum, *byte));
    out.push(u16::from(kind));
    out.extend(data.iter().map(|b| u16::from(*b)));
    out.extend(sum.to_be_bytes().map(u16::from));
}

impl MfmTrack {
    /// A track with nothing on it.
    pub fn blank(high: bool) -> MfmTrack {
        MfmTrack { bytes: vec![0x4E; if high { LENGTH } else { LENGTH / 2 }], written: false }
    }

    /// A track of these sectors, laid out as a PC does.
    pub fn format(cylinder: usize, side: usize, sectors: &[u8], high: bool) -> MfmTrack {
        let mut track = MfmTrack::blank(high);
        let mut out = vec![0x4E; 80];
        out.extend([0; 12]);
        out.extend([MARK | 0xC2; 3]);
        out.push(0xFC);
        out.extend([0x4E; 50]);
        for (n, sector) in sectors.as_chunks::<512>().0.iter().enumerate() {
            field(0xFE, &[cylinder as u8, side as u8, n as u8 + 1, 2], &mut out);
            out.extend([0x4E; 22]);
            field(0xFB, sector, &mut out);
            out.extend(std::iter::repeat_n(0x4E, if high { 101 } else { 80 }));
        }
        out.truncate(track.bytes.len());
        track.bytes[..out.len()].copy_from_slice(&out);
        track
    }

    /// The whole sectors that are on it, by their numbers from 0.
    pub fn sectors(&self) -> Vec<(usize, Vec<u8>)> {
        let count = self.bytes.len();
        let at = |n: usize| self.bytes[n % count];
        let mut found = Vec::new();
        let mut number = None;
        for n in 0..count {
            if (0..3).any(|k| at(n + k) != MARK | 0xA1) || at(n + 3) & MARK != 0 {
                continue;
            }
            let length = match at(n + 3) {
                0xFE => 4,
                0xFB => 512,
                _ => continue,
            };
            let bytes: Vec<u8> = (n..n + 4 + length + 2).map(|k| at(k) as u8).collect();
            if bytes.iter().fold(0xFFFF, |sum, byte| check(sum, *byte)) != 0 {
                continue;
            }
            if length == 4 {
                number = usize::from(bytes[6]).checked_sub(1);
            } else if let Some(number) = number.take() {
                found.push((number, bytes[4..516].to_vec()));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_gives_back_its_sectors() {
        for (high, count) in [(true, 18), (false, 9)] {
            let data: Vec<u8> = (0..count * 512).map(|n| (n * 7 / 3) as u8).collect();
            let mut track = MfmTrack::format(5, 1, &data, high);
            let sectors = track.sectors();
            assert!(sectors.len() == count && sectors.iter().all(|(n, bytes)| data[n * 512..][..512] == bytes[..]), "{} of {count}", sectors.len());
            // One that's been damaged isn't given.
            let at = track.bytes.iter().position(|b| *b == 0xFB).unwrap();
            track.bytes[at + 9] ^= 1;
            assert!(track.sectors().len() == count - 1);
        }
    }
}

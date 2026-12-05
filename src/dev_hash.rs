//! Tools, Developer, Hashes: MD5, SHA-1, SHA-256, SHA-512 and CRC-32 of bytes, as lower-case hexadecimal.
//! MD5 and CRC-32 are written here (they are short); the SHA family is from the crates already in use.

use sha2::{Digest, Sha256, Sha512};

/// The hashes this tool offers, in the order shown.
pub const KINDS: [Kind; 5] = [Kind::Md5, Kind::Sha1, Kind::Sha256, Kind::Sha512, Kind::Crc32];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Md5,
    Sha1,
    Sha256,
    Sha512,
    Crc32,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Md5 => "MD5",
            Kind::Sha1 => "SHA-1",
            Kind::Sha256 => "SHA-256",
            Kind::Sha512 => "SHA-512",
            Kind::Crc32 => "CRC-32",
        }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hash(kind: Kind, bytes: &[u8]) -> String {
    match kind {
        Kind::Md5 => hex(&md5(bytes)),
        Kind::Sha1 => hex(&sha1::Sha1::digest(bytes)),
        Kind::Sha256 => hex(&Sha256::digest(bytes)),
        Kind::Sha512 => hex(&Sha512::digest(bytes)),
        Kind::Crc32 => format!("{:08x}", crc32(bytes)),
    }
}

/// Which hash a pasted one is, by its length and letters, and whether it matches: the kind that it equals, if any.
pub fn matching(bytes_hashes: &[(Kind, String)], pasted: &str) -> Option<Kind> {
    let wanted = pasted.trim().trim_start_matches("0x").to_ascii_lowercase().replace([' ', ':'], "");
    if wanted.is_empty() {
        return None;
    }
    bytes_hashes.iter().find(|(_, h)| *h == wanted).map(|(k, _)| *k)
}

/// CRC-32 (the zlib, PNG and zip one: polynomial 0xEDB88320, reflected), fed a piece at a time.
pub struct Crc32(u32);

impl Crc32 {
    pub fn new() -> Crc32 {
        Crc32(!0)
    }
    pub fn update(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u32::from(*byte);
            for _ in 0..8 {
                self.0 = if self.0 & 1 != 0 { self.0 >> 1 ^ 0xEDB8_8320 } else { self.0 >> 1 };
            }
        }
    }
    pub fn finish(&self) -> u32 {
        !self.0
    }
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.update(bytes);
    crc.finish()
}

const MD5_SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16,
    23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

/// MD5 (RFC 1321), fed a piece at a time. Broken for security; it's here to compare with what other places print.
pub struct Md5 {
    state: [u32; 4],
    pending: Vec<u8>,
    length: u64,
    k: Vec<u32>,
}

impl Md5 {
    pub fn new() -> Md5 {
        Md5 { state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476], pending: Vec::new(), length: 0, k: (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4_294_967_296.0) as u32).collect() }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.length = self.length.wrapping_add(bytes.len() as u64);
        self.pending.extend_from_slice(bytes);
        let whole = self.pending.len() / 64 * 64;
        let blocks: Vec<u8> = self.pending.drain(..whole).collect();
        for block in blocks.chunks(64) {
            self.block(block);
        }
    }

    fn block(&mut self, block: &[u8]) {
        let m: Vec<u32> = block.chunks(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let [mut a, mut b, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a.wrapping_add(f).wrapping_add(self.k[i]).wrapping_add(m[g]).rotate_left(MD5_SHIFTS[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotated);
        }
        for (word, add) in self.state.iter_mut().zip([a, b, c, d]) {
            *word = word.wrapping_add(add);
        }
    }

    pub fn finish(mut self) -> [u8; 16] {
        let bits = self.length.wrapping_mul(8);
        let mut tail = vec![0x80];
        while (self.pending.len() + tail.len()) % 64 != 56 {
            tail.push(0);
        }
        tail.extend_from_slice(&bits.to_le_bytes());
        self.pending.extend_from_slice(&tail);
        let blocks = std::mem::take(&mut self.pending);
        for block in blocks.chunks(64) {
            self.block(block);
        }
        let mut out = [0u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }
}

pub fn md5(bytes: &[u8]) -> [u8; 16] {
    let mut md5 = Md5::new();
    md5.update(bytes);
    md5.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        assert_eq!(hash(Kind::Md5, b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hash(Kind::Md5, b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        assert_eq!(hash(Kind::Sha1, b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hash(Kind::Sha256, b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(hash(Kind::Sha512, b"abc").starts_with("ddaf35a193617aba"));
        assert_eq!(hash(Kind::Crc32, b"123456789"), "cbf43926");
        assert_eq!(hash(Kind::Crc32, b""), "00000000");
    }

    #[test]
    fn md5_over_block_boundaries() {
        let long = vec![b'a'; 1000];
        assert_eq!(hash(Kind::Md5, &long), "cabe45dcc9ae5b66ba86600cca6b8ba8");
        assert_eq!(hash(Kind::Md5, &long[..56]), "3b0c8ac703f828b04c6c197006d17218");
    }

    #[test]
    fn pieces_give_the_same_as_the_whole() {
        let data: Vec<u8> = (0..300u32).map(|i| (i * 7) as u8).collect();
        let mut md5 = Md5::new();
        let mut crc = Crc32::new();
        for piece in data.chunks(37) {
            md5.update(piece);
            crc.update(piece);
        }
        assert_eq!(md5.finish(), super::md5(&data));
        assert_eq!(crc.finish(), crc32(&data));
    }

    #[test]
    fn a_pasted_hash_is_found_whatever_its_case() {
        let all: Vec<_> = KINDS.iter().map(|k| (*k, hash(*k, b"abc"))).collect();
        assert_eq!(matching(&all, " BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD\n"), Some(Kind::Sha256));
        assert_eq!(matching(&all, "nope"), None);
    }
}

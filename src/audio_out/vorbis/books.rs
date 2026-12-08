//! Bit packing (least significant bit first, as Vorbis does it), codebooks with Huffman codes made from counts, and
//! how a codebook is written into the setup header (Vorbis I specification, section 3).

use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub struct Bits {
    pub bytes: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    pub fn new() -> Bits {
        Bits { bytes: Vec::new(), acc: 0, n: 0 }
    }

    /// The low `bits` bits of `value`, least significant first.
    pub fn put(&mut self, value: u64, bits: u32) {
        let mut value = value;
        let mut bits = bits;
        while bits > 0 {
            let take = bits.min(32);
            self.acc |= (value & ((1u64 << take) - 1)) << self.n;
            self.n += take;
            value >>= take;
            bits -= take;
            while self.n >= 8 {
                self.bytes.push(self.acc as u8);
                self.acc >>= 8;
                self.n -= 8;
            }
        }
    }

    /// A Huffman codeword: its first bit (the most significant of the code) goes first.
    pub fn put_code(&mut self, code: u32, len: u32) {
        for i in (0..len).rev() {
            self.put(u64::from((code >> i) & 1), 1);
        }
    }

    pub fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.bytes.push(self.acc as u8);
        }
        self.bytes
    }
}

/// The position of the highest set bit (ilog in the specification).
pub fn ilog(x: u32) -> u32 {
    32 - x.leading_zeros()
}

/// A codebook: `entries` codewords, and for the residue books a lattice of `levels` values to each of `dim` scalars.
pub struct Book {
    pub dim: usize,
    pub entries: usize,
    /// 0 for a book that only gives entry numbers.
    pub levels: usize,
    /// The step between lattice values.
    pub delta: f64,
    pub lengths: Vec<u8>,
    pub codes: Vec<u32>,
}

/// Code lengths for counts: Huffman's, with no length over 32 and each used entry given one.
fn lengths_from(counts: &[u64]) -> Vec<u8> {
    let used: Vec<usize> = (0..counts.len()).filter(|&i| counts[i] > 0).collect();
    let mut lengths = vec![0u8; counts.len()];
    if used.is_empty() {
        lengths[0] = 1;
        return lengths;
    }
    if used.len() == 1 {
        lengths[used[0]] = 1;
        return lengths;
    }
    let total: u64 = used.iter().map(|&i| counts[i]).sum();
    let mut floor = 0;
    loop {
        // Nodes: leaves first, then the joined ones, each with its parent.
        let mut parent: Vec<usize> = vec![usize::MAX; used.len()];
        let mut heap = BinaryHeap::new();
        for (leaf, &i) in used.iter().enumerate() {
            heap.push(Reverse((counts[i].max(floor), leaf)));
        }
        while heap.len() > 1 {
            let Reverse((a, x)) = heap.pop().unwrap();
            let Reverse((b, y)) = heap.pop().unwrap();
            let id = parent.len();
            parent.push(usize::MAX);
            parent[x] = id;
            parent[y] = id;
            heap.push(Reverse((a + b, id)));
        }
        let mut deepest = 0;
        for (leaf, &i) in used.iter().enumerate() {
            let mut depth = 0u32;
            let mut node = leaf;
            while parent[node] != usize::MAX {
                node = parent[node];
                depth += 1;
            }
            deepest = deepest.max(depth);
            lengths[i] = depth as u8;
        }
        if deepest <= 32 {
            return lengths;
        }
        floor = (total >> 24).max(floor * 2).max(1);
    }
}

/// The codewords the specification assigns: each used entry, in order, the lowest unused codeword of its length.
fn assign(lengths: &[u8]) -> Vec<u32> {
    // The free subtrees, each as (prefix, depth).
    let mut free: Vec<(u64, u32)> = vec![(0, 0)];
    let mut codes = vec![0u32; lengths.len()];
    for (entry, &len) in lengths.iter().enumerate() {
        if len == 0 {
            continue;
        }
        let l = u32::from(len);
        let pick = (0..free.len()).filter(|&i| free[i].1 <= l).min_by_key(|&i| free[i].0 << (32 - free[i].1));
        let Some(i) = pick else { continue };
        let (prefix, depth) = free.swap_remove(i);
        let code = prefix << (l - depth);
        for d in depth + 1..=l {
            free.push(((code >> (l - d)) | 1, d));
        }
        codes[entry] = code as u32;
    }
    codes
}

impl Book {
    /// A book of `entries` whose codes suit how often each is used; `levels` makes it a lattice book of that many
    /// values per scalar (entries must be levels to the power of dim).
    pub fn from_counts(counts: &[u64], dim: usize, levels: usize, delta: f64) -> Book {
        let lengths = lengths_from(counts);
        let codes = assign(&lengths);
        Book { dim, entries: counts.len(), levels, delta, lengths, codes }
    }

    pub fn put(&self, w: &mut Bits, entry: usize) {
        w.put_code(self.codes[entry], u32::from(self.lengths[entry]));
    }

    pub fn write_header(&self, w: &mut Bits) {
        w.put(0x56_43_42, 24);
        w.put(self.dim as u64, 16);
        w.put(self.entries as u64, 24);
        // Not ordered, sparse.
        w.put(0, 1);
        w.put(1, 1);
        for &l in &self.lengths {
            if l == 0 {
                w.put(0, 1);
            } else {
                w.put(1, 1);
                w.put(u64::from(l) - 1, 5);
            }
        }
        if self.levels == 0 {
            w.put(0, 4);
            return;
        }
        w.put(1, 4);
        let min = -(((self.levels - 1) / 2) as f64) * self.delta;
        w.put(u64::from(float32_pack(min)), 32);
        w.put(u64::from(float32_pack(self.delta)), 32);
        let bits = ilog((self.levels - 1) as u32).max(1);
        w.put(u64::from(bits) - 1, 4);
        w.put(0, 1);
        for v in 0..self.levels {
            w.put(v as u64, bits);
        }
    }

    /// The entry of a lattice vector of whole numbers.
    pub fn entry_of(&self, v: &[i32]) -> usize {
        let min = ((self.levels - 1) / 2) as i32;
        let mut e = 0;
        for &x in v.iter().rev() {
            e = e * self.levels + (x + min) as usize;
        }
        e
    }
}

/// A number as Vorbis packs floats: 21 bits of mantissa, 10 of exponent, a sign.
pub fn float32_pack(v: f64) -> u32 {
    if v == 0.0 {
        return 0;
    }
    let sign = if v < 0.0 { 0x8000_0000u32 } else { 0 };
    let a = v.abs();
    let exponent = a.log2().floor() as i32;
    let mantissa = (a / 2f64.powi(exponent - 20)).round() as u32;
    sign | (((exponent - 20 + 788) as u32) << 21) | (mantissa & 0x1F_FFFF)
}

/// What a packed float comes to once unpacked, as the decoder gets it.
pub fn float32_unpack(x: u32) -> f64 {
    let mantissa = f64::from(x & 0x1F_FFFF);
    let exponent = ((x & 0x7FE0_0000) >> 21) as i32;
    let v = mantissa * 2f64.powi(exponent - 788);
    if x & 0x8000_0000 != 0 { -v } else { v }
}

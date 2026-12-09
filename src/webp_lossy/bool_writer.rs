//! The boolean entropy coder of VP8 (RFC 6386, section 7): each bit is written with the probability, out of 256,
//! that it is a 0, and the coder spends close to the bit's real information on it. A carry that runs back into
//! bytes already written is added there, as the RFC's own encoder does.

pub(super) struct BoolWriter {
    out: Vec<u8>,
    /// The width of the interval still open, kept between 128 and 255 between bits.
    range: u32,
    /// The bottom of that interval; its top byte goes out once enough bits have been shifted in.
    bottom: u32,
    /// How many more shifts before the next byte is ready.
    bit_count: i32,
}

impl BoolWriter {
    pub(super) fn new() -> BoolWriter {
        BoolWriter { out: Vec::new(), range: 255, bottom: 0, bit_count: 24 }
    }

    /// Adds one to the bytes already written, running back over any that were 255.
    fn carry(&mut self) {
        for b in self.out.iter_mut().rev() {
            if *b == 255 {
                *b = 0;
            } else {
                *b += 1;
                return;
            }
        }
    }

    /// Writes one bit, which is a 0 with probability `prob` / 256.
    pub(super) fn put(&mut self, bit: bool, prob: u8) {
        let split = 1 + (((self.range - 1) * u32::from(prob)) >> 8);
        if bit {
            self.bottom = self.bottom.wrapping_add(split);
            self.range -= split;
        } else {
            self.range = split;
        }
        while self.range < 128 {
            self.range <<= 1;
            if self.bottom & (1 << 31) != 0 {
                self.carry();
            }
            self.bottom <<= 1;
            self.bit_count -= 1;
            if self.bit_count == 0 {
                self.out.push((self.bottom >> 24) as u8);
                self.bottom &= (1 << 24) - 1;
                self.bit_count = 8;
            }
        }
    }

    /// A bit as likely to be either.
    pub(super) fn flag(&mut self, bit: bool) {
        self.put(bit, 128);
    }

    /// An unsigned number of `bits` bits, the highest first.
    pub(super) fn literal(&mut self, value: u32, bits: u32) {
        for i in (0..bits).rev() {
            self.flag((value >> i) & 1 != 0);
        }
    }

    /// A signed number that may be left out: a flag, then the size in `bits` bits and the sign.
    pub(super) fn optional_signed(&mut self, value: i32, bits: u32) {
        self.flag(value != 0);
        if value != 0 {
            self.literal(value.unsigned_abs(), bits);
            self.flag(value < 0);
        }
    }

    /// Writes a value through a tree whose leaves are values (as 0 or less) and whose nodes are the index of the next
    /// pair; the probability of each node is `probs[node / 2]`.
    pub(super) fn tree(&mut self, tree: &[i8], probs: &[u8], value: u8) {
        for (node, bit) in tree_path(tree, value) {
            self.put(bit, probs[node]);
        }
    }

    /// Writes out what is left and gives the bytes.
    pub(super) fn finish(mut self) -> Vec<u8> {
        let c = self.bit_count;
        let mut v = self.bottom;
        if c < 32 && (u64::from(v) & (1u64 << (32 - c))) != 0 {
            self.carry();
        }
        v = ((u64::from(v) << c) & 0xFFFF_FFFF) as u32;
        for _ in 0..4 {
            self.out.push((v >> 24) as u8);
            v <<= 8;
        }
        self.out
    }

    /// The bytes written so far (not counting what is still in the coder).
    pub(super) fn len(&self) -> usize {
        self.out.len()
    }
}

/// The bits that lead through a tree to a value, with the probability index of each.
pub(super) fn tree_path(tree: &[i8], value: u8) -> Vec<(usize, bool)> {
    fn find(tree: &[i8], node: usize, value: u8, path: &mut Vec<(usize, bool)>) -> bool {
        for bit in 0..2 {
            let entry = tree[node + bit];
            path.push((node / 2, bit == 1));
            if entry <= 0 {
                if entry.unsigned_abs() == value {
                    return true;
                }
            } else if find(tree, entry as usize, value, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    let mut path = Vec::new();
    find(tree, 0, value, &mut path);
    path
}

/// The cost of events in 1/256ths of a bit: `table[k]` is the cost of one with probability k / 256.
pub(super) fn cost_table() -> [u32; 257] {
    let mut table = [0u32; 257];
    for (k, entry) in table.iter_mut().enumerate() {
        let p = (k.max(1) as f64) / 256.0;
        *entry = (-p.log2() * 256.0).round() as u32;
    }
    table
}

/// The cost of writing `bit` with `prob`, from the table above.
#[inline]
pub(super) fn bit_cost(table: &[u32; 257], bit: bool, prob: u8) -> u32 {
    if bit { table[256 - usize::from(prob)] } else { table[usize::from(prob)] }
}

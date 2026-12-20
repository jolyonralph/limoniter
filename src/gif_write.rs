//! GIFs written: the screen, the loop count, and frames from colour indexes, packed with LZW.

use crate::gif::Disposal;
use std::borrow::Cow;

/// A frame to write.
pub struct Frame<'a> {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    /// Hundredths of a second.
    pub delay: u16,
    pub disposal: Disposal,
    pub waits: bool,
    pub transparent: Option<u8>,
    /// Its own colours; None uses the ones for all.
    pub table: Option<Cow<'a, [[u8; 3]]>>,
    pub indexes: Cow<'a, [u8]>,
}

pub struct Writer {
    out: Vec<u8>,
    /// How many bits a place in the table for all takes.
    bits: u8,
}

/// How many bits (1 to 8) a place in a table of this many colours takes.
fn table_bits(colours: usize) -> u8 {
    (usize::BITS - colours.saturating_sub(1).leading_zeros()).clamp(1, 8) as u8
}

fn put_table(out: &mut Vec<u8>, colours: &[[u8; 3]]) {
    let size = 1usize << table_bits(colours.len());
    for n in 0..size {
        out.extend(colours.get(n).copied().unwrap_or_default());
    }
}

fn put_word(out: &mut Vec<u8>, value: usize) {
    out.extend((value as u16).to_le_bytes());
}

impl Writer {
    pub fn new(width: usize, height: usize, table: Option<&[[u8; 3]]>, background: u8, aspect: u8, loops: Option<u16>) -> Writer {
        let mut out = b"GIF89a".to_vec();
        put_word(&mut out, width);
        put_word(&mut out, height);
        let bits = table.map_or(8, |t| table_bits(t.len()));
        // Eight bits a colour, and the table's size if there is one.
        out.push(0x70 | table.map_or(0, |_| 0x80 | (bits - 1)));
        out.extend([background, aspect]);
        if let Some(table) = table {
            put_table(&mut out, table);
        }
        if let Some(loops) = loops {
            out.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01");
            out.extend(loops.to_le_bytes());
            out.push(0);
        }
        Writer { out, bits }
    }

    /// A block already in the form the file has it, such as a comment.
    pub fn block(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }

    pub fn frame(&mut self, frame: &Frame<'_>) {
        let out = &mut self.out;
        out.extend([0x21, 0xF9, 4, frame.disposal.bits() << 2 | u8::from(frame.waits) << 1 | u8::from(frame.transparent.is_some())]);
        out.extend(frame.delay.to_le_bytes());
        out.extend([frame.transparent.unwrap_or(0), 0]);
        out.push(0x2C);
        for side in [frame.x, frame.y, frame.width, frame.height] {
            put_word(out, side);
        }
        let mut bits = self.bits;
        match &frame.table {
            Some(table) => {
                bits = table_bits(table.len());
                out.push(0x80 | (bits - 1));
                put_table(out, table);
            }
            None => out.push(0),
        }
        // A place past the end of the table (a damaged file can have them) still needs its bits.
        let most = frame.indexes.iter().copied().max().unwrap_or(0);
        let bits = bits.max(table_bits(usize::from(most) + 1)).max(2);
        out.push(bits);
        for block in pack(&frame.indexes, bits).chunks(255) {
            out.push(block.len() as u8);
            out.extend_from_slice(block);
        }
        out.push(0);
    }

    /// How many bytes there are so far.
    pub fn len(&self) -> usize {
        self.out.len()
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.out.push(0x3B);
        self.out
    }
}

/// Codes of changing width, least significant bit first.
struct Bits {
    bytes: Vec<u8>,
    bits: u32,
    have: u32,
}

impl Bits {
    fn put(&mut self, code: u16, width: u32) {
        self.bits |= u32::from(code) << self.have;
        self.have += width;
        while self.have >= 8 {
            self.bytes.push(self.bits as u8);
            self.bits >>= 8;
            self.have -= 8;
        }
    }
}

/// How many places the packer's hash table has: four for each code there can be.
const PLACES: usize = 1 << 14;

/// LZW as GIF has it. `min` is how many bits a colour index takes, at least 2.
pub fn pack(indexes: &[u8], min: u8) -> Vec<u8> {
    let (clear, end) = (1u16 << min, (1u16 << min) + 1);
    let first_width = u32::from(min) + 1;
    let mut out = Bits { bytes: Vec::with_capacity(indexes.len() / 3 + 16), bits: 0, have: 0 };
    // Each known run of colours, by the code for all but its last and that last colour; 0 is an empty place.
    let mut keys = vec![0u32; PLACES];
    let mut codes = vec![0u16; PLACES];
    let (mut width, mut next) = (first_width, end + 1);
    out.put(clear, width);
    let mut rest = indexes.iter();
    let mut run = match rest.next() {
        Some(&first) => u16::from(first),
        None => {
            out.put(end, width);
            out.put(0, 7);
            return out.bytes;
        }
    };
    for &colour in rest {
        let key = (u32::from(run) << 8 | u32::from(colour)) + 1;
        let mut place = (key.wrapping_mul(0x9E37_79B1) >> 18) as usize;
        while keys[place] != 0 && keys[place] != key {
            place = (place + 1) % PLACES;
        }
        if keys[place] == key {
            run = codes[place];
            continue;
        }
        out.put(run, width);
        run = u16::from(colour);
        if next < 4096 {
            (keys[place], codes[place]) = (key, next);
            next += 1;
            if u32::from(next) > 1 << width && width < 12 {
                width += 1;
            }
        } else {
            out.put(clear, width);
            keys.fill(0);
            (next, width) = (end + 1, first_width);
        }
    }
    out.put(run, width);
    // The reader learns a run from that last code too, which can make its codes a bit wider.
    if u32::from(next) == 1 << width && width < 12 {
        width += 1;
    }
    out.put(end, width);
    // What's left of the last byte.
    out.put(0, 7);
    out.bytes
}

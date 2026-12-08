//! An Ogg Vorbis encoder in safe Rust: long blocks of 2048 samples with short ones of 256 round sharp attacks, floor type 1 for the envelope, residue type 1
//! with lattice codebooks, square-polar channel coupling for stereo, and codebooks made from the sound being
//! encoded (two passes: the coding first, then the Huffman codes from what was used). Quality-based (variable bit
//! rate). See `ogg.rs` for what it follows.

mod books;
mod floor;
mod floor_table;
mod mdct;
pub mod ogg;

use super::Prepared;
use books::{Bits, Book};

const LONG: usize = 2048;
const SHORT: usize = 256;
const PARTITION: usize = 16;
/// Floor points of a long and of a short block.
const POINTS: [usize; 2] = [16, 48];
const CLASSES: usize = 7;
/// How much of a band's own level its noise follows: one is the same signal-to-noise everywhere, zero is the same
/// noise level everywhere (best for the signal-to-noise ratio, worst for the ear). Between is a trade.
const GAMMA: f64 = 0.55;
/// Largest value in each residue class, and its book's dimension.
const CLASS_MAX: [i32; CLASSES] = [0, 1, 2, 4, 8, 32, 510];
/// The largest whole number a channel's line is quantised to (coupling can double it).
const MOST: f64 = 255.0;
const CLASS_DIM: [usize; CLASSES] = [0, 4, 2, 2, 1, 1, 1];

/// One thing in a packet: bits as they are, or a codeword of a book.
#[derive(Clone, Copy)]
enum Item {
    Bits(u32, u8),
    Code(u8, u32),
}

fn levels_of(class: usize) -> usize {
    (2 * CLASS_MAX[class] + 1) as usize
}

/// Magnitude and angle for a left and right of whole numbers (inverse of the decoder's step).
fn couple(l: i32, r: i32) -> (i32, i32) {
    if l.abs() > r.abs() {
        (l, if l > 0 { l - r } else { r - l })
    } else {
        (r, if r > 0 { l - r } else { r - l })
    }
}

#[cfg(test)]
fn uncouple(m: i32, a: i32) -> (i32, i32) {
    if m > 0 {
        if a > 0 { (m, m - a) } else { (m + a, m) }
    } else if a > 0 {
        (m, m + a)
    } else {
        (m - a, m)
    }
}

fn step_for(quality: f32) -> f64 {
    // Quality 0 to 10: each two steps of quality halve the step of the residue's whole numbers.
    1.5 * 2f64.powf(-(f64::from(quality) + 2.0) * 0.45)
}

/// How much more noise there can be at a frequency (in kHz) than at the ears' best, as an amplitude factor.
fn tilt(khz: f64) -> f64 {
    10f64.powf((0.028 * khz).min(0.6))
}

/// The quietest amplitude worth coding at a frequency: the threshold of hearing in quiet, well down.
fn quiet(khz: f64) -> f64 {
    let f = khz.max(0.02);
    let ath = 3.64 * f.powf(-0.8) - 6.5 * (-0.6 * (f - 3.3).powi(2)).exp() + 0.001 * f.powi(4);
    2e-5 * 10f64.powf((ath.clamp(-5.0, 60.0) + 5.0) / 20.0)
}

/// What a block size needs: its lines, floor layout and transform. Index 0 is the short block, 1 the long.
struct Size {
    lines: usize,
    layout: floor::Layout,
    mdct: mdct::Mdct,
}

impl Size {
    fn new(long: bool) -> Size {
        let lines = if long { LONG / 2 } else { SHORT / 2 };
        Size { lines, layout: floor::Layout::new(lines, POINTS[usize::from(long)]), mdct: mdct::Mdct::new(lines) }
    }

    fn range_bits(&self) -> u64 {
        u64::from(self.lines.trailing_zeros())
    }
}

/// The window of a block of `n` samples, given whether the blocks before and after it are long (Vorbis I, 4.3.1).
fn window(n: usize, prev_long: bool, next_long: bool) -> Vec<f64> {
    let long = n == LONG;
    let (ls, le, ln) = if long && !prev_long { (n / 4 - SHORT / 4, n / 4 + SHORT / 4, SHORT / 2) } else { (0, n / 2, n / 2) };
    let (rs, re, rn) = if long && !next_long { (n * 3 / 4 - SHORT / 4, n * 3 / 4 + SHORT / 4, SHORT / 2) } else { (n / 2, n, n / 2) };
    let slope = |x: f64| (std::f64::consts::FRAC_PI_2 * x.sin().powi(2)).sin();
    (0..n)
        .map(|i| {
            if i < ls || i >= re {
                0.0
            } else if i < le {
                slope(((i - ls) as f64 + 0.5) / ln as f64 * std::f64::consts::FRAC_PI_2)
            } else if i < rs {
                1.0
            } else {
                slope(((i - rs) as f64 + 0.5) / rn as f64 * std::f64::consts::FRAC_PI_2 + std::f64::consts::FRAC_PI_2)
            }
        })
        .collect()
}

/// Where in the sound sharp attacks are (sample numbers on the padded timeline): a stretch much louder than what
/// came just before it, in the sound's high pitches.
fn attacks(signal: &[Vec<f32>]) -> Vec<usize> {
    let n = signal[0].len();
    let diff: Vec<f32> = (1..n).map(|i| signal.iter().map(|c| c[i] - c[i - 1]).sum::<f32>()).collect();
    let mut out = Vec::new();
    let mut p = 600;
    while p + 128 < diff.len() {
        let e: f32 = diff[p..p + 128].iter().map(|v| v * v).sum::<f32>() / 128.0;
        let before: f32 = diff[p - 512..p].iter().map(|v| v * v).sum::<f32>() / 512.0;
        if e > 5.0 * before + 1e-9 && e > 1e-4 {
            out.push(p + 1);
            p += 1024;
        } else {
            p += 32;
        }
    }
    out
}

/// A block of the sequence: long or short, and where its window starts on the padded timeline.
struct Blk {
    long: bool,
    start: usize,
    /// The centre of its window.
    centre: usize,
}

/// Long blocks, with short ones where a long block's window would hold an attack.
fn plan_blocks(attacks: &[usize], total: usize) -> Vec<Blk> {
    let mut blocks = vec![Blk { long: true, start: 0, centre: LONG / 2 }];
    let mut centre = LONG / 2;
    let mut previous = LONG;
    while centre - LONG / 2 < total {
        let long_centre = centre + previous / 4 + LONG / 4;
        let near = attacks.partition_point(|&a| a < long_centre.saturating_sub(512)) < attacks.partition_point(|&a| a < long_centre + 900);
        let (long, next) = if near { (false, centre + previous / 4 + SHORT / 4) } else { (true, long_centre) };
        let size = if long { LONG } else { SHORT };
        blocks.push(Blk { long, start: next - size / 2, centre: next });
        centre = next;
        previous = size;
    }
    blocks
}

/// The counts of what's coded, from which the codebooks are made, and the step the residue is quantised with.
struct Coder {
    channels: usize,
    step: f64,
    half_rate_khz: f64,
    counts_floor: Vec<u64>,
    counts_class: Vec<u64>,
    counts_res: Vec<Vec<u64>>,
}

const FLOOR_BOOK: u8 = 0;
const CLASS_BOOK: u8 = 1;
const FIRST_RES: u8 = 2;

impl Coder {
    /// One block's floors and residues for each channel's spectrum (`spec` a vector a channel), as the items of its packet.
    fn block(&mut self, size: &Size, spec: &[Vec<f64>], items: &mut Vec<Item>) {
        let (lines, layout) = (size.lines, &size.layout);
        let channels = self.channels;
        let mut residues: Vec<Vec<i32>> = Vec::new();
        let mut silent = vec![false; channels];
        let mut coded_floors = Vec::new();
        for (c, spec) in spec.iter().enumerate() {
            let peak = spec.iter().fold(0f64, |m, v| m.max(v.abs()));
            if peak < 1e-7 {
                silent[c] = true;
                residues.push(vec![0; lines]);
                coded_floors.push(None);
                continue;
            }
            // The envelope at each point: the power around it, tilted and kept above the quiet limit.
            let mut power = vec![0f64; lines + 1];
            for k in 0..lines {
                power[k + 1] = power[k] + spec[k] * spec[k];
            }
            // The block's overall level: quiet bands are given less than their share of the precision.
            let whole = (power[lines] / lines as f64).sqrt();
            let mut target = vec![0i32; layout.count()];
            for (i, &s) in layout.sorted.iter().enumerate() {
                let x = layout.x[s];
                let prev = if i == 0 { 0 } else { layout.x[layout.sorted[i - 1]] };
                let next = if i + 1 == layout.sorted.len() { lines } else { layout.x[layout.sorted[i + 1]] };
                let (a, b) = ((prev + x) / 2, ((x + next) / 2 + 1).min(lines));
                let (a, b) = (a.min(lines - 1), b.max(a + 1));
                let mean = (power[b] - power[a]) / (b - a) as f64;
                let khz = x as f64 / lines as f64 * self.half_rate_khz;
                let amp = (mean.sqrt().max(1e-12).powf(GAMMA) * whole.max(1e-9).powf(1.0 - GAMMA) * tilt(khz)).max(quiet(khz));
                target[s] = floor::y_for(amp);
            }
            let coded = floor::encode(layout, &target);
            let mut q = vec![0i32; lines];
            for k in 0..lines {
                let r = spec[k] / f64::from(coded.curve[k]);
                let m = (r.abs() / self.step + 0.4).floor().min(MOST) as i32;
                q[k] = if r < 0.0 { -m } else { m };
            }
            residues.push(q);
            coded_floors.push(Some(coded));
        }
        let all_silent = silent.iter().all(|&s| s);
        for coded in &coded_floors {
            match coded {
                None if !all_silent => {
                    // A silent channel next to a sounding one: the lowest floor and nothing in the residue.
                    let flat = vec![0i32; layout.count()];
                    let coded = floor::encode(layout, &flat);
                    items.push(Item::Bits(1, 1));
                    push_floor(items, &coded.vals, &mut self.counts_floor, FLOOR_BOOK);
                }
                None => items.push(Item::Bits(0, 1)),
                Some(coded) => {
                    items.push(Item::Bits(1, 1));
                    push_floor(items, &coded.vals, &mut self.counts_floor, FLOOR_BOOK);
                }
            }
        }
        if all_silent {
            return;
        }
        if channels == 2 {
            let (a, b) = residues.split_at_mut(1);
            for (l, r) in a[0].iter_mut().zip(b[0].iter_mut()) {
                let (m, an) = couple(*l, *r);
                *l = m;
                *r = an;
            }
        }
        // Classes of each partition of each channel, then the residue itself.
        let parts = lines / PARTITION;
        let classes: Vec<Vec<usize>> = residues
            .iter()
            .map(|r| {
                (0..parts)
                    .map(|pi| {
                        let m = r[pi * PARTITION..(pi + 1) * PARTITION].iter().map(|v| v.abs()).max().unwrap_or(0);
                        CLASS_MAX.iter().position(|&c| m <= c).unwrap_or(CLASSES - 1)
                    })
                    .collect()
            })
            .collect();
        let mut pc = 0;
        while pc < parts {
            for cl in classes.iter().take(channels) {
                let first = cl[pc];
                let second = if pc + 1 < parts { cl[pc + 1] } else { 0 };
                let entry = first * CLASSES + second;
                self.counts_class[entry] += 1;
                items.push(Item::Code(CLASS_BOOK, entry as u32));
            }
            for i in pc..(pc + 2).min(parts) {
                for c in 0..channels {
                    let class = classes[c][i];
                    if class == 0 {
                        continue;
                    }
                    let dim = CLASS_DIM[class];
                    let book = FIRST_RES + (class as u8 - 1);
                    let lattice = Book { dim, entries: 0, levels: levels_of(class), delta: 1.0, lengths: Vec::new(), codes: Vec::new() };
                    for v in residues[c][i * PARTITION..(i + 1) * PARTITION].chunks(dim) {
                        let entry = lattice.entry_of(v);
                        self.counts_res[class][entry] += 1;
                        items.push(Item::Code(book, entry as u32));
                    }
                }
            }
            pc += 2;
        }
    }
}

pub fn encode(p: &Prepared, quality: f32) -> Result<Vec<u8>, String> {
    encode_with(p, quality, true)
}

/// The same, with short blocks for attacks (`switching`) or long blocks only.
pub fn encode_with(p: &Prepared, quality: f32, switching: bool) -> Result<Vec<u8>, String> {
    let channels = p.channels.len().min(2);
    let rate = p.rate.round() as u32;
    let total = p.frames();
    let step = books::float32_unpack(books::float32_pack(step_for(quality)));
    let sizes = [Size::new(false), Size::new(true)];
    // One block of lead-in, the sound, and silence for the last block to run out in.
    let lead = LONG / 2;
    let signal: Vec<Vec<f32>> = p
        .channels
        .iter()
        .take(channels)
        .map(|c| {
            let mut s = vec![0f32; lead];
            s.extend_from_slice(c);
            s.resize(lead + total + 3 * LONG, 0.0);
            s
        })
        .collect();
    let found = if switching { attacks(&signal) } else { Vec::new() };
    let blocks = plan_blocks(&found, total);
    let mut coder = Coder {
        channels,
        step,
        half_rate_khz: f64::from(rate) / 2000.0,
        counts_floor: vec![0u64; floor::RANGE as usize],
        counts_class: vec![0u64; CLASSES * CLASSES],
        counts_res: (0..CLASSES).map(|c| vec![0u64; if c == 0 { 1 } else { levels_of(c).pow(CLASS_DIM[c] as u32) }]).collect(),
    };
    let mut packets_items: Vec<Vec<Item>> = Vec::with_capacity(blocks.len());
    let mut granules: Vec<i64> = Vec::with_capacity(blocks.len());
    for (j, blk) in blocks.iter().enumerate() {
        let size = &sizes[usize::from(blk.long)];
        let n = if blk.long { LONG } else { SHORT };
        let prev_long = j == 0 || blocks[j - 1].long;
        let next_long = j + 1 >= blocks.len() || blocks[j + 1].long;
        let win = window(n, prev_long, next_long);
        let spec: Vec<Vec<f64>> = (0..channels)
            .map(|c| {
                let mut out = vec![0f64; size.lines];
                size.mdct.forward_windowed(&signal[c][blk.start..blk.start + n], &win, &mut out);
                out
            })
            .collect();
        let mut items: Vec<Item> = vec![Item::Bits(0, 1), Item::Bits(u32::from(blk.long), 1)];
        if blk.long {
            items.push(Item::Bits(u32::from(prev_long), 1));
            items.push(Item::Bits(u32::from(next_long), 1));
        }
        coder.block(size, &spec, &mut items);
        packets_items.push(items);
        granules.push(if j == 0 { 0 } else { (blk.centre - lead).min(total) as i64 });
    }
    // The books, from how they were used.
    let mut books: Vec<Book> = vec![Book::from_counts(&coder.counts_floor, 1, 0, 1.0), Book::from_counts(&coder.counts_class, 2, 0, 1.0)];
    for class in 1..CLASSES {
        books.push(Book::from_counts(&coder.counts_res[class], CLASS_DIM[class], levels_of(class), step));
    }
    // The packets.
    let mut audio: Vec<Vec<u8>> = Vec::with_capacity(packets_items.len());
    for items in &packets_items {
        let mut w = Bits::new();
        for item in items {
            match *item {
                Item::Bits(v, n) => w.put(u64::from(v), u32::from(n)),
                Item::Code(b, e) => books[usize::from(b)].put(&mut w, e as usize),
            }
        }
        audio.push(w.finish());
    }
    if let Some(last) = granules.last_mut() {
        *last = total as i64;
    }
    Ok(ogg_stream(&identification(channels, rate), &comment(), &setup(&sizes, &books, channels), &audio, &granules))
}

fn push_floor(items: &mut Vec<Item>, vals: &[u32], counts: &mut [u64], book: u8) {
    items.push(Item::Bits(vals[0], 7));
    items.push(Item::Bits(vals[1], 7));
    for &v in &vals[2..] {
        counts[v as usize] += 1;
        items.push(Item::Code(book, v));
    }
}

fn header_start(kind: u8, w: &mut Bits) {
    w.put(u64::from(kind), 8);
    for &c in b"vorbis" {
        w.put(u64::from(c), 8);
    }
}

fn identification(channels: usize, rate: u32) -> Vec<u8> {
    let mut w = Bits::new();
    header_start(1, &mut w);
    w.put(0, 32);
    w.put(channels as u64, 8);
    w.put(u64::from(rate), 32);
    w.put(0, 32);
    w.put(0, 32);
    w.put(0, 32);
    w.put(8, 4);
    w.put(11, 4);
    w.put(1, 1);
    w.finish()
}

fn comment() -> Vec<u8> {
    let mut w = Bits::new();
    header_start(3, &mut w);
    let vendor = b"Limoniter";
    w.put(vendor.len() as u64, 32);
    for &c in vendor {
        w.put(u64::from(c), 8);
    }
    w.put(0, 32);
    w.put(1, 1);
    w.finish()
}

fn write_floor(w: &mut Bits, size: &Size, points: usize) {
    w.put(1, 16);
    let partitions = points / 4;
    w.put(partitions as u64, 5);
    for _ in 0..partitions {
        w.put(0, 4);
    }
    w.put(3, 3);
    w.put(0, 2);
    // The one subclass's book is the floor's (number 0, stored as one more).
    w.put(1, 8);
    w.put(u64::from(floor::MULT as u32 - 1), 2);
    w.put(size.range_bits(), 4);
    for &x in &size.layout.x[2..] {
        w.put(x as u64, size.range_bits() as u32);
    }
}

fn write_residue(w: &mut Bits, size: &Size) {
    w.put(1, 16);
    w.put(0, 24);
    w.put(size.lines as u64, 24);
    w.put(PARTITION as u64 - 1, 24);
    w.put(CLASSES as u64 - 1, 6);
    w.put(1, 8);
    for class in 0..CLASSES {
        w.put(if class == 0 { 0 } else { 1 }, 3);
        w.put(0, 1);
    }
    for class in 1..CLASSES {
        w.put(u64::from(FIRST_RES) + class as u64 - 1, 8);
    }
}

fn setup(sizes: &[Size; 2], books: &[Book], channels: usize) -> Vec<u8> {
    let mut w = Bits::new();
    header_start(5, &mut w);
    w.put(books.len() as u64 - 1, 8);
    for b in books {
        b.write_header(&mut w);
    }
    // Time domain transforms: one placeholder.
    w.put(0, 6);
    w.put(0, 16);
    // Floors: 0 for the long block, 1 for the short one.
    w.put(1, 6);
    write_floor(&mut w, &sizes[1], POINTS[1]);
    write_floor(&mut w, &sizes[0], POINTS[0]);
    // Residues: the same.
    w.put(1, 6);
    write_residue(&mut w, &sizes[1]);
    write_residue(&mut w, &sizes[0]);
    // Mappings: 0 for the short block, 1 for the long; coupling for stereo.
    w.put(1, 6);
    for (floor_number, residue_number) in [(1u64, 1u64), (0, 0)] {
        w.put(0, 16);
        w.put(0, 1);
        if channels == 2 {
            w.put(1, 1);
            w.put(0, 8);
            w.put(0, 1);
            w.put(1, 1);
        } else {
            w.put(0, 1);
        }
        w.put(0, 2);
        w.put(0, 8);
        w.put(floor_number, 8);
        w.put(residue_number, 8);
    }
    // Two modes: short and long.
    w.put(1, 6);
    for (long, mapping) in [(0u64, 0u64), (1, 1)] {
        w.put(long, 1);
        w.put(0, 16);
        w.put(0, 16);
        w.put(mapping, 8);
    }
    w.put(1, 1);
    w.finish()
}

fn ogg_stream(id: &[u8], comment: &[u8], setup: &[u8], audio: &[Vec<u8>], granules: &[i64]) -> Vec<u8> {
    let serial = 0x4C69_6D6F;
    let mut out = ogg::page(&[id], 2, 0, serial, 0);
    let mut seq = 1;
    out.extend(ogg::page(&[comment, setup], 0, 0, serial, seq));
    seq += 1;
    let mut batch: Vec<&[u8]> = Vec::new();
    let mut lacing = 0;
    let mut bytes = 0;
    let n = audio.len();
    for (j, packet) in audio.iter().enumerate() {
        let need = ogg::lacing_len(packet.len());
        if !batch.is_empty() && (lacing + need > 250 || bytes > 6000) {
            // The page ends where the packet before this one does.
            out.extend(ogg::page(&batch, 0, granules[j - 1], serial, seq));
            seq += 1;
            batch.clear();
            lacing = 0;
            bytes = 0;
        }
        batch.push(packet);
        lacing += need;
        bytes += packet.len();
        if j + 1 == n {
            out.extend(ogg::page(&batch, 4, granules[j], serial, seq));
        }
    }
    out
}

#[cfg(test)]
mod tests;

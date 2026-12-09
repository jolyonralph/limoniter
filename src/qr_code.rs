//! A QR code encoder written for Limoniter (no crate): text as bytes (UTF-8), versions 1 to 40, the four error
//! correction levels, Reed-Solomon over GF(256), the eight masks and the format and version information. The text is
//! cut into numeric, alphanumeric and byte segments in the cheapest way (as ISO/IEC 18004 allows), so a code is as
//! small as it can be. What it makes is a square of dark and light modules, drawn as a picture or as SVG. The
//! window is `assets_host`.

/// How much of the code can be lost and still be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ecc {
    /// About 7 per cent.
    L,
    /// About 15 per cent.
    #[default]
    M,
    /// About 25 per cent.
    Q,
    /// About 30 per cent.
    H,
}

impl Ecc {
    pub const ALL: [Ecc; 4] = [Ecc::L, Ecc::M, Ecc::Q, Ecc::H];

    fn index(self) -> usize {
        self as usize
    }

    /// The two bits the format information holds for it.
    fn format_bits(self) -> u32 {
        [1, 0, 3, 2][self.index()]
    }

    pub fn letter(self) -> &'static str {
        ["L", "M", "Q", "H"][self.index()]
    }

    pub fn from_key(key: &str) -> Option<Ecc> {
        Ecc::ALL.into_iter().find(|e| e.letter().eq_ignore_ascii_case(key))
    }
}

/// Error correction codewords in each block, by level (L, M, Q, H) and version 1 to 40.
const ECC_PER_BLOCK: [[u8; 40]; 4] = [
    [7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    [13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];

/// How many blocks the codewords are split into, by level and version.
const BLOCKS: [[u8; 40]; 4] = [
    [1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    [1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    [1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

/// The side of a version's square, in modules.
pub fn size_of(version: usize) -> usize {
    version * 4 + 17
}

/// The modules left for codewords in a version, after the patterns (finders, timing, alignment, format, version).
fn raw_modules(version: usize) -> usize {
    let v = version;
    let mut n = (16 * v + 128) * v + 64;
    if v >= 2 {
        let aligns = v / 7 + 2;
        n -= (25 * aligns - 10) * aligns - 55;
        if v >= 7 {
            n -= 36;
        }
    }
    n
}

/// Codewords a version holds for the data, at a level.
pub fn data_codewords(version: usize, ecc: Ecc) -> usize {
    raw_modules(version) / 8 - usize::from(ECC_PER_BLOCK[ecc.index()][version - 1]) * usize::from(BLOCKS[ecc.index()][version - 1])
}

/// Bytes of text a version holds at a level (byte mode).
pub fn capacity(version: usize, ecc: Ecc) -> usize {
    let count_bits = if version >= 10 { 16 } else { 8 };
    let bits = data_codewords(version, ecc) * 8;
    // The mode and the count come first.
    let free = bits.saturating_sub(4 + count_bits) / 8;
    if count_bits == 8 { free.min(255) } else { free }
}

// ---- Reed-Solomon ----

fn gf_multiply(x: u8, y: u8) -> u8 {
    let mut z: u32 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= ((u32::from(y) >> i) & 1) * u32::from(x);
    }
    z as u8
}

/// The generator polynomial of a degree, without its leading term.
fn rs_divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            result[j] = gf_multiply(result[j], root);
            if j + 1 < degree {
                result[j] ^= result[j + 1];
            }
        }
        root = gf_multiply(root, 2);
    }
    result
}

/// The remainder of the data divided by the generator: the error correction codewords.
pub fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ result.remove(0);
        result.push(0);
        for (r, &d) in result.iter_mut().zip(divisor) {
            *r ^= gf_multiply(d, factor);
        }
    }
    result
}

/// Error correction codewords for `degree` of them.
#[cfg(test)]
pub fn rs_codewords(data: &[u8], degree: usize) -> Vec<u8> {
    rs_remainder(data, &rs_divisor(degree))
}

// ---- The code ----

/// A finished QR code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qr {
    pub version: usize,
    pub ecc: Ecc,
    pub mask: u8,
    size: usize,
    dark: Vec<bool>,
}

impl Qr {
    pub fn size(&self) -> usize {
        self.size
    }

    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.dark[y * self.size + x]
    }

    /// Rows of # and spaces, for tests and for looking at.
    #[cfg(test)]
    pub fn as_text(&self) -> String {
        (0..self.size).map(|y| (0..self.size).map(|x| if self.dark(x, y) { '#' } else { '.' }).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    /// The picture: `module` pixels to a module, `margin` modules of light round it, colours as RGB.
    /// Gives (width, height, RGBA).
    pub fn rgba(&self, module: usize, margin: usize, fg: [u8; 3], bg: [u8; 3]) -> (usize, usize, Vec<u8>) {
        let side = (self.size + 2 * margin) * module;
        let mut out = vec![0u8; side * side * 4];
        for py in 0..side {
            for px in 0..side {
                let (mx, my) = (px / module, py / module);
                let on = mx >= margin && my >= margin && self.dark(mx - margin, my - margin);
                let c = if on { fg } else { bg };
                let i = (py * side + px) * 4;
                out[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        (side, side, out)
    }

    /// The picture as a PNG file.
    pub fn png(&self, module: usize, margin: usize, fg: [u8; 3], bg: [u8; 3]) -> Result<Vec<u8>, String> {
        let (w, h, rgba) = self.rgba(module, margin, fg, bg);
        crate::picture_resize::png_bytes(w, h, &rgba)
    }

    /// The code as SVG text: one path of squares, in the module units, scaled to `module` pixels each.
    pub fn svg(&self, module: usize, margin: usize, fg: [u8; 3], bg: [u8; 3]) -> String {
        let side = self.size + 2 * margin;
        let px = side * module;
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let mut path = String::new();
        for y in 0..self.size {
            // Runs of dark modules along a row go in as one rectangle.
            let mut x = 0;
            while x < self.size {
                if self.dark(x, y) {
                    let start = x;
                    while x < self.size && self.dark(x, y) {
                        x += 1;
                    }
                    path.push_str(&format!("M{},{}h{}v1h-{}z", start + margin, y + margin, x - start, x - start));
                } else {
                    x += 1;
                }
            }
        }
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {side} {side}\" width=\"{px}\" height=\"{px}\" shape-rendering=\"crispEdges\">\n<rect width=\"{side}\" height=\"{side}\" fill=\"{}\"/>\n<path d=\"{path}\" fill=\"{}\"/>\n</svg>\n",
            hex(bg),
            hex(fg)
        )
    }
}

// ---- Segments ----

/// How a stretch of the text is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Digits only: ten bits for three of them.
    Numeric,
    /// Digits, capitals and ` $%*+-./:`: eleven bits for two of them.
    Alphanumeric,
    /// Anything: eight bits for each byte.
    Byte,
}

impl Mode {
    fn indicator(self) -> u32 {
        match self {
            Mode::Numeric => 0b0001,
            Mode::Alphanumeric => 0b0010,
            Mode::Byte => 0b0100,
        }
    }

    /// Bits of the count of characters, for a version.
    fn count_bits(self, version: usize) -> usize {
        let class = if version <= 9 { 0 } else if version <= 26 { 1 } else { 2 };
        match self {
            Mode::Numeric => [10, 12, 14][class],
            Mode::Alphanumeric => [9, 11, 13][class],
            Mode::Byte => [8, 16, 16][class],
        }
    }

    /// Bits the characters themselves take.
    fn data_bits(self, len: usize) -> usize {
        match self {
            Mode::Numeric => len / 3 * 10 + [0, 4, 7][len % 3],
            Mode::Alphanumeric => len / 2 * 11 + len % 2 * 6,
            Mode::Byte => len * 8,
        }
    }
}

/// A stretch of the text and how it's stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub mode: Mode,
    pub start: usize,
    pub len: usize,
}

const ALPHANUMERIC: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

fn alphanumeric_value(byte: u8) -> Option<u32> {
    ALPHANUMERIC.iter().position(|&c| c == byte).map(|i| i as u32)
}

/// The cheapest cut of the data into segments for a version (the count's width changes at versions 10 and 27, so
/// the best cut can too). Found exactly: every position keeps the cheapest way to have got there in each mode, and
/// for the numeric and alphanumeric ones how far through a group of three or two the segment is.
pub fn segments(data: &[u8], version: usize) -> Vec<Segment> {
    if data.is_empty() {
        return vec![Segment { mode: Mode::Byte, start: 0, len: 0 }];
    }
    // States: 0 is byte; 1 and 2 are alphanumeric after an even or odd number of characters; 3, 4 and 5 are numeric
    // after 0, 1 or 2 more than a whole group.
    const NONE: usize = usize::MAX;
    let n = data.len();
    let header = |mode: Mode| 4 + mode.count_bits(version);
    let mut cost = vec![[NONE; 6]; n + 1];
    // For each state at each position: the state it came from, and whether it began a new segment.
    let mut from = vec![[(0usize, false); 6]; n + 1];
    // The cheapest state at each position, which a new segment can begin after.
    let mut best = vec![(0usize, 0usize); n + 1];
    for i in 0..n {
        let c = data[i];
        let (best_cost, best_state) = best[i];
        let here = cost[i];
        let mut offer = |to: usize, price: usize, source: usize, new: bool| {
            if price < cost[i + 1][to] {
                cost[i + 1][to] = price;
                from[i + 1][to] = (source, new);
            }
        };
        // Byte.
        if here[0] != NONE {
            offer(0, here[0] + 8, 0, false);
        }
        offer(0, best_cost + header(Mode::Byte) + 8, best_state, true);
        if alphanumeric_value(c).is_some() {
            for (k, next) in [(0usize, 2usize), (1, 1)] {
                // From an even count a character begins a new pair (6 bits); from an odd one it completes it (5 more).
                if here[1 + k] != NONE {
                    offer(next, here[1 + k] + if k == 0 { 6 } else { 5 }, 1 + k, false);
                }
            }
            offer(2, best_cost + header(Mode::Alphanumeric) + 6, best_state, true);
        }
        if c.is_ascii_digit() {
            for (k, next, add) in [(0usize, 4usize, 4usize), (1, 5, 3), (2, 3, 3)] {
                if here[3 + k] != NONE {
                    offer(next, here[3 + k] + add, 3 + k, false);
                }
            }
            offer(4, best_cost + header(Mode::Numeric) + 4, best_state, true);
        }
        best[i + 1] = (0..6).filter(|&s| cost[i + 1][s] != NONE).map(|s| (cost[i + 1][s], s)).min().unwrap_or((NONE, 0));
    }
    // Walk back, marking where each segment begins.
    let mut modes = vec![Mode::Byte; n];
    let mut begins = vec![false; n];
    let mut state = best[n].1;
    for i in (0..n).rev() {
        modes[i] = match state {
            0 => Mode::Byte,
            1 | 2 => Mode::Alphanumeric,
            _ => Mode::Numeric,
        };
        let (previous, new) = from[i + 1][state];
        begins[i] = new;
        state = previous;
    }
    let mut out: Vec<Segment> = Vec::new();
    for i in 0..n {
        if begins[i] || out.is_empty() {
            out.push(Segment { mode: modes[i], start: i, len: 0 });
        }
        if let Some(last) = out.last_mut() {
            last.len += 1;
        }
    }
    // A count has only so many bits: a stretch too long for it goes in more than one segment.
    let mut split = Vec::new();
    for segment in out {
        let most = (1usize << segment.mode.count_bits(version)) - 1;
        let mut at = 0;
        while at < segment.len {
            let len = most.min(segment.len - at);
            split.push(Segment { mode: segment.mode, start: segment.start + at, len });
            at += len;
        }
    }
    split
}

/// Bits the segments take, with their mode indicators and counts.
fn segments_bits(segments: &[Segment], version: usize) -> usize {
    segments.iter().map(|s| 4 + s.mode.count_bits(version) + s.mode.data_bits(s.len)).sum()
}

/// The smallest version, from `least` on, that holds the data cut the cheapest way at this level.
pub fn version_for_data(data: &[u8], ecc: Ecc, least: usize) -> Option<usize> {
    let mut by_class: [Option<Vec<Segment>>; 3] = [None, None, None];
    (least.clamp(1, 40)..=40).find(|&v| {
        let class = if v <= 9 { 0 } else if v <= 26 { 1 } else { 2 };
        let cut = by_class[class].get_or_insert_with(|| segments(data, v));
        segments_bits(cut, v) <= data_codewords(v, ecc) * 8
    })
}

/// The smallest version that holds `len` bytes at this level, from `least` on (byte mode only; the tests compare with it).
#[cfg(test)]
pub fn version_for(len: usize, ecc: Ecc, least: usize) -> Option<usize> {
    (least.clamp(1, 40)..=40).find(|&v| len <= capacity(v, ecc))
}

/// Makes the code for the bytes. `least` is the smallest version to use; `mask` fixes the mask (0 to 7), else the
/// one with the lowest penalty is used.
pub fn encode(data: &[u8], ecc: Ecc, least: usize, mask: Option<u8>) -> Result<Qr, String> {
    let version = version_for_data(data, ecc, least).ok_or_else(|| {
        crate::i18n::tf!("That is too much for a QR code: {} bytes, and at most {} fit at this error correction (more if it is only digits or capital letters).", data.len(), capacity(40, ecc))
    })?;
    let codewords = codewords_for(data, version, ecc);
    let size = size_of(version);
    let mut grid = Grid::new(version);
    grid.draw_codewords(&codewords);
    let mask = match mask {
        Some(m) => m.min(7),
        None => {
            let mut best = (u32::MAX, 0u8);
            for m in 0..8u8 {
                grid.apply_mask(m);
                grid.draw_format(ecc, m);
                let p = grid.penalty();
                grid.apply_mask(m);
                if p < best.0 {
                    best = (p, m);
                }
            }
            best.1
        }
    };
    grid.apply_mask(mask);
    grid.draw_format(ecc, mask);
    Ok(Qr { version, ecc, mask, size, dark: grid.dark })
}

/// The bits of the segments, before the terminator and padding.
fn data_bits(data: &[u8], version: usize) -> Vec<bool> {
    let mut bits: Vec<bool> = Vec::new();
    let put = |value: u32, count: usize, bits: &mut Vec<bool>| {
        for i in (0..count).rev() {
            bits.push((value >> i) & 1 == 1);
        }
    };
    for segment in segments(data, version) {
        let text = &data[segment.start..segment.start + segment.len];
        put(segment.mode.indicator(), 4, &mut bits);
        put(segment.len as u32, segment.mode.count_bits(version), &mut bits);
        match segment.mode {
            Mode::Byte => {
                for &b in text {
                    put(u32::from(b), 8, &mut bits);
                }
            }
            Mode::Numeric => {
                for group in text.chunks(3) {
                    let value = group.iter().fold(0u32, |n, &d| n * 10 + u32::from(d - b'0'));
                    put(value, [0, 4, 7, 10][group.len()], &mut bits);
                }
            }
            Mode::Alphanumeric => {
                for pair in text.chunks(2) {
                    let value = pair.iter().fold(0u32, |n, &c| n * 45 + alphanumeric_value(c).unwrap_or(0));
                    put(value, if pair.len() == 2 { 11 } else { 6 }, &mut bits);
                }
            }
        }
    }
    bits
}

/// The data and error correction codewords, in the order they are placed (blocks interleaved).
pub fn codewords_for(data: &[u8], version: usize, ecc: Ecc) -> Vec<u8> {
    let total_data = data_codewords(version, ecc);
    // The bit stream: each segment's mode and count and characters, a terminator, padding.
    let mut bits = data_bits(data, version);
    let put = |value: u32, count: usize, bits: &mut Vec<bool>| {
        for i in (0..count).rev() {
            bits.push((value >> i) & 1 == 1);
        }
    };
    let room = total_data * 8;
    let terminator = (room - bits.len()).min(4);
    put(0, terminator, &mut bits);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut bytes: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0u8, |a, &b| a << 1 | u8::from(b))).collect();
    let mut pad = [0xEC, 0x11].into_iter().cycle();
    while bytes.len() < total_data {
        bytes.push(pad.next().unwrap_or(0));
    }

    let blocks = usize::from(BLOCKS[ecc.index()][version - 1]);
    let ecc_len = usize::from(ECC_PER_BLOCK[ecc.index()][version - 1]);
    let raw = raw_modules(version) / 8;
    let short_blocks = blocks - raw % blocks;
    let short_len = raw / blocks;
    let divisor = rs_divisor(ecc_len);
    let mut parts: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut at = 0;
    for i in 0..blocks {
        let len = short_len - ecc_len + usize::from(i >= short_blocks);
        let chunk = bytes[at..at + len].to_vec();
        at += len;
        let check = rs_remainder(&chunk, &divisor);
        parts.push((chunk, check));
    }
    let mut out = Vec::with_capacity(raw);
    for i in 0..=(short_len - ecc_len) {
        for (b, (chunk, _)) in parts.iter().enumerate() {
            // A short block has one codeword fewer.
            if i != short_len - ecc_len || b >= short_blocks {
                out.push(chunk[i]);
            }
        }
    }
    for i in 0..ecc_len {
        for (_, check) in &parts {
            out.push(check[i]);
        }
    }
    out
}

/// The modules while the code is built: which are patterns, and which are dark.
struct Grid {
    size: usize,
    version: usize,
    dark: Vec<bool>,
    function: Vec<bool>,
}

impl Grid {
    fn new(version: usize) -> Grid {
        let size = size_of(version);
        let mut g = Grid { size, version, dark: vec![false; size * size], function: vec![false; size * size] };
        g.draw_patterns();
        g
    }

    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.function[y * self.size + x] = true;
    }

    fn alignment_positions(&self) -> Vec<usize> {
        let v = self.version;
        if v == 1 {
            return Vec::new();
        }
        let n = v / 7 + 2;
        let step = if v == 32 { 26 } else { (v * 4 + n * 2 + 1) / (n * 2 - 2) * 2 };
        let mut out = vec![0; n];
        let mut pos = self.size - 7;
        for i in (1..n).rev() {
            out[i] = pos;
            pos = pos.wrapping_sub(step);
        }
        out[0] = 6;
        out
    }

    fn draw_patterns(&mut self) {
        let size = self.size;
        for i in 0..size {
            self.set(6, i, i % 2 == 0);
            self.set(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3usize, 3usize), (size - 4, 3), (3, size - 4)] {
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                    if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
                        continue;
                    }
                    let d = dx.abs().max(dy.abs());
                    self.set(x as usize, y as usize, d != 2 && d != 4);
                }
            }
        }
        let pos = self.alignment_positions();
        let n = pos.len();
        for i in 0..n {
            for j in 0..n {
                // Not over the three finders.
                if (i == 0 && j == 0) || (i == 0 && j == n - 1) || (i == n - 1 && j == 0) {
                    continue;
                }
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        let d = dx.abs().max(dy.abs());
                        self.set((pos[i] as i32 + dx) as usize, (pos[j] as i32 + dy) as usize, d != 1);
                    }
                }
            }
        }
        // Reserve the format and version areas (drawn properly later).
        self.draw_format(Ecc::L, 0);
        self.draw_version();
    }

    fn draw_format(&mut self, ecc: Ecc, mask: u8) {
        let data = (ecc.format_bits() << 3) | u32::from(mask);
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = ((data << 10) | rem) ^ 0x5412;
        let bit = |i: u32| (bits >> i) & 1 == 1;
        let size = self.size;
        for i in 0..=5 {
            self.set(8, i, bit(i as u32));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i as u32));
        }
        for i in 0..8 {
            self.set(size - 1 - i, 8, bit(i as u32));
        }
        for i in 8..15 {
            self.set(8, size - 15 + i, bit(i as u32));
        }
        // The one module that is always dark.
        self.set(8, size - 8, true);
    }

    fn draw_version(&mut self) {
        if self.version < 7 {
            return;
        }
        let mut rem = self.version as u32;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
        }
        let bits = ((self.version as u32) << 12) | rem;
        for i in 0..18 {
            let on = (bits >> i) & 1 == 1;
            let a = self.size - 11 + i % 3;
            let b = i / 3;
            self.set(a, b, on);
            self.set(b, a, on);
        }
    }

    /// Puts the codewords in the free modules, in the zigzag the standard gives.
    fn draw_codewords(&mut self, data: &[u8]) {
        let size = self.size;
        let mut i = 0usize;
        let mut right = size as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..size {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let upward = ((right + 1) & 2) == 0;
                    let y = if upward { size - 1 - vert } else { vert };
                    if !self.function[y * size + x] && i < data.len() * 8 {
                        self.dark[y * size + x] = (data[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    /// Flips the modules a mask covers (twice puts them back).
    fn apply_mask(&mut self, mask: u8) {
        for y in 0..self.size {
            for x in 0..self.size {
                if self.function[y * self.size + x] {
                    continue;
                }
                let flip = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                if flip {
                    self.dark[y * self.size + x] ^= true;
                }
            }
        }
    }

    /// The standard's four penalties added up: long runs, 2 by 2 blocks, finder-like patterns, and dark/light balance.
    fn penalty(&self) -> u32 {
        let n = self.size;
        let at = |x: usize, y: usize| self.dark[y * n + x];
        let mut total = 0u32;
        for transpose in [false, true] {
            let get = |a: usize, b: usize| if transpose { at(b, a) } else { at(a, b) };
            for a in 0..n {
                let mut run = 1;
                for b in 1..n {
                    if get(a, b) == get(a, b - 1) {
                        run += 1;
                    } else {
                        if run >= 5 {
                            total += 3 + (run - 5);
                        }
                        run = 1;
                    }
                }
                if run >= 5 {
                    total += 3 + (run - 5);
                }
                // 1:1:3:1:1 with four light modules on a side.
                for b in 0..n.saturating_sub(10) {
                    let window: Vec<bool> = (0..11).map(|k| get(a, b + k)).collect();
                    const P1: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
                    const P2: [bool; 11] = [false, false, false, false, true, false, true, true, true, false, true];
                    if window == P1 || window == P2 {
                        total += 40;
                    }
                }
            }
        }
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let c = at(x, y);
                if c == at(x + 1, y) && c == at(x, y + 1) && c == at(x + 1, y + 1) {
                    total += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|&&d| d).count();
        let all = n * n;
        let k = (dark * 20).abs_diff(all * 10).div_ceil(all);
        let k = k.saturating_sub(1);
        total + 10 * k as u32
    }
}

#[cfg(test)]
#[path = "qr_code_tests.rs"]
mod tests;

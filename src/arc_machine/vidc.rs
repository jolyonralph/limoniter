//! VIDC, the Archimedes' video controller: the picture, drawn as its beam goes from its own registers (so any mode
//! a program makes up works, and a change to the palette or to a register part-way down the screen, or across a
//! line, is seen from there on), and its eight-channel sound. Written from the VL86C310's data sheet.
//!
//! Times in here are in 48ths of a microsecond, in which the processor's clock and all four pixel rates come out
//! whole.

use super::memc::Memc;

/// 48ths of a microsecond to a tick of the 8 MHz clock.
pub const TICK: u64 = 6;
/// A line of an ordinary television mode, for when the registers don't say anything sensible yet.
const USUAL_LINE: u64 = 64 * 48;
const USUAL_LINES: u32 = 312;
/// The most of a line that's kept, in pixels, and the most lines.
const WIDEST: usize = 1600;
const TALLEST: usize = 1100;
const BLACK: u32 = 0xFF00_0000;

/// A frame's picture, when its last line has been drawn.
#[derive(Clone, Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// How wide it's shown for its height.
    pub aspect: f32,
    pub pixels: Vec<u8>,
}

pub struct Vidc {
    /// The sixteen logical colours, the border and the pointer's three, as RGBA words.
    colours: [u32; 20],
    /// The same as they were written, for the 8-bit modes to change some bits of.
    raw: [u16; 20],
    /// The 256 colours of the 8-bit modes, worked out again when the palette changes.
    wide: Vec<u32>,
    wide_stale: bool,
    /// The horizontal and vertical registers, from 80 to BC by four.
    timing: [u32; 16],
    pub control: u32,
    /// Where each sound channel comes from, 1 (left) to 7 (right).
    stereo: [u8; 8],
    /// The sound's register: the microseconds for each byte, less two.
    sound_rate: u32,

    /// When this line began, which it is from the frame's start, and how far across it has been drawn.
    line_start: u64,
    pub line: u32,
    drawn: i32,
    /// The next word of the picture: its address, its bits not shown yet, and how many.
    fetch: u32,
    word: u32,
    bits: u32,
    pointer_fetch: u32,
    pointer_line: u64,
    pointer_here: bool,
    pub flyback: bool,
    /// The raster as drawn this frame, each line as wide as `WIDEST`, with each line's pixel rate.
    raster: Vec<u32>,
    rates: Vec<u64>,
    pub picture: Picture,
    pub frames: u64,
}

impl Default for Vidc {
    fn default() -> Vidc {
        Vidc {
            colours: [BLACK; 20],
            raw: [0; 20],
            wide: vec![BLACK; 256],
            wide_stale: true,
            timing: [0; 16],
            control: 0,
            stereo: [4; 8],
            sound_rate: 6,
            line_start: 0,
            line: 0,
            drawn: 0,
            fetch: 0,
            word: 0,
            bits: 0,
            pointer_fetch: 0,
            pointer_line: 0,
            pointer_here: false,
            flyback: false,
            raster: vec![BLACK; WIDEST * 320],
            rates: vec![4; 320],
            picture: Picture::default(),
            frames: 0,
        }
    }
}

/// A colour as VIDC has it, four bits each of red, green and blue from the bottom up, as an RGBA word.
fn rgba(raw: u16) -> u32 {
    let raw = u32::from(raw);
    BLACK | ((raw & 15) * 0x11) | (((raw >> 4) & 15) * 0x1100) | (((raw >> 8) & 15) * 0x11_0000)
}

impl Vidc {
    /// 48ths of a microsecond to a pixel: at 8, 12, 16 or 24 MHz.
    fn pixel(&self) -> u64 {
        [6, 4, 3, 2][(self.control & 3) as usize]
    }

    /// Bits to a pixel, as a power of two: 1, 2, 4 or 8.
    fn depth(&self) -> u32 {
        (self.control >> 2) & 3
    }

    fn horizontal(&self, register: usize, extra: i32) -> i32 {
        (self.timing[register] >> 14) as i32 * 2 + extra
    }

    /// The start and end of the shown part of a line, in pixels: it begins later, the fewer bits there are to each,
    /// as VIDC holds back for its first word.
    fn across(&self) -> (i32, i32) {
        let late = [19, 11, 7, 5][self.depth() as usize];
        (self.horizontal(3, late), self.horizontal(4, late))
    }

    /// Whether a line is between two of the vertical registers.
    fn between(&self, from: usize, to: usize) -> bool {
        self.line > self.timing[from] >> 14 && self.line <= self.timing[to] >> 14
    }

    fn line_length(&self) -> u64 {
        let length = self.horizontal(0, 2) as u64 * self.pixel();
        if length < 400 * TICK { USUAL_LINE } else { length }
    }

    fn lines(&self) -> u32 {
        let lines = (self.timing[8] >> 14) + 1;
        if lines < 32 { USUAL_LINES } else { lines }
    }

    /// When this line ends, in ticks of the 8 MHz clock.
    pub fn line_ends(&self) -> u64 {
        (self.line_start + self.line_length()).div_ceil(TICK)
    }

    /// How long a line is, in the same ticks.
    pub fn line_ticks(&self) -> u64 {
        self.line_length() / TICK
    }

    /// A write: the register's in the top byte. What was already drawn has been (see `draw`).
    pub fn write(&mut self, value: u32) {
        let register = (value >> 24) & 0xFC;
        match register {
            0x00..=0x4C => {
                let n = (register >> 2) as usize;
                self.raw[n] = value as u16 & 0x1FFF;
                self.colours[n] = rgba(self.raw[n]);
                self.wide_stale |= n < 16;
            }
            0x60..=0x7C => self.stereo[(((register >> 2) + 7) & 7) as usize] = (value & 7) as u8,
            0x80..=0xBC => self.timing[((register - 0x80) >> 2) as usize] = value & 0xFF_FFFF,
            0xC0 => self.sound_rate = value & 0xFF,
            0xE0 => self.control = value & 0xFFFF,
            _ => {}
        }
    }

    /// The 8-bit modes' colours: the bottom four bits choose one of the palette's sixteen, and the top four take
    /// the place of its top bit of blue, its top two of green and its top bit of red.
    fn widen(&mut self) {
        for (byte, colour) in self.wide.iter_mut().enumerate() {
            let raw = self.raw[byte & 15] & 0x737;
            let byte = byte as u16;
            *colour = rgba(raw | (byte & 0x10) >> 1 | (byte & 0x60) << 1 | (byte & 0x80) << 4);
        }
        self.wide_stale = false;
    }

    /// Whether the picture is being fetched on this line, and how many ticks the memory is taken from the processor
    /// for it: five for each sixteen bytes.
    pub fn stolen(&self) -> u32 {
        if !self.between(11, 12) {
            return 0;
        }
        let (from, to) = self.across();
        ((to - from).max(0) as u32).min(4096) * (1 << self.depth()) / 128 * 5
    }

    /// Draws as far as a time, in the 8 MHz clock's ticks, on this line.
    pub fn draw(&mut self, now: u64, memc: &Memc, ram: &[u32]) {
        let x = ((now * TICK).saturating_sub(self.line_start) / self.pixel()).min(WIDEST as u64) as i32;
        self.draw_to(x, memc, ram);
    }

    fn draw_to(&mut self, to: i32, memc: &Memc, ram: &[u32]) {
        let from = self.drawn;
        if to <= from {
            return;
        }
        self.drawn = to;
        let row = self.line as usize * WIDEST;
        if self.line as usize >= TALLEST {
            return;
        }
        if self.raster.len() < row + WIDEST {
            self.raster.resize(row + WIDEST, BLACK);
            self.rates.resize(self.line as usize + 1, 4);
        }
        self.rates[self.line as usize] = self.pixel();
        let at = |x: i32| row + x as usize;
        self.raster[at(from)..at(to)].fill(BLACK);
        if self.between(10, 13) {
            let (left, right) = (self.horizontal(2, 1).clamp(from, to), self.horizontal(5, 1).clamp(from, to));
            if left < right {
                self.raster[at(left)..at(right)].fill(self.colours[16]);
            }
        }
        if self.between(11, 12) && memc.video_on() {
            let (left, right) = self.across();
            let (left, right) = (left.clamp(from, to), right.clamp(from, to));
            if left < right {
                if self.wide_stale && self.depth() == 3 {
                    self.widen();
                }
                let bits = 1 << self.depth();
                let mask = (1u32 << bits) - 1;
                let colours: &[u32] = if bits == 8 { &self.wide } else { &self.colours };
                for pixel in &mut self.raster[row + left as usize..row + right as usize] {
                    if self.bits == 0 {
                        self.word = ram[(self.fetch >> 2) as usize & (ram.len() - 1)];
                        self.bits = 32;
                        // The last sixteen bytes of the buffer are followed by its first.
                        self.fetch = if self.fetch == memc.vend + 12 { memc.vstart } else { (self.fetch + 4) & 0x7_FFFF };
                    }
                    *pixel = colours[(self.word & mask) as usize];
                    self.word >>= bits;
                    self.bits -= bits;
                }
            }
        }
        if self.pointer_here {
            let start = (self.timing[6] >> 13) as i32 + 6;
            for x in start.max(from)..(start + 32).min(to) {
                let colour = (self.pointer_line >> ((x - start) * 2)) as usize & 3;
                if colour != 0 {
                    self.raster[row + x as usize] = self.colours[16 + colour];
                }
            }
        }
    }

    /// Ends the line, at its end, and starts the next; whether the flyback has just begun.
    pub fn next_line(&mut self, memc: &Memc, ram: &[u32]) -> bool {
        let length = self.line_length();
        self.draw_to(((length / self.pixel()) as usize).min(WIDEST) as i32, memc, ram);
        self.line_start += length;
        self.drawn = 0;
        self.line += 1;
        let mut flyback = false;
        if self.line >= self.lines() {
            self.finish_picture();
            self.line = 0;
            self.pointer_fetch = memc.cinit;
        }
        if self.line == (self.timing[12] >> 14) + 1 && !self.flyback {
            (self.flyback, flyback) = (true, true);
        }
        if self.line == (self.timing[11] >> 14) + 1 {
            self.flyback = false;
            // MEMC goes back to the start of the picture.
            (self.fetch, self.bits) = (memc.vinit, 0);
        }
        self.pointer_here = self.between(14, 15) && memc.video_on();
        if self.pointer_here {
            let word = |address: u32| u64::from(ram[(address >> 2) as usize & (ram.len() - 1)]);
            self.pointer_line = word(self.pointer_fetch) | word(self.pointer_fetch + 4) << 32;
            self.pointer_fetch = (self.pointer_fetch + 8) & 0x7_FFFF;
        }
        flyback
    }

    /// The frame's picture: the border and what's in it, cut out of the raster.
    fn finish_picture(&mut self) {
        self.frames += 1;
        let pixel = self.pixel();
        let (mut left, mut right) = (self.horizontal(2, 1), self.horizontal(5, 1));
        let (mut top, mut bottom) = (self.timing[10] >> 14, self.timing[13] >> 14);
        (top, bottom) = (top + 1, (bottom + 1).min(self.lines()));
        let have = self.raster.len() / WIDEST;
        if right - left < 64 || bottom < top + 32 {
            // Nothing sensible set up: a black screen of the usual size.
            self.picture = Picture { width: 640, height: 256, aspect: 4.0 / 3.0, pixels: [0, 0, 0, 255].repeat(640 * 256) };
            return;
        }
        // A wide border is cut down to about what a monitor shows round the picture.
        let (inner_left, inner_right) = self.across();
        let (inner_top, inner_bottom) = ((self.timing[11] >> 14) + 1, (self.timing[12] >> 14) + 1);
        let most_across = (inner_right - inner_left).max(64) / 12;
        let most_down = inner_bottom.saturating_sub(inner_top).max(32) / 10;
        if inner_right > inner_left && inner_bottom > inner_top {
            (left, right) = (left.max(inner_left - most_across), right.min(inner_right + most_across));
            (top, bottom) = (top.max(inner_top.saturating_sub(most_down)), bottom.min(inner_bottom + most_down));
        }
        let (left, right) = (left.clamp(0, WIDEST as i32) as usize, right.clamp(0, WIDEST as i32) as usize);
        let bottom = (bottom as usize).min(have).min(TALLEST);
        let top = (top as usize).min(bottom);
        let (width, height) = (right.saturating_sub(left), bottom - top);
        if width == 0 || height == 0 {
            return;
        }
        let mut pixels = Vec::with_capacity(width * height * 4);
        for line in top..bottom {
            let row = &self.raster[line * WIDEST..(line + 1) * WIDEST];
            let rate = self.rates.get(line).copied().unwrap_or(pixel);
            if rate == pixel {
                pixels.extend(row[left..right].iter().flat_map(|p| p.to_le_bytes()));
            } else {
                // A line at another pixel rate than the frame ended in, on the same scale as the rest.
                pixels.extend((left..right).flat_map(|x| row[((x as u64 * pixel / rate) as usize).min(WIDEST - 1)].to_le_bytes()));
            }
        }
        // How much of the line's time and of the frame's lines is seen gives its shape on a four by three screen.
        let across = width as f32 * pixel as f32 / self.line_length() as f32;
        let down = height as f32 / self.lines() as f32;
        self.picture = Picture { width, height, aspect: (across / down * 1.64).clamp(0.5, 3.0), pixels };
    }

    /// Where the pointer is, in pixels and lines from the top left of the picture's shown part, if it's on: for the
    /// panel, which moves the mouse until it's under the computer's own. The shape's own first row and column with
    /// anything in them are its corner, as RISC OS leaves room round them.
    pub fn pointer(&self, memc: &Memc, ram: &[u32]) -> Option<(i32, i32)> {
        let (first, last) = (self.timing[14] >> 14, self.timing[15] >> 14);
        let rows = last.checked_sub(first)?.min(64);
        let word = |address: u32| u64::from(ram[(address >> 2) as usize & (ram.len() - 1)]);
        let row = |n: u32| word(memc.cinit + n * 8) | word(memc.cinit + n * 8 + 4) << 32;
        let top = (0..rows).find(|n| row(*n) != 0)?;
        let left = (0..rows).map(|n| row(n).trailing_zeros() as i32 / 2).min()?;
        Some(((self.timing[6] >> 13) as i32 + 6 + left - self.across().0, (first + top) as i32 - (self.timing[11] >> 14) as i32))
    }

    /// The shown part's place in the picture given out (left, top, width and height), in its pixels.
    pub fn shown(&self) -> (i32, i32, i32, i32) {
        let (from, to) = self.across();
        let (top, bottom) = ((self.timing[11] >> 14) as i32 + 1, (self.timing[12] >> 14) as i32 + 1);
        let left = self.horizontal(2, 1).max(from - (to - from).max(64) / 12).max(0);
        let first = (self.timing[10] >> 14) as i32 + 1;
        (from - left, top - first.max(top - (bottom - top).max(32) / 10), to - from, bottom - top)
    }

    /// The microseconds each byte of sound lasts.
    pub fn sound_period(&self) -> u64 {
        u64::from(self.sound_rate) + 2
    }

    /// A byte of sound as its channel plays it: left and right.
    pub fn sound(&self, channel: usize, byte: u8) -> (f32, f32) {
        // Logarithmic: the top three bits double it, the next four are the steps between, and the last is the sign.
        let (chord, point) = (u32::from(byte >> 5), u32::from((byte >> 1) & 15));
        let size = ((point * 2 + 33) << chord) - 33;
        let level = size as f32 / 8031.0 * if byte & 1 != 0 { -1.0 } else { 1.0 };
        let right = [0.5, 0.0, 0.17, 0.33, 0.5, 0.67, 0.83, 1.0][usize::from(self.stereo[channel & 7])];
        (level * (1.0 - right), level * right)
    }
}

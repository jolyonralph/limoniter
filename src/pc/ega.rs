//! IBM's Enhanced Graphics Adapter (64K to 256K) and the VGA that grew from it (256K), which share most of their
//! insides: the sequencer, the graphics controller, the attribute controller and the CRT controller, and on the VGA
//! the DAC as well. Written for Limoniter from IBM's EGA and VGA Technical References and Michael Abrash's Graphics
//! Programming Black Book (on the latches, the write modes, the split screen and the timing of the start address and
//! panning); no emulator's code.
//!
//! The memory is four planes. A CPU write goes through the graphics controller: the data rotated, or the set/reset
//! value, or the latches, combined with the latches by the logical function, through the bit mask, into the planes the
//! sequencer's map mask allows. A read loads all four latches and gives one plane's byte (read mode 0) or the colour
//! compare of all four (read mode 1). Chain 4 (the VGA's mode 13h), odd/even (text and the CGA's modes) and planar
//! addressing are the sequencer's memory mode and the graphics controller's miscellaneous register.
//!
//! The CRT controller counts the frame in lines, and the picture is drawn a line at a time as the frame passes, so
//! what a program changes between lines (the palette, the DAC, the panning, the line compare) shows where a monitor
//! would show it. Changes within a line take effect from the next one. The start address is taken at the start of the
//! vertical retrace, the panning at each line, and the line compare resets the address (and, on the VGA if the
//! attribute controller says, the panning) from the line after it matches: the split screen.
//!
//! On the EGA the attribute controller's six bits drive the monitor directly: an Enhanced Colour Display shows them
//! as two bits each of red, green and blue in its 350-line modes, and as RGBI (with brown) in its 200-line modes,
//! which it tells apart by the vertical sync's polarity, as the real one does. On the VGA they (with the colour
//! select register) index the DAC's 256 colours of 18 bits.
//!
//! Clocks: `run_to` takes the PC's 14.318 MHz dots since power-on (the 8088's clock times three), as CGA does; the
//! card turns them into its own dot clock (14.318 or 16.257 MHz on the EGA, 25.175 or 28.322 MHz on the VGA).

use super::bus::{Answer, Cycle};

/// The PC's crystal, which `run_to`'s dots count.
pub const SYSTEM_HZ: u64 = 14_318_180;
/// The largest picture kept, in the card's own dots and lines.
pub const MAX_WIDTH: usize = 1024;
pub const MAX_HEIGHT: usize = 600;
/// Wait states a CPU access to the card's memory or ports is held for: an 8-bit card that answers in good time
/// (approximate; the real cards vary with what the CRTC is fetching).
pub const MEMORY_WAIT: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// IBM's EGA with 64, 128 or 256K.
    Ega { kilobytes: u32 },
    /// IBM's VGA (as on the PS/2's board, or its ISA card), 256K.
    Vga,
}

/// The monitor on an EGA (the VGA's is always its analogue one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Monitor {
    /// IBM 5154 Enhanced Colour Display: 350 lines in 64 colours, and 200 lines in the CGA's 16.
    Enhanced,
    /// IBM 5153 Colour Display: 200 lines, RGBI only.
    Colour,
    /// IBM 5151 Monochrome Display: 350 lines, video and intensity.
    Mono,
}

/// The 16 RGBI colours as a 200-line monitor shows them (the 5153's and 5154's brown).
pub const RGBI: [[u8; 3]; 16] = super::cga::RGBI;

pub struct Ega {
    pub model: Model,
    pub monitor: Monitor,
    pub planes: [Vec<u8>; 4],
    plane_mask: usize,
    pub latch: [u8; 4],
    /// Miscellaneous output (3C2h).
    pub misc: u8,
    pub seq_index: u8,
    pub seq: [u8; 5],
    pub gc_index: u8,
    pub gc: [u8; 9],
    pub ac_index: u8,
    /// The attribute controller's flip-flop: false while it waits for an index.
    ac_data_next: bool,
    pub ac: [u8; 21],
    pub crtc_index: u8,
    pub crtc: [u8; 25],
    pub feature: u8,
    /// The EGA's configuration switches, read a bit at a time through input status 0.
    pub switches: u8,
    /// The VGA's DAC: 256 colours of three 6-bit levels.
    pub dac: [[u8; 3]; 256],
    pub dac_mask: u8,
    dac_write: u8,
    dac_read: u8,
    dac_part: usize,
    dac_reading: bool,
    dac_latch: [u8; 3],
    /// Time: the PC's dots last brought up to, the card's own dots left over as a fraction, the line and the dot
    /// within it.
    pub sys_dot: u64,
    frac: u64,
    pub line: u32,
    pub line_dot: u64,
    /// The address the display starts from this frame (taken at the vertical retrace).
    latched_start: u32,
    row_start: u32,
    ra: u32,
    second_scan: bool,
    pan_reset: bool,
    pub frames: u64,
    drawing: Vec<u8>,
    drawing_w: usize,
    drawing_h: usize,
    /// The last whole picture, RGBA, `shown_w` by `shown_h`.
    pub shown: Vec<u8>,
    pub shown_w: usize,
    pub shown_h: usize,
    vint_pending: bool,
}

/// The VGA's DAC at power-on (before its BIOS loads it): the EGA's 64 colours over and over, which is near enough.
fn ega_level(bits: u8, high: u8, low: u8) -> u8 {
    // Two bits of one primary: the high one worth 2/3, the low one 1/3, in 6-bit DAC levels.
    (bits >> high & 1) * 0x2A + (bits >> low & 1) * 0x15
}

/// An EGA palette value (rgbRGB) as 6-bit DAC levels.
pub fn ega64(value: u8) -> [u8; 3] {
    [ega_level(value, 2, 5), ega_level(value, 1, 4), ega_level(value, 0, 3)]
}

fn level8(six: u8) -> u8 {
    let s = six & 0x3F;
    (s << 2) | (s >> 4)
}

impl Ega {
    pub fn new(model: Model, monitor: Monitor) -> Ega {
        let bytes = match model {
            Model::Ega { kilobytes } => (kilobytes.clamp(64, 256) * 1024 / 4) as usize,
            Model::Vga => 65536,
        };
        let mut dac = [[0u8; 3]; 256];
        for (i, d) in dac.iter_mut().enumerate() {
            *d = ega64(i as u8 & 0x3F);
        }
        Ega {
            model,
            monitor,
            planes: [vec![0; bytes], vec![0; bytes], vec![0; bytes], vec![0; bytes]],
            plane_mask: bytes - 1,
            latch: [0; 4],
            misc: 0,
            seq_index: 0,
            seq: [0; 5],
            gc_index: 0,
            gc: [0, 0, 0, 0, 0, 0, 0, 0, 0xFF],
            ac_index: 0,
            ac_data_next: false,
            ac: [0; 21],
            crtc_index: 0,
            crtc: [0; 25],
            feature: 0,
            switches: 0x09,
            dac,
            dac_mask: 0xFF,
            dac_write: 0,
            dac_read: 0,
            dac_part: 0,
            dac_reading: false,
            dac_latch: [0; 3],
            sys_dot: 0,
            frac: 0,
            line: 0,
            line_dot: 0,
            latched_start: 0,
            row_start: 0,
            ra: 0,
            second_scan: false,
            pan_reset: false,
            frames: 0,
            drawing: vec![0; MAX_WIDTH * MAX_HEIGHT * 4],
            drawing_w: 0,
            drawing_h: 0,
            shown: vec![0; MAX_WIDTH * MAX_HEIGHT * 4],
            shown_w: 0,
            shown_h: 0,
            vint_pending: false,
        }
    }

    pub fn is_vga(&self) -> bool {
        self.model == Model::Vga
    }

    /// The card's dot clock, Hz, as the miscellaneous output register picks it.
    pub fn dot_hz(&self) -> u64 {
        match (self.is_vga(), (self.misc >> 2) & 3) {
            (true, 1) => 28_322_000,
            (true, _) => 25_175_000,
            (false, 1) => 16_257_000,
            (false, _) => SYSTEM_HZ,
        }
    }

    // ---- The CRT controller's numbers ----

    fn overflow_bit(&self, bit: u8) -> u32 {
        u32::from(self.crtc[7] >> bit & 1)
    }

    /// Dots in a character: 8 or 9.
    pub fn char_width(&self) -> u32 {
        if self.seq[1] & 1 != 0 { 8 } else { 9 }
    }

    /// Whether the dot clock is halved (the 320- and 40-column modes).
    fn half_clock(&self) -> bool {
        self.seq[1] & 0x08 != 0
    }

    /// The card's dots in a line.
    pub fn line_length(&self) -> u64 {
        let extra = if self.is_vga() { 5 } else { 2 };
        let chars = u64::from(self.crtc[0]) + extra;
        (chars * u64::from(self.char_width()) * if self.half_clock() { 2 } else { 1 }).max(16)
    }

    /// Characters shown in a line.
    pub fn displayed_chars(&self) -> u32 {
        u32::from(self.crtc[1]) + 1
    }

    /// Lines in a frame.
    pub fn total_lines(&self) -> u32 {
        let mut v = u32::from(self.crtc[6]) | self.overflow_bit(0) << 8;
        if self.is_vga() {
            v |= self.overflow_bit(5) << 9;
            v + 2
        } else {
            v + 1
        }
    }

    /// Lines shown in a frame.
    pub fn displayed_lines(&self) -> u32 {
        let mut v = u32::from(self.crtc[0x12]) | self.overflow_bit(1) << 8;
        if self.is_vga() {
            v |= self.overflow_bit(6) << 9;
        }
        v + 1
    }

    pub fn retrace_start(&self) -> u32 {
        let mut v = u32::from(self.crtc[0x10]) | self.overflow_bit(2) << 8;
        if self.is_vga() {
            v |= self.overflow_bit(7) << 9;
        }
        v
    }

    /// The line after the last of the vertical retrace: it ends when the line counter's low four bits match.
    pub fn retrace_end(&self) -> u32 {
        let start = self.retrace_start();
        let n = (u32::from(self.crtc[0x11]) & 0x0F).wrapping_sub(start) & 0x0F;
        start + if n == 0 { 16 } else { n }
    }

    pub fn line_compare(&self) -> u32 {
        let mut v = u32::from(self.crtc[0x18]) | self.overflow_bit(4) << 8;
        if self.is_vga() {
            v |= u32::from(self.crtc[9] >> 6 & 1) << 9;
        }
        v
    }

    pub fn start_address(&self) -> u32 {
        u32::from(self.crtc[0x0C]) << 8 | u32::from(self.crtc[0x0D])
    }

    fn cursor_address(&self) -> u32 {
        u32::from(self.crtc[0x0E]) << 8 | u32::from(self.crtc[0x0F])
    }

    fn crtc_port_base(&self) -> u16 {
        if self.misc & 1 != 0 { 0x3D0 } else { 0x3B0 }
    }

    /// The plane address the CRTC fetches for memory address `ma` on row-scan line `ra`.
    fn display_address(&self, ma: u32, ra: u32) -> usize {
        let c = &self.crtc;
        let mut a = if self.is_vga() && c[0x14] & 0x40 != 0 {
            (ma << 2) | ((ma >> 14) & 3)
        } else if c[0x17] & 0x40 == 0 {
            let top = if c[0x17] & 0x20 != 0 { ma >> 15 & 1 } else { ma >> 13 & 1 };
            (ma << 1) | top
        } else {
            ma
        };
        if c[0x17] & 1 == 0 {
            a = (a & !0x2000) | (ra & 1) << 13;
        }
        if c[0x17] & 2 == 0 {
            a = (a & !0x4000) | (ra >> 1 & 1) << 14;
        }
        a as usize & self.plane_mask
    }

    // ---- Time ----

    /// Brings the card up to the PC's dot `dot` (14.318 MHz since power-on).
    pub fn run_to(&mut self, dot: u64) {
        if dot <= self.sys_dot {
            return;
        }
        let total = u128::from(dot - self.sys_dot) * u128::from(self.dot_hz()) + u128::from(self.frac);
        self.sys_dot = dot;
        self.frac = (total % u128::from(SYSTEM_HZ)) as u64;
        let mut dots = (total / u128::from(SYSTEM_HZ)) as u64;
        loop {
            let len = self.line_length();
            if self.line_dot + dots < len {
                self.line_dot += dots;
                return;
            }
            dots -= len.saturating_sub(self.line_dot);
            self.line_dot = 0;
            self.end_line();
        }
    }

    /// Runs whole frames, for tests and for a machine that's paused but wants a picture.
    pub fn run_frames(&mut self, n: u64) {
        let target = self.frames + n;
        while self.frames < target {
            let d = self.sys_dot + 1000;
            self.run_to(d);
        }
    }

    fn end_line(&mut self) {
        let y = self.line;
        if y < self.displayed_lines() {
            if (y as usize) < MAX_HEIGHT {
                self.render_line(y as usize);
            }
            self.next_row(y);
        }
        self.line += 1;
        if self.line == self.retrace_start() {
            self.latched_start = self.start_address();
            if self.crtc[0x11] & 0x10 != 0 {
                self.vint_pending = true;
            }
        }
        if self.line >= self.total_lines() {
            self.new_frame();
        }
    }

    fn new_frame(&mut self) {
        self.line = 0;
        self.frames += 1;
        std::mem::swap(&mut self.drawing, &mut self.shown);
        self.shown_w = self.drawing_w;
        self.shown_h = self.drawing_h;
        self.drawing_w = 0;
        self.drawing_h = 0;
        self.row_start = self.latched_start + u32::from(self.crtc[8] >> 5 & 3);
        self.ra = u32::from(self.crtc[8] & 0x1F);
        self.second_scan = false;
        self.pan_reset = false;
    }

    /// After a displayed line: the next line's row and row-scan counters.
    fn next_row(&mut self, y: u32) {
        if y == self.line_compare() {
            self.row_start = 0;
            self.ra = 0;
            self.second_scan = false;
            if self.is_vga() && self.ac[0x10] & 0x20 != 0 {
                self.pan_reset = true;
            }
            return;
        }
        if self.is_vga() && self.crtc[9] & 0x80 != 0 && !self.second_scan {
            self.second_scan = true;
            return;
        }
        self.second_scan = false;
        if self.ra >= u32::from(self.crtc[9] & 0x1F) {
            self.ra = 0;
            self.row_start = self.row_start.wrapping_add(u32::from(self.crtc[0x13]) * 2) & 0xFFFF;
        } else {
            self.ra += 1;
        }
    }

    // ---- Drawing ----

    /// The 6-bit palette value (or the VGA's 8-bit DAC index) as RGB.
    fn output_rgb(&self, value: u8, direct: bool) -> [u8; 3] {
        if self.is_vga() {
            let index = if direct {
                value
            } else {
                let mut i = value & 0x3F;
                if self.ac[0x10] & 0x80 != 0 {
                    i = (i & 0x0F) | (self.ac[0x14] & 3) << 4;
                }
                i | (self.ac[0x14] & 0x0C) << 4
            };
            let c = self.dac[usize::from(index & self.dac_mask)];
            return [level8(c[0]), level8(c[1]), level8(c[2])];
        }
        match self.monitor {
            Monitor::Mono => {
                let video = value >> 3 & 1;
                let bright = value >> 4 & 1;
                let l = match (video, bright) {
                    (0, 0) => 0,
                    (0, _) => 0x40,
                    (_, 0) => 0xAA,
                    _ => 0xFF,
                };
                [l, l, l]
            }
            Monitor::Colour => RGBI[usize::from((value & 7) | (value >> 1 & 8))],
            Monitor::Enhanced if self.misc & 0x80 == 0 => RGBI[usize::from((value & 7) | (value >> 1 & 8))],
            Monitor::Enhanced => {
                let c = ega64(value);
                [level8(c[0]), level8(c[1]), level8(c[2])]
            }
        }
    }

    /// The overscan (border) colour.
    pub fn border_rgb(&self) -> [u8; 3] {
        self.output_rgb(self.ac[0x11], false)
    }

    fn render_line(&mut self, y: usize) {
        let chars = self.displayed_chars() as usize;
        let cw = self.char_width() as usize;
        let half = self.half_clock();
        let width = (chars * cw * if half { 2 } else { 1 }).min(MAX_WIDTH);
        self.drawing_w = self.drawing_w.max(width);
        self.drawing_h = self.drawing_h.max(y + 1);
        let mut row = vec![0u8; width * 4];
        let blanked = self.ac_index & 0x20 == 0 || self.crtc[0x17] & 0x80 == 0 || (self.is_vga() && self.seq[1] & 0x20 != 0);
        if blanked {
            for p in row.chunks_mut(4) {
                p[3] = 255;
            }
            self.drawing[y * MAX_WIDTH * 4..y * MAX_WIDTH * 4 + width * 4].copy_from_slice(&row);
            return;
        }
        let graphics = self.ac[0x10] & 1 != 0;
        let eight_bit = self.is_vga() && self.gc[5] & 0x40 != 0;
        let mut pan = usize::from(self.ac[0x13] & 0x0F);
        pan = if !graphics && cw == 9 { if pan >= 8 { 0 } else { pan + 1 } } else { pan & 7 };
        if self.pan_reset {
            pan = 0;
        }
        // Each character's dots, a character more than is shown so panning has something to bring in.
        let mut units = vec![0u8; (chars + 1) * cw];
        let div = if self.is_vga() && self.crtc[0x14] & 0x20 != 0 {
            4
        } else if self.crtc[0x17] & 0x08 != 0 {
            2
        } else {
            1
        };
        let enable = self.ac[0x12] & 0x0F;
        let blink_on = self.frames & 16 != 0;
        let cursor_on = self.frames & 8 != 0;
        for c in 0..=chars {
            let ma = self.row_start.wrapping_add((c / div) as u32);
            let at = self.display_address(ma, self.ra);
            let p = [self.planes[0][at], self.planes[1][at], self.planes[2][at], self.planes[3][at]];
            let out = &mut units[c * cw..(c + 1) * cw];
            if !graphics {
                self.text_char(ma, p, out, blink_on, cursor_on);
                for u in out.iter_mut() {
                    *u &= enable;
                }
            } else if eight_bit {
                for (i, u) in out.iter_mut().take(8).enumerate() {
                    *u = p[i / 2];
                }
            } else {
                for (i, u) in out.iter_mut().take(8).enumerate() {
                    let v = if self.gc[5] & 0x20 != 0 {
                        // Interleaved (the CGA's 4-colour modes): planes 0 and 2 give the first four pixels two
                        // bits each, planes 1 and 3 the last four.
                        let (lo, hi) = if i < 4 { (p[0], p[2]) } else { (p[1], p[3]) };
                        let sh = 6 - 2 * (i % 4);
                        (lo >> sh & 3) | (hi >> sh & 3) << 2
                    } else {
                        let b = 7 - i;
                        (p[0] >> b & 1) | (p[1] >> b & 1) << 1 | (p[2] >> b & 1) << 2 | (p[3] >> b & 1) << 3
                    };
                    *u = v & enable;
                }
            }
        }
        // Graphics blink: with blinking on, bit 3 of each pixel flashes.
        if graphics && !eight_bit && self.ac[0x10] & 0x08 != 0 && !blink_on {
            for u in units.iter_mut() {
                *u &= 7;
            }
        }
        let mut colours = [[0u8; 3]; 16];
        if !eight_bit {
            for (i, c) in colours.iter_mut().enumerate() {
                *c = self.output_rgb(self.ac[i], false);
            }
        }
        let step = if half { 2 } else { 1 };
        for (x, px) in row.chunks_mut(4).enumerate() {
            let u = units[(x / step + pan).min(units.len() - 1)];
            let c = if eight_bit { self.output_rgb(u, true) } else { colours[usize::from(u & 15)] };
            px.copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
        self.drawing[y * MAX_WIDTH * 4..y * MAX_WIDTH * 4 + width * 4].copy_from_slice(&row);
    }

    /// A text character's dots as attribute colours.
    fn text_char(&self, ma: u32, p: [u8; 4], out: &mut [u8], blink_on: bool, cursor_on: bool) {
        let (ch, attr) = (p[0], p[1]);
        // Character map A when attribute bit 3 is set, B when not.
        let s = self.seq[3];
        let map = if attr & 0x08 != 0 { (s >> 2 & 3) | (s >> 3 & 4) } else { (s & 3) | (s >> 2 & 4) };
        let map = if self.is_vga() { map } else { map & 3 };
        let base = [0x0000, 0x4000, 0x8000, 0xC000, 0x2000, 0x6000, 0xA000, 0xE000][usize::from(map)];
        let font_at = (base + usize::from(ch) * 32 + self.ra as usize) & self.plane_mask;
        let bits = self.planes[2][font_at];
        let mut fg = attr & 0x0F;
        let mut bg = attr >> 4;
        if self.ac[0x10] & 0x08 != 0 {
            bg &= 7;
            if attr & 0x80 != 0 && !blink_on {
                fg = bg;
            }
        }
        let cursor_start = u32::from(self.crtc[0x0A] & 0x1F);
        let cursor_end = u32::from(self.crtc[0x0B] & 0x1F);
        let in_cursor = if self.is_vga() {
            self.ra >= cursor_start && self.ra <= cursor_end
        } else {
            self.ra >= cursor_start && self.ra < cursor_end
        };
        let cursor = ma == self.cursor_address() && self.crtc[0x0A] & 0x20 == 0 && in_cursor && cursor_on;
        let underline = self.ac[0x10] & 0x02 != 0 && attr & 0x07 == 0x01 && self.ra == u32::from(self.crtc[0x14] & 0x1F);
        let line_graphics = self.ac[0x10] & 0x04 != 0 && (0xC0..=0xDF).contains(&ch);
        for (i, u) in out.iter_mut().enumerate() {
            let on = if i < 8 { bits & (0x80 >> i) != 0 } else { line_graphics && bits & 1 != 0 };
            *u = if on || cursor || underline { fg } else { bg };
        }
    }

    /// The last whole picture: width, height and RGBA bytes (rows `MAX_WIDTH` apart).
    pub fn picture(&self) -> (usize, usize, Vec<u8>) {
        let (w, h) = (self.shown_w, self.shown_h);
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            out.extend_from_slice(&self.shown[y * MAX_WIDTH * 4..y * MAX_WIDTH * 4 + w * 4]);
        }
        (w, h, out)
    }

    /// One pixel of the last picture, RGB.
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * MAX_WIDTH + x) * 4;
        [self.shown[at], self.shown[at + 1], self.shown[at + 2]]
    }

    // ---- The CPU's side: memory ----

    /// Where a CPU address (20 bits) lands in the card's window, if it does.
    fn window(&self, address: u32) -> Option<u32> {
        if !self.is_vga() && self.misc & 0x02 == 0 {
            return None;
        }
        let a = address & 0xFFFFF;
        let (base, size) = match self.gc[6] >> 2 & 3 {
            0 => (0xA0000, 0x20000),
            1 => (0xA0000, 0x10000),
            2 => (0xB0000, 0x8000),
            _ => (0xB8000, 0x8000),
        };
        (a >= base && a < base + size).then(|| a - base)
    }

    /// Whether the card answers a memory address now.
    pub fn claims(&self, address: u32) -> bool {
        self.window(address).is_some()
    }

    /// The plane address and the planes a CPU access at window offset `off` reaches.
    fn plane_address(&self, off: u32) -> (usize, u8) {
        let off = off as usize;
        if self.is_vga() && self.seq[4] & 0x08 != 0 {
            (off & !3 & self.plane_mask, 1 << (off & 3))
        } else if self.seq[4] & 0x04 == 0 {
            (off & !1 & self.plane_mask, if off & 1 != 0 { 0b1010 } else { 0b0101 })
        } else {
            (off & self.plane_mask, 0b1111)
        }
    }

    /// A CPU read of memory at a 20-bit address: the byte, if the card answers.
    pub fn read(&mut self, address: u32) -> Option<u8> {
        let off = self.window(address)?;
        let (at, planes) = self.plane_address(off);
        for p in 0..4 {
            self.latch[p] = self.planes[p][at];
        }
        if self.gc[5] & 0x08 != 0 {
            // Read mode 1: a bit set where all four planes match the colour compare (planes not cared about left out).
            let care = self.gc[7];
            let mut r = 0xFF;
            for p in 0..4 {
                if care >> p & 1 != 0 {
                    let want = if self.gc[2] >> p & 1 != 0 { 0xFF } else { 0x00 };
                    r &= !(self.latch[p] ^ want);
                }
            }
            return Some(r);
        }
        let plane = if self.is_vga() && self.seq[4] & 0x08 != 0 {
            planes.trailing_zeros() as usize
        } else if self.seq[4] & 0x04 == 0 && self.gc[6] & 0x02 != 0 {
            (usize::from(self.gc[4]) & 2) | (off as usize & 1)
        } else {
            usize::from(self.gc[4] & 3)
        };
        Some(self.latch[plane])
    }

    /// A CPU write of memory: whether the card took it.
    pub fn write(&mut self, address: u32, value: u8) -> bool {
        let Some(off) = self.window(address) else { return false };
        let (at, planes) = self.plane_address(off);
        let enabled = planes & self.seq[2];
        let rotate = self.gc[3] & 7;
        let rotated = value.rotate_right(u32::from(rotate));
        let mut mask = self.gc[8];
        let mode = self.gc[5] & 3;
        for p in 0..4 {
            if enabled >> p & 1 == 0 {
                continue;
            }
            let latch = self.latch[p];
            let set_reset = if self.gc[0] >> p & 1 != 0 { 0xFF } else { 0x00 };
            let v = match mode {
                0 => {
                    if self.gc[1] >> p & 1 != 0 {
                        set_reset
                    } else {
                        rotated
                    }
                }
                1 => {
                    self.planes[p][at] = latch;
                    continue;
                }
                2 => {
                    if value >> p & 1 != 0 {
                        0xFF
                    } else {
                        0x00
                    }
                }
                _ => {
                    if !self.is_vga() {
                        continue;
                    }
                    mask = self.gc[8] & rotated;
                    set_reset
                }
            };
            let v = match self.gc[3] >> 3 & 3 {
                0 => v,
                1 => v & latch,
                2 => v | latch,
                _ => v ^ latch,
            };
            self.planes[p][at] = (v & mask) | (latch & !mask);
        }
        true
    }

    // ---- The CPU's side: ports ----

    /// Whether the card answers an I/O port now.
    pub fn claims_port(&self, port: u16) -> bool {
        match port {
            0x3C0..=0x3CF => true,
            0x3B4 | 0x3B5 | 0x3BA | 0x3D4 | 0x3D5 | 0x3DA => port & 0x3F0 == self.crtc_port_base(),
            _ => false,
        }
    }

    pub fn io_read(&mut self, port: u16, dot: u64) -> Option<u8> {
        if !self.claims_port(port) {
            return None;
        }
        self.run_to(dot);
        let vga = self.is_vga();
        Some(match port {
            0x3C0 if vga => self.ac_index,
            0x3C1 if vga => self.ac.get(usize::from(self.ac_index & 0x1F)).copied().unwrap_or(0),
            0x3C2 => {
                let sense = if vga {
                    // The monitor sense: a colour monitor answers.
                    0x10
                } else {
                    (self.switches >> (3 - (self.misc >> 2 & 3)) & 1) << 4
                };
                sense | u8::from(self.vint_pending) << 7 | 0x60
            }
            0x3C4 if vga => self.seq_index,
            0x3C5 if vga => self.seq.get(usize::from(self.seq_index)).copied().unwrap_or(0xFF),
            0x3C6 if vga => self.dac_mask,
            0x3C7 if vga => {
                if self.dac_reading {
                    3
                } else {
                    0
                }
            }
            0x3C8 if vga => self.dac_write,
            0x3C9 if vga => {
                let v = self.dac[usize::from(self.dac_read)][self.dac_part];
                self.dac_part += 1;
                if self.dac_part == 3 {
                    self.dac_part = 0;
                    self.dac_read = self.dac_read.wrapping_add(1);
                }
                v
            }
            0x3CA if vga => self.feature,
            0x3CC if vga => self.misc,
            0x3CE if vga => self.gc_index,
            0x3CF if vga => self.gc.get(usize::from(self.gc_index)).copied().unwrap_or(0xFF),
            0x3B4 | 0x3D4 if vga => self.crtc_index,
            0x3B5 | 0x3D5 => {
                let i = usize::from(self.crtc_index);
                if vga {
                    self.crtc.get(i).copied().unwrap_or(0xFF)
                } else {
                    // The EGA's CRTC can be read only at the start and cursor addresses and the light pen.
                    match i {
                        0x0C..=0x0F => self.crtc[i],
                        0x10 | 0x11 => 0,
                        _ => 0xFF,
                    }
                }
            }
            0x3BA | 0x3DA => {
                self.ac_data_next = false;
                let display = self.line < self.displayed_lines() && self.line_dot < self.displayed_dots();
                let retrace = self.line >= self.retrace_start() && self.line < self.retrace_end();
                u8::from(!display) | u8::from(retrace) << 3
            }
            _ => 0xFF,
        })
    }

    /// The card's dots shown of a line.
    fn displayed_dots(&self) -> u64 {
        u64::from(self.displayed_chars()) * u64::from(self.char_width()) * if self.half_clock() { 2 } else { 1 }
    }

    pub fn io_write(&mut self, port: u16, value: u8, dot: u64) -> bool {
        if !self.claims_port(port) {
            return false;
        }
        self.run_to(dot);
        let vga = self.is_vga();
        match port {
            0x3C0 => {
                if self.ac_data_next {
                    let i = usize::from(self.ac_index & 0x1F);
                    let v = match i {
                        0..=0x0F => value & 0x3F,
                        0x10 if !vga => value & 0x0F,
                        0x11 if !vga => value & 0x3F,
                        0x12 => value & 0x3F,
                        0x13 => value & 0x0F,
                        0x14 => value & 0x0F,
                        _ => value,
                    };
                    if i < self.ac.len() {
                        self.ac[i] = v;
                    }
                } else {
                    self.ac_index = value & 0x3F;
                }
                self.ac_data_next = !self.ac_data_next;
            }
            0x3C2 => self.misc = value,
            0x3C4 => self.seq_index = value & 7,
            0x3C5 => {
                if let Some(r) = self.seq.get_mut(usize::from(self.seq_index)) {
                    *r = value;
                }
            }
            0x3C6 if vga => self.dac_mask = value,
            0x3C7 if vga => {
                self.dac_read = value;
                self.dac_part = 0;
                self.dac_reading = true;
            }
            0x3C8 if vga => {
                self.dac_write = value;
                self.dac_part = 0;
                self.dac_reading = false;
            }
            0x3C9 if vga => {
                self.dac_latch[self.dac_part] = value & 0x3F;
                self.dac_part += 1;
                if self.dac_part == 3 {
                    self.dac_part = 0;
                    self.dac[usize::from(self.dac_write)] = self.dac_latch;
                    self.dac_write = self.dac_write.wrapping_add(1);
                }
            }
            0x3CE => self.gc_index = value & 0x0F,
            0x3CF => {
                if let Some(r) = self.gc.get_mut(usize::from(self.gc_index)) {
                    *r = value;
                }
            }
            0x3B4 | 0x3D4 => self.crtc_index = value & 0x1F,
            0x3B5 | 0x3D5 => {
                let i = usize::from(self.crtc_index);
                if i >= self.crtc.len() {
                    return true;
                }
                // The VGA's protect bit locks registers 0 to 7, all but the line compare's bit in the overflow.
                if vga && self.crtc[0x11] & 0x80 != 0 && i <= 7 {
                    if i == 7 {
                        self.crtc[7] = (self.crtc[7] & !0x10) | (value & 0x10);
                    }
                    return true;
                }
                self.crtc[i] = value;
                if i == 0x11 && value & 0x10 == 0 {
                    self.vint_pending = false;
                }
            }
            0x3BA | 0x3DA => self.feature = value,
            _ => {}
        }
        true
    }

    /// The vertical retrace interrupt (IRQ 2 on the PC), when the CRTC is set to give it.
    pub fn irq(&self) -> bool {
        self.vint_pending && self.crtc[0x11] & 0x20 == 0
    }
}

/// Writes and reads a saved state's numbers.
struct Saver(Vec<u8>);

impl Saver {
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
}

struct Loader<'a>(&'a [u8]);

impl Loader<'_> {
    fn bytes(&mut self, out: &mut [u8]) -> Option<()> {
        if self.0.len() < out.len() {
            return None;
        }
        out.copy_from_slice(&self.0[..out.len()]);
        self.0 = &self.0[out.len()..];
        Some(())
    }
    fn u8(&mut self) -> Option<u8> {
        let mut b = [0u8; 1];
        self.bytes(&mut b)?;
        Some(b[0])
    }
    fn u64(&mut self) -> Option<u64> {
        let mut b = [0u8; 8];
        self.bytes(&mut b)?;
        Some(u64::from_le_bytes(b))
    }
}

const SAVE_MAGIC: &[u8; 4] = b"EGA1";

impl Ega {
    /// The card's whole state (memory, registers, DAC, where the beam is), for a saved machine.
    pub fn save(&self) -> Vec<u8> {
        let mut s = Saver(Vec::with_capacity(self.planes[0].len() * 4 + 2048));
        s.bytes(SAVE_MAGIC);
        s.u64(self.planes[0].len() as u64);
        for p in &self.planes {
            s.bytes(p);
        }
        s.bytes(&self.latch);
        s.bytes(&[self.misc, self.seq_index, self.gc_index, self.ac_index, u8::from(self.ac_data_next), self.crtc_index, self.feature, self.switches]);
        s.bytes(&self.seq);
        s.bytes(&self.gc);
        s.bytes(&self.ac);
        s.bytes(&self.crtc);
        for c in &self.dac {
            s.bytes(c);
        }
        s.bytes(&[self.dac_mask, self.dac_write, self.dac_read, self.dac_part as u8, u8::from(self.dac_reading)]);
        s.bytes(&self.dac_latch);
        for v in [self.sys_dot, self.frac, u64::from(self.line), self.line_dot, u64::from(self.latched_start), u64::from(self.row_start), u64::from(self.ra), self.frames] {
            s.u64(v);
        }
        s.bytes(&[u8::from(self.second_scan), u8::from(self.pan_reset), u8::from(self.vint_pending)]);
        s.0
    }

    /// Puts back a state `save` made; false (and the card left as it was) if it isn't one for this card.
    pub fn load(&mut self, state: &[u8]) -> bool {
        let mut copy = Ega::new(self.model, self.monitor);
        if copy.load_into(state).is_none() {
            return false;
        }
        copy.shown = std::mem::take(&mut self.shown);
        copy.shown_w = self.shown_w;
        copy.shown_h = self.shown_h;
        *self = copy;
        true
    }

    fn load_into(&mut self, state: &[u8]) -> Option<()> {
        let mut l = Loader(state);
        let mut magic = [0u8; 4];
        l.bytes(&mut magic)?;
        if &magic != SAVE_MAGIC || l.u64()? != self.planes[0].len() as u64 {
            return None;
        }
        for p in self.planes.iter_mut() {
            l.bytes(p)?;
        }
        l.bytes(&mut self.latch)?;
        let mut r = [0u8; 8];
        l.bytes(&mut r)?;
        [self.misc, self.seq_index, self.gc_index, self.ac_index] = [r[0], r[1], r[2], r[3]];
        self.ac_data_next = r[4] != 0;
        [self.crtc_index, self.feature, self.switches] = [r[5], r[6], r[7]];
        l.bytes(&mut self.seq)?;
        l.bytes(&mut self.gc)?;
        l.bytes(&mut self.ac)?;
        l.bytes(&mut self.crtc)?;
        for c in self.dac.iter_mut() {
            l.bytes(c)?;
        }
        self.dac_mask = l.u8()?;
        self.dac_write = l.u8()?;
        self.dac_read = l.u8()?;
        self.dac_part = usize::from(l.u8()?).min(2);
        self.dac_reading = l.u8()? != 0;
        l.bytes(&mut self.dac_latch)?;
        self.sys_dot = l.u64()?;
        self.frac = l.u64()?;
        self.line = l.u64()? as u32;
        self.line_dot = l.u64()?;
        self.latched_start = l.u64()? as u32;
        self.row_start = l.u64()? as u32;
        self.ra = l.u64()? as u32;
        self.frames = l.u64()?;
        self.second_scan = l.u8()? != 0;
        self.pan_reset = l.u8()? != 0;
        self.vint_pending = l.u8()? != 0;
        Some(())
    }

    /// Lines for the debugger: the registers in hex.
    pub fn describe(&self) -> Vec<String> {
        let hex = |r: &[u8]| r.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
        let mut lines = vec![
            format!("Misc {:02X}  dot clock {:.3} MHz  {} by {} lines, {} lines a frame", self.misc, self.dot_hz() as f64 / 1e6, self.displayed_chars(), self.displayed_lines(), self.total_lines()),
            format!("Sequencer {}", hex(&self.seq)),
            format!("Graphics {}", hex(&self.gc)),
            format!("Attribute {}", hex(&self.ac)),
            format!("CRTC {}", hex(&self.crtc)),
            format!("Start {:04X}  line compare {}  line {}", self.start_address(), self.line_compare(), self.line),
        ];
        if self.is_vga() {
            lines.push(format!("DAC mask {:02X}", self.dac_mask));
        }
        lines
    }
}

impl Ega {
    /// A byte cycle of the CPU's to the card's memory, as the bus brings it: the data and the wait states.
    pub fn bus_read(&mut self, cycle: &Cycle) -> Option<Answer> {
        self.run_to(cycle.clock * 3);
        self.read(cycle.address).map(|v| Answer::new(u16::from(v), MEMORY_WAIT))
    }

    pub fn bus_write(&mut self, cycle: &Cycle, data: u16) -> Option<u32> {
        self.run_to(cycle.clock * 3);
        self.write(cycle.address, data as u8).then_some(MEMORY_WAIT)
    }
}

#[cfg(test)]
mod tests;

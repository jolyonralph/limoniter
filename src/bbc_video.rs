//! The BBC Micro's picture: the 6845 CRTC that counts out the screen and its memory addresses, the Video ULA that
//! turns screen memory into pixels through its palette (modes 0 to 6), and the SAA5050 for mode 7. The Master's
//! is the same.
//!
//! The 6845's counters, its interlace modes and its cursor are Hitachi's HD6845S data sheet's; how the BBC
//! wires it (screen addresses from MA and RA, the teletext addresses when MA13 is set, the wrap-around set by the
//! addressable latch, blanking where RA3 is set in modes 3 and 6) is the BBC Micro Advanced User Guide's chapters
//! 18 and 19 and the service manual's; the Video ULA's control register and palette (the colour written inverted,
//! its fourth bit making it flash) are the Advanced User Guide's. B-em and b2 were read to check behaviour only.
//!
//! The picture is kept as a window 48 µs wide from 10 µs after each line's sync, and 288 lines from 24 after the
//! frame's: modes 0 to 6 at 16 pixels a microsecond (one line a row), mode 7 at 12 (the SAA5050's half dots) with
//! both fields' lines, interlaced, so its rounded characters show.

use crate::bbc_teletext::Saa5050;

pub const GRAPHICS_WIDTH: usize = 768;
pub const GRAPHICS_HEIGHT: usize = 288;
pub const TEXT_WIDTH: usize = 576;
pub const TEXT_HEIGHT: usize = 576;
/// How wide the picture is for its height, as a television shows the 48 µs and 288 lines kept.
pub const ASPECT: f32 = 48.0 / 52.0 * 4.0 / 3.0;
/// Where the window starts: half microseconds after the line's sync starts, and lines after the frame's.
const LEFT: u32 = 20;
const TOP: u32 = 24;

/// The 6845's outputs for one character.
#[derive(Clone, Copy, Debug, Default)]
pub struct Char {
    pub ma: u16,
    pub ra: u8,
    pub row: u8,
    pub display: bool,
    pub cursor: bool,
    pub hsync_start: bool,
    pub vsync: bool,
}

/// The 6845 CRTC.
#[derive(Clone, Debug, Default)]
pub struct Crtc {
    pub regs: [u8; 18],
    pub index: u8,
    hc: u8,
    pub row: u8,
    pub ra: u8,
    ma: u16,
    ma_row: u16,
    ma_next_row: u16,
    hsync_left: u8,
    vsync_left: u8,
    adjusting: bool,
    adjust_left: u8,
    hdisp: bool,
    vdisp: bool,
    pub field: bool,
    pub fields: u32,
}

impl Crtc {
    pub fn select(&mut self, index: u8) {
        self.index = index & 0x1F;
    }

    /// A write to the register selected; R12 and R14 keep six bits, the rest as the data sheet masks them.
    pub fn write(&mut self, value: u8) {
        let mask = match self.index {
            4 | 6 | 7 => 0x7F,
            9 | 11 => 0x1F,
            5 => 0x1F,
            10 => 0x7F,
            12 | 14 => 0x3F,
            i if i < 16 => 0xFF,
            _ => return,
        };
        self.regs[usize::from(self.index)] = value & mask;
    }

    /// Reads: only the cursor and light pen registers can be.
    pub fn read(&self) -> u8 {
        match self.index {
            14..=17 => self.regs[usize::from(self.index)],
            _ => 0,
        }
    }

    fn interlace_video(&self) -> bool {
        self.regs[8] & 3 == 3
    }

    fn cursor_on(&self) -> bool {
        let start = self.regs[10] & 0x1F;
        let end = self.regs[11] & 0x1F;
        let address = (u16::from(self.regs[14]) << 8) | u16::from(self.regs[15]);
        if self.ma != address || self.ra < start || self.ra > end {
            return false;
        }
        match (self.regs[10] >> 5) & 3 {
            0 => true,
            1 => false,
            2 => self.fields & 8 == 0,
            _ => self.fields & 16 == 0,
        }
    }

    /// One character time: what's shown in it, then the counters move on.
    pub fn tick(&mut self) -> Char {
        let r = self.regs;
        let display = self.hdisp && self.vdisp && r[8] & 0x30 != 0x30;
        let mut out = Char { ma: self.ma, ra: self.ra, row: self.row, display, cursor: display && self.cursor_on(), hsync_start: false, vsync: self.vsync_left > 0 };
        self.ma = self.ma.wrapping_add(1) & 0x3FFF;
        self.hc = self.hc.wrapping_add(1);
        if self.hc == r[1] {
            self.hdisp = false;
            if self.row_ends() {
                self.ma_next_row = self.ma;
            }
        }
        if self.hsync_left > 0 {
            self.hsync_left -= 1;
        }
        if self.hc == r[2] {
            out.hsync_start = true;
            self.hsync_left = match r[3] & 0x0F {
                0 => 16,
                n => n,
            };
        }
        if self.hc > r[0] {
            self.hc = 0;
            self.hdisp = true;
            self.end_of_line();
        }
        out
    }

    /// Whether this line is the last of its character row: in interlace sync and video mode the raster counts in
    /// twos, from 0 in one field and 1 in the other.
    fn row_ends(&self) -> bool {
        self.ra >= self.regs[9]
    }

    fn end_of_line(&mut self) {
        let r = self.regs;
        if self.vsync_left > 0 {
            self.vsync_left -= 1;
        }
        if self.adjusting {
            self.adjust_left = self.adjust_left.saturating_sub(1);
            if self.adjust_left == 0 {
                self.new_frame();
            } else {
                self.ra = self.ra.wrapping_add(1) & 0x1F;
                self.ma = self.ma_row;
            }
            return;
        }
        if self.row_ends() {
            if self.row == r[4] {
                if r[5] > 0 {
                    self.adjusting = true;
                    self.adjust_left = r[5];
                    self.ra = 0;
                    self.ma_row = self.ma_next_row;
                    self.ma = self.ma_row;
                } else {
                    self.new_frame();
                }
                return;
            }
            self.row = (self.row + 1) & 0x7F;
            self.ra = if self.interlace_video() { u8::from(self.field) } else { 0 };
            self.ma_row = self.ma_next_row;
            self.ma = self.ma_row;
            if self.row == r[6] {
                self.vdisp = false;
            }
            if self.row == r[7] {
                self.start_vsync();
            }
        } else {
            self.ra = (self.ra + if self.interlace_video() { 2 } else { 1 }) & 0x1F;
            self.ma = self.ma_row;
        }
    }

    fn start_vsync(&mut self) {
        self.vsync_left = match self.regs[3] >> 4 {
            0 => 16,
            n => n,
        };
    }

    fn new_frame(&mut self) {
        let r = self.regs;
        self.adjusting = false;
        self.row = 0;
        self.field = r[8] & 1 != 0 && !self.field;
        self.fields = self.fields.wrapping_add(1);
        self.ra = if self.interlace_video() { u8::from(self.field) } else { 0 };
        self.ma_row = ((u16::from(r[12]) << 8) | u16::from(r[13])) & 0x3FFF;
        self.ma_next_row = self.ma_row;
        self.ma = self.ma_row;
        self.vdisp = r[6] != 0;
        if r[7] == 0 {
            self.start_vsync();
        }
    }
}

/// A finished picture, RGBA.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// The CRTC, the Video ULA and the SAA5050, and the pictures they draw.
pub struct Video {
    pub crtc: Crtc,
    /// The ULA's control register (&FE20) and its sixteen palette entries (&FE21), as written.
    pub control: u8,
    pub palette: [u8; 16],
    pub teletext: Saa5050,
    /// Where mode 7's screen is when MA11 is set, and when it isn't: the B's is &7C00 or &3C00, the Master's
    /// always &7C00.
    pub teletext_high: u16,
    pub teletext_low: u16,
    graphics: Vec<u8>,
    text: Vec<u8>,
    pub front: Picture,
    /// Half microseconds since the line's sync began, and lines since the frame's.
    beam: u32,
    line: u32,
    /// The cursor's segments still to show, one a character.
    cursor: [bool; 4],
    vsync: bool,
    line_started: bool,
    pub frames: u64,
}

impl Default for Video {
    fn default() -> Video {
        Video {
            crtc: Crtc::default(),
            control: 0,
            palette: [0; 16],
            teletext: Saa5050::default(),
            teletext_high: 0x7C00,
            teletext_low: 0x3C00,
            graphics: vec![0; GRAPHICS_WIDTH * GRAPHICS_HEIGHT * 4],
            text: vec![0; TEXT_WIDTH * TEXT_HEIGHT * 4],
            front: Picture { width: TEXT_WIDTH, height: TEXT_HEIGHT, pixels: vec![0; TEXT_WIDTH * TEXT_HEIGHT * 4] },
            beam: 0,
            line: 0,
            cursor: [false; 4],
            vsync: false,
            line_started: false,
            frames: 0,
        }
    }
}

/// A colour's three bits (red, green, blue) as RGBA.
fn rgb(colour: u8) -> [u8; 4] {
    [if colour & 1 != 0 { 255 } else { 0 }, if colour & 2 != 0 { 255 } else { 0 }, if colour & 4 != 0 { 255 } else { 0 }, 255]
}

impl Video {
    pub fn teletext_mode(&self) -> bool {
        self.control & 0x02 != 0
    }

    /// A write to the Video ULA: the control register, or a palette entry (the logical colour in the top four
    /// bits, the physical one in the bottom four).
    pub fn write_ula(&mut self, register: u8, value: u8) {
        if register & 1 == 0 {
            self.control = value;
        } else {
            self.palette[usize::from(value >> 4)] = value & 0x0F;
        }
    }

    /// A palette entry as shown: the physical colour written inverted, and inverted again while flashing colours
    /// are in their second state.
    fn physical(&self, logical: usize) -> u8 {
        let entry = self.palette[logical];
        let colour = (entry & 7) ^ 7;
        if entry & 8 != 0 && self.control & 1 != 0 { colour ^ 7 } else { colour }
    }

    /// Where a character's byte is: mode 7's screen when MA13 is set; else eight bytes a character row line by line,
    /// wrapping back by the screen's size (`wrap`) where MA12 says it's past the end.
    fn address(&self, ma: u16, ra: u8, wrap: u16) -> u16 {
        if ma & 0x2000 != 0 {
            let base = if ma & 0x0800 != 0 { self.teletext_high } else { self.teletext_low };
            return base | (ma & 0x3FF);
        }
        let mut at = (u32::from(ma & 0x1FFF) << 3) | u32::from(ra & 7);
        if at & 0x8000 != 0 {
            at = at.wrapping_sub(u32::from(wrap));
        }
        (at & 0x7FFF) as u16
    }

    /// One cycle of the 2 MHz clock: the CRTC counts a character in it (every other one in the 1 MHz modes), and
    /// the character is drawn. `odd` is which half of the 1 MHz clock this is; `memory` reads the screen; `wrap` is
    /// the screen's size for the hardware scrolling. Gives the vertical sync's new level when it changes.
    pub fn cycle(&mut self, odd: bool, memory: &dyn Fn(u16) -> u8, wrap: u16) -> Option<bool> {
        let fast = self.control & 0x10 != 0;
        let beam = self.beam;
        self.beam = self.beam.saturating_add(1);
        if !fast && odd {
            return None;
        }
        let out = self.crtc.tick();
        let mut changed = None;
        if out.hsync_start {
            self.line = self.line.saturating_add(1);
            self.beam = 0;
            self.line_started = false;
        }
        if out.vsync != self.vsync {
            self.vsync = out.vsync;
            changed = Some(out.vsync);
            if out.vsync {
                self.present();
                self.line = 0;
            }
        }
        if out.hsync_start {
            return changed;
        }
        // The cursor: in modes 0 to 6, the ULA shows the segments its control register asks for on this character
        // and the next three; in mode 7 it's the character the CRTC says (the SAA5050's delay and the CRTC's
        // cursor skew cancel out), if the ULA shows a cursor at all.
        let cursor = if self.teletext_mode() {
            out.cursor && self.control & 0xE0 != 0
        } else {
            if out.cursor {
                let segments = self.control >> 5;
                self.cursor = [segments & 4 != 0, segments & 2 != 0, segments & 1 != 0, segments & 1 != 0];
            }
            let now = std::mem::take(&mut self.cursor[0]);
            self.cursor.rotate_left(1);
            now
        };
        let Some(y) = self.line.checked_sub(TOP).filter(|y| (*y as usize) < GRAPHICS_HEIGHT) else {
            return changed;
        };
        let Some(x) = beam.checked_sub(LEFT) else {
            return changed;
        };
        if self.teletext_mode() {
            self.draw_teletext(&out, x, y, cursor, memory);
        } else {
            let width = if fast { 8 } else { 16 };
            self.draw_graphics(&out, x as usize * 8, y as usize, width, cursor, memory, wrap);
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_graphics(&mut self, out: &Char, x: usize, y: usize, width: usize, cursor: bool, memory: &dyn Fn(u16) -> u8, wrap: u16) {
        if x + width > GRAPHICS_WIDTH {
            return;
        }
        // Lines where RA3 is set are blank (the gaps between modes 3's and 6's rows).
        let shown = out.display && out.ra & 8 == 0;
        let mut byte = if shown { memory(self.address(out.ma, out.ra, wrap)) } else { 0 };
        // The pixel rate: 2, 4, 8 or 16 MHz, so each pixel is 8, 4, 2 or 1 of the picture's.
        let rate = (self.control >> 2) & 3;
        let each = (8usize >> rate).max(1);
        let colours: [u8; 16] = std::array::from_fn(|logical| self.physical(logical));
        let row = &mut self.graphics[(y * GRAPHICS_WIDTH + x) * 4..][..width * 4];
        let mut at = 0;
        while at < width {
            // The logical colour is bits 7, 5, 3 and 1 of the byte as it's shifted out, ones coming in behind.
            let colour = if shown {
                let logical = usize::from(((byte >> 4) & 8) | ((byte >> 3) & 4) | ((byte >> 2) & 2) | ((byte >> 1) & 1));
                byte = (byte << 1) | 1;
                colours[logical]
            } else {
                0
            };
            let colour = if cursor { colour ^ 7 } else { colour };
            let pixel = rgb(colour);
            for _ in 0..each.min(width - at) {
                row[at * 4..at * 4 + 4].copy_from_slice(&pixel);
                at += 1;
            }
        }
    }

    fn draw_teletext(&mut self, out: &Char, x: u32, y: u32, cursor: bool, memory: &dyn Fn(u16) -> u8) {
        // A teletext character is a microsecond: twelve half dots.
        let left = x as usize * 6;
        if left + 12 > TEXT_WIDTH {
            return;
        }
        let interlaced = self.crtc.regs[8] & 3 == 3;
        let (dots, fg, bg) = if out.display {
            if !self.line_started {
                self.line_started = true;
                self.teletext.flash_hidden = (self.frames / 16) % 4 == 3;
                self.teletext.start_line(out.row, out.ra >> 1, out.ra & 1 != 0);
            }
            self.teletext.character(memory(self.address(out.ma, out.ra, 0)))
        } else {
            (0, 0, 0)
        };
        let rows: &[usize] = if interlaced { if self.crtc.field { &[1] } else { &[0] } } else { &[0, 1] };
        for half in rows {
            let row = (y as usize * 2 + half) * TEXT_WIDTH;
            for d in 0..12 {
                let lit = dots & (0x800 >> d) != 0;
                let colour = if lit { fg } else { bg };
                let colour = if cursor { colour ^ 7 } else { colour };
                self.text[(row + left + d) * 4..][..4].copy_from_slice(&rgb(colour));
            }
        }
    }

    /// The frame is done: the picture of the mode it's in is the one shown. Modes 0 to 6 start the next black;
    /// mode 7 keeps the other field's lines, which are drawn on alternate frames.
    fn present(&mut self) {
        self.frames += 1;
        self.teletext.start_frame();
        let teletext = self.teletext_mode();
        let (buffer, width, height) = if teletext { (&mut self.text, TEXT_WIDTH, TEXT_HEIGHT) } else { (&mut self.graphics, GRAPHICS_WIDTH, GRAPHICS_HEIGHT) };
        self.front.width = width;
        self.front.height = height;
        self.front.pixels.clear();
        self.front.pixels.extend_from_slice(buffer);
        if !teletext {
            buffer.fill(0);
        }
    }

    /// Mode 7's screen as text, 25 rows of 40, from the CRTC's start address (control characters as spaces).
    #[cfg(test)]
    pub fn teletext_text(&self, memory: &dyn Fn(u16) -> u8) -> Vec<String> {
        let start = ((u16::from(self.crtc.regs[12]) << 8) | u16::from(self.crtc.regs[13])) & 0x3FFF;
        (0..25u16)
            .map(|row| {
                (0..40u16)
                    .map(|col| {
                        let byte = memory(self.address(start.wrapping_add(row * 40 + col) & 0x3FFF, 0, 0)) & 0x7F;
                        if byte < 0x20 { ' ' } else { char::from(byte) }
                    })
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The MOS's mode 7 registers: 40 characters of 64 µs lines, 25 rows of 10 lines in each field (interlaced
    /// sync and video), the screen at &7C00.
    pub const MODE7: [u8; 16] = [0x3F, 0x28, 0x33, 0x24, 0x1E, 0x02, 0x19, 0x1B, 0x93, 0x12, 0x72, 0x13, 0x28, 0x00, 0x28, 0x00];
    /// And mode 0's: 80 characters at 2 MHz, 32 rows of 8 lines.
    pub const MODE0: [u8; 16] = [0x7F, 0x50, 0x62, 0x28, 0x26, 0x00, 0x20, 0x22, 0x01, 0x07, 0x67, 0x08, 0x06, 0x00, 0x06, 0x00];

    fn crtc_with(regs: [u8; 16]) -> Crtc {
        let mut crtc = Crtc::default();
        for (i, v) in regs.iter().enumerate() {
            crtc.select(i as u8);
            crtc.write(*v);
        }
        crtc
    }

    #[test]
    fn the_crtc_counts_lines_rows_and_frames() {
        let mut crtc = crtc_with(MODE0);
        crtc.new_frame();
        crtc.hdisp = true;
        // A frame is 39 rows of 8 lines, 128 characters a line.
        let mut hsyncs = 0;
        let mut vsync_starts = Vec::new();
        let mut was = false;
        let mut displayed = 0;
        for c in 0..128 * 312 {
            let out = crtc.tick();
            hsyncs += usize::from(out.hsync_start);
            if out.vsync && !was {
                vsync_starts.push(c / 128);
            }
            was = out.vsync;
            displayed += usize::from(out.display);
        }
        assert_eq!(hsyncs, 312);
        assert_eq!(displayed, 80 * 256, "80 characters on each of 256 lines");
        assert_eq!(vsync_starts, vec![34 * 8], "vertical sync at row 34");
    }

    #[test]
    fn screen_addresses_wrap_and_mode_7_has_its_own() {
        let video = Video::default();
        // MA &0600 (mode 0's start, &3000 / 8), line 3.
        assert_eq!(video.address(0x0600, 3, 0x5000), 0x3003);
        // Past the end: MA12 set, wrapped back by 20K.
        assert_eq!(video.address(0x1000, 0, 0x5000), 0x3000);
        // Mode 7: &2800 is &7C00.
        assert_eq!(video.address(0x2800, 0, 0), 0x7C00);
        assert_eq!(video.address(0x2000 | 5, 0, 0), 0x3C05, "MA11 clear: the A's 16K has it at &3C00");
    }

    #[test]
    fn mode_7_draws_text_with_its_colours() {
        let mut video = Video { crtc: crtc_with(MODE7), control: 0x4B, ..Video::default() };
        video.crtc.new_frame();
        let mut memory = vec![0u8; 0x8000];
        memory[0x7C00..0x7C04].copy_from_slice(&[0x01, b'H', b'I', b' ']);
        let read = |a: u16| memory[usize::from(a)];
        // Four fields, at 1 MHz.
        for c in 0..128 * 313 * 4 {
            video.cycle(c % 2 == 1, &read, 0);
        }
        assert_eq!(video.front.width, TEXT_WIDTH);
        assert_eq!(video.teletext_text(&read)[0], " HI");
        // Somewhere red is drawn, and nothing green or blue alone.
        let pixels = &video.front.pixels;
        assert!(pixels.chunks(4).any(|p| p == [255, 0, 0, 255]), "the red letters");
        assert!(!pixels.chunks(4).any(|p| p == [0, 255, 0, 255]));
    }

    #[test]
    fn graphics_bytes_go_through_the_palette() {
        // Mode 0's control register without its cursor.
        let mut video = Video { crtc: crtc_with(MODE0), control: 0x1C, ..Video::default() };
        video.crtc.new_frame();
        // Mode 0's palette: logical 0-7 black (physical 0, written as 7), 8-15 white (written as 0).
        for logical in 0..16u8 {
            video.write_ula(1, (logical << 4) | if logical < 8 { 7 } else { 0 });
        }
        assert_eq!(video.physical(15), 7);
        let mut memory = vec![0u8; 0x8000];
        memory[0x3000] = 0xFF;
        let read = |a: u16| memory[usize::from(a)];
        for c in 0..2 * 128 * 312 {
            video.cycle(c % 2 == 1, &read, 0x5000);
        }
        assert_eq!(video.front.width, GRAPHICS_WIDTH);
        let white = video.front.pixels.chunks(4).filter(|p| *p == [255, 255, 255, 255]).count();
        assert_eq!(white, 8, "one byte of eight lit pixels");
    }
}

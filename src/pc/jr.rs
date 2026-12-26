//! The IBM PCjr's Video Gate Array and the Tandy 1000's video: the CGA's MC6845 (see `crtc`) and its modes, plus
//! 16 colours at 160x200 and 320x200 and 4 at 640x200, through 16 palette registers, with the picture in the
//! machine's own memory rather than on a card. Written for Limoniter from IBM's PCjr Technical Reference and Tandy's
//! 1000 Technical Reference; no emulator's code.
//!
//! The page register (3DFh) says which 16K of the memory the picture comes from (the CRT page) and which the
//! processor sees at B8000h (the processor page), and how the CRTC's addresses become memory addresses: text, two
//! 8K banks for the 16K graphics, or four for the 32K ones (each row of the CRTC four lines, one from each bank).
//!
//! On the PCjr the gate array's registers are reached through 3DAh, an address then the data (reading 3DAh resets
//! which comes next); on the Tandy 1000 through 3DAh for the address and 3DEh for the data, with the CGA's own mode
//! and colour registers (3D8h, 3D9h) kept as well.
//!
//! Like the CGA module it's run a character clock at a time at the 14.318 MHz dot clock, and the picture is kept as
//! a monitor locked to the syncs would show it. The memory is the machine's: `run_to` is given it.

use super::crtc::{Crtc, Out};
use super::font::PcFont;

pub const WIDTH: usize = 768;
pub const HEIGHT: usize = 240;
const X0: u32 = 136;
const Y0: u32 = 22;
const MAX_LINE_DOTS: u32 = 1100;
const MAX_FRAME_LINES: u32 = 330;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pcjr,
    Tandy1000,
}

#[derive(Clone)]
pub struct JrVideo {
    pub kind: Kind,
    pub crtc: Crtc,
    pub font: PcFont,
    /// The gate array's registers: 0 mode control 1, 1 palette mask, 2 border, 3 mode control 2, 4 reset, and the
    /// palette at 10h to 1Fh.
    pub regs: [u8; 32],
    index: u8,
    /// The PCjr's flip-flop: true when the next write to 3DAh is data.
    data_next: bool,
    /// The Tandy's CGA registers.
    pub cga_mode: u8,
    pub cga_colour: u8,
    /// 3DFh.
    pub page: u8,
    /// Where in the machine's memory the video's 128K starts (0 on the PCjr; the Tandy's is at the top of its RAM).
    pub bank_base: u32,
    pub dot: u64,
    beam_x: u32,
    beam_y: u32,
    in_hsync: bool,
    in_vsync: bool,
    drawing: Vec<u8>,
    pub shown: Vec<u8>,
    pub frames: u64,
    last: Out,
}

/// How a mode lays out its dots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    Text,
    /// 320x200 in 4 colours (and 2 on the Tandy's CGA palettes).
    Two,
    /// 640x200 in 2.
    One,
    /// 160x200 or 320x200 in 16.
    Four,
    /// The PCjr's 640x200 in 4: a byte of each pixel's low bits, then a byte of their high bits.
    TwoPlanes,
}

impl JrVideo {
    pub fn new(kind: Kind, font: PcFont) -> JrVideo {
        let mut regs = [0u8; 32];
        for (i, r) in regs[0x10..].iter_mut().enumerate() {
            *r = i as u8;
        }
        regs[1] = 0x0F;
        JrVideo {
            kind,
            crtc: Crtc::default(),
            font,
            regs,
            index: 0,
            data_next: false,
            cga_mode: 0,
            cga_colour: 0,
            page: 0,
            bank_base: 0,
            dot: 0,
            beam_x: 0,
            beam_y: 0,
            in_hsync: false,
            in_vsync: false,
            drawing: vec![0; WIDTH * HEIGHT],
            shown: vec![0; WIDTH * HEIGHT],
            frames: 0,
            last: Out::default(),
        }
    }

    /// The machine's reset: the registers as at power on, the time and the picture going on.
    pub fn reset(&mut self) {
        let fresh = JrVideo::new(self.kind, self.font.clone());
        let old = std::mem::replace(self, fresh);
        self.bank_base = old.bank_base;
        self.dot = old.dot;
        self.frames = old.frames;
    }

    /// Whether the beam is in its vertical retrace (the PCjr's IRQ 5).
    pub fn in_retrace(&self) -> bool {
        self.last.vsync
    }

    /// The 16K the picture's text is read from, and its columns, for the debugger and tests.
    pub fn text_page<'a>(&self, ram: &'a [u8]) -> &'a [u8] {
        let from = self.crt_base() as usize;
        ram.get(from..from + 0x4000).unwrap_or(&ram[..0x4000])
    }

    pub fn text_columns(&self) -> usize {
        if self.high_bandwidth() { 80 } else { 40 }
    }

    // ---- The modes, from the registers ----

    fn high_bandwidth(&self) -> bool {
        match self.kind {
            Kind::Pcjr => self.regs[0] & 1 != 0,
            Kind::Tandy1000 => self.cga_mode & 1 != 0,
        }
    }

    fn graphics(&self) -> bool {
        match self.kind {
            Kind::Pcjr => self.regs[0] & 2 != 0,
            Kind::Tandy1000 => self.cga_mode & 2 != 0,
        }
    }

    fn enabled(&self) -> bool {
        match self.kind {
            Kind::Pcjr => self.regs[0] & 8 != 0,
            Kind::Tandy1000 => self.cga_mode & 8 != 0,
        }
    }

    fn sixteen(&self) -> bool {
        match self.kind {
            Kind::Pcjr => self.regs[0] & 0x10 != 0,
            Kind::Tandy1000 => self.regs[3] & 0x10 != 0,
        }
    }

    fn blink(&self) -> bool {
        match self.kind {
            Kind::Pcjr => self.regs[3] & 2 != 0,
            Kind::Tandy1000 => self.cga_mode & 0x20 != 0,
        }
    }

    fn layout(&self) -> Layout {
        if !self.graphics() {
            Layout::Text
        } else if self.sixteen() {
            Layout::Four
        } else if match self.kind {
            Kind::Pcjr => self.regs[3] & 0x08 != 0,
            Kind::Tandy1000 => self.cga_mode & 0x10 != 0,
        } {
            Layout::One
        } else if self.high_bandwidth() {
            Layout::TwoPlanes
        } else {
            Layout::Two
        }
    }

    fn char_dots(&self) -> u64 {
        if self.high_bandwidth() { 8 } else { 16 }
    }

    /// Where the CRT page starts in the machine's memory, and how big the video's window is.
    fn crt_base(&self) -> u32 {
        let page = u32::from(self.page & 7);
        let page = if self.page & 0xC0 == 0xC0 { page & 6 } else { page };
        self.bank_base + page * 0x4000
    }

    /// The memory address the CRTC's address and row line fetch from.
    fn fetch_address(&self, ma: u16, ra: u8) -> u32 {
        let ma2 = u32::from(ma) * 2;
        let off = match self.page >> 6 {
            0 if !self.graphics() => ma2 & 0x3FFF,
            3 => (u32::from(ra) & 3) << 13 | (ma2 & 0x1FFF),
            _ => (u32::from(ra) & 1) << 13 | (ma2 & 0x1FFF),
        };
        self.crt_base() + off
    }

    /// Where a processor access to B8000h-BFFFFh goes in the machine's memory.
    pub fn cpu_address(&self, address: u32) -> Option<u32> {
        if !(0xB8000..=0xBFFFF).contains(&address) {
            return None;
        }
        let page = u32::from(self.page >> 3 & 7);
        let off = address - 0xB8000;
        Some(if self.page & 0xC0 == 0xC0 {
            self.bank_base + (page & 6) * 0x4000 + (off & 0x7FFF)
        } else {
            self.bank_base + page * 0x4000 + (off & 0x3FFF)
        })
    }

    // ---- Ports ----

    pub fn claims_port(&self, port: u16) -> bool {
        match self.kind {
            Kind::Pcjr => matches!(port, 0x3D0..=0x3D7 | 0x3DA | 0x3DF),
            Kind::Tandy1000 => matches!(port, 0x3D0..=0x3DA | 0x3DE | 0x3DF),
        }
    }

    pub fn io_read(&mut self, port: u16, dot: u64, ram: &[u8]) -> Option<u8> {
        if !self.claims_port(port) {
            return None;
        }
        self.run_to(dot, ram);
        Some(match port {
            0x3D1 | 0x3D3 | 0x3D5 | 0x3D7 => self.crtc.read(),
            0x3DA => {
                self.data_next = false;
                let o = self.last;
                let mut dots = [0u8; 16];
                let video = if o.display { self.dots(o, ram, &mut dots) != 0 } else { false };
                u8::from(!o.display) | u8::from(o.vsync) << 3 | u8::from(video) << 4
            }
            _ => 0xFF,
        })
    }

    pub fn io_write(&mut self, port: u16, value: u8, dot: u64, ram: &[u8]) {
        if !self.claims_port(port) {
            return;
        }
        self.run_to(dot, ram);
        match port {
            0x3D0 | 0x3D2 | 0x3D4 | 0x3D6 => self.crtc.select(value),
            0x3D1 | 0x3D3 | 0x3D5 | 0x3D7 => self.crtc.write(value),
            0x3D8 => self.cga_mode = value & 0x3F,
            0x3D9 => self.cga_colour = value & 0x3F,
            0x3DA if self.kind == Kind::Pcjr => {
                if self.data_next {
                    self.set_reg(value);
                } else {
                    self.index = value & 0x1F;
                }
                self.data_next = !self.data_next;
            }
            0x3DA => self.index = value & 0x1F,
            0x3DE => self.set_reg(value),
            0x3DF => self.page = value,
            _ => {}
        }
    }

    fn set_reg(&mut self, value: u8) {
        let i = usize::from(self.index);
        self.regs[i] = if i >= 0x10 { value & 0x0F } else { value };
    }

    // ---- The picture ----

    /// Brings the video up to dot `dot`, fetching from the machine's memory.
    pub fn run_to(&mut self, dot: u64, ram: &[u8]) {
        while self.dot < dot {
            let width = self.char_dots();
            let next = (self.dot / width + 1) * width;
            if next > dot {
                break;
            }
            self.character(width as usize, ram);
            self.dot = next;
        }
    }

    fn byte(&self, ram: &[u8], at: u32) -> u8 {
        ram.get(at as usize).copied().unwrap_or(0xFF)
    }

    /// The character clock's dots as 4-bit colours (before the palette), and how many.
    fn dots(&self, o: Out, ram: &[u8], dots: &mut [u8; 16]) -> u8 {
        let width = self.char_dots() as usize;
        let at = self.fetch_address(o.ma, o.ra);
        let (b0, b1) = (self.byte(ram, at), self.byte(ram, at + 1));
        let mut any = 0;
        match self.layout() {
            Layout::Text => {
                let row = self.font.glyph(b0)[usize::from(o.ra) % self.font.height];
                let fg = b1 & 0x0F;
                let blink_on = self.frames & 16 != 0;
                let (bg, hide) = if self.blink() { ((b1 >> 4) & 7, b1 & 0x80 != 0 && blink_on) } else { (b1 >> 4, false) };
                let cursor = o.cursor && self.frames & 8 != 0;
                for (i, d) in dots.iter_mut().take(width).enumerate() {
                    let x = if width == 16 { i / 2 } else { i };
                    let on = (row & (0x80 >> x) != 0 && !hide) || cursor;
                    *d = if on { fg } else { bg };
                }
            }
            Layout::Two => {
                for (i, d) in dots.iter_mut().take(16).enumerate() {
                    let p = i / 2;
                    let b = if p < 4 { b0 } else { b1 };
                    let v = b >> (6 - 2 * (p % 4)) & 3;
                    *d = self.cga_four(v);
                }
            }
            Layout::One => {
                for (i, d) in dots.iter_mut().take(16).enumerate() {
                    let b = if i < 8 { b0 } else { b1 };
                    *d = b >> (7 - i % 8) & 1;
                }
            }
            Layout::Four => {
                // Two pixels a byte: 4 to the character, each 2 dots (high bandwidth) or 4 wide.
                let per = width / 4;
                for (i, d) in dots.iter_mut().take(width).enumerate() {
                    let p = i / per;
                    let b = if p < 2 { b0 } else { b1 };
                    *d = if p.is_multiple_of(2) { b >> 4 } else { b & 0x0F };
                }
            }
            Layout::TwoPlanes => {
                for (i, d) in dots.iter_mut().take(8).enumerate() {
                    *d = (b0 >> (7 - i) & 1) | (b1 >> (7 - i) & 1) << 1;
                }
            }
        }
        for d in dots.iter().take(width) {
            any |= *d;
        }
        any
    }

    /// A 4-colour pixel value: on the Tandy as the CGA's palettes choose; on the PCjr the palette registers do it.
    fn cga_four(&self, v: u8) -> u8 {
        if self.kind == Kind::Pcjr {
            return v;
        }
        if v == 0 {
            return self.cga_colour & 0x0F;
        }
        let bright = (self.cga_colour & 0x10) >> 1;
        let palette: [u8; 3] = if self.cga_mode & 0x04 != 0 {
            [3, 4, 7]
        } else if self.cga_colour & 0x20 != 0 {
            [3, 5, 7]
        } else {
            [2, 4, 6]
        };
        palette[usize::from(v - 1)] | bright
    }

    fn border(&self) -> u8 {
        match self.kind {
            Kind::Pcjr => self.regs[2] & 0x0F,
            Kind::Tandy1000 if self.regs[2] != 0 => self.regs[2] & 0x0F,
            Kind::Tandy1000 => self.cga_colour & 0x0F,
        }
    }

    fn character(&mut self, width: usize, ram: &[u8]) {
        let o = self.crtc.tick();
        let mut dots = [0u8; 16];
        let blank = o.hsync || o.vsync;
        if blank {
        } else if !o.display {
            dots = [self.border(); 16];
        } else if self.enabled() {
            self.dots(o, ram, &mut dots);
            let mask = self.regs[1] & 0x0F;
            for d in dots.iter_mut().take(width) {
                *d = self.regs[0x10 + usize::from(*d & mask)] & 0x0F;
            }
        }
        self.last = o;
        self.emit(&dots[..width], o.hsync, o.vsync);
    }

    fn emit(&mut self, dots: &[u8], hsync: bool, vsync: bool) {
        if hsync && !self.in_hsync {
            self.beam_x = 0;
            self.beam_y += 1;
        }
        self.in_hsync = hsync;
        if vsync && !self.in_vsync {
            self.new_frame();
        }
        self.in_vsync = vsync;
        for d in dots {
            let x = self.beam_x.wrapping_sub(X0) as usize;
            let y = self.beam_y.wrapping_sub(Y0) as usize;
            if x < WIDTH && y < HEIGHT {
                self.drawing[y * WIDTH + x] = *d;
            }
            self.beam_x += 1;
            if self.beam_x >= MAX_LINE_DOTS {
                self.beam_x = 0;
                self.beam_y += 1;
            }
        }
        if self.beam_y >= MAX_FRAME_LINES {
            self.new_frame();
        }
    }

    fn new_frame(&mut self) {
        self.beam_y = 0;
        self.frames += 1;
        std::mem::swap(&mut self.drawing, &mut self.shown);
        self.drawing.fill(0);
    }

    /// The last whole picture, RGBA, WIDTH by HEIGHT.
    pub fn picture(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(WIDTH * HEIGHT * 4);
        for d in &self.shown {
            let c = super::cga::RGBI[usize::from(*d & 15)];
            out.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::font::own_cga;

    const MODE3: [u8; 16] = [0x71, 0x50, 0x5A, 0x0A, 0x1F, 0x06, 0x19, 0x1C, 0x02, 0x07, 0x06, 0x07, 0, 0, 0, 0];
    /// The 6845 for the 16K graphics (160x200x16, 320x200x4), and for the 32K ones (320x200x16, 640x200x4).
    const LOW: [u8; 16] = [0x38, 0x28, 0x2C, 0x06, 0x7F, 0x06, 0x64, 0x70, 0x02, 0x01, 0x06, 0x07, 0, 0, 0, 0];
    const HIGH: [u8; 16] = [0x71, 0x50, 0x5A, 0x0E, 0x3F, 0x06, 0x32, 0x38, 0x02, 0x03, 0x06, 0x07, 0, 0, 0, 0];

    fn video(kind: Kind, crtc: &[u8; 16]) -> JrVideo {
        let mut v = JrVideo::new(kind, own_cga(true));
        let ram = vec![0u8; 0x20000];
        for (i, r) in crtc.iter().enumerate() {
            v.io_write(0x3D4, i as u8, 0, &ram);
            v.io_write(0x3D5, *r, 0, &ram);
        }
        v
    }

    fn gate(v: &mut JrVideo, ram: &[u8], index: u8, value: u8) {
        v.io_read(0x3DA, v.dot, ram);
        v.io_write(0x3DA, index, v.dot, ram);
        v.io_write(0x3DA, value, v.dot, ram);
    }

    fn frames(v: &mut JrVideo, ram: &[u8], n: u64) {
        let target = v.frames + n;
        while v.frames < target {
            let d = v.dot + 912;
            v.run_to(d, ram);
        }
    }

    /// The top left of the shown display: the first dot that isn't the border's black.
    fn origin(v: &JrVideo) -> (usize, usize) {
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if v.shown[y * WIDTH + x] != 0 {
                    return (x, y);
                }
            }
        }
        panic!("nothing shown");
    }

    #[test]
    fn the_pcjr_s_320x200_in_16_colours_reads_four_banks_from_the_crt_page() {
        let mut ram = vec![0u8; 0x20000];
        let mut v = video(Kind::Pcjr, &HIGH);
        // The CRT page 6 (24K... 32K pages count in pairs: 6 is 18000h), the processor page the same, 32K mode.
        v.io_write(0x3DF, 0xC0 | 6 << 3 | 6, 0, &ram);
        // Line 0: colours 1, 2 then 3, 4; line 1 (bank 1): colour 15 first.
        ram[0x18000] = 0x12;
        ram[0x18001] = 0x34;
        ram[0x18000 + 0x2000] = 0xF0;
        // And the processor sees the same memory at B8000h.
        assert_eq!(v.cpu_address(0xB8001), Some(0x18001));
        assert_eq!(v.cpu_address(0xBA000), Some(0x1A000));
        gate(&mut v, &ram, 0, 0x1B);
        gate(&mut v, &ram, 3, 0x00);
        frames(&mut v, &ram, 2);
        let (x, y) = origin(&v);
        let at = |v: &JrVideo, dx: usize, dy: usize| v.shown[(y + dy) * WIDTH + x + dx];
        assert_eq!([at(&v, 0, 0), at(&v, 1, 0), at(&v, 2, 0), at(&v, 3, 0), at(&v, 4, 0), at(&v, 6, 0)], [1, 1, 2, 2, 3, 4]);
        assert_eq!(at(&v, 0, 1), 15);
        // The palette registers turn each value into a colour; the mask picks the value's bits.
        gate(&mut v, &ram, 0x11, 0x0C);
        gate(&mut v, &ram, 1, 0x01);
        frames(&mut v, &ram, 1);
        assert_eq!([at(&v, 0, 0), at(&v, 2, 0), at(&v, 0, 1)], [12, 0, 12]);
    }

    #[test]
    fn the_pcjr_s_160x200_and_640x200_modes() {
        let mut ram = vec![0u8; 0x20000];
        let mut v = video(Kind::Pcjr, &LOW);
        v.io_write(0x3DF, 0x40 | 3 << 3 | 3, 0, &ram);
        ram[0xC000] = 0x9A;
        ram[0xC000 + 0x2000] = 0x50;
        gate(&mut v, &ram, 0, 0x1A);
        frames(&mut v, &ram, 2);
        let (x, y) = origin(&v);
        let at = |v: &JrVideo, dx: usize, dy: usize| v.shown[(y + dy) * WIDTH + x + dx];
        // Each pixel four dots wide.
        assert_eq!([at(&v, 0, 0), at(&v, 3, 0), at(&v, 4, 0), at(&v, 7, 0), at(&v, 0, 1)], [9, 9, 10, 10, 5]);
        // 640x200 in 4 colours: the low bits' byte, then the high bits'.
        let mut v = video(Kind::Pcjr, &HIGH);
        v.io_write(0x3DF, 0xC0 | 2 << 3 | 2, 0, &ram);
        ram[0x8000] = 0b1010_0000;
        ram[0x8001] = 0b1100_0000;
        gate(&mut v, &ram, 0, 0x0B);
        frames(&mut v, &ram, 2);
        let (x, y) = origin(&v);
        let row: Vec<u8> = (0..4).map(|i| v.shown[y * WIDTH + x + i]).collect();
        assert_eq!(row, [3, 2, 1, 0]);
    }

    #[test]
    fn pcjr_text_comes_through_the_palette() {
        let mut ram = vec![0u8; 0x20000];
        let mut v = video(Kind::Pcjr, &MODE3);
        v.io_write(0x3DF, 7 << 3 | 7, 0, &ram);
        ram[0x1C000] = 0xDB;
        ram[0x1C001] = 0x0E;
        gate(&mut v, &ram, 0, 0x09);
        gate(&mut v, &ram, 0x1E, 0x04);
        frames(&mut v, &ram, 2);
        let (x, y) = origin(&v);
        assert_eq!(v.shown[(y + 3) * WIDTH + x + 3], 4);
        // The status register: display, retrace and the video dots.
        let mut seen_retrace = false;
        for i in 0..1000u64 {
            let s = v.io_read(0x3DA, v.dot + 912 * i, &ram).unwrap();
            seen_retrace |= s & 8 != 0;
        }
        assert!(seen_retrace);
    }

    #[test]
    fn the_tandy_keeps_the_cga_s_registers_and_adds_16_colours() {
        let mut ram = vec![0u8; 0x20000];
        let mut v = video(Kind::Tandy1000, &LOW);
        v.bank_base = 0x10000;
        v.io_write(0x3DF, 0x40 | 3 << 3 | 3, 0, &ram);
        assert_eq!(v.cpu_address(0xB8000), Some(0x10000 + 0xC000));
        // CGA's 320x200: palette 1 bright.
        v.io_write(0x3D8, 0x0A, 0, &ram);
        v.io_write(0x3D9, 0x30, 0, &ram);
        ram[0x1C000] = 0b01_10_11_00;
        frames(&mut v, &ram, 2);
        let (x, y) = origin(&v);
        let row: Vec<u8> = (0..8).step_by(2).map(|i| v.shown[y * WIDTH + x + i]).collect();
        assert_eq!(row, [11, 13, 15, 0]);
        // Its 16-colour 160x200: the Tandy's mode control register through 3DAh and 3DEh.
        v.io_write(0x3DA, 3, 0, &ram);
        v.io_write(0x3DE, 0x10, 0, &ram);
        ram[0x1C000] = 0x5C;
        frames(&mut v, &ram, 2);
        let row: Vec<u8> = (0..8).step_by(4).map(|i| v.shown[y * WIDTH + x + i]).collect();
        assert_eq!(row, [5, 12]);
    }
}

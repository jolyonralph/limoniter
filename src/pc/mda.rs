//! IBM's Monochrome Display Adapter and the Hercules Graphics Card that copies it and adds 720x348 graphics in two
//! pages. Written for Limoniter from IBM's MDA Technical Reference and Hercules' own register descriptions; no
//! emulator's code.
//!
//! The MDA's dot clock is 16.257 MHz and a character nine dots wide; its MC6845 (see `crtc`) counts out 370 lines a
//! frame at 50 Hz. Text has the MDA's attributes: normal, bright, underlined (on the 13th line of 14), reverse
//! (07h's colours swapped, 70h), invisible (00h, 08h, 80h, 88h) and blinking; the box drawing characters C0h to DFh
//! fill the ninth column from the eighth so lines join, and the others leave it dark. The font is the person's
//! character ROM, or Limoniter's own (see `font`).
//!
//! The Hercules card has 64K at B0000h: its configuration switch (3BFh) allows graphics (bit 0) and the second page
//! at B8000h (bit 1), and its mode register (3B8h) then turns graphics on (bit 1) and shows page 1 (bit 7). In
//! graphics each CRTC character is two bytes, sixteen dots, and its rows of four lines come from four 8K banks.
//! Its status register's bit 7 is low during the vertical sync, which is how programs tell it from an MDA.

use super::crtc::Crtc;
use super::font::PcFont;

pub const WIDTH: usize = 760;
pub const HEIGHT: usize = 358;
const X0: u32 = 120;
const Y0: u32 = 16;
const MAX_LINE_DOTS: u32 = 1200;
const MAX_FRAME_LINES: u32 = 420;
/// The MDA's dot clock, Hz.
pub const DOT_HZ: f64 = 16_257_000.0;

/// The dot that a CPU clock (4.77 MHz) falls on.
pub fn dot_for_cpu_clock(clock: u64) -> u64 {
    (clock as u128 * 16_257_000 / 4_772_727) as u64
}

/// The three levels a monochrome dot can be.
pub const OFF: u8 = 0;
pub const NORMAL: u8 = 1;
pub const BRIGHT: u8 = 2;

pub struct Mda {
    /// 4K on the MDA, 64K on the Hercules.
    pub vram: Vec<u8>,
    pub hercules: bool,
    pub crtc: Crtc,
    pub mode: u8,
    /// Hercules' configuration switch (3BFh).
    pub config: u8,
    pub font: PcFont,
    pub dot: u64,
    beam_x: u32,
    beam_y: u32,
    in_hsync: bool,
    in_vsync: bool,
    drawing: Vec<u8>,
    pub shown: Vec<u8>,
    pub frames: u64,
    last: super::crtc::Out,
    lit: bool,
}

impl Mda {
    pub fn new(font: PcFont, hercules: bool) -> Mda {
        Mda {
            vram: vec![0; if hercules { 65536 } else { 4096 }],
            hercules,
            crtc: Crtc::default(),
            mode: 0,
            config: 0,
            font,
            dot: 0,
            beam_x: 0,
            beam_y: 0,
            in_hsync: false,
            in_vsync: false,
            drawing: vec![0; WIDTH * HEIGHT],
            shown: vec![0; WIDTH * HEIGHT],
            frames: 0,
            last: Default::default(),
            lit: false,
        }
    }

    fn graphics(&self) -> bool {
        self.hercules && self.mode & 0x02 != 0
    }

    fn char_dots(&self) -> u64 {
        if self.graphics() { 16 } else { 9 }
    }

    /// Where an address from B0000h lands in the card's memory, if the card answers it.
    pub fn decode(&self, offset: u32) -> Option<usize> {
        let offset = offset & 0xFFFF;
        if !self.hercules {
            return (offset < 0x8000).then_some((offset & 0x0FFF) as usize);
        }
        if offset >= 0x8000 && self.config & 0x02 == 0 {
            return None;
        }
        Some(offset as usize)
    }

    pub fn cpu_read(&mut self, offset: u32, dot: u64) -> Option<u8> {
        self.run_to(dot);
        self.decode(offset).map(|a| self.vram[a])
    }

    pub fn cpu_write(&mut self, offset: u32, value: u8, dot: u64) {
        self.run_to(dot);
        if let Some(a) = self.decode(offset) {
            self.vram[a] = value;
        }
    }

    pub fn io_read(&mut self, port: u16, dot: u64) -> u8 {
        self.run_to(dot);
        match port & 0x0F {
            0x01 | 0x03 | 0x05 | 0x07 => self.crtc.read(),
            0x0A => {
                let o = self.last;
                let retrace = if self.hercules { u8::from(!o.vsync) << 7 } else { 0x80 };
                0x70 | retrace | u8::from(self.lit) << 3 | u8::from(o.hsync)
            }
            _ => 0xFF,
        }
    }

    pub fn io_write(&mut self, port: u16, value: u8, dot: u64) {
        self.run_to(dot);
        match port & 0x0F {
            0x00 | 0x02 | 0x04 | 0x06 => self.crtc.select(value),
            0x01 | 0x03 | 0x05 | 0x07 => self.crtc.write(value),
            0x08 => {
                let mut v = value;
                if self.hercules {
                    if self.config & 0x01 == 0 {
                        v &= !0x02;
                    }
                    if self.config & 0x02 == 0 {
                        v &= !0x80;
                    }
                }
                self.mode = v;
            }
            0x0F if self.hercules => self.config = value & 3,
            _ => {}
        }
    }

    pub fn run_to(&mut self, dot: u64) {
        while self.dot < dot {
            let width = self.char_dots();
            if self.dot + width > dot {
                break;
            }
            self.character(width as usize);
            self.dot += width;
        }
    }

    fn character(&mut self, width: usize) {
        let o = self.crtc.tick();
        let mut dots = [OFF; 16];
        if o.display && !o.hsync && !o.vsync && self.mode & 0x08 != 0 {
            if self.graphics() {
                let page = if self.mode & 0x80 != 0 { 0x8000 } else { 0 };
                let at = page + (usize::from(o.ra & 3) << 13) + usize::from((o.ma << 1) & 0x1FFF);
                let bytes = [self.vram[at], self.vram[at + 1]];
                for (i, d) in dots.iter_mut().enumerate() {
                    *d = if bytes[i / 8] & (0x80 >> (i % 8)) != 0 { NORMAL } else { OFF };
                }
            } else {
                self.text_dots(o, &mut dots);
            }
        }
        self.lit = dots.iter().take(width).any(|d| *d != OFF);
        self.last = o;
        self.emit(&dots[..width], o.hsync, o.vsync);
    }

    fn text_dots(&self, o: super::crtc::Out, dots: &mut [u8; 16]) {
        let at = usize::from((o.ma << 1) & 0x0FFF);
        let (ch, attr) = (self.vram[at], self.vram[at + 1]);
        let ra = usize::from(o.ra);
        let row = if ra < self.font.height { self.font.glyph(ch)[ra] } else { 0 };
        // The ninth column copies the eighth for the box drawing characters.
        let mut bits = u16::from(row) << 8;
        if (0xC0..=0xDF).contains(&ch) && row & 1 != 0 {
            bits |= 0x80;
        }
        let fg = attr & 0x07;
        let bg = (attr >> 4) & 0x07;
        let bright = if attr & 0x08 != 0 { BRIGHT } else { NORMAL };
        let blink_phase = self.frames & 16 != 0;
        let blinking = self.mode & 0x20 != 0 && attr & 0x80 != 0 && blink_phase;
        let cursor = o.cursor && self.frames & 8 != 0;
        let (on, off) = match (fg, bg) {
            (0, 7) => (OFF, NORMAL),
            (0, _) => (OFF, OFF),
            _ => (bright, OFF),
        };
        let underline = fg == 1 && bg == 0 && o.ra == 12;
        for (i, d) in dots.iter_mut().take(9).enumerate() {
            let set = (bits & (0x8000 >> i) != 0 || underline) && !blinking;
            *d = if cursor { if on == OFF { NORMAL } else { on } } else if set { on } else { off };
        }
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
        self.drawing.fill(OFF);
    }

    /// The last whole picture, RGBA, in the green of IBM's 5151 monitor.
    pub fn picture(&self) -> Vec<u8> {
        const LEVELS: [[u8; 3]; 3] = [[0x00, 0x08, 0x00], [0x20, 0xB8, 0x40], [0x70, 0xFF, 0x90]];
        let mut out = Vec::with_capacity(WIDTH * HEIGHT * 4);
        for d in &self.shown {
            let c = LEVELS[usize::from((*d).min(2))];
            out.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::font::own_mda;

    /// The BIOS's mode 7 and Hercules' 720x348 graphics.
    const MODE7: [u8; 16] = [0x61, 0x50, 0x52, 0x0F, 0x19, 0x06, 0x19, 0x19, 0x02, 0x0D, 0x0B, 0x0C, 0, 0, 0, 0];
    const HGC: [u8; 16] = [0x35, 0x2D, 0x2E, 0x07, 0x5B, 0x02, 0x57, 0x57, 0x02, 0x03, 0x00, 0x00, 0, 0, 0, 0];

    fn set(card: &mut Mda, regs: &[u8; 16], mode: u8) {
        for (i, v) in regs.iter().enumerate() {
            card.io_write(0x3B4, i as u8, card.dot);
            card.io_write(0x3B5, *v, card.dot);
        }
        card.io_write(0x3B8, mode, card.dot);
    }

    fn frames(card: &mut Mda, n: u64) {
        let target = card.frames + n;
        while card.frames < target {
            let d = card.dot + card.char_dots();
            card.run_to(d);
        }
    }

    fn origin(card: &Mda) -> (usize, usize) {
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if card.shown[y * WIDTH + x] != OFF {
                    return (x, y);
                }
            }
        }
        (WIDTH, HEIGHT)
    }

    #[test]
    fn text_attributes_and_frame_rate() {
        let mut mda = Mda::new(own_mda(), false);
        set(&mut mda, &MODE7, 0x08);
        // Reverse video █-free space at 0; underlined 'A' at 1; bright 'B' at 2; invisible 'C' at 3; box line at 4.
        let cells: [(u8, u8); 6] = [(b' ', 0x70), (b'A', 0x01), (b'B', 0x0F), (b'C', 0x00), (0xC4, 0x07), (0xC4, 0x07)];
        for (i, (c, a)) in cells.iter().enumerate() {
            mda.vram[i * 2] = *c;
            mda.vram[i * 2 + 1] = *a;
        }
        frames(&mut mda, 2);
        let s = mda.dot;
        frames(&mut mda, 1);
        let dots = mda.dot - s;
        assert_eq!(dots, 98 * 9 * 370);
        let hz = DOT_HZ / dots as f64;
        assert!((hz - 49.8).abs() < 0.2, "{hz}");
        let (x0, y0) = origin(&mda);
        let px = |x: usize, y: usize| mda.shown[(y0 + y) * WIDTH + x0 + x];
        // The reverse space is lit all over its cell.
        assert!((0..9).all(|x| (0..14).all(|y| px(x, y) == NORMAL)));
        // The underline is on line 12, all nine dots.
        assert!((9..18).all(|x| px(x, 12) == NORMAL));
        // Bright B has bright dots; invisible C has none.
        assert!((18..27).any(|x| (0..14).any(|y| px(x, y) == BRIGHT)));
        assert!((27..36).all(|x| (0..14).all(|y| px(x, y) == OFF)));
        // ─ joins its neighbour through the ninth column.
        assert!((36..54).all(|x| px(x, 6) == NORMAL));
        assert_eq!(mda.io_read(0x3BA, mda.dot) & 0x80, 0x80);
    }

    #[test]
    fn hercules_graphics_pages_and_retrace_bit() {
        let mut hgc = Mda::new(own_mda(), true);
        // Graphics isn't allowed until the configuration switch says so.
        hgc.io_write(0x3B8, 0x0A, 0);
        assert_eq!(hgc.mode & 0x02, 0);
        assert_eq!(hgc.decode(0x8000), None);
        hgc.io_write(0x3BF, 0x03, 0);
        set(&mut hgc, &HGC, 0x8A);
        // Page 1, line 1 (the second bank), first byte.
        hgc.vram[0x8000 + 0x2000] = 0x81;
        hgc.vram[0x0000] = 0xFF;
        frames(&mut hgc, 3);
        let (x0, y0) = origin(&hgc);
        assert_eq!(hgc.shown[y0 * WIDTH + x0], NORMAL);
        assert_eq!(hgc.shown[y0 * WIDTH + x0 + 7], NORMAL);
        assert_eq!(hgc.shown[y0 * WIDTH + x0 + 1], OFF);
        // A frame of 54 characters of 16 dots by 370 lines.
        let s = hgc.dot;
        frames(&mut hgc, 1);
        assert_eq!(hgc.dot - s, 54 * 16 * 370);
        // Bit 7 of the status goes low in the vertical sync.
        let mut seen = [false; 2];
        for _ in 0..30_000 {
            let d = hgc.dot + 16;
            seen[usize::from(hgc.io_read(0x3BA, d) >> 7)] = true;
        }
        assert_eq!(seen, [true, true]);
        assert_eq!(hgc.decode(0x8123), Some(0x8123));
    }

    #[test]
    #[ignore]
    fn pictures() {
        let Ok(dir) = std::env::var("LIMONITER_PC_SHOTS") else { return };
        let mut mda = Mda::new(own_mda(), false);
        set(&mut mda, &MODE7, 0x08);
        for i in 0..2000usize {
            mda.vram[i * 2] = (i % 256) as u8;
            mda.vram[i * 2 + 1] = [0x07, 0x0F, 0x01, 0x70][(i / 256) % 4];
        }
        frames(&mut mda, 3);
        let png = crate::agent_prompt::encode_png(WIDTH, HEIGHT, &mda.picture()).unwrap();
        std::fs::write(format!("{dir}/mda-text.png"), png).unwrap();
    }
}

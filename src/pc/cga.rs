//! IBM's Color Graphics Adapter, cycle by cycle: the MC6845 (see `crtc`) counting out the frame at the 14.318 MHz
//! dot clock (a character every 8 dots in 80-column text, every 16 otherwise), text in 40 and 80 columns with blink
//! and the card's own cursor blink, 320x200 in its three palettes and 640x200, the mode and colour select registers,
//! the status register, the CPU's wait states on its memory and the snow that CPU accesses leave in 80-column text,
//! and its picture through an RGB monitor or as a composite colour television shows it (old and new CGA).
//! Written for Limoniter from IBM's CGA Technical Reference and reenigne's published analysis of the card (his blog
//! posts on the CGA's wait states and on composite colour); no emulator's code.
//!
//! The wait states are reenigne's: an access waits one 8-dot character, then for the next 16-dot character boundary,
//! then for the next CPU clock, which gives 3 to 8 wait states (5.8 on average) depending on the phase between the
//! CPU's clock and the card's.
//!
//! The picture is kept as the monitor shows it, locked to the syncs, 768 dots by 240 lines from just before the
//! display's left edge and top, so programs that move the syncs or change the totals mid-frame (as demos do) are
//! drawn where a monitor would draw them. Each dot is a 4-bit RGBI colour; the RGB and composite pictures are made
//! from them. Composite colour is decoded as an NTSC television does (a four-dot box filter for brightness, and the
//! colour carrier, four dots long, demodulated over the same four dots), from a model of the CGA's chroma: each of
//! colours 1 to 6 a square wave at the carrier's frequency at its own phase, in eighths of a turn, and the intensity
//! bit (and on the new CGA, the colour bits too) adding brightness. The levels are approximate, not measured.

use super::bus::{Answer, Cycle};
use super::crtc::Crtc;
use super::font::PcFont;

pub const WIDTH: usize = 768;
pub const HEIGHT: usize = 240;
/// Where the window starts: dots after the line's horizontal sync starts, lines after the vertical sync starts.
const X0: u32 = 136;
const Y0: u32 = 22;
/// A free-running monitor's line and frame, for when the program stops the syncs.
const MAX_LINE_DOTS: u32 = 1100;
const MAX_FRAME_LINES: u32 = 330;
/// How wide the window is for its height, as a 4:3 monitor shows it.
pub const ASPECT: f32 = 4.0 / 3.0 * (WIDTH as f32 / 760.0) / (HEIGHT as f32 / 240.0);

/// The RGBI colours as an IBM 5153 shows them (brown, not dark yellow).
pub const RGBI: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0x00, 0x00, 0xAA],
    [0x00, 0xAA, 0x00],
    [0x00, 0xAA, 0xAA],
    [0xAA, 0x00, 0x00],
    [0xAA, 0x00, 0xAA],
    [0xAA, 0x55, 0x00],
    [0xAA, 0xAA, 0xAA],
    [0x55, 0x55, 0x55],
    [0x55, 0x55, 0xFF],
    [0x55, 0xFF, 0x55],
    [0x55, 0xFF, 0xFF],
    [0xFF, 0x55, 0x55],
    [0xFF, 0x55, 0xFF],
    [0xFF, 0xFF, 0x55],
    [0xFF, 0xFF, 0xFF],
];

/// How the picture is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Rgb,
    /// Composite colour from an early CGA (IBM 1501486), whose brightness comes only from the intensity bit and the
    /// chroma.
    CompositeOld,
    /// Composite from the later CGA (1504910), which adds brightness from the colour bits.
    CompositeNew,
}

pub struct Cga {
    pub vram: Vec<u8>,
    pub crtc: Crtc,
    /// 3D8h.
    pub mode: u8,
    /// 3D9h.
    pub colour: u8,
    pub font: PcFont,
    /// Dots since power-on.
    pub dot: u64,
    /// The beam: dots since the last horizontal sync began, lines since the last vertical sync began.
    beam_x: u32,
    beam_y: u32,
    in_hsync: bool,
    in_vsync: bool,
    /// The picture being drawn, and the last whole one.
    drawing: Vec<u8>,
    pub shown: Vec<u8>,
    /// Frames finished (each vertical sync).
    pub frames: u64,
    /// The CPU's byte, if it touched the card's memory during the character now being fetched.
    snow: Option<u8>,
    pub snow_enabled: bool,
    last: super::crtc::Out,
    light_pen_latched: bool,
}

impl Cga {
    pub fn new(font: PcFont) -> Cga {
        Cga {
            vram: vec![0; 16384],
            crtc: Crtc::default(),
            mode: 0,
            colour: 0,
            font,
            dot: 0,
            beam_x: 0,
            beam_y: 0,
            in_hsync: false,
            in_vsync: false,
            drawing: vec![0; WIDTH * HEIGHT],
            shown: vec![0; WIDTH * HEIGHT],
            frames: 0,
            snow: None,
            snow_enabled: true,
            last: Default::default(),
            light_pen_latched: false,
        }
    }

    fn char_dots(&self) -> u64 {
        if self.mode & 1 != 0 { 8 } else { 16 }
    }

    /// Brings the card up to dot `dot` (14.318 MHz since power-on; the CPU's clock times three).
    pub fn run_to(&mut self, dot: u64) {
        while self.dot < dot {
            let width = self.char_dots();
            // Characters start on their own boundaries.
            let next = (self.dot / width + 1) * width;
            if next > dot {
                break;
            }
            self.character(width as u32);
            self.dot = next;
        }
    }

    /// The wait states (CPU clocks) a CPU access to the card's memory starting at dot `dot` is held for.
    pub fn wait_states(dot: u64) -> u32 {
        let after_hchar = dot + 8;
        // The next boundary after it, even when it's on one.
        let lchar = (after_hchar / 16 + 1) * 16;
        let ccycle = lchar.div_ceil(3) * 3;
        ((ccycle - dot) / 3) as u32
    }

    /// The CPU reads the card's memory (offset within B8000h to BFFFFh) at dot `dot`: the byte and the wait.
    pub fn cpu_read(&mut self, offset: u32, dot: u64) -> (u8, u32) {
        self.run_to(dot);
        let v = self.vram[(offset & 0x3FFF) as usize];
        self.touch(v);
        (v, Self::wait_states(dot))
    }

    pub fn cpu_write(&mut self, offset: u32, value: u8, dot: u64) -> u32 {
        self.run_to(dot);
        self.vram[(offset & 0x3FFF) as usize] = value;
        self.touch(value);
        Self::wait_states(dot)
    }

    /// Snow: in 80-column text the card's fetch and the CPU's share the memory's time, and the character being
    /// fetched shows the CPU's byte as both its character and its attribute.
    fn touch(&mut self, value: u8) {
        if self.snow_enabled && self.mode & 0x03 == 0x01 {
            self.snow = Some(value);
        }
    }

    pub fn io_read(&mut self, port: u16, dot: u64) -> u8 {
        self.run_to(dot);
        match port & 0x0F {
            0x01 | 0x03 | 0x05 | 0x07 => self.crtc.read(),
            0x0A => {
                // Bit 0: the display isn't showing (either blanking); bit 3: vertical sync.
                let o = self.last;
                0xF0 | u8::from(!o.display) | u8::from(self.light_pen_latched) << 1 | 0x04 | u8::from(o.vsync) << 3
            }
            _ => 0xFF,
        }
    }

    pub fn io_write(&mut self, port: u16, value: u8, dot: u64) {
        self.run_to(dot);
        match port & 0x0F {
            0x00 | 0x02 | 0x04 | 0x06 => self.crtc.select(value),
            0x01 | 0x03 | 0x05 | 0x07 => self.crtc.write(value),
            0x08 => self.mode = value & 0x3F,
            0x09 => self.colour = value & 0x3F,
            0x0B => self.light_pen_latched = false,
            0x0C if !self.light_pen_latched => {
                self.crtc.light_pen();
                self.light_pen_latched = true;
            }
            _ => {}
        }
    }

    /// One character clock: the CRTC moves on and its dots are drawn.
    fn character(&mut self, width: u32) {
        let o = self.crtc.tick();
        let snow = self.snow.take();
        let mut dots = [0u8; 16];
        let blank = o.hsync || o.vsync;
        let border = if self.mode & 0x12 == 0x12 { 0 } else { self.colour & 0x0F };
        if blank {
        } else if !o.display {
            dots = [border; 16];
        } else if self.mode & 0x08 == 0 {
            // Video off: the display area is black.
        } else if self.mode & 0x02 == 0 {
            self.text_dots(o, snow, width, &mut dots);
        } else {
            self.graphics_dots(o, width, &mut dots);
        }
        self.last = o;
        self.emit(&dots[..width as usize], o.hsync, o.vsync);
    }

    fn text_dots(&self, o: super::crtc::Out, snow: Option<u8>, width: u32, dots: &mut [u8; 16]) {
        let at = usize::from((o.ma << 1) & 0x3FFF);
        let (mut ch, mut attr) = (self.vram[at], self.vram[at + 1]);
        if let Some(s) = snow {
            ch = s;
            attr = s;
        }
        let row = self.font.glyph(ch)[usize::from(o.ra & 7)];
        let fg = attr & 0x0F;
        let blink_on = self.frames & 16 != 0;
        let (bg, hide) = if self.mode & 0x20 != 0 { ((attr >> 4) & 7, attr & 0x80 != 0 && blink_on) } else { (attr >> 4, false) };
        let cursor = o.cursor && self.frames & 8 != 0;
        for (i, d) in dots.iter_mut().take(width as usize).enumerate() {
            let x = if width == 16 { i / 2 } else { i };
            let on = (row & (0x80 >> x) != 0 && !hide) || cursor;
            *d = if on { fg } else { bg };
        }
    }

    fn graphics_dots(&self, o: super::crtc::Out, width: u32, dots: &mut [u8; 16]) {
        let base = (usize::from(o.ra & 1) << 13) | usize::from((o.ma << 1) & 0x1FFF);
        let bytes = [self.vram[base], self.vram[base + 1]];
        // In the 8-dot clock only the first byte gets shown.
        let shown = if width == 8 { &bytes[..1] } else { &bytes[..] };
        if self.mode & 0x10 != 0 {
            let fg = self.colour & 0x0F;
            for (i, d) in dots.iter_mut().take(shown.len() * 8).enumerate() {
                *d = if shown[i / 8] & (0x80 >> (i % 8)) != 0 { fg } else { 0 };
            }
        } else {
            let bright = (self.colour & 0x10) >> 1;
            let palette: [u8; 3] = if self.mode & 0x04 != 0 { [3, 4, 7] } else if self.colour & 0x20 != 0 { [3, 5, 7] } else { [2, 4, 6] };
            for (i, d) in dots.iter_mut().take(shown.len() * 8).enumerate() {
                let pixel = i / 2;
                let b = shown[pixel / 4];
                let v = (b >> (6 - 2 * (pixel % 4))) & 3;
                *d = if v == 0 { self.colour & 0x0F } else { palette[usize::from(v - 1)] | bright };
            }
        }
    }

    /// Puts dots where the monitor's beam is, moving it on as the syncs say.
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
    pub fn picture(&self, output: Output) -> Vec<u8> {
        let mut out = Vec::with_capacity(WIDTH * HEIGHT * 4);
        if output == Output::Rgb {
            for d in &self.shown {
                let c = RGBI[usize::from(*d & 15)];
                out.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
            return out;
        }
        let colour_burst = self.mode & 0x04 == 0;
        for line in self.shown.chunks(WIDTH) {
            composite_line(line, output == Output::CompositeNew, colour_burst, &mut out);
        }
        out
    }
}

impl Cga {
    /// A byte cycle of the CPU's to B8000h-BFFFFh as the bus brings it (an 8086's word cycle is two of these, the
    /// card being eight bits wide): the data and the wait states, counted from the cycle's T3.
    pub fn bus_read(&mut self, cycle: &Cycle) -> Answer {
        let (v, wait) = self.cpu_read(cycle.address & 0x7FFF, (cycle.clock + 2) * 3);
        Answer::new(u16::from(v), wait)
    }

    pub fn bus_write(&mut self, cycle: &Cycle, data: u16) -> u32 {
        self.cpu_write(cycle.address & 0x7FFF, data as u8, (cycle.clock + 2) * 3)
    }
}

/// The phase of each colour's chroma square wave, in eighths of the carrier's cycle (colours 0 and 7 have none).
const CHROMA_PHASE: [u8; 8] = [0, 6, 3, 5, 1, 7, 2, 0];

/// The composite signal at half-dot `t` (eight a carrier cycle) for an RGBI colour.
fn composite_level(colour: u8, t: usize, new_cga: bool) -> f64 {
    let rgb = colour & 7;
    let chroma = match rgb {
        0 => 0.0,
        7 => 1.0,
        _ => {
            let phase = (t + usize::from(CHROMA_PHASE[usize::from(rgb)])) % 8;
            if phase < 4 { 1.0 } else { 0.0 }
        }
    };
    let intensity = f64::from(colour >> 3);
    if new_cga {
        let (r, g, b) = (f64::from(colour >> 2 & 1), f64::from(colour >> 1 & 1), f64::from(colour & 1));
        0.42 * chroma + 0.32 * intensity + 0.08 * r + 0.14 * g + 0.04 * b
    } else {
        0.62 * chroma + 0.38 * intensity
    }
}

/// One line of dots decoded as an NTSC set does.
fn composite_line(line: &[u8], new_cga: bool, colour_burst: bool, out: &mut Vec<u8>) {
    let n = line.len();
    // Two samples a dot: the carrier is four dots, eight samples.
    let samples: Vec<f64> = (0..n * 2).map(|t| composite_level(line[t / 2], t, new_cga)).collect();
    for x in 0..n {
        let centre = x * 2;
        let (mut y, mut i, mut q) = (0.0, 0.0, 0.0);
        for k in 0..8 {
            let t = (centre + k).saturating_sub(3).min(n * 2 - 1);
            let s = samples[t];
            let angle = std::f64::consts::TAU * ((t % 8) as f64 + 0.5) / 8.0;
            y += s;
            i += s * angle.cos();
            q += s * angle.sin();
        }
        y /= 8.0;
        i *= 2.0 / 8.0;
        q *= 2.0 / 8.0;
        if !colour_burst {
            i = 0.0;
            q = 0.0;
        }
        let r = y + 0.956 * i + 0.621 * q;
        let g = y - 0.272 * i - 0.647 * q;
        let b = y - 1.106 * i + 1.703 * q;
        let to = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        out.extend_from_slice(&[to(r), to(g), to(b), 255]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::font::own_cga;

    /// The BIOS's register values for modes 3 (80x25 text) and 4 (320x200).
    const MODE3: [u8; 16] = [0x71, 0x50, 0x5A, 0x0A, 0x1F, 0x06, 0x19, 0x1C, 0x02, 0x07, 0x06, 0x07, 0, 0, 0, 0];
    const MODE4: [u8; 16] = [0x38, 0x28, 0x2D, 0x0A, 0x7F, 0x06, 0x64, 0x70, 0x02, 0x01, 0x06, 0x07, 0, 0, 0, 0];

    fn set_mode(cga: &mut Cga, regs: &[u8; 16], mode: u8, colour: u8) {
        for (i, v) in regs.iter().enumerate() {
            cga.io_write(0x3D4, i as u8, cga.dot);
            cga.io_write(0x3D5, *v, cga.dot);
        }
        cga.io_write(0x3D8, mode, cga.dot);
        cga.io_write(0x3D9, colour, cga.dot);
    }

    fn frames(cga: &mut Cga, n: u64) {
        let target = cga.frames + n;
        while cga.frames < target {
            let d = cga.dot + 912;
            cga.run_to(d);
        }
    }

    /// Where the display's top left corner lands in the window.
    fn origin(cga: &Cga) -> (usize, usize) {
        let mut best = (WIDTH, HEIGHT);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if cga.shown[y * WIDTH + x] != 0 && (y, x) < (best.1, best.0) {
                    best = (x, y);
                }
            }
        }
        best
    }

    #[test]
    fn wait_states_follow_reenigne() {
        let waits: Vec<u32> = (0..16).map(|p| Cga::wait_states(p * 3)).collect();
        let mut counts = [0; 9];
        for w in &waits {
            counts[*w as usize] += 1;
        }
        assert_eq!(counts[3..], [1, 3, 3, 3, 3, 3]);
        let average = waits.iter().sum::<u32>() as f64 / 16.0;
        assert!((average - 5.8125).abs() < 1e-9, "{average}");
    }

    #[test]
    fn text_mode_frame_and_picture() {
        let mut cga = Cga::new(own_cga(true));
        set_mode(&mut cga, &MODE3, 0x09, 0x00);
        // "Hi" in light grey on blue at the top left, the rest spaces on black.
        for i in 0..2000 {
            cga.vram[i * 2] = b' ';
            cga.vram[i * 2 + 1] = 0x07;
        }
        cga.vram[0] = b'H';
        cga.vram[1] = 0x17;
        cga.vram[2] = b'i';
        cga.vram[3] = 0x17;
        let start = cga.dot;
        frames(&mut cga, 3);
        let f0 = cga.frames;
        let s = cga.dot;
        frames(&mut cga, 1);
        assert_eq!(cga.dot - s, 912 * 262, "a frame is 912 dots by 262 lines");
        let _ = (start, f0);
        let (x0, y0) = origin(&cga);
        assert_eq!((x0, y0), (192 - X0 as usize, 38 - Y0 as usize));
        // The character cell's pixels are the font's, blue where it has none.
        let glyph = cga.font.glyph(b'H').to_vec();
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..8 {
                let d = cga.shown[(y0 + row) * WIDTH + x0 + col];
                assert_eq!(d, if bits & (0x80 >> col) != 0 { 7 } else { 1 }, "row {row} col {col}");
            }
        }
        // The 80 columns end 640 dots on.
        assert_eq!(cga.shown[y0 * WIDTH + x0 + 640], 0);
    }

    #[test]
    fn snow_only_in_80_columns() {
        let mut cga = Cga::new(own_cga(true));
        set_mode(&mut cga, &MODE3, 0x09, 0x00);
        frames(&mut cga, 2);
        // Write in the middle of the display: one character takes the byte written.
        while !(cga.last.display && cga.crtc.row == 5 && cga.crtc.hc == 30) {
            let d = cga.dot + 8;
            cga.run_to(d);
        }
        let before = cga.shown.clone();
        let target = cga.dot;
        cga.cpu_write(0x3000, 0xDB, target);
        frames(&mut cga, 1);
        let changed = cga.shown.iter().zip(&before).filter(|(a, b)| a != b).count();
        assert!(changed > 0 && changed <= 64, "{changed}");
        let mut cga = Cga::new(own_cga(true));
        set_mode(&mut cga, &MODE4, 0x0A, 0x00);
        frames(&mut cga, 2);
        let before = cga.shown.clone();
        let d = cga.dot + 912 * 50 + 100;
        cga.cpu_write(0x3FF0, 0xFF, d);
        frames(&mut cga, 1);
        assert_eq!(cga.shown, before);
    }

    #[test]
    fn graphics_palettes_and_status() {
        let mut cga = Cga::new(own_cga(true));
        set_mode(&mut cga, &MODE4, 0x0A, 0x31);
        // The first byte: pixels 0,1,2,3.
        cga.vram[0] = 0b00_01_10_11;
        // Line 1 is in the second bank.
        cga.vram[0x2000] = 0b11_00_00_00;
        frames(&mut cga, 3);
        let (x0, y0) = (192 - X0 as usize, 38 - Y0 as usize);
        let px = |x: usize, y: usize| cga.shown[(y0 + y) * WIDTH + x0 + x];
        // Background blue (1); palette 1 bright: 11, 13, 15.
        assert_eq!([px(0, 0), px(2, 0), px(4, 0), px(6, 0), px(7, 0)], [1, 11, 13, 15, 15]);
        assert_eq!(px(0, 1), 15);
        // The border shows the colour register too.
        assert_eq!(cga.shown[(y0 - 4) * WIDTH + x0], 1);
        // 640x200: white on black with the colour register as the foreground.
        let mut hi = Cga::new(own_cga(true));
        set_mode(&mut hi, &MODE4, 0x1A, 0x0E);
        hi.vram[0] = 0b1010_0000;
        frames(&mut hi, 3);
        let px = |x: usize| hi.shown[y0 * WIDTH + x0 + x];
        assert_eq!([px(0), px(1), px(2), px(3)], [14, 0, 14, 0]);
        // Status: in the display, bit 0 clear; in vertical sync, bit 3 set.
        let mut seen = [false; 2];
        for _ in 0..262 * 57 {
            let d = cga.dot + 16;
            let s = cga.io_read(0x3DA, d);
            seen[0] |= s & 1 == 0;
            seen[1] |= s & 8 != 0;
        }
        assert_eq!(seen, [true, true]);
    }

    #[test]
    fn composite_makes_artifact_colours() {
        // 640x200 with repeating four-dot patterns: each pattern decodes to a steady colour, and they differ.
        let mut colours = Vec::new();
        for pattern in [0b0001_0001u8, 0b0011_0011, 0b0110_0110, 0b1111_1111, 0] {
            let line: Vec<u8> = (0..WIDTH).map(|x| if pattern & (0x80 >> (x % 8)) != 0 { 15 } else { 0 }).collect();
            let mut out = Vec::new();
            composite_line(&line, false, true, &mut out);
            let px: Vec<[u8; 3]> = out.chunks(4).map(|c| [c[0], c[1], c[2]]).collect();
            let a = px[100];
            for p in &px[100..140] {
                for k in 0..3 {
                    assert!((i32::from(p[k]) - i32::from(a[k])).abs() <= 2, "steady: {p:?} {a:?}");
                }
            }
            colours.push(a);
        }
        assert_eq!(colours[3], [255, 255, 255]);
        assert_eq!(colours[4], [0, 0, 0]);
        let saturated = |c: [u8; 3]| c.iter().max().unwrap() - c.iter().min().unwrap() > 60;
        assert!(saturated(colours[0]) && saturated(colours[1]) && saturated(colours[2]), "{colours:?}");
        assert_ne!(colours[1], colours[2]);
        // Without the colour burst it's grey.
        let line = vec![2u8; WIDTH];
        let mut out = Vec::new();
        composite_line(&line, true, false, &mut out);
        assert_eq!(out[400], out[401]);
        assert_eq!(out[401], out[402]);
    }

    /// Pictures to look at: `LIMONITER_PC_SHOTS=dir cargo test -- --ignored cga::tests::pictures`.
    #[test]
    #[ignore]
    fn pictures() {
        let Ok(dir) = std::env::var("LIMONITER_PC_SHOTS") else { return };
        let mut cga = Cga::new(own_cga(true));
        set_mode(&mut cga, &MODE3, 0x09, 0x00);
        for i in 0..2000usize {
            cga.vram[i * 2] = (i % 256) as u8;
            cga.vram[i * 2 + 1] = if i < 256 { 0x07 } else { (i % 128) as u8 };
        }
        frames(&mut cga, 3);
        let save = |name: &str, rgba: &[u8]| {
            let png = crate::agent_prompt::encode_png(WIDTH, HEIGHT, rgba).unwrap();
            std::fs::write(format!("{dir}/{name}.png"), png).unwrap();
        };
        save("cga-text", &cga.picture(Output::Rgb));
        let mut hi = Cga::new(own_cga(true));
        set_mode(&mut hi, &MODE4, 0x1A, 0x0F);
        for y in 0..200usize {
            for x in 0..80usize {
                let bank = (y & 1) * 0x2000 + (y / 2) * 80 + x;
                hi.vram[bank] = [0x11u8, 0x33, 0x55, 0x77, 0x99, 0xBB, 0xDD, 0xFF, 0x22, 0x44, 0x66, 0x88, 0xAA, 0xCC, 0xEE, 0x00][x / 5];
            }
        }
        frames(&mut hi, 3);
        save("cga-composite-old", &hi.picture(Output::CompositeOld));
        save("cga-composite-new", &hi.picture(Output::CompositeNew));
    }
}

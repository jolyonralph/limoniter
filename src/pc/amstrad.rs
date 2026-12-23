//! The Amstrad PC1512's own parts, beside its CGA-compatible display: the four bit planes of its 640x200 16-colour
//! mode, written through the plane-select register (3DDh) and read through the plane-read register (3DEh); its
//! mouse, whose movement is read from two counters at ports 78h and 7Ah and whose buttons come in as keys; its
//! joystick, which also comes in as keys; and its battery-backed clock and settings memory, an MC146818 at 70h and
//! 71h. Written from Amstrad's PC1512 Technical Reference Manual's descriptions as remembered and MAME's pc1512
//! driver read for behaviour only; the key codes of the mouse buttons and joystick are as MAME gives them and
//! haven't been checked on a real machine.
//!
//! Also here, the Compaq Portable's display: CGA whose 80-column text is drawn on a 640x400 grid, eight by sixteen
//! dots a character, as sharp as MDA's, on its green monitor.

use super::card::Picture;
use super::cga::{Cga, RGBI};
use super::font::PcFont;

/// The keys the mouse buttons send: left and right.
pub const MOUSE_LEFT: u8 = 0x7E;
pub const MOUSE_RIGHT: u8 = 0x7D;
/// The joystick's keys: up, down, left, right, fire 1 and fire 2.
pub const JOYSTICK: [u8; 6] = [0x77, 0x78, 0x79, 0x7A, 0x7B, 0x7C];

#[derive(Clone, Debug)]
pub struct Amstrad {
    /// Planes 1 to 3 (green, red, intensity); plane 0 (blue) is the CGA's own memory.
    planes: [Vec<u8>; 3],
    /// 3DDh: the planes a write goes to, a bit each.
    pub write_mask: u8,
    /// 3DEh: the plane a read comes from.
    pub read_plane: u8,
    /// 3DFh: the border's colour in the 640x200 mode.
    pub border: u8,
    /// The mouse's counters, read at 78h and 7Ah and cleared by a write.
    mouse_x: i32,
    mouse_y: i32,
    buttons: [bool; 2],
    joystick: [bool; 6],
    pub clock: Rtc,
}

impl Default for Amstrad {
    fn default() -> Amstrad {
        Amstrad::new()
    }
}

impl Amstrad {
    pub fn new() -> Amstrad {
        Amstrad {
            planes: [vec![0; 16384], vec![0; 16384], vec![0; 16384]],
            write_mask: 0x0F,
            read_plane: 0,
            border: 0,
            mouse_x: 0,
            mouse_y: 0,
            buttons: [false; 2],
            joystick: [false; 6],
            clock: Rtc::default(),
        }
    }

    pub fn reset(&mut self) {
        self.write_mask = 0x0F;
        self.read_plane = 0;
        self.border = 0;
    }

    pub fn advance(&mut self, _us: f64) {}

    pub fn io_read(&mut self, port: u16, _cga: Option<&Cga>) -> Option<u8> {
        Some(match port {
            0x78 => self.mouse_x.clamp(-128, 127) as i8 as u8,
            0x7A => self.mouse_y.clamp(-128, 127) as i8 as u8,
            0x70 => 0xFF,
            0x71 => self.clock.read(),
            0x3DD => self.write_mask,
            0x3DE => self.read_plane,
            0x3DF => self.border,
            _ => return None,
        })
    }

    pub fn io_write(&mut self, port: u16, value: u8) -> bool {
        match port {
            0x78 => self.mouse_x = 0,
            0x7A => self.mouse_y = 0,
            0x70 => self.clock.index = value & 0x3F,
            0x71 => self.clock.write(value),
            0x3DD => self.write_mask = value & 0x0F,
            0x3DE => self.read_plane = value & 3,
            0x3DF => self.border = value & 0x0F,
            _ => return false,
        }
        true
    }

    /// A byte read from B8000h onwards: from the plane chosen for reading.
    pub fn read_plane(&self, cga: &Cga, offset: u32) -> u8 {
        let at = (offset & 0x3FFF) as usize;
        match self.read_plane {
            0 => cga.vram[at],
            p => self.planes[usize::from(p) - 1][at],
        }
    }

    /// A byte written: to each plane the write mask lets through.
    pub fn write_planes(&mut self, cga: &mut Cga, offset: u32, value: u8) {
        let at = (offset & 0x3FFF) as usize;
        if self.write_mask & 1 != 0 {
            cga.vram[at] = value;
        }
        for p in 0..3 {
            if self.write_mask >> (p + 1) & 1 != 0 {
                self.planes[p][at] = value;
            }
        }
    }

    /// Whether the display is in the 640x200 graphics mode, where the planes are shown together.
    fn sixteen_colours(cga: &Cga) -> bool {
        cga.mode & 0x12 == 0x12
    }

    /// The picture in the 640x200 16-colour mode, made from the four planes; None in the other modes, which the
    /// CGA draws.
    pub fn picture(&self, cga: &Cga) -> Option<Picture> {
        if !Self::sixteen_colours(cga) {
            return None;
        }
        const W: usize = 640;
        const H: usize = 200;
        // A border of 32 dots each side and 20 lines top and bottom, in 3DFh's colour.
        const BW: usize = 32;
        const BH: usize = 20;
        let width = W + 2 * BW;
        let height = H + 2 * BH;
        let border = RGBI[usize::from(self.border & 15)];
        let mut rgba = Vec::with_capacity(width * height * 4);
        for _ in 0..width * height {
            rgba.extend_from_slice(&[border[0], border[1], border[2], 255]);
        }
        let start = usize::from(cga.crtc.start_address()) * 2;
        for y in 0..H {
            let row = (y & 1) * 0x2000 + (y >> 1) * 80;
            for xb in 0..80 {
                let at = (start + row + xb) & 0x3FFF;
                let bytes = [cga.vram[at], self.planes[0][at], self.planes[1][at], self.planes[2][at]];
                for bit in 0..8 {
                    let shift = 7 - bit;
                    let colour = (0..4).fold(0, |c, p| c | ((bytes[p] >> shift) & 1) << p);
                    let c = RGBI[usize::from(colour)];
                    let o = ((y + BH) * width + BW + xb * 8 + bit) * 4;
                    rgba[o..o + 3].copy_from_slice(&c);
                }
            }
        }
        Some(Picture { width, height, rgba, aspect: 4.0 / 3.0 })
    }

    /// The mouse moved and its buttons: the counters go on, and a button that changed is a key.
    pub fn mouse(&mut self, dx: i32, dy: i32, buttons: [bool; 2]) -> Vec<(u8, bool)> {
        self.mouse_x = (self.mouse_x + dx).clamp(-128, 127);
        self.mouse_y = (self.mouse_y + dy).clamp(-128, 127);
        let mut keys = Vec::new();
        for (i, code) in [MOUSE_LEFT, MOUSE_RIGHT].into_iter().enumerate() {
            if buttons[i] != self.buttons[i] {
                self.buttons[i] = buttons[i];
                keys.push((code, buttons[i]));
            }
        }
        keys
    }

    /// The joystick: each direction and button that changed is a key.
    pub fn joystick(&mut self, state: [bool; 6]) -> Vec<(u8, bool)> {
        let mut keys = Vec::new();
        for (i, code) in JOYSTICK.into_iter().enumerate() {
            if state[i] != self.joystick[i] {
                self.joystick[i] = state[i];
                keys.push((code, state[i]));
            }
        }
        keys
    }
}

/// The MC146818: the time in its first ten registers, four status registers, and 50 bytes the battery keeps.
#[derive(Clone, Debug)]
pub struct Rtc {
    pub index: u8,
    pub ram: [u8; 64],
    /// Seconds added to the host's time, as set by the PC.
    pub offset: i64,
}

impl Default for Rtc {
    fn default() -> Rtc {
        let mut ram = [0u8; 64];
        // Register B: 24-hour, BCD. D: the battery's good.
        ram[0x0B] = 0x02;
        ram[0x0D] = 0x80;
        ram[0x0A] = 0x26;
        Rtc { index: 0, ram, offset: 0 }
    }
}

impl Rtc {
    fn now(&self) -> [u32; 6] {
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) + self.offset;
        let (y, m, d) = crate::data_view::civil_from_days(seconds.div_euclid(86_400));
        let s = seconds.rem_euclid(86_400) as u32;
        [s % 60, s / 60 % 60, s / 3600, d, m, (y.rem_euclid(100)) as u32]
    }

    fn binary(&self) -> bool {
        self.ram[0x0B] & 0x04 != 0
    }

    fn encode(&self, v: u32) -> u8 {
        if self.binary() { v as u8 } else { (v / 10 * 16 + v % 10) as u8 }
    }

    pub fn read(&mut self) -> u8 {
        let t = self.now();
        match self.index {
            0x00 => self.encode(t[0]),
            0x02 => self.encode(t[1]),
            0x04 => self.encode(t[2]),
            0x06 => 1,
            0x07 => self.encode(t[3]),
            0x08 => self.encode(t[4]),
            0x09 => self.encode(t[5]),
            0x0C => {
                let v = self.ram[0x0C];
                self.ram[0x0C] = 0;
                v
            }
            i => self.ram[usize::from(i)],
        }
    }

    pub fn write(&mut self, value: u8) {
        let i = usize::from(self.index);
        match i {
            0x00 | 0x02 | 0x04 | 0x07 | 0x08 | 0x09 => {
                // Setting the clock: kept as a difference from the host's time.
                let mut t = self.now();
                let v = if self.binary() { u32::from(value) } else { u32::from(value >> 4) * 10 + u32::from(value & 15) };
                let slot = match i {
                    0 => 0,
                    2 => 1,
                    4 => 2,
                    7 => 3,
                    8 => 4,
                    _ => 5,
                };
                let before = Self::seconds(t);
                t[slot] = v;
                self.offset += Self::seconds(t) - before;
            }
            0x0C | 0x0D => {}
            _ => self.ram[i] = value,
        }
    }

    fn seconds(t: [u32; 6]) -> i64 {
        let year = 1980 + (i64::from(t[5]) + 20) % 100;
        let (m, d) = (i64::from(t[4]).clamp(1, 12), i64::from(t[3]).clamp(1, 31));
        // Days from civil (Howard Hinnant's algorithm).
        let y = if m <= 2 { year - 1 } else { year };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        days * 86_400 + i64::from(t[2]) * 3600 + i64::from(t[1]) * 60 + i64::from(t[0])
    }
}

/// The 8x16 font the Compaq's text is drawn in: the MDA's 14 lines with a blank line above and below.
fn compaq_font() -> &'static PcFont {
    static FONT: std::sync::OnceLock<PcFont> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        let mda = super::font::own_mda();
        let mut rows = Vec::with_capacity(256 * 16);
        for code in 0..=255u8 {
            let g = mda.glyph(code);
            // Box drawing reaches the cell's edges: carry its first and last lines out to them.
            let joins = (0xB0..=0xDF).contains(&code);
            rows.push(if joins { g[0] } else { 0 });
            rows.extend_from_slice(&g[..14.min(g.len())]);
            rows.push(if joins { g[g.len() - 1] } else { 0 });
        }
        PcFont { height: 16, rows }
    })
}

/// The Compaq Portable's picture: its 80-column text on a 640x400 grid, and everything on its green monitor.
pub fn compaq_text(cga: &Cga) -> Option<Picture> {
    let text80 = cga.mode & 0x03 == 0x01;
    let mut picture = if text80 {
        let font = compaq_font();
        let (w, h) = (640usize, 400usize);
        let mut rgba = vec![0u8; w * h * 4];
        let start = usize::from(cga.crtc.start_address()) * 2;
        let cursor = usize::from(cga.crtc.cursor_address());
        let cursor_on = (cga.frames / 16).is_multiple_of(2) && cga.crtc.regs[10] & 0x60 != 0x20;
        let blink = cga.mode & 0x20 != 0;
        for row in 0..25 {
            for col in 0..80 {
                let cell = row * 80 + col;
                let at = (start + cell * 2) & 0x3FFF;
                let (ch, attr) = (cga.vram[at], cga.vram[(at + 1) & 0x3FFF]);
                let mut fg = attr & 15;
                let bg = if blink { (attr >> 4) & 7 } else { attr >> 4 };
                if blink && attr & 0x80 != 0 && (cga.frames / 16) % 2 == 1 {
                    fg = bg;
                }
                let glyph = font.glyph(ch);
                let is_cursor = cursor_on && (start / 2 + cell) & 0x1FFF == cursor & 0x1FFF;
                for (line, bits) in glyph.iter().enumerate() {
                    let bits = if is_cursor && line >= 14 { 0xFF } else { *bits };
                    for x in 0..8 {
                        let c = RGBI[usize::from(if bits >> (7 - x) & 1 != 0 { fg } else { bg })];
                        let o = ((row * 16 + line) * w + col * 8 + x) * 4;
                        rgba[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
            }
        }
        Picture { width: w, height: h, rgba, aspect: 4.0 / 3.0 }
    } else {
        Picture {
            width: super::cga::WIDTH,
            height: super::cga::HEIGHT,
            rgba: cga.picture(super::cga::Output::Rgb),
            aspect: super::cga::ASPECT,
        }
    };
    // Its green monitor shows the colours as brightness.
    for px in picture.rgba.chunks_mut(4) {
        let l = (u32::from(px[0]) * 30 + u32::from(px[1]) * 59 + u32::from(px[2]) * 11) / 100;
        px[0] = (l * 40 / 255) as u8;
        px[1] = (24 + l * 231 / 255) as u8;
        px[2] = (l * 90 / 255) as u8;
    }
    Some(picture)
}

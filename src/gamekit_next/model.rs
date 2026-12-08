//! A test model of the parts of the ZX Spectrum Next that the game kit's Next release uses, for the built-in Spectrum
//! to run it on. It is not a Next emulator: it takes the ports the release writes (NextReg's $243B and $253B, the
//! sprite ports $303B, $57 and $5B, the AY's $FFFD and $BFFD) and keeps what was written, and a renderer draws what
//! the release has set up (the tilemap in the Spectrum's RAM, where the Next keeps it, with its palette; the sprites
//! over it; the colour behind) at 320 x 256. What it doesn't model: the ULA picture (the release switches it off, and
//! the renderer says so if it isn't), Layer 2, LoRes, the copper, the DMA, 4-bit and anchored sprites, sprite
//! rotation, tilemap rotation and scrolling, the clip windows, the 512-tile mode, 80-column and text modes,
//! timing and contention at 28 MHz, and the real chip's sound: the AY's registers are kept and logged.

use rustzx_core::host::IoExtender;

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 256;

/// The Next's registers, sprites, palettes and AY, as the release has written them.
pub struct Ports {
    /// Whether the model answers at all: off, the Spectrum has its own ports.
    pub on: bool,
    pub select: u8,
    pub regs: [u8; 256],
    /// Every register write, in order.
    pub reg_log: Vec<(u8, u8)>,
    /// Which sprite's attributes come next, and which byte of them.
    slot: usize,
    byte: usize,
    pub attrs: Vec<[u8; 5]>,
    /// Where the next pattern byte goes.
    pattern: usize,
    pub patterns: Vec<u8>,
    /// The palettes written, each 256 colours of 9 bits.
    pub sprite_palette: Vec<u16>,
    pub tile_palette: Vec<u16>,
    pub other_palette: Vec<u16>,
    palette_half: Option<u8>,
    pub ay_select: u8,
    pub ay: [u8; 16],
    /// Every AY register write, in order.
    pub ay_log: Vec<(u8, u8)>,
    /// The Next's three AYs (the first is `ay`): chosen by writing $FF, $FE or $FD to $FFFD; every register write, with its chip.
    pub chips: [[u8; 16]; 3],
    pub chip: usize,
    /// No AY chip: its ports read as an open bus and take no writes (a 48K as it was made).
    pub ay_absent: bool,
    pub chip_log: Vec<(u8, u8, u8)>,
}

impl Default for Ports {
    fn default() -> Ports {
        let mut regs = [0u8; 256];
        // What the registers hold after a reset, of those the release relies on.
        regs[0x14] = 0xE3; // the global see-through colour
        regs[0x4A] = 0xE3; // the colour behind everything
        regs[0x4B] = 0xE3; // the sprites' see-through index
        regs[0x4C] = 0x0F; // the tilemap's see-through index
        Ports {
            on: false,
            select: 0,
            regs,
            reg_log: Vec::new(),
            slot: 0,
            byte: 0,
            attrs: vec![[0; 5]; 128],
            pattern: 0,
            patterns: vec![0; 0x4000],
            sprite_palette: (0..256).map(default_colour).collect(),
            tile_palette: (0..256).map(default_colour).collect(),
            other_palette: vec![0; 256],
            palette_half: None,
            ay_select: 0,
            ay: [0; 16],
            ay_log: Vec::new(),
            chips: [[0; 16]; 3],
            chip: 0,
            ay_absent: false,
            chip_log: Vec::new(),
        }
    }
}

/// The Next's own colour for an 8-bit palette value: the third bit of blue is the OR of the other two.
fn default_colour(index: usize) -> u16 {
    let v = index as u16;
    v << 1 | u16::from(v & 3 != 0)
}

impl Ports {
    fn palette(&mut self) -> &mut Vec<u16> {
        match (self.regs[0x43] >> 4) & 7 {
            2 | 6 => &mut self.sprite_palette,
            3 | 7 => &mut self.tile_palette,
            _ => &mut self.other_palette,
        }
    }

    fn write_register(&mut self, reg: u8, value: u8) {
        self.reg_log.push((reg, value));
        self.regs[usize::from(reg)] = value;
        match reg {
            0x40 => self.palette_half = None,
            0x41 => {
                let at = usize::from(self.regs[0x40]);
                let colour = default_colour(usize::from(value));
                self.palette()[at] = colour;
                self.regs[0x40] = self.regs[0x40].wrapping_add(1);
            }
            0x44 => match self.palette_half.take() {
                None => self.palette_half = Some(value),
                Some(high) => {
                    let at = usize::from(self.regs[0x40]);
                    self.palette()[at] = u16::from(high) << 1 | u16::from(value & 1);
                    self.regs[0x40] = self.regs[0x40].wrapping_add(1);
                }
            },
            _ => {}
        }
    }

    /// The tilemap's palette entry (9 bits) at an index of its 256.
    fn tile_colour(&self, index: usize) -> u16 {
        self.tile_palette[index]
    }

    /// The sprites in the order the hardware draws them: slot 0 first, so a higher one lies over a lower.
    pub fn visible_sprites(&self) -> Vec<(usize, i32, i32, u8, [u8; 5])> {
        let mut out = Vec::new();
        for (n, a) in self.attrs.iter().enumerate() {
            if a[3] & 0x80 == 0 {
                continue;
            }
            let x = i32::from(a[0]) | i32::from(a[2] & 1) << 8;
            let y = i32::from(a[1]) | if a[3] & 0x40 != 0 { i32::from(a[4] & 1) << 8 } else { 0 };
            out.push((n, x, y, a[3] & 0x3F, *a));
        }
        out
    }

    /// The picture the Next would show: 320 x 256 as RGBA. `memory` reads the Spectrum's RAM. What the release set
    /// up is drawn (tilemap, sprites, the colour behind), and anything it didn't switch off that this doesn't model
    /// is reported in the second value.
    pub fn picture(&self, memory: &dyn Fn(u16) -> u8) -> (Vec<u8>, Vec<String>) {
        let mut problems = Vec::new();
        if self.regs[0x68] & 0x80 == 0 {
            problems.push("the ULA picture is on: it isn't drawn by the model".to_string());
        }
        let rgb9 = |c: u16| -> [u8; 3] {
            let part = |v: u16| (u32::from(v & 7) * 255 / 7) as u8;
            [part(c >> 6), part(c >> 3), part(c)]
        };
        let fallback = rgb9(default_colour(usize::from(self.regs[0x4A])));
        let control = self.regs[0x6B];
        let tilemap_on = control & 0x80 != 0;
        if tilemap_on && control & 0x40 != 0 {
            problems.push("the 80-column tilemap isn't drawn by the model".to_string());
        }
        let with_attrs = control & 0x20 == 0;
        let map_base = 0x4000usize | usize::from(self.regs[0x6E] & 0x3F) << 8;
        let def_base = 0x4000usize | usize::from(self.regs[0x6F] & 0x3F) << 8;
        let global_clear = self.regs[0x14];
        let tile_clear = self.regs[0x4C] & 15;
        let sprite_clear = self.regs[0x4B];
        let sprites_on = self.regs[0x15] & 1 != 0;
        let over_border = self.regs[0x15] & 2 != 0;
        let sprites = if sprites_on { self.visible_sprites() } else { Vec::new() };
        let mut rgba = vec![0u8; WIDTH * HEIGHT * 4];
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let mut colour = fallback;
                if tilemap_on {
                    let cell = (y / 8) * 40 + x / 8;
                    let (tile, attr) = if with_attrs {
                        (memory((map_base + cell * 2) as u16), memory((map_base + cell * 2 + 1) as u16))
                    } else {
                        (memory((map_base + cell) as u16), self.regs[0x6C])
                    };
                    let (mut px, mut py) = (x % 8, y % 8);
                    if attr & 8 != 0 {
                        px = 7 - px;
                    }
                    if attr & 4 != 0 {
                        py = 7 - py;
                    }
                    let byte = memory((def_base + usize::from(tile) * 32 + py * 4 + px / 2) as u16);
                    let index = if px % 2 == 0 { byte >> 4 } else { byte & 15 };
                    if index != tile_clear {
                        let c = self.tile_colour(usize::from(attr >> 4) * 16 + usize::from(index));
                        if (c >> 1) as u8 != global_clear {
                            colour = rgb9(c);
                        }
                    }
                }
                for (_, sx, sy, pattern, a) in &sprites {
                    let (dx, dy) = (x as i32 - sx, y as i32 - sy);
                    if !(0..16).contains(&dx) || !(0..16).contains(&dy) {
                        continue;
                    }
                    if !over_border && !((32..288).contains(&x) && (32..224).contains(&y)) {
                        continue;
                    }
                    let (mut dx, mut dy) = (dx as usize, dy as usize);
                    if a[2] & 8 != 0 {
                        dx = 15 - dx;
                    }
                    if a[2] & 4 != 0 {
                        dy = 15 - dy;
                    }
                    let value = self.patterns[(usize::from(*pattern) * 256 + dy * 16 + dx) & 0x3FFF];
                    if value != sprite_clear {
                        colour = rgb9(self.sprite_palette[usize::from(value)]);
                    }
                }
                let at = (y * WIDTH + x) * 4;
                rgba[at..at + 3].copy_from_slice(&colour);
                rgba[at + 3] = 255;
            }
        }
        (rgba, problems)
    }
}

impl IoExtender for Ports {
    fn extends_port(&self, port: u16) -> bool {
        self.on && (matches!(port, 0x243B | 0x253B | 0x303B | 0xFFFD | 0xBFFD) || matches!(port & 0xFF, 0x57 | 0x5B))
    }

    fn read(&mut self, port: u16) -> u8 {
        match port {
            0x243B => self.select,
            0x253B => self.regs[usize::from(self.select)],
            0xFFFD if self.ay_absent => 0xFF,
            0xFFFD => self.chips[self.chip][usize::from(self.ay_select & 15)],
            _ => 0,
        }
    }

    fn write(&mut self, port: u16, data: u8) {
        match port {
            0x243B => self.select = data,
            0x253B => self.write_register(self.select, data),
            0x303B => {
                self.slot = usize::from(data & 0x7F);
                self.byte = 0;
                self.pattern = usize::from(data & 0x3F) << 8 | if data & 0x80 != 0 { 128 } else { 0 };
            }
            0xFFFD | 0xBFFD if self.ay_absent => {}
            0xFFFD if data >= 0xF0 => self.chip = usize::from(0xFFu8 - data).min(2),
            0xFFFD => self.ay_select = data,
            0xBFFD => {
                let reg = usize::from(self.ay_select & 15);
                self.chips[self.chip][reg] = data;
                self.chip_log.push((self.chip as u8, reg as u8, data));
                if self.chip == 0 {
                    self.ay[reg] = data;
                    self.ay_log.push((reg as u8, data));
                }
            }
            _ => match port & 0xFF {
                0x57 => {
                    self.attrs[self.slot][self.byte] = data;
                    self.byte += 1;
                    let long = self.attrs[self.slot][3] & 0x40 != 0;
                    if self.byte == 4 && !long || self.byte == 5 {
                        if !long {
                            // The fifth byte is not sent: what it held before no longer counts.
                            self.attrs[self.slot][4] = 0;
                        }
                        self.byte = 0;
                        self.slot = (self.slot + 1) & 127;
                    }
                }
                0x5B => {
                    self.patterns[self.pattern & 0x3FFF] = data;
                    self.pattern += 1;
                }
                _ => {}
            },
        }
    }
}

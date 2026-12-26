//! The Amstrad PC1640's Paradise EGA (the PEGA): IBM's EGA (see `ega`) with the CGA's, MDA's and Hercules' register
//! sets laid over it, so programs written for those cards run on its own monitor. Written for Limoniter from
//! Amstrad's PC1640 technical manual and Paradise's description of its AutoSwitch EGA; no emulator's code.
//!
//! Like Paradise's AutoSwitch cards it follows what a program writes: the CGA's mode register (3D8h) puts it in CGA
//! emulation, the MDA's (3B8h) in MDA or Hercules emulation (Hercules when its configuration switch at 3BFh allows
//! graphics and the mode asks for them), and any of the EGA's own registers (3C0h to 3CFh) back in EGA mode. The
//! machine can lock it to one (the PC1640's own switches can fix the mode at power on).
//!
//! In an emulation the 6845's registers, the mode and the colour registers are kept as the program wrote them and
//! turned into the EGA's: the same timing (in lines and characters), the same memory layout (odd/even text,
//! the CGA's two banks, Hercules' four), the CGA's palettes or the MDA's attributes, the start address and the
//! cursor. The EGA's own registers are put back when it returns to EGA mode. The fonts come from the person's
//! character ROM or Limoniter's own (see `font`), loaded into plane 2 as the PEGA's BIOS does.

use super::ega::{Ega, Model, Monitor};
use super::font::PcFont;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emulation {
    Ega,
    Cga,
    Mda,
    Hercules,
}

/// The EGA's own registers, kept while an emulation uses the card.
#[derive(Clone)]
struct Registers {
    misc: u8,
    seq: [u8; 5],
    gc: [u8; 9],
    ac: [u8; 21],
    ac_index: u8,
    crtc: [u8; 25],
}

pub struct Pega {
    pub ega: Ega,
    pub emulation: Emulation,
    /// Locked to one emulation: writes to the others' registers don't switch it.
    pub locked: bool,
    /// The 6845's registers as the program wrote them, and its index.
    pub r6845: [u8; 18],
    index6845: u8,
    /// The CGA's mode (3D8h) and colour (3D9h) registers.
    pub cga_mode: u8,
    pub cga_colour: u8,
    /// The MDA's mode register (3B8h) and Hercules' configuration switch (3BFh).
    pub mda_mode: u8,
    pub hercules_config: u8,
    saved: Option<Registers>,
    font8: PcFont,
    font14: PcFont,
}

/// An RGBI colour as the EGA's attribute value in its 200-line modes (intensity in bit 4).
fn rgbi200(c: u8) -> u8 {
    (c & 7) | (c & 8) << 1
}

impl Pega {
    pub fn new(monitor: Monitor, font8: PcFont, font14: PcFont) -> Pega {
        Pega {
            ega: Ega::new(Model::Ega { kilobytes: 256 }, monitor),
            emulation: Emulation::Ega,
            locked: false,
            r6845: [0; 18],
            index6845: 0,
            cga_mode: 0,
            cga_colour: 0,
            mda_mode: 0,
            hercules_config: 0,
            saved: None,
            font8,
            font14,
        }
    }

    /// Whether the card answers a port: all of the CGA's, MDA's and EGA's.
    pub fn claims_port(&self, port: u16) -> bool {
        (0x3B0..=0x3DF).contains(&port)
    }

    /// Whether a memory address is the card's now.
    pub fn claims(&self, address: u32) -> bool {
        match self.emulation {
            Emulation::Hercules => {
                let top = if self.hercules_config & 2 != 0 { 0xBFFFF } else { 0xB7FFF };
                (0xB0000..=top).contains(&address)
            }
            _ => self.ega.claims(address),
        }
    }

    pub fn read(&mut self, address: u32) -> Option<u8> {
        if self.claims(address) { self.ega.read(address) } else { None }
    }

    pub fn write(&mut self, address: u32, value: u8) -> bool {
        self.claims(address) && self.ega.write(address, value)
    }

    pub fn run_to(&mut self, dot: u64) {
        self.ega.run_to(dot);
    }

    /// Switches emulation, keeping the EGA's own registers while away from them.
    pub fn switch(&mut self, to: Emulation) {
        if to == self.emulation {
            return;
        }
        if self.emulation == Emulation::Ega {
            let e = &self.ega;
            self.saved = Some(Registers { misc: e.misc, seq: e.seq, gc: e.gc, ac: e.ac, ac_index: e.ac_index, crtc: e.crtc });
        }
        self.emulation = to;
        match to {
            Emulation::Ega => {
                if let Some(r) = self.saved.take() {
                    let e = &mut self.ega;
                    e.misc = r.misc;
                    e.seq = r.seq;
                    e.gc = r.gc;
                    e.ac = r.ac;
                    e.ac_index = r.ac_index;
                    e.crtc = r.crtc;
                }
            }
            Emulation::Cga => {
                let font = self.font8.clone();
                self.load_font(&font);
                self.apply();
            }
            Emulation::Mda | Emulation::Hercules => {
                let font = self.font14.clone();
                self.load_font(&font);
                self.apply();
            }
        }
    }

    fn load_font(&mut self, font: &PcFont) {
        for c in 0..256 {
            for r in 0..32 {
                self.ega.planes[2][c * 32 + r] = if r < font.height { font.rows[c * font.height + r] } else { 0 };
            }
        }
    }

    fn may_switch(&mut self, to: Emulation) {
        if !self.locked {
            if to != self.emulation && to != Emulation::Ega {
                self.sensible_6845(to);
            }
            self.switch(to);
        }
    }

    /// A program can set a mode through the EGA's BIOS and then write the CGA's (or MDA's) mode register alone, to stop
    /// the blinking, say. The 6845's registers are then the EGA's own, whose timing isn't that card's: they become what
    /// the card's BIOS would have set, keeping where the picture starts and the cursor.
    fn sensible_6845(&mut self, to: Emulation) {
        let r = self.r6845;
        let lines = (u32::from(r[4]) + 1) * (u32::from(r[9] & 0x1F) + 1) + u32::from(r[5] & 0x1F);
        let colour = to == Emulation::Cga;
        if r[4] < 0x80 && r[1] > 0 && if colour { (240..=290).contains(&lines) } else { (340..=400).contains(&lines) } {
            return;
        }
        let timing: [u8; 10] = if !colour {
            [0x61, 0x50, 0x52, 0x0F, 0x19, 0x06, 0x19, 0x19, 0x02, 0x0D]
        } else if self.cga_mode & 2 != 0 {
            [0x38, 0x28, 0x2D, 0x0A, 0x7F, 0x06, 0x64, 0x70, 0x02, 0x01]
        } else if self.cga_mode & 1 != 0 {
            [0x71, 0x50, 0x5A, 0x0A, 0x1F, 0x06, 0x19, 0x1C, 0x02, 0x07]
        } else {
            [0x38, 0x28, 0x2D, 0x0A, 0x1F, 0x06, 0x19, 0x1C, 0x02, 0x07]
        };
        self.r6845[..10].copy_from_slice(&timing);
        (self.r6845[10], self.r6845[11]) = if colour { (6, 7) } else { (0x0B, 0x0C) };
    }

    /// The whole card for a snapshot: the emulation's registers, then the EGA's own state.
    pub fn save(&self) -> Vec<u8> {
        let which = [Emulation::Ega, Emulation::Cga, Emulation::Mda, Emulation::Hercules].iter().position(|e| *e == self.emulation).unwrap_or(0);
        let mut out = vec![which as u8, u8::from(self.locked), self.index6845, self.cga_mode, self.cga_colour, self.mda_mode, self.hercules_config];
        out.extend(self.r6845);
        out.push(u8::from(self.saved.is_some()));
        if let Some(r) = &self.saved {
            out.push(r.misc);
            out.extend(r.seq);
            out.extend(r.gc);
            out.extend(r.ac);
            out.push(r.ac_index);
            out.extend(r.crtc);
        }
        out.extend(self.ega.save());
        out
    }

    /// Puts back what `save` made; false, and the card as it was, if it isn't that.
    pub fn load(&mut self, state: &[u8]) -> bool {
        fn take<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
            let (head, rest) = from.split_first_chunk::<N>()?;
            *from = rest;
            Some(*head)
        }
        let mut read = || -> Option<()> {
            let from = &mut &state[..];
            let [which, locked, index, cga_mode, cga_colour, mda_mode, hercules] = take::<7>(from)?;
            let emulation = *[Emulation::Ega, Emulation::Cga, Emulation::Mda, Emulation::Hercules].get(usize::from(which))?;
            let r6845 = take(from)?;
            let saved = if take::<1>(from)? == [0] {
                None
            } else {
                let [misc] = take(from)?;
                let (seq, gc, ac) = (take(from)?, take(from)?, take(from)?);
                let [ac_index] = take(from)?;
                Some(Registers { misc, seq, gc, ac, ac_index, crtc: take(from)? })
            };
            if !self.ega.load(from) {
                return None;
            }
            (self.emulation, self.locked, self.index6845) = (emulation, locked != 0, index);
            (self.cga_mode, self.cga_colour, self.mda_mode, self.hercules_config) = (cga_mode, cga_colour, mda_mode, hercules);
            (self.r6845, self.saved) = (r6845, saved);
            Some(())
        };
        read().is_some()
    }

    pub fn io_read(&mut self, port: u16, dot: u64) -> Option<u8> {
        if !self.claims_port(port) {
            return None;
        }
        self.ega.run_to(dot);
        match (self.emulation, port) {
            (Emulation::Ega, _) => Some(self.ega.io_read(port, dot).unwrap_or(0xFF)),
            (_, 0x3C0..=0x3CF) => Some(self.ega.io_read(port, dot).unwrap_or(0xFF)),
            (Emulation::Cga, 0x3D1 | 0x3D3 | 0x3D5 | 0x3D7) | (Emulation::Mda | Emulation::Hercules, 0x3B1 | 0x3B3 | 0x3B5 | 0x3B7) => {
                Some(match self.index6845 {
                    14..=17 => self.r6845[usize::from(self.index6845)],
                    _ => 0,
                })
            }
            (Emulation::Cga, 0x3DA) => {
                let s = self.ega.io_read(0x3DA, dot).unwrap_or(0);
                Some(0xF0 | (s & 0x09) | 0x04)
            }
            (Emulation::Mda | Emulation::Hercules, 0x3BA) => {
                let s = self.ega.io_read(0x3BA, dot).unwrap_or(0);
                // Bit 0: the display isn't showing; bit 7 (Hercules): low during the vertical sync.
                Some(0x70 | (s & 1) | if s & 8 != 0 { 0 } else { 0x80 })
            }
            _ => Some(0xFF),
        }
    }

    pub fn io_write(&mut self, port: u16, value: u8, dot: u64) {
        if !self.claims_port(port) {
            return;
        }
        self.ega.run_to(dot);
        match port {
            0x3C0..=0x3CF => {
                self.may_switch(Emulation::Ega);
                if self.emulation == Emulation::Ega {
                    self.ega.io_write(port, value, dot);
                }
                return;
            }
            0x3D8 => {
                self.cga_mode = value & 0x3F;
                self.may_switch(Emulation::Cga);
            }
            0x3D9 => self.cga_colour = value & 0x3F,
            0x3B8 => {
                self.mda_mode = value;
                let graphics = self.hercules_config & 1 != 0 && value & 0x02 != 0;
                self.may_switch(if graphics { Emulation::Hercules } else { Emulation::Mda });
                if graphics && self.emulation == Emulation::Mda {
                    self.emulation = Emulation::Hercules;
                } else if !graphics && self.emulation == Emulation::Hercules {
                    self.emulation = Emulation::Mda;
                }
            }
            0x3BF => self.hercules_config = value & 3,
            _ => {}
        }
        let colour_port = (0x3D0..=0x3DF).contains(&port);
        match (self.emulation, port & 0x0F) {
            (Emulation::Ega, _) => {
                // The 6845's registers are kept as well, for a program that sets them before the mode register.
                match port {
                    0x3B4 | 0x3D4 => self.index6845 = value & 0x1F,
                    0x3B5 | 0x3D5 => self.write6845(value),
                    _ => {}
                }
                self.ega.io_write(port, value, dot);
                return;
            }
            (Emulation::Cga, 0 | 2 | 4 | 6) if colour_port => self.index6845 = value & 0x1F,
            (Emulation::Mda | Emulation::Hercules, 0 | 2 | 4 | 6) if !colour_port => self.index6845 = value & 0x1F,
            (Emulation::Cga, 1 | 3 | 5 | 7) if colour_port => self.write6845(value),
            (Emulation::Mda | Emulation::Hercules, 1 | 3 | 5 | 7) if !colour_port => self.write6845(value),
            _ => {}
        }
        self.apply();
    }

    fn write6845(&mut self, value: u8) {
        if let Some(r) = self.r6845.get_mut(usize::from(self.index6845)) {
            *r = value;
        }
    }

    /// Turns the emulated card's registers into the EGA's.
    fn apply(&mut self) {
        match self.emulation {
            Emulation::Ega => {}
            Emulation::Cga => self.apply_cga(),
            Emulation::Mda | Emulation::Hercules => self.apply_mda(),
        }
    }

    /// The 6845's timing as the EGA's CRTC: `scale` 8-dot characters to each of the 6845's, `byte_mode` for the
    /// 640-dot graphics (the start address doubled to count bytes), and whether the row's first and second lines
    /// pick the banks at 8K and 16K (the CGA's two, Hercules' four).
    fn timing(&mut self, scale: u32, byte_mode: bool, row_bit_13: bool, row_bit_14: bool, start_extra: u32) {
        let r = self.r6845;
        let c = &mut self.ega.crtc;
        let total = ((u32::from(r[0]) + 1) * scale).max(4);
        let shown = (u32::from(r[1]) * scale).clamp(1, total - 2);
        c[0] = (total - 2) as u8;
        c[1] = (shown - 1) as u8;
        c[2] = shown as u8;
        c[3] = 0x80;
        c[4] = (u32::from(r[2]) * scale) as u8;
        c[5] = 0;
        let h = u32::from(r[9] & 0x1F) + 1;
        let lines = ((u32::from(r[4] & 0x7F) + 1) * h + u32::from(r[5] & 0x1F)).max(2);
        let shown_lines = (u32::from(r[6] & 0x7F) * h).clamp(1, lines);
        let sync = u32::from(r[7] & 0x7F) * h;
        c[6] = (lines - 1) as u8;
        c[0x12] = (shown_lines - 1) as u8;
        c[0x10] = sync as u8;
        c[0x11] = ((sync + 16) & 0x0F) as u8 | 0x20;
        c[0x15] = shown_lines as u8;
        c[0x16] = 0;
        c[7] = ((lines - 1) >> 8 & 1) as u8 | (((shown_lines - 1) >> 8 & 1) as u8) << 1 | ((sync >> 8 & 1) as u8) << 2 | 0x10;
        c[0x18] = 0xFF;
        c[8] = 0;
        c[9] = r[9] & 0x1F;
        // The 6845's cursor: R10 bits 5 and 6 at 01 turn it off; the EGA's end is one past the last line.
        c[0x0A] = (r[10] & 0x1F) | if r[10] >> 5 & 3 == 1 { 0x20 } else { 0 };
        c[0x0B] = (r[11] & 0x1F) + 1;
        let mul = if byte_mode { 2 } else { 1 };
        let start = (u32::from(r[12] & 0x3F) << 8 | u32::from(r[13])) * mul + start_extra;
        c[0x0C] = (start >> 8) as u8;
        c[0x0D] = start as u8;
        c[0x0E] = r[14] & 0x3F;
        c[0x0F] = r[15];
        c[0x13] = (shown / 2) as u8;
        c[0x17] = 0x80 | if byte_mode { 0x40 } else { 0x20 } | u8::from(!row_bit_13) | u8::from(!row_bit_14) << 1;
    }

    fn apply_cga(&mut self) {
        let mode = self.cga_mode;
        let colour = self.cga_colour;
        let graphics = mode & 0x02 != 0;
        let hires = mode & 0x10 != 0;
        let e = &mut self.ega;
        e.misc = 0x23;
        e.gc = [0, 0, 0, 0, 0, 0x10, 0x0E, 0, 0xFF];
        e.seq = [0x03, 0x01, 0x03, 0x00, 0x02];
        e.ac = [0; 21];
        if !graphics {
            // Text: 80 or 40 columns, odd/even, the 16 colours with blink or bright backgrounds.
            e.seq[1] = if mode & 1 != 0 { 0x01 } else { 0x09 };
            e.seq[4] = 0x03;
            for (i, a) in e.ac.iter_mut().take(16).enumerate() {
                *a = rgbi200(i as u8);
            }
            e.ac[0x10] = if mode & 0x20 != 0 { 0x08 } else { 0x00 };
            e.ac[0x11] = rgbi200(colour & 0x0F);
            e.ac[0x12] = 0x0F;
        } else if hires {
            // 640x200: one bit a dot, in the colour register's colour.
            e.seq[1] = 0x01;
            e.seq[2] = 0x01;
            e.seq[4] = 0x06;
            e.gc[5] = 0x00;
            e.gc[6] = 0x0D;
            e.ac[1] = rgbi200(colour & 0x0F);
            e.ac[0x10] = 0x01;
            e.ac[0x12] = 0x01;
        } else {
            // 320x200: two bits a dot, the background and one of the palettes.
            e.seq[1] = 0x09;
            e.seq[4] = 0x02;
            e.gc[5] = 0x30;
            e.gc[6] = 0x0F;
            let bright = (colour & 0x10) >> 1;
            let palette: [u8; 3] = if mode & 0x04 != 0 {
                [3, 4, 7]
            } else if colour & 0x20 != 0 {
                [3, 5, 7]
            } else {
                [2, 4, 6]
            };
            e.ac[0] = rgbi200(colour & 0x0F);
            for (i, p) in palette.iter().enumerate() {
                e.ac[i + 1] = rgbi200(p | bright);
            }
            e.ac[0x10] = 0x01;
            e.ac[0x11] = rgbi200(colour & 0x0F);
            e.ac[0x12] = 0x03;
        }
        e.ac_index = if mode & 0x08 != 0 { 0x20 } else { 0 };
        if graphics && hires {
            self.timing(2, true, true, false, 0);
        } else {
            self.timing(1, false, graphics, false, 0);
        }
    }

    fn apply_mda(&mut self) {
        let mode = self.mda_mode;
        let hercules = self.emulation == Emulation::Hercules;
        let mono = self.ega.monitor == Monitor::Mono;
        let e = &mut self.ega;
        e.misc = 0xA6;
        e.ac = [0; 21];
        // Normal and bright as the monitor shows them: greys on a colour one.
        let (normal, bright) = if mono { (0x08, 0x18) } else { (0x07, 0x3F) };
        if hercules {
            e.seq = [0x03, 0x01, 0x01, 0x00, 0x06];
            e.gc = [0, 0, 0, 0, 0, 0x00, 0x01, 0x01, 0xFF];
            e.ac[1] = bright;
            e.ac[0x10] = 0x01;
            e.ac[0x12] = 0x01;
        } else {
            e.seq = [0x03, 0x00, 0x03, 0x00, 0x03];
            e.gc = [0, 0, 0, 0, 0, 0x10, 0x0A, 0, 0xFF];
            for (i, a) in e.ac.iter_mut().enumerate().take(16).skip(1) {
                *a = if i < 8 { normal } else { bright };
            }
            e.ac[0x10] = 0x06 | if mode & 0x20 != 0 { 0x08 } else { 0 };
            e.ac[0x12] = 0x0F;
            // Nine-dot characters start unpanned at 8.
            e.ac[0x13] = 0x08;
        }
        e.ac_index = if mode & 0x08 != 0 { 0x20 } else { 0 };
        if hercules {
            let page = if mode & 0x80 != 0 { 0x8000 } else { 0 };
            self.timing(2, true, true, true, page);
        } else {
            self.timing(1, false, false, false, 0);
            // The underline on the 13th line of 14.
            self.ega.crtc[0x14] = 12;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::font::{own_cga, own_mda};

    fn pega() -> Pega {
        Pega::new(Monitor::Enhanced, own_cga(true), own_mda())
    }

    fn crtc6845(p: &mut Pega, base: u16, regs: &[u8]) {
        for (i, v) in regs.iter().enumerate() {
            p.io_write(base, i as u8, 0);
            p.io_write(base + 1, *v, 0);
        }
    }

    /// The IBM BIOS's 6845 values for CGA mode 3, mode 4 and mode 6, and the MDA and Hercules graphics.
    const CGA80: [u8; 16] = [0x71, 0x50, 0x5A, 0x0A, 0x1F, 0x06, 0x19, 0x1C, 0x02, 0x07, 0x06, 0x07, 0, 0, 0, 0];
    const CGA320: [u8; 16] = [0x38, 0x28, 0x2D, 0x0A, 0x7F, 0x06, 0x64, 0x70, 0x02, 0x01, 0x06, 0x07, 0, 0, 0, 0];
    const MDA: [u8; 16] = [0x61, 0x50, 0x52, 0x0F, 0x19, 0x06, 0x19, 0x19, 0x02, 0x0D, 0x0B, 0x0C, 0, 0, 0, 0];
    const HERCULES: [u8; 16] = [0x35, 0x2D, 0x2E, 0x07, 0x5B, 0x02, 0x57, 0x57, 0x02, 0x03, 0x00, 0x00, 0, 0, 0, 0];

    fn frames(p: &mut Pega, n: u64) {
        p.ega.run_frames(n);
    }

    #[test]
    fn cga_text_runs_in_emulation_with_the_cga_s_layout_and_colours() {
        let mut p = pega();
        p.io_write(0x3D8, 0x29, 0);
        assert_eq!(p.emulation, Emulation::Cga);
        crtc6845(&mut p, 0x3D4, &CGA80);
        p.io_write(0x3D9, 0x01, 0);
        p.write(0xB8000, b'A');
        p.write(0xB8001, 0x1E);
        frames(&mut p, 2);
        let (w, h, _) = p.ega.picture();
        assert_eq!((w, h), (640, 200));
        let glyph = own_cga(true).glyph(b'A').to_vec();
        for (row, bits) in glyph.iter().enumerate() {
            for x in 0..8 {
                let want = if bits & (0x80 >> x) != 0 { [0xFF, 0xFF, 0x55] } else { [0, 0, 0xAA] };
                assert_eq!(p.ega.pixel(x, row), want, "{x},{row}");
            }
        }
        // 60 frames a second, 262 lines.
        assert_eq!(p.ega.total_lines(), 262);
        assert_eq!(p.ega.dot_hz() / p.ega.line_length(), 15_699);
        // The border is the colour register's.
        assert_eq!(p.ega.border_rgb(), [0, 0, 0xAA]);
    }

    #[test]
    fn cga_320x200_uses_its_two_banks_and_palettes() {
        let mut p = pega();
        crtc6845(&mut p, 0x3D4, &CGA320);
        p.io_write(0x3D8, 0x0A, 0);
        p.io_write(0x3D9, 0x30, 0);
        assert!(p.write(0xB8000, 0b01_10_11_00));
        assert!(p.write(0xBA000, 0b11_00_00_00));
        frames(&mut p, 2);
        assert_eq!(p.ega.picture().1, 200);
        assert_eq!(p.ega.pixel(0, 0), [0x55, 0xFF, 0xFF]);
        assert_eq!(p.ega.pixel(2, 0), [0xFF, 0x55, 0xFF]);
        assert_eq!(p.ega.pixel(4, 0), [0xFF, 0xFF, 0xFF]);
        assert_eq!(p.ega.pixel(6, 0), [0, 0, 0]);
        assert_eq!(p.ega.pixel(0, 1), [0xFF, 0xFF, 0xFF]);
        // Palette 0 dim: green, red, brown.
        p.io_write(0x3D9, 0x00, 0);
        frames(&mut p, 1);
        assert_eq!(p.ega.pixel(4, 0), [0xAA, 0x55, 0x00]);
        // The status register's retrace bit comes and goes.
        let mut seen = [false, false];
        let base = p.ega.sys_dot;
        for i in 0..2000u64 {
            let s = p.io_read(0x3DA, base + p.ega.line_length() * i).unwrap();
            seen[usize::from(s & 8 != 0)] = true;
        }
        assert_eq!(seen, [true, true]);
    }

    #[test]
    fn mda_text_and_hercules_graphics_and_back_to_the_ega() {
        let mut p = pega();
        crtc6845(&mut p, 0x3B4, &MDA);
        p.io_write(0x3B8, 0x08, 0);
        assert_eq!(p.emulation, Emulation::Mda);
        p.write(0xB0000, 0xDB);
        p.write(0xB0001, 0x0F);
        p.write(0xB0002, b'_');
        p.write(0xB0003, 0x01);
        frames(&mut p, 2);
        let (w, h, _) = p.ega.picture();
        assert_eq!((w, h), (720, 350));
        assert_eq!(p.ega.pixel(3, 3), [0xFF, 0xFF, 0xFF]);
        // The ninth column of a block joins the next.
        assert_eq!(p.ega.pixel(8, 3), [0xFF, 0xFF, 0xFF]);
        // Attribute 01h underlines on the 13th line.
        assert_eq!(p.ega.pixel(12, 12), [0xAA, 0xAA, 0xAA]);
        // Hercules graphics: the switch allows them, the mode turns them on; four banks.
        p.io_write(0x3BF, 0x03, 0);
        p.io_write(0x3B8, 0x0A, 0);
        crtc6845(&mut p, 0x3B4, &HERCULES);
        assert_eq!(p.emulation, Emulation::Hercules);
        // (The text's first character is still in plane 0.)
        assert!(p.write(0xB0000, 0x00));
        assert!(p.write(0xB0000 + 0x2000, 0x80));
        assert!(p.write(0xB0000 + 0x6000 + 90, 0x01));
        frames(&mut p, 2);
        let (w, h, _) = p.ega.picture();
        assert_eq!((w, h), (720, 348));
        assert_eq!(p.ega.pixel(0, 1), [0xFF, 0xFF, 0xFF]);
        assert_eq!(p.ega.pixel(7, 7), [0xFF, 0xFF, 0xFF]);
        assert_eq!(p.ega.pixel(0, 0), [0, 0, 0]);
        // The second page at B8000h.
        assert!(p.write(0xB8000, 0xFF));
        p.io_write(0x3B8, 0x8A, 0);
        frames(&mut p, 2);
        assert_eq!(p.ega.pixel(0, 0), [0xFF, 0xFF, 0xFF]);
        // Bit 7 of the status is low in the vertical sync.
        let mut seen = [false, false];
        let base = p.ega.sys_dot;
        for i in 0..2000u64 {
            let s = p.io_read(0x3BA, base + 200 * i).unwrap();
            seen[usize::from(s & 0x80 != 0)] = true;
        }
        assert_eq!(seen, [true, true]);
        // An EGA register brings the EGA's own back.
        p.io_write(0x3C4, 0x02, p.ega.sys_dot);
        assert_eq!(p.emulation, Emulation::Ega);
        assert!(!p.claims(0xB0000) || p.ega.gc[6] >> 2 & 3 == 2);
    }

    #[test]
    fn locked_it_stays_in_its_emulation() {
        let mut p = pega();
        p.io_write(0x3D8, 0x29, 0);
        p.locked = true;
        p.io_write(0x3B8, 0x08, 0);
        p.io_write(0x3C4, 0x02, 0);
        assert_eq!(p.emulation, Emulation::Cga);
    }
}

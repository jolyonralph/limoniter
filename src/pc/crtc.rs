//! The Motorola MC6845 CRT controller, as the IBM CGA and MDA use it. Written for Limoniter from Motorola's MC6845
//! data sheet; no emulator's code.
//!
//! Its counters compare for equality, not "greater than", which is what demos lean on: a total written lower than
//! where the counter has got to lets it run on round its full range (256 characters, 128 rows, 32 lines) before it
//! matches again. The start address is taken only when a frame begins, the next row's address is taken when the
//! character counter reaches the displayed count on a row's last line, the vertical sync is always 16 lines (the
//! MC6845 ignores R3's top half) and the cursor's blink modes are R10's bits 5 and 6.

/// What the CRTC puts out for one character clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Out {
    pub ma: u16,
    pub ra: u8,
    /// Display enable.
    pub display: bool,
    pub cursor: bool,
    pub hsync: bool,
    pub vsync: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Crtc {
    pub regs: [u8; 18],
    pub index: u8,
    /// The character counter.
    pub hc: u8,
    /// The character row counter.
    pub row: u8,
    /// The raster (line within the row) counter.
    pub ra: u8,
    ma: u16,
    ma_row: u16,
    ma_next: u16,
    hsync_left: u8,
    vsync_left: u8,
    adjusting: bool,
    adjust_count: u8,
    hdisp: bool,
    vdisp: bool,
    /// Frames since power-on, for the cursor's blink.
    pub frames: u32,
    /// A whole line has gone by since the last call that said so.
    pub line_ended: bool,
    pub frame_ended: bool,
}

impl Crtc {
    pub fn select(&mut self, index: u8) {
        self.index = index & 0x1F;
    }

    pub fn write(&mut self, value: u8) {
        let mask = match self.index {
            0..=3 => 0xFF,
            4 | 6 | 7 => 0x7F,
            5 | 9 | 11 => 0x1F,
            8 => 0x03,
            10 => 0x7F,
            12 | 14 => 0x3F,
            13 | 15 => 0xFF,
            _ => return,
        };
        self.regs[usize::from(self.index)] = value & mask;
    }

    /// Only the cursor address and the light pen can be read; everything else reads as 0.
    pub fn read(&self) -> u8 {
        match self.index {
            14..=17 => self.regs[usize::from(self.index)],
            _ => 0,
        }
    }

    pub fn start_address(&self) -> u16 {
        u16::from(self.regs[12]) << 8 | u16::from(self.regs[13])
    }

    pub fn cursor_address(&self) -> u16 {
        u16::from(self.regs[14]) << 8 | u16::from(self.regs[15])
    }

    /// The light pen strobe: the address now is latched into R16 and R17.
    pub fn light_pen(&mut self) {
        self.regs[16] = ((self.ma >> 8) & 0x3F) as u8;
        self.regs[17] = self.ma as u8;
    }

    fn cursor_on(&self) -> bool {
        let start = self.regs[10] & 0x1F;
        let end = self.regs[11] & 0x1F;
        if self.ma & 0x3FFF != self.cursor_address() & 0x3FFF {
            return false;
        }
        // A start after the end wraps round the row, as on the MC6845.
        let in_rows = if start <= end { self.ra >= start && self.ra <= end } else { self.ra >= start || self.ra <= end };
        if !in_rows {
            return false;
        }
        match (self.regs[10] >> 5) & 3 {
            0 => true,
            1 => false,
            2 => self.frames & 8 == 0,
            _ => self.frames & 16 == 0,
        }
    }

    /// One character clock.
    pub fn tick(&mut self) -> Out {
        let r = self.regs;
        // The horizontal sync starts in the character where the counter matches R2.
        if self.hc == r[2] {
            self.hsync_left = match r[3] & 0x0F {
                0 => 16,
                n => n,
            };
        }
        if self.hc == r[1] {
            self.hdisp = false;
            if self.ra == r[9] {
                self.ma_next = self.ma;
            }
        }
        let display = self.hdisp && self.vdisp;
        let out = Out {
            ma: self.ma,
            ra: self.ra,
            display,
            cursor: display && self.cursor_on(),
            hsync: self.hsync_left > 0,
            vsync: self.vsync_left > 0,
        };
        if self.hsync_left > 0 {
            self.hsync_left -= 1;
        }
        self.ma = self.ma.wrapping_add(1) & 0x3FFF;
        if self.hc == r[0] {
            self.hc = 0;
            self.hdisp = true;
            self.end_of_line();
        } else {
            self.hc = self.hc.wrapping_add(1);
        }
        out
    }

    fn end_of_line(&mut self) {
        let r = self.regs;
        self.line_ended = true;
        if self.vsync_left > 0 {
            self.vsync_left -= 1;
        }
        if self.adjusting {
            // R5 extra lines after the last row, then the next frame.
            self.adjust_count = (self.adjust_count + 1) & 0x1F;
            if self.adjust_count == r[5] {
                self.new_frame();
            } else {
                self.ra = (self.ra + 1) & 0x1F;
                self.ma = self.ma_row;
            }
            return;
        }
        if self.ra == r[9] {
            if self.row == r[4] {
                if r[5] > 0 {
                    self.adjusting = true;
                    self.adjust_count = 0;
                    self.ra = 0;
                    self.ma_row = self.ma_next;
                    self.ma = self.ma_row;
                } else {
                    self.new_frame();
                }
                return;
            }
            self.row = (self.row + 1) & 0x7F;
            self.ra = 0;
            self.ma_row = self.ma_next;
            self.ma = self.ma_row;
            if self.row == r[6] {
                self.vdisp = false;
            }
            if self.row == r[7] {
                self.vsync_left = 16;
            }
        } else {
            self.ra = (self.ra + 1) & 0x1F;
            self.ma = self.ma_row;
        }
    }

    fn new_frame(&mut self) {
        let r = self.regs;
        self.adjusting = false;
        self.adjust_count = 0;
        self.row = 0;
        self.ra = 0;
        self.frames = self.frames.wrapping_add(1);
        self.frame_ended = true;
        self.ma_row = self.start_address() & 0x3FFF;
        self.ma_next = self.ma_row;
        self.ma = self.ma_row;
        self.vdisp = r[6] != 0;
        if r[7] == 0 {
            self.vsync_left = 16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(regs: &[u8]) -> Crtc {
        let mut c = Crtc::default();
        for (i, v) in regs.iter().enumerate() {
            c.select(i as u8);
            c.write(*v);
        }
        c
    }

    /// The BIOS's 80-column text values: 114 characters a line and 262 lines a frame.
    pub const TEXT80: [u8; 16] = [0x71, 0x50, 0x5A, 0x0A, 0x1F, 0x06, 0x19, 0x1C, 0x02, 0x07, 0x06, 0x07, 0, 0, 0, 0];

    fn frame_clocks(c: &mut Crtc) -> (u64, u32, u32) {
        // Run to a frame start, then count one frame.
        while !std::mem::take(&mut c.frame_ended) {
            c.tick();
        }
        c.line_ended = false;
        let mut clocks = 0;
        let mut lines = 0;
        let mut shown = 0;
        loop {
            let o = c.tick();
            clocks += 1;
            if o.display {
                shown += 1;
            }
            if std::mem::take(&mut c.line_ended) {
                lines += 1;
            }
            if std::mem::take(&mut c.frame_ended) {
                return (clocks, lines, shown);
            }
        }
    }

    #[test]
    fn text_frame_timing() {
        let mut c = with(&TEXT80);
        let (clocks, lines, shown) = frame_clocks(&mut c);
        assert_eq!(lines, 262);
        assert_eq!(clocks, 114 * 262);
        assert_eq!(shown, 80 * 200);
    }

    #[test]
    fn addresses_rows_and_start() {
        let mut regs = TEXT80;
        regs[12] = 0x01;
        regs[13] = 0x00;
        let mut c = with(&regs);
        let (_, _, _) = frame_clocks(&mut c);
        // At the frame start: MA from the start address, then one row of 80 every 8 lines.
        let o = c.tick();
        assert_eq!((o.ma, o.ra, o.display), (0x100, 0, true));
        for _ in 0..113 {
            c.tick();
        }
        let o = c.tick();
        assert_eq!((o.ma, o.ra), (0x100, 1));
        for _ in 0..(114 * 7 - 1) {
            c.tick();
        }
        let o = c.tick();
        assert_eq!((o.ma, o.ra), (0x150, 0));
    }

    #[test]
    fn a_total_written_below_the_count_runs_round() {
        let mut c = with(&TEXT80);
        for _ in 0..100 {
            c.tick();
        }
        c.select(0);
        c.write(0x10);
        let mut n = 0;
        while !std::mem::take(&mut c.line_ended) {
            c.tick();
            n += 1;
        }
        // From 100 up to 255, round to 0 and on to 16.
        assert_eq!(n, 156 + 17);
    }

    #[test]
    fn vsync_is_16_lines_and_cursor_blinks() {
        let mut regs = TEXT80;
        regs[3] = 0xFA;
        let mut c = with(&regs);
        frame_clocks(&mut c);
        let mut vs_lines = 0;
        for _ in 0..262 {
            let mut any = false;
            for _ in 0..114 {
                any |= c.tick().vsync;
            }
            if any {
                vs_lines += 1;
            }
        }
        assert_eq!(vs_lines, 16);
        let mut c = with(&[0x71, 0x50, 0x5A, 0x0A, 0x1F, 0x06, 0x19, 0x1C, 0x02, 0x07, 0x46, 0x07, 0, 0, 0, 0]);
        let mut seen = [false; 2];
        for _ in 0..40 {
            let (_, _, _) = frame_clocks(&mut c);
            let blink_on = c.frames & 8 == 0;
            let mut cursor = false;
            for _ in 0..114 * 8 {
                cursor |= c.tick().cursor;
            }
            assert_eq!(cursor, blink_on);
            seen[usize::from(cursor)] = true;
        }
        assert_eq!(seen, [true, true]);
        c.select(14);
        c.write(0x12);
        c.select(14);
        assert_eq!(c.read(), 0x12);
        c.select(1);
        assert_eq!(c.read(), 0);
    }
}

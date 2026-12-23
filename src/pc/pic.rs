//! The Intel 8259A programmable interrupt controller: the PC and XT have one, at ports 20h and 21h, with the timer on
//! IR 0, the keyboard on IR 1, the floppy disk controller on IR 6 and the hard disk on IR 5. Written for Limoniter
//! from Intel's 8259A data sheet: the initialisation words (ICW1 to ICW4), the operation words (the mask, the EOI
//! kinds and rotation, the special mask mode, polling and reading IRR or ISR), edge and level triggering, the
//! priority resolver and the acknowledge cycle that gives the CPU its vector. No emulator's code.
//!
//! Only the single-controller wiring is built (the AT's cascade comes with the AT); ICW3 is taken and kept.

#[derive(Clone, Debug)]
pub struct Pic {
    /// Interrupt request register: requests waiting.
    pub irr: u8,
    /// In-service register: requests acknowledged and not yet ended.
    pub isr: u8,
    /// Interrupt mask register.
    pub imr: u8,
    /// The IR lines as they are now.
    lines: u8,
    /// Edge mode: the rising edges seen and not yet acknowledged.
    edges: u8,
    /// The top five bits of each vector (ICW2).
    pub vector_base: u8,
    pub level_triggered: bool,
    pub single: bool,
    pub auto_eoi: bool,
    pub icw3: u8,
    pub icw4: u8,
    /// Waiting for ICW2, then ICW3 and ICW4 if they're wanted.
    init_step: u8,
    needs_icw4: bool,
    /// The IR with the lowest priority (7 after initialising, so IR 0 is highest); rotation moves it.
    pub lowest: u8,
    rotate_in_aeoi: bool,
    special_mask: bool,
    /// What a read of port 20h gives: false the IRR, true the ISR.
    read_isr: bool,
    /// A poll command was given; the next read of port 20h answers it.
    poll: bool,
    /// The chip has been initialised (until then it won't interrupt).
    pub ready: bool,
}

impl Default for Pic {
    fn default() -> Pic {
        Pic {
            irr: 0,
            isr: 0,
            imr: 0xFF,
            lines: 0,
            edges: 0,
            vector_base: 0,
            level_triggered: false,
            single: true,
            auto_eoi: false,
            icw3: 0,
            icw4: 0,
            init_step: 0,
            needs_icw4: false,
            lowest: 7,
            rotate_in_aeoi: false,
            special_mask: false,
            read_isr: false,
            poll: false,
            ready: false,
        }
    }
}

impl Pic {
    /// IR numbers from the highest priority to the lowest.
    fn priority_order(&self) -> impl Iterator<Item = u8> {
        let start = (self.lowest + 1) & 7;
        (0..8).map(move |i| (start + i) & 7)
    }

    fn refresh_irr(&mut self) {
        self.irr = if self.level_triggered { self.lines } else { self.edges & self.lines };
    }

    /// Raise or lower IR line `irq`.
    pub fn set_irq(&mut self, irq: u8, level: bool) {
        let bit = 1 << (irq & 7);
        if level && self.lines & bit == 0 {
            self.edges |= bit;
        }
        if level {
            self.lines |= bit;
        } else {
            self.lines &= !bit;
        }
        self.refresh_irr();
    }

    /// The highest-priority request that may interrupt now, if any.
    fn pending(&self) -> Option<u8> {
        if !self.ready {
            return None;
        }
        let requests = self.irr & !self.imr;
        for ir in self.priority_order() {
            let bit = 1 << ir;
            // Something of this priority or higher being served blocks it, unless the special mask mode is on,
            // when only that very level is blocked (through the mask, as the data sheet describes).
            if self.isr & bit != 0 && !self.special_mask {
                return None;
            }
            if requests & bit != 0 && self.isr & bit == 0 {
                return Some(ir);
            }
        }
        None
    }

    /// The INT output, to the 8088's INTR.
    pub fn intr(&self) -> bool {
        self.pending().is_some()
    }

    /// The interrupt-acknowledge cycles: the vector, with the request moved into service. With nothing to give the
    /// 8259A answers IR 7 without setting it in service (a spurious interrupt).
    pub fn acknowledge(&mut self) -> u8 {
        let Some(ir) = self.pending() else {
            return self.vector_base | 7;
        };
        let bit = 1 << ir;
        self.edges &= !bit;
        self.refresh_irr();
        if self.auto_eoi {
            if self.rotate_in_aeoi {
                self.lowest = ir;
            }
        } else {
            self.isr |= bit;
        }
        self.vector_base | ir
    }

    /// The highest-priority level in service.
    fn highest_in_service(&self) -> Option<u8> {
        self.priority_order().find(|ir| self.isr & (1 << ir) != 0)
    }

    pub fn read(&mut self, port: u16) -> u8 {
        if port & 1 == 1 {
            return self.imr;
        }
        if self.poll {
            self.poll = false;
            return match self.pending() {
                Some(_) => 0x80 | (self.acknowledge() & 7),
                None => 0,
            };
        }
        if self.read_isr { self.isr } else { self.irr }
    }

    pub fn write(&mut self, port: u16, value: u8) {
        if port & 1 == 0 {
            if value & 0x10 != 0 {
                // ICW1: start again.
                self.level_triggered = value & 0x08 != 0;
                self.single = value & 0x02 != 0;
                self.needs_icw4 = value & 0x01 != 0;
                self.imr = 0;
                self.isr = 0;
                self.edges = 0;
                self.lowest = 7;
                self.special_mask = false;
                self.read_isr = false;
                self.rotate_in_aeoi = false;
                self.auto_eoi = false;
                self.icw4 = 0;
                self.init_step = 2;
                self.ready = false;
                self.refresh_irr();
            } else if value & 0x08 != 0 {
                // OCW3.
                if value & 0x04 != 0 {
                    self.poll = true;
                }
                if value & 0x02 != 0 {
                    self.read_isr = value & 0x01 != 0;
                }
                if value & 0x40 != 0 {
                    self.special_mask = value & 0x20 != 0;
                }
            } else {
                self.ocw2(value);
            }
            return;
        }
        match self.init_step {
            2 => {
                self.vector_base = value & 0xF8;
                self.init_step = if !self.single { 3 } else if self.needs_icw4 { 4 } else { 0 };
                self.ready = self.init_step == 0;
            }
            3 => {
                self.icw3 = value;
                self.init_step = if self.needs_icw4 { 4 } else { 0 };
                self.ready = self.init_step == 0;
            }
            4 => {
                self.icw4 = value;
                self.auto_eoi = value & 0x02 != 0;
                self.init_step = 0;
                self.ready = true;
            }
            _ => self.imr = value,
        }
    }

    fn ocw2(&mut self, value: u8) {
        let level = value & 7;
        match value >> 5 {
            // Non-specific EOI, and with rotation.
            0b001 | 0b101 => {
                if let Some(ir) = self.highest_in_service() {
                    self.isr &= !(1 << ir);
                    if value >> 5 == 0b101 {
                        self.lowest = ir;
                    }
                }
            }
            // Specific EOI, and with rotation.
            0b011 | 0b111 => {
                self.isr &= !(1 << level);
                if value >> 5 == 0b111 {
                    self.lowest = level;
                }
            }
            0b100 => self.rotate_in_aeoi = true,
            0b000 => self.rotate_in_aeoi = false,
            0b110 => self.lowest = level,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the PC's BIOS sets it up: edge triggered, single, ICW4 wanted, vectors from 8, buffered 8086 mode.
    fn pc_pic() -> Pic {
        let mut pic = Pic::default();
        pic.write(0x20, 0x13);
        pic.write(0x21, 0x08);
        pic.write(0x21, 0x09);
        pic.write(0x21, 0x00);
        pic
    }

    #[test]
    fn vectors_and_priority() {
        let mut pic = pc_pic();
        assert!(!pic.intr());
        pic.set_irq(6, true);
        pic.set_irq(1, true);
        assert!(pic.intr());
        assert_eq!(pic.acknowledge(), 0x09);
        assert_eq!(pic.isr, 0x02);
        // IR 6 has lower priority, so waits for IR 1's EOI.
        assert!(!pic.intr());
        pic.write(0x20, 0x20);
        assert!(pic.intr());
        assert_eq!(pic.acknowledge(), 0x0E);
        // IR 0 is higher than IR 6 and may nest.
        pic.set_irq(0, true);
        assert!(pic.intr());
        assert_eq!(pic.acknowledge(), 0x08);
        assert_eq!(pic.isr, 0x41);
        pic.write(0x20, 0x20);
        assert_eq!(pic.isr, 0x40, "non-specific EOI ends the highest");
        pic.write(0x20, 0x66);
        assert_eq!(pic.isr, 0);
    }

    #[test]
    fn edge_needs_a_new_rising_edge() {
        let mut pic = pc_pic();
        pic.set_irq(0, true);
        assert_eq!(pic.acknowledge(), 8);
        pic.write(0x20, 0x20);
        assert!(!pic.intr(), "still high, but no new edge");
        pic.set_irq(0, false);
        pic.set_irq(0, true);
        assert!(pic.intr());
    }

    #[test]
    fn level_mode_follows_the_line() {
        let mut pic = Pic::default();
        pic.write(0x20, 0x1B);
        pic.write(0x21, 0x08);
        pic.write(0x21, 0x01);
        pic.write(0x21, 0x00);
        pic.set_irq(3, true);
        assert_eq!(pic.acknowledge(), 0x0B);
        pic.write(0x20, 0x20);
        assert!(pic.intr(), "level still high asks again");
    }

    #[test]
    fn mask_spurious_and_reads() {
        let mut pic = pc_pic();
        pic.write(0x21, 0x02);
        pic.set_irq(1, true);
        assert!(!pic.intr());
        assert_eq!(pic.read(0x20), 0x02, "IRR by default");
        assert_eq!(pic.read(0x21), 0x02);
        // The request goes before the acknowledge: IR 7 without in-service.
        pic.write(0x21, 0x00);
        pic.set_irq(1, false);
        assert_eq!(pic.acknowledge(), 0x0F);
        assert_eq!(pic.isr, 0);
        pic.set_irq(4, true);
        pic.acknowledge();
        pic.write(0x20, 0x0B);
        assert_eq!(pic.read(0x20), 0x10, "ISR after OCW3");
    }

    #[test]
    fn auto_eoi_rotation_and_poll() {
        let mut pic = Pic::default();
        pic.write(0x20, 0x13);
        pic.write(0x21, 0x08);
        pic.write(0x21, 0x03);
        pic.write(0x21, 0x00);
        pic.set_irq(2, true);
        assert_eq!(pic.acknowledge(), 0x0A);
        assert_eq!(pic.isr, 0, "auto EOI");
        // Rotate on non-specific EOI: the level ended becomes the lowest.
        let mut pic = pc_pic();
        pic.set_irq(2, true);
        pic.acknowledge();
        pic.write(0x20, 0xA0);
        assert_eq!(pic.lowest, 2);
        pic.set_irq(1, true);
        pic.set_irq(3, true);
        assert_eq!(pic.acknowledge(), 0x0B, "IR 3 is now highest");
        // Poll.
        let mut pic = pc_pic();
        pic.set_irq(5, true);
        pic.write(0x20, 0x0C);
        assert_eq!(pic.read(0x20), 0x85);
        assert_eq!(pic.isr, 0x20);
        // Set priority.
        pic.write(0x20, 0xC4);
        assert_eq!(pic.lowest, 4);
    }

    #[test]
    fn special_mask_lets_lower_levels_in() {
        let mut pic = pc_pic();
        pic.set_irq(1, true);
        pic.acknowledge();
        pic.write(0x20, 0x68);
        pic.write(0x21, 0x02);
        pic.set_irq(5, true);
        assert!(pic.intr());
        assert_eq!(pic.acknowledge(), 0x0D);
    }
}

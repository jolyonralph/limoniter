//! The Intel 8237A DMA controller and the PC's page registers: channel 0 refreshes memory (asked by PIT counter 1
//! every 15 µs), channel 2 moves the floppy disk's bytes and channel 3 the XT's hard disk's. Written for Limoniter
//! from Intel's 8237A data sheet (the registers, the byte pointer flip-flop, the modes, auto-initialise, terminal
//! count, the status and the masks) and the IBM PC and XT Technical References (the 74LS670 page registers at 80h to
//! 83h, four bits on the PC and XT). No emulator's code.
//!
//! The controller doesn't move bytes itself here: a device raises its request (`set_dreq`), the machine sees it
//! through `pending`, takes the bus for one transfer and calls `transfer`, which says where in memory and which way,
//! and moves the address and count on. Each transfer is a bus cycle the CPU loses: `stolen` counts them per channel,
//! so the machine can hold the 8088 for each (four clocks and the controller's wait, five or six on the real PC).

/// Which way a transfer goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Neither: addresses are counted but nothing is written (the PC's refresh uses a read; a verify also does nothing).
    Verify,
    /// From the device to memory (a disk read).
    Write,
    /// From memory to the device (a disk write, and the refresh).
    Read,
}

/// One transfer the machine is to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub channel: usize,
    /// The 20-bit address, page register included.
    pub address: u32,
    pub kind: Kind,
    /// This was the last byte: the device sees terminal count (the floppy controller stops on it).
    pub terminal: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Channel {
    pub base_address: u16,
    pub base_count: u16,
    pub address: u16,
    pub count: u16,
    pub mode: u8,
    pub page: u8,
    pub masked: bool,
    pub dreq: bool,
    /// A software request (the request register).
    pub soft_request: bool,
    pub tc_reached: bool,
}

impl Channel {
    pub fn kind(&self) -> Kind {
        match (self.mode >> 2) & 3 {
            1 => Kind::Write,
            2 => Kind::Read,
            _ => Kind::Verify,
        }
    }
    fn auto_init(&self) -> bool {
        self.mode & 0x10 != 0
    }
    fn decrement(&self) -> bool {
        self.mode & 0x20 != 0
    }
    /// 0 demand, 1 single, 2 block, 3 cascade.
    pub fn transfer_mode(&self) -> u8 {
        self.mode >> 6
    }
}

#[derive(Clone, Debug)]
pub struct Dma {
    pub channels: [Channel; 4],
    pub command: u8,
    /// The byte pointer flip-flop: the next byte of an address or count is the high one.
    high_next: bool,
    pub temporary: u8,
    /// Transfers made on each channel, bus cycles taken from the CPU.
    pub stolen: [u64; 4],
    /// A block transfer in progress on this channel keeps the bus until its count ends.
    block: Option<usize>,
}

impl Default for Dma {
    fn default() -> Dma {
        let mut channels: [Channel; 4] = Default::default();
        for c in channels.iter_mut() {
            c.masked = true;
        }
        Dma { channels, command: 0, high_next: false, temporary: 0, stolen: [0; 4], block: None }
    }
}

impl Dma {
    fn disabled(&self) -> bool {
        self.command & 0x04 != 0
    }

    /// The device's request line for `channel`.
    pub fn set_dreq(&mut self, channel: usize, level: bool) {
        self.channels[channel].dreq = level;
    }

    /// The channel to serve now, by fixed priority (channel 0 highest; the rotating priority bit is honoured).
    pub fn pending(&self) -> Option<usize> {
        if self.disabled() {
            return None;
        }
        if let Some(b) = self.block {
            return Some(b);
        }
        // The DREQ sense bit (command bit 6) makes requests active low; the PC leaves it at 0.
        let active_low = self.command & 0x40 != 0;
        (0..4).find(|&i| {
            let c = &self.channels[i];
            c.soft_request || (!c.masked && (c.dreq != active_low))
        })
    }

    /// Make one transfer on `channel` (which `pending` gave).
    pub fn transfer(&mut self, channel: usize) -> Transfer {
        let c = &mut self.channels[channel];
        let address = u32::from(c.page & 0x0F) << 16 | u32::from(c.address);
        let kind = c.kind();
        if self.command & 0x02 == 0 || channel != 0 {
            c.address = if c.decrement() { c.address.wrapping_sub(1) } else { c.address.wrapping_add(1) };
        }
        let terminal = c.count == 0;
        c.count = c.count.wrapping_sub(1);
        self.stolen[channel] += 1;
        if terminal {
            c.tc_reached = true;
            c.soft_request = false;
            if c.auto_init() {
                c.address = c.base_address;
                c.count = c.base_count;
            } else {
                c.masked = true;
            }
            self.block = None;
        } else if c.transfer_mode() == 2 || (c.soft_request && c.transfer_mode() != 0) {
            self.block = Some(channel);
        }
        Transfer { channel, address, kind, terminal }
    }

    /// A read of port 00h to 0Fh.
    pub fn read(&mut self, port: u16) -> u8 {
        let port = port & 0x0F;
        if port < 8 {
            let c = &self.channels[usize::from(port >> 1)];
            let value = if port & 1 == 0 { c.address } else { c.count };
            let high = self.high_next;
            self.high_next = !high;
            return if high { (value >> 8) as u8 } else { value as u8 };
        }
        match port {
            8 => {
                let mut status = 0;
                for (i, c) in self.channels.iter_mut().enumerate() {
                    if std::mem::take(&mut c.tc_reached) {
                        status |= 1 << i;
                    }
                    if c.dreq {
                        status |= 0x10 << i;
                    }
                }
                status
            }
            0x0D => self.temporary,
            _ => 0xFF,
        }
    }

    /// A write of port 00h to 0Fh.
    pub fn write(&mut self, port: u16, value: u8) {
        let port = port & 0x0F;
        if port < 8 {
            let high = self.high_next;
            self.high_next = !high;
            let c = &mut self.channels[usize::from(port >> 1)];
            let set = |v: &mut u16| *v = if high { (*v & 0x00FF) | u16::from(value) << 8 } else { (*v & 0xFF00) | u16::from(value) };
            // A write goes to both the base and the current register.
            if port & 1 == 0 {
                set(&mut c.base_address);
                c.address = c.base_address;
            } else {
                set(&mut c.base_count);
                c.count = c.base_count;
            }
            return;
        }
        match port {
            8 => self.command = value,
            9 => self.channels[usize::from(value & 3)].soft_request = value & 4 != 0,
            0x0A => self.channels[usize::from(value & 3)].masked = value & 4 != 0,
            0x0B => self.channels[usize::from(value & 3)].mode = value,
            0x0C => self.high_next = false,
            0x0D => self.master_clear(),
            0x0E => {
                for c in self.channels.iter_mut() {
                    c.masked = false;
                }
            }
            0x0F => {
                for (i, c) in self.channels.iter_mut().enumerate() {
                    c.masked = value & (1 << i) != 0;
                }
            }
            _ => {}
        }
    }

    fn master_clear(&mut self) {
        self.command = 0;
        self.high_next = false;
        self.temporary = 0;
        self.block = None;
        for c in self.channels.iter_mut() {
            c.masked = true;
            c.soft_request = false;
            c.tc_reached = false;
        }
    }

    /// The page registers at 80h to 83h (and their mirrors to 9Fh on the PC): 81h is channel 2's, 82h channel 3's,
    /// 83h channel 1's and 80h, with no channel of its own on the PC, channel 0's.
    pub fn write_page(&mut self, port: u16, value: u8) {
        let channel = [0, 2, 3, 1][usize::from(port & 3)];
        self.channels[channel].page = value & 0x0F;
    }

    pub fn read_page(&self, port: u16) -> u8 {
        let channel = [0, 2, 3, 1][usize::from(port & 3)];
        self.channels[channel].page | 0xF0
    }
}

/// Memory refresh, as the PC wires it: each rising edge of PIT counter 1's output raises channel 0's request, which
/// the DMA cycle that serves it drops again (the refresh flip-flop).
#[derive(Clone, Debug, Default)]
pub struct Refresh {
    last_out: bool,
}

impl Refresh {
    /// Called with counter 1's output after each PIT clock; raises DREQ 0 on its rising edge.
    pub fn update(&mut self, dma: &mut Dma, out1: bool) {
        if out1 && !self.last_out {
            dma.set_dreq(0, true);
        }
        self.last_out = out1;
    }

    /// After channel 0's transfer: the request is answered.
    pub fn served(dma: &mut Dma) {
        dma.set_dreq(0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::pit::Pit;

    #[test]
    fn floppy_read_set_up_as_the_bios_does() {
        let mut dma = Dma::default();
        dma.write(0x0C, 0);
        dma.write(0x0B, 0x46); // channel 2, single, write to memory
        dma.write(0x04, 0x00);
        dma.write(0x04, 0x7C);
        dma.write_page(0x81, 0x01);
        dma.write(0x05, 0xFF);
        dma.write(0x05, 0x01); // 512 bytes
        dma.write(0x0A, 0x02); // unmask
        assert_eq!(dma.pending(), None);
        dma.set_dreq(2, true);
        assert_eq!(dma.pending(), Some(2));
        let t = dma.transfer(2);
        assert_eq!(t, Transfer { channel: 2, address: 0x17C00, kind: Kind::Write, terminal: false });
        for _ in 0..510 {
            dma.transfer(2);
        }
        let last = dma.transfer(2);
        assert!(last.terminal);
        assert_eq!(last.address, 0x17DFF);
        assert!(dma.channels[2].masked, "no auto-initialise: masked at the end");
        assert_eq!(dma.read(8) & 0x04, 0x04);
        assert_eq!(dma.read(8) & 0x04, 0, "TC bit cleared by reading");
        assert_eq!(dma.stolen[2], 512);
        // Reading back the address: low then high.
        dma.write(0x0C, 0);
        assert_eq!(dma.read(4), 0x00);
        assert_eq!(dma.read(4), 0x7E);
    }

    #[test]
    fn refresh_follows_pit_counter_1() {
        let mut pit = Pit::new(false);
        let mut dma = Dma::default();
        let mut refresh = Refresh::default();
        // As the BIOS: counter 1 mode 2 with 18, channel 0 single read with auto-initialise, count FFFFh.
        pit.write(0x43, 0x54);
        pit.write(0x41, 18);
        dma.write(0x0B, 0x58);
        dma.write(0x01, 0xFF);
        dma.write(0x01, 0xFF);
        dma.write(0x0A, 0x00);
        let mut refreshes = 0;
        for _ in 0..18 * 100 {
            pit.tick();
            refresh.update(&mut dma, pit.out(1));
            if dma.pending() == Some(0) {
                let t = dma.transfer(0);
                assert_eq!(t.kind, Kind::Read);
                Refresh::served(&mut dma);
                refreshes += 1;
            }
        }
        assert!((99..=101).contains(&refreshes), "{refreshes}");
        assert_eq!(dma.stolen[0], refreshes);
        assert!(!dma.channels[0].masked, "auto-initialise keeps going");
    }

    #[test]
    fn masks_priority_and_auto_init() {
        let mut dma = Dma::default();
        dma.write(0x0F, 0x00);
        dma.set_dreq(3, true);
        dma.set_dreq(1, true);
        assert_eq!(dma.pending(), Some(1));
        dma.write(0x0A, 0x05);
        assert_eq!(dma.pending(), Some(3));
        dma.write(0x08, 0x04);
        assert_eq!(dma.pending(), None, "controller disabled");
        dma.write(0x08, 0x00);
        dma.write(0x0B, 0x53); // channel 3, auto-init, read
        dma.write(0x06, 0x10);
        dma.write(0x06, 0x00);
        dma.write(0x07, 0x01);
        dma.write(0x07, 0x00);
        dma.transfer(3);
        let t = dma.transfer(3);
        assert!(t.terminal);
        assert_eq!(dma.channels[3].address, 0x10);
        assert_eq!(dma.channels[3].count, 1);
        dma.write(0x0D, 0);
        assert!(dma.channels.iter().all(|c| c.masked));
        assert_eq!(dma.read_page(0x83), 0xF0);
    }
}

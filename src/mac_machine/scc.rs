//! The Z8530 serial chip, as far as a Mac with nothing on its serial ports needs: its registers, the interrupts its two
//! carrier-detect lines make, which on the Macs before ADB are the mouse's two axes, and transmitters that are always
//! ready, what they send going nowhere. From Zilog's Z8530 manual.

/// A channel: A is the modem port and the mouse across, B the printer port and the mouse up and down.
#[derive(Default, Clone)]
struct Channel {
    registers: [u8; 16],
    /// The carrier line, and what the status register had of it when its interrupt was made, until it's reset.
    carrier: bool,
    held: Option<bool>,
    /// The line's changed and its interrupt hasn't been answered.
    changed: bool,
    sent: bool,
}

#[derive(Default)]
pub struct Scc {
    channels: [Channel; 2],
    pointer: u8,
    /// The interrupt vector and the chip's master control, which both channels share.
    vector: u8,
    control: u8,
}

const A: usize = 0;

impl Channel {
    /// Set up for SDLC, the receiver looks for a flag until one comes, and with nothing connected none does. AppleTalk
    /// takes this for a free line, and without it waits for ever to send.
    fn hunting(&self) -> bool {
        self.registers[4] & 0x3C == 0x20
    }
}

impl Scc {
    pub fn reset(&mut self) {
        let carriers = [self.channels[0].carrier, self.channels[1].carrier];
        *self = Scc::default();
        for (channel, carrier) in self.channels.iter_mut().zip(carriers) {
            channel.carrier = carrier;
        }
    }

    pub fn carrier(&self, channel: usize) -> bool {
        self.channels[channel].carrier
    }

    pub fn set_carrier(&mut self, channel: usize, on: bool) {
        let c = &mut self.channels[channel];
        if c.carrier == on {
            return;
        }
        // Register 15 says which lines' changes count, and register 1 whether they interrupt.
        if c.registers[15] & 0x08 != 0 && c.held.is_none() {
            c.changed = true;
            // The status shows the line as it is now, and keeps showing that until it's reset.
            c.held = Some(on);
        }
        c.carrier = on;
    }

    /// The mouse waits to make its next step until the last one's been seen.
    pub fn waiting(&self, channel: usize) -> bool {
        let c = &self.channels[channel];
        c.changed && c.registers[1] & 1 != 0 && self.control & 0x08 != 0
    }

    pub fn interrupt(&self) -> bool {
        self.control & 0x08 != 0 && self.channels.iter().any(|c| (c.changed && c.registers[1] & 1 != 0) || (c.sent && c.registers[1] & 2 != 0))
    }

    /// What asks for attention, most pressing first, as the three bits it puts in the vector.
    fn cause(&self) -> u8 {
        for (n, c) in self.channels.iter().enumerate() {
            let side = if n == A { 4 } else { 0 };
            if c.sent && c.registers[1] & 2 != 0 {
                return side;
            }
            if c.changed && c.registers[1] & 1 != 0 {
                return side | 1;
            }
        }
        3
    }

    /// Register 3 of channel A: which interrupts are waiting.
    fn waiting_all(&self) -> u8 {
        self.channels.iter().enumerate().fold(0, |all, (n, c)| {
            let bits = u8::from(c.changed && c.registers[1] & 1 != 0) | u8::from(c.sent && c.registers[1] & 2 != 0) << 1;
            all | bits << if n == A { 3 } else { 0 }
        })
    }

    pub fn read(&mut self, channel: usize, data: bool) -> u8 {
        if data {
            return 0;
        }
        let register = std::mem::take(&mut self.pointer);
        let c = &self.channels[channel];
        match register {
            // Ready to send, nothing come in; the carrier, and no handshake.
            0 | 4 => 0x44 | u8::from(c.held.unwrap_or(c.carrier)) << 3 | u8::from(c.hunting()) << 4,
            1 | 5 => 0x07,
            2 | 6 if channel == A => self.vector,
            2 | 6 => {
                let cause = self.cause();
                if self.control & 0x10 != 0 {
                    // The bits the other way round, in the vector's high half.
                    self.vector & 0x8F | (cause & 1) << 6 | (cause & 2) << 4 | (cause & 4) << 2
                } else {
                    self.vector & 0xF1 | cause << 1
                }
            }
            3 | 7 if channel == A => self.waiting_all(),
            12 => c.registers[12],
            13 => c.registers[13],
            15 => c.registers[15] & 0xFA,
            _ => 0,
        }
    }

    pub fn write(&mut self, channel: usize, data: bool, value: u8) {
        if data {
            self.channels[channel].sent = true;
            return;
        }
        let register = std::mem::take(&mut self.pointer);
        let c = &mut self.channels[channel];
        match register {
            0 => {
                self.pointer = value & 7;
                match value >> 3 & 7 {
                    1 => self.pointer |= 8,
                    2 => {
                        c.changed = false;
                        c.held = None;
                    }
                    5 => c.sent = false,
                    _ => {}
                }
            }
            2 => self.vector = value,
            9 => {
                self.control = value;
                for (n, bit) in [0x80, 0x40].into_iter().enumerate() {
                    if value & 0xC0 == 0xC0 || value & bit != 0 {
                        let carrier = self.channels[n].carrier;
                        self.channels[n] = Channel { carrier, ..Channel::default() };
                    }
                }
                if value & 0xC0 == 0xC0 {
                    self.control = value & 0x03;
                }
            }
            n => {
                c.registers[usize::from(n)] = value;
                if n == 15 && value & 0x08 == 0 {
                    c.changed = false;
                    c.held = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_carrier_line_interrupts_once_for_each_change_answered() {
        let mut scc = Scc::default();
        for (register, value) in [(15, 0x08), (1, 0x01), (9, 0x0A)] {
            scc.write(1, false, register & 7 | if register > 7 { 8 } else { 0 });
            scc.write(1, false, value);
        }
        assert!(!scc.interrupt());
        scc.set_carrier(1, true);
        assert!(scc.interrupt());
        scc.write(1, false, 2);
        assert_eq!(scc.read(1, false) & 0x0E, 2, "channel B's lines");
        assert_eq!(scc.read(1, false) & 0x08, 0x08);
        scc.write(1, false, 0x10);
        assert!(!scc.interrupt());
        // The other channel, which hasn't been told to.
        scc.set_carrier(0, true);
        assert!(!scc.interrupt());
    }

    #[test]
    fn a_line_with_nothing_on_it_is_free_for_appletalk() {
        let mut scc = Scc::default();
        assert_eq!(scc.read(1, false) & 0x10, 0);
        scc.write(1, false, 4);
        scc.write(1, false, 0x20);
        assert_eq!(scc.read(1, false) & 0x10, 0x10);
        assert_eq!(scc.read(0, false) & 0x10, 0, "the other channel");
    }
}

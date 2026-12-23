//! The Intel 8255A programmable peripheral interface as the IBM PC 5150 and XT 5160 wire it, at ports 60h to 63h.
//! Written for Limoniter from the 8255A data sheet and the two machines' Technical References; no emulator's code.
//!
//! The BIOS sets it to mode 0 with port A and C as inputs and B as an output (99h). Port A is the keyboard's shift
//! register, or on the 5150 the SW1 switches while port B's bit 7 is set. Port B: bit 0 gates PIT counter 2, bit 1
//! lets its output reach the speaker, bit 2 (5150) picks which half of the SW2 switches port C shows, bit 3 the
//! cassette motor (5150) or which half of SW1 port C shows (XT), bits 4 and 5 the parity and I/O check enables,
//! bit 6 low holds the keyboard's clock low (which resets it) and bit 7 clears the keyboard and its interrupt.
//! Port C: bits 0 to 3 the switches, bit 4 the cassette input (5150), bit 5 PIT counter 2's output, bits 6 and 7
//! the I/O channel and parity checks.

/// Which board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Board {
    /// The IBM PC 5150: SW1 on port A, SW2 (memory above the board's) on port C, a cassette port.
    Pc5150,
    /// The IBM XT 5160 and the compatibles that copy it: SW1 on port C, half at a time.
    Xt5160,
}

/// The display switches (SW1 5 and 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    /// None, or a card with its own BIOS (EGA, VGA).
    Own = 0,
    Cga40 = 1,
    Cga80 = 2,
    Mda = 3,
}

/// The board's switches, as the person sets them.
#[derive(Clone, Copy, Debug)]
pub struct Switches {
    /// 0 to 4.
    pub floppies: u8,
    pub fpu: bool,
    /// Memory on the system board, KB (16 to 64 on the 5150's first board, 64 to 256 on the later one and the XT).
    pub board_ram_kb: u32,
    /// All of the memory, KB (the 5150's SW2 counts what's on cards above the board's).
    pub total_ram_kb: u32,
    pub display: Display,
}

impl Default for Switches {
    fn default() -> Switches {
        Switches { floppies: 2, fpu: false, board_ram_kb: 256, total_ram_kb: 640, display: Display::Cga80 }
    }
}

impl Switches {
    /// SW1 as read: a bit set for a switch that's off.
    pub fn sw1(&self, board: Board) -> u8 {
        let banks = match board {
            Board::Pc5150 if self.board_ram_kb <= 64 => (self.board_ram_kb / 16).clamp(1, 4) - 1,
            _ => (self.board_ram_kb / 64).clamp(1, 4) - 1,
        } as u8;
        // On the XT switch 1 off is the normal start (on loops the power-on test); on the PC off means drives.
        let first = board == Board::Xt5160 || self.floppies > 0;
        u8::from(first) | u8::from(self.fpu) << 1 | banks << 2 | (self.display as u8) << 4 | (self.floppies.clamp(1, 4) - 1) << 6
    }

    /// SW2 on the 5150: memory above 64K in 32K steps (switches 1 to 5).
    pub fn sw2(&self) -> u8 {
        (self.total_ram_kb.saturating_sub(64) / 32).min(31) as u8
    }
}

#[derive(Clone, Debug)]
pub struct Ppi {
    pub board: Board,
    pub switches: Switches,
    pub control: u8,
    pub port_b: u8,
    /// The keyboard's shift register and whether it holds a byte (which raises IRQ 1).
    pub keyboard_byte: u8,
    pub keyboard_full: bool,
    /// The cassette's input (5150).
    pub cassette_in: bool,
    pub parity_error: bool,
    pub io_check: bool,
}

impl Ppi {
    pub fn new(board: Board, switches: Switches) -> Ppi {
        Ppi {
            board,
            switches,
            control: 0x99,
            port_b: 0,
            keyboard_byte: 0,
            keyboard_full: false,
            cassette_in: false,
            parity_error: false,
            io_check: false,
        }
    }

    /// A read of 60h to 63h; `out2` is PIT counter 2's output.
    pub fn read(&self, port: u16, out2: bool) -> u8 {
        match port & 3 {
            0 => {
                if self.board == Board::Pc5150 && self.port_b & 0x80 != 0 {
                    self.switches.sw1(self.board)
                } else {
                    self.keyboard_byte
                }
            }
            1 => self.port_b,
            2 => {
                let low = match self.board {
                    Board::Pc5150 => {
                        let sw2 = self.switches.sw2();
                        if self.port_b & 0x04 != 0 { sw2 & 0x0F } else { (sw2 >> 4) & 0x01 }
                    }
                    Board::Xt5160 => {
                        let sw1 = self.switches.sw1(self.board);
                        if self.port_b & 0x08 != 0 { sw1 >> 4 } else { sw1 & 0x0F }
                    }
                };
                let cassette = self.board == Board::Pc5150 && self.cassette_in;
                let parity = self.parity_error && self.port_b & 0x10 == 0;
                let io = self.io_check && self.port_b & 0x20 == 0;
                low | u8::from(cassette) << 4 | u8::from(out2) << 5 | u8::from(io) << 6 | u8::from(parity) << 7
            }
            // The control register can't be read on the 8255A.
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, port: u16, value: u8) {
        match port & 3 {
            1 => {
                self.port_b = value;
                if value & 0x80 != 0 {
                    self.keyboard_full = false;
                    self.keyboard_byte = 0;
                }
            }
            // A bit set/reset of port C (bit 7 clear) changes nothing: the PC's port C is all inputs.
            3 if value & 0x80 != 0 => self.control = value,
            _ => {}
        }
    }

    /// PIT counter 2's gate (port B bit 0).
    pub fn timer2_gate(&self) -> bool {
        self.port_b & 0x01 != 0
    }

    /// Whether the speaker sounds counter 2's output (port B bit 1).
    pub fn speaker_data(&self) -> bool {
        self.port_b & 0x02 != 0
    }

    /// The keyboard's clock line is held low (port B bit 6 clear).
    pub fn keyboard_clock_held(&self) -> bool {
        self.port_b & 0x40 == 0
    }

    /// The keyboard may send: the shift register is empty and not held clear.
    pub fn keyboard_ready(&self) -> bool {
        !self.keyboard_full && self.port_b & 0x80 == 0 && !self.keyboard_clock_held()
    }

    /// A byte has come in from the keyboard.
    pub fn receive(&mut self, byte: u8) {
        self.keyboard_byte = byte;
        self.keyboard_full = true;
    }

    /// IRQ 1.
    pub fn irq1(&self) -> bool {
        self.keyboard_full
    }

    /// The NMI from a parity or I/O channel check (gated by port A0h's mask on the board, the machine's to apply).
    pub fn nmi(&self) -> bool {
        (self.parity_error && self.port_b & 0x10 == 0) || (self.io_check && self.port_b & 0x20 == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xt_switches_in_two_halves() {
        let switches = Switches { floppies: 2, fpu: false, board_ram_kb: 256, total_ram_kb: 640, display: Display::Cga80 };
        let mut ppi = Ppi::new(Board::Xt5160, switches);
        assert_eq!(switches.sw1(Board::Xt5160), 0b0110_1101);
        ppi.write(0x61, 0x00);
        assert_eq!(ppi.read(0x62, false) & 0x0F, 0b1101);
        ppi.write(0x61, 0x08);
        assert_eq!(ppi.read(0x62, true) & 0x0F, 0b0110);
        assert_eq!(ppi.read(0x62, true) & 0x20, 0x20);
    }

    #[test]
    fn pc_switches_and_keyboard() {
        let switches = Switches { floppies: 1, fpu: true, board_ram_kb: 64, total_ram_kb: 256, display: Display::Mda };
        let mut ppi = Ppi::new(Board::Pc5150, switches);
        ppi.write(0x61, 0xCC);
        assert_eq!(ppi.read(0x60, false), 0b0011_1111);
        assert_eq!(ppi.read(0x62, false) & 0x0F, 6, "(256 - 64) / 32");
        ppi.write(0x61, 0x48);
        assert!(ppi.keyboard_ready());
        ppi.receive(0x1E);
        assert!(ppi.irq1());
        assert!(!ppi.keyboard_ready());
        assert_eq!(ppi.read(0x60, false), 0x1E);
        // The BIOS acknowledges with a pulse of bit 7.
        ppi.write(0x61, 0xC8);
        assert!(!ppi.irq1());
        ppi.write(0x61, 0x48);
        assert!(ppi.keyboard_ready());
        ppi.write(0x61, 0x08);
        assert!(ppi.keyboard_clock_held());
    }

    #[test]
    fn speaker_bits_and_checks() {
        let mut ppi = Ppi::new(Board::Xt5160, Switches::default());
        ppi.write(0x61, 0x03);
        assert!(ppi.timer2_gate() && ppi.speaker_data());
        ppi.parity_error = true;
        assert!(ppi.nmi());
        ppi.write(0x61, 0x10);
        assert!(!ppi.nmi());
        assert_eq!(ppi.read(0x62, false) & 0x80, 0);
    }
}

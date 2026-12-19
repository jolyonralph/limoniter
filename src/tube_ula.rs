//! The Tube: Acorn's ULA that joins a BBC Micro (the host) to a second processor (the parasite). It's four pairs
//! of one-way registers, each pair a status register and a data register, with a first-in first-out queue for each
//! direction: register 1 holds 24 bytes from the parasite to the host and one the other way, registers 2 and 4 a
//! byte each way, and register 3 two bytes each way (or one, as the V flag chooses). The host reaches them at
//! &FEE0 to &FEE7, the status register of register N at &FEE0 + 2(N-1) and its data register next after, and the
//! parasite at its own &FEF8 to &FEFF in the same order.
//!
//! The status registers' bit 7 says the reader has data waiting and bit 6 that the writer has room. The host's
//! register 1 status has the control flags in its low six bits, which the host sets and clears by writing there
//! (bit 7 saying which): Q lets register 4's data interrupt the host (HIRQ), I and J let registers 1 and 4's
//! data interrupt the parasite (PIRQ), M lets register 3 interrupt the parasite as a non-maskable interrupt
//! (PNMI), V makes register 3 take two bytes at a time, and P holds the parasite in reset. Bit 6 of that write
//! (T) clears every queue and status.
//!
//! This is from Acorn's Support Group Application Note 004 (the register map, the status bits and the flags, and its
//! words on interrupts, reset and register 3's two modes). Register 3's interrupt to the parasite is wanted when there's
//! data for it or when its queue to the host is empty; so that this isn't so from the start, a reset leaves one byte
//! that means nothing in that queue. In two-byte mode what the status says, and the interrupt, stay as they are until
//! both bytes have gone through. Where the note is silent, B-em was read to see what the chip does (not copied): a
//! read of an empty queue returns the last byte written, and the parasite's ROM goes out of the way when the parasite
//! reads register 1's status.

use std::collections::VecDeque;

/// Bytes register 1 holds on its way to the host.
pub const R1_DEPTH: usize = 24;

/// Control flags, as they are in the host's register 1 status.
pub const Q: u8 = 0x01;
pub const I: u8 = 0x02;
pub const J: u8 = 0x04;
pub const M: u8 = 0x08;
pub const V: u8 = 0x10;
pub const P: u8 = 0x20;
/// Written with the flags but not kept: clears the queues.
pub const T: u8 = 0x40;
/// Written with the flags: set the ones named if it's set, clear them if not.
pub const S: u8 = 0x80;

/// One direction of one register: a queue, and the last byte that went in (what's read from an empty one).
#[derive(Clone, Debug, Default)]
struct Fifo {
    bytes: VecDeque<u8>,
    latch: u8,
}

impl Fifo {
    fn put(&mut self, value: u8, depth: usize) {
        self.latch = value;
        if self.bytes.len() < depth {
            self.bytes.push_back(value);
        }
    }

    fn take(&mut self) -> u8 {
        self.bytes.pop_front().unwrap_or(self.latch)
    }
}

/// Which way a register's data goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    ToParasite,
    ToHost,
}

#[derive(Clone, Debug, Default)]
pub struct TubeUla {
    flags: u8,
    /// Index 0..4 are registers 1 to 4: to the host, and to the parasite.
    to_host: [Fifo; 4],
    to_parasite: [Fifo; 4],
    /// Register 3's queues to the host and to the parasite: whether one has been filled (a byte, or two in two-byte
    /// mode) and not yet emptied.
    filled_to_host: bool,
    filled_to_parasite: bool,
    /// The PNMI line as it was after the last thing done to the Tube, and whether it has risen since the parasite
    /// last looked. Kept here so that a fall and a rise between two of its instructions isn't missed.
    nmi_line: bool,
    nmi_rose: bool,
    /// Whether the parasite has read register 1's status since it was reset: its ROM is out of the way then.
    pub rom_out: bool,
}

impl TubeUla {
    pub fn new() -> TubeUla {
        let mut ula = TubeUla::default();
        ula.clear_queues();
        ula
    }

    /// The control flags (the host's register 1 status, bits 0 to 5).
    pub fn flags(&self) -> u8 {
        self.flags & 0x3F
    }

    /// Whether the parasite is held in reset.
    pub fn parasite_reset(&self) -> bool {
        self.flags & P != 0
    }

    /// How many bytes a register holds one way.
    fn depth(register: usize, way: Way) -> usize {
        match (register, way) {
            (0, Way::ToHost) => R1_DEPTH,
            (2, _) => 2,
            _ => 1,
        }
    }

    fn fifo(&self, register: usize, way: Way) -> &Fifo {
        match way {
            Way::ToHost => &self.to_host[register],
            Way::ToParasite => &self.to_parasite[register],
        }
    }

    /// Whether a register has data to be read, going one way.
    fn has_data(&self, register: usize, way: Way) -> bool {
        if register == 2 && self.flags & V != 0 {
            return if way == Way::ToHost { self.filled_to_host } else { self.filled_to_parasite };
        }
        !self.fifo(register, way).bytes.is_empty()
    }

    /// Whether a register can be written, going one way. Register 3 looks like a latch of one byte, or of two.
    fn has_room(&self, register: usize, way: Way) -> bool {
        if register == 2 { !self.has_data(2, way) } else { self.fifo(register, way).bytes.len() < Self::depth(register, way) }
    }

    fn put(&mut self, register: usize, way: Way, value: u8) {
        let needed = if self.flags & V != 0 { 2 } else { 1 };
        let (fifo, filled) = match way {
            Way::ToHost => (&mut self.to_host[register], &mut self.filled_to_host),
            Way::ToParasite => (&mut self.to_parasite[register], &mut self.filled_to_parasite),
        };
        fifo.put(value, Self::depth(register, way));
        if register == 2 && fifo.bytes.len() >= needed {
            *filled = true;
        }
        self.watch_nmi();
    }

    fn take(&mut self, register: usize, way: Way) -> u8 {
        let (fifo, filled) = match way {
            Way::ToHost => (&mut self.to_host[register], &mut self.filled_to_host),
            Way::ToParasite => (&mut self.to_parasite[register], &mut self.filled_to_parasite),
        };
        let value = fifo.take();
        if register == 2 && fifo.bytes.is_empty() {
            *filled = false;
        }
        self.watch_nmi();
        value
    }

    /// Notes the PNMI line rising.
    fn watch_nmi(&mut self) {
        let line = self.pnmi();
        self.nmi_rose |= line && !self.nmi_line;
        self.nmi_line = line;
    }

    /// Whether the PNMI line has risen since this was last asked: the parasite's NMI.
    pub fn take_nmi(&mut self) -> bool {
        std::mem::take(&mut self.nmi_rose)
    }

    fn status_of(&self, register: usize, reading: Way) -> u8 {
        // The reader's side is bit 7, the writer's bit 6.
        let (read, written) = match reading {
            Way::ToHost => (Way::ToHost, Way::ToParasite),
            Way::ToParasite => (Way::ToParasite, Way::ToHost),
        };
        let (data, room) = (self.has_data(register, read), self.has_room(register, written));
        (u8::from(data) << 7) | (u8::from(room) << 6)
    }

    // ---- the host's side ----

    /// A read at the host's &FEE0 + `address` (the low three bits count).
    pub fn host_read(&mut self, address: u16) -> u8 {
        let register = usize::from((address >> 1) & 3);
        if address & 1 == 0 {
            let flags = if register == 0 { self.flags() } else { 0x3F };
            return self.status_of(register, Way::ToHost) | flags;
        }
        self.take(register, Way::ToHost)
    }

    /// A write at the host's &FEE0 + `address`.
    pub fn host_write(&mut self, address: u16, value: u8) {
        let register = usize::from((address >> 1) & 3);
        if address & 1 == 0 {
            if register == 0 {
                self.write_flags(value);
            }
            return;
        }
        self.put(register, Way::ToParasite, value);
    }

    fn write_flags(&mut self, value: u8) {
        let named = value & 0x3F;
        let before = self.flags;
        if value & S != 0 {
            self.flags |= named;
        } else {
            self.flags &= !named;
        }
        if value & T != 0 && value & S != 0 {
            self.clear_queues();
        }
        // Taking the parasite out of reset is the host's doing too.
        if before & P != 0 && self.flags & P == 0 {
            self.rom_out = false;
        }
        self.watch_nmi();
    }

    fn clear_queues(&mut self) {
        for fifo in self.to_host.iter_mut().chain(self.to_parasite.iter_mut()) {
            fifo.bytes.clear();
        }
        // The byte that means nothing, which keeps PNMI from being wanted at once.
        self.to_host[2].bytes.push_back(0);
        (self.filled_to_host, self.filled_to_parasite) = (true, false);
        self.watch_nmi();
    }

    /// Everything as after a power-on or the host's BREAK: the flags and queues cleared, and the parasite's ROM
    /// back in its place.
    pub fn reset(&mut self) {
        self.flags = 0;
        self.clear_queues();
        self.nmi_rose = false;
        self.rom_out = false;
    }

    // ---- the parasite's side ----

    /// A read at the parasite's &FEF8 + `address`. Reading register 1's status takes the ROM out of the way.
    pub fn parasite_read(&mut self, address: u16) -> u8 {
        let register = usize::from((address >> 1) & 3);
        if address & 1 == 0 {
            if register == 0 {
                self.rom_out = true;
                return self.status_of(0, Way::ToParasite) | self.flags();
            }
            let status = self.status_of(register, Way::ToParasite) | 0x3F;
            // Register 3's bit 7 is N here, "action required": what the interrupt would be if M allowed it.
            return if register == 2 { (status & 0x7F) | (u8::from(self.action_required()) << 7) } else { status };
        }
        self.take(register, Way::ToParasite)
    }

    pub fn parasite_write(&mut self, address: u16, value: u8) {
        let register = usize::from((address >> 1) & 3);
        if address & 1 == 0 {
            return;
        }
        self.put(register, Way::ToHost, value);
    }

    // ---- the interrupts ----

    /// The host's interrupt: register 4's data for it, if Q lets it.
    pub fn hirq(&self) -> bool {
        self.flags & Q != 0 && !self.to_host[3].bytes.is_empty()
    }

    /// The parasite's interrupt: register 1's data for it if I lets it, or register 4's if J does.
    pub fn pirq(&self) -> bool {
        (self.flags & I != 0 && !self.to_parasite[0].bytes.is_empty()) || (self.flags & J != 0 && !self.to_parasite[3].bytes.is_empty())
    }

    /// Whether register 3 wants the parasite: data for it, or nothing left on its way to the host.
    fn action_required(&self) -> bool {
        self.has_data(2, Way::ToParasite) || self.has_room(2, Way::ToHost)
    }

    /// The parasite's non-maskable interrupt line.
    pub fn pnmi(&self) -> bool {
        self.flags & M != 0 && self.action_required()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R1_STATUS: u16 = 0;
    const R1_DATA: u16 = 1;
    const R2_STATUS: u16 = 2;
    const R2_DATA: u16 = 3;
    const R3_STATUS: u16 = 4;
    const R3_DATA: u16 = 5;
    const R4_STATUS: u16 = 6;
    const R4_DATA: u16 = 7;

    #[test]
    fn at_the_start_every_queue_is_empty_with_room() {
        let mut ula = TubeUla::new();
        for status in [R1_STATUS, R2_STATUS, R4_STATUS] {
            assert_eq!(ula.host_read(status) & 0xC0, 0x40, "host {status}");
            assert_eq!(ula.parasite_read(status) & 0xC0, 0x40, "parasite {status}");
        }
        // All but register 3 to the host, which has its byte that means nothing.
        assert_eq!((ula.host_read(R3_STATUS) & 0xC0, ula.parasite_read(R3_STATUS) & 0xC0), (0xC0, 0));
        assert!(!ula.hirq() && !ula.pirq() && !ula.pnmi());
    }

    #[test]
    fn the_parasite_can_send_the_host_twenty_four_bytes_through_register_one() {
        let mut ula = TubeUla::new();
        for i in 0..24u8 {
            assert_eq!(ula.parasite_read(R1_STATUS) & 0x40, 0x40, "room for byte {i}");
            ula.parasite_write(R1_DATA, i);
        }
        // Full: no room, the host sees data.
        assert_eq!(ula.parasite_read(R1_STATUS) & 0xC0, 0x00);
        assert_eq!(ula.host_read(R1_STATUS) & 0xC0, 0xC0);
        // A twenty-fifth byte is lost.
        ula.parasite_write(R1_DATA, 99);
        for i in 0..24u8 {
            assert_eq!(ula.host_read(R1_DATA), i);
        }
        assert_eq!(ula.host_read(R1_STATUS) & 0xC0, 0x40);
        assert_eq!(ula.parasite_read(R1_STATUS) & 0xC0, 0x40);
    }

    #[test]
    fn the_host_sends_register_one_a_byte_at_a_time() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_DATA, 0x11);
        assert_eq!(ula.host_read(R1_STATUS) & 0x40, 0, "full for the host");
        assert_eq!(ula.parasite_read(R1_STATUS) & 0x80, 0x80);
        ula.host_write(R1_DATA, 0x22);
        assert_eq!(ula.parasite_read(R1_DATA), 0x11);
        assert_eq!(ula.host_read(R1_STATUS) & 0x40, 0x40);
        assert_eq!(ula.parasite_read(R1_STATUS) & 0x80, 0);
    }

    #[test]
    fn registers_two_and_four_hold_a_byte_each_way() {
        for (status, data) in [(R2_STATUS, R2_DATA), (R4_STATUS, R4_DATA)] {
            let mut ula = TubeUla::new();
            ula.host_write(data, 5);
            ula.parasite_write(data, 6);
            assert_eq!(ula.host_read(status) & 0xC0, 0x80, "to the host, and it can't take more");
            assert_eq!(ula.parasite_read(status) & 0xC0, 0x80);
            // A second byte is lost while the first waits.
            ula.host_write(data, 7);
            assert_eq!(ula.parasite_read(data), 5);
            assert_eq!(ula.host_read(data), 6);
            assert_eq!(ula.host_read(status) & 0xC0, 0x40);
        }
    }

    #[test]
    fn an_empty_queue_reads_the_last_byte_that_went_in() {
        let mut ula = TubeUla::new();
        ula.host_read(R3_DATA);
        ula.parasite_write(R3_DATA, 0x42);
        assert_eq!(ula.host_read(R3_DATA), 0x42);
        assert_eq!(ula.host_read(R3_DATA), 0x42);
        assert_eq!(ula.parasite_read(R2_DATA), 0);
    }

    #[test]
    fn register_three_takes_one_byte_in_one_byte_mode() {
        let mut ula = TubeUla::new();
        ula.host_write(R3_DATA, 1);
        assert_eq!(ula.parasite_read(R3_STATUS) & 0x80, 0x80, "data after one byte");
        assert_eq!(ula.host_read(R3_STATUS) & 0x40, 0, "and no room");
        assert_eq!(ula.parasite_read(R3_DATA), 1);
        assert_eq!(ula.parasite_read(R3_STATUS) & 0x80, 0);
    }

    #[test]
    fn register_three_takes_two_bytes_in_two_byte_mode_and_says_so_when_there_are_both() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_STATUS, S | V);
        assert_eq!(ula.host_read(R1_STATUS) & 0x3F, V);
        ula.host_write(R3_DATA, 1);
        assert_eq!(ula.parasite_read(R3_STATUS) & 0x80, 0, "not yet");
        assert_eq!(ula.host_read(R3_STATUS) & 0x40, 0x40, "room for the second");
        ula.host_write(R3_DATA, 2);
        assert_eq!(ula.parasite_read(R3_STATUS) & 0x80, 0x80);
        assert_eq!(ula.host_read(R3_STATUS) & 0x40, 0, "full");
        ula.host_write(R3_DATA, 3);
        assert_eq!((ula.parasite_read(R3_DATA), ula.parasite_read(R3_DATA)), (1, 2));
        assert_eq!(ula.host_read(R3_STATUS) & 0x40, 0x40);
        // The other way too, once the byte that means nothing is out of the way.
        ula.host_read(R3_DATA);
        ula.parasite_write(R3_DATA, 7);
        assert_eq!(ula.host_read(R3_STATUS) & 0x80, 0);
        ula.parasite_write(R3_DATA, 8);
        assert_eq!(ula.host_read(R3_STATUS) & 0x80, 0x80);
        assert_eq!(ula.host_read(R3_DATA), 7);
        assert_eq!((ula.host_read(R3_STATUS) & 0x80, ula.parasite_read(R3_STATUS) & 0x40), (0x80, 0), "until both have gone");
        assert_eq!(ula.host_read(R3_DATA), 8);
        assert_eq!((ula.host_read(R3_STATUS) & 0x80, ula.parasite_read(R3_STATUS) & 0xC0), (0, 0xC0), "room, so action is required");
    }

    #[test]
    fn the_flags_are_set_and_cleared_by_the_top_bit() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_STATUS, S | Q | M);
        assert_eq!(ula.flags(), Q | M);
        ula.host_write(R1_STATUS, S | I);
        assert_eq!(ula.flags(), Q | M | I);
        ula.host_write(R1_STATUS, M | Q);
        assert_eq!(ula.flags(), I);
        // The host reads them back in the status, beside register 1's own bits.
        assert_eq!(ula.host_read(R1_STATUS), 0x40 | I);
        // The other registers' status registers read the rest as ones, and ignore writes.
        ula.host_write(R2_STATUS, S | 0x3F);
        assert_eq!(ula.flags(), I);
        assert_eq!(ula.host_read(R2_STATUS), 0x40 | 0x3F);
    }

    #[test]
    fn the_parasite_sees_the_flags_in_register_ones_status_and_the_rom_goes() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_STATUS, S | J | V);
        assert!(!ula.rom_out);
        // Other registers' status reads leave the ROM be.
        let _ = ula.parasite_read(R2_STATUS);
        assert!(!ula.rom_out);
        assert_eq!(ula.parasite_read(R1_STATUS), 0x40 | J | V);
        assert!(ula.rom_out);
        ula.reset();
        assert!(!ula.rom_out);
    }

    #[test]
    fn host_irq_is_register_fours_data_when_q_allows() {
        let mut ula = TubeUla::new();
        ula.parasite_write(R4_DATA, 9);
        assert!(!ula.hirq(), "Q is clear");
        ula.host_write(R1_STATUS, S | Q);
        assert!(ula.hirq());
        assert_eq!(ula.host_read(R4_DATA), 9);
        assert!(!ula.hirq());
        // Register 1's and 2's data don't interrupt the host.
        ula.parasite_write(R1_DATA, 1);
        ula.parasite_write(R2_DATA, 1);
        assert!(!ula.hirq());
    }

    #[test]
    fn parasite_irq_is_register_ones_data_with_i_and_register_fours_with_j() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_DATA, 1);
        ula.host_write(R4_DATA, 2);
        assert!(!ula.pirq());
        ula.host_write(R1_STATUS, S | I);
        assert!(ula.pirq());
        ula.parasite_read(R1_DATA);
        assert!(!ula.pirq(), "register 4's still waits, J is clear");
        ula.host_write(R1_STATUS, S | J);
        assert!(ula.pirq());
        ula.parasite_read(R4_DATA);
        assert!(!ula.pirq());
        // Registers 2 and 3 don't make this one.
        ula.host_write(R2_DATA, 1);
        ula.host_write(R3_DATA, 1);
        assert!(!ula.pirq());
    }

    #[test]
    fn the_parasites_nmi_is_register_threes_data_when_m_allows() {
        let mut ula = TubeUla::new();
        ula.host_write(R3_DATA, 1);
        assert!(!ula.pnmi(), "M is clear");
        ula.host_write(R1_STATUS, S | M);
        assert!(ula.pnmi());
        ula.parasite_read(R3_DATA);
        assert!(!ula.pnmi());
        // In two-byte mode, once both bytes are there.
        ula.host_write(R1_STATUS, S | V);
        ula.host_write(R3_DATA, 1);
        assert!(!ula.pnmi());
        ula.host_write(R3_DATA, 2);
        assert!(ula.pnmi());
        ula.parasite_read(R3_DATA);
        assert!(ula.pnmi(), "until both have gone");
        ula.parasite_read(R3_DATA);
        assert!(!ula.pnmi());
    }

    #[test]
    fn a_transfer_to_the_host_interrupts_when_the_host_has_taken_a_byte() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_STATUS, S | M);
        assert!(!ula.pnmi() && !ula.take_nmi(), "the byte a reset leaves");
        ula.host_read(R3_DATA);
        assert!(ula.pnmi() && ula.take_nmi() && !ula.take_nmi(), "taking it asks for the first, once");
        ula.parasite_write(R3_DATA, 1);
        assert!(!ula.pnmi());
        assert_eq!(ula.host_read(R3_DATA), 1);
        assert!(ula.take_nmi(), "the line fell and rose while the parasite wasn't looking");
        ula.parasite_write(R3_DATA, 2);
        assert!(!ula.pnmi());
    }

    #[test]
    fn t_clears_the_queues_and_p_holds_the_parasite() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_DATA, 1);
        ula.parasite_write(R1_DATA, 2);
        ula.parasite_write(R4_DATA, 3);
        ula.host_write(R1_STATUS, S | Q | P);
        assert!(ula.parasite_reset());
        assert_eq!(ula.flags(), Q | P);
        ula.host_write(R1_STATUS, S | T);
        assert_eq!(ula.host_read(R1_STATUS) & 0xC0, 0x40);
        assert_eq!(ula.parasite_read(R1_STATUS) & 0xC0, 0x40);
        assert!(!ula.hirq());
        // T doesn't stay set, and the flags are kept.
        assert_eq!(ula.flags(), Q | P);
        ula.host_write(R1_STATUS, P);
        assert!(!ula.parasite_reset());
    }

    #[test]
    fn a_reset_clears_the_flags_and_the_queues() {
        let mut ula = TubeUla::new();
        ula.host_write(R1_STATUS, S | Q | I | V);
        ula.host_write(R3_DATA, 4);
        ula.parasite_write(R4_DATA, 5);
        ula.reset();
        assert_eq!(ula.flags(), 0);
        assert_eq!(ula.host_read(R3_STATUS) & 0xC0, 0xC0);
        assert_eq!(ula.parasite_read(R3_STATUS) & 0xC0, 0);
        assert!(!ula.hirq() && !ula.take_nmi());
    }
}

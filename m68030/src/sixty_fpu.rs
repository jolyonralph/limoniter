//! The 68060's own FPU, where it isn't the 68882 or the 68040's.
//!
//! It does what the 68040's does, and FINT and FINTRZ. What it leaves to a program is told of more simply. An instruction
//! it hasn't got is exception 11, one whose number or address it hasn't got is 60, and a kind of number it doesn't take,
//! or a packed decimal, is 55. Motorola's package does all of those, from inside a 68060.library. FSAVE always has twelve
//! bytes: the number the instruction was given and which exception there is. The package works everything out again from
//! that and the registers, which stay as they were until it does.
//!
//! An answer too large or too small for its place is an exception whether it's been asked for or not. One from an
//! instruction that puts its answer in a register comes when the next of the FPU's instructions begins, and one from an
//! FMOVE to memory at once, with nothing written.
//!
//! From the MC68060 User's Manual, with what Motorola's package expects to find.

use super::execute::place;
use super::float::*;
use super::fpu::*;
use super::*;

/// What FSAVE has to say when there's an exception.
#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Kept {
    number: Extended,
    vector: u8,
}

/// The status word in a frame: the FPU hasn't been used, it has, or it has an exception, in the lowest three bits.
const IDLE: u32 = 0x6000;
const EXCEPTIONAL: u32 = 0xE000;

/// The vectors: the first of the FPU's, a kind of number it doesn't take, and an address it doesn't work out.
const FIRST: u8 = 48;
const DATA_TYPE: u8 = 55;
const ADDRESS: u8 = 60;

/// What an instruction does, as the 68882 has it, and the precision it asks for; or nothing if this chip hasn't got it.
fn its_own(what: u16) -> Option<(u8, Option<Precision>)> {
    let plain = match what {
        0x00 | 0x01 | 0x03 | 0x04 | 0x18 | 0x1A | 0x20 | 0x22 | 0x23 | 0x24 | 0x27 | 0x28 | 0x38 | 0x3A => return Some((what as u8, None)),
        0x41 | 0x45 => 0x04,
        0x40 | 0x44 | 0x58 | 0x5A | 0x5C | 0x5E | 0x60 | 0x62 | 0x63 | 0x64 | 0x66..=0x68 | 0x6C => what as u8 & 0x3B,
        _ => return None,
    };
    Some((plain, Some(if what & 4 != 0 { DOUBLE } else { SINGLE })))
}

/// Those that only the 68882 has.
fn left_out(what: u16) -> bool {
    matches!(what, 0x02 | 0x06 | 0x08..=0x0A | 0x0C..=0x12 | 0x14..=0x16 | 0x19 | 0x1C..=0x1F | 0x21 | 0x25 | 0x26 | 0x30..=0x37)
}

fn with_two(what: u8) -> bool {
    matches!(what, 0x20..=0x28 | 0x38)
}

/// Neither a number, an infinity or a NAN in its usual form nor zero.
fn is_odd(number: Extended) -> bool {
    number.head & 0x7FFF != 0x7FFF && number.bits != 0 && number.bits >> 63 == 0
}

/// How long each takes, the next of the FPU's having to wait for all of it.
fn clocks(what: u8) -> u32 {
    match what {
        0x20 | 0x24 => 37,
        0x04 => 68,
        0x01 | 0x03 | 0x22 | 0x23 | 0x27 | 0x28 => 3,
        _ => 1,
    }
}

/// The bytes an operand has.
fn length(format: u16) -> u32 {
    match format {
        LONG_WORD | SINGLE_REAL => 4,
        WORD => 2,
        BYTE => 1,
        DOUBLE_REAL => 8,
        _ => 12,
    }
}

/// A single or a double from memory as the chip has it inside, with an exponent that isn't its own if it's zero, not
/// normalized, an infinity or a NAN. The package knows to look for these.
fn as_it_came(format: u16, words: [u32; 3]) -> Option<Extended> {
    let (exponent, most, lowest, highest, fraction) = match format {
        SINGLE_REAL => (words[0] >> 23 & 0xFF, 0xFF, 0x3F80, 0x407F, u64::from(words[0] & 0x7F_FFFF) << 40),
        DOUBLE_REAL => {
            (words[0] >> 20 & 0x7FF, 0x7FF, 0x3C00, 0x43FF, (u64::from(words[0] & 0xF_FFFF) << 32 | u64::from(words[1])) << 11)
        }
        _ => return None,
    };
    let special = match exponent {
        0 => lowest,
        e if e == most => highest,
        _ => return None,
    };
    Some(Extended { head: (words[0] >> 16) as u16 & 0x8000 | special, bits: fraction | 1 << 63 })
}

impl Fpu {
    /// Which exception comes of these, with too large and too small always being one.
    fn comes_of(&self, exceptions: u32) -> Option<u8> {
        let wanted = exceptions & (self.control | OVFL | UNFL);
        [(SNAN, 54), (OPERR, 52), (OVFL, 53), (UNFL, 51), (DZ, 50), (INEX2 | INEX1, 49)].into_iter().find(|(bit, _)| wanted & bit != 0).map(|(_, vector)| vector)
    }
}

impl Cpu {
    /// Whichever of the FPU's instructions it is.
    pub(super) fn sixty_float<B: Bus>(&mut self, bus: &mut B) -> Done {
        let kind = self.opcode >> 6 & 7;
        let begins = self.state.pc;
        let mut command = 0;
        if kind == 0 {
            command = self.fetch(bus)?;
            let (mode, _) = place(self.opcode);
            let too_long = match command >> 13 {
                2 => mode == 11 && matches!(command >> 10 & 7, EXTENDED_REAL | PACKED),
                4 => mode == 11 && (command >> 10 & 7).count_ones() > 1,
                6 | 7 => command & 0x800 != 0,
                _ => false,
            };
            if too_long {
                return self.refuse(bus, ADDRESS);
            }
        }
        if self.state.fpu.is_none() || self.state.sixty.pcr & sixty::NO_FLOAT != 0 {
            self.state.pc = begins;
            // Kickstart 2.04 takes a 68040 always to have one, and saves it with every task: a card has it be an empty frame.
            let (mode, _) = place(self.opcode);
            if matches!((kind, mode), (4, 4) | (5, 3)) && self.supervisor() && self.card_does_it(bus) {
                let (at, space) = (self.several::<B>(bus, 4)?, self.data());
                return if kind == 4 { self.write::<B, 4>(bus, at, 0, space) } else { self.read::<B, 4>(bus, at, space).map(|_| ()) };
            }
            return self.no_float(bus);
        }
        // Its own first clock's been counted already.
        self.state.clock = self.state.clock.max(self.state.sixty.float_free + 1);
        if !matches!(kind, 4 | 5)
            && let Some(kept) = self.fpu().kept
        {
            return self.refuse(bus, kept.vector);
        }
        match kind {
            0 => match command >> 13 {
                0 | 2 => self.sixty_float_work(bus, command),
                3 => self.sixty_float_store(bus, command),
                4 => self.load_controls(bus, command),
                5 => self.store_controls(bus, command),
                6 | 7 => self.move_floats(bus, command),
                _ => self.refuse(bus, 11),
            },
            1 => self.no_condition(bus),
            2 | 3 => self.float_branch(bus),
            4 => self.save_float(bus),
            5 => self.restore_float(bus),
            _ => self.refuse(bus, 11),
        }
    }

    /// Where an operand is, for a frame, with the program counter after it and every register as it was. For -(An) and
    /// twelve bytes it's eight too many, as the chip has it.
    fn operand_place<B: Bus>(&mut self, bus: &mut B, bytes: u32) -> Done<u32> {
        let (mode, register) = place(self.opcode);
        let bytes = if bytes == 1 && register == 7 { 2 } else { bytes };
        let address = match mode {
            0 | 1 => 0,
            11 => {
                let here = self.state.pc;
                self.state.pc = here.wrapping_add(bytes.next_multiple_of(2));
                here
            }
            4 if bytes == 12 => self.a(register).wrapping_sub(4),
            _ => self.several::<B>(bus, bytes)?,
        };
        let next = self.state.pc;
        self.undo();
        self.state.pc = next;
        Ok(address)
    }

    /// An exception for a program to do the instruction, or finish it, with where its operand is.
    fn left_to_program<B: Bus>(&mut self, bus: &mut B, vector: u8, address: u32) -> Done {
        let start = self.start;
        let fpu = self.fpu();
        fpu.used = true;
        fpu.address = start;
        self.exception(bus, vector, self.state.pc, Frame::WithAddress(address))
    }

    /// FScc, FDBcc and FTRAPcc, which it hasn't got.
    fn no_condition<B: Bus>(&mut self, bus: &mut B) -> Done {
        let which = self.fetch(bus)?;
        let (mode, _) = place(self.opcode);
        if mode > 11 || which & 0x20 != 0 {
            return self.refuse(bus, 11);
        }
        let address = match mode {
            1 | 9 => {
                self.fetch(bus)?;
                0
            }
            10 => {
                self.fetch_long(bus)?;
                0
            }
            11 => 0,
            _ => self.operand_place(bus, 1)?,
        };
        self.left_to_program(bus, 11, address)
    }

    fn sixty_float_work<B: Bus>(&mut self, bus: &mut B, command: u16) -> Done {
        let (from, to, what) = (command >> 10 & 7, usize::from(command >> 7 & 7), command & 0x7F);
        let (mode, _) = place(self.opcode);
        let in_memory = command & 0x4000 != 0;
        let constant = in_memory && from == PACKED_BY_REGISTER;
        if (!in_memory || constant) && self.opcode & 0x3F != 0 {
            return self.refuse(bus, 11);
        }
        if constant {
            return self.left_to_program(bus, 11, 0);
        }
        let bytes = length(from);
        if in_memory && (mode == 1 || mode == 0 && bytes > 4) {
            return self.refuse(bus, 11);
        }
        let Some((what, precision)) = its_own(what) else {
            if !left_out(what) {
                return self.refuse(bus, 11);
            }
            let address = if in_memory { self.operand_place(bus, bytes)? } else { 0 };
            return self.left_to_program(bus, 11, address);
        };
        if in_memory && from == PACKED {
            let address = self.operand_place(bus, bytes)?;
            self.fpu().kept = Some(Kept { number: Extended::zero(false), vector: DATA_TYPE });
            return self.left_to_program(bus, DATA_TYPE, address);
        }
        let rounding = self.fpu().mode();
        let (mut exceptions, mut came, mut more) = (0, None, 0);
        let source = if in_memory {
            let Some(words) = self.float_operand(bus, from)? else {
                return self.refuse(bus, 11);
            };
            came = as_it_came(from, words);
            more = match from {
                LONG_WORD | WORD | BYTE => 3,
                EXTENDED_REAL => 2,
                _ => 0,
            };
            if more != 0 || mode == 0 {
                self.state.sixty.open = false;
            }
            match from {
                LONG_WORD => Wide::from_i32(words[0] as i32).round(EXTENDED, rounding, &mut exceptions),
                WORD => Wide::from_i32(i32::from(words[0] as i16)).round(EXTENDED, rounding, &mut exceptions),
                BYTE => Wide::from_i32(i32::from(words[0] as i8)).round(EXTENDED, rounding, &mut exceptions),
                SINGLE_REAL => Extended::from_single(words[0]),
                DOUBLE_REAL => Extended::from_double(u64::from(words[0]) << 32 | u64::from(words[1])),
                _ => Extended { head: (words[0] >> 16) as u16, bits: u64::from(words[1]) << 32 | u64::from(words[2]) },
            }
        } else {
            self.fpu().r[usize::from(from)]
        };
        let number = came.unwrap_or(source);
        let small = came.is_some_and(|came| came.head & 0x7FFF < 0x4000 && came.bits << 1 != 0);
        let start = self.start;
        let fpu = self.fpu();
        fpu.used = true;
        fpu.address = start;
        let target = fpu.r[to];
        if small || is_odd(source) || with_two(what) && is_odd(target) {
            fpu.kept = Some(Kept { number, vector: DATA_TYPE });
            // As the next instruction's own, with nothing in between.
            return self.exception(bus, DATA_TYPE, self.state.pc, Frame::Short);
        }
        let done = fpu.work_out(what, target, source, precision.unwrap_or(fpu.precision()), exceptions);
        fpu.status = fpu.status & !0x0F00_0000 | done.conditions;
        fpu.raise(done.exceptions);
        fpu.pending = 0;
        match (fpu.comes_of(done.exceptions), done.answer) {
            (Some(vector), _) => fpu.kept = Some(Kept { number, vector }),
            (None, Some(answer)) => fpu.r[to] = answer,
            _ => {}
        }
        self.wait(more);
        self.state.sixty.float_free = self.state.clock + u64::from(clocks(what) - 1);
        Ok(())
    }

    fn sixty_float_store<B: Bus>(&mut self, bus: &mut B, command: u16) -> Done {
        let (format, from) = (command >> 10 & 7, usize::from(command >> 7 & 7));
        let (mode, register) = place(self.opcode);
        let bytes = length(format);
        if mode == 1 || mode >= 9 || mode == 0 && bytes > 4 {
            return self.refuse(bus, 11);
        }
        let fpu = *self.fpu();
        let (number, rounding) = (fpu.r[from], fpu.mode());
        if matches!(format, PACKED | PACKED_BY_REGISTER) {
            let address = self.operand_place(bus, bytes)?;
            self.fpu().kept = Some(Kept { number, vector: DATA_TYPE });
            return self.left_to_program(bus, DATA_TYPE, address);
        }
        let mut exceptions = if number.is_signaling() { SNAN } else { 0 };
        let quiet = if number.is_nan() { number.quiet() } else { number };
        let odd = is_odd(number);
        let words = match format {
            _ if odd => [0; 3],
            LONG_WORD => [number.to_integer(4, rounding, &mut exceptions) as u32, 0, 0],
            WORD => [number.to_integer(2, rounding, &mut exceptions) as u32, 0, 0],
            BYTE => [number.to_integer(1, rounding, &mut exceptions) as u32, 0, 0],
            SINGLE_REAL => [number.to_single(rounding, &mut exceptions), 0, 0],
            DOUBLE_REAL => {
                let long = number.to_double(rounding, &mut exceptions);
                [(long >> 32) as u32, long as u32, 0]
            }
            _ => [u32::from(quiet.head) << 16, (quiet.bits >> 32) as u32, quiet.bits as u32],
        };
        let start = self.start;
        let vector = if odd { Some(DATA_TYPE) } else { fpu.comes_of(exceptions) };
        if let Some(vector) = vector {
            // The address register's only left as it was for the longest.
            let address = match mode {
                0 => 0,
                _ if bytes == 12 => self.operand_place(bus, bytes)?,
                _ => self.several::<B>(bus, if bytes == 1 && register == 7 { 2 } else { bytes })?,
            };
            let fpu = self.fpu();
            fpu.used = true;
            fpu.address = start;
            if !odd {
                fpu.raise(exceptions);
                fpu.pending = 0;
            }
            fpu.kept = Some(Kept { number, vector });
            return self.exception(bus, vector, self.state.pc, Frame::AfterStore(address));
        }
        let space = self.data();
        match (mode, format) {
            (0, WORD) => self.set_d::<2>(register, words[0]),
            (0, BYTE) => self.set_d::<1>(register, words[0]),
            (0, _) => self.set_d::<4>(register, words[0]),
            _ => {
                let address = self.several::<B>(bus, if bytes == 1 && register == 7 { 2 } else { bytes })?;
                match format {
                    WORD => self.write::<B, 2>(bus, address, words[0], space)?,
                    BYTE => self.write::<B, 1>(bus, address, words[0], space)?,
                    _ => {
                        for (n, word) in words[..bytes as usize / 4].iter().enumerate() {
                            self.write::<B, 4>(bus, address.wrapping_add(n as u32 * 4), *word, space)?;
                        }
                    }
                }
            }
        }
        self.wait(if matches!(format, LONG_WORD | WORD | BYTE) { 2 } else { bytes / 8 });
        let fpu = self.fpu();
        fpu.used = true;
        fpu.address = start;
        fpu.raise(exceptions);
        fpu.pending = 0;
        Ok(())
    }

    /// FSAVE: twelve bytes, whatever there is to say.
    pub(super) fn sixty_save<B: Bus>(&mut self, bus: &mut B) -> Done {
        let fpu = *self.fpu();
        let longs = match fpu.kept {
            Some(Kept { number, vector }) => {
                let first = u32::from(number.head) << 16 | EXCEPTIONAL | u32::from(vector - FIRST);
                [first, (number.bits >> 32) as u32, number.bits as u32]
            }
            None => [if fpu.used { IDLE } else { 0 }, 0, 0],
        };
        self.wait(2);
        let (at, space) = (self.several::<B>(bus, 12)?, self.data());
        for (n, long) in longs.into_iter().enumerate().rev() {
            self.write::<B, 4>(bus, at.wrapping_add(n as u32 * 4), long, space)?;
        }
        self.fpu().kept = None;
        Ok(())
    }

    /// FRESTORE, once its first long word's been read. Answers how long the frame was, or nothing if it's another
    /// chip's.
    pub(super) fn sixty_restore<B: Bus>(&mut self, bus: &mut B, at: u32, space: u8, first: u32) -> Done<Option<u32>> {
        self.wait(5);
        let high = self.read::<B, 4>(bus, at.wrapping_add(4), space)?;
        let low = self.read::<B, 4>(bus, at.wrapping_add(8), space)?;
        match first & 0xFF00 {
            0 => *self.fpu() = Fpu::default(),
            IDLE | EXCEPTIONAL => {
                let number = Extended { head: (first >> 16) as u16, bits: u64::from(high) << 32 | u64::from(low) };
                let fpu = self.fpu();
                fpu.used = true;
                fpu.kept = (first & 0xFF00 == EXCEPTIONAL).then_some(Kept { number, vector: FIRST + (first & 7) as u8 });
            }
            _ => return Ok(None),
        }
        Ok(Some(12))
    }
}

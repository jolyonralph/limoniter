//! The 68040's own FPU, where it isn't the 68882.
//!
//! It only does the commonest of the 68882's instructions: moves, FABS, FNEG, FTST, FCMP, the four rules and FSQRT, and
//! the forms of those that round to a single or a double. The rest are for a program to do, as are packed decimals,
//! numbers that aren't normalized, and answers that are too large or too small for their place. Motorola's package
//! does all that, from inside a 68040.library or a Macintosh's ROM. This gives it what the chip does: the
//! exceptions, and FSAVE's frames with the operands in, so that FRESTORE can take one back that's been put right and
//! finish the instruction.
//!
//! One thing's kinder than the chip. An FMOVE to a byte, a word or a long that doesn't fit, or isn't a number, puts
//! the 68882's answer there and is only an exception if that's been asked for. The chip leaves something meaningless,
//! and has an exception every time for the package to put it right.
//!
//! The frames are the Programmer's Reference Manual's (its figures B-21 to B-23), with the bits that matter in them as
//! Motorola's package names them.

use super::execute::place;
use super::float::*;
use super::fpu::*;
use super::*;

/// FSAVE's largest frame. The smaller one with operands in is its end, after a first long word of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Held {
    longs: [u32; 25],
    busy: bool,
}

const VERSION: u32 = 0x4100_0000;
const SHORTER: u32 = 0x30_0000;
const BUSY: u32 = 0x60_0000;
/// Where things are in it, by the long word.
const PLACE: usize = 2;
const ANSWER: usize = 6;
const STATUS: usize = 9;
const COMMAND_3: usize = 13;
const WHICH: usize = 14;
const SOURCE_TAG: usize = 15;
const COMMAND_1: usize = 16;
const TARGET_TAG: usize = 17;
const FLAGS: usize = 18;
const TARGET: usize = 19;
const SOURCE: usize = 22;
/// `PLACE`: it's to go on with the instruction.
const GO_ON: u32 = 0xFE00_0000;
/// `FLAGS`: an exception from the first of its units, or the third; and an instruction it hasn't got.
const E1: u32 = 1 << 26;
const E3: u32 = 1 << 25;
const NOT_ITS_OWN: u32 = 1 << 21;
/// `WHICH`: a kind of number it doesn't take.
const UNSUPPORTED: u32 = 1 << 25 | 1 << 20;
/// A tag that says so, and the bit for an exponent in the lower half.
const NOT_NORMAL: u32 = 1 << 31;
const LOWER: u32 = 1 << 28;

/// The unsupported data type's vector.
const DATA_TYPE: u8 = 55;

/// A number's tag, and whether it's one that has to be left to a program.
fn tag(number: Extended) -> u32 {
    let exponent = number.head & 0x7FFF;
    let lower = if exponent <= 0x3FFF { LOWER } else { 0 };
    let kind = match (exponent, number.bits) {
        (0x7FFF, bits) if bits << 1 == 0 => 2,
        (0x7FFF, _) => 3,
        (_, 0) => 1,
        (_, bits) if bits >> 63 == 0 => 4,
        _ => 0,
    };
    kind << 29 | lower
}

/// A command word as the third unit has it.
fn third(command: u16) -> u32 {
    u32::from(command & 0x3C3 | (command >> 2 & 1) << 5 | (command >> 3 & 7) << 2) << 16
}

/// What an instruction does, as the 68882 has it, and the precision it asks for; or nothing if this chip hasn't got it.
fn its_own(what: u16) -> Option<(u8, Option<Precision>)> {
    let plain = match what {
        0x00 | 0x04 | 0x18 | 0x1A | 0x20 | 0x22 | 0x23 | 0x24 | 0x27 | 0x28 | 0x38 | 0x3A => return Some((what as u8, None)),
        0x41 | 0x45 => 0x04,
        0x40 | 0x44 | 0x58 | 0x5A | 0x5C | 0x5E | 0x60 | 0x62 | 0x63 | 0x64 | 0x66..=0x68 | 0x6C => what as u8 & 0x3B,
        _ => return None,
    };
    Some((plain, Some(if what & 4 != 0 { DOUBLE } else { SINGLE })))
}

/// Those that only move a number, and are over before the rest of the FPU sees them.
fn only_moves(what: u8) -> bool {
    matches!(what, 0x00 | 0x18 | 0x1A | 0x3A)
}

fn with_two(what: u16) -> bool {
    what & 0x30 == 0x20 || what & 0x7F == 0x38
}

/// About how long each takes.
fn clocks(what: u8) -> u32 {
    match what {
        0x20 | 0x24 => 38,
        0x04 => 103,
        0x23 | 0x27 => 5,
        0x22 | 0x28 | 0x38 => 3,
        _ => 2,
    }
}

impl Held {
    fn new(command: u16, busy: bool) -> Held {
        let mut longs = [0; 25];
        longs[COMMAND_1] = u32::from(command) << 16;
        Held { longs, busy }
    }

    fn put(&mut self, at: usize, number: Extended) {
        self.longs[at..at + 3].copy_from_slice(&[u32::from(number.head) << 16, (number.bits >> 32) as u32, number.bits as u32]);
    }

    /// An operand. A package that's normalized one has its exponent going round below zero, with the tag saying so.
    fn get(&self, at: usize, tag: usize) -> Extended {
        let head = (self.longs[at] >> 16) as u16;
        let bits = u64::from(self.longs[at + 1]) << 32 | u64::from(self.longs[at + 2]);
        let below = (0x8000 - u32::from(head & 0x7FFF)).min(64);
        if self.longs[tag] >> 29 == 0 && self.longs[tag] & LOWER != 0 && head & 0x4000 != 0 {
            return Extended { head: head & 0x8000, bits: bits.checked_shr(below).unwrap_or(0) };
        }
        Extended { head, bits }
    }

    fn command(&self) -> u16 {
        (self.longs[COMMAND_1] >> 16) as u16
    }
}

impl Fpu {
    /// The exception that what's held is waiting to be. The vector goes by the status and what's been asked for, since a
    /// program can have changed both before it put a frame back.
    fn waiting(&self) -> Option<u8> {
        let held = self.held.as_ref()?;
        let flags = held.longs[FLAGS];
        if flags & (E1 | E3) == 0 || flags & NOT_ITS_OWN != 0 {
            return None;
        }
        if held.longs[WHICH] & UNSUPPORTED != 0 {
            return Some(DATA_TYPE);
        }
        // Too large and too small are always exceptions.
        let wanted = self.status & (self.control | OVFL | UNFL);
        [(SNAN, 54), (OPERR, 52), (OVFL, 53), (UNFL, 51), (DZ, 50), (INEX2 | INEX1, 49)].into_iter().find(|(bit, _)| wanted & bit != 0).map(|(_, vector)| vector)
    }

    /// Works an instruction out, `target` being what its register had, and keeps what there is to if it's exceptional.
    fn finish(&mut self, command: u16, target: Extended, source: Extended, exceptions: u32) {
        let Some((what, precision)) = its_own(command & 0x7F) else { return };
        let done = self.work_out(what, target, source, precision.unwrap_or(self.precision()), exceptions);
        self.status = self.status & !0x0F00_0000 | done.conditions;
        self.raise(done.exceptions);
        self.pending = 0;
        let early = done.exceptions & self.control & (SNAN | OPERR | DZ) != 0;
        let lost = done.exceptions & (OVFL | UNFL) != 0;
        if !early && !lost && let Some(answer) = done.answer {
            self.r[usize::from(command >> 7 & 7)] = answer;
        }
        if !early && !lost && done.exceptions & self.control & (INEX1 | INEX2) == 0 {
            return;
        }
        let first = early || only_moves(what);
        let mut held = Held::new(command, !first);
        held.put(SOURCE, source);
        held.put(TARGET, target);
        held.longs[SOURCE_TAG] = tag(source);
        held.longs[TARGET_TAG] = tag(target);
        held.longs[COMMAND_3] = third(command);
        held.longs[STATUS] = self.status;
        held.longs[FLAGS] = if first { E1 } else { E3 };
        if let (false, Some(whole)) = (early, done.whole) {
            let (head, bits, rest) = whole.intermediate();
            let answer = Extended { head, bits };
            held.put(ANSWER, answer);
            if first {
                held.put(SOURCE, answer);
                held.put(TARGET, answer);
            } else {
                // The two bits after its last, and whether there's any more, are where the tag would be.
                held.longs[SOURCE_TAG] = u32::from(rest) << 23;
            }
        }
        self.held = Some(held);
    }
}

impl Cpu {
    /// An exception that was waiting for the next of the FPU's instructions, which is this, unless it's one that saves
    /// or restores the state.
    pub(super) fn float_waits<B: Bus>(&mut self, bus: &mut B) -> Done<bool> {
        if matches!(self.opcode >> 6 & 7, 4 | 5) {
            return Ok(false);
        }
        let Some(vector) = self.fpu().waiting() else { return Ok(false) };
        self.refuse(bus, vector)?;
        Ok(true)
    }

    /// The 68LC040's: any of the FPU's instructions is an exception, with a frame that says where its operand was.
    pub(super) fn no_float<B: Bus>(&mut self, bus: &mut B) -> Done {
        let (mode, _) = place(self.opcode);
        let mut bytes = 4;
        match self.opcode >> 6 & 7 {
            0 => {
                let word = self.fetch(bus)?;
                bytes = match (word >> 13, word >> 10 & 7) {
                    (2 | 3, LONG_WORD | SINGLE_REAL) => 4,
                    (2 | 3, WORD) => 2,
                    (2 | 3, BYTE) => 1,
                    (2 | 3, DOUBLE_REAL) => 8,
                    (2 | 3, _) => 12,
                    (4 | 5, which) => which.count_ones() * 4,
                    // A list in a register, or here.
                    (6 | 7, _) if word & 0x800 != 0 => (self.d(usize::from(word >> 4 & 7)) as u8).count_ones() * 12,
                    (6 | 7, _) => (word as u8).count_ones() * 12,
                    _ => 0,
                };
            }
            1 => {
                self.fetch(bus)?;
                bytes = 1;
            }
            2 | 3 => bytes = 0,
            4 | 5 if !self.supervisor() => return self.refuse(bus, 8),
            4 | 5 => {}
            _ => return self.refuse(bus, 11),
        }
        let branch = matches!(self.opcode >> 6 & 7, 2 | 3);
        let conditional = self.opcode >> 6 & 7 == 1;
        let mut address = 0;
        match mode {
            _ if branch => _ = if self.opcode & 0x40 != 0 { self.fetch_long(bus)? } else { u32::from(self.fetch(bus)?) },
            1 | 9 if conditional => _ = self.fetch(bus)?,
            10 if conditional => _ = self.fetch_long(bus)?,
            11 if conditional => {}
            0 | 1 => {}
            11 => {
                address = self.state.pc;
                self.state.pc = address.wrapping_add(bytes.next_multiple_of(2));
            }
            _ => address = self.several::<B>(bus, bytes)?,
        }
        if B::SIXTY {
            self.unlock();
            if mode == 4 && bytes == 12 && self.opcode >> 6 & 7 == 0 {
                // It's eight too many, as the chip has it.
                address = address.wrapping_add(8);
            }
        }
        // Its registers are left as they were for whoever does it in its place.
        let next = self.state.pc;
        self.undo();
        self.state.pc = next;
        self.doing.whole = true;
        self.refused = true;
        self.wait(forty::exception_clocks::<B>());
        let sr = self.state.sr;
        self.state.set_sr((sr | S) & !(T0 | T1));
        let sp = self.state.r[15].wrapping_sub(16);
        let frame = [u32::from(sr) << 16 | next >> 16, next << 16 | 0x402C, address, self.start];
        for (n, long) in frame.into_iter().enumerate().rev() {
            self.write::<B, 4>(bus, sp.wrapping_add(n as u32 * 4), long, SUPERVISOR_DATA)?;
        }
        self.vector(bus, 11, sp)
    }

    pub(super) fn forty_float_work<B: Bus>(&mut self, bus: &mut B, command: u16) -> Done {
        let (from, to) = (command >> 10 & 7, usize::from(command >> 7 & 7));
        let in_memory = command & 0x4000 != 0;
        if !in_memory && self.opcode & 0x3F != 0 {
            return self.refuse(bus, 11);
        }
        let mode = self.fpu().mode();
        // Where the operand is, for the frame. It's looked at before anything steps.
        let begins = self.state.pc;
        let (place_mode, register) = place(self.opcode);
        let before = self.a(register);
        let (mut source, mut packed, mut source_tag, mut exceptions) = (Extended::zero(false), None, 0, 0);
        let constant = in_memory && from == PACKED_BY_REGISTER;
        if !in_memory {
            source = self.fpu().r[usize::from(from)];
            source_tag = tag(source);
        } else if !constant {
            let Some(words) = self.float_operand(bus, from)? else {
                return self.refuse(bus, 11);
            };
            source = match from {
                LONG_WORD => Wide::from_i32(words[0] as i32).round(EXTENDED, mode, &mut exceptions),
                WORD => Wide::from_i32(i32::from(words[0] as i16)).round(EXTENDED, mode, &mut exceptions),
                BYTE => Wide::from_i32(i32::from(words[0] as i8)).round(EXTENDED, mode, &mut exceptions),
                SINGLE_REAL => Extended::from_single(words[0]),
                DOUBLE_REAL => Extended::from_double(u64::from(words[0]) << 32 | u64::from(words[1])),
                _ => Extended { head: (words[0] >> 16) as u16, bits: u64::from(words[1]) << 32 | u64::from(words[2]) },
            };
            source_tag = tag(source);
            // A single or double that isn't normalized is kept as it came, its fraction at the top.
            let small = match from {
                SINGLE_REAL if words[0] & 0x7F80_0000 == 0 && words[0] << 1 != 0 => Some((words[0], 0x3F80, u64::from(words[0] & 0x7F_FFFF) << 40)),
                DOUBLE_REAL if words[0] & 0x7FF0_0000 == 0 && (words[0] << 1 | words[1]) != 0 => {
                    Some((words[0], 0x3C00, (u64::from(words[0] & 0xF_FFFF) << 32 | u64::from(words[1])) << 11))
                }
                _ => None,
            };
            if let Some((first, exponent, bits)) = small {
                source = Extended { head: (first >> 16) as u16 & 0x8000 | exponent, bits };
                source_tag = NOT_NORMAL | 1 << 29 | LOWER;
            }
            if from == PACKED {
                packed = Some(words);
                source_tag = 0;
            }
        }
        let start = self.start;
        let fpu = self.fpu();
        fpu.address = start;
        let target = fpu.r[to];
        let what = its_own(command & 0x7F).filter(|_| !constant);
        let target_tag = tag(target);
        let unsupported = packed.is_some() || source_tag & NOT_NORMAL != 0 || with_two(command) && target_tag & NOT_NORMAL != 0;
        if let (Some((what, _)), false) = (what, unsupported) {
            fpu.finish(command, target, source, exceptions);
            self.wait(clocks(what));
            return Ok(());
        }
        let mut held = Held::new(command, what.is_some());
        held.put(SOURCE, source);
        held.put(TARGET, target);
        if let Some(words) = packed {
            // The first of its long words goes where the other operand's last would.
            held.longs[SOURCE..].copy_from_slice(&words);
            held.longs[TARGET + 2] = words[0];
            held.longs[FLAGS] |= E1;
        }
        held.longs[SOURCE_TAG] = source_tag;
        held.longs[TARGET_TAG] = target_tag;
        if what.is_some() {
            held.longs[FLAGS] |= E1;
            held.longs[WHICH] = UNSUPPORTED;
            fpu.held = Some(held);
            // As the next instruction's own, with nothing in between.
            return self.exception(bus, DATA_TYPE, self.state.pc, Frame::Short);
        }
        held.longs[FLAGS] |= NOT_ITS_OWN;
        fpu.held = Some(held);
        let address = match place_mode {
            _ if !in_memory || constant => 0,
            0 => 0,
            3 => before,
            4 => self.a(register),
            11 => begins,
            _ => self.operand_again(bus, begins)?,
        };
        self.exception(bus, 11, self.state.pc, Frame::WithAddress(address))
    }

    /// The address of an operand whose mode steps nothing, once more, the program counter being left where it was.
    fn operand_again<B: Bus>(&mut self, bus: &mut B, begins: u32) -> Done<u32> {
        let next = std::mem::replace(&mut self.state.pc, begins);
        let address = self.several::<B>(bus, 0)?;
        self.state.pc = next;
        Ok(address)
    }

    pub(super) fn forty_float_store<B: Bus>(&mut self, bus: &mut B, command: u16) -> Done {
        let (format, from) = (command >> 10 & 7, usize::from(command >> 7 & 7));
        let (mode, register) = place(self.opcode);
        let bytes = match format {
            LONG_WORD | SINGLE_REAL => 4,
            WORD => 2,
            BYTE if register == 7 && matches!(mode, 3 | 4) => 2,
            BYTE => 1,
            DOUBLE_REAL => 8,
            _ => 12,
        };
        if mode == 1 || mode >= 9 || mode == 0 && bytes > 4 {
            return self.refuse(bus, 11);
        }
        let fpu = *self.fpu();
        let (number, rounding) = (fpu.r[from], fpu.mode());
        let address = if mode == 0 { 0 } else { self.several::<B>(bus, bytes)? };
        let packed = format == PACKED || format == PACKED_BY_REGISTER;
        let unsupported = packed || tag(number) & NOT_NORMAL != 0;
        let start = self.start;
        let mut exceptions = if number.is_signaling() { SNAN } else { 0 };
        if !unsupported {
            let quiet = if number.is_nan() { number.quiet() } else { number };
            let words = match format {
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
            let space = self.data();
            match (mode, format) {
                (0, WORD) => self.set_d::<2>(register, words[0]),
                (0, BYTE) => self.set_d::<1>(register, words[0]),
                (0, _) => self.set_d::<4>(register, words[0]),
                (_, WORD) => self.write::<B, 2>(bus, address, words[0], space)?,
                (_, BYTE) => self.write::<B, 1>(bus, address, words[0], space)?,
                _ => {
                    self.doing.whole = bytes > 4;
                    for (n, word) in words[..bytes as usize / 4].iter().enumerate() {
                        self.write::<B, 4>(bus, address.wrapping_add(n as u32 * 4), *word, space)?;
                    }
                }
            }
        }
        self.wait(3);
        let fpu = self.fpu();
        fpu.address = start;
        if !unsupported {
            fpu.raise(exceptions);
            fpu.pending = 0;
            if exceptions & (fpu.control | OVFL | UNFL) == 0 {
                return Ok(());
            }
        }
        // It's an exception once the store's done, with where it went in the frame.
        let mut held = Held::new(command, unsupported);
        held.put(SOURCE, number);
        held.put(TARGET, number);
        held.longs[SOURCE_TAG] = if packed && tag(number) & NOT_NORMAL == 0 { tag(number) & !LOWER } else { tag(number) };
        held.longs[FLAGS] = E1;
        held.longs[STATUS] = fpu.status;
        held.longs[WHICH] = if unsupported { UNSUPPORTED } else { 0 };
        fpu.held = Some(held);
        let vector = fpu.waiting().unwrap_or(DATA_TYPE);
        self.exception(bus, vector, self.state.pc, Frame::AfterStore(address))
    }

    /// FSAVE: nothing if it's not been used, four bytes if it has nothing to say, or what a handler has to know.
    pub(super) fn forty_save<B: Bus>(&mut self, bus: &mut B) -> Done {
        self.doing.whole = true;
        let fpu = *self.fpu();
        let mut longs = [0; 25];
        let length = match fpu.held {
            Some(held) if held.busy => {
                longs = held.longs;
                longs[0] = VERSION | BUSY;
                25
            }
            Some(held) => {
                longs[..13].copy_from_slice(&held.longs[12..]);
                longs[0] = VERSION | SHORTER;
                13
            }
            None => {
                longs[0] = if fpu.used { VERSION } else { 0 };
                1
            }
        };
        self.wait(3);
        let (at, space) = (self.several::<B>(bus, length * 4)?, self.data());
        for (n, long) in longs[..length as usize].iter().enumerate().rev() {
            self.write::<B, 4>(bus, at.wrapping_add(n as u32 * 4), *long, space)?;
        }
        self.fpu().held = None;
        Ok(())
    }

    /// FRESTORE, once its first long word's been read. Answers how long the frame was, or nothing if it's another
    /// chip's.
    pub(super) fn forty_restore<B: Bus>(&mut self, bus: &mut B, at: u32, space: u8, first: u32) -> Done<Option<u32>> {
        self.wait(3);
        if first >> 24 == 0 {
            *self.fpu() = Fpu::default();
            return Ok(Some(4));
        }
        // The first of these chips had a version of its own, with a shorter frame that this doesn't take.
        let (length, from) = match first & 0xF0FF_0000 {
            0x4000_0000 => (1, 0),
            0x4030_0000 => (13, 12),
            0x4060_0000 => (25, 0),
            _ => return Ok(None),
        };
        let mut longs = [0; 25];
        for n in 1..length {
            longs[from + n] = self.read::<B, 4>(bus, at.wrapping_add(n as u32 * 4), space)?;
        }
        let held = Held { longs, busy: length == 25 };
        let fpu = self.fpu();
        fpu.used = true;
        fpu.held = None;
        if longs[FLAGS] & (E1 | E3 | NOT_ITS_OWN) != 0 {
            fpu.held = Some(held);
        } else if longs[PLACE] & 0xFF00_0000 == GO_ON {
            // Its operands have been put right: it's to finish the instruction.
            let command = held.command();
            // What was said of it before stands, such as that a packed decimal wasn't exact.
            let said = fpu.status & 0xFF00;
            fpu.finish(command, held.get(TARGET, TARGET_TAG), held.get(SOURCE, SOURCE_TAG), said);
            let what = its_own(command & 0x7F).map_or(0, |(what, _)| what);
            self.wait(clocks(what));
        }
        Ok(Some(length as u32 * 4))
    }
}

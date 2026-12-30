//! Every instruction, with its bus cycles in the order the chip makes them.
//!
//! The order matters three ways: devices see it, a fetch made before a write has what was there before it, and an
//! access that fails leaves everything the chip had done by then. So `shown_pc`, the program counter such a
//! failure puts on the stack, is set before each access that can be at an odd address.

use super::alu::{self, Shift, extend, mask, nz};
use super::decode::{Bit, Kind, Logic, One, Size, Sum};
use super::*;

/// Runs a generic function for the size an opcode has.
macro_rules! sized {
    ($size:expr, $self:ident . $name:ident ( $($argument:expr),* )) => {
        match $size {
            Size::B => $self.$name::<B, 1>($($argument),*),
            Size::W => $self.$name::<B, 2>($($argument),*),
            Size::L => $self.$name::<B, 4>($($argument),*),
        }
    };
}

/// The addressing modes past the mode field's own seven, numbered on from them.
const SHORT: usize = 7;
const LONG: usize = 8;
const PC_DISPLACED: usize = 9;
const PC_INDEXED: usize = 10;

/// The mode of an instruction's operand, and its register.
#[inline(always)]
fn place(opcode: u16) -> (usize, usize) {
    let (mode, register) = (usize::from(opcode >> 3 & 7), usize::from(opcode & 7));
    (if mode < 7 { mode } else { 7 + register }, register)
}

#[inline(always)]
fn high_register(opcode: u16) -> usize {
    usize::from(opcode >> 9 & 7)
}

/// How far (An)+ and -(An) step: a byte on the stack pointer takes a word, to keep it even.
#[inline(always)]
fn stride<const SIZE: u32>(register: usize) -> u32 {
    if SIZE == 1 && register == 7 { 2 } else { SIZE }
}

impl Cpu {
    #[inline(always)]
    fn d(&self, n: usize) -> u32 {
        self.state.r[n & 7]
    }

    #[inline(always)]
    fn a(&self, n: usize) -> u32 {
        self.state.r[n & 7 | 8]
    }

    #[inline(always)]
    fn set_a(&mut self, n: usize, value: u32) {
        self.state.r[n & 7 | 8] = value;
    }

    /// Changes a data register's low byte, word or all of it.
    #[inline(always)]
    fn set_d<const SIZE: u32>(&mut self, n: usize, value: u32) {
        let to = &mut self.state.r[n & 7];
        *to = *to & !mask::<SIZE>() | value & mask::<SIZE>();
    }

    #[inline(always)]
    fn x(&self) -> bool {
        self.state.sr & X != 0
    }

    /// All five flags.
    #[inline(always)]
    fn flags(&mut self, flags: u16) {
        self.state.sr = self.state.sr & !0x1F | flags;
    }

    /// N, Z, V and C, X staying as it was.
    #[inline(always)]
    fn flags_but_x(&mut self, flags: u16) {
        self.state.sr = self.state.sr & !0xF | flags & 0xF;
    }

    /// All five, but Z only ever cleared, so that it tells of a whole number done in several pieces.
    #[inline(always)]
    fn flags_chained(&mut self, flags: u16) {
        self.state.sr = self.state.sr & (!0x1F | flags & Z) | flags & !Z;
    }

    #[inline(always)]
    fn read<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        match SIZE {
            1 => self.read_byte(bus, address, function, false).map(u32::from),
            2 => self.read_word(bus, address, function).map(u32::from),
            _ => self.read_long(bus, address, function),
        }
    }

    /// Puts an answer back where its operand was read. A long word goes low word first.
    #[inline(always)]
    fn write_back<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, value: u32) -> Done {
        match SIZE {
            1 => self.write_byte(bus, address, value as u8, false),
            2 => self.write_word(bus, address, value as u16),
            _ => {
                self.write_word(bus, address.wrapping_add(2), value as u16)?;
                self.write_word(bus, address, (value >> 16) as u16)
            }
        }
    }

    /// An index word's register, as a word with its sign or a long word, and its displacement.
    #[inline(always)]
    fn indexed(&self, base: u32, word: u16) -> u32 {
        let register = self.state.r[usize::from(word >> 12)];
        let index = if word & 0x800 != 0 { register } else { extend::<2>(register) };
        base.wrapping_add(index).wrapping_add(extend::<1>(u32::from(word)))
    }

    /// The number after the instruction, the size it asks for.
    #[inline(always)]
    fn number<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done<u32> {
        let first = u32::from(self.state.prefetch[1]);
        self.prefetch(bus)?;
        if SIZE == 4 {
            let second = u32::from(self.state.prefetch[1]);
            self.prefetch(bus)?;
            return Ok(first << 16 | second);
        }
        Ok(first & mask::<SIZE>())
    }

    /// An operand in memory: its address and what's there.
    #[inline(always)]
    fn operand<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, mode: usize, register: usize) -> Done<(u32, u32)> {
        let mut function = self.data();
        let address = match mode {
            2 => {
                self.shown_pc = self.state.pc.wrapping_sub(2);
                self.a(register)
            }
            3 => {
                self.shown_pc = self.state.pc.wrapping_sub(2);
                let address = self.a(register);
                let after = address.wrapping_add(stride::<SIZE>(register));
                // A long word's step waits until it's been read; a word's doesn't.
                if SIZE == 4 {
                    let value = self.read::<B, SIZE>(bus, address, function)?;
                    self.set_a(register, after);
                    return Ok((address, value));
                }
                self.set_a(register, after);
                address
            }
            4 => {
                self.idle(2);
                self.shown_pc = if SIZE == 4 { self.state.pc.wrapping_sub(2) } else { self.state.pc };
                let address = self.a(register).wrapping_sub(stride::<SIZE>(register));
                self.set_a(register, address);
                address
            }
            _ => {
                if mode == PC_DISPLACED || mode == PC_INDEXED {
                    function = self.program();
                }
                let address = self.address(bus, mode, register)?;
                self.shown_pc = self.state.pc.wrapping_sub(if mode == SHORT || mode == LONG { 2 } else { 4 });
                address
            }
        };
        Ok((address, self.read::<B, SIZE>(bus, address, function)?))
    }

    /// An address that takes words after the instruction to work out, with the next words fetched in their place.
    #[inline(always)]
    fn address<B: Bus>(&mut self, bus: &mut B, mode: usize, register: usize) -> Done<u32> {
        let word = self.state.prefetch[1];
        let base = if mode == PC_DISPLACED || mode == PC_INDEXED { self.state.pc.wrapping_sub(2) } else { self.a(register) };
        match mode {
            2 => return Ok(base),
            6 | PC_INDEXED => self.idle(2),
            LONG => return self.number::<B, 4>(bus),
            _ => {}
        }
        self.prefetch(bus)?;
        Ok(match mode {
            6 | PC_INDEXED => self.indexed(base, word),
            SHORT => extend::<2>(u32::from(word)),
            _ => base.wrapping_add(extend::<2>(u32::from(word))),
        })
    }

    /// Any source operand at all.
    #[inline(always)]
    fn source<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done<u32> {
        match place(self.opcode) {
            (0, register) => Ok(self.d(register) & mask::<SIZE>()),
            (1, register) => Ok(self.a(register) & mask::<SIZE>()),
            (11, _) => self.number::<B, SIZE>(bus),
            (mode, register) => Ok(self.operand::<B, SIZE>(bus, mode, register)?.1),
        }
    }

    /// Whether the source came from the bus as data, rather than from a register or the instruction: a long sum with
    /// it has then had two clocks' start.
    #[inline(always)]
    fn has_memory_source(&self) -> bool {
        (2..11).contains(&place(self.opcode).0)
    }

    /// Reads an operand, works on it and puts the answer back, in a data register (with `long` clocks more for a
    /// long word) or in memory.
    #[inline(always)]
    fn change<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, long: u32, work: impl FnOnce(&mut Cpu, u32) -> u32) -> Done {
        let (mode, register) = place(self.opcode);
        if mode == 0 {
            let answer = work(self, self.d(register) & mask::<SIZE>());
            self.set_d::<SIZE>(register, answer);
            self.prefetch(bus)?;
            if SIZE == 4 {
                self.idle(long);
            }
            return Ok(());
        }
        let (address, value) = self.operand::<B, SIZE>(bus, mode, register)?;
        let answer = work(self, value);
        self.prefetch(bus)?;
        self.write_back::<B, SIZE>(bus, address, answer)
    }

    /// to - from and the like, with its flags.
    #[inline(always)]
    fn sum<const SIZE: u32>(&mut self, sum: Sum, to: u32, from: u32) -> u32 {
        let logic = match sum {
            Sum::Add => {
                let (answer, flags) = alu::add::<SIZE>(to, from, false);
                self.flags(flags);
                return answer;
            }
            Sum::Sub => {
                let (answer, flags) = alu::sub::<SIZE>(to, from, false);
                self.flags(flags);
                return answer;
            }
            Sum::Cmp => {
                self.flags_but_x(alu::sub::<SIZE>(to, from, false).1);
                return to;
            }
            Sum::Or => to | from,
            Sum::And => to & from,
            Sum::Eor => to ^ from,
        };
        self.flags_but_x(nz::<SIZE>(logic));
        logic
    }

    /// Pushes a long word, high word first.
    #[inline(always)]
    fn push<B: Bus>(&mut self, bus: &mut B, value: u32) -> Done {
        let sp = self.state.r[15].wrapping_sub(4);
        self.state.r[15] = sp;
        self.write_long(bus, sp, value)
    }

    /// The condition in an opcode's bits 8 to 11.
    #[inline(always)]
    fn holds(&self) -> bool {
        // For each condition, a bit for each setting of N, Z, V and C.
        const HOLDS: [u16; 16] = {
            let mut table = [0; 16];
            let mut flags = 0;
            while flags < 16 {
                let (n, z, v, c) = (flags & 8 != 0, flags & 4 != 0, flags & 2 != 0, flags & 1 != 0);
                let holds = [true, false, !c && !z, c || z, !c, c, !z, z, !v, v, !n, n, n == v, n != v, !z && n == v, z || n != v];
                let mut condition = 0;
                while condition < 16 {
                    if holds[condition] {
                        table[condition] |= 1 << flags;
                    }
                    condition += 1;
                }
                flags += 1;
            }
            table
        };
        HOLDS[usize::from(self.opcode >> 8 & 15)] >> (self.state.sr & 15) & 1 != 0
    }

    /// Fills the prefetch from a new address, for a jump.
    #[inline(always)]
    fn jump<B: Bus>(&mut self, bus: &mut B, address: u32) -> Done {
        self.go_to(bus, address)?;
        self.prefetch(bus)
    }

    /// Fetches the two words again after the status register has changed, since they may come from elsewhere now.
    fn refetch<B: Bus>(&mut self, bus: &mut B) -> Done {
        self.jump(bus, self.state.pc.wrapping_sub(2))
    }

    /// An instruction that's never run: its exception's stack frame has its own address, to look at it by.
    #[cold]
    fn refuse<B: Bus>(&mut self, bus: &mut B, vector: u8) -> Done {
        self.in_exception = true;
        let back = self.state.pc.wrapping_sub(4);
        self.exception(bus, vector, back, 4)
    }

    fn supervisor(&self) -> bool {
        self.state.sr & S != 0
    }

    #[inline(always)]
    pub(super) fn execute<B: Bus>(&mut self, bus: &mut B, kind: Kind) -> Done {
        match kind {
            Kind::Move(size) => sized!(size, self.move_data(bus)),
            Kind::MoveA(Size::L) => self.move_address::<B, 4>(bus),
            Kind::MoveA(_) => self.move_address::<B, 2>(bus),
            Kind::MoveQ => {
                let value = extend::<1>(u32::from(self.opcode));
                self.state.r[high_register(self.opcode)] = value;
                self.flags_but_x(nz::<4>(value));
                self.prefetch(bus)
            }
            Kind::ToRegister(sum, size) => sized!(size, self.sum_in_register(bus, sum)),
            Kind::ToPlace(sum, size) => sized!(size, self.sum_in_memory(bus, sum)),
            Kind::Immediate(sum, size) => sized!(size, self.immediate(bus, sum)),
            Kind::Quick { add, size } => sized!(size, self.quick(bus, add)),
            Kind::Address(sum, Size::L) => self.sum_in_address::<B, 4>(bus, sum),
            Kind::Address(sum, _) => self.sum_in_address::<B, 2>(bus, sum),
            Kind::Extended { add, size } => sized!(size, self.extended(bus, add)),
            Kind::Cmpm(size) => sized!(size, self.compare_memory(bus)),
            Kind::One(what, size) => sized!(size, self.one(bus, what)),
            Kind::Tst(size) => sized!(size, self.test(bus)),
            Kind::Bcc => self.branch(bus),
            Kind::Bsr => self.branch_to_subroutine(bus),
            Kind::DBcc => self.decrement_and_branch(bus),
            Kind::Scc => self.set_if(bus),
            Kind::Lea => self.load_address(bus),
            Kind::Pea => self.push_address(bus),
            Kind::Jmp => {
                // All of them show the address just after the instruction's first word if the jump is to an odd one.
                let after = self.state.pc.wrapping_sub(2);
                let (to, _) = self.jump_address(bus)?;
                self.shown_pc = after;
                self.jump(bus, to)
            }
            Kind::Jsr => {
                let (to, back) = self.jump_address(bus)?;
                self.shown_pc = back;
                self.go_to(bus, to)?;
                self.push(bus, back)?;
                self.prefetch(bus)
            }
            Kind::MoveMToMemory(Size::L) => self.registers_to_memory::<B, 4>(bus),
            Kind::MoveMToMemory(_) => self.registers_to_memory::<B, 2>(bus),
            Kind::MoveMToRegisters(Size::L) => self.memory_to_registers::<B, 4>(bus),
            Kind::MoveMToRegisters(_) => self.memory_to_registers::<B, 2>(bus),
            Kind::BitByRegister(what) => {
                let number = self.d(high_register(self.opcode));
                self.bit(bus, what, number)
            }
            Kind::BitByNumber(what) => {
                let number = self.number::<B, 1>(bus)?;
                self.bit(bus, what, number)
            }
            Kind::ShiftRegister(shift, left, size) => sized!(size, self.shift_register(bus, shift, left)),
            Kind::ShiftMemory(shift, left) => self.change::<B, 2>(bus, 0, |cpu, value| {
                let (answer, flags) = alu::shift::<2>(shift, left, value, 1, cpu.x());
                cpu.flags(flags);
                answer
            }),
            Kind::MulU | Kind::MulS => self.multiply(bus, kind == Kind::MulS),
            Kind::DivU | Kind::DivS => self.divide(bus, kind == Kind::DivS),
            Kind::Decimal { add } => self.decimal(bus, add),
            Kind::Nbcd => {
                let register = place(self.opcode).0 == 0;
                self.change::<B, 1>(bus, 0, |cpu, value| {
                    let (answer, flags) = alu::sub_decimal(0, value as u8, cpu.x());
                    cpu.flags_chained(flags);
                    u32::from(answer)
                })?;
                if register {
                    self.idle(2);
                }
                Ok(())
            }
            Kind::Tas => self.test_and_set(bus),
            Kind::Chk => self.check(bus),
            Kind::MoveP => self.move_peripheral(bus),
            Kind::Exg => {
                let (a, b) = (high_register(self.opcode), usize::from(self.opcode & 15));
                // Opmode 01000 is two data registers, 01001 two address registers and 10001 one of each.
                let a = if self.opcode & 0xF8 == 0x48 { a | 8 } else { a };
                self.state.r.swap(a, b);
                self.prefetch(bus)?;
                self.idle(2);
                Ok(())
            }
            Kind::Swap => {
                let register = usize::from(self.opcode & 7);
                let value = self.d(register).rotate_left(16);
                self.state.r[register] = value;
                self.flags_but_x(nz::<4>(value));
                self.prefetch(bus)
            }
            Kind::Ext(size) => {
                let register = usize::from(self.opcode & 7);
                let value = self.d(register);
                if size == Size::W {
                    let value = extend::<1>(value);
                    self.set_d::<2>(register, value);
                    self.flags_but_x(nz::<2>(value));
                } else {
                    let value = extend::<2>(value);
                    self.state.r[register] = value;
                    self.flags_but_x(nz::<4>(value));
                }
                self.prefetch(bus)
            }
            Kind::Link => {
                let register = usize::from(self.opcode & 7);
                let room = extend::<2>(u32::from(self.state.prefetch[1]));
                self.prefetch(bus)?;
                // LINK A7 pushes the stack pointer as it was before: the register's read before the stack's moved.
                self.push(bus, self.a(register))?;
                let frame = self.state.r[15];
                self.set_a(register, frame);
                self.state.r[15] = frame.wrapping_add(room);
                self.prefetch(bus)
            }
            Kind::Unlk => {
                let register = usize::from(self.opcode & 7);
                let frame = self.a(register);
                let old = self.read_long(bus, frame, self.data())?;
                self.state.r[15] = frame.wrapping_add(4);
                self.set_a(register, old);
                self.prefetch(bus)
            }
            Kind::MoveFromSr => {
                let register = place(self.opcode).0 == 0;
                self.change::<B, 2>(bus, 0, |cpu, _| u32::from(cpu.state.sr))?;
                if register {
                    self.idle(2);
                }
                Ok(())
            }
            Kind::MoveToCcr => {
                let value = self.source::<B, 2>(bus)?;
                self.idle(4);
                self.flags(value as u16 & 0x1F);
                self.refetch(bus)
            }
            Kind::MoveToSr => {
                if !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                let value = self.source::<B, 2>(bus)?;
                self.idle(4);
                self.state.set_sr(value as u16);
                self.refetch(bus)
            }
            Kind::LogicStatus { what, whole } => {
                if whole && !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                let number = self.number::<B, 2>(bus)? as u16;
                self.idle(8);
                let sr = self.state.sr;
                let changed = match what {
                    Logic::Or => sr | number,
                    Logic::And => sr & number,
                    Logic::Eor => sr ^ number,
                };
                self.state.set_sr(if whole { changed } else { sr & !0x1F | changed & 0x1F });
                self.refetch(bus)
            }
            Kind::MoveToUsp | Kind::MoveFromUsp => {
                if !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                let register = usize::from(self.opcode & 7);
                if kind == Kind::MoveToUsp {
                    self.state.other_sp = self.a(register);
                } else {
                    self.set_a(register, self.state.other_sp);
                }
                self.prefetch(bus)
            }
            Kind::Nop => self.prefetch(bus),
            Kind::Reset => {
                if !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                self.idle(4);
                bus.reset_devices(self.state.clock);
                self.idle(124);
                self.prefetch(bus)
            }
            Kind::Stop => {
                if !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                // It's read its operand, and fetches nothing more until it goes on.
                self.state.set_sr(self.state.prefetch[1]);
                self.state.stopped = true;
                self.look_at_interrupts(bus);
                self.idle(4);
                Ok(())
            }
            Kind::Trap => {
                let back = self.state.pc.wrapping_sub(2);
                self.exception(bus, 32 + (self.opcode & 15) as u8, back, 4)
            }
            Kind::TrapV => {
                self.prefetch(bus)?;
                if self.state.sr & V != 0 {
                    return self.exception(bus, 7, self.state.pc.wrapping_sub(4), 0);
                }
                Ok(())
            }
            Kind::Rts => {
                let sp = self.state.r[15];
                let back = self.read_long(bus, sp, self.data())?;
                self.state.r[15] = sp.wrapping_add(4);
                self.shown_pc = self.state.pc.wrapping_sub(2);
                self.jump(bus, back)
            }
            Kind::Rte | Kind::Rtr => {
                if kind == Kind::Rte && !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                let sp = self.state.r[15];
                let function = self.data();
                let status = self.read_word(bus, sp, function)?;
                let back = self.read_long(bus, sp.wrapping_add(2), function)?;
                self.state.r[15] = sp.wrapping_add(6);
                self.state.set_sr(if kind == Kind::Rte { status } else { self.state.sr & !0x1F | status & 0x1F });
                self.shown_pc = self.state.pc.wrapping_sub(2);
                self.jump(bus, back)
            }
            Kind::Illegal => self.refuse(bus, 4),
            Kind::LineA => self.refuse(bus, 10),
            Kind::LineF => self.refuse(bus, 11),
        }
    }

    fn move_data<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let value = self.source::<B, SIZE>(bus)?;
        let flags = nz::<SIZE>(value);
        let has_memory_source = self.has_memory_source();
        let register = high_register(self.opcode);
        let mode = usize::from(self.opcode >> 6 & 7);
        let mode = if mode < 7 { mode } else { 7 + register };
        if mode == 0 {
            self.flags_but_x(flags);
            self.set_d::<SIZE>(register, value);
            return self.prefetch(bus);
        }
        // A long word's flags are worked out a word at a time, the low one first, so a write that can't be made
        // finds them part done.
        let so_far = match mode {
            _ if SIZE != 4 => Some(flags),
            2 | 3 | LONG if has_memory_source => Some(nz::<2>(value)),
            2 | 3 => None,
            5 | 6 if !has_memory_source => Some(flags | self.state.sr & (V | C)),
            _ => Some(flags),
        };
        let address = match mode {
            2 | 3 => {
                self.shown_pc = self.state.pc;
                self.a(register)
            }
            4 => {
                let before = self.a(register);
                let address = before.wrapping_sub(stride::<SIZE>(register));
                self.shown_pc = self.state.pc;
                self.flags_but_x(flags);
                self.prefetch(bus)?;
                if SIZE == 4 {
                    self.write_back::<B, 4>(bus, address, value)?;
                    self.set_a(register, address);
                    return Ok(());
                }
                // The next instruction has already moved up by the time this is written.
                self.opcode = self.state.prefetch[0];
                self.set_a(register, address);
                return self.write_back::<B, SIZE>(bus, address, value);
            }
            LONG if has_memory_source => {
                // With one memory operand done the chip writes before it's fetched past the address.
                let high = u32::from(self.state.prefetch[1]);
                self.prefetch(bus)?;
                self.shown_pc = self.state.pc.wrapping_sub(2);
                high << 16 | u32::from(self.state.prefetch[1])
            }
            _ => {
                let address = self.address(bus, mode, register)?;
                self.shown_pc = self.state.pc.wrapping_sub(2);
                address
            }
        };
        if let Some(flags) = so_far {
            self.flags_but_x(flags);
        }
        match SIZE {
            1 => self.write_byte(bus, address, value as u8, false)?,
            2 => self.write_word(bus, address, value as u16)?,
            _ => self.write_long(bus, address, value)?,
        }
        self.flags_but_x(flags);
        if mode == 3 {
            self.set_a(register, address.wrapping_add(stride::<SIZE>(register)));
        }
        if mode == LONG && has_memory_source {
            self.prefetch(bus)?;
        }
        self.prefetch(bus)
    }

    fn move_address<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let value = self.source::<B, SIZE>(bus)?;
        self.set_a(high_register(self.opcode), extend::<SIZE>(value));
        self.prefetch(bus)
    }

    fn sum_in_register<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = self.source::<B, SIZE>(bus)?;
        let register = high_register(self.opcode);
        let answer = self.sum::<SIZE>(sum, self.d(register) & mask::<SIZE>(), from);
        self.set_d::<SIZE>(register, answer);
        self.prefetch(bus)?;
        if SIZE == 4 {
            self.idle(if sum == Sum::Cmp || self.has_memory_source() { 2 } else { 4 });
        }
        Ok(())
    }

    fn sum_in_memory<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = self.d(high_register(self.opcode)) & mask::<SIZE>();
        self.change::<B, SIZE>(bus, 4, |cpu, to| cpu.sum::<SIZE>(sum, to, from))
    }

    fn immediate<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = self.number::<B, SIZE>(bus)?;
        if sum != Sum::Cmp {
            return self.change::<B, SIZE>(bus, 4, |cpu, to| cpu.sum::<SIZE>(sum, to, from));
        }
        let to = self.source::<B, SIZE>(bus)?;
        self.sum::<SIZE>(sum, to, from);
        self.prefetch(bus)?;
        if SIZE == 4 && !self.has_memory_source() {
            self.idle(2);
        }
        Ok(())
    }

    fn quick<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, add: bool) -> Done {
        let number = match high_register(self.opcode) {
            0 => 8,
            n => n as u32,
        };
        let (mode, register) = place(self.opcode);
        if mode == 1 {
            // All of the address register, whatever the size, and no flags.
            let old = self.a(register);
            self.set_a(register, if add { old.wrapping_add(number) } else { old.wrapping_sub(number) });
            self.prefetch(bus)?;
            self.idle(4);
            return Ok(());
        }
        let sum = if add { Sum::Add } else { Sum::Sub };
        self.change::<B, SIZE>(bus, 4, |cpu, to| cpu.sum::<SIZE>(sum, to, number))
    }

    fn sum_in_address<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = extend::<SIZE>(self.source::<B, SIZE>(bus)?);
        let register = high_register(self.opcode);
        let to = self.a(register);
        let clocks = match sum {
            Sum::Cmp => {
                self.sum::<4>(sum, to, from);
                2
            }
            _ => {
                self.set_a(register, if sum == Sum::Add { to.wrapping_add(from) } else { to.wrapping_sub(from) });
                if SIZE == 4 && self.has_memory_source() { 2 } else { 4 }
            }
        };
        self.prefetch(bus)?;
        self.idle(clocks);
        Ok(())
    }

    /// Two operands at -(Ay) and -(Ax), the second's address with them; a long word's halves low first.
    #[inline(always)]
    fn two_before<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done<(u32, u32, u32)> {
        self.idle(2);
        let mut values = [0; 2];
        let mut address = 0;
        for (value, register) in values.iter_mut().zip([usize::from(self.opcode & 7), high_register(self.opcode)]) {
            address = self.a(register).wrapping_sub(stride::<SIZE>(register));
            if SIZE == 4 {
                let low = self.read_word(bus, address.wrapping_add(2), self.data())?;
                let high = self.read_word(bus, address, self.data())?;
                *value = u32::from(high) << 16 | u32::from(low);
                self.set_a(register, address);
            } else {
                self.set_a(register, address);
                *value = self.read::<B, SIZE>(bus, address, self.data())?;
            }
        }
        Ok((values[0], values[1], address))
    }

    fn extended<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, add: bool) -> Done {
        let work = |cpu: &mut Cpu, to: u32, from: u32| {
            let (answer, flags) = if add { alu::add::<SIZE>(to, from, cpu.x()) } else { alu::sub::<SIZE>(to, from, cpu.x()) };
            cpu.flags_chained(flags);
            answer
        };
        if self.opcode & 8 == 0 {
            let register = high_register(self.opcode);
            let (to, from) = (self.d(register) & mask::<SIZE>(), self.d(usize::from(self.opcode & 7)) & mask::<SIZE>());
            let answer = work(self, to, from);
            self.set_d::<SIZE>(register, answer);
            self.prefetch(bus)?;
            if SIZE == 4 {
                self.idle(4);
            }
            return Ok(());
        }
        let (from, to, address) = self.two_before::<B, SIZE>(bus)?;
        let answer = work(self, to, from);
        if SIZE == 4 {
            self.write_word(bus, address.wrapping_add(2), answer as u16)?;
            self.prefetch(bus)?;
            return self.write_word(bus, address, (answer >> 16) as u16);
        }
        self.prefetch(bus)?;
        self.write_back::<B, SIZE>(bus, address, answer)
    }

    fn decimal<B: Bus>(&mut self, bus: &mut B, add: bool) -> Done {
        let work = |cpu: &mut Cpu, to: u32, from: u32| {
            let (to, from, x) = (to as u8, from as u8, cpu.x());
            let (answer, flags) = if add { alu::add_decimal(to, from, x) } else { alu::sub_decimal(to, from, x) };
            cpu.flags_chained(flags);
            u32::from(answer)
        };
        if self.opcode & 8 == 0 {
            let register = high_register(self.opcode);
            let answer = work(self, self.d(register), self.d(usize::from(self.opcode & 7)));
            self.set_d::<1>(register, answer);
            self.prefetch(bus)?;
            self.idle(2);
            return Ok(());
        }
        let (from, to, address) = self.two_before::<B, 1>(bus)?;
        let answer = work(self, to, from);
        self.prefetch(bus)?;
        self.write_byte(bus, address, answer as u8, false)
    }

    fn compare_memory<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let mut values = [0; 2];
        let mut first = true;
        for (value, register) in values.iter_mut().zip([usize::from(self.opcode & 7), high_register(self.opcode)]) {
            let address = self.a(register);
            // The first register has already stepped a word when its read starts; the second steps after its own.
            if first {
                self.set_a(register, address.wrapping_add(stride::<SIZE>(register).min(2)));
                first = false;
            }
            *value = self.read::<B, SIZE>(bus, address, self.data())?;
            self.set_a(register, address.wrapping_add(stride::<SIZE>(register)));
        }
        self.sum::<SIZE>(Sum::Cmp, values[1], values[0]);
        self.prefetch(bus)
    }

    fn one<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, what: One) -> Done {
        // CLR reads what it's about to clear, on the 68000.
        self.change::<B, SIZE>(bus, 2, |cpu, value| match what {
            One::Clr => {
                cpu.flags_but_x(Z);
                0
            }
            One::Not => {
                let answer = !value & mask::<SIZE>();
                cpu.flags_but_x(nz::<SIZE>(answer));
                answer
            }
            One::Neg => {
                let (answer, flags) = alu::sub::<SIZE>(0, value, false);
                cpu.flags(flags);
                answer
            }
            One::Negx => {
                let (answer, flags) = alu::sub::<SIZE>(0, value, cpu.x());
                cpu.flags_chained(flags);
                answer
            }
        })
    }

    fn test<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let value = self.source::<B, SIZE>(bus)?;
        self.flags_but_x(nz::<SIZE>(value));
        self.prefetch(bus)
    }

    fn test_and_set<B: Bus>(&mut self, bus: &mut B) -> Done {
        let (mode, register) = place(self.opcode);
        if mode == 0 {
            let value = self.d(register);
            self.flags_but_x(nz::<1>(value));
            self.set_d::<1>(register, value | 0x80);
            return self.prefetch(bus);
        }
        let address = match mode {
            3 => {
                let address = self.a(register);
                self.set_a(register, address.wrapping_add(stride::<1>(register)));
                address
            }
            4 => {
                self.idle(2);
                let address = self.a(register).wrapping_sub(stride::<1>(register));
                self.set_a(register, address);
                address
            }
            _ => self.address(bus, mode, register)?,
        };
        let value = self.read_byte(bus, address, self.data(), true)?;
        self.flags_but_x(nz::<1>(u32::from(value)));
        self.idle(2);
        self.write_byte(bus, address, value | 0x80, true)?;
        self.prefetch(bus)
    }

    fn bit<B: Bus>(&mut self, bus: &mut B, what: Bit, number: u32) -> Done {
        let (mode, register) = place(self.opcode);
        let work = |cpu: &mut Cpu, value: u32, bit: u32| {
            cpu.state.sr = cpu.state.sr & !Z | if value & bit == 0 { Z } else { 0 };
            match what {
                Bit::Test => value,
                Bit::Change => value ^ bit,
                Bit::Clear => value & !bit,
                Bit::Set => value | bit,
            }
        };
        if mode == 0 {
            let number = number & 31;
            self.state.r[register] = work(self, self.d(register), 1 << number);
            self.prefetch(bus)?;
            // The upper word's bits take the chip another step, except to test.
            let clocks = match what {
                Bit::Test => 2,
                Bit::Change | Bit::Set => 2,
                Bit::Clear => 4,
            };
            self.idle(clocks + if what != Bit::Test && number > 15 { 2 } else { 0 });
            return Ok(());
        }
        let bit = 1 << (number & 7);
        if what == Bit::Test {
            let value = self.source::<B, 1>(bus)?;
            work(self, value, bit);
            self.prefetch(bus)?;
            // BTST Dn,#n, which only tests a number against a register.
            if mode == 11 {
                self.idle(2);
            }
            return Ok(());
        }
        self.change::<B, 1>(bus, 0, |cpu, value| work(cpu, value, bit))
    }

    fn shift_register<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, shift: Shift, left: bool) -> Done {
        let by = high_register(self.opcode);
        let count = match (self.opcode & 0x20 != 0, by) {
            (true, _) => self.d(by) & 63,
            (false, 0) => 8,
            (false, n) => n as u32,
        };
        let register = usize::from(self.opcode & 7);
        let (answer, flags) = alu::shift::<SIZE>(shift, left, self.d(register) & mask::<SIZE>(), count, self.x());
        self.set_d::<SIZE>(register, answer);
        self.flags(flags);
        self.prefetch(bus)?;
        self.idle(if SIZE == 4 { 4 } else { 2 } + 2 * count);
        Ok(())
    }

    fn multiply<B: Bus>(&mut self, bus: &mut B, signed: bool) -> Done {
        let source = self.source::<B, 2>(bus)? as u16;
        let register = high_register(self.opcode);
        let other = self.d(register) as u16;
        let (answer, clocks) = if signed {
            ((i32::from(source as i16) * i32::from(other as i16)) as u32, alu::multiply_signed_clocks(source))
        } else {
            (u32::from(source) * u32::from(other), alu::multiply_unsigned_clocks(source))
        };
        self.state.r[register] = answer;
        self.flags_but_x(nz::<4>(answer));
        self.prefetch(bus)?;
        self.idle(clocks - 4);
        Ok(())
    }

    fn divide<B: Bus>(&mut self, bus: &mut B, signed: bool) -> Done {
        let divisor = self.source::<B, 2>(bus)? as u16;
        let register = high_register(self.opcode);
        let dividend = self.d(register);
        if divisor == 0 {
            // Motorola leaves N and Z undefined. The chip has Z after DIVS, and after DIVU both as the dividend's
            // upper word has them.
            self.flags_but_x(if signed { Z } else { nz::<2>(dividend >> 16) });
            return self.exception(bus, 5, self.state.pc.wrapping_sub(2), 8);
        }
        let (answer, clocks) = if signed { alu::divide_signed(dividend, divisor) } else { alu::divide_unsigned(dividend, divisor) };
        self.idle(clocks - 4);
        match answer {
            Some((quotient, remainder)) => {
                self.state.r[register] = u32::from(remainder) << 16 | u32::from(quotient);
                self.flags_but_x(nz::<2>(u32::from(quotient)));
            }
            // The register's left alone. Motorola leaves N and Z undefined; the chip sets N.
            None => self.flags_but_x(N | V),
        }
        self.prefetch(bus)
    }

    fn check<B: Bus>(&mut self, bus: &mut B) -> Done {
        let bound = self.source::<B, 2>(bus)? as i16;
        let value = self.d(high_register(self.opcode)) as i16;
        self.flags_but_x(if value < 0 { N } else { 0 });
        // The chip takes the bound from the value and looks at that first, so a value far enough below 0 for the
        // subtraction to overflow is found as soon as one past the bound.
        let clocks = if value > bound || value < 0 && value.checked_sub(bound).is_none() {
            8
        } else if value < 0 {
            10
        } else {
            self.idle(6);
            return self.prefetch(bus);
        };
        self.exception(bus, 6, self.state.pc.wrapping_sub(2), clocks)
    }

    /// MOVEP: a register's bytes to or from every other byte of memory, the highest first.
    fn move_peripheral<B: Bus>(&mut self, bus: &mut B) -> Done {
        let register = high_register(self.opcode);
        let mut address = self.a(usize::from(self.opcode & 7)).wrapping_add(extend::<2>(u32::from(self.state.prefetch[1])));
        self.prefetch(bus)?;
        let long = self.opcode & 0x40 != 0;
        let bytes = if long { 4 } else { 2 };
        if self.opcode & 0x80 != 0 {
            for at in (0..bytes).rev() {
                let byte = (self.d(register) >> (at * 8)) as u8;
                self.write_byte(bus, address, byte, false)?;
                address = address.wrapping_add(2);
            }
        } else {
            let mut value = 0;
            for _ in 0..bytes {
                value = value << 8 | u32::from(self.read_byte(bus, address, self.data(), false)?);
                address = address.wrapping_add(2);
            }
            if long {
                self.state.r[register] = value;
            } else {
                self.set_d::<2>(register, value);
            }
        }
        self.prefetch(bus)
    }

    /// Where MOVEM starts, its list of registers already taken.
    #[inline(always)]
    fn block_address<B: Bus>(&mut self, bus: &mut B) -> Done<u32> {
        let (mode, register) = place(self.opcode);
        let address = match mode {
            2..=4 => self.a(register),
            _ => self.address(bus, mode, register)?,
        };
        self.shown_pc = self.state.pc;
        Ok(address)
    }

    fn registers_to_memory<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let mut list = self.number::<B, 2>(bus)?;
        let mut address = self.block_address(bus)?;
        let (mode, register) = place(self.opcode);
        if mode == 4 {
            // From A7 down to D0, each long word's low half first. The register itself goes out as it was.
            while list != 0 {
                let value = self.state.r[(15 - list.trailing_zeros() as usize) & 15];
                list &= list - 1;
                address = address.wrapping_sub(2);
                self.write_word(bus, address, value as u16)?;
                if SIZE == 4 {
                    address = address.wrapping_sub(2);
                    self.write_word(bus, address, (value >> 16) as u16)?;
                }
            }
            self.set_a(register, address);
        } else {
            while list != 0 {
                let value = self.state.r[list.trailing_zeros() as usize & 15];
                list &= list - 1;
                if SIZE == 4 {
                    self.write_long(bus, address, value)?;
                } else {
                    self.write_word(bus, address, value as u16)?;
                }
                address = address.wrapping_add(SIZE);
            }
        }
        self.prefetch(bus)
    }

    fn memory_to_registers<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let mut list = self.number::<B, 2>(bus)?;
        let mut address = self.block_address(bus)?;
        let (mode, register) = place(self.opcode);
        let function = if mode == PC_DISPLACED || mode == PC_INDEXED { self.program() } else { self.data() };
        while list != 0 {
            let to = list.trailing_zeros() as usize & 15;
            list &= list - 1;
            let value = self.read::<B, SIZE>(bus, address, function)?;
            self.state.r[to] = extend::<SIZE>(value);
            address = address.wrapping_add(SIZE);
        }
        // It reads a word more than it wants.
        self.read_word(bus, address, function)?;
        if mode == 3 {
            self.set_a(register, address);
        }
        self.prefetch(bus)
    }

    fn load_address<B: Bus>(&mut self, bus: &mut B) -> Done {
        let (mode, register) = place(self.opcode);
        let address = self.address(bus, mode, register)?;
        if mode == 6 || mode == PC_INDEXED {
            self.idle(2);
        }
        self.set_a(high_register(self.opcode), address);
        self.prefetch(bus)
    }

    fn push_address<B: Bus>(&mut self, bus: &mut B) -> Done {
        let (mode, register) = place(self.opcode);
        let address = self.address(bus, mode, register)?;
        if mode == 6 || mode == PC_INDEXED {
            self.idle(2);
        }
        if mode == SHORT || mode == LONG {
            self.push(bus, address)?;
            return self.prefetch(bus);
        }
        self.prefetch(bus)?;
        self.push(bus, address)
    }

    /// Where JMP and JSR go, and the address after the instruction. Nothing past it is fetched.
    #[inline(always)]
    fn jump_address<B: Bus>(&mut self, bus: &mut B) -> Done<(u32, u32)> {
        let (mode, register) = place(self.opcode);
        let (after, word) = (self.state.pc.wrapping_sub(2), self.state.prefetch[1]);
        let displacement = extend::<2>(u32::from(word));
        Ok(match mode {
            2 => (self.a(register), after),
            LONG => {
                self.prefetch(bus)?;
                (u32::from(word) << 16 | u32::from(self.state.prefetch[1]), after.wrapping_add(4))
            }
            6 | PC_INDEXED => {
                self.idle(6);
                (self.indexed(if mode == 6 { self.a(register) } else { after }, word), after.wrapping_add(2))
            }
            _ => {
                self.idle(2);
                let base = match mode {
                    5 => self.a(register),
                    PC_DISPLACED => after,
                    _ => 0,
                };
                (base.wrapping_add(displacement), after.wrapping_add(2))
            }
        })
    }

    /// Where a branch goes: by the byte in the opcode, or if that's 0 the word after it.
    #[inline(always)]
    fn target(&self) -> u32 {
        let short = extend::<1>(u32::from(self.opcode));
        let by = if short == 0 { extend::<2>(u32::from(self.state.prefetch[1])) } else { short };
        self.state.pc.wrapping_sub(2).wrapping_add(by)
    }

    fn branch<B: Bus>(&mut self, bus: &mut B) -> Done {
        if self.holds() {
            self.idle(2);
            self.shown_pc = self.state.pc.wrapping_sub(2);
            return self.jump(bus, self.target());
        }
        self.idle(4);
        if self.opcode as u8 == 0 {
            self.prefetch(bus)?;
        }
        self.prefetch(bus)
    }

    fn branch_to_subroutine<B: Bus>(&mut self, bus: &mut B) -> Done {
        let to = self.target();
        let back = self.state.pc.wrapping_sub(if self.opcode as u8 == 0 { 0 } else { 2 });
        self.idle(2);
        self.push(bus, back)?;
        self.shown_pc = to;
        self.jump(bus, to)
    }

    fn decrement_and_branch<B: Bus>(&mut self, bus: &mut B) -> Done {
        if self.holds() {
            self.idle(4);
            self.prefetch(bus)?;
            return self.prefetch(bus);
        }
        let register = usize::from(self.opcode & 7);
        let count = (self.d(register) as u16).wrapping_sub(1);
        let after = self.state.pc;
        self.idle(2);
        // It starts on the branch before it knows whether the count has run out.
        self.go_to(bus, self.state.pc.wrapping_sub(2).wrapping_add(extend::<2>(u32::from(self.state.prefetch[1]))))?;
        self.set_d::<2>(register, u32::from(count));
        if count == 0xFFFF {
            self.go_to(bus, after)?;
        }
        self.prefetch(bus)
    }

    fn set_if<B: Bus>(&mut self, bus: &mut B) -> Done {
        let holds = self.holds();
        let register = place(self.opcode).0 == 0;
        self.change::<B, 1>(bus, 0, |_, _| if holds { 0xFF } else { 0 })?;
        if register && holds {
            self.idle(2);
        }
        Ok(())
    }
}

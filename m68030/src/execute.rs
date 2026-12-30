//! The addressing modes, and every instruction but the rarer ones in `special`.
//!
//! The clocks given to `idle` are the manual's instruction-cache-case times less two for each access.

use super::alu::{self, Shift, extend, mask, nz};
use super::decode::{Bit, Kind, One, Size, Sum};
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
pub(super) use sized;

/// The addressing modes past the mode field's own seven, numbered on from them.
const SHORT: usize = 7;
const LONG: usize = 8;
const PC_DISPLACED: usize = 9;
const PC_INDEXED: usize = 10;
const NUMBER: usize = 11;

/// The clocks each mode takes besides its accesses: to fetch an operand, and just to work out an address. The full
/// index words add theirs in `full_index`.
const FETCH_CLOCKS: [u8; 16] = [0, 0, 1, 1, 2, 2, 4, 2, 2, 2, 4, 0, 0, 0, 0, 0];
const ADDRESS_CLOCKS: [u8; 16] = [0, 0, 2, 2, 2, 2, 4, 2, 4, 2, 4, 0, 0, 0, 0, 0];
const JUMP_CLOCKS: [u8; 16] = [0, 0, 2, 0, 0, 4, 6, 2, 2, 4, 6, 0, 0, 0, 0, 0];

/// The mode of an instruction's operand, and its register.
#[inline(always)]
pub(super) fn place(opcode: u16) -> (usize, usize) {
    let (mode, register) = (usize::from(opcode >> 3 & 7), usize::from(opcode & 7));
    (if mode < 7 { mode } else { 7 + register }, register)
}

#[inline(always)]
pub(super) fn high_register(opcode: u16) -> usize {
    usize::from(opcode >> 9 & 7)
}

/// How far (An)+ and -(An) step: a byte on the stack pointer takes a word, to keep it even.
#[inline(always)]
pub(super) fn stride<const SIZE: u32>(register: usize) -> u32 {
    if SIZE == 1 && register == 7 { 2 } else { SIZE }
}

/// A MOVEM's on the later processors, besides its first.
fn movem_clocks<B: Bus>(list: u32) -> u32 {
    list.count_ones().saturating_sub(u32::from(B::SIXTY))
}

impl Cpu {
    #[inline(always)]
    pub(super) fn d(&self, n: usize) -> u32 {
        self.state.r[n & 7]
    }

    #[inline(always)]
    pub(super) fn a(&self, n: usize) -> u32 {
        self.state.r[n & 7 | 8]
    }

    #[inline(always)]
    pub(super) fn set_a(&mut self, n: usize, value: u32) {
        self.state.r[n & 7 | 8] = value;
    }

    /// Changes an address register before the instruction's last access, keeping what it was in case of a fault.
    #[inline(always)]
    pub(super) fn step_a(&mut self, n: usize, value: u32) {
        let n = n & 7 | 8;
        self.undo[self.undone & 3] = (n as u8, self.state.r[n]);
        self.undone += 1;
        self.state.r[n] = value;
    }

    /// Changes a data register's low byte, word or all of it.
    #[inline(always)]
    pub(super) fn set_d<const SIZE: u32>(&mut self, n: usize, value: u32) {
        let to = &mut self.state.r[n & 7];
        *to = *to & !mask::<SIZE>() | value & mask::<SIZE>();
    }

    #[inline(always)]
    pub(super) fn x(&self) -> bool {
        self.state.sr & X != 0
    }

    /// All five flags.
    #[inline(always)]
    pub(super) fn flags(&mut self, flags: u16) {
        self.state.sr = self.state.sr & !0x1F | flags;
    }

    /// N, Z, V and C, X staying as it was.
    #[inline(always)]
    pub(super) fn flags_but_x(&mut self, flags: u16) {
        self.state.sr = self.state.sr & !0xF | flags & 0xF;
    }

    /// All five, but Z only ever cleared, so that it tells of a whole number done in several pieces.
    #[inline(always)]
    pub(super) fn flags_chained(&mut self, flags: u16) {
        self.state.sr = self.state.sr & (!0x1F | flags & Z) | flags & !Z;
    }

    pub(super) fn supervisor(&self) -> bool {
        self.state.sr & S != 0
    }

    /// An instruction that's never run: its exception's stack frame has its own address.
    #[cold]
    pub(super) fn refuse<B: Bus>(&mut self, bus: &mut B, vector: u8) -> Done {
        self.refused = true;
        self.idle::<B>(12);
        self.exception(bus, vector, self.start, Frame::Short)
    }

    /// An exception that's the instruction's own doing, with its address in the frame.
    #[cold]
    pub(super) fn trap<B: Bus>(&mut self, bus: &mut B, vector: u8) -> Done {
        self.idle::<B>(14);
        self.exception(bus, vector, self.state.pc, Frame::WithAddress(self.start))
    }

    // ---- Operands ----

    /// The number after the instruction, the size it asks for.
    #[inline(always)]
    pub(super) fn number<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done<u32> {
        if SIZE == 4 {
            return self.fetch_long(bus);
        }
        Ok(u32::from(self.fetch(bus)?) & mask::<SIZE>())
    }

    /// An address with an index: the brief word, or the 68020's full one.
    #[inline(always)]
    fn indexed<B: Bus>(&mut self, bus: &mut B, base: u32, function: u8) -> Done<u32> {
        let word = self.fetch(bus)?;
        if B::SIXTY {
            self.index_clocks(word);
        }
        let register = self.state.r[usize::from(word >> 12)];
        let index = if word & 0x800 != 0 { register } else { extend::<2>(register) } << (word >> 9 & 3);
        if word & 0x100 != 0 {
            return self.full_index(bus, word, base, index, function);
        }
        Ok(base.wrapping_add(index).wrapping_add(extend::<1>(u32::from(word))))
    }

    /// The full index word: a base displacement, either register left out, and an address read from memory with an
    /// outer displacement, the index added before or after it. Its reserved codes are taken as their nearest ones.
    #[inline(never)]
    fn full_index<B: Bus>(&mut self, bus: &mut B, word: u16, base: u32, index: u32, function: u8) -> Done<u32> {
        let base = if word & 0x80 != 0 { 0 } else { base };
        let index = if word & 0x40 != 0 { 0 } else { index };
        let by = self.displacement(bus, word >> 4 & 3)?;
        let base = base.wrapping_add(by);
        let after = word & 4 != 0;
        if word & 7 == 0 {
            return Ok(base.wrapping_add(index));
        }
        self.idle::<B>(2);
        if B::SIXTY {
            self.wait(2);
        }
        let at = if after { base } else { base.wrapping_add(index) };
        // The outer displacement comes from the program before the address is read.
        let outer = self.displacement(bus, word & 3)?;
        let address = self.read::<B, 4>(bus, at, function)?;
        Ok(address.wrapping_add(outer).wrapping_add(if after { index } else { 0 }))
    }

    /// A full index word's displacement: none, a word or a long word.
    fn displacement<B: Bus>(&mut self, bus: &mut B, size: u16) -> Done<u32> {
        match size {
            2 => {
                self.idle::<B>(2);
                Ok(extend::<2>(u32::from(self.fetch(bus)?)))
            }
            3 => {
                self.idle::<B>(6);
                self.fetch_long(bus)
            }
            _ => Ok(0),
        }
    }

    /// The address of an operand whose mode doesn't step a register.
    #[inline(always)]
    fn address<B: Bus>(&mut self, bus: &mut B, mode: usize, register: usize) -> Done<u32> {
        let pc = self.state.pc;
        match mode {
            2 => Ok(self.a(register)),
            5 => Ok(self.a(register).wrapping_add(extend::<2>(u32::from(self.fetch(bus)?)))),
            6 => self.indexed(bus, self.a(register), self.data()),
            SHORT => Ok(extend::<2>(u32::from(self.fetch(bus)?))),
            LONG => self.fetch_long(bus),
            PC_DISPLACED => Ok(pc.wrapping_add(extend::<2>(u32::from(self.fetch(bus)?)))),
            _ => self.indexed(bus, pc, self.program()),
        }
    }

    /// The address of any operand in memory, with (An)+ and -(An) stepping their register.
    #[inline(always)]
    pub(super) fn stepped<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, mode: usize, register: usize) -> Done<u32> {
        match mode {
            3 => {
                let address = self.a(register);
                self.step_a(register, address.wrapping_add(stride::<SIZE>(register)));
                Ok(address)
            }
            4 => {
                let address = self.a(register).wrapping_sub(stride::<SIZE>(register));
                self.step_a(register, address);
                Ok(address)
            }
            _ => self.address(bus, mode, register),
        }
    }

    /// Where an instruction's operand is, for one that works out its address before using it.
    #[inline(always)]
    pub(super) fn calculated<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done<u32> {
        let (mode, register) = place(self.opcode);
        self.idle::<B>(u32::from(ADDRESS_CLOCKS[mode & 15]));
        self.stepped::<B, SIZE>(bus, mode, register)
    }

    /// The address space a mode's operand is in: the program's, relative to the program counter.
    #[inline(always)]
    pub(super) fn space(&self, mode: usize) -> u8 {
        if mode == PC_DISPLACED || mode == PC_INDEXED { self.program() } else { self.data() }
    }

    /// An operand in memory: its address and what's there.
    #[inline(always)]
    fn operand<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, mode: usize, register: usize) -> Done<(u32, u32)> {
        self.idle::<B>(u32::from(FETCH_CLOCKS[mode & 15]));
        let address = self.stepped::<B, SIZE>(bus, mode, register)?;
        Ok((address, self.read::<B, SIZE>(bus, address, self.space(mode))?))
    }

    /// Any source operand at all.
    #[inline(always)]
    pub(super) fn source<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done<u32> {
        match place(self.opcode) {
            (0, register) => Ok(self.d(register) & mask::<SIZE>()),
            (1, register) => Ok(self.a(register) & mask::<SIZE>()),
            (NUMBER, _) => {
                self.idle::<B>(if SIZE == 4 { 4 } else { 2 });
                self.number::<B, SIZE>(bus)
            }
            (mode, register) => Ok(self.operand::<B, SIZE>(bus, mode, register)?.1),
        }
    }

    /// Reads an operand, works on it and puts the answer back, in a data register or in memory, with the clocks each
    /// takes.
    #[inline(always)]
    fn change<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, clocks: (u32, u32), work: impl FnOnce(&mut Cpu, u32) -> u32) -> Done {
        let (mode, register) = place(self.opcode);
        if mode == 0 {
            let answer = work(self, self.d(register) & mask::<SIZE>());
            self.set_d::<SIZE>(register, answer);
            self.idle::<B>(clocks.0);
            return Ok(());
        }
        let (address, value) = self.operand::<B, SIZE>(bus, mode, register)?;
        let answer = work(self, value);
        self.idle::<B>(clocks.1);
        self.write::<B, SIZE>(bus, address, answer, self.data())
    }

    /// Puts a value in a data register or in memory without reading what was there.
    #[inline(always)]
    fn store<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, clocks: (u32, u32), value: u32) -> Done {
        let (mode, register) = place(self.opcode);
        if mode == 0 {
            self.set_d::<SIZE>(register, value);
            self.idle::<B>(clocks.0);
            return Ok(());
        }
        let address = self.calculated::<B, SIZE>(bus)?;
        self.idle::<B>(clocks.1);
        self.write::<B, SIZE>(bus, address, value, self.data())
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

    /// Pushes a long word.
    #[inline(always)]
    fn push<B: Bus>(&mut self, bus: &mut B, value: u32) -> Done {
        let sp = self.state.r[15].wrapping_sub(4);
        self.write::<B, 4>(bus, sp, value, self.data())?;
        self.state.r[15] = sp;
        Ok(())
    }

    /// The condition in an opcode's bits 8 to 11.
    #[inline(always)]
    pub(super) fn holds(&self) -> bool {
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

    // ---- Instructions ----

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
                self.idle::<B>(2);
                Ok(())
            }
            Kind::ToRegister(sum, size) => sized!(size, self.sum_in_register(bus, sum)),
            Kind::ToPlace(sum, size) => sized!(size, self.sum_in_memory(bus, sum)),
            Kind::Immediate(sum, size) => sized!(size, self.immediate(bus, sum)),
            Kind::Quick { add, size } => sized!(size, self.quick(bus, add)),
            Kind::Address(sum, Size::L) => self.sum_in_address::<B, 4>(bus, sum),
            Kind::Address(sum, _) => self.sum_in_address::<B, 2>(bus, sum),
            Kind::Extended { add, size } => sized!(size, self.extended(bus, add)),
            Kind::Cmpm(size) => sized!(size, self.compare_memory(bus)),
            Kind::Clr(size) => {
                self.flags_but_x(Z);
                sized!(size, self.store(bus, (2, 1), 0))
            }
            Kind::One(what, size) => sized!(size, self.one(bus, what)),
            Kind::Tst(size) => sized!(size, self.test(bus)),
            Kind::Bcc => self.branch(bus),
            Kind::Bsr => {
                let to = self.target(bus)?;
                self.idle::<B>(4);
                if B::SIXTY {
                    self.branch_clocks(sixty::CALL, true, to < self.start);
                }
                self.push(bus, self.state.pc)?;
                self.jump(to);
                Ok(())
            }
            Kind::DBcc => self.decrement_and_branch(bus),
            Kind::Scc => {
                let value = if self.holds() { 0xFF } else { 0 };
                self.store::<B, 1>(bus, (4, 3), value)
            }
            Kind::Lea => {
                let address = self.calculated::<B, 4>(bus)?;
                self.set_a(high_register(self.opcode), address);
                self.idle::<B>(2);
                Ok(())
            }
            Kind::Pea => {
                let address = self.calculated::<B, 4>(bus)?;
                self.idle::<B>(2);
                self.push(bus, address)
            }
            Kind::Jmp | Kind::Jsr => {
                let (mode, register) = place(self.opcode);
                self.idle::<B>(u32::from(JUMP_CLOCKS[mode & 15]));
                let to = self.address(bus, mode, register)?;
                if B::SIXTY {
                    let known = matches!(mode, SHORT | LONG | PC_DISPLACED);
                    let clocks = match kind {
                        _ if !known => sixty::ANYWHERE,
                        Kind::Jsr => sixty::CALL,
                        _ => sixty::ALWAYS,
                    };
                    self.branch_clocks(clocks, true, to < self.start);
                }
                if kind == Kind::Jsr {
                    self.idle::<B>(2);
                    self.push(bus, self.state.pc)?;
                } else {
                    self.idle::<B>(4);
                }
                self.jump(to);
                Ok(())
            }
            Kind::Rts => {
                let sp = self.state.r[15];
                let back = self.read::<B, 4>(bus, sp, self.data())?;
                self.state.r[15] = sp.wrapping_add(4);
                self.idle::<B>(7);
                self.jump(back);
                Ok(())
            }
            Kind::Rtd => {
                let room = extend::<2>(u32::from(self.fetch(bus)?));
                let sp = self.state.r[15];
                let back = self.read::<B, 4>(bus, sp, self.data())?;
                self.state.r[15] = sp.wrapping_add(4).wrapping_add(room);
                self.idle::<B>(8);
                self.jump(back);
                Ok(())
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
            Kind::BitField(what) => self.bit_field(bus, what),
            Kind::ShiftRegister(shift, left, size) => match size {
                Size::B => self.shift_register::<B, 1>(shift, left),
                Size::W => self.shift_register::<B, 2>(shift, left),
                Size::L => self.shift_register::<B, 4>(shift, left),
            },
            Kind::ShiftMemory(shift, left) => {
                let clocks = if shift == Shift::Around || shift == Shift::Arithmetic && left { 4 } else { 2 };
                self.change::<B, 2>(bus, (0, clocks), |cpu, value| {
                    let (answer, flags) = alu::shift::<2>(shift, left, value, 1, cpu.x());
                    cpu.flags(flags);
                    answer
                })
            }
            Kind::MulU | Kind::MulS => {
                let source = self.source::<B, 2>(bus)?;
                let register = high_register(self.opcode);
                let other = self.d(register) & 0xFFFF;
                let answer = if kind == Kind::MulS { extend::<2>(source).wrapping_mul(extend::<2>(other)) } else { source * other };
                self.state.r[register] = answer;
                self.flags_but_x(nz::<4>(answer));
                self.idle::<B>(28);
                Ok(())
            }
            Kind::DivU | Kind::DivS => self.divide(bus, kind == Kind::DivS),
            Kind::MulLong => self.multiply_long(bus),
            Kind::DivLong => self.divide_long(bus),
            Kind::Decimal { add } => self.decimal(bus, add),
            Kind::Nbcd => self.change::<B, 1>(bus, (6, 4), |cpu, value| {
                let (answer, flags) = alu::sub_decimal(0, value as u8, cpu.x());
                cpu.flags_chained(flags);
                u32::from(answer)
            }),
            Kind::Pack => self.pack(bus),
            Kind::Unpk => self.unpack(bus),
            Kind::Tas => {
                let (mode, register) = place(self.opcode);
                if mode == 0 {
                    let value = self.d(register);
                    self.flags_but_x(nz::<1>(value));
                    self.set_d::<1>(register, value | 0x80);
                    self.idle::<B>(4);
                    return Ok(());
                }
                let address = self.calculated::<B, 1>(bus)?;
                let value = self.read_locked::<B, 1>(bus, address)?;
                self.flags_but_x(nz::<1>(value));
                self.idle::<B>(8);
                self.write_locked::<B, 1>(bus, address, value | 0x80)
            }
            Kind::Cas(size) => sized!(size, self.compare_and_swap(bus)),
            Kind::MoveP | Kind::Bounds(_) | Kind::Cas2(_) if B::SIXTY && !self.card_does_it(bus) => self.refuse(bus, sixty::NOT_HERE),
            Kind::Cas2(Size::W) => self.compare_and_swap_two::<B, 2>(bus),
            Kind::Cas2(_) => self.compare_and_swap_two::<B, 4>(bus),
            Kind::Chk(Size::L) => self.check::<B, 4>(bus),
            Kind::Chk(_) => self.check::<B, 2>(bus),
            Kind::Bounds(size) => sized!(size, self.bounds(bus)),
            Kind::MoveP => self.move_peripheral(bus),
            Kind::Exg => {
                let (a, b) = (high_register(self.opcode), usize::from(self.opcode & 15));
                // Opmode 01000 is two data registers, 01001 two address registers and 10001 one of each.
                let a = if self.opcode & 0xF8 == 0x48 { a | 8 } else { a };
                self.state.r.swap(a, b);
                self.idle::<B>(4);
                Ok(())
            }
            Kind::Swap => {
                let register = usize::from(self.opcode & 7);
                let value = self.d(register).rotate_left(16);
                self.state.r[register] = value;
                self.flags_but_x(nz::<4>(value));
                self.idle::<B>(4);
                Ok(())
            }
            Kind::Ext(size) => {
                let register = usize::from(self.opcode & 7);
                let value = self.d(register);
                if size == Size::W {
                    let value = extend::<1>(value);
                    self.set_d::<2>(register, value);
                    self.flags_but_x(nz::<2>(value));
                } else {
                    let value = if size == Size::B { extend::<1>(value) } else { extend::<2>(value) };
                    self.state.r[register] = value;
                    self.flags_but_x(nz::<4>(value));
                }
                self.idle::<B>(4);
                Ok(())
            }
            Kind::Link(size) => {
                let register = usize::from(self.opcode & 7);
                let room = if size == Size::L { self.fetch_long(bus)? } else { extend::<2>(u32::from(self.fetch(bus)?)) };
                // LINK A7 pushes the stack pointer as it was before.
                self.push(bus, self.a(register))?;
                let frame = self.state.r[15];
                self.set_a(register, frame);
                self.state.r[15] = frame.wrapping_add(room);
                self.idle::<B>(if size == Size::L { 4 } else { 2 });
                Ok(())
            }
            Kind::Unlk => {
                let register = usize::from(self.opcode & 7);
                let frame = self.a(register);
                let old = self.read::<B, 4>(bus, frame, self.data())?;
                self.state.r[15] = frame.wrapping_add(4);
                self.set_a(register, old);
                self.idle::<B>(3);
                Ok(())
            }
            Kind::Nop => {
                self.idle::<B>(2);
                Ok(())
            }
            Kind::MoveFromCcr => self.store::<B, 2>(bus, (4, 2), u32::from(self.state.sr & 0x1F)),
            Kind::MoveToCcr => {
                let value = self.source::<B, 2>(bus)?;
                self.flags(value as u16 & 0x1F);
                self.idle::<B>(4);
                self.flowed = true;
                Ok(())
            }
            Kind::TrapV => {
                if self.state.sr & V != 0 {
                    return self.trap(bus, 7);
                }
                self.idle::<B>(4);
                Ok(())
            }
            Kind::TrapCc => {
                match self.opcode & 7 {
                    2 => _ = self.fetch(bus)?,
                    3 => _ = self.fetch_long(bus)?,
                    _ => {}
                }
                if self.holds() {
                    return self.trap(bus, 7);
                }
                // No operand, a word or a long word.
                self.idle::<B>([4, 0, 6, 8][usize::from(self.opcode & 3)]);
                Ok(())
            }
            Kind::Trap => {
                self.idle::<B>(12);
                self.exception(bus, 32 + (self.opcode & 15) as u8, self.state.pc, Frame::Short)
            }
            Kind::LogicStatus { what, whole } => self.logic_status(bus, what, whole),
            Kind::Rtr => {
                let sp = self.state.r[15];
                let status = self.read::<B, 2>(bus, sp, self.data())?;
                let back = self.read::<B, 4>(bus, sp.wrapping_add(2), self.data())?;
                self.state.r[15] = sp.wrapping_add(6);
                self.flags(status as u16 & 0x1F);
                self.idle::<B>(8);
                self.jump(back);
                Ok(())
            }
            Kind::MoveFromSr
            | Kind::MoveToSr
            | Kind::MoveToUsp
            | Kind::MoveFromUsp
            | Kind::MoveC
            | Kind::MoveS(_)
            | Kind::Reset
            | Kind::Stop
            | Kind::Rte => {
                if !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                self.privileged(bus, kind)
            }
            Kind::Mmu if B::FORTY || self.state.model == Model::Ec020 => self.refuse(bus, 11),
            Kind::Mmu => self.mmu(bus),
            Kind::Illegal => self.refuse(bus, 4),
            Kind::LineA => self.refuse(bus, 10),
            Kind::Float => self.float(bus),
            Kind::LineF if B::FORTY => self.forty_line_f(bus),
            Kind::LineF => self.refuse(bus, 11),
        }
    }

    /// MOVE from SR: only here because `store` is.
    pub(super) fn store_status<B: Bus>(&mut self, bus: &mut B) -> Done {
        self.store::<B, 2>(bus, (4, 2), u32::from(self.state.sr))
    }

    fn move_data<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let value = self.source::<B, SIZE>(bus)?;
        self.flags_but_x(nz::<SIZE>(value));
        let register = high_register(self.opcode);
        let mode = usize::from(self.opcode >> 6 & 7);
        let mode = if mode < 7 { mode } else { 7 + register };
        if mode == 0 {
            self.set_d::<SIZE>(register, value);
            self.idle::<B>(2);
            return Ok(());
        }
        self.idle::<B>([2, 2, 2, 2, 2, 2, 4, 2, 4][mode.min(8)]);
        let address = self.stepped::<B, SIZE>(bus, mode, register)?;
        self.write::<B, SIZE>(bus, address, value, self.data())
    }

    fn move_address<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let value = self.source::<B, SIZE>(bus)?;
        self.set_a(high_register(self.opcode), extend::<SIZE>(value));
        self.idle::<B>(2);
        Ok(())
    }

    fn sum_in_register<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = self.source::<B, SIZE>(bus)?;
        let register = high_register(self.opcode);
        let answer = self.sum::<SIZE>(sum, self.d(register) & mask::<SIZE>(), from);
        self.set_d::<SIZE>(register, answer);
        self.idle::<B>(2);
        Ok(())
    }

    fn sum_in_memory<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = self.d(high_register(self.opcode)) & mask::<SIZE>();
        self.change::<B, SIZE>(bus, (2, 1), |cpu, to| cpu.sum::<SIZE>(sum, to, from))
    }

    fn immediate<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = self.number::<B, SIZE>(bus)?;
        self.idle::<B>(if SIZE == 4 { 4 } else { 2 });
        if sum != Sum::Cmp {
            return self.change::<B, SIZE>(bus, (2, 1), |cpu, to| cpu.sum::<SIZE>(sum, to, from));
        }
        let to = self.source::<B, SIZE>(bus)?;
        self.sum::<SIZE>(sum, to, from);
        self.idle::<B>(2);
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
            self.idle::<B>(2);
            return Ok(());
        }
        let sum = if add { Sum::Add } else { Sum::Sub };
        self.change::<B, SIZE>(bus, (2, 1), |cpu, to| cpu.sum::<SIZE>(sum, to, number))
    }

    fn sum_in_address<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, sum: Sum) -> Done {
        let from = extend::<SIZE>(self.source::<B, SIZE>(bus)?);
        let register = high_register(self.opcode);
        let to = self.a(register);
        if sum == Sum::Cmp {
            self.sum::<4>(sum, to, from);
        } else {
            self.set_a(register, if sum == Sum::Add { to.wrapping_add(from) } else { to.wrapping_sub(from) });
        }
        self.idle::<B>(if SIZE == 4 && sum != Sum::Cmp { 2 } else { 4 });
        Ok(())
    }

    /// Two operands at -(Ay) and -(Ax), the second's address with them.
    #[inline(always)]
    fn two_before<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done<(u32, u32, u32)> {
        let from = self.stepped::<B, SIZE>(bus, 4, usize::from(self.opcode & 7))?;
        let from = self.read::<B, SIZE>(bus, from, self.data())?;
        let address = self.stepped::<B, SIZE>(bus, 4, high_register(self.opcode))?;
        Ok((from, self.read::<B, SIZE>(bus, address, self.data())?, address))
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
            self.idle::<B>(2);
            return Ok(());
        }
        let (from, to, address) = self.two_before::<B, SIZE>(bus)?;
        let answer = work(self, to, from);
        self.idle::<B>(3);
        self.write::<B, SIZE>(bus, address, answer, self.data())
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
            self.idle::<B>(4);
            return Ok(());
        }
        let (from, to, address) = self.two_before::<B, 1>(bus)?;
        let answer = work(self, to, from);
        self.idle::<B>(7);
        self.write::<B, 1>(bus, address, answer, self.data())
    }

    fn compare_memory<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let from = self.stepped::<B, SIZE>(bus, 3, usize::from(self.opcode & 7))?;
        let from = self.read::<B, SIZE>(bus, from, self.data())?;
        let to = self.stepped::<B, SIZE>(bus, 3, high_register(self.opcode))?;
        let to = self.read::<B, SIZE>(bus, to, self.data())?;
        self.sum::<SIZE>(Sum::Cmp, to, from);
        self.idle::<B>(4);
        Ok(())
    }

    fn one<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, what: One) -> Done {
        self.change::<B, SIZE>(bus, (2, 1), |cpu, value| match what {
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
        self.idle::<B>(2);
        Ok(())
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
            self.state.r[register] = work(self, self.d(register), 1 << (number & 31));
            self.idle::<B>(if what == Bit::Test { 4 } else { 6 });
            return Ok(());
        }
        let bit = 1 << (number & 7);
        if what == Bit::Test {
            let value = self.source::<B, 1>(bus)?;
            work(self, value, bit);
            self.idle::<B>(4);
            return Ok(());
        }
        self.change::<B, 1>(bus, (0, 4), |cpu, value| work(cpu, value, bit))
    }

    fn shift_register<B: Bus, const SIZE: u32>(&mut self, shift: Shift, left: bool) -> Done {
        let by = high_register(self.opcode);
        let by_register = self.opcode & 0x20 != 0;
        let count = match (by_register, by) {
            (true, _) => self.d(by) & 63,
            (false, 0) => 8,
            (false, n) => n as u32,
        };
        let register = usize::from(self.opcode & 7);
        let (answer, flags) = alu::shift::<SIZE>(shift, left, self.d(register) & mask::<SIZE>(), count, self.x());
        self.set_d::<SIZE>(register, answer);
        self.flags(flags);
        // The barrel shifter takes the same for any count that's no more than the operand's bits.
        let far = count > SIZE * 8;
        let clocks = match (shift, by_register) {
            (Shift::ThroughX, _) => 12,
            (Shift::Around, _) => 6,
            (Shift::Arithmetic, _) if left => 6,
            (Shift::Arithmetic, true) if far => 8,
            (_, true) if far => 6,
            _ => 4,
        };
        self.idle::<B>(clocks + if by_register && shift != Shift::ThroughX { 2 } else { 0 });
        Ok(())
    }

    /// The registers go into memory without being read back, so nothing's changed if a fault stops it.
    fn registers_to_memory<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let mut list = self.number::<B, 2>(bus)?;
        let (mode, register) = place(self.opcode);
        self.idle::<B>(4);
        if B::FORTY {
            self.doing.whole = true;
            self.doing.several = true;
            self.wait(movem_clocks::<B>(list));
        }
        if mode == 4 {
            // From A7 down to D0. The register itself goes out as it was less one step, unlike the 68000's.
            let mut address = self.a(register);
            let itself = address.wrapping_sub(SIZE);
            while list != 0 {
                let from = (15 - list.trailing_zeros() as usize) & 15;
                list &= list - 1;
                let value = if from == register | 8 { itself } else { self.state.r[from] };
                address = address.wrapping_sub(SIZE);
                self.write::<B, SIZE>(bus, address, value, self.data())?;
            }
            self.set_a(register, address);
            return Ok(());
        }
        let mut address = self.calculated::<B, SIZE>(bus)?;
        while list != 0 {
            let value = self.state.r[list.trailing_zeros() as usize & 15];
            list &= list - 1;
            self.write::<B, SIZE>(bus, address, value, self.data())?;
            address = address.wrapping_add(SIZE);
        }
        Ok(())
    }

    /// Everything's read before any register changes, in case a fault stops it.
    fn memory_to_registers<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let list = self.number::<B, 2>(bus)?;
        let (mode, register) = place(self.opcode);
        let mut address = if mode == 3 { self.a(register) } else { self.calculated::<B, SIZE>(bus)? };
        let function = self.space(mode);
        let mut registers = self.state.r;
        let mut left = list;
        while left != 0 {
            let to = left.trailing_zeros() as usize & 15;
            left &= left - 1;
            registers[to] = extend::<SIZE>(self.read::<B, SIZE>(bus, address, function)?);
            address = address.wrapping_add(SIZE);
        }
        self.state.r = registers;
        if B::FORTY {
            self.wait(movem_clocks::<B>(list));
        }
        if mode == 3 {
            self.set_a(register, address);
        }
        self.idle::<B>(8 + 2 * list.count_ones());
        Ok(())
    }

    /// Where a branch goes: by the byte in the opcode, or if that's 0 the word after it, or if it's $FF the long word
    /// after it.
    #[inline(always)]
    fn target<B: Bus>(&mut self, bus: &mut B) -> Done<u32> {
        let from = self.state.pc;
        Ok(from.wrapping_add(match self.opcode as u8 {
            0 => extend::<2>(u32::from(self.fetch(bus)?)),
            0xFF => self.fetch_long(bus)?,
            short => extend::<1>(u32::from(short)),
        }))
    }

    #[inline(always)]
    fn branch<B: Bus>(&mut self, bus: &mut B) -> Done {
        if self.holds() {
            let to = self.target(bus)?;
            self.idle::<B>(6);
            if B::SIXTY {
                let clocks = if self.opcode & 0xF00 == 0 { sixty::ALWAYS } else { sixty::BRANCH };
                self.branch_clocks(clocks, true, to < self.start);
            }
            self.jump(to);
            return Ok(());
        }
        if B::SIXTY {
            self.not_taken_clocks(bus)?;
        }
        // One that isn't taken steps over its displacement.
        let (length, clocks) = match self.opcode as u8 {
            0 => (2, 6),
            0xFF => (4, 6),
            _ => (0, 4),
        };
        self.state.pc = self.state.pc.wrapping_add(length);
        self.idle::<B>(clocks);
        if B::FORTY && !B::SIXTY {
            self.wait(1);
        }
        Ok(())
    }

    #[inline(always)]
    fn decrement_and_branch<B: Bus>(&mut self, bus: &mut B) -> Done {
        let from = self.state.pc;
        if self.holds() {
            self.state.pc = from.wrapping_add(2);
            self.idle::<B>(6);
            if B::SIXTY {
                self.branch_clocks(sixty::COUNT, false, true);
            }
            return Ok(());
        }
        let by = extend::<2>(u32::from(self.fetch(bus)?));
        let register = usize::from(self.opcode & 7);
        let count = self.d(register).wrapping_sub(1);
        self.set_d::<2>(register, count);
        if B::SIXTY {
            let clocks = if self.opcode & 0xF00 == 0x100 { sixty::COUNT_ALWAYS } else { sixty::COUNT };
            self.branch_clocks(clocks, count & 0xFFFF != 0xFFFF, by >> 31 != 0);
        }
        if count & 0xFFFF == 0xFFFF {
            self.idle::<B>(10);
        } else {
            self.idle::<B>(6);
            self.jump(from.wrapping_add(by));
        }
        Ok(())
    }
}

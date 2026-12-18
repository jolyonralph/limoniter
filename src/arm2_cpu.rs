//! The ARM2 (Acorn's VL86C010), the processor of the Acorn Archimedes, for the one built into Limoniter (see
//! `arc_machine`). It's the 26-bit ARM: the program counter and the processor's status share R15, there are four
//! modes (user, FIQ, IRQ and supervisor) with their own copies of some registers, and no instruction looks at
//! memory but the loads and stores.
//!
//! Written from the VL86C010's data sheet, its instruction timings and its words on the odd corners (R15 as each
//! operand, the base register in a block transfer's list, the user bank's `^`) included. The three-stage pipeline
//! is kept as it is in the chip: an instruction runs while the one two further on is fetched, so a program that
//! changes the memory just ahead of itself sees what it would have seen.
//!
//! The machine around it is a `Bus`, which is told of each memory cycle and of whether it follows on from the last
//! (an S cycle) or not (an N cycle), as the chip's own SEQ pin tells the memory controller.

/// The flags and the two interrupt masks, where R15 has them.
pub const N: u32 = 1 << 31;
pub const Z: u32 = 1 << 30;
pub const C: u32 = 1 << 29;
pub const V: u32 = 1 << 28;
pub const I: u32 = 1 << 27;
pub const F: u32 = 1 << 26;
/// The program counter's bits of R15: a word's address in 64 megabytes.
pub const PC_BITS: u32 = 0x03FF_FFFC;
/// The status bits of R15: the flags, the masks and the mode.
pub const PSR_BITS: u32 = !PC_BITS;
const FLAGS: u32 = N | Z | C | V;

pub const USER: u32 = 0;
pub const FIQ: u32 = 1;
pub const IRQ: u32 = 2;
pub const SVC: u32 = 3;

/// The memory and the devices, as the processor sees them. Every address is 26 bits; `sequential` says the cycle
/// carries on from the last one, and `user` that the access is made with user mode's rights.
pub trait Bus {
    /// An instruction's word; None is the memory controller's abort.
    fn fetch(&mut self, address: u32, sequential: bool, user: bool) -> Option<u32>;
    /// A whole word from the aligned address this is in, or the one byte, for a load.
    fn load(&mut self, address: u32, byte: bool, sequential: bool, user: bool) -> Option<u32>;
    /// A word, or a byte (already copied to all four byte lanes, as the chip drives them); false is an abort.
    fn store(&mut self, address: u32, value: u32, byte: bool, sequential: bool, user: bool) -> bool;
    /// Cycles the processor spends without the memory.
    fn internal(&mut self, cycles: u32);
    fn irq(&self) -> bool;
    fn fiq(&self) -> bool;
}

/// An instruction in the pipeline: its word, or None if fetching it was aborted.
type Fetched = Option<u32>;

#[derive(Clone, Debug)]
pub struct Arm2 {
    /// The registers of the mode it's in. R15 isn't here: see `pc` and `psr`.
    pub r: [u32; 15],
    /// The address of the next instruction to run.
    pub pc: u32,
    /// The flags, the masks and the mode, as in R15.
    pub psr: u32,
    /// The registers of the modes it isn't in: R8 to R14 of user mode and of FIQ, R13 and R14 of IRQ and supervisor.
    user_bank: [u32; 7],
    fiq_bank: [u32; 7],
    irq_bank: [u32; 2],
    svc_bank: [u32; 2],
    pipe: [Fetched; 2],
    /// Whether the next fetch carries on from the last memory cycle.
    sequential: bool,
    /// Set when an instruction has put a new address in the program counter, so the pipeline starts again.
    jumped: bool,
    /// Instructions run, for the debugger and the tests.
    pub instructions: u64,
}

/// Which conditions hold for each setting of the four flags: bit `cond` of entry NZCV.
const PASSES: [u16; 16] = {
    let mut table = [0u16; 16];
    let mut flags = 0;
    while flags < 16 {
        let (n, z, c, v) = (flags & 8 != 0, flags & 4 != 0, flags & 2 != 0, flags & 1 != 0);
        let holds = [z, !z, c, !c, n, !n, v, !v, c && !z, !c || z, n == v, n != v, !z && n == v, z || n != v, true, false];
        let mut cond = 0;
        while cond < 16 {
            if holds[cond] {
                table[flags] |= 1 << cond;
            }
            cond += 1;
        }
        flags += 1;
    }
    table
};

/// The multiplier's cycles: two bits of Rs each, until none are left to do. The data sheet puts it as m cycles for
/// a number from 2^(2m-3) to 2^(2m-1)-1, one for 0 and 1, and never more than sixteen.
pub fn multiply_cycles(rs: u32) -> u32 {
    ((32 - rs.leading_zeros()) / 2 + 1).min(16)
}

impl Default for Arm2 {
    fn default() -> Arm2 {
        Arm2 { r: [0; 15], pc: 0, psr: SVC | I | F, user_bank: [0; 7], fiq_bank: [0; 7], irq_bank: [0; 2], svc_bank: [0; 2], pipe: [None; 2], sequential: false, jumped: true, instructions: 0 }
    }
}

impl Arm2 {
    /// A reset: supervisor mode with both interrupts masked, and on to address 0.
    pub fn reset(&mut self) {
        let r15 = self.r15();
        self.enter_mode(SVC);
        self.r[14] = r15;
        self.psr |= I | F;
        self.pc = 0;
        self.jumped = true;
    }

    /// The program counter and the status as R15 holds them together, for the instruction about to run.
    pub fn r15(&self) -> u32 {
        (self.pc & PC_BITS) | self.psr
    }

    pub fn mode(&self) -> u32 {
        self.psr & 3
    }

    /// Goes on at an address, as the debugger or a test asks.
    pub fn jump(&mut self, address: u32) {
        self.pc = address & PC_BITS;
        self.jumped = true;
    }

    /// Changes mode, putting this one's own registers away and bringing the other's out.
    fn enter_mode(&mut self, mode: u32) {
        let old = self.psr & 3;
        if old == mode {
            return;
        }
        self.psr = (self.psr & !3) | mode;
        if old == FIQ {
            self.fiq_bank.copy_from_slice(&self.r[8..15]);
            self.r[8..15].copy_from_slice(&self.user_bank);
        } else {
            let (r13, r14) = (self.r[13], self.r[14]);
            match old {
                USER => self.user_bank[5..].copy_from_slice(&[r13, r14]),
                IRQ => self.irq_bank = [r13, r14],
                _ => self.svc_bank = [r13, r14],
            }
        }
        // Here R8 to R12 are the ones user, IRQ and supervisor mode share, whatever mode it was.
        match mode {
            FIQ => {
                self.user_bank[..5].copy_from_slice(&self.r[8..13]);
                self.r[8..15].copy_from_slice(&self.fiq_bank);
            }
            USER => self.r[13..15].copy_from_slice(&self.user_bank[5..]),
            IRQ => self.r[13..15].copy_from_slice(&self.irq_bank),
            _ => self.r[13..15].copy_from_slice(&self.svc_bank),
        }
    }

    /// Writes the status as R15's does: in user mode the flags alone can change.
    fn write_psr(&mut self, value: u32) {
        if self.psr & 3 == USER {
            self.psr = (self.psr & !FLAGS) | (value & FLAGS);
        } else {
            self.enter_mode(value & 3);
            self.psr = value & PSR_BITS;
        }
    }

    /// A register of user mode's, whichever mode it's in, for a block transfer's `^`.
    fn user_register(&self, n: usize) -> u32 {
        match (self.psr & 3, n) {
            (FIQ, 8..=14) => self.user_bank[n - 8],
            (IRQ | SVC, 13 | 14) => self.user_bank[n - 8],
            _ => self.r[n],
        }
    }

    fn set_user_register(&mut self, n: usize, value: u32) {
        match (self.psr & 3, n) {
            (FIQ, 8..=14) => self.user_bank[n - 8] = value,
            (IRQ | SVC, 13 | 14) => self.user_bank[n - 8] = value,
            _ => self.r[n] = value,
        }
    }

    /// A mode's own register, for the debugger: what R8 to R14 hold in a mode it may not be in.
    #[cfg(test)]
    pub fn banked(&self, mode: u32, n: usize) -> u32 {
        let now = self.psr & 3;
        if n < 8 || mode == now || (n < 13 && mode != FIQ && now != FIQ) {
            return self.r[n];
        }
        match (mode, n) {
            (FIQ, _) => self.fiq_bank[n - 8],
            (_, 8..=12) | (USER, _) => self.user_bank[n - 8],
            (IRQ, _) => self.irq_bank[n - 13],
            _ => self.svc_bank[n - 13],
        }
    }

    /// Goes through one of the exception vectors: into its mode with the address to come back to, and the status as
    /// it was, in that mode's R14.
    fn exception(&mut self, vector: u32, mode: u32, mask: u32, back: u32) {
        let link = (back & PC_BITS) | self.psr;
        self.enter_mode(mode);
        self.r[14] = link;
        self.psr |= mask;
        self.pc = vector;
        self.jumped = true;
    }

    fn refill<B: Bus>(&mut self, bus: &mut B) {
        let user = self.psr & 3 == USER;
        self.pc &= PC_BITS;
        self.pipe[0] = bus.fetch(self.pc, false, user);
        self.pipe[1] = bus.fetch((self.pc + 4) & PC_BITS, true, user);
        self.sequential = true;
        self.jumped = false;
    }

    /// A register as an instruction's first operand (Rn, or Rs): R15 is the program counter alone, `ahead` bytes on.
    #[inline(always)]
    fn operand(&self, n: u32, ahead: u32) -> u32 {
        if n == 15 { self.pc.wrapping_add(ahead) & PC_BITS } else { self.r[n as usize] }
    }

    /// A register as Rm, or as stored: R15 comes with the status in it.
    #[inline(always)]
    fn operand_with_psr(&self, n: u32, ahead: u32) -> u32 {
        if n == 15 { (self.pc.wrapping_add(ahead) & PC_BITS) | self.psr } else { self.r[n as usize] }
    }

    /// Runs one instruction, or takes an exception that's waiting.
    pub fn step<B: Bus>(&mut self, bus: &mut B) {
        if self.jumped {
            self.refill(bus);
        }
        self.run_one(bus);
        if self.jumped {
            self.refill(bus);
        }
    }

    fn run_one<B: Bus>(&mut self, bus: &mut B) {
        if bus.fiq() && self.psr & F == 0 {
            // The instruction being fetched while the exception is taken is thrown away, but its cycle isn't.
            self.waste_fetch(bus);
            self.exception(0x1C, FIQ, I | F, self.pc + 4);
            return;
        }
        if bus.irq() && self.psr & I == 0 {
            self.waste_fetch(bus);
            self.exception(0x18, IRQ, I, self.pc + 4);
            return;
        }
        let now = self.pipe[0];
        self.pipe[0] = self.pipe[1];
        self.pipe[1] = bus.fetch(self.pc.wrapping_add(8) & PC_BITS, self.sequential, self.psr & 3 == USER);
        self.sequential = true;
        self.instructions += 1;
        let Some(word) = now else {
            self.exception(0x0C, SVC, I, self.pc + 4);
            return;
        };
        if PASSES[(self.psr >> 28) as usize] & (1 << (word >> 28)) != 0 {
            match (word >> 25) & 7 {
                0 if word & 0x90 == 0x90 && word & 0x0100_0000 != 0 => self.undefined(bus),
                0 if word & 0xF0 == 0x90 => self.multiply(word, bus),
                0 | 1 => self.data_processing(word, bus),
                3 if word & 0x10 != 0 => self.undefined(bus),
                2 | 3 => self.single_transfer(word, bus),
                4 => self.block_transfer(word, bus),
                5 => {
                    // The offset counts from the instruction two on, the one being fetched.
                    if word & (1 << 24) != 0 {
                        self.r[14] = ((self.pc + 4) & PC_BITS) | self.psr;
                    }
                    let offset = ((word << 8) as i32 >> 6) as u32;
                    self.jump(self.pc.wrapping_add(8).wrapping_add(offset));
                }
                7 if word & (1 << 24) != 0 => self.exception(0x08, SVC, I, self.pc + 4),
                // A coprocessor's instructions: there's none to take them, so software does, through this vector.
                _ => self.undefined(bus),
            }
        }
        if !self.jumped {
            self.pc = (self.pc + 4) & PC_BITS;
        }
    }

    fn waste_fetch<B: Bus>(&mut self, bus: &mut B) {
        let _ = bus.fetch(self.pc.wrapping_add(8) & PC_BITS, self.sequential, self.psr & 3 == USER);
    }

    fn undefined<B: Bus>(&mut self, bus: &mut B) {
        // It's offered to the coprocessors first, for a cycle.
        bus.internal(1);
        self.exception(0x04, SVC, I, self.pc + 4);
    }

    fn data_processing<B: Bus>(&mut self, word: u32, bus: &mut B) {
        let carry = self.psr & C != 0;
        let mut shifter_carry = carry;
        let mut ahead = 8;
        let op2 = if word & (1 << 25) != 0 {
            let rotate = (word >> 7) & 30;
            let value = (word & 0xFF).rotate_right(rotate);
            if rotate != 0 {
                shifter_carry = value & N != 0;
            }
            value
        } else {
            let kind = (word >> 5) & 3;
            if word & 0x10 == 0 {
                let rm = self.operand_with_psr(word & 15, 8);
                let amount = (word >> 7) & 31;
                shift_immediate(rm, kind, amount, &mut shifter_carry)
            } else {
                // Shifted by a register: it's read in a cycle of its own, by the end of which R15 has moved on.
                bus.internal(1);
                let amount = self.operand((word >> 8) & 15, 8) & 0xFF;
                ahead = 12;
                let rm = self.operand_with_psr(word & 15, 12);
                shift_register(rm, kind, amount, &mut shifter_carry)
            }
        };
        let rn = self.operand((word >> 16) & 15, ahead);
        let opcode = (word >> 21) & 15;
        let carry_in = u32::from(carry);
        let mut overflow = self.psr & V != 0;
        let mut carry_out = shifter_carry;
        let mut add = |a: u32, b: u32, c: u32| {
            let (sum, first) = a.overflowing_add(b);
            let (sum, second) = sum.overflowing_add(c);
            carry_out = first || second;
            overflow = (a ^ sum) & (b ^ sum) & N != 0;
            sum
        };
        let result = match opcode {
            0 | 8 => rn & op2,
            1 | 9 => rn ^ op2,
            2 | 10 => add(rn, !op2, 1),
            3 => add(op2, !rn, 1),
            4 | 11 => add(rn, op2, 0),
            5 => add(rn, op2, carry_in),
            6 => add(rn, !op2, carry_in),
            7 => add(op2, !rn, carry_in),
            12 => rn | op2,
            13 => op2,
            14 => rn & !op2,
            _ => !op2,
        };
        let rd = (word >> 12) & 15;
        let writes = opcode & 12 != 8;
        if writes {
            if rd == 15 {
                self.jump(result);
            } else {
                self.r[rd as usize] = result;
            }
        }
        if word & (1 << 20) != 0 {
            if rd == 15 {
                // With S, R15 takes the status from the result too (MOVS PC,R14), and TEQP and its kin only that.
                self.write_psr(result);
            } else {
                self.psr = (self.psr & !FLAGS) | (result & N) | if result == 0 { Z } else { 0 } | if carry_out { C } else { 0 } | if overflow { V } else { 0 };
            }
        }
    }

    fn multiply<B: Bus>(&mut self, word: u32, bus: &mut B) {
        let (rd, rn, rs, rm) = ((word >> 16) & 15, (word >> 12) & 15, (word >> 8) & 15, word & 15);
        let multiplier = self.operand(rs, 8);
        bus.internal(multiply_cycles(multiplier));
        let start = if word & (1 << 21) != 0 { self.operand_with_psr(rn, 8) } else { 0 };
        let result = if rd == rm && rd != 15 {
            // The data sheet warns against Rd and Rm being the same register: the chip builds the answer up in Rd,
            // so it's multiplying by the answer so far. MUL makes 0; MLA is worked out as the chip's steps go.
            let mut rd_so_far = start;
            let mut carry = 0;
            for step in 0..multiply_cycles(multiplier) {
                let pair = ((multiplier >> (2 * step)) & 3) + carry;
                let addend = rd_so_far << (2 * step);
                carry = u32::from(pair >= 2);
                rd_so_far = match pair {
                    0 | 4 => rd_so_far,
                    1 => rd_so_far.wrapping_add(addend),
                    2 => rd_so_far.wrapping_sub(addend << 1),
                    _ => rd_so_far.wrapping_sub(addend),
                };
            }
            rd_so_far
        } else {
            self.operand_with_psr(rm, 12).wrapping_mul(multiplier).wrapping_add(start)
        };
        if rd != 15 {
            self.r[rd as usize] = result;
        }
        if word & (1 << 20) != 0 {
            // Carry is whatever the shifter left in it, which the data sheet calls meaningless: it's left alone.
            self.psr = (self.psr & !(N | Z)) | (result & N) | if result == 0 { Z } else { 0 };
        }
    }

    /// An address past the 26 bits there are.
    fn address_exception(&mut self) {
        self.exception(0x14, SVC, I, self.pc + 8);
    }

    fn data_abort(&mut self) {
        self.exception(0x10, SVC, I, self.pc + 8);
    }

    fn single_transfer<B: Bus>(&mut self, word: u32, bus: &mut B) {
        let (rn, rd) = ((word >> 16) & 15, (word >> 12) & 15);
        let offset = if word & (1 << 25) == 0 { word & 0xFFF } else { shift_immediate(self.operand_with_psr(word & 15, 8), (word >> 5) & 3, (word >> 7) & 31, &mut (self.psr & C != 0)) };
        let base = self.operand(rn, 8);
        let moved = if word & (1 << 23) != 0 { base.wrapping_add(offset) } else { base.wrapping_sub(offset) };
        let (pre, byte, write_back, load) = (word & (1 << 24) != 0, word & (1 << 22) != 0, word & (1 << 21) != 0, word & (1 << 20) != 0);
        let address = if pre { moved } else { base };
        // With the base changed afterwards, W means the access is made with user mode's rights (LDRT and STRT).
        let user = self.psr & 3 == USER || (!pre && write_back);
        let legal = address & !0x03FF_FFFF == 0;
        if load {
            // Out of the 26 bits, the cycle still passes.
            let value = if legal {
                bus.load(address, byte, false, user)
            } else {
                bus.internal(1);
                None
            };
            bus.internal(1);
            let Some(value) = value else {
                return if legal { self.data_abort() } else { self.address_exception() };
            };
            if (!pre || write_back) && rn != 15 {
                self.r[rn as usize] = moved;
            }
            // A word from an address that isn't a whole word's comes rotated, its addressed byte at the bottom.
            let value = if byte { value & 0xFF } else { value.rotate_right((address & 3) * 8) };
            if rd == 15 {
                self.jump(value);
            } else {
                self.r[rd as usize] = value;
            }
        } else {
            let value = self.operand_with_psr(rd, 12);
            let value = if byte { (value & 0xFF) * 0x0101_0101 } else { value };
            self.sequential = false;
            let done = if legal {
                bus.store(address, value, byte, false, user)
            } else {
                bus.internal(1);
                false
            };
            if !done {
                return if legal { self.data_abort() } else { self.address_exception() };
            }
            if (!pre || write_back) && rn != 15 {
                self.r[rn as usize] = moved;
            }
        }
    }

    fn block_transfer<B: Bus>(&mut self, word: u32, bus: &mut B) {
        let rn = (word >> 16) & 15;
        let (pre, up, hat, write_back, load) = (word & (1 << 24) != 0, word & (1 << 23) != 0, word & (1 << 22) != 0, word & (1 << 21) != 0, word & (1 << 20) != 0);
        let list = word & 0xFFFF;
        let size = list.count_ones() * 4;
        // As a block transfer's base R15 has its status in it, unlike a single one's.
        let base = self.operand_with_psr(rn, 8);
        let (start, end) = match (up, pre) {
            (true, false) => (base, base.wrapping_add(size)),
            (true, true) => (base.wrapping_add(4), base.wrapping_add(size)),
            (false, true) => (base.wrapping_sub(size), base.wrapping_sub(size)),
            (false, false) => (base.wrapping_sub(size).wrapping_add(4), base.wrapping_sub(size)),
        };
        // Only the first address is checked against the 26 bits: one that runs off the end comes round to 0.
        let legal = start & !0x03FF_FFFF == 0;
        let user = self.psr & 3 == USER;
        // With ^ the registers are user mode's, unless it's a load with R15, when ^ brings back the status.
        let user_bank = hat && !(load && list & 0x8000 != 0);
        let mut address = start;
        let mut sequential = false;
        let mut aborted = false;
        // The base that's changed is this mode's own, even when ^ has the registers going from or to user mode's:
        // Acorn's floating point emulator takes its registers back off the supervisor's stack with LDMFD R13!,{..}^.
        let write_the_base = |cpu: &mut Arm2| {
            if write_back && rn != 15 {
                cpu.r[rn as usize] = end;
            }
        };
        if list == 0 {
            // The data sheet doesn't say what an empty list does; here its cycle passes and nothing moves.
            bus.internal(1);
            self.sequential = false;
            return;
        }
        if load {
            // The base is changed before anything comes in, so a base that's loaded keeps what was loaded.
            write_the_base(self);
            let kept = if rn == 15 { 0 } else { self.r[rn as usize] };
            let mut left = list;
            while left != 0 {
                let n = left.trailing_zeros();
                left &= left - 1;
                let value = if legal {
                    bus.load(address & PC_BITS, false, sequential, user)
                } else {
                    bus.internal(1);
                    None
                };
                address = address.wrapping_add(4);
                sequential = true;
                match value {
                    // After an abort the registers stay as they were, though the transfer runs its length.
                    Some(value) if !aborted => {
                        if n == 15 {
                            self.jump(value);
                            if hat {
                                // The registers before it have gone to this mode's: R15 is always the last.
                                self.write_psr(value);
                            }
                        } else if user_bank {
                            self.set_user_register(n as usize, value);
                        } else {
                            self.r[n as usize] = value;
                        }
                    }
                    Some(_) => {}
                    None => aborted = true,
                }
            }
            bus.internal(1);
            if aborted && rn != 15 && list & (1 << rn) != 0 && !user_bank {
                self.r[rn as usize] = kept;
            }
        } else {
            let mut left = list;
            while left != 0 {
                let n = left.trailing_zeros();
                left &= left - 1;
                let value = if n == 15 {
                    self.operand_with_psr(15, 12)
                } else if user_bank {
                    self.user_register(n as usize)
                } else {
                    self.r[n as usize]
                };
                if legal {
                    aborted |= !bus.store(address & PC_BITS, value, false, sequential, user);
                } else {
                    bus.internal(1);
                }
                // The base is changed in the cycle the first register goes out: first in the list, it's stored as it
                // was, and further on, as it will be.
                if !sequential {
                    write_the_base(self);
                }
                address = address.wrapping_add(4);
                sequential = true;
            }
            self.sequential = false;
        }
        if !legal {
            self.address_exception();
        } else if aborted {
            self.data_abort();
        }
    }
}

/// A shift by a number in the instruction, where 0 stands for the shifts by 32 and for RRX.
#[inline(always)]
fn shift_immediate(value: u32, kind: u32, amount: u32, carry: &mut bool) -> u32 {
    if amount == 0 {
        return match kind {
            0 => value,
            1 => {
                *carry = value & N != 0;
                0
            }
            2 => {
                *carry = value & N != 0;
                (value as i32 >> 31) as u32
            }
            _ => {
                let old = u32::from(*carry) << 31;
                *carry = value & 1 != 0;
                (value >> 1) | old
            }
        };
    }
    if kind == 0 {
        *carry = value & (1 << (32 - amount)) != 0;
        return value << amount;
    }
    *carry = value & (1 << (amount - 1)) != 0;
    match kind {
        1 => value >> amount,
        2 => (value as i32 >> amount) as u32,
        _ => value.rotate_right(amount),
    }
}

/// A shift by a register's bottom byte: 0 is no shift at all, and 32 and over run everything out.
fn shift_register(value: u32, kind: u32, amount: u32, carry: &mut bool) -> u32 {
    match (kind, amount) {
        (_, 0) => value,
        (_, 1..=31) => shift_immediate(value, kind, amount, carry),
        (0, _) => {
            *carry = amount == 32 && value & 1 != 0;
            0
        }
        (1, _) => {
            *carry = amount == 32 && value & N != 0;
            0
        }
        (2, _) => {
            *carry = value & N != 0;
            (value as i32 >> 31) as u32
        }
        _ => {
            let amount = amount & 31;
            *carry = value & (1 << ((amount + 31) & 31)) != 0;
            value.rotate_right(amount)
        }
    }
}

#[cfg(test)]
mod tests;

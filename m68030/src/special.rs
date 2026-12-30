//! The rarer instructions: multiplying and dividing, bit fields, compare and swap, bounds, the supervisor's own, and
//! the MMU's.

use super::alu::{self, extend, mask, nz};
use super::decode::{Field, Kind, Size, Sum};
use super::execute::{high_register, place, sized, stride};
use super::*;

/// The registers an extension word names: a data register in each of these fields.
pub(super) fn data_register(word: u16, at: u16) -> usize {
    usize::from(word >> at & 7)
}

impl Cpu {
    // ---- Arithmetic ----

    pub(super) fn divide<B: Bus>(&mut self, bus: &mut B, signed: bool) -> Done {
        let divisor = self.source::<B, 2>(bus)?;
        let register = high_register(self.opcode);
        let dividend = self.d(register);
        self.state.sr &= !(C | V);
        if divisor == 0 {
            return self.trap(bus, 5);
        }
        self.idle::<B>(if signed { 56 } else { 44 });
        let answer = if signed {
            let (a, b) = (i64::from(dividend as i32), i64::from(divisor as u16 as i16));
            i16::try_from(a / b).ok().map(|quotient| (quotient as u16, (a % b) as u16))
        } else {
            u16::try_from(dividend / divisor).ok().map(|quotient| (quotient, (dividend % divisor) as u16))
        };
        match answer {
            Some((quotient, remainder)) => {
                self.state.r[register] = u32::from(remainder) << 16 | u32::from(quotient);
                self.flags_but_x(nz::<2>(u32::from(quotient)));
            }
            // The register's left alone. Motorola leaves N and Z undefined; here they stay as they were.
            None => self.state.sr |= V,
        }
        Ok(())
    }

    /// MULU.L and MULS.L, with an answer of 32 or 64 bits.
    pub(super) fn multiply_long<B: Bus>(&mut self, bus: &mut B) -> Done {
        let word = self.fetch(bus)?;
        if B::SIXTY && word & 0x400 != 0 && !self.card_does_it(bus) {
            // Nothing of 64 bits is the chip's own.
            return self.refuse(bus, sixty::NOT_HERE);
        }
        let by = self.source::<B, 4>(bus)?;
        let (low, high) = (data_register(word, 12), data_register(word, 0));
        let signed = word & 0x800 != 0;
        let other = self.d(low);
        let answer = if signed { (i64::from(by as i32) * i64::from(other as i32)) as u64 } else { u64::from(by) * u64::from(other) };
        self.idle::<B>(44);
        if word & 0x400 != 0 {
            self.state.r[high] = (answer >> 32) as u32;
            self.state.r[low] = answer as u32;
            let zero = if answer == 0 { Z } else { 0 };
            self.flags_but_x(zero | nz::<4>((answer >> 32) as u32) & N);
            return Ok(());
        }
        self.state.r[low] = answer as u32;
        let fits = if signed { answer as i64 == i64::from(answer as i32) } else { answer >> 32 == 0 };
        self.flags_but_x(nz::<4>(answer as u32) | if fits { 0 } else { V });
        Ok(())
    }

    /// DIVU.L, DIVS.L, DIVUL.L and DIVSL.L: 64 or 32 bits by 32.
    pub(super) fn divide_long<B: Bus>(&mut self, bus: &mut B) -> Done {
        let word = self.fetch(bus)?;
        if B::SIXTY && word & 0x400 != 0 && !self.card_does_it(bus) {
            // Nothing of 64 bits is the chip's own.
            return self.refuse(bus, sixty::NOT_HERE);
        }
        let by = self.source::<B, 4>(bus)?;
        let (low, high) = (data_register(word, 12), data_register(word, 0));
        let (signed, wide) = (word & 0x800 != 0, word & 0x400 != 0);
        self.state.sr &= !(C | V);
        if by == 0 {
            return self.trap(bus, 5);
        }
        self.idle::<B>(if signed { 90 } else { 78 });
        let upper = match (wide, signed) {
            (true, _) => self.d(high),
            (false, true) => (self.d(low) as i32 >> 31) as u32,
            (false, false) => 0,
        };
        let dividend = u64::from(upper) << 32 | u64::from(self.d(low));
        let answer = if signed {
            // The one division that doesn't fit 64 bits doesn't fit 32 either.
            let (a, b) = (dividend as i64, i64::from(by as i32));
            a.checked_div(b).and_then(|q| i32::try_from(q).ok()).map(|q| (q as u32, (a % b) as u32))
        } else {
            u32::try_from(dividend / u64::from(by)).ok().map(|q| (q, (dividend % u64::from(by)) as u32))
        };
        match answer {
            Some((quotient, remainder)) => {
                // With one register for both, it's the quotient that stays.
                self.state.r[high] = remainder;
                self.state.r[low] = quotient;
                self.flags_but_x(nz::<4>(quotient));
            }
            None => self.state.sr |= V,
        }
        Ok(())
    }

    /// PACK: two bytes' low digits into one byte, after a number's added to them.
    pub(super) fn pack<B: Bus>(&mut self, bus: &mut B) -> Done {
        let adjust = u32::from(self.fetch(bus)?);
        let (from, to) = (usize::from(self.opcode & 7), high_register(self.opcode));
        let packed = |value: u32| {
            let value = value.wrapping_add(adjust);
            value >> 4 & 0xF0 | value & 0xF
        };
        if self.opcode & 8 == 0 {
            self.set_d::<1>(to, packed(self.d(from)));
            self.idle::<B>(6);
            return Ok(());
        }
        let at = self.a(from).wrapping_sub(2);
        self.step_a(from, at);
        let value = self.read::<B, 2>(bus, at, self.data())?;
        let at = self.a(to).wrapping_sub(stride::<1>(to));
        self.step_a(to, at);
        self.idle::<B>(7);
        self.write::<B, 1>(bus, at, packed(value), self.data())
    }

    /// UNPK: a byte's two digits into the low digits of two bytes, and a number added to them.
    pub(super) fn unpack<B: Bus>(&mut self, bus: &mut B) -> Done {
        let adjust = u32::from(self.fetch(bus)?);
        let (from, to) = (usize::from(self.opcode & 7), high_register(self.opcode));
        let unpacked = |value: u32| ((value & 0xF0) << 4 | value & 0xF).wrapping_add(adjust);
        if self.opcode & 8 == 0 {
            self.set_d::<2>(to, unpacked(self.d(from)));
            self.idle::<B>(8);
            return Ok(());
        }
        let at = self.a(from).wrapping_sub(stride::<1>(from));
        self.step_a(from, at);
        let value = self.read::<B, 1>(bus, at, self.data())?;
        let at = self.a(to).wrapping_sub(2);
        self.step_a(to, at);
        self.idle::<B>(7);
        self.write::<B, 2>(bus, at, unpacked(value), self.data())
    }

    // ---- Checks ----

    pub(super) fn check<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let bound = extend::<SIZE>(self.source::<B, SIZE>(bus)?) as i32;
        let value = extend::<SIZE>(self.d(high_register(self.opcode))) as i32;
        self.idle::<B>(8);
        // Motorola leaves Z, V and C undefined, and N too when it doesn't trap. Here they're cleared.
        self.flags_but_x(if value < 0 { N } else { 0 });
        if value < 0 || value > bound { self.trap(bus, 6) } else { Ok(()) }
    }

    /// CHK2 and CMP2: whether a register is between two bounds in memory. They're signed or unsigned, whichever makes
    /// the lower bound the lower.
    pub(super) fn bounds<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let word = self.fetch(bus)?;
        let (mode, _) = place(self.opcode);
        let address = self.calculated::<B, SIZE>(bus)?;
        let function = self.space(mode);
        let lower = self.read::<B, SIZE>(bus, address, function)?;
        let upper = self.read::<B, SIZE>(bus, address.wrapping_add(SIZE), function)?;
        let register = usize::from(word >> 12);
        let value = self.state.r[register];
        // An address register is compared whole, with the bounds' signs carried up.
        let (lower, upper, value, all) = if register > 7 {
            (extend::<SIZE>(lower), extend::<SIZE>(upper), value, !0)
        } else {
            (lower, upper, value & mask::<SIZE>(), mask::<SIZE>())
        };
        // Counting up from the lower bound round to the upper one is right for both kinds.
        let outside = value.wrapping_sub(lower) & all > upper.wrapping_sub(lower) & all;
        let equal = value == lower || value == upper;
        // N and V are undefined. Here they stay as they were.
        self.state.sr = self.state.sr & !(Z | C) | if equal { Z } else { 0 } | if outside { C } else { 0 };
        self.idle::<B>(14);
        if outside && word & 0x800 != 0 { self.trap(bus, 6) } else { Ok(()) }
    }

    pub(super) fn compare_and_swap<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let word = self.fetch(bus)?;
        let address = self.calculated::<B, SIZE>(bus)?;
        if B::SIXTY && address & (SIZE - 1) != 0 && !self.card_does_it(bus) {
            self.undo();
            return self.refuse(bus, sixty::NOT_HERE);
        }
        let (update, compare) = (data_register(word, 6), data_register(word, 0));
        let there = self.read_locked::<B, SIZE>(bus, address)?;
        let flags = alu::sub::<SIZE>(there, self.d(compare) & mask::<SIZE>(), false).1;
        self.flags_but_x(flags);
        self.idle::<B>(9);
        if flags & Z != 0 {
            return self.write_locked::<B, SIZE>(bus, address, self.d(update));
        }
        self.set_d::<SIZE>(compare, there);
        Ok(())
    }

    pub(super) fn compare_and_swap_two<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let words = [self.fetch(bus)?, self.fetch(bus)?];
        let addresses = words.map(|word| self.state.r[usize::from(word >> 12)]);
        let mut there = [0; 2];
        for (value, address) in there.iter_mut().zip(addresses) {
            *value = self.read_locked::<B, SIZE>(bus, address)?;
        }
        let compare = |cpu: &Cpu, n: usize| alu::sub::<SIZE>(there[n], cpu.d(data_register(words[n], 0)) & mask::<SIZE>(), false).1;
        let mut flags = compare(self, 0);
        if flags & Z != 0 {
            flags = compare(self, 1);
        }
        self.flags_but_x(flags);
        self.idle::<B>(16);
        if flags & Z != 0 {
            for n in 0..2 {
                self.write_locked::<B, SIZE>(bus, addresses[n], self.d(data_register(words[n], 6)))?;
            }
            return Ok(());
        }
        // With one register for both, it gets the first.
        for n in [1, 0] {
            self.set_d::<SIZE>(data_register(words[n], 0), there[n]);
        }
        Ok(())
    }

    // ---- Moves ----

    /// MOVEP: a register's bytes to or from every other byte of memory, the highest first.
    pub(super) fn move_peripheral<B: Bus>(&mut self, bus: &mut B) -> Done {
        let register = high_register(self.opcode);
        let by = extend::<2>(u32::from(self.fetch(bus)?));
        let mut address = self.a(usize::from(self.opcode & 7)).wrapping_add(by);
        let long = self.opcode & 0x40 != 0;
        let bytes = if long { 4 } else { 2 };
        self.idle::<B>(6);
        if self.opcode & 0x80 != 0 {
            for at in (0..bytes).rev() {
                self.write::<B, 1>(bus, address, self.d(register) >> (at * 8), self.data())?;
                address = address.wrapping_add(2);
            }
            return Ok(());
        }
        let mut value = 0;
        for _ in 0..bytes {
            value = value << 8 | self.read::<B, 1>(bus, address, self.data())?;
            address = address.wrapping_add(2);
        }
        if long {
            self.state.r[register] = value;
        } else {
            self.set_d::<2>(register, value);
        }
        Ok(())
    }

    /// The bit field instructions. A field is up to 32 bits from any bit of a register, going round its end, or of
    /// memory, where it can be in five bytes.
    pub(super) fn bit_field<B: Bus>(&mut self, bus: &mut B, what: Field) -> Done {
        let word = self.fetch(bus)?;
        let offset = if word & 0x800 != 0 { self.d(data_register(word, 6)) } else { u32::from(word >> 6 & 31) };
        let width = if word & 0x20 != 0 { self.d(data_register(word, 0)) } else { u32::from(word) };
        let width = (width.wrapping_sub(1) & 31) + 1;
        let all = !0u32 >> (32 - width);
        let register = data_register(word, 12);
        let (mode, place) = place(self.opcode);
        let writes = matches!(what, Field::Change | Field::Clear | Field::Set | Field::Insert);
        // The field, and what's needed to put it back.
        let (field, address, bytes, around, up) = if mode == 0 {
            let turned = self.d(place).rotate_left(offset & 31);
            (turned >> (32 - width), 0, 0, u64::from(turned), 32 - width)
        } else {
            let address = self.calculated::<B, 1>(bus)?.wrapping_add((offset as i32 >> 3) as u32);
            let bytes = ((offset & 7) + width).div_ceil(8);
            let function = self.space(mode);
            let mut around = u64::from(match bytes {
                1 => self.read::<B, 1>(bus, address, function)?,
                2 => self.read::<B, 2>(bus, address, function)?,
                3 => self.read::<B, 2>(bus, address, function)? << 8 | self.read::<B, 1>(bus, address.wrapping_add(2), function)?,
                _ => self.read::<B, 4>(bus, address, function)?,
            });
            if bytes == 5 {
                around = around << 8 | u64::from(self.read::<B, 1>(bus, address.wrapping_add(4), function)?);
            }
            let up = bytes * 8 - (offset & 7) - width;
            ((around >> up) as u32 & all, address, bytes, around, up)
        };
        let new = match what {
            Field::Change => !field & all,
            Field::Clear => 0,
            Field::Set => all,
            Field::Insert => self.d(register) & all,
            _ => field,
        };
        // The flags are the field's as it was, but for BFINS the new one's.
        let seen = if what == Field::Insert { new } else { field };
        self.flags_but_x(nz::<4>(seen << (32 - width)));
        match what {
            Field::ExtractUnsigned => self.state.r[register] = field,
            Field::ExtractSigned => self.state.r[register] = ((field << (32 - width)) as i32 >> (32 - width)) as u32,
            Field::FindFirst => self.state.r[register] = offset.wrapping_add((field << (32 - width)).leading_zeros().min(width)),
            _ => {}
        }
        // The clocks in a register, in memory, and in five bytes of it.
        let clocks = match what {
            Field::Test => [8, 8, 10],
            Field::ExtractUnsigned | Field::ExtractSigned => [10, 10, 14],
            Field::FindFirst => [20, 20, 24],
            Field::Insert => [12, 8, 10],
            Field::Change | Field::Clear | Field::Set => [14, 10, 14],
        };
        self.idle::<B>(clocks[usize::from(mode != 0) + usize::from(bytes == 5)]);
        if B::SIXTY && bytes == 5 {
            self.wait(if matches!(what, Field::Change | Field::Clear | Field::Set) { 4 } else { 2 });
        }
        if !writes {
            return Ok(());
        }
        let around = around & !(u64::from(all) << up) | u64::from(new) << up;
        if mode == 0 {
            self.state.r[place] = (around as u32).rotate_right(offset & 31);
            return Ok(());
        }
        let function = self.data();
        match bytes {
            1 => self.write::<B, 1>(bus, address, around as u32, function),
            2 => self.write::<B, 2>(bus, address, around as u32, function),
            3 => {
                self.write::<B, 2>(bus, address, (around >> 8) as u32, function)?;
                self.write::<B, 1>(bus, address.wrapping_add(2), around as u32, function)
            }
            4 => self.write::<B, 4>(bus, address, around as u32, function),
            _ => {
                self.write::<B, 4>(bus, address, (around >> 8) as u32, function)?;
                self.write::<B, 1>(bus, address.wrapping_add(4), around as u32, function)
            }
        }
    }

    // ---- The supervisor's ----

    /// ORI, ANDI and EORI to the condition codes or the whole status register.
    pub(super) fn logic_status<B: Bus>(&mut self, bus: &mut B, what: Sum, whole: bool) -> Done {
        if whole && !self.supervisor() {
            return self.refuse(bus, 8);
        }
        let number = self.fetch(bus)?;
        let sr = self.state.sr;
        let changed = match what {
            Sum::Or => sr | number,
            Sum::And => sr & number,
            _ => sr ^ number,
        };
        self.state.set_sr(if whole { changed } else { sr & !0x1F | changed & 0x1F });
        self.idle::<B>(12);
        self.flowed = true;
        Ok(())
    }

    /// The instructions only supervisor mode may run, once it's been seen to be in it.
    pub(super) fn privileged<B: Bus>(&mut self, bus: &mut B, kind: Kind) -> Done {
        let register = usize::from(self.opcode & 7);
        match kind {
            Kind::MoveFromSr => return self.store_status(bus),
            Kind::MoveToSr => {
                let value = self.source::<B, 2>(bus)?;
                self.state.set_sr(value as u16);
                self.idle::<B>(8);
                self.flowed = true;
            }
            Kind::MoveToUsp => {
                self.state.usp = self.a(register);
                self.idle::<B>(4);
            }
            Kind::MoveFromUsp => {
                self.set_a(register, self.state.usp);
                self.idle::<B>(4);
            }
            Kind::MoveC => return self.move_control(bus),
            Kind::MoveS(size) => return sized!(size, self.move_space(bus)),
            Kind::Reset => {
                self.card_restarts(bus);
                bus.reset_devices(self.state.clock);
                self.idle::<B>(518);
            }
            Kind::Stop => {
                let sr = self.fetch(bus)?;
                self.state.set_sr(sr);
                self.state.stopped = true;
                self.idle::<B>(8);
                self.flowed = true;
            }
            _ => return self.return_from_exception(bus),
        }
        Ok(())
    }

    fn move_control<B: Bus>(&mut self, bus: &mut B) -> Done {
        let word = self.fetch(bus)?;
        if B::SIXTY && let Some(there) = self.sixty_control(word) {
            return if there { Ok(()) } else { self.refuse(bus, 4) };
        }
        if B::FORTY && let Some(there) = self.forty_control(word) {
            return if there { Ok(()) } else { self.refuse(bus, 4) };
        }
        let register = usize::from(word >> 12);
        let s = &mut self.state;
        if self.opcode & 1 == 0 {
            let value = match word & 0xFFF {
                0x000 => s.sfc,
                0x001 => s.dfc,
                0x002 => s.cacr,
                0x800 => s.usp,
                0x801 => s.vbr,
                0x802 => s.caar,
                0x803 => s.master_sp(),
                0x804 => s.interrupt_sp(),
                _ => return self.refuse(bus, 4),
            };
            s.r[register] = value;
            self.idle::<B>(6);
            return Ok(());
        }
        let value = s.r[register];
        let mut clocks = 6;
        match word & 0xFFF {
            0x000 | 0x001 => {
                *(if word & 1 == 0 { &mut s.sfc } else { &mut s.dfc }) = value & 7;
                clocks = 12;
            }
            0x002 => {
                s.set_cacr(value);
                clocks = 12;
            }
            0x800 => s.usp = value,
            0x801 => s.vbr = value,
            0x802 => s.caar = value,
            // Whichever of these is in use is A7.
            0x803 if s.sr & M != 0 => s.r[15] = value,
            0x803 => s.msp = value,
            0x804 if s.sr & M == 0 => s.r[15] = value,
            0x804 => s.isp = value,
            _ => return self.refuse(bus, 4),
        }
        self.idle::<B>(clocks);
        Ok(())
    }

    /// MOVES: a move to or from the address space that DFC or SFC holds.
    fn move_space<B: Bus, const SIZE: u32>(&mut self, bus: &mut B) -> Done {
        let word = self.fetch(bus)?;
        let register = usize::from(word >> 12);
        let value = self.state.r[register];
        let address = self.calculated::<B, SIZE>(bus)?;
        if word & 0x800 != 0 {
            self.idle::<B>(3);
            return self.write::<B, SIZE>(bus, address, value, self.state.dfc as u8);
        }
        let value = self.read::<B, SIZE>(bus, address, self.state.sfc as u8)?;
        self.idle::<B>(5);
        if register > 7 {
            self.state.r[register] = extend::<SIZE>(value);
        } else {
            self.set_d::<SIZE>(register, value);
        }
        Ok(())
    }

    /// RTE, which goes by the frame's format. After a throwaway frame it starts again on whichever stack that frame's
    /// status register has in use.
    fn return_from_exception<B: Bus>(&mut self, bus: &mut B) -> Done {
        // More throwaway frames than this in a row are taken a few at a time, by running the instruction again.
        for _ in 0..4 {
            let sp = self.state.r[15];
            let low = self.read::<B, 4>(bus, sp.wrapping_add(4), SUPERVISOR_DATA)?;
            let length = match low >> 12 & 15 {
                1 if !B::SIXTY => 8,
                0 => 8,
                2 => 12,
                3 if B::FORTY => 12,
                4 if B::FORTY => 16,
                7 if B::FORTY && !B::SIXTY => 60,
                9 if !B::FORTY => 20,
                0xA if !B::FORTY => 32,
                0xB if !B::FORTY => 92,
                _ => {
                    self.idle::<B>(12);
                    return self.exception(bus, 14, self.start, Frame::Short);
                }
            };
            let high = self.read::<B, 4>(bus, sp, SUPERVISOR_DATA)?;
            let (sr, pc) = ((high >> 16) as u16, high << 16 | low >> 16);
            if length == 92 {
                self.take_repair(bus, sp, pc)?;
            }
            let status = if length == 60 { self.read::<B, 4>(bus, sp.wrapping_add(12), SUPERVISOR_DATA)? >> 16 } else { 0 };
            if status != 0 {
                self.forty_return(bus, sp, pc, status)?;
            }
            self.step_a(7, sp.wrapping_add(length));
            self.state.set_sr(sr);
            if low >> 12 & 15 == 1 {
                self.idle::<B>(8);
                continue;
            }
            self.idle::<B>(if length > 20 { 26 } else { 14 });
            self.jump(pc);
            return Ok(());
        }
        self.jump(self.start);
        Ok(())
    }

    /// What a long fault frame says about its data access. With the rerun bit still set, the instruction just makes
    /// it again; cleared, the handler has made it, and a read's value is in the frame.
    fn take_repair<B: Bus>(&mut self, bus: &mut B, sp: u32, pc: u32) -> Done {
        let status = self.read::<B, 4>(bus, sp.wrapping_add(8), SUPERVISOR_DATA)?;
        if status >> 16 != 1 || status & 0x100 != 0 {
            return Ok(());
        }
        let address = self.read::<B, 4>(bus, sp.wrapping_add(0x10), SUPERVISOR_DATA)?;
        let data = self.read::<B, 4>(bus, sp.wrapping_add(0x2C), SUPERVISOR_DATA)?;
        let s = &mut self.state;
        if s.repaired_pc != pc {
            s.repairs = 0;
        }
        s.repaired_pc = pc;
        // An instruction with more of these than there's room for loses the oldest.
        if usize::from(s.repairs) == s.repaired.len() {
            s.repaired.rotate_left(1);
            s.repairs -= 1;
        }
        s.repaired[usize::from(s.repairs)] = Repaired { address, write: status & 0x40 == 0, data };
        s.repairs += 1;
        Ok(())
    }

    // ---- Coprocessor 0 ----

    /// The MMU's instructions, on a chip without one. What they do here is our choice. In user mode they're line F
    /// exceptions. In supervisor mode PMOVE stores and reads back the MMU's registers, which change nothing, and
    /// PFLUSH, PLOAD and PTEST do nothing but step over their words. A form that the 68030 hasn't got is a line F
    /// exception too.
    pub(super) fn mmu<B: Bus>(&mut self, bus: &mut B) -> Done {
        if self.state.model == Model::M68030 {
            return self.managed(bus);
        }
        if !self.supervisor() {
            return self.refuse(bus, 11);
        }
        let word = self.fetch(bus)?;
        let (mode, _) = place(self.opcode);
        let has_address = matches!(mode, 2 | 5..=8);
        let register = word >> 10 & 7;
        match (word >> 13, register) {
            // PFLUSHA, and PFLUSH by function code: neither has an operand.
            (1, 1 | 4) => {
                self.idle::<B>(12);
                return Ok(());
            }
            // PLOAD, PFLUSH with an address, and PTEST.
            (1, 0 | 6) | (4, _) if has_address => {
                self.calculated::<B, 4>(bus)?;
                self.idle::<B>(12);
                return Ok(());
            }
            (0, 2 | 3) | (2, 0 | 2 | 3) | (3, 0) if has_address => {}
            _ => return self.refuse(bus, 11),
        }
        let address = self.calculated::<B, 4>(bus)?;
        let function = self.data();
        let to_memory = word & 0x200 != 0;
        self.idle::<B>(8);
        if word >> 13 == 3 {
            if to_memory {
                return self.write::<B, 2>(bus, address, u32::from(self.state.mmu.mmusr), function);
            }
            self.state.mmu.mmusr = self.read::<B, 2>(bus, address, function)? as u16;
            return Ok(());
        }
        let mmu = &mut self.state.mmu;
        if word >> 13 == 2 && register != 0 {
            // The root pointers are two long words.
            if to_memory {
                let value = if register == 2 { mmu.srp } else { mmu.crp };
                self.write::<B, 4>(bus, address, (value >> 32) as u32, function)?;
                return self.write::<B, 4>(bus, address.wrapping_add(4), value as u32, function);
            }
            let high = self.read::<B, 4>(bus, address, function)?;
            let low = self.read::<B, 4>(bus, address.wrapping_add(4), function)?;
            let mmu = &mut self.state.mmu;
            *(if register == 2 { &mut mmu.srp } else { &mut mmu.crp }) = u64::from(high) << 32 | u64::from(low);
            return Ok(());
        }
        let translation = word >> 13 == 2;
        let which = usize::from(register & 1);
        if to_memory {
            let value = if translation { mmu.tc } else { mmu.tt[which] };
            return self.write::<B, 4>(bus, address, value, function);
        }
        let value = self.read::<B, 4>(bus, address, function)?;
        let mmu = &mut self.state.mmu;
        *(if translation { &mut mmu.tc } else { &mut mmu.tt[which] }) = value;
        Ok(())
    }
}

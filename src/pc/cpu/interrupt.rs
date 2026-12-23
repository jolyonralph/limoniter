/*
    MartyPC
    https://github.com/dbalsom/martypc

    Copyright 2022-2026 Daniel Balsom

    Permission is hereby granted, free of charge, to any person obtaining a
    copy of this software and associated documentation files (the “Software”),
    to deal in the Software without restriction, including without limitation
    the rights to use, copy, modify, merge, publish, distribute, sublicense,
    and/or sell copies of the Software, and to permit persons to whom the
    Software is furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in
    all copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
    FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
    DEALINGS IN THE SOFTWARE.

    ---------------------------------------------------------------------------

    cpu_808x::interrupt.rs

    Routines to handle interrupts.

*/

use super::*;
use super::common::*;



impl<B: Bus> Cpu<B> {
    /// Perform a software interrupt
    pub fn sw_interrupt(&mut self, interrupt: u8) {
        self.intr_routine(interrupt, InterruptType::Software, false);
    }

    /// Execute the INTR microcode routine.
    /// skip_first is used to skip the first microcode instruction, such as when entering from
    /// INT1 or INT2.
    pub fn intr_routine(&mut self, vector: u8, _itype: InterruptType, skip_first: bool) {
        if !skip_first {
            self.cycle_i(0x019d);
        }
        cycles_mc!(self, 0x19e, 0x19f);

        // Read the IVT
        let vec_addr = (vector as usize * INTERRUPT_VEC_LEN) as u16;

        let new_ip = self.biu_read_u16(Segment::None, vec_addr);
        self.cycle_i(0x1a1);
        let new_cs = self.biu_read_u16(Segment::None, vec_addr.wrapping_add(2));

        self.int_count += 1;

        self.biu_fetch_suspend(); // 1a3 SUSP
        // Line 1a5 asks for the write of the flags, and the bus interface starts on it in the same clock, so the
        // clock is spent once the push is under way. (MartyPC spends it before the push, which the SingleStepTests
        // show to be one clock late.)
        cycles_mc!(self, 0x1a3, 0x1a4);
        self.push_flags();
        self.cycle_i(0x1a5);
        self.clear_flag(Flag::Interrupt);
        self.clear_flag(Flag::Trap);
        self.cycle_i(0x1a6);

        self.farcall2(new_cs, new_ip);
    }

    /// Perform a hardware interrupt
    pub fn hw_interrupt(&mut self) {
        self.in_int = true;
        // Begin IRQ routine
        self.set_mc_pc(0x19a);
        // The 8259 answers the second acknowledge cycle with the vector.
        let vector = self.biu_inta();
        self.biu_fetch_suspend();
        cycles_mc!(self, 0x19b, 0x19c);

        // Begin INTR routine
        self.intr_routine(vector, InterruptType::Hardware, false);
        self.in_int = false;
    }

    /// Perform INT0 (Divide By 0)
    pub fn int0(&mut self) {
        cycles_mc!(self, 0x1a7, MC_JUMP);
        self.intr_routine(0, InterruptType::Exception, true);
    }

    /// Perform INT1 (Trap)
    pub fn int1(&mut self) {
        cycles_mc!(self, 0x198, MC_JUMP);
        self.intr_routine(1, InterruptType::Exception, true);
    }

    /// Perform INT2 (NMI)
    pub fn int2(&mut self) {
        cycles_mc!(self, 0x199, MC_JUMP);
        self.intr_routine(2, InterruptType::Exception, true);
    }

    /// Perform INT3
    pub fn int3(&mut self) {
        // The published microcode for INT3 is a bit weird. We jump over a blank line.
        // This doesn't match our test timings. Is it possible the microcode was updated on later rev?
        //cycles_mc!(self, 0x1b0, MC_JUMP, 0x1b2, MC_JUMP);
        cycles_mc!(self, 0x1b1, 0x1b2, MC_JUMP);
        self.intr_routine(3, InterruptType::Software, false);
    }

    /// Perform INTO
    pub fn int_o(&mut self) {
        cycles_mc!(self, 0x1ac, 0x1ad);

        if self.get_flag(Flag::Overflow) {
            cycles_mc!(self, 0x1af, MC_JUMP);
            self.intr_routine(4, InterruptType::Hardware, false);
        }
    }

    /// Return true if an interrupt can occur under current execution state
    #[inline]
    pub fn interrupts_enabled(&self) -> bool {
        self.get_flag(Flag::Interrupt) && !self.interrupt_inhibit
    }

    /// Returns true if a trap can occur under current execution state.
    #[inline]
    pub fn trap_enabled(&self) -> bool {
        // Trap if trap flag is set, OR trap flag has been cleared but disable delay in effect (to trap POPF that clears trap)
        // but only if trap is not suppressed and enable delay is 0.
        (self.get_flag(Flag::Trap) || self.trap_disable_delay != 0)
            && !self.trap_suppressed
            && self.trap_enable_delay == 0
    }
}

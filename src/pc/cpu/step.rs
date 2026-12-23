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

    cpu_808x::step.rs

    Implements a single instruction step for the 808x CPU: in Limoniter, `step` runs one instruction and
    then whatever interrupt is waiting (MartyPC's step and step_finish together), and `run` goes on to a clock.

*/


use super::*;
use super::common::*;

/// Why `run` stopped.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// It got to the clock asked for.
    Clock,
    /// The bus asked to stop before the instruction at this linear address.
    Pause(u32),
}

impl<B: Bus> Cpu<B> {
    /// Runs one instruction, or one pass of a repeated string instruction, or a little while halted; then takes
    /// whatever interrupt is waiting (NMI, then INTR, then the trap after a single step), so that the next step
    /// starts in its handler. Returns the clocks it took.
    pub fn step(&mut self) -> u64 {
        let start = self.clock;
        self.step_instruction();
        self.step_finish();
        self.bus.advance(self.clock);
        self.clock - start
    }

    /// Runs until a clock, or until the bus asks to stop before an instruction.
    pub fn run(&mut self, until: u64) -> Stop {
        while self.clock < until {
            if !self.in_rep && !self.halted {
                let address = Self::calc_linear_address(self.cs, self.ip());
                if self.bus.pause(address, self.clock) {
                    return Stop::Pause(address);
                }
            }
            self.step();
        }
        Stop::Clock
    }

    /// The clocks since the processor was made.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    fn step_instruction(&mut self) {
        self.instr_cycle = 0;
        self.instr_elapsed = self.int_elapsed;

        if self.halted {
            // Look again at the lines each clock while something might raise them, otherwise go straight on to
            // when the board says something might.
            let clock = self.clock;
            let waiting = (self.bus.intr(clock) && self.interrupts_enabled()) || self.bus.nmi(clock);
            let clocks = if waiting { 1 } else { self.bus.next_event(clock).saturating_sub(clock).clamp(1, 256) };
            self.halt_cycles += clocks;
            for _ in 0..clocks {
                self.cycle();
            }
            return;
        }

        if !self.in_rep {
            self.instruction_ip = self.ip();
            self.instruction_address = Self::calc_linear_address(self.cs, self.instruction_ip);
            // Every byte is some instruction on the 8088, so decoding can't fail; if it ever did, the byte is
            // passed over as a NOP would be.
            self.i = Self::decode(self, true).unwrap_or_default();
        }
        self.i.address = self.instruction_address;
        self.last_cs = self.cs;
        self.last_ip = self.instruction_ip;
        self.lock_prefix = self.i.prefixes & OPCODE_PREFIX_LOCK != 0;

        self.load_operand();
        self.exec_result = self.execute_instruction();
        match self.exec_result {
            ExecutionResult::Okay => self.instruction_count += 1,
            ExecutionResult::OkayJump => {
                self.instruction_count += 1;
                self.jumped = true;
            }
            _ => {}
        }
        if !self.in_rep {
            self.lock_prefix = false;
        }
        self.intr_pending = false;
    }

    fn step_finish(&mut self) {
        self.instr_elapsed = 0;
        self.int_elapsed = 0;
        self.device_cycles = 0;

        let clock = self.clock;
        let nmi = self.bus.nmi(clock);
        self.set_nmi(nmi);
        self.intr = self.bus.intr(clock);

        if self.nmi && !self.nmi_triggered {
            if self.halted {
                self.resume();
            }
            self.nmi_triggered = true;
            self.int2();
        }
        else if self.intr && self.interrupts_enabled() {
            if self.in_rep {
                // The string instruction stops at the end of this pass, and the interrupt is taken then.
                self.intr_pending = true;
            }
            else {
                if self.halted {
                    self.resume();
                }
                self.hw_interrupt();
                self.biu_fetch_next();
            }
        }
        else if self.trap_enabled() {
            if self.halted {
                self.resume();
            }
            self.int1();
        }
        else if !self.halted {
            self.biu_fetch_next();
        }
    }
}

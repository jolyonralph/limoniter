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

    cpu_808x::cycle.rs

    Contains functions for cycling the cpu through its various states.
    Cycle functions are called by instructions and bus logic whenever
    the CPU should be ticked.

*/

use super::*;
use super::common::*;



impl<B: Bus> Cpu<B> {
    #[inline(always)]
    pub fn set_mc_pc(&mut self, instr: u16) {
        self.mc_pc = instr;
        //self.next_instr = instr;
    }

    #[inline(always)]
    pub fn next_mc(&mut self) {
        if self.mc_pc < MC_NONE {
            self.mc_pc += 1;
        }
    }

    #[inline(always)]
    pub fn cycle(&mut self) {
        self.cycle_i(MC_NONE);
    }

    /// Execute a CPU cycle.
    /// 'instr' is the microcode line reference of the cycle being executed, if applicable
    /// (otherwise it should be passed MC_NONE).
    /// The CPU will transition between T-states, execute bus transfers on T3 or TW-last,
    /// and otherwise do all necessary actions to advance the cpu state.
    pub fn cycle_i(&mut self, instr: u16) {
        if instr == MC_NONE {
            
        }
        else {
            self.mc_pc = instr;
            
        }

        if self.t_cycle == TCycle::Tinit {
            self.t_cycle = TCycle::T1;
        }

        // TODO: Can we refactor this so this isn't necessary?
        if self.in_int {
            self.int_elapsed += 1;
        }
        else {
            self.instr_elapsed += 1;
        }

        // Operate current t-state
        match self.bus_status_latch {
            BusStatus::Passive => {
                self.transfer_n = 0;
                match self.fetch_state {
                    FetchState::Delayed(0) => {
                        self.fetch_state = FetchState::Normal;
                        
                        self.biu_make_fetch_decision();
                    }
                    FetchState::PausedFull if self.queue.has_room_for_fetch() => {
                        self.biu_make_fetch_decision();
                    }
                    _ => {}
                }
            }
            BusStatus::MemRead
            | BusStatus::MemWrite
            | BusStatus::IoRead
            | BusStatus::IoWrite
            | BusStatus::CodeFetch
            | BusStatus::InterruptAck => {
                match self.t_cycle {
                    TCycle::Tinit => {
                        panic!("Can't execute TInit state");
                    }
                    TCycle::Ti => {
                        self.biu_make_fetch_decision();
                    }
                    TCycle::T1 => {}
                    TCycle::T2 => {
                        // Turn off ale signal on T2
                        self.i8288.ale = false;
                        // Default to no IO wait states. IO bus states can override.
                        self.io_wait_states = 0;

                        // Read/write signals go high on T2.
                        match self.bus_status_latch {
                            BusStatus::CodeFetch | BusStatus::MemRead => {
                                self.i8288.mrdc = true;
                            }
                            BusStatus::MemWrite => {
                                // Only AMWC goes high on T2. MWTC delayed to T3.
                                self.i8288.amwc = true;
                            }
                            BusStatus::IoRead => {
                                self.i8288.iorc = true;
                            }
                            BusStatus::IoWrite => {
                                // Only AIOWC goes high on T2. IOWC delayed to T3.
                                self.i8288.aiowc = true;
                            }
                            BusStatus::InterruptAck => {
                                self.i8288.inta = true;
                                if self.transfer_n == 0 {
                                    self.lock = true;
                                }
                            }
                            _ => {}
                        }

                        // Limoniter's board is asked about the whole cycle here, at T2, when the real chip's board
                        // would decide its wait states; the data moves at T3 or the last Tw as before.
                        self.biu_bus_call();

                        // A prefetch decision is made at the end of T2 of the last bus cycle of an atomic
                        // bus operation, regardless of wait states.
                        if self.final_transfer {
                            self.biu_make_fetch_decision();
                        }
                    }
                    TCycle::T3 => {
                        if self.is_last_wait_t3tw() {
                            // Do bus transfer on T3 if no wait states.
                            self.biu_do_bus_transfer();
                        }
                    }
                    TCycle::Tw => {
                        if self.is_last_wait_t3tw() {
                            self.biu_do_bus_transfer();
                        }
                    }
                    TCycle::T4 => {
                        // If we just completed a code fetch, make the byte available in the queue.
                        if let BusStatus::CodeFetch = self.bus_status_latch {
                            match self.bus_width {
                                BusWidth::Byte => {
                                    self.pc = self.pc.wrapping_add(self.queue.push8(self.data_bus as u8));
                                }
                                BusWidth::Word => {
                                    let inc = self.queue.push16(self.data_bus, self.a0());
                                    self.pc = self.pc.wrapping_add(inc);
                                }
                            }
                        }

                        if self.final_transfer {
                            self.biu_make_fetch_decision();
                        }
                    }
                }
            }
            BusStatus::Halt => {
                
            }
        };

        self.ready = !self.have_wait_states();
        self.ready_next = self.ready;

        // Keep the pins' state for this clock when asked (the per-instruction tests compare them).
        if self.recording {
            self.record_cycle();
        }

        // Advance fetch delay counter
        if let FetchState::Delayed(delay) = &mut self.fetch_state
            && self.t_cycle != TCycle::Tw
        {
            *delay = delay.saturating_sub(1);
        }

        // Transition to next Ta state
        self.ta_cycle = match self.ta_cycle {
            TaCycle::Tr => {
                // We can always proceed from Tr to Ts.
                TaCycle::Ts
            }
            TaCycle::Ts => {
                // Always proceed from Ts to T0(?).
                TaCycle::T0
            }
            TaCycle::T0 => {
                // We can proceed from T0 to Td on T4 if the pending bus cycle is not a code fetch.
                match (self.pl_status, self.bus_pending) {
                    (BusStatus::CodeFetch, BusPendingType::None) => {
                        // We can immediately end the address cycle on Ti or T4 if there is no pending eu request.
                        if matches!(self.t_cycle, TCycle::Ti | TCycle::T4)
                            && !matches!(self.fetch_state, FetchState::Suspended | FetchState::Halted)
                        {
                            self.biu_bus_begin_fetch();
                            TaCycle::Td
                        }
                        else {
                            TaCycle::T0
                        }
                    }
                    (BusStatus::CodeFetch, BusPendingType::EuLate) => {
                        // We have a late EU bus request. We will abort the code fetch, but only
                        // on T4. We will do nothing on T3; this implements the prefetch abort "delay".
                        if matches!(self.t_cycle, TCycle::Ti | TCycle::T4) {
                            self.biu_fetch_abort();
                            self.ta_cycle
                        }
                        else {
                            TaCycle::T0
                        }
                    }
                    _ => {
                        // Not a code fetch - no abort handling required. Begin the next bus cycle at Ti or T4.
                        if matches!(self.t_cycle, TCycle::Ti | TCycle::T4) {
                            self.t_cycle = TCycle::Tinit;
                            TaCycle::Td
                        }
                        else {
                            TaCycle::T0
                        }
                    }
                }
            }
            TaCycle::Td => TaCycle::Td,
            TaCycle::Ta => TaCycle::Ta,
        };

        // Transition to next T state
        self.t_cycle = match self.t_cycle {
            TCycle::Tinit => {
                // A new bus cycle has been initiated, begin it in T1.
                TCycle::T1
            }
            TCycle::Ti => {
                // If bus status is PASV, stay in Ti (no bus transfer occurring)
                match self.bus_status_latch {
                    BusStatus::Passive => TCycle::Ti,
                    BusStatus::Halt => {
                        // Halt only lasts for one cycle. Reset status and ALE.
                        self.bus_status = BusStatus::Passive;
                        self.bus_status_latch = BusStatus::Passive;
                        self.i8288.ale = false;
                        TCycle::Ti
                    }
                    _ => TCycle::T1,
                }
            }
            TCycle::T1 => {
                // If there is a valid bus status on T1, transition to T2, unless
                // status is HALT, which only lasts one cycle.
                match self.bus_status_latch {
                    BusStatus::Passive => {
                        //panic!("T1 with passive bus"),
                        TCycle::T1
                    }
                    BusStatus::Halt => {
                        // Halt only lasts for one cycle. Reset status and ALE.
                        self.bus_status = BusStatus::Passive;
                        self.bus_status_latch = BusStatus::Passive;
                        self.i8288.ale = false;
                        TCycle::Ti
                    }
                    _ => TCycle::T2,
                }
            }
            TCycle::T2 => TCycle::T3,
            TCycle::Tw | TCycle::T3 => {
                // If the ready line is asserted on T3 or Tw, we can end the bus cycle,
                // return to PASV and begin T4.
                if self.ready {
                    self.biu_bus_end();
                    TCycle::T4
                }
                else if self.have_wait_states() {
                    // First drain bus wait states
                    self.bus_wait_states = self.bus_wait_states.saturating_sub(1);
                    //self.io_wait_states = self.io_wait_states.saturating_sub(1);
                    self.io_wait_states = self.io_wait_states.saturating_sub(1);

                    TCycle::Tw
                }
                else {
                    self.biu_bus_end();
                    TCycle::T4
                }
            }
            TCycle::T4 => {
                // We reached the end of a bus transfer, to transition back to Ti and PASV.
                self.bus_status_latch = BusStatus::Passive;
                TCycle::Ti
            }
        };

        // Reset queue operation
        self.last_queue_op = self.queue_op;
        self.last_queue_byte = self.queue_byte;
        self.queue_op = QueueOp::Idle;
        self.ready = self.ready_next;
        self.instr_cycle += 1;
        self.device_cycles += 1;

        self.cycle_num += 1;
        self.clock += 1;
        if self.cycle_num & 1 == 0 {
            self.clk0 = !self.clk0;
        }
        self.last_queue_len = self.queue.len();
    }

    #[inline]
    pub fn cycles(&mut self, ct: u32) {
        for _ in 0..ct {
            self.cycle();
        }
    }

    #[inline]
    pub fn cycles_i(&mut self, ct: u32, instrs: &[u16]) {
        assert!(ct as usize <= instrs.len());
        for mc_i in instrs.iter().take(ct as usize) {
            self.cycle_i(*mc_i);
        }
    }

    
}

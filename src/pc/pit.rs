//! The Intel 8253 programmable interval timer (and the 8254, which adds the read-back command), as the IBM PC and
//! XT wire it: counter 0 makes the 18.2 Hz clock tick on IRQ 0, counter 1 asks the DMA controller to refresh memory,
//! and counter 2, gated by port B's bit 0, drives the speaker. Written for Limoniter from Intel's 8253 and 8254 data
//! sheets (the six modes, the latches, BCD counting, the null-count flag) and the IBM PC Technical Reference; no
//! emulator's code.
//!
//! Every counter steps on the falling edge of the PIT's clock, 1.193182 MHz on the PC (the 14.31818 MHz crystal
//! divided by 12, so one PIT clock for every four of the 8088's): call `tick` once for each. A count written is
//! loaded on the next clock, which doesn't count it down, as the data sheet says; in modes 2 and 3 a new count waits
//! for the end of the current period, and in modes 1 and 5 for the next rising edge of the gate.

/// The PIT's clock on the PC and its relatives, Hz.
pub const PIT_HZ: f64 = 14_318_180.0 / 12.0;

/// One of the three counters.
#[derive(Clone, Debug)]
pub struct Counter {
    /// 0 to 5 (6 and 7 are written but behave as 2 and 3).
    pub mode: u8,
    pub bcd: bool,
    /// How it's read and written: 1 low byte only, 2 high byte only, 3 low then high.
    pub rw: u8,
    /// The count register, where written counts wait to be loaded.
    pub cr: u16,
    /// The counting element.
    pub ce: u16,
    write_high_next: bool,
    read_high_next: bool,
    latch: Option<u16>,
    status: Option<u8>,
    pub out: bool,
    pub gate: bool,
    /// A rising edge of the gate not yet acted on.
    triggered: bool,
    /// A count has been written and not yet loaded into the counting element.
    pub null_count: bool,
    /// Load the count register on the next clock.
    load: bool,
    /// The counter has a count and is counting (it stops after a control word until a count is written).
    running: bool,
    /// Mode 3 with an odd count: the one extra clock before the output goes low.
    odd_wait: bool,
    /// Modes 4 and 5: the strobe is low for this clock and goes back high on the next.
    strobe: bool,
    /// Modes 1 and 5 count only after a trigger.
    armed: bool,
}

impl Default for Counter {
    fn default() -> Counter {
        Counter {
            mode: 0,
            bcd: false,
            rw: 3,
            cr: 0,
            ce: 0,
            write_high_next: false,
            read_high_next: false,
            latch: None,
            status: None,
            out: false,
            gate: true,
            triggered: false,
            null_count: true,
            load: false,
            running: false,
            odd_wait: false,
            strobe: false,
            armed: false,
        }
    }
}

/// A count of 0 is the largest: 65536 in binary, 10000 in BCD.
fn bcd_dec(v: u16, by: u16) -> u16 {
    let mut n = u32::from(v >> 12) * 1000 + u32::from((v >> 8) & 15) * 100 + u32::from((v >> 4) & 15) * 10 + u32::from(v & 15);
    if n < u32::from(by) {
        n += 10000;
    }
    n -= u32::from(by);
    ((n / 1000) << 12 | (n / 100 % 10) << 8 | (n / 10 % 10) << 4 | (n % 10)) as u16
}

impl Counter {
    fn effective_mode(&self) -> u8 {
        if self.mode >= 6 { self.mode - 4 } else { self.mode }
    }

    fn dec(&mut self, by: u16) {
        self.ce = if self.bcd { bcd_dec(self.ce, by) } else { self.ce.wrapping_sub(by) };
    }

    fn control(&mut self, value: u8) {
        self.rw = (value >> 4) & 3;
        self.mode = (value >> 1) & 7;
        self.bcd = value & 1 != 0;
        self.write_high_next = false;
        self.read_high_next = false;
        self.latch = None;
        self.status = None;
        self.null_count = true;
        self.load = false;
        self.running = false;
        self.armed = false;
        self.odd_wait = false;
        self.strobe = false;
        self.triggered = false;
        // Mode 0's output starts low; every other mode's starts high.
        self.out = self.effective_mode() != 0;
    }

    fn write(&mut self, value: u8) {
        let complete = match self.rw {
            1 => {
                self.cr = u16::from(value);
                true
            }
            2 => {
                self.cr = u16::from(value) << 8;
                true
            }
            _ => {
                if self.write_high_next {
                    self.cr = (self.cr & 0x00FF) | (u16::from(value) << 8);
                    self.write_high_next = false;
                    true
                } else {
                    self.cr = (self.cr & 0xFF00) | u16::from(value);
                    self.write_high_next = true;
                    // In mode 0 the first byte of two stops the count until the second arrives.
                    if self.effective_mode() == 0 {
                        self.running = false;
                        self.load = false;
                        self.out = false;
                    }
                    false
                }
            }
        };
        if !complete {
            return;
        }
        self.null_count = true;
        match self.effective_mode() {
            0 => {
                self.out = false;
                self.load = true;
            }
            4 => self.load = true,
            // Modes 2 and 3 take a new count at the end of the period, unless they weren't counting yet.
            2 | 3 if !self.running => self.load = true,
            // Modes 1 and 5 wait for the gate (and 2 and 3 while counting, until the period ends).
            _ => {}
        }
    }

    fn latch_count(&mut self) {
        if self.latch.is_none() {
            self.latch = Some(self.ce);
            self.read_high_next = false;
        }
    }

    fn status_byte(&self) -> u8 {
        u8::from(self.out) << 7 | u8::from(self.null_count) << 6 | self.rw << 4 | self.mode << 1 | u8::from(self.bcd)
    }

    fn read(&mut self) -> u8 {
        if let Some(s) = self.status.take() {
            return s;
        }
        let value = self.latch.unwrap_or(self.ce);
        match self.rw {
            1 => {
                self.latch = None;
                value as u8
            }
            2 => {
                self.latch = None;
                (value >> 8) as u8
            }
            _ => {
                if self.read_high_next {
                    self.read_high_next = false;
                    self.latch = None;
                    (value >> 8) as u8
                } else {
                    self.read_high_next = true;
                    value as u8
                }
            }
        }
    }

    fn set_gate(&mut self, level: bool) {
        if level && !self.gate {
            self.triggered = true;
        }
        self.gate = level;
        // In modes 2 and 3 a low gate forces the output high at once.
        if !level && matches!(self.effective_mode(), 2 | 3) {
            self.out = true;
            self.odd_wait = false;
        }
    }

    /// The mode 3 count to load: an odd count less one.
    fn mode3_load(&self) -> u16 {
        self.cr & !1
    }

    fn tick(&mut self) {
        let mode = self.effective_mode();
        let trigger = std::mem::take(&mut self.triggered);
        if self.strobe {
            self.strobe = false;
            self.out = true;
        }
        match mode {
            0 | 4 => {
                if self.load {
                    self.load = false;
                    self.ce = self.cr;
                    self.null_count = false;
                    self.running = true;
                    self.armed = true;
                    return;
                }
                if !self.running || !self.gate {
                    return;
                }
                self.dec(1);
                if self.ce == 0 {
                    if mode == 0 {
                        self.out = true;
                    } else if std::mem::take(&mut self.armed) {
                        self.out = false;
                        self.strobe = true;
                    }
                }
            }
            1 | 5 => {
                if trigger {
                    self.ce = self.cr;
                    self.null_count = false;
                    self.running = true;
                    self.armed = true;
                    if mode == 1 {
                        self.out = false;
                    }
                    return;
                }
                if !self.running {
                    return;
                }
                self.dec(1);
                if self.ce == 0 && self.armed {
                    self.armed = false;
                    if mode == 1 {
                        self.out = true;
                    } else {
                        self.out = false;
                        self.strobe = true;
                    }
                }
            }
            2 => {
                if (self.load || trigger) && self.gate {
                    self.load = false;
                    self.ce = self.cr;
                    self.null_count = false;
                    self.running = true;
                    self.out = true;
                    return;
                }
                if !self.running || !self.gate {
                    return;
                }
                self.dec(1);
                if self.ce == 1 {
                    self.out = false;
                } else if self.ce == 0 {
                    self.out = true;
                    self.ce = self.cr;
                    self.null_count = false;
                }
            }
            _ => {
                if (self.load || trigger) && self.gate {
                    self.load = false;
                    self.ce = self.mode3_load();
                    self.null_count = false;
                    self.running = true;
                    self.out = true;
                    self.odd_wait = false;
                    return;
                }
                if !self.running || !self.gate {
                    return;
                }
                if self.odd_wait {
                    self.odd_wait = false;
                    self.out = false;
                    self.ce = self.mode3_load();
                    self.null_count = false;
                    return;
                }
                self.dec(2);
                if self.ce == 0 {
                    if self.out && self.cr & 1 != 0 {
                        self.odd_wait = true;
                    } else {
                        self.out = !self.out;
                        self.ce = self.mode3_load();
                        self.null_count = false;
                    }
                }
            }
        }
    }
}

/// The three counters and the control word.
#[derive(Clone, Debug)]
pub struct Pit {
    pub counters: [Counter; 3],
    /// The 8254's read-back command works; the PC and XT have the 8253, which ignores it.
    pub is_8254: bool,
    /// PIT clocks since power-on.
    pub clocks: u64,
}

impl Default for Pit {
    fn default() -> Pit {
        Pit::new(false)
    }
}

impl Pit {
    pub fn new(is_8254: bool) -> Pit {
        let mut counters: [Counter; 3] = Default::default();
        // The PC's counters 0 and 1 have their gates tied high; counter 2's comes from port B.
        counters[2].gate = false;
        Pit { counters, is_8254, clocks: 0 }
    }

    /// A read of port 40h to 43h (`port & 3`); the control word can't be read.
    pub fn read(&mut self, port: u16) -> u8 {
        match port & 3 {
            3 => 0xFF,
            n => self.counters[usize::from(n)].read(),
        }
    }

    /// A write to port 40h to 43h.
    pub fn write(&mut self, port: u16, value: u8) {
        let n = port & 3;
        if n < 3 {
            self.counters[usize::from(n)].write(value);
            return;
        }
        let select = value >> 6;
        if select == 3 {
            // Read-back: bit 5 low latches the counts, bit 4 low the status, of the counters in bits 1 to 3.
            if !self.is_8254 {
                return;
            }
            for (i, c) in self.counters.iter_mut().enumerate() {
                if value & (2 << i) == 0 {
                    continue;
                }
                if value & 0x10 == 0 && c.status.is_none() {
                    c.status = Some(c.status_byte());
                }
                if value & 0x20 == 0 {
                    c.latch_count();
                }
            }
            return;
        }
        let c = &mut self.counters[usize::from(select)];
        if (value >> 4) & 3 == 0 {
            c.latch_count();
        } else {
            c.control(value);
        }
    }

    pub fn set_gate(&mut self, counter: usize, level: bool) {
        self.counters[counter].set_gate(level);
    }

    pub fn out(&self, counter: usize) -> bool {
        self.counters[counter].out
    }

    /// One clock; returns the three outputs as bits 0 to 2.
    pub fn tick(&mut self) -> u8 {
        self.clocks += 1;
        let mut outs = 0;
        for (i, c) in self.counters.iter_mut().enumerate() {
            c.tick();
            outs |= u8::from(c.out) << i;
        }
        outs
    }

    pub fn outputs(&self) -> u8 {
        self.counters.iter().enumerate().fold(0, |a, (i, c)| a | u8::from(c.out) << i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clocks until the output of `counter` next changes, up to `limit`.
    fn run_outs(pit: &mut Pit, counter: usize, clocks: usize) -> Vec<bool> {
        (0..clocks).map(|_| (pit.tick() >> counter) & 1 != 0).collect()
    }

    fn program(pit: &mut Pit, counter: u8, mode: u8, count: u16) {
        pit.write(3, counter << 6 | 0x30 | mode << 1);
        pit.write(u16::from(counter), count as u8);
        pit.write(u16::from(counter), (count >> 8) as u8);
    }

    #[test]
    fn mode0_goes_high_n_plus_one_clocks_after_the_write() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 0, 5);
        assert!(!pit.out(0));
        let outs = run_outs(&mut pit, 0, 8);
        // One clock loads, five count down to 0, so the sixth clock is the first with the output high.
        assert_eq!(outs, [false, false, false, false, false, true, true, true]);
    }

    #[test]
    fn mode0_first_byte_stops_counting() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 0, 100);
        run_outs(&mut pit, 0, 10);
        let before = pit.counters[0].ce;
        pit.write(0, 3);
        run_outs(&mut pit, 0, 10);
        assert_eq!(pit.counters[0].ce, before);
        pit.write(0, 0);
        let outs = run_outs(&mut pit, 0, 5);
        assert_eq!(outs, [false, false, false, true, true]);
    }

    #[test]
    fn mode2_divides_by_n_with_one_low_clock() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 2, 4);
        let outs = run_outs(&mut pit, 0, 13);
        // Load, then low on the clock the count reaches 1, every four clocks.
        assert_eq!(outs, [true, true, true, false, true, true, true, false, true, true, true, false, true]);
    }

    #[test]
    fn mode3_square_waves_even_and_odd() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 3, 6);
        let outs = run_outs(&mut pit, 0, 1 + 24);
        let lows = outs[1..].iter().filter(|o| !**o).count();
        assert_eq!(lows, 12);
        // An odd count is high one clock longer than low: 5 gives 3 high and 2 low.
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 3, 5);
        let outs = run_outs(&mut pit, 0, 1 + 20);
        let wave: Vec<u8> = outs.iter().map(|o| u8::from(*o)).collect();
        // From the load clock: high for three clocks (load included), low for two, repeating.
        assert_eq!(&wave[..11], &[1, 1, 1, 0, 0, 1, 1, 1, 0, 0, 1]);
    }

    #[test]
    fn mode3_counts_down_by_two_when_read() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 3, 100);
        pit.tick();
        pit.tick();
        pit.write(3, 0x00);
        let lo = pit.read(0);
        let hi = pit.read(0);
        assert_eq!(u16::from(lo) | u16::from(hi) << 8, 98);
    }

    #[test]
    fn the_pc_timer_tick_is_18_2_hz() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 3, 0);
        let mut rises = 0;
        let mut last = pit.out(0);
        let clocks = PIT_HZ as usize;
        for _ in 0..clocks {
            let o = pit.tick() & 1 != 0;
            if o && !last {
                rises += 1;
            }
            last = o;
        }
        assert!((18..=19).contains(&rises), "{rises}");
    }

    #[test]
    fn latch_holds_the_count_while_it_runs() {
        let mut pit = Pit::new(false);
        program(&mut pit, 1, 2, 1000);
        pit.tick();
        for _ in 0..10 {
            pit.tick();
        }
        pit.write(3, 0x40);
        for _ in 0..10 {
            pit.tick();
        }
        assert_eq!(pit.read(1), (990 & 0xFF) as u8);
        assert_eq!(pit.read(1), (990 >> 8) as u8);
        // The latch is released: the next read is live.
        assert_eq!(pit.read(1), (980 & 0xFF) as u8);
        pit.read(1);
        // A second latch command while latched is ignored.
        pit.write(3, 0x40);
        pit.tick();
        pit.write(3, 0x40);
        assert_eq!(pit.read(1), (980 & 0xFF) as u8, "the first latch holds");
    }

    #[test]
    fn low_byte_only_and_bcd() {
        let mut pit = Pit::new(false);
        pit.write(3, 0x11); // counter 0, low byte, mode 0, BCD
        pit.write(0, 0x10);
        pit.tick();
        pit.tick();
        assert_eq!(pit.read(0), 0x09);
        assert_eq!(bcd_dec(0x0000, 1), 0x9999);
    }

    #[test]
    fn gate_controls_counter_2_and_mode1_one_shot() {
        let mut pit = Pit::new(false);
        program(&mut pit, 2, 3, 4);
        let outs = run_outs(&mut pit, 2, 6);
        assert!(outs.iter().all(|o| *o), "gate low: stays high, doesn't count");
        pit.set_gate(2, true);
        let outs = run_outs(&mut pit, 2, 9);
        assert_eq!(outs.iter().filter(|o| !**o).count(), 4);
        // Mode 1: low for N clocks after a trigger.
        let mut pit = Pit::new(false);
        program(&mut pit, 2, 1, 3);
        assert!(pit.out(2));
        pit.set_gate(2, true);
        let outs = run_outs(&mut pit, 2, 6);
        assert_eq!(outs, [false, false, false, true, true, true]);
    }

    #[test]
    fn mode4_strobes_once() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 4, 3);
        let outs = run_outs(&mut pit, 0, 70000);
        assert_eq!(outs.iter().filter(|o| !**o).count(), 1);
        assert!(!outs[3]);
    }

    #[test]
    fn readback_only_on_the_8254() {
        let mut pit = Pit::new(true);
        program(&mut pit, 0, 2, 10);
        pit.write(3, 0b1110_0010); // status of counter 0
        let status = pit.read(0);
        assert_eq!(status, 0x80 | 0x40 | 0x30 | 0x04);
        pit.tick();
        pit.write(3, 0b1110_0010);
        assert_eq!(pit.read(0) & 0x40, 0, "null count cleared once loaded");
        let mut old = Pit::new(false);
        program(&mut old, 0, 2, 10);
        old.tick();
        old.write(3, 0b1110_0010);
        assert_eq!(old.read(0), 10, "the 8253 ignores read-back");
    }

    #[test]
    fn mode2_new_count_waits_for_the_period_to_end() {
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 2, 10);
        pit.tick();
        pit.tick();
        program(&mut pit, 0, 2, 3);
        // A control word restarts the counter, so here write the count alone.
        let mut pit = Pit::new(false);
        program(&mut pit, 0, 2, 10);
        pit.tick();
        pit.tick();
        pit.write(0, 3);
        pit.write(0, 0);
        assert_eq!(pit.counters[0].ce, 9);
        let outs = run_outs(&mut pit, 0, 8);
        // Nine more clocks of the old period (the eighth of them low), then periods of 3.
        assert!(!outs[7]);
        assert_eq!(pit.counters[0].ce, 1);
        let outs = run_outs(&mut pit, 0, 6);
        assert_eq!(outs, [true, true, false, true, true, false]);
    }
}

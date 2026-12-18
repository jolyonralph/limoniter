//! IOC, the Archimedes' input and output controller: the interrupts' status, requests and masks, the four timers,
//! the control port (with the clock's I2C lines on it) and the serial link to the keyboard. Written from the
//! VL86C410's data sheet. Times are in ticks of the 8 MHz clock.

pub const IRQA_FLYBACK: u8 = 1 << 3;
pub const IRQA_POWER_ON: u8 = 1 << 4;
pub const IRQA_TIMER0: u8 = 1 << 5;
pub const IRQB_SOUND: u8 = 1 << 1;
pub const IRQB_DISC_CHANGED: u8 = 1 << 4;
pub const IRQB_KEYS_SENT: u8 = 1 << 6;
pub const IRQB_KEYS_CAME: u8 = 1 << 7;
pub const FIQ_DISC_DATA: u8 = 1;
pub const FIQ_DISC_DONE: u8 = 2;
/// Always asked for, so that a mask can force an interrupt.
const FORCE: u8 = 1 << 7;

/// Ticks of the 8 MHz clock to one of the timers' 2 MHz.
const TIMER_TICKS: u64 = 4;

#[derive(Clone, Debug)]
pub struct Timer {
    /// What it starts again from, and where this time round ends.
    latch: u32,
    pub ends: u64,
    /// The count as it was when last asked to be held, for reading a byte at a time.
    held: u16,
}

impl Timer {
    fn count(&self, now: u64) -> u16 {
        (self.ends.saturating_sub(now + 1) / TIMER_TICKS).min(0xFFFF) as u16
    }

    fn period(&self) -> u64 {
        u64::from(self.latch + 1) * TIMER_TICKS
    }

    /// Whether it has run out by now; it goes round again from its latch.
    fn ran_out(&mut self, now: u64) -> bool {
        if now < self.ends {
            return false;
        }
        let late = now - self.ends;
        self.ends += self.period() * (late / self.period() + 1);
        // With nothing in its latch it's always at the end, and never gets there.
        self.latch != 0
    }
}

pub struct Ioc {
    pub irq_a: u8,
    pub mask_a: u8,
    pub irq_b: u8,
    pub mask_b: u8,
    pub fiq: u8,
    pub fiq_mask: u8,
    pub timers: [Timer; 4],
    /// The control port's six lines as they've been written: the clock's data and clock are the bottom two.
    pub control: u8,
    /// A byte that has come from the keyboard.
    received: u8,
    /// The lines to the processor, worked out again whenever something above changes.
    pub irq_line: bool,
    pub fiq_line: bool,
    /// The earliest that timer 0 or 1 runs out.
    pub next: u64,
}

impl Default for Ioc {
    fn default() -> Ioc {
        let timer = Timer { latch: 0xFFFF, ends: 0x1_0000 * TIMER_TICKS, held: 0 };
        Ioc { irq_a: FORCE | IRQA_POWER_ON, mask_a: 0, irq_b: IRQB_KEYS_SENT, mask_b: 0, fiq: FORCE, fiq_mask: 0, timers: [timer.clone(), timer.clone(), timer.clone(), timer], control: 0xFF, received: 0, irq_line: false, fiq_line: false, next: 0x1_0000 * TIMER_TICKS }
    }
}

impl Ioc {
    pub fn lines(&mut self) {
        self.irq_line = self.irq_a & self.mask_a | self.irq_b & self.mask_b != 0;
        self.fiq_line = self.fiq & self.fiq_mask != 0;
    }

    /// The flyback's interrupt, remembered until it's cleared.
    pub fn flyback(&mut self) {
        self.irq_a |= IRQA_FLYBACK;
        self.lines();
    }

    /// One of the lines that are as their device holds them.
    pub fn set_irq_b(&mut self, bit: u8, on: bool) {
        self.irq_b = if on { self.irq_b | bit } else { self.irq_b & !bit };
        self.lines();
    }

    pub fn set_fiq(&mut self, bit: u8, on: bool) {
        self.fiq = if on { self.fiq | bit } else { self.fiq & !bit };
        self.lines();
    }

    /// A byte from the keyboard, whole.
    pub fn receive(&mut self, byte: u8) {
        self.received = byte;
        self.set_irq_b(IRQB_KEYS_CAME, true);
    }

    /// The timers up to now; the next time one matters is kept in `next`.
    pub fn run_timers(&mut self, now: u64) {
        for n in 0..2 {
            if self.timers[n].ran_out(now) {
                self.irq_a |= IRQA_TIMER0 << n;
            }
        }
        self.lines();
        self.next_timer();
    }

    fn next_timer(&mut self) {
        self.next = self.timers[..2].iter().filter(|t| t.latch != 0).map(|t| t.ends).min().unwrap_or(u64::MAX);
    }

    /// Reads a register. `inputs` is the control port's lines as the devices on them hold them.
    pub fn read(&mut self, register: u32, now: u64, inputs: u8, flyback: bool) -> u8 {
        match register {
            0x00 => (self.control & inputs & 0x3F) | 0x40 | if flyback { 0x80 } else { 0 },
            0x04 => {
                self.set_irq_b(IRQB_KEYS_CAME, false);
                self.received
            }
            0x10 => self.irq_a,
            0x14 => self.irq_a & self.mask_a,
            0x18 => self.mask_a,
            0x20 => self.irq_b,
            0x24 => self.irq_b & self.mask_b,
            0x28 => self.mask_b,
            0x30 => self.fiq,
            0x34 => self.fiq & self.fiq_mask,
            0x38 => self.fiq_mask,
            0x40..=0x7F => {
                let timer = &mut self.timers[((register >> 4) & 3) as usize];
                // Timers 2 and 3 are only looked at here, so they're wound on when asked about.
                timer.ran_out(now);
                match register & 0xC {
                    0 => timer.held as u8,
                    4 => (timer.held >> 8) as u8,
                    _ => 0,
                }
            }
            _ => 0,
        }
    }

    /// Writes a register; true when it's a byte for the keyboard.
    pub fn write(&mut self, register: u32, value: u8, now: u64) -> bool {
        match register {
            0x00 => self.control = value | 0xC0,
            0x04 => {
                self.set_irq_b(IRQB_KEYS_SENT, false);
                return true;
            }
            // Only the ones remembered can be cleared; the force bit and the levels stay.
            0x14 => self.irq_a &= !(value & 0x7C),
            0x18 => self.mask_a = value,
            0x28 => self.mask_b = value,
            0x38 => self.fiq_mask = value,
            0x40..=0x7F => {
                // An interrupt that was due before this still counts.
                self.run_timers(now);
                let timer = &mut self.timers[((register >> 4) & 3) as usize];
                timer.ran_out(now);
                match register & 0xC {
                    0 => timer.latch = (timer.latch & 0xFF00) | u32::from(value),
                    4 => timer.latch = (timer.latch & 0xFF) | (u32::from(value) << 8),
                    8 => timer.ends = now + timer.period(),
                    _ => timer.held = timer.count(now),
                }
                self.next_timer();
            }
            _ => {}
        }
        self.lines();
        false
    }
}

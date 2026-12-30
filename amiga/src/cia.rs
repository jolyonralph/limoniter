//! The 8520 CIA, of which the Amiga has two: two ports, two timers, a counter of ticks and a serial shift register.
//! Its clock is the 68000's E clock, a fifth of the colour clock.

use crate::chip::Chip;

pub const PRA: u8 = 0;
pub const PRB: u8 = 1;
pub const DDRA: u8 = 2;
pub const DDRB: u8 = 3;
/// Timer A's low and high bytes, then B's.
pub const TALO: u8 = 4;
pub const TBLO: u8 = 6;
pub const TODLO: u8 = 8;
pub const TODMID: u8 = 9;
pub const TODHI: u8 = 10;
pub const SDR: u8 = 12;
pub const ICR: u8 = 13;
pub const CRA: u8 = 14;
pub const CRB: u8 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct In {
    /// The register the processor has selected this clock, and what it writes, if it isn't reading.
    pub access: Option<(u8, Option<u8>)>,
    /// What the ports' pins are pulled to from outside.
    pub pa: u8,
    pub pb: u8,
    /// The FLAG pin: going low interrupts.
    pub flag: bool,
    /// The TOD pin has ticked.
    pub tick: bool,
    /// A serial bit has been clocked in by the CNT pin.
    pub serial: Option<bool>,
}

impl Default for In {
    fn default() -> In {
        In { access: None, pa: 0xFF, pb: 0xFF, flag: true, tick: false, serial: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Out {
    /// The interrupt line is pulled.
    pub interrupt: bool,
    /// The ports as this chip drives them, 1 where it doesn't.
    pub pa: u8,
    pub pb: u8,
    /// The serial port is sending, which holds its data line low until it has a 1 to send. The Amiga answers its
    /// keyboard by turning this on for a moment.
    pub sending: bool,
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
struct Timer {
    latch: u16,
    count: u16,
    control: u8,
    /// Its output on port B when that toggles.
    level: bool,
    /// It ran out in the clock before.
    pulse: bool,
}

const RUNNING: u8 = 1;
const ON_PORT: u8 = 1 << 1;
const TOGGLES: u8 = 1 << 2;
const ONCE: u8 = 1 << 3;
const LOAD: u8 = 1 << 4;

impl Timer {
    /// Whether it ran out.
    fn clock(&mut self, counting: bool) -> bool {
        self.pulse = false;
        if self.control & RUNNING == 0 || !counting {
            return false;
        }
        if self.count > 0 {
            self.count -= 1;
            return false;
        }
        self.count = self.latch;
        if self.control & ONCE != 0 {
            self.control &= !RUNNING;
        }
        self.level = !self.level;
        self.pulse = true;
        true
    }

    fn control(&mut self, data: u8) {
        if data & LOAD != 0 {
            self.count = self.latch;
        }
        if data & !self.control & RUNNING != 0 {
            self.level = true;
        }
        self.control = data & !LOAD;
    }

    fn high(&mut self, data: u8) {
        self.latch = self.latch & 0xFF | u16::from(data) << 8;
        // The 8520 starts a timer that runs once as its high byte is written.
        if self.control & ONCE != 0 {
            self.control |= RUNNING;
            self.count = self.latch;
        } else if self.control & RUNNING == 0 {
            self.count = self.latch;
        }
    }

    fn output(&self) -> bool {
        if self.control & TOGGLES != 0 { self.level } else { self.pulse }
    }
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Cia {
    port: [u8; 2],
    direction: [u8; 2],
    timers: [Timer; 2],
    ticks: u32,
    alarm: u32,
    /// The count stopped, from its high byte's writing to its low one's.
    stopped: bool,
    /// The count as it was when its high byte was read, until its low one is.
    kept: Option<u32>,
    serial: u8,
    shift: u8,
    bits: u8,
    /// Sending: half bits left, timer A running out twice for each.
    left: u8,
    waiting: bool,
    asked: u8,
    mask: u8,
    flag: bool,
}

impl Default for Cia {
    fn default() -> Cia {
        let timer = Timer { latch: 0xFFFF, count: 0xFFFF, control: 0, level: false, pulse: false };
        Cia {
            port: [0; 2],
            direction: [0; 2],
            timers: [timer; 2],
            ticks: 0,
            alarm: 0,
            stopped: false,
            kept: None,
            serial: 0,
            shift: 0,
            bits: 0,
            left: 0,
            waiting: false,
            asked: 0,
            mask: 0,
            flag: true,
        }
    }
}

impl Cia {
    fn port_out(&self, n: usize) -> u8 {
        let mut out = self.port[n] | !self.direction[n];
        if n == 1 {
            for (i, timer) in self.timers.iter().enumerate() {
                if timer.control & ON_PORT != 0 {
                    let bit = 0x40 << i;
                    out = out & !bit | if timer.output() { bit } else { 0 };
                }
            }
        }
        out
    }

    /// What it puts on the data bus for a register, before the clock that ends the access.
    pub fn read(&self, register: u8, pa: u8, pb: u8) -> u8 {
        let ticks = self.kept.unwrap_or(self.ticks);
        match register & 15 {
            PRA => self.port_out(0) & pa,
            PRB => self.port_out(1) & pb,
            DDRA => self.direction[0],
            DDRB => self.direction[1],
            r @ 4..=7 => (self.timers[usize::from(r >> 1 & 1)].count >> (8 * (r & 1))) as u8,
            TODLO => ticks as u8,
            TODMID => (ticks >> 8) as u8,
            TODHI => (ticks >> 16) as u8,
            SDR => self.serial,
            ICR => self.asked | u8::from(self.asked & self.mask != 0) << 7,
            CRA => self.timers[0].control,
            CRB => self.timers[1].control,
            _ => 0xFF,
        }
    }

    fn was_read(&mut self, register: u8) {
        match register {
            ICR => self.asked = 0,
            TODHI => self.kept = self.kept.or(Some(self.ticks)),
            TODLO => self.kept = None,
            _ => {}
        }
    }

    fn write(&mut self, register: u8, data: u8) {
        match register {
            PRA | PRB => self.port[usize::from(register)] = data,
            DDRA | DDRB => self.direction[usize::from(register - DDRA)] = data,
            4..=7 => {
                let timer = &mut self.timers[usize::from(register >> 1 & 1)];
                if register & 1 == 0 { timer.latch = timer.latch & 0xFF00 | u16::from(data) } else { timer.high(data) }
            }
            TODLO..=TODHI => {
                let at = 8 * (register - TODLO);
                // CRB's top bit has these write the alarm.
                let alarm = self.timers[1].control & 0x80 != 0;
                let to = if alarm { &mut self.alarm } else { &mut self.ticks };
                *to = *to & !(0xFF << at) | u32::from(data) << at;
                if !alarm {
                    self.stopped = register != TODLO && (self.stopped || register == TODHI);
                }
            }
            SDR => {
                self.serial = data;
                self.waiting = self.timers[0].control & 0x40 != 0;
            }
            ICR => self.mask = if data & 0x80 != 0 { self.mask | data & 31 } else { self.mask & !data },
            CRA => {
                if (data ^ self.timers[0].control) & 0x40 != 0 {
                    (self.bits, self.left, self.waiting) = (0, 0, false);
                }
                self.timers[0].control(data);
            }
            CRB => self.timers[1].control(data),
            _ => {}
        }
    }
}

impl Chip for Cia {
    type In = In;
    type Out = Out;

    fn out(&self) -> Out {
        Out { interrupt: self.asked & self.mask != 0, pa: self.port_out(0), pb: self.port_out(1), sending: self.timers[0].control & 0x40 != 0 }
    }

    fn clock(&mut self, pins: &In) {
        // Reading the interrupts clears what was there, not what this clock brings.
        if let Some((register, None)) = pins.access {
            self.was_read(register & 15);
        }
        let counted = pins.serial.is_some();
        let a = {
            let by_pin = self.timers[0].control & 0x20 != 0;
            self.timers[0].clock(!by_pin || counted)
        };
        let b = {
            let counting = match self.timers[1].control >> 5 & 3 {
                0 => true,
                1 => counted,
                // Timer A's running out, with the CNT pin high in mode 3, which nothing on an Amiga pulls down.
                _ => a,
            };
            self.timers[1].clock(counting)
        };
        self.asked |= u8::from(a) | u8::from(b) << 1;
        if pins.tick && !self.stopped {
            self.ticks = (self.ticks + 1) & 0xFF_FFFF;
            if self.ticks == self.alarm {
                self.asked |= 4;
            }
        }
        // The serial register: in by the CNT pin, out by timer A.
        if self.timers[0].control & 0x40 == 0 {
            if let Some(bit) = pins.serial {
                self.shift = self.shift << 1 | u8::from(bit);
                self.bits += 1;
                if self.bits == 8 {
                    self.bits = 0;
                    self.serial = self.shift;
                    self.asked |= 8;
                }
            }
        } else if a {
            if self.left > 0 {
                self.left -= 1;
                if self.left == 0 {
                    self.asked |= 8;
                }
            }
            if self.left == 0 && self.waiting {
                self.waiting = false;
                self.left = 16;
            }
        }
        if self.flag && !pins.flag {
            self.asked |= 16;
        }
        self.flag = pins.flag;
        if let Some((register, Some(data))) = pins.access {
            self.write(register & 15, data);
        }
    }
}

//! Just enough of a Commodore 64 to run SID tunes: 64K of RAM with the processor port's banking, the two CIAs'
//! timers and interrupts, the VIC's raster counter and raster interrupt, the SIDs, and a few bytes of KERNAL
//! (the interrupt entry points and their vectors) so the usual interrupt chain works. No BASIC, KERNAL or
//! character ROMs, no keyboard, no VIC pictures or badline stolen cycles.

use crate::m6502_cpu::{Bus, Cpu};

pub const PAL_CLOCK: u32 = 985_248;
pub const NTSC_CLOCK: u32 = 1_022_727;
/// The address the processor returns to when a routine called by the player ends (or idles at, between interrupts).
pub const SENTINEL: u16 = 0xFFF8;

/// The fake KERNAL: the interrupt routines and what the vectors point to (the ROM isn't here, its entry points are).
const KERNAL: &[(u16, &[u8])] = &[
    // $EA31: the IRQ routine, here just ending at $EA81's pulls and RTI.
    (0xEA31, &[0x4C, 0x81, 0xEA]),
    (0xEA81, &[0x68, 0xA8, 0x68, 0xAA, 0x68, 0x40]),
    // $FE43: NMI entry: SEI, JMP ($0318); $FE47 the routine the vector points at.
    (0xFE43, &[0x78, 0x6C, 0x18, 0x03]),
    (0xFE47, &[0x48, 0x8A, 0x48, 0x98, 0x48, 0x4C, 0xBC, 0xFE]),
    (0xFEBC, &[0x68, 0xA8, 0x68, 0xAA, 0x68, 0x40]),
    // $FF48: IRQ/BRK entry: push the registers, JMP ($0314), or ($0316) for BRK.
    (0xFF48, &[0x48, 0x8A, 0x48, 0x98, 0x48, 0xBA, 0xBD, 0x04, 0x01, 0x29, 0x10, 0xF0, 0x03, 0x6C, 0x16, 0x03, 0x6C, 0x14, 0x03]),
    // The hardware vectors: NMI, reset, IRQ.
    (0xFFFA, &[0x43, 0xFE, 0xE2, 0xFC, 0x48, 0xFF]),
];

fn kernal_byte(address: u16) -> Option<u8> {
    KERNAL.iter().find(|(at, bytes)| address >= *at && usize::from(address - at) < bytes.len()).map(|(at, bytes)| bytes[usize::from(address - at)])
}

#[derive(Clone, Default)]
struct Cia {
    ta_latch: u16,
    tb_latch: u16,
    ta: u32,
    tb: u32,
    cra: u8,
    crb: u8,
    mask: u8,
    flags: u8,
    pra: u8,
    prb: u8,
    ddra: u8,
    ddrb: u8,
    last: u64,
}

/// Runs a timer `n` cycles (or pulses): how many times it underflowed.
fn run_timer(count: &mut u32, latch: u16, n: u64, one_shot: bool, running: &mut bool) -> u64 {
    if n <= u64::from(*count) {
        *count -= n as u32;
        return 0;
    }
    let rest = n - u64::from(*count) - 1;
    if one_shot {
        *running = false;
        *count = u32::from(latch);
        return 1;
    }
    let period = u64::from(latch) + 1;
    *count = (u64::from(latch) - rest % period) as u32;
    1 + rest / period
}

impl Cia {
    fn new() -> Cia {
        Cia { ddra: 0, ddrb: 0, pra: 0xFF, prb: 0xFF, ..Cia::default() }
    }

    fn sync(&mut self, now: u64) {
        let n = now.saturating_sub(self.last);
        self.last = now;
        if n == 0 {
            return;
        }
        let mut under_a = 0;
        if self.cra & 1 != 0 && self.cra & 0x20 == 0 {
            let mut running = true;
            under_a = run_timer(&mut self.ta, self.ta_latch, n, self.cra & 8 != 0, &mut running);
            if !running {
                self.cra &= !1;
            }
        }
        if under_a > 0 {
            self.flags |= 1;
        }
        if self.crb & 1 != 0 {
            let pulses = match (self.crb >> 5) & 3 {
                0 => Some(n),
                2 | 3 => Some(under_a),
                _ => None,
            };
            if let Some(p) = pulses.filter(|&p| p > 0) {
                let mut running = true;
                if run_timer(&mut self.tb, self.tb_latch, p, self.crb & 8 != 0, &mut running) > 0 {
                    self.flags |= 2;
                }
                if !running {
                    self.crb &= !1;
                }
            }
        }
    }

    fn irq(&self) -> bool {
        self.flags & self.mask & 0x1F != 0
    }

    fn read(&mut self, reg: u8, now: u64) -> u8 {
        self.sync(now);
        match reg & 15 {
            0 => (self.pra & self.ddra) | !self.ddra,
            1 => (self.prb & self.ddrb) | !self.ddrb,
            2 => self.ddra,
            3 => self.ddrb,
            4 => self.ta as u8,
            5 => (self.ta >> 8) as u8,
            6 => self.tb as u8,
            7 => (self.tb >> 8) as u8,
            13 => {
                let v = self.flags | if self.irq() { 0x80 } else { 0 };
                self.flags = 0;
                v
            }
            14 => self.cra & !0x10,
            15 => self.crb & !0x10,
            _ => 0,
        }
    }

    fn write(&mut self, reg: u8, v: u8, now: u64) {
        self.sync(now);
        match reg & 15 {
            0 => self.pra = v,
            1 => self.prb = v,
            2 => self.ddra = v,
            3 => self.ddrb = v,
            4 => self.ta_latch = (self.ta_latch & 0xFF00) | u16::from(v),
            5 => {
                self.ta_latch = (self.ta_latch & 0x00FF) | (u16::from(v) << 8);
                if self.cra & 1 == 0 {
                    self.ta = u32::from(self.ta_latch);
                }
            }
            6 => self.tb_latch = (self.tb_latch & 0xFF00) | u16::from(v),
            7 => {
                self.tb_latch = (self.tb_latch & 0x00FF) | (u16::from(v) << 8);
                if self.crb & 1 == 0 {
                    self.tb = u32::from(self.tb_latch);
                }
            }
            13 => {
                if v & 0x80 != 0 {
                    self.mask |= v & 0x1F;
                } else {
                    self.mask &= !(v & 0x1F);
                }
            }
            14 => {
                if v & 0x10 != 0 {
                    self.ta = u32::from(self.ta_latch);
                }
                self.cra = v & !0x10;
            }
            15 => {
                if v & 0x10 != 0 {
                    self.tb = u32::from(self.tb_latch);
                }
                self.crb = v & !0x10;
            }
            _ => {}
        }
    }
}

/// The memory and chips the processor sees.
pub struct Mem {
    pub ram: Vec<u8>,
    color: [u8; 1024],
    pub cycle: u64,
    ddr: u8,
    port: u8,
    cia: [Cia; 2],
    vic: [u8; 64],
    vic_flags: u8,
    vic_last: u64,
    frame: u64,
    line: u64,
    /// Where each SID is, and the chip number its writes are sent to.
    pub sids: Vec<u16>,
    /// The SID writes made: cycle, chip, register, value.
    pub writes: Vec<(u64, usize, u16, u8)>,
}

impl Mem {
    /// Sets the processor port (the banking), as a player does for the tune.
    pub fn port_set(&mut self, value: u8) {
        self.port = value;
    }

    fn processor_port(&self) -> u8 {
        (self.port & self.ddr) | !self.ddr
    }

    /// Whether the I/O chips are where $D000 to $DFFF is.
    fn io_visible(&self) -> bool {
        let p = self.processor_port();
        p & 3 != 0 && p & 4 != 0
    }

    fn vic_sync(&mut self) {
        let now = self.cycle;
        if now <= self.vic_last {
            return;
        }
        let compare = u64::from(self.vic[0x12]) | (u64::from(self.vic[0x11] & 0x80) << 1);
        let offset = compare * self.line;
        let count = |x: u64| if x < offset { 0 } else { (x - offset) / self.frame + 1 };
        if count(now) > count(self.vic_last) {
            self.vic_flags |= 1;
        }
        self.vic_last = now;
    }

    fn raster(&self) -> u64 {
        (self.cycle % self.frame) / self.line
    }

    fn sync(&mut self) {
        let now = self.cycle;
        self.cia[0].sync(now);
        self.cia[1].sync(now);
        self.vic_sync();
    }

    fn irq_line(&self) -> bool {
        self.cia[0].irq() || (self.vic_flags & self.vic[0x1A] & 15 != 0)
    }

    fn nmi_line(&self) -> bool {
        self.cia[1].irq()
    }

    /// Which SID an address is in, and the register: the first one is repeated through $D400-$D7FF.
    fn sid_at(&self, a: u16) -> Option<(usize, u16)> {
        if !(0xD400..0xE000).contains(&a) {
            return None;
        }
        if let Some(i) = self.sids.iter().position(|&b| (b..b + 0x20).contains(&a)) {
            return Some((i, a - self.sids[i]));
        }
        (a < 0xD800).then_some((0, a & 0x1F))
    }

    fn io_read(&mut self, a: u16) -> u8 {
        let now = self.cycle;
        if let Some((_, reg)) = self.sid_at(a) {
            // The oscillator and envelope of voice 3 aren't known here (the chip runs as the sound is made): the
            // oscillator reads as a changing number, the envelope as nothing.
            return match reg {
                0x19 | 0x1A => 0xFF,
                0x1B => ((now.wrapping_mul(0x9E37_79B9) >> 11) & 0xFF) as u8,
                _ => 0,
            };
        }
        match a {
            0xD000..=0xD3FF => {
                self.vic_sync();
                let r = (a & 0x3F) as usize;
                match r {
                    0x11 => (self.vic[0x11] & 0x7F) | (((self.raster() >> 8) as u8 & 1) << 7),
                    0x12 => self.raster() as u8,
                    0x19 => self.vic_flags | 0x70 | if self.vic_flags & self.vic[0x1A] & 15 != 0 { 0x80 } else { 0 },
                    0x1A => self.vic[0x1A] | 0xF0,
                    0x1E | 0x1F => 0,
                    r if r < 0x2F => self.vic[r],
                    _ => 0xFF,
                }
            }
            0xD800..=0xDBFF => self.color[usize::from(a - 0xD800)] | 0xF0,
            0xDC00..=0xDCFF => self.cia[0].read(a as u8, now),
            0xDD00..=0xDDFF => self.cia[1].read(a as u8, now),
            _ => 0xFF,
        }
    }

    fn io_write(&mut self, a: u16, v: u8) {
        let now = self.cycle;
        if let Some((chip, reg)) = self.sid_at(a) {
            self.writes.push((now, chip, reg, v));
            return;
        }
        match a {
            0xD000..=0xD3FF => {
                self.vic_sync();
                let r = (a & 0x3F) as usize;
                if r == 0x19 {
                    self.vic_flags &= !(v & 15);
                } else if r < 0x40 {
                    self.vic[r] = v;
                }
            }
            0xD800..=0xDBFF => self.color[usize::from(a - 0xD800)] = v & 15,
            0xDC00..=0xDCFF => self.cia[0].write(a as u8, v, now),
            0xDD00..=0xDDFF => self.cia[1].write(a as u8, v, now),
            _ => {}
        }
    }
}

impl Bus for Mem {
    fn read(&mut self, a: u16) -> u8 {
        let v = match a {
            0 => self.ddr,
            1 => self.processor_port(),
            0xD000..=0xDFFF if self.io_visible() => self.io_read(a),
            0xD000..=0xDFFF if self.processor_port() & 3 != 0 => 0,
            0xE000..=0xFFFF if self.processor_port() & 2 != 0 => kernal_byte(a).unwrap_or(self.ram[usize::from(a)]),
            _ => self.ram[usize::from(a)],
        };
        self.cycle += 1;
        v
    }

    fn write(&mut self, a: u16, v: u8) {
        match a {
            0 => self.ddr = v,
            1 => self.port = v,
            0xD000..=0xDFFF if self.io_visible() => self.io_write(a, v),
            _ => self.ram[usize::from(a)] = v,
        }
        self.cycle += 1;
    }
}

pub struct C64 {
    pub cpu: Cpu,
    pub m: Mem,
    pub clock: u32,
    pub frame_cycles: u32,
    nmi_before: bool,
}

impl C64 {
    pub fn new(ntsc: bool, sids: Vec<u16>) -> C64 {
        let (frame, line) = if ntsc { (17_095u64, 65u64) } else { (19_656, 63) };
        let mut ram = vec![0u8; 65536];
        let r = &mut ram;
        // What the KERNAL leaves: the vectors, and the PAL flag.
        r[0x314..0x31A].copy_from_slice(&[0x31, 0xEA, 0x66, 0xFE, 0x47, 0xFE]);
        r[0x2A6] = u8::from(!ntsc);
        let mut m = Mem { ram, color: [0; 1024], cycle: 0, ddr: 0x2F, port: 0x37, cia: [Cia::new(), Cia::new()], vic: [0; 64], vic_flags: 0, vic_last: 0, frame, line, sids, writes: Vec::new() };
        m.vic[0x11] = 0x1B;
        m.vic[0x18] = 0x15;
        // CIA 1's timer A as the KERNAL has it running: the 60 Hz tick.
        let tick = if ntsc { 17_045 } else { 16_421 };
        m.cia[0].ta_latch = tick;
        m.cia[0].ta = u32::from(tick);
        m.cia[0].cra = 1;
        m.cia[0].mask = 1;
        let cpu = Cpu { s: 0xFF, ..Cpu::default() };
        C64 { cpu, m, clock: if ntsc { NTSC_CLOCK } else { PAL_CLOCK }, frame_cycles: frame as u32, nmi_before: false }
    }

    /// Loads bytes into RAM at an address.
    pub fn load(&mut self, at: u16, bytes: &[u8]) {
        let at = usize::from(at);
        let n = bytes.len().min(0x10000 - at);
        self.m.ram[at..at + n].copy_from_slice(&bytes[..n]);
    }

    /// CIA 1's timer A latch now: the speed a tune has set for itself.
    pub fn cia1_timer(&self) -> u16 {
        self.m.cia[0].ta_latch
    }

    fn interrupt(&mut self, vector: u16, from_sentinel: bool) {
        let pc = if from_sentinel { SENTINEL } else { self.cpu.pc };
        self.m.read(pc);
        self.m.read(pc);
        let s = u16::from(self.cpu.s);
        self.m.write(0x100 | s, (pc >> 8) as u8);
        self.m.write(0x100 | (s.wrapping_sub(1) & 0xFF), pc as u8);
        let p = self.cpu.status(false);
        self.m.write(0x100 | (s.wrapping_sub(2) & 0xFF), p);
        self.cpu.s = self.cpu.s.wrapping_sub(3);
        self.cpu.i = true;
        let lo = self.m.read(vector);
        let hi = self.m.read(vector + 1);
        self.cpu.pc = u16::from_le_bytes([lo, hi]);
    }

    /// Runs until `until` cycles, or (when `stop_at_sentinel`) until the routine returns. True if it returned.
    /// With `interrupts` the CIAs' and the VIC's interrupts are taken, and a processor that has returned to the
    /// sentinel idles waiting for the next.
    pub fn run(&mut self, until: u64, interrupts: bool, stop_at_sentinel: bool) -> bool {
        while self.m.cycle < until {
            if self.cpu.pc == SENTINEL {
                if stop_at_sentinel {
                    return true;
                }
                // Idle: a loop that does nothing, three cycles at a time.
                self.m.cycle += 3;
            } else {
                if self.cpu.jammed {
                    self.m.cycle = until;
                    return false;
                }
                self.cpu.step(&mut self.m);
            }
            self.m.sync();
            if interrupts {
                let nmi = self.m.nmi_line();
                let edge = nmi && !self.nmi_before;
                self.nmi_before = nmi;
                let idle = self.cpu.pc == SENTINEL;
                if edge {
                    self.interrupt(0xFFFA, idle);
                } else if self.m.irq_line() && !self.cpu.i {
                    self.interrupt(0xFFFE, idle);
                }
            }
        }
        false
    }

    /// Calls a routine: A set, the stack where a return ends at the sentinel. True if it came back within
    /// `most` cycles.
    pub fn call(&mut self, address: u16, a: u8, most: u64, interrupts: bool) -> bool {
        self.cpu.a = a;
        self.cpu.x = 0;
        self.cpu.y = 0;
        self.cpu.s = 0xFF;
        self.cpu.d = false;
        self.cpu.jammed = false;
        let ret = SENTINEL.wrapping_sub(1);
        self.m.ram[0x1FF] = (ret >> 8) as u8;
        self.m.ram[0x1FE] = ret as u8;
        self.cpu.s = 0xFD;
        self.cpu.pc = address;
        let until = self.m.cycle + most;
        self.run(until, interrupts, true)
    }
}

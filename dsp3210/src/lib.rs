//! AT&T's DSP3210: a 32-bit floating-point signal processor that shares a computer's memory, which Commodore put on the
//! board of an Amiga that was never sold. Written from AT&T's *DSP3210 Information Manual* (1991) alone.
//!
//! An instruction is four clocks long, and what's called its pipeline shows: an accumulator reaches the multiplier three
//! instructions after it's calculated, what's stored reaches memory after four, and a branch waits for one. All of that is
//! as the manual has it, since programs count on it. The serial port (`port`) sends and takes whole words, at the times
//! whatever's wired to it says.
//!
//! The manual describes what its boot ROM does but the ROM isn't here; `boot` does the same: wait for interrupt 1, take the
//! address to start at from external address 0, put 0 there, and go.

pub mod asm;
pub mod disasm;
pub mod float;
mod port;
pub mod rules;
#[cfg(test)]
mod tests;

use float::Raw;
use port::Port;

/// Nothing's at an address outside, or it can't be had that way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusError;

/// What's outside, big endian.
pub trait Bus {
    fn read(&mut self, address: u32, size: Size) -> Result<u32, BusError>;
    fn write(&mut self, address: u32, size: Size, data: u32) -> Result<(), BusError>;
    /// The DSP's clocks for an access there; two at the least.
    fn clocks(&self, _address: u32) -> u32 {
        2
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Size {
    Byte = 1,
    Half = 2,
    Word = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Level {
    /// Held in reset.
    Reset,
    Boot,
    Base,
    Interrupt,
    /// After an error; whether it was one that can't be masked.
    Error(bool),
    /// After another. Only a reset gets out of it.
    Dead,
}

/// Which of the exceptions, as the vector table has them.
pub const BUS_ERROR: u32 = 1;
pub const ILLEGAL: u32 = 2;
pub const ADDRESS_ERROR: u32 = 4;
pub const OVERFLOW: u32 = 5;
pub const NOT_A_NUMBER: u32 = 6;
pub const EXTERNAL_0: u32 = 8;
pub const TIMER: u32 = 9;
pub const ARRIVED: u32 = 11;
pub const SENT: u32 = 12;
pub const FRAME_IN: u32 = 13;
pub const FRAME_OUT: u32 = 14;
pub const EXTERNAL_1: u32 = 15;
/// Those of the serial port.
const OF_PORT: u16 = 0xF << ARRIVED;

#[derive(Clone, Copy, Default, Debug)]
#[derive(limoniter_kept::Kept)]
struct Loop {
    start: u32,
    length: u32,
    /// Instructions until its end, this time round, and times left after this one.
    left: u32,
    times: u32,
    /// `dolock` and `doblock`: no interrupts.
    locked: bool,
}

#[derive(Clone, Copy, Default, Debug)]
#[derive(limoniter_kept::Kept)]
struct Store {
    address: u32,
    data: u32,
    /// Bytes, or 0 for none.
    size: u8,
}

/// An accumulator that an instruction changed, and what it had been. The one that isn't any is `NONE`.
#[derive(Clone, Copy)]
#[derive(limoniter_kept::Kept)]
struct Was {
    n: usize,
    value: Raw,
}
const NONE: Was = Was { n: 4, value: 0 };

/// What an interrupt keeps and `ireturn` brings back.
#[derive(Clone, Copy)]
#[derive(limoniter_kept::Kept)]
struct Shadow {
    a: [Raw; 4],
    was: [Was; 2],
    flags: [u8; 4],
    ca: u8,
    dauc: u8,
    ctr: u8,
    repeat: Option<Loop>,
    irsh: u32,
    pcsh: u32,
}

#[derive(limoniter_kept::Kept)]
pub struct Dsp {
    /// r0, which is 0, to r22.
    pub r: [u32; 23],
    /// The instruction to be done next, and the one after.
    pub pc: u32,
    next: u32,
    /// The accumulators now; what the last instruction and the one before changed; and what this one has.
    a: [Raw; 4],
    was: [Was; 2],
    changed: Was,
    /// The DAU's flags after the last instruction and the three before.
    flags: [u8; 4],
    /// The CAU's: n, z, v and c, from bit 0.
    ca: u8,
    pub dauc: u8,
    ctr: u8,
    pub emr: u16,
    pub pcw: u16,
    stores: [Store; 4],
    turn: usize,
    repeat: Option<Loop>,
    pub level: Level,
    /// `waiti`: 2 with an instruction to do first, 1 after it.
    waiting: u8,
    /// Interrupts aren't taken after the last instruction.
    held: bool,
    shadow: Shadow,
    /// Interrupt requests from outside, true when asserted (the pins are low).
    pub request: [bool; 2],
    /// Which have been acknowledged, for whoever asked to take away.
    pub acknowledged: [bool; 2],
    timer_due: bool,
    tcon: u8,
    timer: u32,
    reload: u32,
    /// Clocks the timer hasn't counted yet.
    ticks: u32,
    toggle: bool,
    pub bioc: u8,
    pub bio: u8,
    /// The pins as they're driven from outside.
    pub pins: u8,
    port: Port,
    /// The serial port's SY pin, which begins a frame.
    pub sync: bool,
    /// Its two kilowords, from $E000 of its own 64 KB.
    ram: Box<[u32; 2048]>,
    /// Clocks of accesses outside, in this instruction.
    outside: u32,
    /// Errors in this instruction, a bit each.
    faults: u32,
    /// The last instruction was `ireturn`, which has no part in what the pipeline had before the interrupt.
    returned: bool,
    pub clocks: u64,
    /// What the instruction in a loop of one was, which is fetched once.
    kept: Option<(u32, u32)>,
}

const CA_N: u8 = 1;
const CA_Z: u8 = 2;
const CA_V: u8 = 4;
const CA_C: u8 = 8;
/// `pcw`: which end of a word has the lowest address, and where the chip's own memory is.
const BIG: u16 = 1 << 8;
const COMPUTER: u16 = 1 << 10;
const FIXED: u16 = 1 << 13;

impl Default for Dsp {
    fn default() -> Dsp {
        Dsp::new()
    }
}

impl Dsp {
    pub fn new() -> Dsp {
        Dsp {
            r: [0; 23], pc: 0, next: 4, a: [0; 4], was: [NONE; 2], changed: NONE, flags: [0; 4], ca: 0, dauc: 0, ctr: 0, emr: 0, pcw: 0, stores: [Store::default(); 4],
            turn: 0, repeat: None, level: Level::Reset, waiting: 0, held: false, shadow: Shadow { a: [0; 4], was: [NONE; 2], flags: [0; 4], ca: 0, dauc: 0, ctr: 0, repeat: None, irsh: 0, pcsh: 0 }, request: [false; 2],
            acknowledged: [false; 2], timer_due: false, tcon: 0, timer: !0, reload: !0, ticks: 0, toggle: false, bioc: 0, bio: 0, pins: 0xFF,
            port: Port::default(), sync: false, ram: Box::new([0; 2048]), outside: 0, faults: 0, returned: false, clocks: 0, kept: None,
        }
    }

    /// The reset pin: held there while it's true. Its registers and memory keep what they had where the manual says so.
    pub fn reset(&mut self, held: bool) {
        if held {
            self.level = Level::Reset;
        } else if self.level == Level::Reset {
            self.r[22] = 0;
            self.r[20] = self.pc;
            (self.dauc, self.emr, self.tcon, self.timer, self.reload, self.bioc, self.bio) = (0, 0, 0, !0, !0, 0, 0);
            self.pcw = 0x38F;
            for (bit, pin) in [(10, 7), (11, 6), (12, 5), (13, 4)] {
                self.pcw |= (self.pins as u16 >> pin & 1) << bit;
            }
            self.port = Port::default();
            self.stores = [Store::default(); 4];
            (self.repeat, self.kept, self.faults) = (None, None, 0);
            (self.waiting, self.held, self.timer_due) = (0, false, false);
            (self.pc, self.next) = (0, 4);
            self.level = if self.pcw & COMPUTER != 0 { Level::Boot } else { Level::Base };
        }
    }

    /// An accumulator as it is now, all forty bits.
    pub fn a(&self, n: usize) -> Raw {
        self.a[n & 3]
    }
    /// And as it was two instructions ago, which is how it reaches the multiplier.
    #[inline]
    fn earlier(&self, n: usize) -> Raw {
        let [last, before] = &self.was;
        if before.n == n {
            before.value
        } else if last.n == n {
            last.value
        } else {
            self.a[n]
        }
    }
    #[inline]
    fn change(&mut self, n: usize, value: Raw) {
        self.changed = Was { n, value: self.a[n] };
        self.a[n] = value;
    }
    pub fn stopped(&self) -> bool {
        matches!(self.level, Level::Reset | Level::Dead)
    }
    /// The instruction its next step will do, an interrupt's first if one is to be taken; None when it's held, starting or
    /// waiting.
    pub fn coming(&self) -> Option<u32> {
        let waits = self.waiting == 1;
        if matches!(self.level, Level::Reset | Level::Dead | Level::Boot) || waits && self.due().is_none() {
            return None;
        }
        let taken = self.level == Level::Base && (waits || !self.held) && !self.repeat.is_some_and(|l| l.locked);
        Some(self.due().filter(|_| taken).map_or(self.pc, |n| self.r[22].wrapping_add(n * 8)))
    }

    /// A byte of its own two kilowords.
    pub fn own_byte(&self, address: u32) -> Option<u8> {
        self.own(address & !3).map(|at| self.ram[at].to_be_bytes()[address as usize & 3])
    }

    /// The accumulators as they were one and two instructions ago, for a debugger: what the adder and then the multiplier
    /// are given of one that has just changed.
    pub fn accumulators_before(&self) -> [[Raw; 4]; 2] {
        let last = |n: usize| if self.was[0].n == n { self.was[0].value } else { self.a[n] };
        [std::array::from_fn(last), std::array::from_fn(|n| self.earlier(n))]
    }

    /// What's still to be put in memory, the soonest first: the instructions until then, the address, the bits and their
    /// bytes.
    pub fn stores_coming(&self) -> Vec<(u8, u32, u32, u8)> {
        (0..4u8).filter_map(|n| Some(self.stores[(self.turn + usize::from(n)) & 3]).filter(|store| store.size != 0).map(|store| (n, store.address, store.data, store.size))).collect()
    }

    /// The hardware loop it's in: its first instruction, how many it has, those left this time round, and times left.
    pub fn looping(&self) -> Option<(u32, u32, u32, u32)> {
        self.repeat.map(|l| (l.start, l.length, l.left, l.times))
    }

    /// The flags now, of the CAU and of the DAU: n, z, v and c from bit 0; and the DAU's that a branch now would go by.
    pub fn flags(&self) -> (u8, u8, u8) {
        (self.ca, self.flags[0], self.flags[3])
    }

    /// Nothing will happen until somebody outside does something.
    #[inline]
    pub fn idle(&self) -> bool {
        match self.level {
            Level::Reset | Level::Dead => true,
            Level::Boot => !self.request[1],
            _ => self.waiting == 1 && self.due().is_none() && self.tcon & 1 == 0 && !self.port.look,
        }
    }
    /// `pins` where they're inputs and what's written where they're outputs.
    pub fn bio_pins(&self) -> u8 {
        let mut out = self.bio;
        if self.tcon & 0x10 != 0 {
            out = out & !2 | (if self.tcon & 4 != 0 { self.toggle } else { self.tcon & 8 == 0 } as u8) << 1;
        }
        self.pins & !self.bioc | out & self.bioc
    }

    /// Does an instruction, or whatever else there is to do, and says how many clocks it took.
    pub fn step(&mut self, bus: &mut impl Bus) -> u32 {
        let clocks = match self.level {
            Level::Reset | Level::Dead => 4,
            Level::Boot => self.boot(bus),
            _ => self.instruction(bus),
        };
        self.clocks += clocks as u64;
        if self.tcon & 1 != 0 {
            self.count(clocks);
        }
        if self.port.look {
            return clocks + self.move_serial(bus);
        }
        clocks
    }

    /// What DMA there is to do for the serial port, in clocks.
    #[cold]
    fn move_serial(&mut self, bus: &mut impl Bus) -> u32 {
        self.port.look = false;
        self.outside = 0;
        let (out, into) = self.port.sizes();
        let size = |bytes: u32| match bytes {
            1 => Size::Byte,
            2 => Size::Half,
            _ => Size::Word,
        };
        if self.port.into.on && let Some(word) = self.port.arrived.take() {
            let at = self.port.into.step(into);
            self.save(bus, at, size(into), word);
        }
        if self.port.out.on && self.port.leaving.is_none() {
            let at = self.port.out.step(out);
            self.port.leaving = Some(self.load(bus, at, size(out)));
        }
        self.clocks += u64::from(self.outside);
        self.outside
    }

    /// The word the serial port has sent, if it had one, its first bit at the top.
    pub fn sent(&mut self) -> Option<u32> {
        self.port.sent()
    }

    /// A word that's come to it, its first bit at the top.
    pub fn received(&mut self, word: u32) {
        self.port.received(word);
    }

    /// Clocks for each word that goes out, if the DSP's what times them.
    pub fn serial_clock(&self) -> Option<u32> {
        self.port.own_clock()
    }

    fn boot(&mut self, bus: &mut impl Bus) -> u32 {
        if !self.request[1] {
            return 4;
        }
        self.acknowledged[1] = true;
        self.pcw &= !COMPUTER;
        self.outside = 0;
        let start = self.load(bus, 0, Size::Word);
        self.save(bus, 0, Size::Word, 0);
        self.level = Level::Base;
        (self.pc, self.next) = (start & !3, (start & !3).wrapping_add(4));
        // (Chosen: about what so short a program would take.)
        self.check_fault();
        self.outside + 40
    }

    fn count(&mut self, clocks: u32) {
        let each = match self.tcon >> 5 {
            0 => 2,
            1 => 4,
            _ => return,
        };
        self.ticks += clocks;
        while self.ticks >= each {
            self.ticks -= each;
            if self.timer == 0 {
                if self.tcon & 2 == 0 {
                    self.ticks = 0;
                    return;
                }
                self.timer = self.reload;
            } else {
                self.timer -= 1;
            }
            if self.timer == 0 {
                self.timer_due = true;
                self.toggle ^= true;
            }
        }
    }

    /// The interrupt to be taken, if there's one.
    #[inline]
    fn due(&self) -> Option<u32> {
        let port = &self.port;
        let serial = [(ARRIVED, port.arrived.is_some()), (SENT, port.leaving.is_none()), (FRAME_IN, port.into.ended), (FRAME_OUT, port.out.ended)];
        [(EXTERNAL_0, self.request[0]), (TIMER, self.timer_due)]
            .into_iter()
            .chain(serial.into_iter().filter(|_| self.emr & OF_PORT != 0))
            .chain([(EXTERNAL_1, self.request[1])])
            .find_map(|(n, on)| (on && self.emr >> n & 1 != 0).then_some(n))
    }

    #[inline]
    fn instruction(&mut self, bus: &mut impl Bus) -> u32 {
        self.outside = 0;
        let mut extra = 0;
        if self.waiting == 1 {
            if self.due().is_none() {
                return 4;
            }
            self.held = false;
        }
        self.waiting /= 2;
        if (self.request[0] | self.request[1] | self.timer_due | (self.emr & OF_PORT != 0)) && self.level == Level::Base && !self.held && !self.repeat.is_some_and(|l| l.locked)
            && let Some(n) = self.due()
        {
            self.interrupt(bus, n);
            extra = 8;
        }
        self.held = false;
        let store = self.stores[self.turn];
        if store.size != 0 {
            self.stores[self.turn].size = 0;
            match self.own(store.address) {
                Some(at) if store.size == 4 => self.ram[at] = store.data,
                _ => self.put(bus, store),
            }
        }
        let at = self.pc;
        let word = match self.kept {
            Some((address, word)) if address == at => word,
            // Most of a program is in the chip's own memory, where there's nothing to wait for.
            _ if let Some(at) = self.own(at) => self.ram[at],
            _ => {
                let word = self.load(bus, at, Size::Word);
                self.kept = self.repeat.filter(|l| l.length == 1 && l.start == at).map(|_| (at, word));
                word
            }
        };
        if self.check_fault() {
            return self.outside.max(4) + 12;
        }
        self.pc = self.next;
        self.next = self.next.wrapping_add(4);
        self.changed = NONE;
        let flags = self.flags[0];
        let ran = self.repeat.is_some();
        self.execute(bus, word);
        self.r[0] = 0;
        if !std::mem::take(&mut self.returned) {
            self.was = [self.changed, self.was[0]];
            self.flags = [self.flags[0], flags, self.flags[1], self.flags[2]];
        }
        self.turn = (self.turn + 1) & 3;
        if ran && word >> 26 != 0x23 && let Some(l) = &mut self.repeat {
            l.left -= 1;
            if l.left == 0 {
                if l.times == 0 {
                    self.repeat = None;
                    self.kept = None;
                } else {
                    l.times -= 1;
                    l.left = l.length;
                    (self.pc, self.next) = (l.start, l.start.wrapping_add(4));
                }
            }
        }
        if self.check_fault() {
            extra += 12;
        }
        self.outside.max(4) + extra
    }

    fn interrupt(&mut self, bus: &mut impl Bus, n: u32) {
        self.drain(bus);
        self.shadow = Shadow {
            a: self.a, was: self.was, flags: self.flags, ca: self.ca, dauc: self.dauc, ctr: self.ctr, repeat: self.repeat, irsh: self.pc, pcsh: self.next,
        };
        match n {
            EXTERNAL_0 => self.acknowledged[0] = true,
            EXTERNAL_1 => self.acknowledged[1] = true,
            TIMER => self.timer_due = false,
            FRAME_IN => self.port.into.ended = false,
            FRAME_OUT => self.port.out.ended = false,
            // These two go when the port's buffer is read or written.
            _ => {}
        }
        (self.repeat, self.kept) = (None, None);
        self.level = Level::Interrupt;
        self.pc = self.r[22].wrapping_add(n * 8);
        self.next = self.pc.wrapping_add(4);
    }

    /// Whatever's still on its way to memory, in its order.
    fn drain(&mut self, bus: &mut impl Bus) {
        for i in 0..4 {
            let store = std::mem::take(&mut self.stores[(self.turn + i) & 3]);
            self.put(bus, store);
        }
    }
    fn put(&mut self, bus: &mut impl Bus, store: Store) {
        match store.size {
            0 => {}
            1 => self.save(bus, store.address, Size::Byte, store.data),
            2 => self.save(bus, store.address, Size::Half, store.data),
            _ => self.save(bus, store.address, Size::Word, store.data),
        }
    }

    /// Goes to the handler of an error, if there's been one.
    #[inline]
    fn check_fault(&mut self) -> bool {
        self.faults != 0 && self.fault()
    }
    #[cold]
    fn fault(&mut self) -> bool {
        let faults = std::mem::take(&mut self.faults);
        let always = 1 << BUS_ERROR | 1 << ILLEGAL;
        let faults = faults & (always | if matches!(self.level, Level::Error(_)) { 0 } else { self.emr as u32 });
        if faults == 0 {
            return false;
        }
        let n = faults.trailing_zeros();
        let maskable = n >= ADDRESS_ERROR;
        if self.level == Level::Error(true) {
            self.level = Level::Dead;
            return true;
        }
        self.stores = [Store::default(); 4];
        (self.repeat, self.kept, self.waiting) = (None, None, 0);
        self.tcon &= !1;
        self.pcw &= !FIXED;
        self.r[20] = self.pc;
        self.pc = self.r[22].wrapping_add(n * 8);
        self.next = self.pc.wrapping_add(4);
        self.level = Level::Error(!maskable);
        true
    }
    fn fail(&mut self, n: u32) {
        self.faults |= 1 << n;
    }

    /// Where in the chip's own 64 KB, if it's there.
    fn inside(&self, address: u32) -> Option<u32> {
        let base = if self.pcw & COMPUTER != 0 { 0 } else { 0x5003 };
        (address >> 16 == base).then_some(address & 0xFFFF)
    }
    fn aligned(&mut self, address: u32, size: Size) -> u32 {
        let off = address & (size as u32 - 1);
        if off != 0 {
            self.fail(ADDRESS_ERROR);
        }
        address - off
    }
    /// How far up a word something is.
    fn shift(&self, address: u32, size: Size) -> u32 {
        let from_low = if self.pcw & BIG != 0 { 4 - size as u32 - (address & 3) } else { address & 3 };
        from_low * 8
    }

    /// A word of the chip's own memory, which is most of what programs use, when it's the way round it's kept.
    #[inline(always)]
    fn own(&self, address: u32) -> Option<usize> {
        let base = if self.pcw & COMPUTER != 0 { 0 } else { 0x5003_0000 };
        (address ^ base < 0x1_0000 && address & 0xE003 == 0xE000 && self.pcw & BIG != 0).then_some(address as usize >> 2 & 2047)
    }
    #[inline(always)]
    fn load_word(&mut self, bus: &mut impl Bus, address: u32) -> u32 {
        match self.own(address) {
            Some(at) => self.ram[at],
            None => self.load(bus, address, Size::Word),
        }
    }

    pub fn load(&mut self, bus: &mut impl Bus, address: u32, size: Size) -> u32 {
        let address = self.aligned(address, size);
        let Some(at) = self.inside(address) else {
            self.outside += bus.clocks(address);
            return bus.read(address, size).unwrap_or_else(|BusError| {
                self.fail(BUS_ERROR);
                0
            });
        };
        let mask = !0 >> (32 - 8 * size as u32);
        match at {
            0xE000.. => self.ram[(at as usize >> 2) & 2047] >> self.shift(address, size) & mask,
            0x400..0x800 => {
                if at & 0xFFC == 0x404 {
                    self.port.arrived = None;
                }
                self.register(at)
            }
            _ => 0,
        }
    }
    pub fn save(&mut self, bus: &mut impl Bus, address: u32, size: Size, data: u32) {
        let address = self.aligned(address, size);
        let Some(at) = self.inside(address) else {
            self.outside += bus.clocks(address);
            if bus.write(address, size, data).is_err() {
                self.fail(BUS_ERROR);
            }
            return;
        };
        match at {
            0xE000.. => {
                let shift = self.shift(address, size);
                let mask = (!0 >> (32 - 8 * size as u32)) << shift;
                let word = &mut self.ram[(at as usize >> 2) & 2047];
                *word = *word & !mask | data << shift & mask;
            }
            0x400..0x800 => self.set_register(at, data),
            _ => {}
        }
    }

    fn register(&self, at: u32) -> u32 {
        match at & 0xFFC {
            0x410 => self.tcon as u32,
            0x414 => self.timer,
            0x418 => self.bioc as u32,
            0x41C => (0..8).map(|n| (self.bio_pins() as u32 >> n & 1 | (self.bio as u32 >> n & 1) << 1) << (2 * n)).sum(),
            at => self.port.read(at),
        }
    }
    fn set_register(&mut self, at: u32, data: u32) {
        match at & 0xFFC {
            0x410 => self.tcon = data as u8,
            0x414 => (self.timer, self.reload, self.ticks) = (data, data, 0),
            0x418 => self.bioc = data as u8,
            0x41C => {
                for n in 0..8 {
                    match data >> (2 * n) & 3 {
                        0 => {}
                        1 => self.bio &= !(1 << n),
                        2 => self.bio |= 1 << n,
                        _ => self.bio ^= 1 << n,
                    }
                }
            }
            at => self.port.write(at, data),
        }
    }

    fn ps(&self) -> u32 {
        let serial = (self.port.arrived.is_some() as u32) << 8 | (self.port.leaving.is_none() as u32) << 9 | (self.sync as u32) << 10;
        self.ca as u32 | (self.flags[3] as u32) << 4 | serial | (!self.request[0] as u32) << 12 | (!self.request[1] as u32) << 13
    }

    /// A register by the code instructions have for it. `size` is what an increment of +n or -n is.
    fn get(&self, code: u32, size: u32) -> u32 {
        match code {
            0..15 => self.r[code as usize],
            15 => self.next,
            17..22 => self.r[code as usize - 2],
            22 => size.wrapping_neg(),
            23 => size,
            24..27 => self.r[code as usize - 4],
            30 => if self.level == Level::Interrupt { self.shadow.pcsh } else { self.next },
            _ => 0,
        }
    }
    fn set(&mut self, code: u32, value: u32) {
        match code {
            1..15 => self.r[code as usize] = value,
            17..22 => self.r[code as usize - 2] = value,
            24..27 => self.r[code as usize - 4] = value,
            _ => {}
        }
    }
    fn set_ca(&mut self, value: u32, v: bool, c: bool) {
        self.ca = ((value >> 31) as u8 * CA_N) | ((value == 0) as u8 * CA_Z) | (v as u8 * CA_V) | (c as u8 * CA_C);
    }

    fn condition(&self, code: u32) -> bool {
        let ca = |bits: u8| self.ca & bits != 0;
        let (less, zero) = (ca(CA_N) != ca(CA_V), ca(CA_Z));
        // The DAU's flags four instructions ago.
        let da = |bits: u8| self.flags[3] & bits != 0;
        let is = match code >> 1 {
            0 => true,
            1 => ca(CA_N),
            2 => zero,
            3 => ca(CA_V),
            4 => ca(CA_C),
            5 => less,
            6 => zero || less,
            7 => ca(CA_C) || zero,
            8 => da(float::U),
            9 => da(float::N),
            10 => da(float::Z),
            11 => da(float::V),
            12 => da(float::N | float::Z),
            // The serial port's: input full, output empty.
            16 => self.port.arrived.is_some(),
            17 => self.port.leaving.is_none(),
            20 => self.sync,
            22 => !self.request[0],
            23 => !self.request[1],
            _ => false,
        };
        is == (code & 1 != 0)
    }

    #[inline]
    fn execute(&mut self, bus: &mut impl Bus, word: u32) {
        let field = |low: u32| word >> low & 31;
        let n = word as i16 as i32 as u32;
        let ne = (word >> 21 & 0xFF) << 16 | word & 0xFFFF;
        let long = word >> 31 != 0;
        match word >> 26 {
            // if (COND) goto rB + N
            0x20 | 0x21 => {
                if self.condition(word >> 21 & 63) {
                    if field(16) == 30 && self.level == Level::Interrupt {
                        return self.ireturn();
                    }
                    self.next = self.get(field(16), 0).wrapping_add(n);
                }
                self.held = true;
            }
            // if (rM-- >= 0) goto rB + N
            0x03 => {
                let count = self.get(field(21), 0);
                let to = self.get(field(16), 0).wrapping_add(n);
                self.set(field(21), count.wrapping_sub(1));
                if count as i32 >= 0 {
                    self.next = to;
                }
                self.held = true;
            }
            0x23 => {
                let count = if word >> 25 & 1 != 0 { self.get(field(0), 0) } else { word };
                let block = word >> 23 & 1 != 0;
                let length = if block { 1 } else { (word >> 11 & 127) + 1 };
                self.repeat = Some(Loop { start: self.pc, length, left: length, times: count & 0x7FF, locked: word >> 23 & 3 != 0 });
                self.held = true;
            }
            // call rB + N (rM)
            0x04 => {
                let to = self.get(field(16), 0).wrapping_add(n);
                self.set(field(21), self.next);
                self.next = to;
                self.held = true;
            }
            0x24 => {
                let value = self.get(field(16), 0) | word << 16;
                self.set(field(21), value);
                self.set_ca(value, false, false);
            }
            0x05 | 0x25 => {
                let value = self.alu(0, self.get(field(16), 0), n, long);
                self.set(field(21), value);
            }
            0x06 | 0x26 => {
                let (f, d) = (word >> 21 & 15, field(16));
                if word >> 25 & 1 != 0 {
                    let value = self.alu(f, self.get(d, 0), n, long);
                    if f != 7 && f != 15 {
                        self.set(d, value);
                    }
                } else if self.condition(word >> 5 & 63) {
                    let step = if field(11) == 25 { 4 } else { 1 };
                    let value = self.alu(f, self.get(field(11), 0), self.get(field(0), step), long);
                    if f != 7 && f != 15 {
                        self.set(d, value);
                    }
                    self.held |= d == 25;
                }
            }
            0x07 | 0x27 => self.data_move(bus, word),
            // goto rB + M
            0x28..0x30 => {
                self.next = self.get(field(16), 0).wrapping_add(ne);
                self.held = true;
            }
            0x30..0x38 => self.set(field(16), ne),
            0x38..0x40 => {
                self.set(field(16), self.next);
                self.next = ne;
                self.held = true;
            }
            0x1E | 0x1F => self.special(bus, word),
            0x08..=0x0E | 0x10..=0x15 | 0x18..=0x1D => self.multiply(bus, word),
            _ => self.fail(ILLEGAL),
        }
    }

    fn ireturn(&mut self) {
        let s = self.shadow;
        (self.a, self.was, self.flags, self.ca, self.dauc, self.ctr, self.repeat) = (s.a, s.was, s.flags, s.ca, s.dauc, s.ctr, s.repeat);
        (self.pc, self.next) = (s.irsh, s.pcsh);
        self.level = Level::Base;
        self.returned = true;
    }

    /// The CAU's arithmetic, by the F field, with its flags.
    fn alu(&mut self, f: u32, a: u32, b: u32, long: bool) -> u32 {
        let bits = if long { 32 } else { 16 };
        let trim = |v: u32| if long { v } else { v as i16 as i32 as u32 };
        let low = |v: u32| if long { v } else { v & 0xFFFF };
        let n = b & 31;
        let mut sum = |a: u32, b: u32, carry: u32, less: bool| {
            let (a, b) = (low(a) as u64, if less { low(!b) } else { low(b) } as u64);
            let sum = a + b + carry as u64;
            let v = (a ^ sum) & (b ^ sum) & 1 << (bits - 1) != 0;
            let value = trim(sum as u32);
            self.set_ca(value, v, (sum >> bits & 1 != 0) != less);
            value
        };
        let (value, c) = match f {
            0 => return sum(a, b, 0, false),
            2 => return sum(b, a, 1, true),
            4 | 7 => return sum(a, b, 1, true),
            11 => {
                (a << 1 | (self.ca & CA_C != 0) as u32, a >> (bits - 1) & 1 != 0)
            }
            3 => {
                let turned = |v: u32| (low(v) << (32 - bits)).reverse_bits() as u64;
                let sum = turned(a) + turned(b);
                ((sum as u32).reverse_bits() >> (32 - bits), sum >> bits & 1 != 0)
            }
            1 => (if long { a << n } else { (a << n) & 0xFFFF }, false),
            6 => (a & !b, false),
            8 => (a ^ b, false),
            9 => (low(a) >> 1 | ((self.ca & CA_C != 0) as u32) << (bits - 1), a & 1 != 0),
            10 => (a | b, false),
            12 => (low(a) >> n, false),
            13 => (((trim(a) as i32) >> n) as u32, false),
            _ => (a & b, false),
        };
        // A shift of 16 bits to the left has nothing in the upper half of its answer, and is as negative as bit 15.
        let whole = if f == 1 { value } else { trim(value) };
        self.set_ca(trim(value), false, c);
        whole
    }

    /// Between registers and memory, or one of the chip's own.
    fn data_move(&mut self, bus: &mut impl Bus, word: u32) {
        let (w, out, h) = (word >> 21 & 7, word >> 24 & 1 != 0, word >> 16 & 31);
        let size = match w {
            0 | 1 | 4 => Size::Byte,
            2 | 3 => Size::Half,
            7 => Size::Word,
            _ => return self.fail(ILLEGAL),
        };
        let long = word >> 31 != 0;
        let chip = long && word >> 25 & 1 != 0;
        let given = if chip { self.control(h) } else { self.get(h, 0) };
        if long && !chip && word >> 10 & 1 != 0 {
            // With one of the chip's registers.
            if out {
                self.set_control(word & 31, if w == 4 { given >> 8 } else { given }, size);
            } else {
                let value = self.control(word & 31);
                self.loaded(h, w, value);
            }
            return;
        }
        let address = if long {
            let p = word >> 11 & 31;
            let address = self.get(p, 0);
            let step = self.get(word & 31, if p == 25 { 4 } else { size as u32 });
            // What's loaded wins over the step.
            self.set(p, address.wrapping_add(step));
            address
        } else {
            (if self.pcw & COMPUTER != 0 { 0 } else { 0x5003_0000 }) | word & 0xFFFF
        };
        if out {
            self.save(bus, address, size, if w == 4 { given >> 8 } else { given });
        } else {
            let value = self.load(bus, address, size);
            if chip {
                self.set_control(h, value, size);
            } else {
                self.loaded(h, w, value);
            }
            self.held = true;
        }
    }
    fn loaded(&mut self, code: u32, w: u32, value: u32) {
        let value = match w {
            0 => value & 0xFF,
            1 => value as i8 as i32 as u32,
            2 => value & 0xFFFF,
            3 => value as i16 as i32 as u32,
            4 => (value & 0xFF) << 8,
            _ => value,
        };
        self.set(code, value);
        self.set_ca(value, false, false);
    }
    fn control(&self, n: u32) -> u32 {
        match n {
            0 => self.ps(),
            8 => self.emr as u32,
            12 => self.pcw as u32,
            14 => self.dauc as u32,
            15 => self.ctr as u32,
            _ => 0,
        }
    }
    fn set_control(&mut self, n: u32, value: u32, size: Size) {
        match n {
            0 => (self.ca, self.flags[0]) = (value as u8 & 15, value as u8 >> 4),
            8 => self.emr = value as u16,
            // Soft reset, or wait for an interrupt.
            10 if size == Size::Byte => self.level = Level::Base,
            10 => self.waiting = 2,
            12 if self.pcw & FIXED == 0 => self.pcw = value as u16,
            14 => self.dauc = value as u8 & 0x7F,
            15 => self.ctr = value as u8 & 0x3F,
            _ => {}
        }
    }

    /// The address in one of a DAU instruction's fields, and the pointer moved on.
    #[inline]
    fn point(&mut self, field: u32, size: u32) -> u32 {
        let (p, i) = ((field >> 3 & 15) as usize, field & 7);
        let address = self.r[p];
        let step = match i {
            0 => 0,
            6 => size.wrapping_neg(),
            7 => size,
            i => self.r[14 + i as usize],
        };
        if p < 15 {
            self.r[p] = address.wrapping_add(step);
        }
        address
    }
    #[inline]
    fn store(&mut self, field: u32, size: u32, data: u32, really: bool) {
        // With no pointer there's nothing to write.
        if field & 0x78 != 0 {
            let address = self.point(field, size);
            if really {
                self.stores[self.turn] = Store { address, data, size: size as u8 };
            }
        }
    }
    #[inline]
    fn calculated(&mut self, n: usize, (value, flags): (Raw, u8)) {
        self.change(n, value);
        self.set_flags(flags);
    }
    #[inline]
    fn set_flags(&mut self, flags: u8) {
        self.flags[0] = flags;
        self.ctr = (self.ctr << 1 | flags & float::N) & 0x3F;
        if flags & (float::U | float::V) != 0 {
            self.fail(OVERFLOW);
        }
    }

    /// aN = [-]aM ± Y * X, and its other forms.
    #[inline]
    fn multiply(&mut self, bus: &mut impl Bus, word: u32) {
        const ONE: u32 = 0x80;
        let (form, m) = (word >> 29, (word >> 26 & 7) as usize);
        let (less_sum, less_product, n) = (word >> 24 & 1 != 0, word >> 23 & 1 != 0, (word >> 21 & 3) as usize);
        let (fx, fy, fz) = (word >> 14 & 127, word >> 7 & 127, word & 127);
        // Accumulators reach the multiplier as they were two instructions ago.
        let x = if fx & 0x78 == 0 { float::narrow(self.earlier(fx as usize & 3)) } else {
            let at = self.point(fx, 4);
            self.load_word(bus, at)
        };
        let multiplied = form != 1;
        // With its bits as they were, for what's stored: programs move any sort of memory by this.
        let (y, bits) = if fy & 0x78 == 0 {
            let raw = if multiplied { self.earlier(fy as usize & 3) } else { self.a[fy as usize & 3] };
            (raw, float::narrow(raw))
        } else {
            let at = self.point(fy, 4);
            let bits = self.load_word(bus, at);
            (float::widen(bits), bits)
        };
        let constant = |m: usize| if m == 5 { ONE } else { 0 };
        let answer = if multiplied {
            let sum = if m < 4 { self.a[m] } else { float::widen(constant(m)) };
            float::multiply_add(sum, less_sum, x, float::narrow(y), less_product)
        } else {
            let by = match m {
                0..4 => float::narrow(self.earlier(m)),
                6 => ONE,
                m => constant(m),
            };
            float::multiply_add(y, less_sum, x, by, less_product)
        };
        self.calculated(n, answer);
        // Forms 2 and 4 store Y, and the others the answer.
        let data = if form == 2 || form == 1 && m == 6 { bits } else { float::narrow(answer.0) };
        self.store(fz, 4, data, true);
    }

    fn special(&mut self, bus: &mut impl Bus, word: u32) {
        let (g, n) = (word >> 23 & 15, (word >> 21 & 3) as usize);
        let (fy, fz) = (word >> 7 & 127, word & 127);
        let size = match g {
            0 => Size::Byte,
            2 => Size::Half,
            _ => Size::Word,
        };
        // What isn't a float is at the top of an accumulator.
        let top = |raw: Raw, size: Size| (raw >> (40 - 8 * size as u32)) as u32;
        let (raw, plain) = if fy & 0x78 == 0 {
            let raw = self.a[fy as usize & 3];
            (raw, top(raw, size))
        } else {
            let at = self.point(fy, size as u32);
            let data = self.load(bus, at, size);
            (float::widen(data), data)
        };
        let mode = self.dauc >> 4 & 3;
        let mut really = true;
        let mut write = Size::Word;
        // A number that isn't a float any more goes to memory as it is.
        let mut whole = false;
        match g {
            0 => {
                let answer = if self.dauc & 4 != 0 { float::from_integer(plain as i32) } else { float::from_law(plain as u8, self.dauc & 1 != 0) };
                self.calculated(n, answer);
            }
            1 => {
                self.change(n, if self.dauc & 8 != 0 { float::to_byte(raw, mode) } else { float::to_law(raw, self.dauc & 2 != 0) });
                (write, whole) = (Size::Byte, true);
            }
            2 => self.calculated(n, float::from_integer(plain as i16 as i32)),
            3 => {
                self.change(n, float::to_int16(raw, mode));
                (write, whole) = (Size::Half, true);
            }
            4 => self.calculated(n, float::round(raw)),
            5..8 => {
                let wanted = match g {
                    5 => self.flags[0] & float::N != 0,
                    6 => self.flags[0] & float::Z != 0,
                    _ => self.flags[0] & (float::N | float::Z) == 0,
                };
                if wanted {
                    self.change(n, raw);
                }
                really = wanted || self.dauc & 0x40 == 0;
            }
            8 => self.calculated(n, float::from_integer(plain as i32)),
            9 => {
                self.change(n, float::to_int32(raw, mode));
                whole = true;
            }
            12 => {
                self.change(n, float::to_ieee(raw));
                whole = true;
            }
            13 => {
                let (value, flags, nan) = float::from_ieee(plain);
                self.calculated(n, (value, flags));
                if nan {
                    self.fail(NOT_A_NUMBER);
                }
            }
            14 => self.calculated(n, float::seed(raw)),
            _ => return self.fail(ILLEGAL),
        }
        let raw = self.a[n];
        self.store(fz, write as u32, if whole { top(raw, write) } else { float::narrow(raw) }, really);
    }
}

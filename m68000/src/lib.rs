//! The Motorola 68000, the processor of the first Macs, the Amiga, the Atari ST and the Mega Drive, with nothing of
//! any of them in it. It makes the chip's own bus cycles, in the chip's order and at the chip's times: each access
//! a word wide with its two byte strobes, the two words of prefetch (so a program that changes the instruction just
//! ahead of it runs what the chip would have run), and the clocks it spends inside itself between them.
//!
//! The machine around it is a `Bus`. Each cycle tells it the clock the cycle starts at, so it can bring its video
//! and its chips up to that moment and then say how many clocks it holds the processor up, or that nothing
//! answered (a bus error).
//!
//! Written from Motorola's M68000 User's Manual and Programmer's Reference Manual, and checked against them and
//! against the SingleStepTests vectors, which settle what the manuals leave undefined: the flags after a decimal sum
//! on digits that aren't decimal or after CHK, and what's been done when a word at an odd address stops an
//! instruction half way.
//!
//! `step` runs one instruction, or takes one exception; `run` goes on to a given clock, asking the bus before each
//! instruction whether to stop there. All that the processor holds is in `State`, to look at, change, save and
//! put back between instructions.

pub mod alu;
mod decode;
mod execute;

/// The status register's bits.
pub const C: u16 = 1;
pub const V: u16 = 1 << 1;
pub const Z: u16 = 1 << 2;
pub const N: u16 = 1 << 3;
pub const X: u16 = 1 << 4;
/// Supervisor mode.
pub const S: u16 = 1 << 13;
/// Trace: an exception after each instruction.
pub const T: u16 = 1 << 15;
/// The bits that are there at all; the others always read as 0.
const SR_BITS: u16 = 0xA71F;

/// The function codes, which say what each bus cycle is for.
pub const USER_DATA: u8 = 1;
pub const USER_PROGRAM: u8 = 2;
pub const SUPERVISOR_DATA: u8 = 5;
pub const SUPERVISOR_PROGRAM: u8 = 6;
pub const ACKNOWLEDGE: u8 = 7;

/// One bus cycle, as the processor's pins show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cycle {
    /// The word's address: 24 bits, and always even.
    pub address: u32,
    /// The upper strobe: the byte at the even address, D8 to D15.
    pub upper: bool,
    /// The lower strobe: the byte at the odd address, D0 to D7.
    pub lower: bool,
    /// The function code, FC0 to FC2: `USER_DATA` and the rest.
    pub function: u8,
    /// Set for both halves of TAS's read-modify-write, which no other bus master can come between (and which some
    /// machines, the Amiga and the Mega Drive among them, don't carry through properly).
    pub locked: bool,
    /// The clock the cycle starts at.
    pub clock: u64,
}

/// Nothing answered a bus cycle, so the machine raised BERR, `wait` clocks later than a cycle's usual four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct BusError {
    pub wait: u32,
}

/// What answers an interrupt's acknowledge cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acknowledge {
    /// The device gives its vector's number (15 from one that hasn't been told its own yet).
    Vector(u8),
    /// The machine asks for the level's own vector (VPA), as the Mac, the ST's video and the Amiga do.
    Autovector,
    /// Nothing answers: the spurious interrupt's vector.
    Spurious,
}

/// The memory and the devices, as the processor sees them. Clocks never go backwards from one call to the next.
pub trait Bus {
    /// A read: the whole word the data pins have, of which only the bytes strobed are looked at, and the clocks
    /// the machine adds to the cycle's four.
    fn read(&mut self, cycle: Cycle) -> Result<(u16, u32), BusError>;
    /// A write: only the bytes strobed are to change (the chip puts a byte on both halves of the data pins), and the
    /// answer is the clocks the machine adds to the cycle's four.
    fn write(&mut self, cycle: Cycle, data: u16) -> Result<u32, BusError>;
    /// The interrupt level on the IPL pins at a clock, from 0 (none) to 7. Looked at as each word is prefetched.
    fn interrupt_level(&mut self, clock: u64) -> u8;
    /// The acknowledge cycle for an interrupt of a level, with the clocks the machine adds to its four. With an
    /// autovector those are the wait for the E clock, which is the machine's to count.
    fn acknowledge(&mut self, level: u8, clock: u64) -> (Acknowledge, u32);
    /// The RESET instruction pulls the reset line for 124 clocks from this one: the devices start again, the
    /// processor doesn't.
    fn reset_devices(&mut self, clock: u64);
    /// Whether `run` should stop before the instruction at an address: a breakpoint, or anything the machine wants
    /// to stop for. Left alone it's never, and costs nothing.
    fn pause(&mut self, _address: u32, _clock: u64) -> bool {
        false
    }
}

/// All that the processor holds between one instruction and the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct State {
    /// D0 to D7, then A0 to A7, A7 being the stack pointer in use.
    pub r: [u32; 16],
    /// The stack pointer not in use: the user's in supervisor mode, the supervisor's in user mode.
    pub other_sp: u32,
    pub sr: u16,
    /// The address the next word will be prefetched from: four past the next instruction (see `address`).
    pub pc: u32,
    /// The two words prefetched: the next instruction's first, and the one after it.
    pub prefetch: [u16; 2],
    /// The clocks since it was made.
    pub clock: u64,
    /// Waiting in a STOP for an interrupt.
    pub stopped: bool,
    /// Stopped by an error while it was dealing with another (a double bus fault): only a reset starts it.
    pub halted: bool,
    /// The last instruction ran with trace on, so its exception comes next.
    pub trace_due: bool,
    /// The interrupt level last seen on the pins.
    pub level: u8,
    /// Level 7 has been reached since the last level 7 interrupt, which no mask holds off.
    pub edge: bool,
}

/// The length of a `State` saved as bytes.
pub const SAVED: usize = 88;

impl State {
    /// The address of the next instruction.
    pub fn address(&self) -> u32 {
        // STOP leaves the prefetch as it was, with itself and its operand in it.
        if self.stopped { self.pc } else { self.pc.wrapping_sub(4) }
    }

    pub fn user_sp(&self) -> u32 {
        if self.sr & S != 0 { self.other_sp } else { self.r[15] }
    }

    pub fn supervisor_sp(&self) -> u32 {
        if self.sr & S != 0 { self.r[15] } else { self.other_sp }
    }

    /// Goes on at another address, as a debugger asks, given the two words there.
    pub fn jump(&mut self, address: u32, words: [u16; 2]) {
        self.pc = address.wrapping_add(4);
        self.prefetch = words;
        self.stopped = false;
        self.trace_due = false;
    }

    /// Changes the status register, and with it the stack pointer in use.
    pub fn set_sr(&mut self, sr: u16) {
        if (self.sr ^ sr) & S != 0 {
            std::mem::swap(&mut self.r[15], &mut self.other_sp);
        }
        self.sr = sr & SR_BITS;
    }

    /// As bytes, for a saved machine.
    pub fn save(&self) -> [u8; SAVED] {
        let mut out = [0; SAVED];
        for (to, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.r.iter().chain([&self.other_sp, &self.pc])) {
            *to = value.to_be_bytes();
        }
        out[72..74].copy_from_slice(&self.sr.to_be_bytes());
        out[74..76].copy_from_slice(&self.prefetch[0].to_be_bytes());
        out[76..78].copy_from_slice(&self.prefetch[1].to_be_bytes());
        out[78..86].copy_from_slice(&self.clock.to_be_bytes());
        out[86] = self.flag_bits();
        out[87] = self.level;
        out
    }

    fn flag_bits(&self) -> u8 {
        u8::from(self.stopped) | u8::from(self.halted) << 1 | u8::from(self.trace_due) << 2 | u8::from(self.edge) << 3
    }

    /// From the bytes `save` made; None if they can't be.
    pub fn restore(bytes: &[u8]) -> Option<State> {
        let bytes: &[u8; SAVED] = bytes.try_into().ok()?;
        let long = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let word = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let (bits, level, sr) = (bytes[86], bytes[87], word(72));
        if bits > 15 || level > 7 || sr & !SR_BITS != 0 {
            return None;
        }
        Some(State {
            r: std::array::from_fn(|n| long(n * 4)),
            other_sp: long(64),
            pc: long(68),
            sr,
            prefetch: [word(74), word(76)],
            clock: u64::from(long(78)) << 32 | u64::from(long(82)),
            stopped: bits & 1 != 0,
            halted: bits & 2 != 0,
            trace_due: bits & 4 != 0,
            level,
            edge: bits & 8 != 0,
        })
    }
}

impl Default for State {
    fn default() -> State {
        State {
            r: [0; 16],
            other_sp: 0,
            sr: S | 0x700,
            pc: 4,
            prefetch: [0; 2],
            clock: 0,
            stopped: false,
            halted: false,
            trace_due: false,
            level: 0,
            edge: false,
        }
    }
}

/// An instruction or an exception given up on because of an address or bus error, which `Cpu::fault` tells of.
struct Abandoned;
type Done<V = ()> = Result<V, Abandoned>;

/// The access that went wrong, as the exception's stack frame tells of it.
#[derive(Clone, Copy, Default)]
#[derive(limoniter_kept::Kept)]
struct Fault {
    address: u32,
    write: bool,
    function: u8,
    /// A bus error rather than an address error.
    bus: bool,
}

/// How `run` came back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ran {
    /// To the clock asked for, or the end of the instruction that passed it.
    ToTheClock,
    /// The bus's `pause` asked, before the instruction it was asked about.
    Paused,
}

#[derive(Clone)]
#[derive(limoniter_kept::Kept)]
pub struct Cpu {
    pub state: State,
    /// Each first word's instruction.
    #[kept(skip)]
    kinds: &'static [decode::Kind; 0x10000],
    /// The instruction running, as the chip's IRD register has it.
    opcode: u16,
    /// The program counter an address or bus error would put on the stack. It's never quite the instruction's
    /// address: it depends on how much the chip has done, so each access that can go wrong sets it.
    shown_pc: u32,
    /// In an exception that isn't one of the instruction's own doing, which an error's frame tells of.
    in_exception: bool,
    fault: Fault,
    /// The vector of the last exception or interrupt taken, for a debugger, which puts 0 here before an instruction.
    pub taken: u8,
}

impl Default for Cpu {
    fn default() -> Cpu {
        Cpu::new(State::default())
    }
}

impl Cpu {
    pub fn new(state: State) -> Cpu {
        Cpu { state, kinds: decode::table(), opcode: 0, shown_pc: 0, in_exception: false, fault: Fault::default(), taken: 0 }
    }

    /// A reset, from the machine's power switch or its reset line: the supervisor's stack pointer and the program
    /// counter come from the first eight bytes of memory.
    pub fn reset<B: Bus>(&mut self, bus: &mut B) {
        let s = &mut self.state;
        s.set_sr(S | 0x700);
        s.stopped = false;
        s.halted = false;
        s.trace_due = false;
        s.edge = false;
        s.level = 0;
        self.in_exception = true;
        self.idle(14);
        if self.reset_vectors(bus).is_err() {
            self.state.halted = true;
        }
        self.in_exception = false;
    }

    fn reset_vectors<B: Bus>(&mut self, bus: &mut B) -> Done {
        self.state.r[15] = self.read_long(bus, 0, SUPERVISOR_PROGRAM)?;
        let start = self.read_long(bus, 4, SUPERVISOR_PROGRAM)?;
        self.enter(bus, start)
    }

    /// Runs one instruction, or takes one exception that's due (trace, then an interrupt), or lets two clocks go by
    /// in a STOP. Halted, it lets four clocks go by.
    pub fn step<B: Bus>(&mut self, bus: &mut B) {
        let s = &self.state;
        let maybe = s.trace_due || s.stopped || s.halted || s.edge || s.level != 0;
        if !(maybe && self.step_between(bus)) {
            self.instruction(bus);
        }
    }

    /// Runs until a clock is reached or the bus asks to stop. A machine that stopped at a breakpoint uses `step` to
    /// get past it.
    pub fn run<B: Bus>(&mut self, bus: &mut B, until: u64) -> Ran {
        while self.state.clock < until {
            if bus.pause(self.state.address(), self.state.clock) {
                return Ran::Paused;
            }
            self.step(bus);
        }
        Ran::ToTheClock
    }

    /// What isn't an instruction: true if there was something, and it's been done.
    #[cold]
    fn step_between<B: Bus>(&mut self, bus: &mut B) -> bool {
        if self.state.halted {
            self.idle(4);
            return true;
        }
        if self.state.trace_due {
            self.state.trace_due = false;
            let back = self.state.address();
            self.state.stopped = false;
            self.in_exception = true;
            let done = self.exception(bus, 9, back, 4);
            self.finish(bus, done);
            return true;
        }
        let (level, mask) = (self.state.level, (self.state.sr >> 8 & 7) as u8);
        if level > mask || self.state.edge {
            // An edge to level 7 is kept even if the pins have moved on, so it's acknowledged as a 7.
            let level = if self.state.edge { 7 } else { level };
            self.in_exception = true;
            let done = self.interrupt(bus, level);
            self.finish(bus, done);
            return true;
        }
        if self.state.stopped && self.state.sr & S == 0 {
            // A STOP that leaves supervisor mode isn't allowed to wait: it's a privilege violation once it's run.
            let back = self.state.address();
            self.state.stopped = false;
            self.in_exception = true;
            let done = self.exception(bus, 8, back, 4);
            self.finish(bus, done);
            return true;
        }
        if self.state.stopped {
            self.look_at_interrupts(bus);
            self.idle(2);
            return true;
        }
        false
    }

    #[inline]
    fn instruction<B: Bus>(&mut self, bus: &mut B) {
        self.opcode = self.state.prefetch[0];
        self.shown_pc = self.state.pc;
        let traced = self.state.sr & T != 0;
        let done = self.execute(bus, self.kinds[usize::from(self.opcode)]);
        if traced {
            // One that was never run (illegal, or not allowed in user mode) isn't traced, nor one given up on.
            self.state.trace_due = done.is_ok() && !self.in_exception;
        }
        if done.is_err() || self.in_exception {
            self.finish(bus, done);
        }
    }

    /// Ends an instruction or an exception: with an address or bus error's own exception if it was given up on.
    #[cold]
    fn finish<B: Bus>(&mut self, bus: &mut B, done: Done) {
        if done.is_err() && self.error(bus).is_err() {
            self.state.halted = true;
        }
        self.in_exception = false;
    }

    // ---- The bus ----

    #[inline(always)]
    fn idle(&mut self, clocks: u32) {
        self.state.clock += u64::from(clocks);
    }

    /// The interrupt pins are looked at as each prefetch starts, so it's the last one's look that counts: an
    /// interrupt that comes later, during a long multiply's own clocks even, waits for the next instruction.
    #[inline(always)]
    fn look_at_interrupts<B: Bus>(&mut self, bus: &mut B) {
        let level = bus.interrupt_level(self.state.clock);
        if level != self.state.level {
            self.state.edge |= level == 7;
            self.state.level = level;
        }
    }

    #[inline(always)]
    fn data(&self) -> u8 {
        USER_DATA | (self.state.sr >> 11 & 4) as u8
    }

    #[inline(always)]
    fn program(&self) -> u8 {
        USER_PROGRAM | (self.state.sr >> 11 & 4) as u8
    }

    /// A word at an odd address: the cycle's clocks go by, but it never reaches the bus.
    #[cold]
    fn address_error(&mut self, address: u32, write: bool, function: u8) -> Abandoned {
        self.idle(4);
        self.fault = Fault { address, write, function, bus: false };
        Abandoned
    }

    /// An access nothing answered. It takes the chip four clocks more to start on than an address error.
    #[cold]
    fn bus_error(&mut self, address: u32, write: bool, function: u8, error: BusError) -> Abandoned {
        self.idle(4 + error.wait + 4);
        self.fault = Fault { address, write, function, bus: true };
        Abandoned
    }

    #[inline(always)]
    fn read_word<B: Bus>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u16> {
        if address & 1 != 0 {
            return Err(self.address_error(address, false, function));
        }
        let cycle = Cycle { address: address & 0xFF_FFFE, upper: true, lower: true, function, locked: false, clock: self.state.clock };
        match bus.read(cycle) {
            Ok((data, wait)) => {
                self.idle(4 + wait);
                Ok(data)
            }
            Err(error) => Err(self.bus_error(address, false, function, error)),
        }
    }

    #[inline(always)]
    fn write_word<B: Bus>(&mut self, bus: &mut B, address: u32, data: u16) -> Done {
        let function = self.data();
        if address & 1 != 0 {
            return Err(self.address_error(address, true, function));
        }
        let cycle = Cycle { address: address & 0xFF_FFFE, upper: true, lower: true, function, locked: false, clock: self.state.clock };
        match bus.write(cycle, data) {
            Ok(wait) => {
                self.idle(4 + wait);
                Ok(())
            }
            Err(error) => Err(self.bus_error(address, true, function, error)),
        }
    }

    #[inline(always)]
    fn byte_cycle(&self, address: u32, function: u8, locked: bool) -> Cycle {
        let lower = address & 1 != 0;
        Cycle { address: address & 0xFF_FFFE, upper: !lower, lower, function, locked, clock: self.state.clock }
    }

    #[inline(always)]
    fn read_byte<B: Bus>(&mut self, bus: &mut B, address: u32, function: u8, locked: bool) -> Done<u8> {
        match bus.read(self.byte_cycle(address, function, locked)) {
            Ok((data, wait)) => {
                self.idle(4 + wait);
                Ok(if address & 1 != 0 { data as u8 } else { (data >> 8) as u8 })
            }
            Err(error) => Err(self.bus_error(address, false, function, error)),
        }
    }

    #[inline(always)]
    fn write_byte<B: Bus>(&mut self, bus: &mut B, address: u32, data: u8, locked: bool) -> Done {
        let function = self.data();
        match bus.write(self.byte_cycle(address, function, locked), u16::from(data) * 0x101) {
            Ok(wait) => {
                self.idle(4 + wait);
                Ok(())
            }
            Err(error) => Err(self.bus_error(address, true, function, error)),
        }
    }

    #[inline(always)]
    fn read_long<B: Bus>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        let high = self.read_word(bus, address, function)?;
        let low = self.read_word(bus, address.wrapping_add(2), function)?;
        Ok(u32::from(high) << 16 | u32::from(low))
    }

    /// A long word written high word first, as MOVE and the stack do it.
    #[inline(always)]
    fn write_long<B: Bus>(&mut self, bus: &mut B, address: u32, data: u32) -> Done {
        self.write_word(bus, address, (data >> 16) as u16)?;
        self.write_word(bus, address.wrapping_add(2), data as u16)
    }

    /// The next word of the program into the prefetch, the word after the instruction running moving up.
    #[inline(always)]
    fn prefetch<B: Bus>(&mut self, bus: &mut B) -> Done {
        self.look_at_interrupts(bus);
        let word = self.read_word(bus, self.state.pc, self.program())?;
        self.state.prefetch = [self.state.prefetch[1], word];
        self.state.pc = self.state.pc.wrapping_add(2);
        Ok(())
    }

    /// The first word at a new address; `prefetch` then gets the second.
    #[inline(always)]
    fn go_to<B: Bus>(&mut self, bus: &mut B, address: u32) -> Done {
        let word = self.read_word(bus, address, self.program())?;
        self.state.prefetch[1] = word;
        self.state.pc = address.wrapping_add(2);
        Ok(())
    }

    // ---- Exceptions ----

    /// Takes an exception with the short stack frame: the address to go back to and the status.
    fn exception<B: Bus>(&mut self, bus: &mut B, vector: u8, back: u32, idle: u32) -> Done {
        let sr = self.state.sr;
        self.state.set_sr((sr | S) & !T);
        self.idle(idle);
        let sp = self.state.r[15].wrapping_sub(6);
        self.state.r[15] = sp;
        self.write_word(bus, sp.wrapping_add(4), back as u16)?;
        self.write_word(bus, sp, sr)?;
        self.write_word(bus, sp.wrapping_add(2), (back >> 16) as u16)?;
        self.vector(bus, vector)
    }

    fn vector<B: Bus>(&mut self, bus: &mut B, vector: u8) -> Done {
        let at = u32::from(vector) * 4;
        let handler = self.read_long(bus, at, SUPERVISOR_DATA)?;
        self.shown_pc = at;
        self.taken = vector;
        self.enter(bus, handler)
    }

    /// Starts at an exception's handler, with the two clocks' pause there is between its first two words.
    fn enter<B: Bus>(&mut self, bus: &mut B, handler: u32) -> Done {
        self.go_to(bus, handler)?;
        self.idle(2);
        self.prefetch(bus)
    }

    fn interrupt<B: Bus>(&mut self, bus: &mut B, level: u8) -> Done {
        let (sr, back) = (self.state.sr, self.state.address());
        self.state.stopped = false;
        self.state.edge = false;
        self.state.set_sr((sr | S) & !T & !0x700 | u16::from(level) << 8);
        self.idle(6);
        let sp = self.state.r[15].wrapping_sub(6);
        self.state.r[15] = sp;
        self.write_word(bus, sp.wrapping_add(4), back as u16)?;
        let (answer, wait) = bus.acknowledge(level, self.state.clock);
        self.idle(4 + wait + 4);
        let vector = match answer {
            Acknowledge::Vector(vector) => vector,
            Acknowledge::Autovector => 24 + level,
            Acknowledge::Spurious => 24,
        };
        self.write_word(bus, sp, sr)?;
        self.write_word(bus, sp.wrapping_add(2), (back >> 16) as u16)?;
        self.vector(bus, vector)
    }

    /// An address or bus error's exception, with its longer stack frame. Another error before it's done halts the
    /// processor.
    fn error<B: Bus>(&mut self, bus: &mut B) -> Done {
        let Fault { address, write, function, bus: no_answer } = self.fault;
        let (sr, pc) = (self.state.sr, self.shown_pc);
        // The low five bits tell of the access; the others have whatever was on the chip's inner bus, which is the
        // instruction.
        let about = self.opcode & 0xFFE0 | u16::from(!write) << 4 | u16::from(self.in_exception) << 3 | u16::from(function);
        self.in_exception = true;
        self.state.trace_due = false;
        self.state.set_sr((sr | S) & !T);
        self.idle(8);
        let sp = self.state.r[15].wrapping_sub(14);
        self.state.r[15] = sp;
        for (at, data) in [
            (12, pc as u16),
            (8, sr),
            (10, (pc >> 16) as u16),
            (6, self.opcode),
            (4, address as u16),
            (0, about),
            (2, (address >> 16) as u16),
        ] {
            self.write_word(bus, sp.wrapping_add(at), data)?;
        }
        self.vector(bus, if no_answer { 2 } else { 3 })
    }
}

#[cfg(test)]
mod tests;

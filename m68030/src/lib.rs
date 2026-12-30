//! The Motorola 68030 and the 68EC030, which is the same without an MMU, as a 25 MHz Amiga would have it, with
//! nothing of the Amiga in it. All their integer instructions, addressing modes, stack frames and both caches are
//! here, and in `mmu` what only the 68030 has. The FPU, the 68882, is in `fpu`, and its arithmetic in `float`.
//!
//! It's a 68EC020 too, the A1200's processor, when `State::model` says so: the same instructions, with no data
//! cache, an instruction cache whose long words each have a tag of their own, and nothing of the MMU's. (Its CALLM
//! and RTM, which the 68030 lost, aren't here: they're illegal instructions. Nor are its own clocks: an instruction
//! costs what it does on the 68030.) It has 24 address lines, so its bus is to ignore the upper eight bits.
//!
//! The machine around it is a `Bus`, 32 bits wide. The processor only asks it for accesses aligned to their size,
//! so an operand that isn't aligned is split up here, into bytes and words.
//!
//! The caches hold real data. So a program that changes its own instructions sees the old ones until it clears the
//! instruction cache, as on the chip. What may be kept in them is for the bus to say (`Bus::cacheable`).
//!
//! The timing is approximate. An instruction costs the clocks the MC68030 User's Manual gives it when it's in the
//! instruction cache (section 11.6), less the two clocks it counts for each access, plus what the bus says each
//! access took. The chip does some of that at the same time: the overlaps between instructions, the prefetch and
//! the write that goes on while the next instruction runs. None of that is taken off, so this is a little slower
//! than the chip. Burst fills aren't made either: the bits that turn them on are only kept. Instructions are
//! fetched when they're wanted and no sooner, so without the cache a program can change the next long word of
//! itself and be seen to, where the chip would already have fetched it.
//!
//! A bus fault is put right by starting the instruction again, not by going on from its middle. Its registers are
//! put back first. A handler sees the usual long frame, and can repair the access itself as the manual describes.
//!
//! `forty` and `sixty` have what's different in the 68040 and 68060, which are the same instructions compiled again.
//!
//! Written from Motorola's MC68030 and MC68060 User's Manuals and the M68000 Family
//! Programmer's Reference Manual.

mod cache;
mod decode;
mod execute;
pub mod float;
mod forty;
mod forty_fpu;
mod fpu;
mod mmu;
mod sixty;
mod sixty_fpu;
mod special;
mod watched;

pub use cache::Cache;
use cache::{EMPTY, VALID, slot};
use limoniter_m68000::alu;
pub use forty::Forty;
pub use fpu::Fpu;
pub use mmu::{Atc, Mmu};
pub use sixty::Sixty;
pub use watched::{Look, Plain};

/// The status register's bits.
pub const C: u16 = 1;
pub const V: u16 = 1 << 1;
pub const Z: u16 = 1 << 2;
pub const N: u16 = 1 << 3;
pub const X: u16 = 1 << 4;
/// Master: the supervisor's stack is the master stack, not the interrupt stack.
pub const M: u16 = 1 << 12;
/// Supervisor mode.
pub const S: u16 = 1 << 13;
/// Trace changes of flow.
pub const T0: u16 = 1 << 14;
/// Trace every instruction.
pub const T1: u16 = 1 << 15;
/// The bits that are there at all; the others always read as 0.
const SR_BITS: u16 = 0xF71F;
/// The 68060's: it doesn't trace changes of flow.
const LATER_SR_BITS: u16 = SR_BITS & !T0;

/// The function codes, which say what each bus cycle is for.
pub const USER_DATA: u8 = 1;
pub const USER_PROGRAM: u8 = 2;
pub const SUPERVISOR_DATA: u8 = 5;
pub const SUPERVISOR_PROGRAM: u8 = 6;
/// The processor's own space, which is never cached. Only MOVES gets to it here.
pub const CPU_SPACE: u8 = 7;

/// The cache control register's bits. The ones that clear always read as 0.
pub const ENABLE_INSTRUCTIONS: u32 = 1;
pub const FREEZE_INSTRUCTIONS: u32 = 1 << 1;
pub const CLEAR_INSTRUCTION_ENTRY: u32 = 1 << 2;
pub const CLEAR_INSTRUCTIONS: u32 = 1 << 3;
pub const ENABLE_DATA: u32 = 1 << 8;
pub const FREEZE_DATA: u32 = 1 << 9;
pub const CLEAR_DATA_ENTRY: u32 = 1 << 10;
pub const CLEAR_DATA: u32 = 1 << 11;
pub const WRITE_ALLOCATE: u32 = 1 << 13;
/// Those that are kept, the two for bursts among them.
const CACR_BITS: u32 = 0x3313;

/// Those the 68EC020 has.
const OLDER_CACR_BITS: u32 = 3;

/// What a data read costs when the data cache has it.
const HIT_CLOCKS: u32 = 1;

/// Nothing answered an access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusError;

/// How much an access moves. Its address is always a multiple of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Byte,
    Word,
    Long,
}

/// The memory and the devices, as the processor sees them. Clocks never go backwards from one call to the next.
pub trait Bus {
    /// Whether it's a 68040 that's on it. `Cpu::run` and `Cpu::step` see to this, so that each processor has its own
    /// copy of every instruction and neither is slowed by asking which it is.
    const FORTY: bool = false;
    /// Whether that's a 68060, which is a 68040 in most of what `FORTY` asks about.
    const SIXTY: bool = false;
    /// Whether it's to be told of every read and write of data, as the program makes them and whether or not they get past
    /// a cache: `Cpu::step_watched`, for a debugger. Left alone it costs nothing.
    const WATCHED: bool = false;
    fn touched(&mut self, _write: bool, _address: u32, _size: u32, _value: u32) {}

    /// An aligned access; the value is right-justified. Answers with the value and the whole time in processor
    /// clocks the cycle took.
    fn read(&mut self, address: u32, width: Width, function: u8, clock: u64) -> Result<(u32, u32), BusError>;
    /// An aligned write of the right-justified `data`. Answers with the whole time the cycle took.
    fn write(&mut self, address: u32, width: Width, data: u32, function: u8, clock: u64) -> Result<u32, BusError>;
    /// Whether a longword read from here may be kept in the caches (the CIIN pin): memory yes, chip registers no.
    /// Where it may, the data cache reads the whole long word whatever the operand's size.
    fn cacheable(&self, address: u32) -> bool;
    /// Sixteen bytes at once, as only the 68040 reads them, from a multiple of sixteen that's `cacheable`. A bus that
    /// can do better than four long words one after another says so here.
    fn read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError> {
        let (mut line, mut took) = ([0; 4], 0);
        for (n, long) in line.iter_mut().enumerate() {
            let (value, clocks) = self.read(address + n as u32 * 4, Width::Long, function, clock + u64::from(took))?;
            *long = value;
            took += clocks;
        }
        Ok((line, took))
    }
    /// And writes them.
    fn write_line(&mut self, address: u32, line: &[u32; 4], function: u8, clock: u64) -> Result<u32, BusError> {
        let mut took = 0;
        for (n, long) in line.iter().enumerate() {
            took += self.write(address + n as u32 * 4, Width::Long, *long, function, clock + u64::from(took))?;
        }
        Ok(took)
    }
    /// Whether a write here makes a device look at memory, or change it, before the processor goes on. A 68040 watches
    /// the bus for that: what its data cache holds alone is told to memory first, and what it holds is forgotten.
    fn moves_memory(&self, _address: u32) -> bool {
        false
    }
    /// 0..=7, looked at between instructions.
    fn interrupt_level(&mut self, clock: u64) -> u8;
    /// Autovectors only: the clocks the acknowledge takes.
    fn acknowledge(&mut self, level: u8, clock: u64) -> u32;
    /// The RESET instruction: the devices start again, the processor doesn't.
    fn reset_devices(&mut self, clock: u64);
}

/// An access that a bus fault's handler made itself, for the instruction to find done when it's run again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Repaired {
    pub address: u32,
    pub write: bool,
    /// What it read, right-justified.
    pub data: u32,
}

/// Which processor it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub enum Model {
    Ec020,
    #[default]
    Ec030,
    /// The whole 68030, with its MMU.
    M68030,
    /// The 68040, with its MMU and its own FPU, which `State::fpu` holds. Without one there it's the 68LC040.
    M68040,
    /// The 68060, and without an FPU the 68LC060.
    M68060,
}

/// All that the processor holds between one instruction and the next.
#[derive(Clone, Debug, PartialEq)]
#[derive(limoniter_kept::Kept)]
pub struct State {
    pub model: Model,
    /// D0 to D7, then A0 to A7, A7 being the stack pointer in use.
    pub r: [u32; 16],
    pub sr: u16,
    /// The address of the next instruction.
    pub pc: u32,
    /// The three stack pointers. The one in use is in `r[15]`, and its place here is out of date: see `user_sp`,
    /// `interrupt_sp` and `master_sp`.
    pub usp: u32,
    pub isp: u32,
    pub msp: u32,
    pub vbr: u32,
    pub sfc: u32,
    pub dfc: u32,
    pub cacr: u32,
    pub caar: u32,
    /// The clocks since it was made.
    pub clock: u64,
    /// Waiting in a STOP for an interrupt.
    pub stopped: bool,
    /// Stopped by a fault while it was dealing with another: only a reset starts it.
    pub halted: bool,
    /// The interrupt level last seen, since a change to level 7 can't be masked.
    pub level: u8,
    /// The last instruction is to be traced, so that exception comes next; and the instruction's address.
    pub trace_due: bool,
    pub traced: u32,
    pub instructions: Cache,
    pub data: Cache,
    /// The last long word of the program that the instruction cache couldn't keep: it's read once for both of its
    /// words. The key is its address with 1 for there and 2 for the supervisor's.
    pub held_key: u32,
    pub held: u32,
    pub mmu: Mmu,
    pub atc: Atc,
    /// The MMU has some address to translate: see `Cpu::mmu_changed`.
    pub translating: bool,
    /// What fault handlers have repaired for the instruction at `repaired_pc`.
    pub repaired: [Repaired; 4],
    pub repairs: u8,
    pub repaired_pc: u32,
    /// What only the 68040 has.
    pub forty: Forty,
    /// And what only the 68060 has.
    pub sixty: Sixty,
    /// The 68882 beside it, if it has one.
    pub fpu: Option<Box<Fpu>>,
}

impl Default for State {
    fn default() -> State {
        State {
            model: Model::default(),
            r: [0; 16],
            sr: S | 0x700,
            pc: 0,
            usp: 0,
            isp: 0,
            msp: 0,
            vbr: 0,
            sfc: 0,
            dfc: 0,
            cacr: 0,
            caar: 0,
            clock: 0,
            stopped: false,
            halted: false,
            level: 0,
            trace_due: false,
            traced: 0,
            instructions: Cache::default(),
            data: Cache::default(),
            held_key: 0,
            held: 0,
            mmu: Mmu::default(),
            atc: Atc::default(),
            translating: false,
            repaired: [Repaired::default(); 4],
            repairs: 0,
            repaired_pc: 0,
            forty: Forty::default(),
            sixty: Sixty::default(),
            fpu: None,
        }
    }
}

impl State {
    /// Where the stack pointer in use is kept when it isn't.
    fn bank(&mut self) -> &mut u32 {
        match (self.sr & S != 0, self.master()) {
            (false, _) => &mut self.usp,
            (true, false) => &mut self.isp,
            (true, true) => &mut self.msp,
        }
    }

    /// The master stack is the supervisor's. On the 68060, which has the one, M is a bit like any other.
    fn master(&self) -> bool {
        self.sr & M != 0 && self.model != Model::M68060
    }

    /// Changes the status register, and with it the stack pointer in use.
    pub fn set_sr(&mut self, sr: u16) {
        let sr = sr & if self.model == Model::M68060 { LATER_SR_BITS } else { SR_BITS };
        if (self.sr ^ sr) & (S | M) != 0 {
            *self.bank() = self.r[15];
            self.sr = sr;
            self.r[15] = *self.bank();
        }
        self.sr = sr;
    }

    pub fn user_sp(&self) -> u32 {
        if self.sr & S == 0 { self.r[15] } else { self.usp }
    }

    pub fn interrupt_sp(&self) -> u32 {
        if self.sr & S != 0 && !self.master() { self.r[15] } else { self.isp }
    }

    pub fn master_sp(&self) -> u32 {
        if self.sr & S != 0 && self.master() { self.r[15] } else { self.msp }
    }

    /// Writes the cache control register, and does what its bits ask.
    pub fn set_cacr(&mut self, value: u32) {
        if self.model == Model::M68040 {
            self.cacr = value & forty::CACR_BITS;
            self.forty.forget_line();
            return;
        }
        if self.model == Model::M68060 {
            return self.set_later_cacr(value);
        }
        if value & CLEAR_INSTRUCTIONS != 0 {
            self.instructions.clear();
        }
        if value & CLEAR_INSTRUCTION_ENTRY != 0 {
            self.instructions.clear_entry(self.caar);
        }
        if value & CLEAR_DATA != 0 {
            self.data.clear();
        }
        if value & CLEAR_DATA_ENTRY != 0 {
            self.data.clear_entry(self.caar);
        }
        self.cacr = value & if self.model == Model::Ec020 { OLDER_CACR_BITS } else { CACR_BITS };
    }
}

/// An instruction or an exception given up on because of a fault, which `Cpu::fault` tells of.
struct Abandoned;

/// A machine whose processor is a 68040, or a 68060.
struct OfForty<'a, B, const LATER: bool>(&'a mut B);

impl<B: Bus, const LATER: bool> Bus for OfForty<'_, B, LATER> {
    const FORTY: bool = true;
    const SIXTY: bool = LATER;
    const WATCHED: bool = B::WATCHED;

    #[inline(always)]
    fn touched(&mut self, write: bool, address: u32, size: u32, value: u32) {
        self.0.touched(write, address, size, value);
    }

    #[inline(always)]
    fn read(&mut self, address: u32, width: Width, function: u8, clock: u64) -> Result<(u32, u32), BusError> {
        self.0.read(address, width, function, clock)
    }

    #[inline(always)]
    fn write(&mut self, address: u32, width: Width, data: u32, function: u8, clock: u64) -> Result<u32, BusError> {
        self.0.write(address, width, data, function, clock)
    }

    fn read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError> {
        self.0.read_line(address, function, clock)
    }

    fn write_line(&mut self, address: u32, line: &[u32; 4], function: u8, clock: u64) -> Result<u32, BusError> {
        self.0.write_line(address, line, function, clock)
    }

    #[inline(always)]
    fn cacheable(&self, address: u32) -> bool {
        self.0.cacheable(address)
    }

    #[inline(always)]
    fn moves_memory(&self, address: u32) -> bool {
        self.0.moves_memory(address)
    }

    #[inline(always)]
    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.0.interrupt_level(clock)
    }

    fn acknowledge(&mut self, level: u8, clock: u64) -> u32 {
        self.0.acknowledge(level, clock)
    }

    fn reset_devices(&mut self, clock: u64) {
        self.0.reset_devices(clock);
    }
}

type Done<V = ()> = Result<V, Abandoned>;

#[derive(Clone, Copy, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
enum FaultKind {
    Data,
    Program,
    /// The program counter was odd.
    Address,
}

/// The access that went wrong.
#[derive(Clone, Copy)]
#[derive(limoniter_kept::Kept)]
struct Fault {
    kind: FaultKind,
    address: u32,
    write: bool,
    size: u32,
    function: u8,
    data: u32,
}

/// The two shapes of stack frame an exception that isn't a fault has: $0, and $2 with the instruction's address too.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    Short,
    WithAddress(u32),
    /// The 68040's $3, after an FMOVE to memory, with where it was going.
    AfterStore(u32),
}

#[derive(Clone)]
#[derive(limoniter_kept::Kept)]
pub struct Cpu {
    pub state: State,
    /// Each first word's instruction.
    #[kept(skip)]
    kinds: &'static [decode::Kind; 0x10000],
    opcode: u16,
    /// The instruction that last went somewhere else.
    from: u32,
    /// The address and the status register that the instruction running started with.
    start: u32,
    start_sr: u16,
    /// Address registers it's stepped, as they were, in case a fault has it start again.
    undo: [(u8, u32); 4],
    undone: usize,
    /// It's gone somewhere else, or changed the status register, which is what T0 traces.
    flowed: bool,
    /// It was never run: illegal, or not allowed in user mode. So it isn't traced.
    refused: bool,
    /// The access is half of a read-modify-write.
    locked: bool,
    fault: Fault,
    /// The 68040's.
    doing: forty::Doing,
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
        Cpu {
            state,
            kinds: decode::table(),
            opcode: 0,
            from: 0,
            start: 0,
            start_sr: 0,
            undo: [(0, 0); 4],
            undone: 0,
            flowed: false,
            refused: false,
            locked: false,
            fault: Fault { kind: FaultKind::Data, address: 0, write: false, size: 0, function: 0, data: 0 },
            doing: forty::Doing::default(),
            taken: 0,
        }
    }

    /// A reset: the interrupt stack pointer and the program counter come from the first eight bytes of memory.
    pub fn reset<B: Bus>(&mut self, bus: &mut B) {
        match self.state.model {
            Model::M68040 => self.reset_on(&mut OfForty::<_, false>(bus)),
            Model::M68060 => self.reset_on(&mut OfForty::<_, true>(bus)),
            _ => self.reset_on(bus),
        }
    }

    fn reset_on<B: Bus>(&mut self, bus: &mut B) {
        let s = &mut self.state;
        s.set_sr(S | 0x700);
        s.vbr = 0;
        s.set_cacr(CLEAR_INSTRUCTIONS | CLEAR_DATA);
        // The bits that turn translation on.
        s.mmu.tc &= 0x7FFF_FFFF;
        s.mmu.tt[0] &= !0x8000;
        s.mmu.tt[1] &= !0x8000;
        s.translating = false;
        s.forty.reset();
        s.sixty.reset();
        s.stopped = false;
        s.halted = false;
        s.trace_due = false;
        s.level = 0;
        s.repairs = 0;
        if let Some(fpu) = &mut s.fpu {
            **fpu = Fpu::default();
        }
        self.locked = false;
        self.idle::<B>(4);
        let vectors = self.read::<B, 4>(bus, 0, SUPERVISOR_PROGRAM).and_then(|sp| Ok((sp, self.read::<B, 4>(bus, 4, SUPERVISOR_PROGRAM)?)));
        match vectors {
            Ok((sp, pc)) if pc & 1 == 0 => {
                self.state.r[15] = sp;
                self.jump(pc);
            }
            _ => self.state.halted = true,
        }
    }

    /// Runs one instruction, or takes one exception that's due (trace, then an interrupt), or lets a few clocks go
    /// by in a STOP or halted.
    // The tests call this from hundreds of places, and would take minutes to build with it put in at each.
    #[cfg_attr(not(test), inline(always))]
    #[cfg_attr(test, inline(never))]
    pub fn step<B: Bus>(&mut self, bus: &mut B) {
        // The later two out of line, so that whoever calls this has one processor put in there and not three.
        match self.state.model {
            Model::M68040 => self.step_forty(&mut OfForty::<_, false>(bus)),
            Model::M68060 => self.step_forty(&mut OfForty::<_, true>(bus)),
            _ => self.step_on(bus),
        }
    }

    #[inline(never)]
    fn step_forty<B: Bus, const LATER: bool>(&mut self, bus: &mut OfForty<B, LATER>) {
        self.step_on(bus);
    }

    #[inline(always)]
    fn step_on<B: Bus>(&mut self, bus: &mut B) {
        if (self.state.trace_due || self.state.halted) && self.step_between(bus) {
            return;
        }
        let level = bus.interrupt_level(self.state.clock);
        let last = std::mem::replace(&mut self.state.level, level);
        if u16::from(level) > self.state.sr >> 8 & 7 || level == 7 && last != 7 {
            self.begin();
            let done = self.interrupt(bus, level);
            self.finish(bus, done);
        } else if self.state.stopped {
            self.wait(4);
        } else {
            self.instruction(bus);
        }
    }

    /// Runs until a clock is reached, to the end of the instruction that passes it.
    pub fn run<B: Bus>(&mut self, bus: &mut B, until: u64) {
        match self.state.model {
            Model::M68040 => return self.run_forty(&mut OfForty::<_, false>(bus), until),
            Model::M68060 => return self.run_forty(&mut OfForty::<_, true>(bus), until),
            _ => {}
        }
        while self.state.clock < until {
            self.step_on(bus);
        }
    }

    #[inline(never)]
    fn run_forty<B: Bus, const LATER: bool>(&mut self, bus: &mut OfForty<B, LATER>, until: u64) {
        while self.state.clock < until {
            self.step_on(bus);
        }
    }

    /// Halted, or with a trace exception due.
    #[cold]
    fn step_between<B: Bus>(&mut self, bus: &mut B) -> bool {
        if self.state.halted {
            self.wait(4);
            return true;
        }
        self.state.trace_due = false;
        self.state.stopped = false;
        self.begin();
        self.idle::<B>(12);
        let done = self.exception(bus, 9, self.state.pc, Frame::WithAddress(self.state.traced));
        self.finish(bus, done);
        true
    }

    #[inline(always)]
    fn begin(&mut self) {
        self.start = self.state.pc;
        self.start_sr = self.state.sr;
        self.undone = 0;
    }

    #[inline(always)]
    fn instruction<B: Bus>(&mut self, bus: &mut B) {
        self.begin();
        let traced = self.state.sr & (T0 | T1) != 0;
        if traced {
            self.flowed = false;
            self.refused = false;
        }
        if B::FORTY {
            self.doing = forty::Doing::default();
        }
        let done = match self.fetch(bus) {
            Ok(word) => {
                self.opcode = word;
                let kind = self.kinds[usize::from(word)];
                if B::SIXTY {
                    self.begin_clocks(word);
                } else if B::FORTY {
                    self.wait(forty::clocks(word, kind));
                }
                self.execute(bus, kind)
            }
            Err(abandoned) => Err(abandoned),
        };
        if B::FORTY && self.doing.several && done.is_ok() {
            self.state.forty.told = (0, 0);
        }
        if done.is_err() || B::FORTY && self.doing.held || traced || self.state.repairs != 0 {
            let whole = done.is_ok();
            if whole && traced && !self.refused && (self.start_sr & T1 != 0 || self.flowed) {
                self.state.trace_due = true;
                self.state.traced = self.start;
            }
            if whole && self.start == self.state.repaired_pc {
                self.state.repairs = 0;
            }
            if B::FORTY && whole && self.doing.held {
                self.finish(bus, Err(Abandoned));
                return;
            }
            self.finish(bus, done);
        }
    }

    /// Ends an instruction or an exception: with a fault's own exception if it was given up on.
    #[cold]
    fn finish<B: Bus>(&mut self, bus: &mut B, done: Done) {
        if done.is_err() && self.faulted(bus).is_err() {
            self.state.halted = true;
        }
        self.locked = false;
    }

    // ---- The bus ----

    /// The 68020 and 68030's clocks for what they do in themselves. The 68040's are in `forty::clocks`, and the
    /// 68060's in `sixty`.
    #[inline(always)]
    fn idle<B: Bus>(&mut self, clocks: u32) {
        if !B::FORTY {
            self.wait(clocks);
        }
    }

    #[inline(always)]
    fn wait(&mut self, clocks: u32) {
        self.state.clock += u64::from(clocks);
    }

    #[inline(always)]
    fn data(&self) -> u8 {
        USER_DATA | (self.state.sr >> 11 & 4) as u8
    }

    #[inline(always)]
    fn program(&self) -> u8 {
        USER_PROGRAM | (self.state.sr >> 11 & 4) as u8
    }

    /// The long word of the program that an address is in.
    #[inline(always)]
    fn program_long<B: Bus>(&mut self, bus: &mut B, address: u32) -> Done<u32> {
        if B::FORTY {
            return self.forty_program(bus, address);
        }
        let s = &self.state;
        // An odd address, or the cache turned off, makes a key that none of its entries has.
        let key = address & 0xFFFF_FF01 | u32::from(s.sr >> 11 & 4) | ((s.cacr & ENABLE_INSTRUCTIONS) * VALID);
        match s.instructions.get(address, key) {
            Some(long) => Ok(long),
            None => self.program_miss(bus, address, key),
        }
    }

    #[inline(never)]
    fn program_miss<B: Bus>(&mut self, bus: &mut B, address: u32, key: u32) -> Done<u32> {
        let function = self.program();
        let mut fault = Fault { kind: FaultKind::Address, address, write: false, size: 2, function, data: 0 };
        if address & 1 != 0 {
            self.fault = fault;
            return Err(Abandoned);
        }
        let at = address & !3;
        let held_key = at | 1 | u32::from(function & 4) >> 1;
        if self.state.held_key == held_key {
            return Ok(self.state.held);
        }
        let place = if self.state.translating { self.translate(bus, at, function, false) } else { Ok((at, false)) };
        let answer = place.and_then(|(place, inhibited)| Ok((place, inhibited, bus.read(place, Width::Long, function, self.state.clock)?)));
        let Ok((place, inhibited, (long, clocks))) = answer else {
            fault.kind = FaultKind::Program;
            self.fault = fault;
            return Err(Abandoned);
        };
        self.idle::<B>(clocks);
        let s = &mut self.state;
        s.held_key = held_key;
        s.held = long;
        if s.cacr & (ENABLE_INSTRUCTIONS | FREEZE_INSTRUCTIONS) == ENABLE_INSTRUCTIONS && !inhibited && bus.cacheable(place) {
            if s.model == Model::Ec020 {
                s.instructions.fill_one(at, key, long);
            } else {
                s.instructions.fill(at, key, long);
            }
        }
        Ok(long)
    }

    /// The next word of the program.
    #[inline(always)]
    fn fetch<B: Bus>(&mut self, bus: &mut B) -> Done<u16> {
        let pc = self.state.pc;
        let long = self.program_long(bus, pc)?;
        self.state.pc = pc.wrapping_add(2);
        Ok((long >> (16 - (pc & 2) * 8)) as u16)
    }

    #[inline(always)]
    fn fetch_long<B: Bus>(&mut self, bus: &mut B) -> Done<u32> {
        let pc = self.state.pc;
        let first = self.program_long(bus, pc)?;
        let long = if pc & 2 == 0 { first } else { first << 16 | self.program_long(bus, pc.wrapping_add(2))? >> 16 };
        self.state.pc = pc.wrapping_add(4);
        Ok(long)
    }

    /// Goes on somewhere else. An odd address is found out when the instruction there is fetched.
    #[inline(always)]
    fn jump(&mut self, address: u32) {
        self.state.pc = address;
        self.state.held_key = 0;
        self.flowed = true;
        self.from = self.start;
        self.state.sixty.open = false;
    }

    const fn width<const SIZE: u32>() -> Width {
        match SIZE {
            1 => Width::Byte,
            2 => Width::Word,
            _ => Width::Long,
        }
    }

    #[inline(always)]
    fn read<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        if B::WATCHED {
            let value = self.read_unwatched::<B, SIZE>(bus, address, function)?;
            if function & 3 == USER_DATA {
                bus.touched(false, address, SIZE, value);
            }
            return Ok(value);
        }
        self.read_unwatched::<B, SIZE>(bus, address, function)
    }

    #[inline(always)]
    fn read_unwatched<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        if B::FORTY {
            return self.forty_read::<B, SIZE>(bus, address, function);
        }
        if address & (SIZE - 1) == 0 {
            self.read_aligned::<B, SIZE>(bus, address, function)
        } else {
            self.read_pieces::<B, SIZE>(bus, address, function)
        }
    }

    /// An operand that isn't aligned: a word as its two bytes, a long word as two words or as a byte, a word and a
    /// byte.
    #[inline(never)]
    fn read_pieces<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        if SIZE == 2 {
            let high = self.read_aligned::<B, 1>(bus, address, function)?;
            return Ok(high << 8 | self.read_aligned::<B, 1>(bus, address.wrapping_add(1), function)?);
        }
        if address & 1 == 0 {
            let high = self.read_aligned::<B, 2>(bus, address, function)?;
            return Ok(high << 16 | self.read_aligned::<B, 2>(bus, address.wrapping_add(2), function)?);
        }
        let high = self.read_aligned::<B, 1>(bus, address, function)?;
        let middle = self.read_aligned::<B, 2>(bus, address.wrapping_add(1), function)?;
        Ok(high << 24 | middle << 8 | self.read_aligned::<B, 1>(bus, address.wrapping_add(3), function)?)
    }

    #[inline(always)]
    fn data_key(address: u32, function: u8) -> u32 {
        address & 0xFFFF_FF00 | VALID | u32::from(function & 7)
    }

    #[inline(always)]
    fn read_aligned<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        if self.state.cacr & ENABLE_DATA != 0 {
            let long = match self.state.data.get(address, Self::data_key(address, function)) {
                Some(long) => {
                    self.idle::<B>(HIT_CLOCKS);
                    long
                }
                None if self.state.translating => return self.read_mapped::<B, SIZE>(bus, address, function),
                None if function != CPU_SPACE && self.state.cacr & FREEZE_DATA == 0 && bus.cacheable(address & !3) => {
                    let long = self.read_bus::<B, 4>(bus, address & !3, function)?;
                    self.state.data.fill(address, Self::data_key(address, function), long);
                    long
                }
                None => return self.read_bus::<B, SIZE>(bus, address, function),
            };
            return Ok(long >> ((4 - SIZE - (address & 3)) * 8) & alu::mask::<SIZE>());
        }
        if self.state.translating {
            return self.read_mapped::<B, SIZE>(bus, address, function);
        }
        self.read_bus::<B, SIZE>(bus, address, function)
    }

    /// A read that the data cache hasn't got, through the MMU.
    #[inline(never)]
    fn read_mapped<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        let fault = Fault { kind: FaultKind::Data, address, write: false, size: SIZE, function, data: 0 };
        let Ok((place, inhibited)) = self.translate(bus, address, function, false) else {
            return self.unanswered(fault);
        };
        let keep = self.state.cacr & (ENABLE_DATA | FREEZE_DATA) == ENABLE_DATA && !inhibited && bus.cacheable(place & !3);
        let (at, width) = if keep { (place & !3, Width::Long) } else { (place, Self::width::<SIZE>()) };
        let Ok((value, clocks)) = bus.read(at, width, function, self.state.clock) else {
            return self.unanswered(fault);
        };
        self.idle::<B>(clocks);
        if !keep {
            return Ok(value);
        }
        self.state.data.fill(address, Self::data_key(address, function), value);
        Ok(value >> ((4 - SIZE - (address & 3)) * 8) & alu::mask::<SIZE>())
    }

    #[inline(always)]
    fn read_bus<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        match bus.read(address, Self::width::<SIZE>(), function, self.state.clock) {
            Ok((value, clocks)) => {
                self.idle::<B>(clocks);
                Ok(value)
            }
            Err(BusError) => self.unanswered(Fault { kind: FaultKind::Data, address, write: false, size: SIZE, function, data: 0 }),
        }
    }

    #[inline(always)]
    fn write<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, value: u32, function: u8) -> Done {
        if B::WATCHED && function & 3 == USER_DATA {
            bus.touched(true, address, SIZE, value);
        }
        if B::FORTY {
            return self.forty_write::<B, SIZE>(bus, address, value, function);
        }
        if address & (SIZE - 1) == 0 {
            self.write_aligned::<B, SIZE>(bus, address, value, function)
        } else {
            self.write_pieces::<B, SIZE>(bus, address, value, function)
        }
    }

    #[inline(never)]
    fn write_pieces<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, value: u32, function: u8) -> Done {
        if SIZE == 2 {
            self.write_aligned::<B, 1>(bus, address, value >> 8 & 0xFF, function)?;
            return self.write_aligned::<B, 1>(bus, address.wrapping_add(1), value & 0xFF, function);
        }
        if address & 1 == 0 {
            self.write_aligned::<B, 2>(bus, address, value >> 16, function)?;
            return self.write_aligned::<B, 2>(bus, address.wrapping_add(2), value & 0xFFFF, function);
        }
        self.write_aligned::<B, 1>(bus, address, value >> 24, function)?;
        self.write_aligned::<B, 2>(bus, address.wrapping_add(1), value >> 8 & 0xFFFF, function)?;
        self.write_aligned::<B, 1>(bus, address.wrapping_add(3), value & 0xFF, function)
    }

    #[inline(always)]
    fn write_aligned<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, value: u32, function: u8) -> Done {
        let value = value & alu::mask::<SIZE>();
        if self.state.translating {
            return self.write_mapped::<B, SIZE>(bus, address, value, function);
        }
        match bus.write(address, Self::width::<SIZE>(), value, function, self.state.clock) {
            Ok(clocks) => self.idle::<B>(clocks),
            Err(BusError) => {
                self.unanswered(Fault { kind: FaultKind::Data, address, write: true, size: SIZE, function, data: value })?;
            }
        }
        if self.state.cacr & ENABLE_DATA != 0 {
            self.write_to_cache::<B, SIZE>(bus, address, Some(address), value, function);
        }
        Ok(())
    }

    /// A write through the MMU.
    #[inline(never)]
    fn write_mapped<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, value: u32, function: u8) -> Done {
        let mut keep = None;
        let answer = self.translate(bus, address, function, true).and_then(|(place, inhibited)| {
            keep = (!inhibited).then_some(place);
            bus.write(place, Self::width::<SIZE>(), value, function, self.state.clock)
        });
        match answer {
            Ok(clocks) => self.idle::<B>(clocks),
            Err(BusError) => {
                self.unanswered(Fault { kind: FaultKind::Data, address, write: true, size: SIZE, function, data: value })?;
            }
        }
        if self.state.cacr & ENABLE_DATA != 0 {
            self.write_to_cache::<B, SIZE>(bus, address, keep, value, function);
        }
        Ok(())
    }

    /// What a write does to the data cache (6.1.2.1 in the manual). One that hits updates it, even frozen. One that
    /// misses only matters with write-allocate on: a whole aligned long word goes in, and anything less empties the
    /// entry, which might be the same memory seen from the other mode.
    ///
    /// The chip doesn't look at CIIN on a write, so it would keep a long word written to a chip register. A real
    /// Amiga stops that some other way; here `cacheable` does.
    ///
    /// `place` is where the address is in memory, or nothing if its page isn't to be cached.
    #[inline(always)]
    fn write_to_cache<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, place: Option<u32>, value: u32, function: u8) {
        let key = Self::data_key(address, function);
        let entry = slot(address);
        let cache = &mut self.state.data;
        if cache.keys[entry] == key {
            let up = (4 - SIZE - (address & 3)) * 8;
            cache.data[entry] = cache.data[entry] & !(alu::mask::<SIZE>() << up) | value << up;
        } else if self.state.cacr & (WRITE_ALLOCATE | FREEZE_DATA) == WRITE_ALLOCATE {
            if SIZE == 4 && function != CPU_SPACE && place.is_some_and(|place| bus.cacheable(place)) {
                cache.fill(address, key, value);
            } else {
                cache.keys[entry] = EMPTY;
            }
        }
    }

    /// The read of a read-modify-write, which always goes to the bus. What it reads does go in the cache.
    fn read_locked<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32) -> Done<u32> {
        let function = self.data();
        self.locked = true;
        if !B::FORTY && self.state.cacr & ENABLE_DATA != 0 {
            for at in [address, address.wrapping_add(SIZE - 1)] {
                if self.state.data.get(at, Self::data_key(at, function)).is_some() {
                    self.state.data.clear_entry(at);
                }
            }
        }
        let value = self.read::<B, SIZE>(bus, address, function)?;
        self.locked = false;
        Ok(value)
    }

    fn write_locked<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, value: u32) -> Done {
        self.locked = true;
        self.write::<B, SIZE>(bus, address, value, self.data())?;
        self.locked = false;
        Ok(())
    }

    /// A data access nothing answered: a fault, unless a handler has already made this access for the instruction.
    #[cold]
    fn unanswered(&mut self, fault: Fault) -> Done<u32> {
        self.fault = fault;
        let s = &self.state;
        if s.repairs != 0 && s.repaired_pc == self.start {
            let done = s.repaired[..usize::from(s.repairs)].iter().find(|done| done.address == fault.address && done.write == fault.write);
            if let Some(done) = done {
                return Ok(done.data & if fault.size == 4 { !0 } else { (1 << (fault.size * 8)) - 1 });
            }
        }
        Err(Abandoned)
    }

    // ---- Exceptions ----

    /// Takes an exception. Everything's written, and the handler's address read, before the stack pointer moves, so
    /// that a fault on the way leaves it alone.
    fn exception<B: Bus>(&mut self, bus: &mut B, vector: u8, back: u32, frame: Frame) -> Done {
        if B::FORTY {
            self.doing.whole = true;
            self.wait(forty::exception_clocks::<B>());
        }
        if B::SIXTY {
            self.unlock();
            // One that ends in an exception isn't traced.
            self.refused = true;
        }
        let sr = self.state.sr;
        self.state.set_sr((sr | S) & !(T0 | T1));
        let sp = self.push_frame(bus, sr, back, vector, frame)?;
        self.vector(bus, vector, sp)
    }

    /// Writes a frame below the stack pointer, and answers where it starts.
    fn push_frame<B: Bus>(&mut self, bus: &mut B, sr: u16, back: u32, vector: u8, frame: Frame) -> Done<u32> {
        let (format, length) = match frame {
            Frame::Short => (0, 8),
            Frame::WithAddress(_) => (0x2000, 12),
            Frame::AfterStore(_) => (0x3000, 12),
        };
        let sp = self.state.r[15].wrapping_sub(length);
        if let Frame::WithAddress(address) | Frame::AfterStore(address) = frame {
            self.write::<B, 4>(bus, sp.wrapping_add(8), address, SUPERVISOR_DATA)?;
        }
        self.write::<B, 4>(bus, sp.wrapping_add(4), back << 16 | format | (u32::from(vector) * 4), SUPERVISOR_DATA)?;
        self.write::<B, 4>(bus, sp, u32::from(sr) << 16 | back >> 16, SUPERVISOR_DATA)?;
        Ok(sp)
    }

    /// Goes to an exception's handler, with the stack pointer where its frame starts.
    fn vector<B: Bus>(&mut self, bus: &mut B, vector: u8, sp: u32) -> Done {
        let handler = self.read::<B, 4>(bus, self.state.vbr.wrapping_add(u32::from(vector) * 4), SUPERVISOR_DATA)?;
        self.state.r[15] = sp;
        self.taken = vector;
        self.jump(handler);
        Ok(())
    }

    #[cold]
    fn interrupt<B: Bus>(&mut self, bus: &mut B, level: u8) -> Done {
        let (sr, back) = (self.state.sr, self.state.pc);
        let vector = 24 + level;
        self.state.stopped = false;
        self.idle::<B>(11);
        if B::FORTY {
            self.doing = forty::Doing { whole: true, ..forty::Doing::default() };
            self.forty_free();
            self.wait(forty::exception_clocks::<B>());
        }
        if B::SIXTY {
            self.unlock();
        }
        let clocks = bus.acknowledge(level, self.state.clock);
        self.wait(clocks);
        let during = (sr | S) & !(T0 | T1 | 0x700 | if B::SIXTY { M } else { 0 }) | u16::from(level) << 8;
        self.state.set_sr(during);
        let mut sp = self.push_frame(bus, sr, back, vector, Frame::Short)?;
        if during & M != 0 {
            // The frame's on the master stack. The handler runs on the interrupt stack, with a throwaway frame there
            // whose status register says where to find the real one.
            self.state.r[15] = sp;
            self.state.set_sr(during & !M);
            sp = self.state.r[15].wrapping_sub(8);
            self.write::<B, 4>(bus, sp.wrapping_add(4), back << 16 | 0x1000 | (u32::from(vector) * 4), SUPERVISOR_DATA)?;
            self.write::<B, 4>(bus, sp, u32::from(sr | S) << 16 | back >> 16, SUPERVISOR_DATA)?;
        }
        self.vector(bus, vector, sp)
    }

    /// Puts the registers back as they were before the instruction.
    fn undo(&mut self) {
        self.state.set_sr(self.start_sr);
        while self.undone > 0 {
            self.undone -= 1;
            let (register, value) = self.undo[self.undone & 3];
            self.state.r[usize::from(register & 15)] = value;
        }
        self.state.pc = self.start;
    }

    /// A bus or address error's exception, always with the long frame. Another fault before it's done halts the
    /// processor.
    #[cold]
    fn faulted<B: Bus>(&mut self, bus: &mut B) -> Done {
        if B::FORTY {
            return self.forty_faulted(bus);
        }
        let fault = self.fault;
        self.undo();
        let (sr, pc) = (self.state.sr, self.state.pc);
        let mut frame = [0u32; 23];
        let status = match fault.kind {
            FaultKind::Data => {
                let size = [0, 1, 2, 0, 0][fault.size as usize];
                1 << 8 | u32::from(self.locked) << 7 | u32::from(!fault.write) << 6 | size << 4 | u32::from(fault.function)
            }
            // Stage B's fault and rerun bits, or for an odd address both stages' rerun bits.
            FaultKind::Program => 0x5000,
            FaultKind::Address => 0x3000,
        };
        self.locked = false;
        let vector = if fault.kind == FaultKind::Address { 3 } else { 2 };
        frame[0] = u32::from(sr) << 16 | pc >> 16;
        frame[1] = pc << 16 | 0xB000 | (vector * 4);
        // The internal word before the status is ours: whether there was a data fault, for RTE.
        frame[2] = u32::from(fault.kind == FaultKind::Data) << 16 | status;
        frame[3] = u32::from(self.opcode);
        frame[4] = fault.address;
        frame[6] = fault.data;
        frame[9] = fault.address;
        self.state.trace_due = false;
        self.state.set_sr((sr | S) & !(T0 | T1));
        self.idle::<B>(12);
        let sp = self.state.r[15].wrapping_sub(92);
        for (n, long) in frame.iter().enumerate().rev() {
            self.write::<B, 4>(bus, sp.wrapping_add(n as u32 * 4), *long, SUPERVISOR_DATA)?;
        }
        self.vector(bus, vector as u8, sp)?;
        if self.state.pc & 1 != 0 { Err(Abandoned) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests;

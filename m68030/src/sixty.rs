//! What only the 68060 has: how it tells of a fault, its own few instructions, and how long things take it, since it can
//! do two at once. Its caches and MMU are the 68040's in `forty`, but for their size and what's marked there.
//!
//! Every fault gives the instruction up, writes as well as reads, and it begins again when the handler's done.
//!
//! It left out some of the others' instructions for a program to do: MOVEP, CHK2, CMP2, CAS2, a CAS that isn't aligned,
//! and multiplying to or dividing from 64 bits. They're an exception of their own, number 61.
//!
//! The clocks are the MC68060 User's Manual's (section 10), with everything in the caches. Of what goes on beside them,
//! this has the second instruction that goes along with a first (its six tests, as far as the instruction's first word
//! tells), the wait for a register that an address is made from, the branch cache, the store buffer of four, and the
//! FPU working while other instructions go by. The instruction buffer isn't here, so a miss of the instruction cache is
//! waited for in full.
//!
//! From the MC68060 User's Manual and the M68000 Family Programmer's Reference Manual.

use super::decode::{self, Bit, Field, Kind, Size, Sum};
use super::execute::{high_register, place};
use super::forty::{Doing, Found, Lost};
use super::*;
use alu::Shift;

/// The exception for an instruction it left out.
pub(super) const NOT_HERE: u8 = 61;

/// The cache control register's bits, besides the 68040's two.
pub(super) const NO_NEW_DATA: u32 = 1 << 30;
const STORE_BUFFER: u32 = 1 << 29;
pub(super) const KEEP_PUSHED: u32 = 1 << 28;
const BRANCHES: u32 = 1 << 23;
const CLEAR_BRANCHES: u32 = 1 << 22;
const CLEAR_USER_BRANCHES: u32 = 1 << 21;
pub(super) const NO_NEW_INSTRUCTIONS: u32 = 1 << 14;
/// Those that are kept: with those above, half of either cache, which is only a bit here.
const CACR_BITS: u32 = 0xF880_E000;

/// The translation control register's.
const TC_BITS: u32 = 0xFFFE;

/// The configuration register: which chip it is, and the bits that can be written. The number's the last revision's.
const CHIP: u32 = 0x0430_0600;
const WITHOUT_FPU: u32 = 1 << 16;
const PCR_BITS: u32 = 0x83;
/// The FPU's off.
pub(super) const NO_FLOAT: u32 = 2;
/// Two instructions at once.
const TOGETHER: u32 = 1;

/// The fault's status word: the access.
const LATER: u32 = 1 << 27;
const LOCKED: u32 = 1 << 25;
const READ: u32 = 2 << 23;
const WRITE: u32 = 1 << 23;
const PROGRAM: u32 = 1 << 15;
/// And why.
pub(super) const NO_POINTERS: u32 = 1 << 12;
pub(super) const NO_PAGES: u32 = 1 << 11;
pub(super) const TWICE_INDIRECT: u32 = 1 << 10;
pub(super) const NO_PAGE: u32 = 1 << 9;
pub(super) const SUPERVISOR_ONLY: u32 = 1 << 8;
pub(super) const WRITE_PROTECTED: u32 = 1 << 7;
pub(super) const TABLE_ERROR: u32 = 1 << 6;
const READ_ERROR: u32 = 1 << 5;
const WRITE_ERROR: u32 = 1 << 4;
pub(super) const BY_REGISTER: u32 = 1 << 3;

/// What a branch costs. One the branch cache doesn't know: forward and taken, not taken, backward and taken, not taken.
/// One it does: taken as it thought, not taken as it thought, and not what it thought.
pub(super) type Branch = [u8; 7];
pub(super) const BRANCH: Branch = [7, 1, 3, 7, 0, 1, 7];
pub(super) const ALWAYS: Branch = [3, 3, 3, 3, 0, 0, 0];
pub(super) const CALL: Branch = [3, 3, 3, 3, 1, 1, 1];
pub(super) const ANYWHERE: Branch = [5; 7];
pub(super) const COUNT: Branch = [3, 8, 3, 8, 2, 2, 8];
pub(super) const COUNT_ALWAYS: Branch = [3, 7, 3, 7, 1, 1, 7];
pub(super) const FLOAT_BRANCH: Branch = [8, 2, 8, 2, 2, 2, 8];

/// What only the 68060 has between one instruction and the next.
#[derive(Clone, Debug, PartialEq)]
#[derive(limoniter_kept::Kept)]
pub struct Sixty {
    /// The processor configuration register's bits that can be written, and the bus control register.
    pub pcr: u32,
    /// What an Amiga's card does till a 68060.library comes, when this isn't empty: where Kickstart is, which doesn't know
    /// the chip. A reset leaves the FPU turned off, since Kickstart takes an empty frame for one longword and its tasks go
    /// wrong with the 68060's three; and the instructions the chip hasn't got, which Kickstart 2.04 has one of in its clock,
    /// are done by the card for as long as it's Kickstart that would be asked to.
    pub card: std::ops::Range<u32>,
    pub buscr: u32,
    /// The branch cache: an instruction's address, and how sure it is that it's taken, 0 to 3.
    branches: [(u32, u8); 256],
    /// Another instruction could go along with the last.
    pub(super) open: bool,
    /// The registers the last instruction, or the two, made: by working them out, and by stepping them.
    made: u16,
    stepped: u16,
    /// It had memory's one place; what it made can go straight to the second; or only to be stored.
    memory: bool,
    passes: bool,
    stores: bool,
    /// Registers that an address can't be made from till then.
    late: u16,
    ready: u64,
    /// When the FPU's done with what it's doing.
    pub(super) float_free: u64,
    /// When each of the writes in the store buffer is done.
    buffer: [u64; 4],
    turn: u8,
    /// When a branch last cost nothing.
    folded: u64,
}

impl Default for Sixty {
    fn default() -> Sixty {
        Sixty {
            pcr: 0,
            card: 0..0,
            buscr: 0,
            branches: [(1, 0); 256],
            open: false,
            made: 0,
            stepped: 0,
            memory: false,
            passes: false,
            stores: false,
            late: 0,
            ready: 0,
            float_free: 0,
            buffer: [0; 4],
            turn: 0,
            folded: 0,
        }
    }
}

impl Sixty {
    pub(super) fn reset(&mut self) {
        let card = self.card.clone();
        *self = Sixty { pcr: if card.is_empty() { 0 } else { NO_FLOAT }, card, ..Sixty::default() };
    }

    pub(super) fn forget_branches(&mut self) {
        // No instruction's at an odd address.
        self.branches = [(1, 0); 256];
    }
}

impl Cpu {
    /// RESET puts everything back but the processor. A card with one that Kickstart doesn't know puts that back too, for
    /// Kickstart to start again with: its FPU and its MMU off, and what's only in the data cache in memory.
    pub(super) fn card_restarts<B: Bus>(&mut self, bus: &mut B) {
        if self.state.sixty.card.is_empty() || self.state.model != Model::M68060 {
            return;
        }
        self.push_everything(bus);
        self.state.sixty.pcr |= NO_FLOAT;
        self.state.forty.reset();
    }

    /// Whether a card does an instruction that isn't in the chip. It takes about as long as a library's program would.
    #[cold]
    pub(super) fn card_does_it<B: Bus>(&mut self, bus: &mut B) -> bool {
        if self.state.sixty.card.is_empty() {
            return false;
        }
        let handler = self.read::<B, 4>(bus, self.state.vbr.wrapping_add(u32::from(NOT_HERE) * 4), SUPERVISOR_DATA);
        let does = handler.is_ok_and(|at| self.state.sixty.card.contains(&at));
        if does {
            self.wait(120);
        }
        does
    }
}

impl State {
    pub(super) fn set_later_cacr(&mut self, value: u32) {
        self.cacr = value & CACR_BITS;
        self.forty.forget_line();
        if value & (CLEAR_BRANCHES | CLEAR_USER_BRANCHES) != 0 {
            self.sixty.forget_branches();
        }
    }
}

// ---- Clocks ----

/// Which instructions one can go along with, in the manual's classes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Either first or second.
    Either,
    /// First, with another beside it.
    First,
    /// By itself.
    Alone,
}

/// What an instruction's first word says of how long it takes.
#[derive(Clone, Copy)]
struct Cost {
    clocks: u8,
    class: Class,
    /// It uses memory.
    memory: bool,
    /// It can't be second: its address is made in a way that only the first's can be.
    never_second: bool,
    /// What it makes can go straight to the second.
    passes: bool,
    /// It works out a long word in a data register, or it stores one.
    long: bool,
    store: bool,
    /// Nothing else may still be going on.
    waits: bool,
    /// Registers: read, worked out, stepped, and used for addresses.
    reads: u16,
    makes: u16,
    steps: u16,
    base: u16,
    /// How long after it what it made can be in an address.
    late: u8,
}

const PLAIN: Cost = Cost {
    clocks: 1,
    class: Class::Alone,
    memory: false,
    never_second: false,
    passes: false,
    long: false,
    store: false,
    waits: false,
    reads: 0,
    makes: 0,
    steps: 0,
    base: 0,
    late: 2,
};

impl Cost {
    /// An operand, by its mode and register.
    fn with(mut self, (mode, register): (usize, usize)) -> Cost {
        let address = 0x100 << register;
        match mode {
            0 => self.reads |= 1 << register,
            1 => self.reads |= address,
            2 | 5 | 6 => self.base |= address,
            3 | 4 => {
                self.base |= address;
                self.steps |= address;
            }
            9 | 10 => self.never_second = true,
            _ => {}
        }
        self.memory |= (2..11).contains(&mode);
        self
    }

    fn of(word: u16, kind: Kind) -> Cost {
        let from = place(word);
        let (mode, register) = from;
        let high = high_register(word);
        let either = Cost { class: Class::Either, ..PLAIN };
        let first = Cost { class: Class::First, ..PLAIN };
        let long = |size: Size| size == Size::L;
        // With an immediate number as well as an address that has words of its own, there are too many for one.
        let numbered = |cost: Cost| if (5..9).contains(&mode) { Cost { clocks: 2, class: Class::First, ..cost } } else { cost };
        let to_place = |cost: Cost| {
            let cost = cost.with(from);
            if mode == 0 { Cost { makes: 1 << register, ..cost } } else { cost }
        };
        match kind {
            Kind::Move(size) => {
                let to = usize::from(word >> 6 & 7);
                let to = if to < 7 { to } else { 7 + high };
                let cost = either.with(from);
                if to == 0 {
                    let late = if mode == 11 && long(size) { 0 } else { 2 };
                    return Cost { makes: 1 << high, passes: long(size), late, ..cost };
                }
                let store = mode == 0 && long(size);
                let both = Cost { memory: true, store, ..cost.with((to, high)) };
                match mode {
                    0 | 1 => both,
                    11 => Cost { clocks: if to < 5 { 1 } else { 2 }, class: Class::First, ..both },
                    _ => Cost { clocks: 2, class: Class::First, ..both },
                }
            }
            Kind::MoveA(size) => {
                let late = match mode {
                    11 if long(size) => 0,
                    2..11 if long(size) => 1,
                    _ => 2,
                };
                Cost { makes: 0x100 << high, passes: long(size), late, ..either.with(from) }
            }
            Kind::MoveQ => Cost { makes: 1 << high, passes: true, late: 0, ..either },
            Kind::ToRegister(sum, size) => {
                let cost = either.with(from);
                let makes = if sum == Sum::Cmp { 0 } else { 1 << high };
                Cost { reads: cost.reads | 1 << high, makes, long: long(size), ..cost }
            }
            Kind::ToPlace(_, size) => {
                let cost = to_place(either);
                Cost { reads: cost.reads | 1 << high, long: long(size) && mode == 0, ..cost }
            }
            Kind::Immediate(sum, size) => {
                let cost = numbered(to_place(either));
                if sum == Sum::Cmp { Cost { makes: 0, ..cost } } else { Cost { long: long(size) && mode == 0, ..cost } }
            }
            Kind::Quick { size, .. } => {
                let cost = to_place(either);
                if mode == 1 { Cost { makes: 0x100 << register, ..cost } } else { Cost { long: long(size) && mode == 0, ..cost } }
            }
            Kind::Address(sum, _) => {
                let cost = either.with(from);
                let itself = 0x100 << high;
                let clocks = 1 + u8::from(matches!(mode, 3 | 4) && register == high);
                Cost { clocks, reads: cost.reads | itself, makes: if sum == Sum::Cmp { 0 } else { itself }, ..cost }
            }
            Kind::Extended { .. } | Kind::Decimal { .. } | Kind::Pack | Kind::Unpk => {
                if word & 8 == 0 {
                    Cost { makes: 1 << high, ..PLAIN }
                } else {
                    Cost { clocks: 2, ..PLAIN.with((4, register)).with((4, high)) }
                }
            }
            Kind::Cmpm(_) => Cost { clocks: 2, ..first.with((3, register)).with((3, high)) },
            Kind::Clr(size) => {
                let cost = to_place(either);
                Cost { reads: 0, late: if long(size) { 0 } else { 2 }, ..cost }
            }
            Kind::One(decode::One::Negx, _) | Kind::Nbcd => to_place(PLAIN),
            Kind::One(_, size) => Cost { long: long(size) && mode == 0, ..to_place(either) },
            Kind::Tst(_) => either.with(from),
            Kind::Tas if mode == 0 => to_place(PLAIN),
            Kind::Tas => Cost { clocks: 17, waits: true, ..PLAIN.with(from) },
            Kind::MulU | Kind::MulS => Cost { clocks: 2, makes: 1 << high, ..PLAIN.with(from) },
            Kind::DivU | Kind::DivS => Cost { clocks: 22, makes: 1 << high, ..PLAIN.with(from) },
            Kind::MulLong | Kind::DivLong => {
                let clocks = if kind == Kind::MulLong { 2 } else { 38 } + u8::from(matches!(mode, 6..=8 | 10 | 11));
                // Which register it makes is in the next word.
                Cost { clocks, makes: 0xFF, ..PLAIN.with(from) }
            }
            Kind::Chk(_) => Cost { clocks: 2, ..PLAIN.with(from) },
            Kind::Cas(_) => Cost { clocks: 19 + u8::from(mode > 5), waits: true, ..PLAIN.with(from) },
            Kind::BitByRegister(_) => to_place(PLAIN),
            Kind::BitByNumber(what) => {
                let cost = numbered(Cost { class: Class::First, ..to_place(either) });
                if what == Bit::Test { Cost { makes: 0, ..cost } } else { cost }
            }
            Kind::BitField(what) => {
                let clocks = match what {
                    Field::Change | Field::Clear | Field::Set => 8,
                    Field::FindFirst => 9,
                    _ => 6,
                };
                Cost { clocks: clocks + u8::from(mode > 5), makes: 0xFF, ..PLAIN.with(from) }
            }
            Kind::ShiftRegister(shift, _, size) => {
                let class = if shift == Shift::ThroughX { Class::Alone } else { Class::Either };
                let by = if word & 0x20 != 0 { 1 << high } else { 0 };
                Cost { class, reads: 1 << register | by, makes: 1 << register, long: long(size), ..PLAIN }
            }
            Kind::ShiftMemory(shift, _) => {
                let class = if shift == Shift::ThroughX { Class::Alone } else { Class::Either };
                Cost { class, ..PLAIN.with(from) }
            }
            Kind::MoveMToMemory(_) => PLAIN.with(from),
            Kind::MoveMToRegisters(_) => Cost { makes: !0, ..PLAIN.with(from) },
            Kind::Lea => Cost { makes: 0x100 << high, late: 0, memory: false, ..either.with(from) },
            Kind::Pea => PLAIN.with(from),
            // What these cost is known when it's known where they go: see `branch_clocks`.
            Kind::Bcc | Kind::Bsr | Kind::DBcc | Kind::Jmp | Kind::Jsr => {
                let cost = Cost { clocks: 0, ..PLAIN };
                if matches!(kind, Kind::Jmp | Kind::Jsr) { cost.with(from) } else { cost }
            }
            Kind::Scc => to_place(first),
            Kind::TrapCc if word & 0xF00 == 0x100 => either,
            Kind::Swap => Cost { makes: 1 << register, ..PLAIN },
            Kind::Exg => Cost { makes: 0x101 << register | 0x101 << high, ..PLAIN },
            Kind::Ext(size) => Cost { reads: 1 << register, makes: 1 << register, long: !matches!(size, Size::W), ..either },
            Kind::Link(_) => Cost { clocks: 2, class: Class::First, makes: 0x100 << register | 0x8000, memory: true, late: 0, ..PLAIN },
            Kind::Unlk => Cost { makes: 0x100 << register | 0x8000, memory: true, ..PLAIN },
            Kind::LogicStatus { whole: false, .. } => PLAIN,
            Kind::MoveToCcr => either.with(from),
            Kind::LogicStatus { .. } | Kind::MoveToSr => Cost { clocks: 12, waits: true, ..PLAIN.with(from) },
            Kind::MoveFromUsp => Cost { makes: 0x100 << register, ..PLAIN },
            Kind::MoveC => Cost { clocks: 12, waits: true, makes: !0, ..PLAIN },
            Kind::MoveS(_) => Cost { clocks: 2, makes: !0, ..PLAIN.with(from) },
            Kind::Reset => Cost { clocks: 45, waits: true, ..PLAIN },
            Kind::Nop => Cost { clocks: 9, waits: true, ..PLAIN },
            Kind::Stop => Cost { clocks: 8, waits: true, ..PLAIN },
            Kind::Rte => Cost { clocks: 17, waits: true, ..PLAIN },
            Kind::Rts | Kind::Rtd => Cost { clocks: 7, memory: true, ..PLAIN },
            Kind::Rtr => Cost { clocks: 8, memory: true, ..PLAIN },
            // Those with a register's or an immediate operand say more in the next word.
            Kind::Float => Cost { class: if mode == 11 { Class::Alone } else { Class::First }, ..PLAIN.with(from) },
            _ => PLAIN,
        }
    }
}

fn costs() -> &'static [Cost; 0x10000] {
    static TABLE: std::sync::OnceLock<Box<[Cost; 0x10000]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let kinds = decode::table();
        let all: Vec<Cost> = (0..=0xFFFF).map(|word| Cost::of(word, kinds[usize::from(word)])).collect();
        all.into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!("a cost for each of 65,536 words"))
    })
}

impl Cpu {
    /// An instruction's clocks, as it begins.
    #[inline(always)]
    pub(super) fn begin_clocks(&mut self, word: u16) {
        let cost = &costs()[usize::from(word)];
        let state = &mut self.state;
        let s = &mut state.sixty;
        if cost.base & s.late != 0 {
            state.clock = state.clock.max(s.ready);
        }
        let paired = s.open
            && cost.class == Class::Either
            && !(cost.never_second || s.memory && cost.memory)
            && cost.base & (s.made | s.stepped) == 0
            && (cost.reads & s.made == 0 || s.passes || s.stores && cost.store);
        if paired {
            s.open = false;
            s.made |= cost.makes;
            s.stepped |= cost.steps;
            self.doing.paired = true;
        } else {
            if cost.waits {
                state.clock = state.clock.max(state.forty.busy).max(s.float_free);
            }
            state.clock += u64::from(cost.clocks);
            s.open = cost.class != Class::Alone && s.pcr & TOGETHER != 0;
            (s.made, s.stepped) = (cost.makes, cost.steps);
            (s.memory, s.passes, s.stores) = (cost.memory, cost.passes, cost.long);
        }
        if cost.makes != 0 {
            s.late &= !cost.makes;
            if cost.late != 0 {
                s.late |= cost.makes;
                s.ready = state.clock + u64::from(cost.late);
            }
        }
    }

    /// An index in an address: the register might not be ready, and a second instruction can't have the longer ones.
    #[inline(always)]
    pub(super) fn index_clocks(&mut self, word: u16) {
        let register = 1u16 << (word >> 12);
        let longer = word & 0x100 != 0;
        let s = &self.state.sixty;
        let slow = u64::from(matches!(word >> 9 & 3, 1 | 3) || word & 0x800 == 0);
        if s.late & register != 0 && self.state.clock < s.ready + slow {
            self.state.clock = s.ready + slow;
        }
        if longer || self.doing.paired && (s.made | s.stepped) & register != 0 {
            self.wait(1);
        }
    }

    /// A branch's clocks, and what the branch cache makes of it.
    pub(super) fn branch_clocks(&mut self, clocks: Branch, taken: bool, backward: bool) {
        let state = &mut self.state;
        let entry = &mut state.sixty.branches[(self.start >> 1 & 255) as usize];
        let on = state.cacr & BRANCHES != 0;
        let which = if on && entry.0 == self.start {
            let thought = entry.1 > 1;
            entry.1 = if taken { (entry.1 + 1).min(3) } else { entry.1.saturating_sub(1) };
            if thought != taken { 6 } else { 5 - usize::from(taken) }
        } else {
            if on {
                *entry = (self.start, if taken { 2 } else { 1 });
            }
            usize::from(backward) * 2 + usize::from(!taken)
        };
        let clocks = clocks[which];
        // One that costs nothing goes along with what's before it, so there has to have been something.
        if clocks == 0 {
            if state.sixty.folded == state.clock {
                state.clock += 1;
            }
            state.sixty.folded = state.clock;
        }
        state.clock += u64::from(clocks);
        if !taken && clocks == 1 {
            let s = &mut state.sixty;
            s.open = s.pcr & TOGETHER != 0;
            (s.made, s.stepped, s.memory) = (0, 0, false);
        }
    }

    /// A branch that isn't taken, which way it would have gone being in its displacement.
    pub(super) fn not_taken_clocks<B: Bus>(&mut self, bus: &mut B) -> Done {
        let from = self.state.pc;
        let backward = match self.opcode as u8 {
            0 | 0xFF => self.fetch(bus)? >> 15 != 0,
            by => by >> 7 != 0,
        };
        self.state.pc = from;
        self.branch_clocks(BRANCH, false, backward);
        Ok(())
    }

    /// A write to memory. With the store buffer on there can be four waiting for the bus, if it's memory of the
    /// processor's own.
    pub(super) fn store_buffer<B: Bus>(&mut self, bus: &mut B, place: u32, width: Width, data: u32, function: u8) -> Result<(), BusError> {
        if self.state.cacr & STORE_BUFFER == 0 || !bus.cacheable(place & !3) {
            self.forty_free();
            let clocks = bus.write(place, width, data, function, self.state.clock)?;
            self.wait(clocks + 2);
            return Ok(());
        }
        let turn = usize::from(self.state.sixty.turn & 3);
        self.state.clock = self.state.clock.max(self.state.sixty.buffer[turn]);
        let clocks = bus.write(place, width, data, function, self.state.clock)?;
        let done = self.state.clock.max(self.state.forty.busy) + u64::from(clocks);
        self.state.forty.busy = done;
        self.state.sixty.buffer[turn] = done;
        self.state.sixty.turn = self.state.sixty.turn.wrapping_add(1);
        Ok(())
    }

    // ---- Faults ----

    /// An exception puts the bus control register's bits where the handler can put them back from.
    pub(super) fn unlock(&mut self) {
        let register = &mut self.state.sixty.buscr;
        *register = *register >> 1 & 0x5000_0000;
    }

    /// A fault's frame, the instruction having been undone.
    pub(super) fn fault_frame<B: Bus>(&mut self, bus: &mut B, fault: Fault, doing: Doing, sr: u16, locked: bool) -> Done {
        let program = fault.kind == FaultKind::Program;
        let bit = |so: bool, bit: u32| if so { bit } else { 0 };
        let size = match fault.size {
            _ if program => 2,
            1 => 0,
            2 => 1,
            16 => 3,
            _ => 2,
        };
        // Data's data even where the address was made from the program counter.
        let function = if !program && fault.function & 3 == 2 { fault.function & 4 | 1 } else { fault.function };
        let transfer = match (fault.size, function & 3) {
            (16, _) => 1,
            (_, 0 | 3) => 2,
            _ => 0,
        };
        let why = if doing.translation {
            doing.why
        } else if fault.write {
            WRITE_ERROR
        } else {
            READ_ERROR
        };
        let status = bit(if program { fault.address != self.start } else { doing.later }, LATER)
            | bit(program, PROGRAM)
            | bit(locked, LOCKED)
            | bit(fault.write || locked, WRITE)
            | bit(!fault.write || locked, READ)
            | size << 21
            | transfer << 19
            | u32::from(function) << 16
            | why;
        let pc = self.state.pc;
        let address = if program { self.start } else { fault.address };
        let sp = self.state.r[15].wrapping_sub(16);
        for (n, long) in [u32::from(sr) << 16 | pc >> 16, pc << 16 | 0x4008, address, status].into_iter().enumerate().rev() {
            self.write::<B, 4>(bus, sp.wrapping_add(n as u32 * 4), long, SUPERVISOR_DATA)?;
        }
        self.vector(bus, 2, sp)?;
        if self.state.pc & 1 != 0 { Err(Abandoned) } else { Ok(()) }
    }

    // ---- Its own instructions ----

    /// MOVEC, for the registers the 68040 hasn't got or has otherwise, and those that this hasn't: nothing if it's any
    /// other, or whether there's such a register.
    pub(super) fn sixty_control(&mut self, word: u16) -> Option<bool> {
        let without = self.state.fpu.is_none();
        let s = &mut self.state;
        let general = s.r[usize::from(word >> 12)];
        let load = self.opcode & 1 != 0;
        let value = match word & 0xFFF {
            0x003 if load => {
                s.forty.tc = general & TC_BITS;
                s.forty.forget();
                return Some(true);
            }
            0x003 => s.forty.tc,
            0x008 if load => {
                s.sixty.buscr = general & 0xF000_0000;
                return Some(true);
            }
            0x008 => s.sixty.buscr,
            0x808 if load => {
                s.sixty.pcr = general & PCR_BITS;
                return Some(true);
            }
            0x808 => CHIP | s.sixty.pcr | if without { WITHOUT_FPU } else { 0 },
            0x802..=0x805 => return Some(false),
            _ => return None,
        };
        s.r[usize::from(word >> 12)] = value;
        Some(true)
    }

    /// PLPAR and PLPAW: where an address really is, with a fault if a read or a write there would have one.
    pub(super) fn physical_address<B: Bus>(&mut self, bus: &mut B) -> Done {
        let what = self.opcode >> 3 & 31;
        if what & 0x17 != 0x11 {
            return self.refuse(bus, 11);
        }
        if !self.supervisor() {
            return self.refuse(bus, 8);
        }
        let (write, register) = (what & 8 == 0, usize::from(self.opcode & 7));
        let address = self.a(register);
        let function = self.state.dfc as u8;
        self.wait(14);
        let found: Found = if function & 3 == 2 {
            self.find_page::<B, false>(bus, address, function & 4 != 0, write)
        } else {
            self.find_page::<B, true>(bus, address, function & 4 != 0, write)
        };
        match found {
            Ok((place, _)) => self.set_a(register, place),
            Err(Lost::Page | Lost::Table) => {
                self.doing.translation = true;
                self.fault = Fault { kind: FaultKind::Data, address, write, size: 1, function, data: 0 };
                return Err(Abandoned);
            }
        }
        Ok(())
    }

    /// LPSTOP, which is STOP with less said on the bus.
    pub(super) fn low_power_stop<B: Bus>(&mut self, bus: &mut B) -> Done {
        if self.opcode != 0xF800 || self.fetch(bus)? != 0x01C0 {
            return self.refuse(bus, 11);
        }
        if !self.supervisor() {
            return self.refuse(bus, 8);
        }
        let sr = self.fetch(bus)?;
        self.state.set_sr(sr);
        self.state.stopped = true;
        self.wait(8);
        Ok(())
    }
}

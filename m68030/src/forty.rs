//! What only the 68040 has: its two 4K caches, its MMU, how it tells of a fault, and the instructions for them. The
//! 68060's caches and MMU are here too, being nearly the same. How they differ is marked with `B::SIXTY`.
//!
//! The caches are looked up by where memory really is, so an address is translated first. Each has 64 sets of four
//! lines, and a line is sixteen bytes. A page can be copyback: a write to it stays in the data cache, and memory is
//! only told when the line has to make room or a program pushes it out with CPUSH. So memory can be out of date, and
//! whatever else reads it sees what's there and not what's in the cache, as on the chip. (The real one can watch the
//! bus for that. A machine has to ask it to, and this doesn't.)
//!
//! The MMU has one tree of tables for the user and one for the supervisor, always of three levels and with pages of
//! 4K or 8K, and remembers 64 pages for the program and 64 for data. One that wasn't there is remembered as well: a
//! handler that brings a page in has to flush it.
//!
//! A fault of a read, or of the program's own words, gives the instruction up, and it begins again when the handler's
//! done. A write is different. The chip has gone on by the time it finds that a write can't be made, so the
//! instruction is finished, and the write is left in the frame for the handler to make (a writeback). Those that
//! write several times, MOVEM and MOVE16 and the FPU's longer ones, begin again. After a fault in the middle of a
//! MOVEM, writes it's already told of are passed over if they fault again, so that a handler that means to ignore
//! them gets past.
//!
//! Writes to memory of its own go on while the processor does something else, one at a time.
//!
//! From the M68000 Family Programmer's Reference Manual: the registers, the instructions, and the frames' layouts. The
//! tables, and the bits of the status words in the frame, are as NetBSD's headers have them.
//! How long things take is approximate: one clock for most, and what's well known of the rest.

use super::decode::Kind;
use super::execute::place;
use super::special::data_register;
use super::*;

/// The cache control register: the data cache on, and the instruction cache.
const DATA_ON: u32 = 1 << 31;
const INSTRUCTIONS_ON: u32 = 1 << 15;
pub(super) const CACR_BITS: u32 = DATA_ON | INSTRUCTIONS_ON;

/// For an exception, besides what it writes and reads.
pub(super) const fn exception_clocks<B: Bus>() -> u32 {
    if B::SIXTY { 17 } else { 12 }
}

/// The translation control register: translation on, and pages of 8K.
const ON: u32 = 1 << 15;
const PAGES_8K: u32 = 1 << 14;

/// A descriptor's bits. A page's cache mode is 0 for write-through, 1 for copyback, and 2 or 3 for not at all.
const RESIDENT: u32 = 1;
const PROTECTED: u32 = 1 << 2;
const USED: u32 = 1 << 3;
const MODIFIED: u32 = 1 << 4;
const MODE: u32 = 3 << 5;
const COPYBACK: u32 = 1 << 5;
const NOT_CACHED: u32 = 2 << 5;
const SUPERVISOR: u32 = 1 << 7;
/// For anything the translation control register says of what nothing translates: read-only.
const DEFAULT_PROTECTED: u32 = 1 << 5;
const GLOBAL: u32 = 1 << 10;
/// What the status register takes from one: G, U1, U0, S, CM, M, W and R.
const TOLD: u32 = 0x7F5;
/// The status register's own.
const TRANSPARENT: u32 = 1 << 1;
const BUS_ERROR: u32 = 1 << 11;

/// The special status word's.
const TRACE_WAITING: u32 = 1 << 13;
const IN_MOVEM: u32 = 1 << 12;
const SECOND_PAGE: u32 = 1 << 11;
const TRANSLATION: u32 = 1 << 10;
const LOCKED: u32 = 1 << 9;
const READ: u32 = 1 << 8;
/// And a writeback's, which has the rest in common with it.
const VALID_WRITEBACK: u32 = 1 << 7;

/// A cache's or an ATC's empty tag, which none can have.
const NONE: u32 = !0;

/// The most lines a cache has, which is the 68060's 8K. The 68040's has half as many.
const LINES: usize = 512;

/// Which bits of a line's number are its set's.
#[inline(always)]
const fn sets<B: Bus>() -> u32 {
    if B::SIXTY { 127 } else { 63 }
}

/// One of the caches. A tag is a line's address, with the lowest bit set.
#[derive(Clone, Debug, PartialEq)]
#[derive(limoniter_kept::Kept)]
pub struct Lines {
    tags: [u32; LINES],
    data: [[u32; 4]; LINES],
    /// The long words that memory hasn't been told of, a bit each.
    dirty: [u8; LINES],
    /// Which of a full set's lines goes next.
    turn: u8,
}

impl Default for Lines {
    fn default() -> Lines {
        Lines { tags: [NONE; LINES], data: [[0; 4]; LINES], dirty: [0; LINES], turn: 0 }
    }
}

impl Lines {
    #[inline(always)]
    fn find(&self, place: u32, sets: u32) -> Option<usize> {
        let tag = place & !15 | 1;
        let set = (place >> 4 & sets) as usize * 4;
        let tags = &self.tags[set..set + 4];
        // All four at once: there's never more than one.
        let which = usize::from(tags[1] == tag) | usize::from(tags[2] == tag) << 1 | (usize::from(tags[3] == tag) * 3);
        (tags[which & 3] == tag).then_some(set + (which & 3))
    }

    /// The line that makes room for one from there.
    fn room(&mut self, place: u32, sets: u32) -> usize {
        let set = (place >> 4 & sets) as usize * 4;
        if let Some(empty) = (set..set + 4).find(|&at| self.tags[at] == NONE) {
            return empty;
        }
        self.turn = self.turn.wrapping_add(1);
        set + usize::from(self.turn & 3)
    }

    /// How many lines there are in it, and how many of them memory hasn't been told of.
    pub fn count(&self) -> (usize, usize) {
        (self.tags.iter().filter(|&&tag| tag != NONE).count(), self.dirty.iter().filter(|&&dirty| dirty != 0).count())
    }
}

/// The pages one side of the MMU remembers: sixteen sets of four.
#[derive(Clone, Debug, PartialEq)]
#[derive(limoniter_kept::Kept)]
struct Pages {
    /// The page's address, 1, and 2 for the supervisor's.
    tags: [u32; 64],
    /// Where it is, with its descriptor's bits. One that wasn't there hasn't `RESIDENT`.
    pages: [u32; 64],
    turn: u8,
    /// The same again, whatever it was that answered, as somewhere quick to look: a tag, the 4K it's at, and
    /// `NOT_CACHED` and `COPYBACK` as they are, `RESIDENT`, and `MODIFIED` if it may be written without another look.
    quick: [(u32, u32); 64],
}

impl Default for Pages {
    fn default() -> Pages {
        Pages { tags: [NONE; 64], pages: [0; 64], turn: 0, quick: [(NONE, 0); 64] }
    }
}

impl Pages {
    fn forget_quick(&mut self) {
        self.quick = [(NONE, 0); 64];
    }
}

/// What only the 68040 has between one instruction and the next.
#[derive(Clone, Debug, PartialEq, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Forty {
    /// ITT0 and ITT1, then DTT0 and DTT1.
    pub tt: [u32; 4],
    pub tc: u32,
    pub urp: u32,
    pub srp: u32,
    pub mmusr: u32,
    pub instructions: Lines,
    pub data: Lines,
    program_pages: Pages,
    data_pages: Pages,
    /// The line the program is in, and its address by the program's reckoning, 5, and 2 for the supervisor's.
    line: [u32; 4],
    line_key: u32,
    /// When the write that's on its way to memory will have got there.
    pub(super) busy: u64,
    /// A MOVEM's address and how many of its writes a handler's been told of.
    pub(super) told: (u32, u32),
}

impl Forty {
    /// The chip's reset: both caches and translation are off. What's in the caches stays there.
    pub(super) fn reset(&mut self) {
        self.tc = 0;
        for tt in &mut self.tt {
            *tt &= !ON;
        }
        self.busy = 0;
        self.forget();
    }

    /// The longword of an address in the data cache.
    pub(super) fn held(&self, address: u32, sixty: bool) -> Option<u32> {
        let line = self.data.find(address, if sixty { 127 } else { 63 })?;
        Some(self.data.data[line][(address >> 2 & 3) as usize])
    }

    /// A byte changed from outside, in whichever of the caches has it.
    pub(super) fn change_held(&mut self, address: u32, byte: u8, sixty: bool) {
        let up = (3 - (address & 3)) * 8;
        for lines in [&mut self.instructions, &mut self.data] {
            if let Some(line) = lines.find(address, if sixty { 127 } else { 63 }) {
                let long = &mut lines.data[line][(address >> 2 & 3) as usize];
                *long = *long & !(0xFF << up) | u32::from(byte) << up;
            }
        }
        self.forget_line();
    }

    pub(super) fn forget_line(&mut self) {
        self.line_key = 0;
    }

    /// After a change to what an address might mean.
    pub(super) fn forget(&mut self) {
        self.forget_line();
        self.program_pages.forget_quick();
        self.data_pages.forget_quick();
    }

    fn page_bits(&self) -> u32 {
        if self.tc & PAGES_8K != 0 { 13 } else { 12 }
    }

    /// The transparent translation register that has an address, if either does.
    fn transparent(&self, data: bool, address: u32, supervisor: bool) -> Option<u32> {
        let from = if data { 2 } else { 0 };
        self.tt[from..from + 2].iter().copied().find(|tt| {
            let who = tt >> 13 & 3;
            tt & ON != 0 && (address ^ tt) >> 24 & !(tt >> 16) & 0xFF == 0 && (who > 1 || (who == 1) == supervisor)
        })
    }
}

/// What the instruction running has done so far that matters if a fault stops it.
#[derive(Clone, Copy, Default)]
#[derive(limoniter_kept::Kept)]
pub(super) struct Doing {
    /// It has to begin again after any fault: its writes can't be left to a handler.
    pub whole: bool,
    /// It's a MOVEM to memory.
    pub several: bool,
    /// A write of its that nothing took, in `Cpu::fault`, for when it's finished.
    pub held: bool,
    /// The fault was in finding the address, not from the bus.
    pub translation: bool,
    /// It was in the second of the two pages an operand's in.
    pub second_page: bool,
    /// The sixteen bytes a MOVE16 was writing.
    pub line: Option<[u32; 4]>,
    /// How many of a MOVEM's writes have been made.
    pub written: u32,
    /// The 68060's: what its status word has to say of the fault besides, and that it wasn't in the operand's first piece.
    pub why: u32,
    pub later: bool,
    /// It goes along with the instruction before it.
    pub paired: bool,
}

/// An address found: where it is, with the quick look's bits.
pub(super) type Found = Result<(u32, u32), Lost>;

/// Why it wasn't.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Lost {
    /// There's no page, or it's not for whoever's asking.
    Page,
    /// Nothing answered when a table was read.
    Table,
}

/// About what an instruction costs with all it wants in the caches. Most are one clock, and a branch that's taken two.
pub(super) fn clocks(opcode: u16, kind: Kind) -> u32 {
    let (mode, _) = place(opcode);
    let address = match mode {
        6 | 9 => 2,
        10 => 4,
        _ => 0,
    };
    let itself = match kind {
        Kind::MulU | Kind::MulS => 14,
        Kind::MulLong => 20,
        Kind::DivU | Kind::DivS => 27,
        Kind::DivLong => 44,
        Kind::Bcc | Kind::Bsr | Kind::Jmp | Kind::Unlk | Kind::Swap | Kind::Exg | Kind::ShiftRegister(..) => 2,
        Kind::ShiftMemory(..) | Kind::DBcc | Kind::Jsr | Kind::Link(_) | Kind::Decimal { .. } | Kind::Nbcd | Kind::Pack | Kind::Unpk => 3,
        Kind::Rts | Kind::Rtd | Kind::Rtr | Kind::Tas | Kind::MoveC | Kind::MoveS(_) | Kind::Chk(_) | Kind::BitField(_) => 5,
        Kind::Nop | Kind::MoveToSr | Kind::LogicStatus { whole: true, .. } | Kind::Stop => 8,
        Kind::Rte | Kind::MoveP | Kind::Bounds(_) | Kind::Cas(_) => 12,
        Kind::Cas2(_) => 40,
        Kind::Reset => 520,
        _ => 1,
    };
    itself + address
}

fn width(size: u32) -> Width {
    match size {
        1 => Width::Byte,
        2 => Width::Word,
        _ => Width::Long,
    }
}

/// How a status word has an access: its size, and what it was for.
fn told_as(size: u32, function: u8) -> u32 {
    let size = match size {
        1 => 1 << 5,
        2 => 2 << 5,
        16 => 3 << 5 | 1 << 3,
        _ => 0,
    };
    // The function codes with no meaning of their own, that only MOVES has.
    let kind = if function & 3 == 0 || function & 3 == 3 { 2 << 3 } else { 0 };
    size | kind | u32::from(function)
}

impl Cpu {
    // ---- Finding an address ----

    #[inline(always)]
    fn find<B: Bus, const DATA: bool>(&mut self, bus: &mut B, address: u32, supervisor: bool, write: bool) -> Found {
        let pages = if DATA { &self.state.forty.data_pages } else { &self.state.forty.program_pages };
        let (tag, page) = pages.quick[(address >> 12 & 63) as usize];
        if tag == address & 0xFFFF_F000 | 1 | u32::from(supervisor) << 1 && (!write || page & MODIFIED != 0) {
            return Ok((page & 0xFFFF_F000 | address & 0xFFF, page));
        }
        self.find_page::<B, DATA>(bus, address, supervisor, write)
    }

    #[inline(never)]
    pub(super) fn find_page<B: Bus, const DATA: bool>(&mut self, bus: &mut B, address: u32, supervisor: bool, write: bool) -> Found {
        let s = &self.state.forty;
        let (found, may_write) = if let Some(tt) = s.transparent(DATA, address, supervisor) {
            if write && tt & PROTECTED != 0 {
                self.doing.why = sixty::WRITE_PROTECTED | sixty::BY_REGISTER;
                return Err(Lost::Page);
            }
            (address & 0xFFFF_F000 | tt & MODE, tt & PROTECTED == 0)
        } else if s.tc & ON != 0 {
            let page = match self.remembered::<DATA>(address, supervisor) {
                // The first write to a page has to be noted in its descriptor.
                Some(page) if !write || page & (MODIFIED | PROTECTED) != 0 || page & RESIDENT == 0 => page,
                _ => self.walk_tables::<B, DATA>(bus, address, supervisor, write)?,
            };
            if page & RESIDENT == 0 || page & SUPERVISOR != 0 && !supervisor || write && page & PROTECTED != 0 {
                if page & RESIDENT != 0 {
                    self.doing.why = if page & SUPERVISOR != 0 && !supervisor { sixty::SUPERVISOR_ONLY } else { sixty::WRITE_PROTECTED };
                }
                return Err(Lost::Page);
            }
            let bits = self.state.forty.page_bits();
            let at = page >> bits << bits | address & ((1 << bits) - 1) & 0xFFFF_F000;
            (at | page & MODE, page & (MODIFIED | PROTECTED) == MODIFIED)
        } else {
            // With no translation everything's as it is, and write-through; or on the 68060 as the control register's
            // lower bits have it, which the 68040's hasn't got.
            let protected = DATA && s.tc & DEFAULT_PROTECTED != 0;
            if write && protected {
                self.doing.why = sixty::WRITE_PROTECTED;
                return Err(Lost::Page);
            }
            let mode = if DATA { s.tc >> 3 } else { s.tc << 2 } & MODE;
            (address & 0xFFFF_F000 | mode, !protected)
        };
        let found = found | RESIDENT | if may_write { MODIFIED } else { 0 };
        let pages = if DATA { &mut self.state.forty.data_pages } else { &mut self.state.forty.program_pages };
        pages.quick[(address >> 12 & 63) as usize] = (address & 0xFFFF_F000 | 1 | u32::from(supervisor) << 1, found);
        Ok((found & 0xFFFF_F000 | address & 0xFFF, found))
    }

    fn tag_and_set(&self, address: u32, supervisor: bool) -> (u32, usize) {
        let bits = self.state.forty.page_bits();
        (address >> bits << bits | 1 | u32::from(supervisor) << 1, (address >> bits & 15) as usize * 4)
    }

    fn remembered<const DATA: bool>(&self, address: u32, supervisor: bool) -> Option<u32> {
        let (tag, set) = self.tag_and_set(address, supervisor);
        let pages = if DATA { &self.state.forty.data_pages } else { &self.state.forty.program_pages };
        (set..set + 4).find(|&at| pages.tags[at] == tag).map(|at| pages.pages[at])
    }

    /// Reads a page's descriptor from the tables, marks what's used on the way, and remembers it.
    fn walk_tables<B: Bus, const DATA: bool>(&mut self, bus: &mut B, address: u32, supervisor: bool, write: bool) -> Result<u32, Lost> {
        if B::SIXTY {
            self.wait(8);
        }
        let page = self.descriptor(bus, address, supervisor, write).inspect_err(|_| self.doing.why = sixty::TABLE_ERROR)?;
        if B::SIXTY && page & RESIDENT == 0 {
            // It doesn't remember what isn't there.
            return Ok(page);
        }
        let (tag, set) = self.tag_and_set(address, supervisor);
        let pages = if DATA { &mut self.state.forty.data_pages } else { &mut self.state.forty.program_pages };
        let here = (set..set + 4).find(|&at| pages.tags[at] == tag).or_else(|| (set..set + 4).find(|&at| pages.tags[at] == NONE));
        let at = here.unwrap_or_else(|| {
            pages.turn = pages.turn.wrapping_add(1);
            set + usize::from(pages.turn & 3)
        });
        if pages.tags[at] != NONE && pages.tags[at] != tag {
            // The one it takes the place of isn't to be found by the quick look either. (With 8K pages it's in two.)
            pages.forget_quick();
        }
        (pages.tags[at], pages.pages[at]) = (tag, page);
        Ok(page)
    }

    fn descriptor<B: Bus>(&mut self, bus: &mut B, address: u32, supervisor: bool, write: bool) -> Result<u32, Lost> {
        let s = &self.state.forty;
        let large = s.tc & PAGES_8K != 0;
        let root = if supervisor { s.srp } else { s.urp };
        let mut table = root & !0x1FF;
        let mut protected = 0;
        for shift in [25, 18] {
            let at = table | (address >> shift & 127) << 2;
            let next = self.table_read(bus, at)?;
            if next & 2 == 0 {
                self.doing.why = if shift == 25 { sixty::NO_POINTERS } else { sixty::NO_PAGES };
                return Ok(0);
            }
            if next & USED == 0 {
                self.table_write(bus, at, next | USED)?;
            }
            protected |= next & PROTECTED;
            table = next & !0x1FF;
            if shift == 18 {
                table = if large { next & !0x7F } else { next & !0xFF };
            }
        }
        let mut at = table | if large { address >> 13 & 31 } else { address >> 12 & 63 } << 2;
        let mut page = self.table_read(bus, at)?;
        if page & 3 == 2 {
            at = page & !3;
            page = self.table_read(bus, at)?;
            if page & 3 == 2 {
                self.doing.why = sixty::TWICE_INDIRECT;
                return Ok(0);
            }
        }
        if page & 1 == 0 {
            self.doing.why = sixty::NO_PAGE;
            return Ok(0);
        }
        let allowed = (page | protected) & PROTECTED == 0 && (supervisor || page & SUPERVISOR == 0);
        let marked = page | USED | if write && allowed { MODIFIED } else { 0 };
        if marked != page {
            self.table_write(bus, at, marked)?;
        }
        Ok(marked & !2 | protected)
    }

    /// The tables are read from memory, but for a line of them that the data cache has. The 68060 doesn't look there.
    fn table_read<B: Bus>(&mut self, bus: &mut B, place: u32) -> Result<u32, Lost> {
        if !B::SIXTY
            && self.state.cacr & DATA_ON != 0
            && let Some(line) = self.state.forty.data.find(place, sets::<B>())
        {
            return Ok(self.state.forty.data.data[line][(place >> 2 & 3) as usize]);
        }
        self.forty_free();
        let (long, clocks) = bus.read(place, Width::Long, SUPERVISOR_DATA, self.state.clock).map_err(|_| Lost::Table)?;
        self.wait(clocks);
        Ok(long)
    }

    fn table_write<B: Bus>(&mut self, bus: &mut B, place: u32, long: u32) -> Result<(), Lost> {
        if !B::SIXTY && let Some(line) = self.state.forty.data.find(place, sets::<B>()) {
            self.state.forty.data.data[line][(place >> 2 & 3) as usize] = long;
        }
        self.memory_write(bus, place, Width::Long, long, SUPERVISOR_DATA).map_err(|_| Lost::Table)
    }

    // ---- Memory ----

    /// Waits for the write that's on its way.
    #[inline(always)]
    pub(super) fn forty_free(&mut self) {
        self.state.clock = self.state.clock.max(self.state.forty.busy);
    }

    /// A write to memory. The processor doesn't wait for one to memory of its own, only for the one before it.
    fn memory_write<B: Bus>(&mut self, bus: &mut B, place: u32, width: Width, data: u32, function: u8) -> Result<(), BusError> {
        if B::SIXTY {
            return self.store_buffer(bus, place, width, data, function);
        }
        self.forty_free();
        let clocks = bus.write(place, width, data, function, self.state.clock)?;
        if bus.cacheable(place & !3) {
            self.state.forty.busy = self.state.clock + u64::from(clocks);
        } else {
            self.wait(clocks);
        }
        Ok(())
    }

    /// Tells memory what a line has that it hasn't been told. Nothing's done about a line nobody takes: the chip's own
    /// fault for that says little more than that it happened.
    fn push_line<B: Bus>(&mut self, bus: &mut B, line: usize) {
        let data = &mut self.state.forty.data;
        let dirty = std::mem::take(&mut data.dirty[line]);
        if dirty == 0 {
            return;
        }
        let (place, longs) = (data.tags[line] & !15, data.data[line]);
        // The 68060 has one bit for the whole of a line.
        if !B::SIXTY && dirty.count_ones() == 1 {
            let which = dirty.trailing_zeros();
            _ = self.memory_write(bus, place + which * 4, Width::Long, longs[which as usize & 3], SUPERVISOR_DATA);
            return;
        }
        self.forty_free();
        if let Ok(clocks) = bus.write_line(place, &longs, SUPERVISOR_DATA, self.state.clock) {
            self.state.forty.busy = self.state.clock + u64::from(clocks);
        }
    }

    /// Reads a line into the data cache, and answers which it's in; nothing if it can't be kept.
    fn take_line<B: Bus>(&mut self, bus: &mut B, place: u32, function: u8) -> Option<usize> {
        if !bus.cacheable(place & !3) || B::SIXTY && self.state.cacr & sixty::NO_NEW_DATA != 0 {
            return None;
        }
        self.forty_free();
        let (longs, clocks) = bus.read_line(place & !15, function, self.state.clock).ok()?;
        let whole = self.state.clock + u64::from(clocks);
        // The 68060 goes on when it has the first of the four.
        self.wait(if B::SIXTY { clocks.min(clocks / 2 + 2) } else { clocks });
        let line = self.state.forty.data.room(place, sets::<B>());
        self.push_line(bus, line);
        if B::SIXTY {
            self.state.forty.busy = self.state.forty.busy.max(whole);
        }
        let data = &mut self.state.forty.data;
        data.tags[line] = place & !15 | 1;
        data.data[line] = longs;
        Some(line)
    }

    /// An access that isn't to be cached to a line that is: it's pushed out and gone.
    fn drop_line<B: Bus>(&mut self, bus: &mut B, place: u32) {
        if let Some(line) = self.state.forty.data.find(place, sets::<B>()) {
            self.push_line(bus, line);
            self.state.forty.data.tags[line] = NONE;
        }
    }

    /// The long word of the program that an address is in.
    #[inline(always)]
    pub(super) fn forty_program<B: Bus>(&mut self, bus: &mut B, address: u32) -> Done<u32> {
        // An odd address, or no line at all, makes a key that the other never has.
        let key = (address & !14 | u32::from(self.state.sr >> 12 & 2)) ^ 5;
        if self.state.forty.line_key == key {
            return Ok(self.state.forty.line[(address >> 2 & 3) as usize]);
        }
        self.program_line(bus, address, key)
    }

    #[inline(never)]
    fn program_line<B: Bus>(&mut self, bus: &mut B, address: u32, key: u32) -> Done<u32> {
        let function = self.program();
        let mut fault = Fault { kind: FaultKind::Address, address, write: false, size: 2, function, data: 0 };
        if address & 1 != 0 {
            self.fault = fault;
            return Err(Abandoned);
        }
        fault.kind = FaultKind::Program;
        let held_key = address & !3 | 1 | u32::from(function & 4) >> 1;
        if self.state.held_key == held_key {
            return Ok(self.state.held);
        }
        let (place, page) = match self.find::<B, false>(bus, address, function & 4 != 0, false) {
            Ok(found) => found,
            Err(_) => {
                self.doing.translation = true;
                self.fault = fault;
                return Err(Abandoned);
            }
        };
        let which = (place >> 2 & 3) as usize;
        if self.state.cacr & INSTRUCTIONS_ON != 0 && page & NOT_CACHED == 0 {
            let line = match self.state.forty.instructions.find(place, sets::<B>()) {
                Some(line) => Some(line),
                None if bus.cacheable(place & !3) && !(B::SIXTY && self.state.cacr & sixty::NO_NEW_INSTRUCTIONS != 0) => {
                    self.forty_free();
                    bus.read_line(place & !15, function, self.state.clock).ok().map(|(longs, clocks)| {
                        self.wait(clocks);
                        let instructions = &mut self.state.forty.instructions;
                        let line = instructions.room(place, sets::<B>());
                        instructions.tags[line] = place & !15 | 1;
                        instructions.data[line] = longs;
                        line
                    })
                }
                None => None,
            };
            if let Some(line) = line {
                let s = &mut self.state.forty;
                s.line = s.instructions.data[line];
                s.line_key = key;
                return Ok(s.line[which]);
            }
        }
        self.forty_free();
        let Ok((long, clocks)) = bus.read(place & !3, Width::Long, function, self.state.clock) else {
            self.fault = fault;
            return Err(Abandoned);
        };
        self.wait(clocks);
        self.state.held_key = held_key;
        self.state.held = long;
        Ok(long)
    }

    #[inline(always)]
    pub(super) fn forty_read<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, function: u8) -> Done<u32> {
        if address & (SIZE - 1) == 0 {
            // A page that's not to be cached has both of the bits looked at here.
            if self.state.cacr & DATA_ON != 0
                && !self.locked
                && function & 3 != 0
                && function & 3 != 3
                && let Ok((place, page)) = self.find::<B, true>(bus, address, function & 4 != 0, false)
                && page & NOT_CACHED == 0
                && let Some(line) = self.state.forty.data.find(place, sets::<B>())
            {
                let long = self.state.forty.data.data[line][(place >> 2 & 3) as usize];
                return Ok(long >> ((4 - SIZE - (address & 3)) * 8) & alu::mask::<SIZE>());
            }
            return self.read_whole(bus, address, SIZE, function);
        }
        self.forty_read_pieces(bus, address, SIZE, function)
    }

    #[inline(never)]
    fn forty_read_pieces<B: Bus>(&mut self, bus: &mut B, address: u32, size: u32, function: u8) -> Done<u32> {
        if B::SIXTY {
            self.wait(1);
        }
        let (mut value, mut done) = (0u32, 0);
        while done < size {
            let at = address.wrapping_add(done);
            let piece = if at & 1 != 0 || size - done == 1 { 1 } else { 2 };
            match self.read_whole(bus, at, piece, function) {
                Ok(part) => value = value << (piece * 8) | part,
                Err(abandoned) => {
                    self.doing.second_page = (at ^ address) >> self.state.forty.page_bits() != 0;
                    self.doing.later = at != address;
                    self.fault = Fault { address, size, ..self.fault };
                    return Err(abandoned);
                }
            }
            done += piece;
        }
        Ok(value)
    }

    #[inline(never)]
    fn read_whole<B: Bus>(&mut self, bus: &mut B, address: u32, size: u32, function: u8) -> Done<u32> {
        let fault = Fault { kind: FaultKind::Data, address, write: false, size, function, data: 0 };
        let (place, page) = match self.data_place(bus, address, function, self.locked) {
            Ok(found) => found,
            Err(_) => {
                self.doing.translation = true;
                self.fault = fault;
                return Err(Abandoned);
            }
        };
        if self.state.cacr & DATA_ON != 0 {
            if page & NOT_CACHED != 0 || self.locked {
                self.drop_line(bus, place);
            } else if let Some(line) = self.state.forty.data.find(place, sets::<B>()).or_else(|| self.take_line(bus, place, function)) {
                let long = self.state.forty.data.data[line][(place >> 2 & 3) as usize];
                return Ok(long >> ((4 - size - (address & 3)) * 8) & if size == 4 { !0 } else { (1 << (size * 8)) - 1 });
            }
        }
        self.forty_free();
        match bus.read(place, width(size), function, self.state.clock) {
            Ok((value, clocks)) => {
                self.wait(clocks);
                Ok(value)
            }
            Err(BusError) => {
                self.fault = fault;
                Err(Abandoned)
            }
        }
    }

    /// Where data is. The function codes with no meaning of their own are for the bus alone.
    #[inline(always)]
    fn data_place<B: Bus>(&mut self, bus: &mut B, address: u32, function: u8, write: bool) -> Found {
        if function & 3 == 0 || function & 3 == 3 {
            return Ok((address, NOT_CACHED));
        }
        self.find::<B, true>(bus, address, function & 4 != 0, write)
    }

    #[inline(always)]
    pub(super) fn forty_write<B: Bus, const SIZE: u32>(&mut self, bus: &mut B, address: u32, value: u32, function: u8) -> Done {
        let value = value & alu::mask::<SIZE>();
        if address & (SIZE - 1) == 0 {
            // The commonest first: a copyback page's line that the cache has.
            if self.state.cacr & DATA_ON != 0
                && !self.locked
                && function & 3 == 1
                && let Ok((place, page)) = self.find::<B, true>(bus, address, function & 4 != 0, true)
                && page & MODE == COPYBACK
                && let Some(line) = self.state.forty.data.find(place, sets::<B>())
            {
                self.change_line(line, place, SIZE, value);
                return Ok(());
            }
            if self.write_whole(bus, address, SIZE, value, function).is_ok() {
                return Ok(());
            }
        } else if self.forty_write_pieces(bus, address, SIZE, value, function).is_ok() {
            return Ok(());
        }
        if B::SIXTY { Err(Abandoned) } else { self.unwritten() }
    }

    #[inline(always)]
    fn change_line(&mut self, line: usize, place: u32, size: u32, value: u32) {
        let data = &mut self.state.forty.data;
        let (which, up) = ((place >> 2 & 3) as usize, (4 - size - (place & 3)) * 8);
        let mask = if size == 4 { !0 } else { (1u32 << (size * 8)) - 1 } << up;
        let long = &mut data.data[line][which];
        *long = *long & !mask | value << up;
        data.dirty[line] |= 1 << which;
    }

    #[inline(never)]
    fn forty_write_pieces<B: Bus>(&mut self, bus: &mut B, address: u32, size: u32, value: u32, function: u8) -> Done {
        if B::SIXTY {
            self.wait(2);
        }
        let mut left = size;
        while left > 0 {
            let at = address.wrapping_add(size - left);
            let piece = if at & 1 != 0 || left == 1 { 1 } else { 2 };
            let part = value >> ((left - piece) * 8) & ((1 << (piece * 8)) - 1);
            if let Err(abandoned) = self.write_whole(bus, at, piece, part, function) {
                // The whole operand is what's left to the handler.
                self.doing.second_page = (at ^ address) >> self.state.forty.page_bits() != 0;
                self.doing.later = at != address;
                self.fault = Fault { address, size, data: value, ..self.fault };
                return Err(abandoned);
            }
            left -= piece;
        }
        Ok(())
    }

    #[inline(never)]
    fn write_whole<B: Bus>(&mut self, bus: &mut B, address: u32, size: u32, value: u32, function: u8) -> Done {
        if self.doing.held {
            // One's waiting for the handler already, and another could be too much for it.
            return self.write_after(bus, address, size, value, function);
        }
        self.doing.written += 1;
        let fault = Fault { kind: FaultKind::Data, address, write: true, size, function, data: value };
        let (place, page) = match self.data_place(bus, address, function, true) {
            Ok(found) => found,
            Err(_) => {
                self.doing.translation = true;
                self.fault = fault;
                return Err(Abandoned);
            }
        };
        if bus.moves_memory(place) {
            self.push_everything(bus);
            self.state.forty.data.tags = [NONE; LINES];
        }
        if self.state.cacr & DATA_ON != 0 {
            if page & NOT_CACHED != 0 || self.locked {
                self.drop_line(bus, place);
            } else if page & MODE == COPYBACK {
                if let Some(line) = self.state.forty.data.find(place, sets::<B>()).or_else(|| self.take_line(bus, place, function)) {
                    self.change_line(line, place, size, value);
                    return Ok(());
                }
            } else if let Some(line) = self.state.forty.data.find(place, sets::<B>()) {
                let dirty = self.state.forty.data.dirty[line];
                self.change_line(line, place, size, value);
                self.state.forty.data.dirty[line] = dirty;
            }
        }
        self.memory_write(bus, place, width(size), value, function).map_err(|BusError| {
            self.fault = fault;
            Abandoned
        })
    }

    /// A write after one that couldn't be made. If this one can't be either, the instruction begins again.
    #[cold]
    fn write_after<B: Bus>(&mut self, bus: &mut B, address: u32, size: u32, value: u32, function: u8) -> Done {
        let (was, fault) = (self.doing, self.fault);
        self.doing.held = false;
        let done = self.write_whole(bus, address, size, value, function);
        if done.is_ok() {
            (self.doing, self.fault) = (was, fault);
        } else {
            self.doing.whole = true;
        }
        done
    }

    /// A write that couldn't be made: left for a handler when the instruction's finished, if it's one that can be.
    #[cold]
    fn unwritten(&mut self) -> Done {
        if self.doing.several && self.state.forty.told.0 == self.start && self.state.forty.told.1 >= self.doing.written {
            self.doing.translation = false;
            return Ok(());
        }
        if self.doing.whole || self.locked {
            return Err(Abandoned);
        }
        self.doing.held = true;
        Ok(())
    }

    // ---- Faults ----

    /// A fault's exception. If it was a write that the rest of its instruction didn't wait for, nothing's undone, and
    /// the frame has the write for the handler to make.
    #[cold]
    pub(super) fn forty_faulted<B: Bus>(&mut self, bus: &mut B) -> Done {
        let (fault, doing) = (self.fault, self.doing);
        let held = doing.held && fault.kind == FaultKind::Data;
        let locked = std::mem::take(&mut self.locked);
        let traced = self.state.trace_due;
        if !held {
            self.undo();
            self.state.trace_due = false;
        }
        self.doing = Doing { whole: true, ..Doing::default() };
        let sr = self.state.sr;
        self.state.set_sr((sr | S) & !(T0 | T1));
        self.wait(exception_clocks::<B>());
        if B::SIXTY {
            self.unlock();
        }
        if fault.kind == FaultKind::Address {
            // The frame has the instruction that went to an odd address, and the even one below it.
            let sp = self.push_frame(bus, sr, self.from, 3, Frame::WithAddress(fault.address & !1))?;
            self.vector(bus, 3, sp)?;
            return if self.state.pc & 1 != 0 { Err(Abandoned) } else { Ok(()) };
        }
        if B::SIXTY {
            return self.fault_frame(bus, fault, doing, sr, locked);
        }
        let pc = self.state.pc;
        // Data's data even where the address was made from the program counter.
        let function = if fault.kind == FaultKind::Data && fault.function & 3 == 2 { fault.function & 4 | 1 } else { fault.function };
        let access = told_as(fault.size, function);
        let bit = |so: bool, bit: u32| if so { bit } else { 0 };
        let status = access
            | bit(held && traced, TRACE_WAITING)
            | bit(doing.several, IN_MOVEM)
            | bit(doing.second_page, SECOND_PAGE)
            | bit(doing.translation, TRANSLATION)
            | bit(locked, LOCKED)
            | bit(!fault.write, READ);
        let mut frame = [0u32; 15];
        frame[0] = u32::from(sr) << 16 | pc >> 16;
        frame[1] = pc << 16 | 0x7008;
        frame[2] = if held && traced { self.state.traced } else { fault.address };
        frame[3] = status << 16;
        frame[5] = fault.address;
        if held && doing.translation {
            // The second writeback: its data's right-justified.
            frame[4] = (access | VALID_WRITEBACK) << 16;
            (frame[8], frame[9]) = (fault.address, fault.data);
        } else if held {
            // The first, which had got as far as the bus: its data's where the bus has it.
            frame[4] = access | VALID_WRITEBACK;
            let left = fault.data << (32 - fault.size.min(4) * 8);
            (frame[10], frame[11]) = (fault.address, left.rotate_right((fault.address & 3) * 8));
        }
        if doing.several {
            // A place that isn't in use, for RTE to find how far it had got.
            frame[7] = doing.written;
        }
        if let Some(line) = doing.line {
            frame[11..].copy_from_slice(&line);
        }
        self.state.trace_due = false;
        let sp = self.state.r[15].wrapping_sub(60);
        for (n, long) in frame.iter().enumerate().rev() {
            self.write::<B, 4>(bus, sp.wrapping_add(n as u32 * 4), *long, SUPERVISOR_DATA)?;
        }
        self.vector(bus, 2, sp)?;
        if self.state.pc & 1 != 0 { Err(Abandoned) } else { Ok(()) }
    }

    /// What RTE does about a fault's frame, besides going back.
    pub(super) fn forty_return<B: Bus>(&mut self, bus: &mut B, sp: u32, pc: u32, status: u32) -> Done {
        if status & IN_MOVEM != 0 {
            self.state.forty.told = (pc, self.read::<B, 4>(bus, sp.wrapping_add(28), SUPERVISOR_DATA)?);
        }
        if status & TRACE_WAITING != 0 {
            self.state.traced = self.read::<B, 4>(bus, sp.wrapping_add(8), SUPERVISOR_DATA)?;
            self.state.trace_due = true;
        }
        Ok(())
    }

    /// Tells memory all that the data cache has that it hasn't been told, the cache keeping it: for whoever looks at
    /// memory from outside.
    pub fn push_everything<B: Bus>(&mut self, bus: &mut B) {
        if matches!(self.state.model, Model::M68040 | Model::M68060) {
            for line in 0..LINES {
                self.push_line(bus, line);
            }
        }
    }

    // ---- Its own instructions ----

    /// MOVEC, for the registers the 68030 hasn't got and the one that this hasn't. Nothing if it's any other; or
    /// whether there's such a register.
    pub(super) fn forty_control(&mut self, word: u16) -> Option<bool> {
        let s = &mut self.state;
        let kept = match word & 0xFFF {
            0x003 => (&mut s.forty.tc, ON | PAGES_8K),
            which @ 0x004..=0x007 => (&mut s.forty.tt[usize::from(which) & 3], 0xFFFF_E364),
            0x805 => (&mut s.forty.mmusr, !0),
            0x806 => (&mut s.forty.urp, !0x1FF),
            0x807 => (&mut s.forty.srp, !0x1FF),
            0x802 => return Some(false),
            _ => return None,
        };
        let general = &mut s.r[usize::from(word >> 12)];
        if self.opcode & 1 == 0 {
            *general = *kept.0;
        } else {
            *kept.0 = *general & kept.1;
            s.forty.forget();
        }
        Some(true)
    }

    /// The first words that are line F's on the others: the caches', the MMU's and MOVE16.
    #[inline(never)]
    pub(super) fn forty_line_f<B: Bus>(&mut self, bus: &mut B) -> Done {
        let register = usize::from(self.opcode & 7);
        match self.opcode >> 8 & 15 {
            4 if self.opcode >> 3 & 3 != 0 => {
                if !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                self.cache_lines(bus, self.a(register));
                Ok(())
            }
            5 => {
                let what = self.opcode >> 3 & 31;
                if B::SIXTY && what > 3 {
                    return self.physical_address(bus);
                }
                if what > 3 && what != 9 && what != 13 {
                    return self.refuse(bus, 11);
                }
                if !self.supervisor() {
                    return self.refuse(bus, 8);
                }
                if what > 3 { self.probe(bus, self.a(register), what == 9) } else { self.forget_pages(self.a(register), what) };
                Ok(())
            }
            6 if self.opcode & 0xE0 == 0 || self.opcode & 0xF8 == 0x20 => self.move_sixteen(bus),
            8 if B::SIXTY => self.low_power_stop(bus),
            _ => self.refuse(bus, 11),
        }
    }

    /// CINV and CPUSH, of a line, a page or everything, in either cache or both.
    fn cache_lines<B: Bus>(&mut self, bus: &mut B, place: u32) {
        let (scope, push) = (self.opcode >> 3 & 3, self.opcode & 0x20 != 0);
        let bits = [32, 4, self.state.forty.page_bits(), 32][usize::from(scope)];
        let chosen = |tag: u32| tag != NONE && (bits == 32 || (tag ^ place) >> bits == 0);
        self.wait(if scope == 1 { 4 } else { 128 });
        if self.opcode & 0x40 != 0 {
            // The 68060 can be asked to keep what it pushes.
            let keep = B::SIXTY && push && self.state.cacr & sixty::KEEP_PUSHED != 0;
            for line in 0..LINES {
                if chosen(self.state.forty.data.tags[line]) {
                    if push {
                        self.push_line(bus, line);
                    }
                    self.state.forty.data.dirty[line] = 0;
                    if !keep {
                        self.state.forty.data.tags[line] = NONE;
                    }
                }
            }
            self.forty_free();
        }
        if self.opcode & 0x80 != 0 {
            for tag in &mut self.state.forty.instructions.tags {
                if chosen(*tag) {
                    *tag = NONE;
                }
            }
            self.state.forty.forget_line();
            self.state.held_key = 0;
            if B::SIXTY {
                self.state.sixty.forget_branches();
            }
        }
    }

    /// PFLUSH: the page at an address, or all of them; and the global ones too, or not.
    fn forget_pages(&mut self, address: u32, what: u16) {
        let (all, global) = (what & 2 != 0, what & 1 != 0);
        let tag = self.tag_and_set(address, self.state.dfc & 4 != 0).0;
        let s = &mut self.state.forty;
        for pages in [&mut s.program_pages, &mut s.data_pages] {
            for (held, page) in pages.tags.iter_mut().zip(pages.pages) {
                if (all || *held == tag) && (global || page & GLOBAL == 0) {
                    *held = NONE;
                }
            }
        }
        s.forget();
        self.wait(8);
    }

    /// PTESTR and PTESTW: what a read or a write there would find, into MMUSR. The page is remembered afresh.
    fn probe<B: Bus>(&mut self, bus: &mut B, address: u32, write: bool) {
        let supervisor = self.state.dfc & 4 != 0;
        let data = self.state.dfc & 3 != 2;
        self.wait(10);
        let told = if self.state.forty.transparent(data, address, supervisor).is_some() {
            Ok(TRANSPARENT | RESIDENT)
        } else {
            let walked = if data { self.walk_tables::<B, true>(bus, address, supervisor, write) } else { self.walk_tables::<B, false>(bus, address, supervisor, write) };
            let bits = self.state.forty.page_bits();
            walked.map(|page| if page & RESIDENT == 0 { 0 } else { page >> bits << bits | page & TOLD })
        };
        self.state.forty.mmusr = told.unwrap_or(BUS_ERROR);
        self.state.forty.forget();
    }

    /// MOVE16: a line to a line. What it reads isn't kept, and a line that it writes over is gone from the cache.
    fn move_sixteen<B: Bus>(&mut self, bus: &mut B) -> Done {
        let first = usize::from(self.opcode & 7);
        let a = self.a(first);
        self.doing.whole = true;
        let (from, to, steps) = if self.opcode & 0x20 != 0 {
            let word = self.fetch(bus)?;
            if word & 0x8FFF != 0x8000 {
                return self.refuse(bus, 11);
            }
            let second = data_register(word, 12);
            (a, self.a(second), [Some(first), Some(second)])
        } else {
            let long = self.fetch_long(bus)?;
            // The register steps on in the first two of the four.
            let steps = (self.opcode & 0x10 == 0).then_some(first);
            if self.opcode & 8 == 0 { (a, long, [steps, None]) } else { (long, a, [steps, None]) }
        };
        let function = self.data();
        let sixteen = |address: u32, write: bool| Fault { kind: FaultKind::Data, address: address & !15, write, size: 16, function, data: 0 };
        let (place, page) = self.data_place(bus, from & !15, function, false).map_err(|_| {
            self.doing.translation = true;
            self.fault = sixteen(from, false);
            Abandoned
        })?;
        let there = if self.state.cacr & DATA_ON != 0 { self.state.forty.data.find(place, sets::<B>()) } else { None };
        let line = match there {
            Some(line) => self.state.forty.data.data[line],
            None => {
                self.forty_free();
                let (longs, clocks) = bus.read_line(place, function, self.state.clock).map_err(|BusError| {
                    self.fault = sixteen(from, false);
                    Abandoned
                })?;
                self.wait(clocks);
                longs
            }
        };
        if page & NOT_CACHED != 0 && there.is_some() {
            self.drop_line(bus, place);
        }
        self.doing.line = Some(line);
        let (place, _) = self.data_place(bus, to & !15, function, true).map_err(|_| {
            self.doing.translation = true;
            self.fault = sixteen(to, true);
            Abandoned
        })?;
        self.forty_free();
        let clocks = bus.write_line(place, &line, function, self.state.clock).map_err(|BusError| {
            self.fault = sixteen(to, true);
            Abandoned
        })?;
        self.wait(clocks);
        if B::WATCHED {
            for (n, long) in (0..4).zip(line) {
                bus.touched(false, (from & !15) + n * 4, 4, long);
                bus.touched(true, (to & !15) + n * 4, 4, long);
            }
        }
        if let Some(line) = self.state.forty.data.find(place, sets::<B>()) {
            self.state.forty.data.tags[line] = NONE;
            self.state.forty.data.dirty[line] = 0;
        }
        // One register for both steps on once.
        for (n, register) in steps.into_iter().enumerate() {
            if let Some(register) = register
                && (n == 0 || steps[0] != Some(register))
            {
                self.set_a(register, self.a(register).wrapping_add(16));
            }
        }
        Ok(())
    }
}

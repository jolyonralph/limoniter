//! The 68030's memory management unit: the two transparent translation registers, the address translation cache
//! (ATC) of 22 pages, the search of the tables in memory that fills it, and the MMU's own instructions.
//!
//! Both of the processor's caches are looked up by logical address, so what they hold isn't translated again. A
//! write always goes to the bus, so it always is. Each entry of the ATC remembers a fault as well as an address, as
//! the chip's do: the search that fails puts in an entry that faults, and the access that wanted it finds it there.
//!
//! What the manual leaves open is settled here so: a table search costs what its bus cycles do and no more; an
//! early termination's limit is checked after its U bit is set; and an indirect descriptor counts as a level in
//! the MMUSR.
//!
//! Section 9 of Motorola's MC68030 User's Manual.

use super::execute::place;
use super::*;

/// The translation control register's bits.
pub const ENABLE: u32 = 1 << 31;
const SUPERVISOR_ROOT: u32 = 1 << 25;
const FUNCTION_LOOKUP: u32 = 1 << 24;
const TC_BITS: u32 = 0x83FF_FFFF;

/// A transparent translation register's.
const TT_ENABLE: u32 = 1 << 15;
const TT_INHIBIT: u32 = 1 << 10;
const TT_READ: u32 = 1 << 9;
const TT_EITHER: u32 = 1 << 8;
const TT_BITS: u32 = 0xFFFF_8777;

/// The MMU status register's.
const BUS_ERROR: u16 = 1 << 15;
const LIMIT: u16 = 1 << 14;
const SUPERVISOR_ONLY: u16 = 1 << 13;
const WRITE_PROTECTED: u16 = 1 << 11;
const INVALID: u16 = 1 << 10;
const MODIFIED: u16 = 1 << 9;
const TRANSPARENT: u16 = 1 << 6;

/// A descriptor's types.
const PAGE: u32 = 1;
const LONG_TABLE: u32 = 3;
/// And its bits, in its first long word.
const PROTECTS: u32 = 1 << 2;
const USED: u32 = 1 << 3;
const CHANGED: u32 = 1 << 4;
const INHIBITS: u32 = 1 << 6;
const FOR_SUPERVISOR: u32 = 1 << 8;

/// The MMU's registers. A processor without an MMU only holds what's put in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Mmu {
    pub tc: u32,
    pub srp: u64,
    pub crp: u64,
    pub tt: [u32; 2],
    pub mmusr: u16,
}

/// A page in the ATC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Entry {
    /// The page's logical address, with the function code and `VALID` in its low bits; 0 for none.
    key: u32,
    physical: u32,
    /// Every access faults, or every write.
    fails: bool,
    protected: bool,
    /// It's been written to, so its descriptor says so already.
    modified: bool,
    inhibited: bool,
}

const ENTRIES: usize = 22;

/// The address translation cache.
#[derive(Clone, Debug, PartialEq)]
#[derive(limoniter_kept::Kept)]
pub struct Atc {
    entries: [Entry; ENTRIES],
    /// Those used since they last all had been, a bit for each.
    used: u32,
    /// Where each of 64 pages was last found, so that it's looked for there first. It changes nothing but the speed.
    recent: [u8; 64],
}

impl Default for Atc {
    fn default() -> Atc {
        Atc { entries: [Entry::default(); ENTRIES], used: 0, recent: [0; 64] }
    }
}

impl Atc {
    #[inline(always)]
    fn find(&mut self, key: u32, page: u32) -> Option<Entry> {
        let hint = &mut self.recent[((page ^ key << 3) & 63) as usize];
        let mut at = usize::from(*hint) % ENTRIES;
        if self.entries[at].key != key {
            at = self.entries.iter().position(|entry| entry.key == key)?;
            *hint = at as u8;
        }
        self.touch(at);
        Some(self.entries[at])
    }

    #[inline(always)]
    fn touch(&mut self, at: usize) {
        self.used |= 1 << at;
        if self.used == (1 << ENTRIES) - 1 {
            self.used = 1 << at;
        }
    }

    /// Puts a page in: over its own old entry, or an empty one, or one that hasn't been used lately.
    fn fill(&mut self, entry: Entry) {
        let find = |key| self.entries.iter().position(|e| e.key == key);
        let at = find(entry.key).or_else(|| find(0)).unwrap_or(self.used.trailing_ones() as usize % ENTRIES);
        self.entries[at] = entry;
        self.touch(at);
    }

    fn clear(&mut self) {
        self.entries = [Entry::default(); ENTRIES];
        self.used = 0;
    }

    /// Empties those of the function codes that `code` and `mask` match, at one page or at all.
    fn flush(&mut self, code: u8, mask: u8, page: Option<u32>, page_mask: u32) {
        for entry in &mut self.entries {
            if (entry.key as u8 ^ code) & mask & 7 == 0 && page.is_none_or(|page| (entry.key ^ page) & page_mask == 0) {
                *entry = Entry::default();
            }
        }
    }

    /// How many pages it holds.
    pub fn len(&self) -> usize {
        self.entries.iter().filter(|entry| entry.key != 0).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What a search of the tables found.
struct Found {
    /// As the MMU status register has it.
    status: u16,
    /// The page's address, when the status has no fault in it.
    physical: u32,
    inhibited: bool,
    /// Where the last descriptor read was.
    descriptor: u32,
}

/// Why a search is made.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Access { write: bool },
    /// PTEST, which goes no further than so many tables and changes none of them.
    Test { levels: u16 },
}

impl Mmu {
    /// The bits of an address that say which page it's in.
    #[inline(always)]
    fn page_mask(&self) -> u32 {
        !0 << (self.tc >> 20 & 15).max(8)
    }

    /// Whether any address might be translated.
    pub(super) fn translates(&self) -> bool {
        self.tc & ENABLE != 0 || (self.tt[0] | self.tt[1]) & TT_ENABLE != 0
    }

    /// What the transparent translation registers make of an access: nothing, or whether it's not to be cached.
    /// `write` is nothing for half of a read-modify-write.
    #[inline(always)]
    fn transparent(&self, address: u32, function: u8, write: Option<bool>) -> Option<bool> {
        let mut found = None;
        for tt in self.tt {
            if tt & TT_ENABLE == 0 {
                continue;
            }
            let addresses = (address ^ tt) >> 24 & !(tt >> 16) & 0xFF;
            let functions = (u32::from(function) ^ tt >> 4) & !tt & 7;
            let direction = tt & TT_EITHER != 0 || write.is_some_and(|write| write == (tt & TT_READ == 0));
            if addresses | functions == 0 && direction {
                found = Some(found.unwrap_or(false) | (tt & TT_INHIBIT != 0));
            }
        }
        found
    }
}

/// The fields of a logical address that a search goes through, as the translation control register lays them out.
struct Fields {
    address: u32,
    /// The widths of those still to come, ending at the first that's 0.
    widths: [u32; 5],
    at: usize,
    /// The bits below all those used so far.
    left: u32,
}

impl Fields {
    fn new(tc: u32, address: u32) -> Fields {
        let widths = [tc >> 12 & 15, tc >> 8 & 15, tc >> 4 & 15, tc & 15, 0];
        Fields { address, widths, at: 0, left: 32 - (tc >> 16 & 15) }
    }

    fn done(&self) -> bool {
        self.widths[self.at] == 0
    }

    /// The next field as an index, if there is one.
    fn next(&mut self) -> Option<u32> {
        if self.done() {
            return None;
        }
        let covered = self.covered();
        self.left = self.left.saturating_sub(self.widths[self.at]);
        self.at += 1;
        Some((u64::from(covered & self.address) >> self.left) as u32)
    }

    /// A mask of the bits below those used.
    fn covered(&self) -> u32 {
        ((1u64 << self.left) - 1) as u32
    }
}

/// Whether an index is outside a descriptor's or a root pointer's limit.
fn beyond(first: u32, index: u32) -> bool {
    let limit = first >> 16 & 0x7FFF;
    if first >> 31 != 0 { index < limit } else { index > limit }
}

impl Cpu {
    /// Takes note of what the MMU's registers say now. For after they're changed from outside, too.
    pub fn mmu_changed(&mut self) {
        self.state.translating = self.state.model == Model::M68030 && self.state.mmu.translates();
        self.state.held_key = 0;
    }

    /// The physical address of an access, and whether the caches mustn't keep it. Only called while translating.
    #[inline(always)]
    pub(super) fn translate<B: Bus>(&mut self, bus: &mut B, address: u32, function: u8, write: bool) -> Result<(u32, bool), BusError> {
        if function == CPU_SPACE {
            return Ok((address, true));
        }
        let s = &mut self.state;
        if let Some(inhibited) = s.mmu.transparent(address, function, (!self.locked).then_some(write)) {
            return Ok((address, inhibited));
        }
        if s.mmu.tc & ENABLE == 0 {
            return Ok((address, false));
        }
        // Either half of a read-modify-write counts as a write.
        let write = write || self.locked;
        let mask = s.mmu.page_mask();
        let key = address & mask | VALID | u32::from(function & 7);
        let entry = match s.atc.find(key, address >> (s.mmu.tc >> 20 & 15)) {
            Some(entry) if entry.fails || entry.modified || entry.protected || !write => entry,
            _ => self.load(bus, address, function, write),
        };
        if entry.fails || write && entry.protected {
            return Err(BusError);
        }
        Ok((entry.physical | address & !mask, entry.inhibited))
    }

    /// Where in memory a logical address of the supervisor's data is, if it's anywhere, for a debugger: nothing's changed by asking.
    /// `long` reads a long word at a physical address.
    pub fn look_up(&self, address: u32, long: impl Fn(u32) -> u32) -> Option<u32> {
        struct Tables<F>(F);
        impl<F: Fn(u32) -> u32> Bus for Tables<F> {
            fn read(&mut self, address: u32, _: Width, _: u8, _: u64) -> Result<(u32, u32), BusError> {
                Ok((self.0(address), 0))
            }
            fn write(&mut self, _: u32, _: Width, _: u32, _: u8, _: u64) -> Result<u32, BusError> {
                Ok(0)
            }
            fn cacheable(&self, _: u32) -> bool {
                false
            }
            fn interrupt_level(&mut self, _: u64) -> u8 {
                0
            }
            fn acknowledge(&mut self, _: u8, _: u64) -> u32 {
                0
            }
            fn reset_devices(&mut self, _: u64) {}
        }
        let mmu = &self.state.mmu;
        if !self.state.translating || mmu.transparent(address, SUPERVISOR_DATA, Some(false)).is_some() || mmu.tc & ENABLE == 0 {
            return Some(address);
        }
        let mut copy = Cpu::new(State { mmu: *mmu, ..State::default() });
        let found = copy.search(&mut Tables(long), address, SUPERVISOR_DATA, Purpose::Test { levels: 7 });
        (found.status & (BUS_ERROR | LIMIT | INVALID) == 0).then_some(found.physical | address & !mmu.page_mask())
    }

    /// Searches the tables for a page and puts what's found in the ATC.
    #[inline(never)]
    fn load<B: Bus>(&mut self, bus: &mut B, address: u32, function: u8, write: bool) -> Entry {
        let found = self.search(bus, address, function, Purpose::Access { write });
        let entry = Entry {
            key: address & self.state.mmu.page_mask() | VALID | u32::from(function & 7),
            physical: found.physical,
            fails: found.status & (BUS_ERROR | LIMIT | SUPERVISOR_ONLY | INVALID) != 0,
            protected: found.status & WRITE_PROTECTED != 0,
            modified: found.status & MODIFIED != 0,
            inhibited: found.inhibited,
        };
        self.state.atc.fill(entry);
        entry
    }

    /// One long word of the tables, by its physical address.
    fn table_long<B: Bus>(&mut self, bus: &mut B, at: u32) -> Result<u32, BusError> {
        let (long, clocks) = bus.read(at, Width::Long, SUPERVISOR_DATA, self.state.clock)?;
        self.idle::<B>(clocks);
        Ok(long)
    }

    fn search<B: Bus>(&mut self, bus: &mut B, address: u32, function: u8, purpose: Purpose) -> Found {
        let mut found = Found { status: 0, physical: 0, inhibited: false, descriptor: 0 };
        let mut levels = 0;
        if self.walk(bus, address, function, purpose, &mut found, &mut levels).is_err() {
            found.status |= BUS_ERROR | INVALID;
        }
        if found.status & LIMIT != 0 {
            found.status |= INVALID;
        }
        found.status |= levels;
        found
    }

    fn walk<B: Bus>(
        &mut self, bus: &mut B, address: u32, function: u8, purpose: Purpose, found: &mut Found, levels: &mut u16,
    ) -> Result<(), BusError> {
        let Mmu { tc, srp, crp, .. } = self.state.mmu;
        let page_mask = self.state.mmu.page_mask();
        let supervisor = function & 4 != 0;
        let root = if supervisor && tc & SUPERVISOR_ROOT != 0 { srp } else { crp };
        // The descriptor in hand: its first long word, and where it points to.
        let (mut first, mut target) = ((root >> 32) as u32, root as u32);
        // Whether it has a limit; a short one hasn't.
        let mut limited = true;
        let mut fields = Fields::new(tc, address);

        if first & 3 == PAGE {
            if fields.next().is_some_and(|index| beyond(first, index)) {
                found.status |= LIMIT;
            }
            found.physical = (target & page_mask).wrapping_add(address & page_mask);
            return self.end(bus, first, None, purpose, found);
        }
        let mut by_function = tc & FUNCTION_LOOKUP != 0;
        loop {
            let long = first & 3 == LONG_TABLE;
            let size = if long { 8 } else { 4 };
            // Past the last field, what points on is an indirect descriptor: it's the page's own that it points to.
            let (at, indirect) = if by_function {
                by_function = false;
                ((target & !15).wrapping_add(u32::from(function & 7) * size), false)
            } else if let Some(index) = fields.next() {
                if limited && beyond(first, index) {
                    found.status |= LIMIT;
                    return Ok(());
                }
                ((target & !15).wrapping_add(index.wrapping_mul(size)), false)
            } else {
                (target & !3, true)
            };
            if let Purpose::Test { levels: most } = purpose
                && *levels >= most
            {
                return Ok(());
            }
            *levels = (*levels + 1).min(7);
            found.descriptor = at;
            first = self.table_long(bus, at)?;
            let kind = first & 3;
            if kind == 0 || indirect && kind != PAGE {
                found.status |= INVALID;
                return Ok(());
            }
            target = if long { self.table_long(bus, at.wrapping_add(4))? } else { first };
            limited = long;
            // An indirect descriptor has none of the bits that say what may be done.
            if kind != PAGE && fields.done() {
                continue;
            }
            if long && first & FOR_SUPERVISOR != 0 && !supervisor {
                found.status |= SUPERVISOR_ONLY;
            }
            if first & PROTECTS != 0 {
                found.status |= WRITE_PROTECTED;
            }
            if kind == PAGE {
                // An early termination covers what's left of the address, as far as its limit.
                let covered = fields.covered();
                if long && !indirect && fields.next().is_some_and(|index| beyond(first, index)) {
                    found.status |= LIMIT;
                }
                let offset = if indirect { 0 } else { address & covered };
                found.physical = (target & page_mask).wrapping_add(offset & page_mask);
                return self.end(bus, first, Some(at), purpose, found);
            }
            self.mark(bus, at, first, USED, purpose, found)?;
        }
    }

    /// A page's descriptor, which ends a search. A root pointer that is one has no U or M bit to set.
    fn end<B: Bus>(&mut self, bus: &mut B, first: u32, at: Option<u32>, purpose: Purpose, found: &mut Found) -> Result<(), BusError> {
        let writes = purpose == Purpose::Access { write: true } && found.status & (LIMIT | WRITE_PROTECTED | SUPERVISOR_ONLY) == 0;
        let Some(at) = at else {
            if writes {
                found.status |= MODIFIED;
            }
            return Ok(());
        };
        found.inhibited = first & INHIBITS != 0;
        if first & CHANGED != 0 || writes {
            found.status |= MODIFIED;
        }
        self.mark(bus, at, first, if writes { USED | CHANGED } else { USED }, purpose, found)
    }

    /// Sets a descriptor's U bit, and M, if they aren't set. A user's access to what's the supervisor's sets nothing.
    fn mark<B: Bus>(&mut self, bus: &mut B, at: u32, first: u32, bits: u32, purpose: Purpose, found: &Found) -> Result<(), BusError> {
        if first & bits != bits && matches!(purpose, Purpose::Access { .. }) && found.status & SUPERVISOR_ONLY == 0 {
            let clocks = bus.write(at, Width::Long, first | bits, SUPERVISOR_DATA, self.state.clock)?;
            self.idle::<B>(clocks);
        }
        Ok(())
    }

    // ---- The instructions ----

    /// The function code that an MMU instruction gives in five bits: one of the two registers, a data register or
    /// the code itself.
    fn given_function(&self, word: u16) -> Option<u8> {
        match (word >> 3 & 3, word & 7) {
            (0, 0) => Some(self.state.sfc as u8 & 7),
            (0, 1) => Some(self.state.dfc as u8 & 7),
            (1, n) => Some(self.state.r[usize::from(n)] as u8 & 7),
            (2, code) => Some(code as u8),
            _ => None,
        }
    }

    /// PMOVE, PFLUSH, PLOAD and PTEST. A form the 68030 hasn't got is a line F exception, or in user mode a privilege
    /// violation, as they all are.
    pub(super) fn managed<B: Bus>(&mut self, bus: &mut B) -> Done {
        if !self.supervisor() {
            return self.refuse(bus, 8);
        }
        let word = self.fetch(bus)?;
        let (mode, _) = place(self.opcode);
        let has_address = matches!(mode, 2 | 5..=8);
        match (word >> 13, word >> 10 & 7) {
            (1, 1) if word & 0x3FF == 0 => {
                self.state.atc.clear();
                self.state.held_key = 0;
                self.idle::<B>(12);
                Ok(())
            }
            (1, kind @ (4 | 6)) if word & 0x300 == 0 && (kind == 4 || has_address) => {
                let Some(code) = self.given_function(word) else {
                    return self.refuse(bus, 11);
                };
                let page = if kind == 6 { Some(self.calculated::<B, 4>(bus)?) } else { None };
                self.idle::<B>(12);
                let s = &mut self.state;
                s.atc.flush(code, (word >> 5 & 7) as u8, page, s.mmu.page_mask());
                s.held_key = 0;
                Ok(())
            }
            (1, 0) if word & 0x1E0 == 0 && has_address => {
                let Some(code) = self.given_function(word) else {
                    return self.refuse(bus, 11);
                };
                let address = self.calculated::<B, 4>(bus)?;
                self.idle::<B>(8);
                let mask = self.state.mmu.page_mask();
                self.state.atc.flush(code, 7, Some(address), mask);
                self.load(bus, address, code, word & 0x200 == 0);
                self.state.held_key = 0;
                Ok(())
            }
            (4, levels) if has_address && (levels != 0 || word & 0x1E0 == 0) && (word & 0x100 != 0 || word & 0xE0 == 0) => {
                let Some(code) = self.given_function(word) else {
                    return self.refuse(bus, 11);
                };
                let address = self.calculated::<B, 4>(bus)?;
                self.idle::<B>(8);
                self.search_only(bus, address, code, word);
                Ok(())
            }
            (0, 2 | 3) | (2, 0 | 2 | 3) if has_address && word & 0xFF == 0 => self.move_register(bus, word),
            (3, 0) if has_address && word & 0x1FF == 0 => self.move_register(bus, word),
            _ => self.refuse(bus, 11),
        }
    }

    fn search_only<B: Bus>(&mut self, bus: &mut B, address: u32, code: u8, word: u16) {
        let levels = word >> 10 & 7;
        if levels == 0 {
            let s = &mut self.state;
            let key = address & s.mmu.page_mask() | VALID | u32::from(code);
            s.mmu.mmusr = if s.mmu.transparent(address, code, Some(word & 0x200 == 0)).is_some() {
                TRANSPARENT
            } else {
                match s.atc.entries.iter().find(|entry| entry.key == key) {
                    None => INVALID,
                    Some(entry) => {
                        let bit = |on: bool, bit| if on { bit } else { 0 };
                        bit(entry.fails, BUS_ERROR | INVALID) | bit(entry.protected, WRITE_PROTECTED) | bit(entry.modified, MODIFIED)
                    }
                }
            };
            return;
        }
        let found = self.search(bus, address, code, Purpose::Test { levels });
        self.state.mmu.mmusr = found.status;
        if word & 0x100 != 0 {
            self.state.r[usize::from(word >> 5 & 7) + 8] = found.descriptor;
        }
    }

    /// PMOVE. Loading any register but the status empties the ATC, unless a bit says not to.
    fn move_register<B: Bus>(&mut self, bus: &mut B, word: u16) -> Done {
        let address = self.calculated::<B, 4>(bus)?;
        let function = self.data();
        self.idle::<B>(8);
        let which = usize::from(word >> 10 & 7);
        let mmu = self.state.mmu;
        if word & 0x200 != 0 {
            return match (word >> 13, which) {
                (3, _) => self.write::<B, 2>(bus, address, u32::from(mmu.mmusr), function),
                (0, _) => self.write::<B, 4>(bus, address, mmu.tt[which & 1], function),
                (_, 0) => self.write::<B, 4>(bus, address, mmu.tc, function),
                _ => {
                    let root = if which == 2 { mmu.srp } else { mmu.crp };
                    self.write::<B, 4>(bus, address, (root >> 32) as u32, function)?;
                    self.write::<B, 4>(bus, address.wrapping_add(4), root as u32, function)
                }
            };
        }
        if word >> 13 == 3 {
            self.state.mmu.mmusr = self.read::<B, 2>(bus, address, function)? as u16 & 0xEE47;
            return Ok(());
        }
        let first = self.read::<B, 4>(bus, address, function)?;
        let mut valid = true;
        match (word >> 13, which) {
            (0, _) => self.state.mmu.tt[which & 1] = first & TT_BITS,
            (_, 0) => {
                valid = first & ENABLE == 0 || consistent(first);
                self.state.mmu.tc = first & if valid { TC_BITS } else { TC_BITS & !ENABLE };
            }
            _ => {
                let low = self.read::<B, 4>(bus, address.wrapping_add(4), function)?;
                valid = first & 3 != 0;
                let root = u64::from(first & 0xFFFF_0003) << 32 | u64::from(low & !15);
                *(if which == 2 { &mut self.state.mmu.srp } else { &mut self.state.mmu.crp }) = root;
            }
        }
        if word & 0x100 == 0 {
            self.state.atc.clear();
        }
        self.mmu_changed();
        // Its configuration exception.
        if valid { Ok(()) } else { self.trap(bus, 56) }
    }
}

/// Whether a translation control register's fields add up to the 32 bits of an address, with a page size there is.
fn consistent(tc: u32) -> bool {
    let fields = [tc >> 12 & 15, tc >> 8 & 15, tc >> 4 & 15, tc & 15];
    let page = tc >> 20 & 15;
    page >= 8 && page + (tc >> 16 & 15) + fields.iter().take_while(|width| **width != 0).sum::<u32>() == 32
}

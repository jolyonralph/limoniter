//! What an instruction has to do with those just before it. The chip begins one before the last is finished, and doesn't
//! wait. Section 4.4 of AT&T's manual has three orders of instructions that aren't allowed, which its assembler refused,
//! and four answers that come late, of which one can only be told that they do.

use crate::asm::{Fault, Listing};

/// The registers of the CAU by their codes, and above those the chip's own.
type Registers = u64;
const OWN: u32 = 32;

/// What an instruction reads, writes and does, as far as others mind.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    /// Registers it has anything to do with, but for where a DAU instruction's answer goes.
    pub refers: Registers,
    /// Registers it loads from memory or from one of the chip's own.
    pub loads: Registers,
    /// It stores a register, or gives the chip one of its own.
    pub stores: bool,
    /// It's one of the DAU's; and its Y comes from memory.
    pub dau: bool,
    pub y_memory: bool,
    /// Where its answer goes to memory: the pointer, and whether that's moved on.
    pub into: Option<(u32, bool)>,
    /// The pointers it reads through and leaves where they are.
    pub reads: Registers,
    /// The accumulator it gives something, those it takes as they were two instructions ago, and whether it sets flags.
    pub gives: Option<u32>,
    pub late: u8,
    pub flags: bool,
    /// The CAU's flags, or the DAU's, are what it goes by.
    pub tests: bool,
    pub tests_dau: bool,
    /// It goes somewhere else, after the instruction that follows it: where, if that's known, and whether always.
    pub branch: bool,
    pub always: bool,
    pub target: Option<u32>,
    /// A loop's instructions.
    pub loops: Option<u32>,
}

fn bit(code: u32) -> Registers {
    // Nothing and the two that are only numbers.
    if matches!(code, 0 | 15 | 16 | 22 | 23) { 0 } else { 1 << code }
}

impl Facts {
    pub fn of(word: u32, address: u32) -> Facts {
        let mut facts = Facts::default();
        let field = |low: u32| word >> low & 31;
        let n = word as i16 as i32 as u32;
        let to = |b: u32| match b {
            0 => Some(n),
            15 => Some(address.wrapping_add(8).wrapping_add(n)),
            _ => None,
        };
        match word >> 26 {
            0x20 | 0x21 => {
                let code = word >> 21 & 63;
                facts.condition(code);
                facts.refers |= bit(field(16));
                facts.branch = code != 0;
                facts.always = code == 1;
                facts.target = to(field(16)).filter(|_| facts.branch);
            }
            0x03 => {
                facts.refers = bit(field(16)) | bit(field(21));
                (facts.branch, facts.target) = (true, to(field(16)));
            }
            0x04 => {
                facts.refers = bit(field(16)) | bit(field(21));
                (facts.branch, facts.always, facts.target) = (true, true, to(field(16)));
            }
            0x23 => {
                facts.refers = if word >> 25 & 1 != 0 { bit(field(0)) } else { 0 };
                facts.loops = Some(if word >> 23 & 1 != 0 { 1 } else { (word >> 11 & 127) + 1 });
            }
            0x24 | 0x05 | 0x25 => facts.refers = bit(field(16)) | bit(field(21)),
            0x06 | 0x26 => {
                let f = word >> 21 & 15;
                // <<< and >>> take the carry in.
                facts.tests = matches!(f, 9 | 11);
                if word >> 25 & 1 != 0 {
                    facts.refers = bit(field(16));
                } else {
                    facts.refers = bit(field(11)) | bit(field(0)) | if f == 7 || f == 15 { 0 } else { bit(field(16)) };
                    facts.condition(word >> 5 & 63);
                }
            }
            0x07 | 0x27 => facts.data_move(word),
            0x28..0x30 => {
                facts.refers = bit(field(16));
                (facts.branch, facts.always) = (true, true);
                facts.target = (field(16) == 0).then_some((word >> 21 & 0xFF) << 16 | word & 0xFFFF);
            }
            0x30..0x38 => facts.refers = bit(field(16)),
            0x38..0x40 => {
                facts.refers = bit(field(16));
                (facts.branch, facts.always, facts.target) = (true, true, Some((word >> 21 & 0xFF) << 16 | word & 0xFFFF));
            }
            _ => facts.dau(word),
        }
        facts
    }

    fn condition(&mut self, code: u32) {
        self.tests |= (2..16).contains(&code);
        self.tests_dau |= (16..26).contains(&code);
    }

    fn data_move(&mut self, word: u32) {
        let (out, h) = (word >> 24 & 1 != 0, word >> 16 & 31);
        let long = word >> 31 != 0;
        let chip = long && word >> 25 & 1 != 0;
        let with = if chip { 1 << (OWN + h) } else { bit(h) };
        self.refers = with;
        if long && !chip && word >> 10 & 1 != 0 {
            self.refers |= 1 << (OWN + (word & 31));
        } else if long {
            self.refers |= bit(word >> 11 & 31) | bit(word & 31);
            if word & 31 == 0 && !out {
                self.reads = bit(word >> 11 & 31);
            }
        }
        self.stores = out;
        self.loads = if out { 0 } else { with };
    }

    fn dau(&mut self, word: u32) {
        let (form, m) = (word >> 29, word >> 26 & 7);
        let special = matches!(word >> 26, 0x1E | 0x1F);
        let (x, y, z) = (word >> 14 & 127, word >> 7 & 127, word & 127);
        self.dau = true;
        self.gives = Some(word >> 21 & 3);
        // Rounding to a whole number and the three that ask leave the flags as they are.
        self.flags = !special || matches!(word >> 23 & 15, 0 | 2 | 4 | 8 | 13 | 14);
        self.y_memory = y >> 3 != 0;
        let mut takes = |field: u32| {
            let (p, i) = (field >> 3, field & 7);
            self.refers |= bit(p) | if (1..6).contains(&i) && p != 0 { bit(16 + i) } else { 0 };
            if i == 0 {
                self.reads |= bit(p);
            }
        };
        takes(y);
        // A number taken by itself has nothing in X.
        if !special && !(form == 1 && m == 4) {
            takes(x);
        }
        if z >> 3 != 0 {
            self.into = Some((z >> 3, z & 7 != 0));
            if (1..6).contains(&(z & 7)) {
                self.refers |= bit(16 + (z & 7));
            }
        }
        let mut late = |field: u32| if field >> 3 == 0 { self.late |= 1 << (field & 3) };
        if special || form == 1 && m == 4 {
            return;
        }
        late(x);
        if form != 1 {
            late(y);
        } else if m < 4 {
            late(m);
        }
    }
}

/// Names a register for a message.
fn named(registers: Registers) -> String {
    let code = registers.trailing_zeros();
    let own = [(0, "ps"), (8, "emr"), (10, "spc"), (12, "pcw"), (14, "dauc"), (15, "ctr")];
    match code.checked_sub(OWN) {
        Some(own_code) => own.iter().find(|(c, _)| *c == own_code).map_or("a register", |(_, name)| name).to_string(),
        None => crate::disasm::register(code).unwrap_or_default(),
    }
}

/// Whether one may come right after another.
fn refused(before: &Facts, after: &Facts) -> Option<String> {
    if let Some((z, true)) = before.into
        && after.refers & bit(z) != 0
    {
        return Some(format!("r{z} is still being moved on by the instruction before, which stores through it: here it can only be stored through again"));
    }
    if before.dau && before.y_memory && after.stores {
        return Some("a register can't be stored right after an instruction that reads memory in its first place (Y)".into());
    }
    let shared = before.loads & after.refers;
    if shared != 0 {
        return Some(format!("{} is still being loaded by the instruction before", named(shared)));
    }
    // The flags a load leaves are as late as what it loads.
    (before.loads != 0 && after.tests).then(|| "the flags of the load before aren't ready yet".into())
}

/// Adds what's against the rules to a program's problems, and what's late to its warnings.
pub fn check(listing: &mut Listing) {
    let made = std::mem::take(&mut listing.made);
    let code: Vec<(usize, Facts)> = made.iter().enumerate().filter(|(_, m)| m.instruction)
        .map(|(n, m)| (n, Facts::of(m.bytes.as_chunks::<4>().0.first().map_or(0, |word| u32::from_be_bytes(*word)), m.address))).collect();
    let address = |i: usize| made[code[i].0].address;
    let place = |at: u32| code.binary_search_by_key(&at, |(n, _)| made[*n].address).ok();
    // The instruction that's done before each when nothing jumps to it: the one above, unless that's the last of what
    // goes elsewhere for good.
    let above = |i: usize| -> Option<usize> {
        let before = i.checked_sub(1).filter(|before| address(*before).wrapping_add(4) == address(i))?;
        let left = before.checked_sub(1).is_some_and(|gone| address(gone).wrapping_add(8) == address(i) && code[gone].1.always && code[gone].1.branch);
        (!left).then_some(before)
    };
    // Those that come right after one another in time.
    let mut pairs: Vec<(usize, usize)> = (0..code.len()).filter_map(|i| above(i).map(|before| (before, i))).collect();
    for (i, (_, facts)) in code.iter().enumerate() {
        // Where a jump goes comes after what follows the jump.
        if let Some(to) = facts.target.and_then(place)
            && i + 1 < code.len()
            && address(i + 1) == address(i).wrapping_add(4)
        {
            pairs.push((i + 1, to));
        }
        // And a loop's first after its last.
        if let Some(count) = facts.loops
            && let Some(last) = place(address(i).wrapping_add(4 * count))
        {
            pairs.push((last, i + 1));
        }
    }
    for (before, after) in pairs {
        if let Some(mut message) = refused(&code[before].1, &code[after].1) {
            if before + 1 != after {
                message = format!("{} (the instruction before is the one on line {})", message, made[code[before].0].line + 1);
            }
            let m = &made[code[after].0];
            listing.problems.push(Fault { file: m.file, line: m.line, message });
        }
    }
    // What's late, down the page: a loop that counts on it is another matter.
    for i in 0..code.len() {
        let m = &made[code[i].0];
        if m.late {
            continue;
        }
        let now = code[i].1;
        let mut warn = |message: String| listing.warnings.push(Fault { file: m.file, line: m.line, message });
        let (mut at, mut late, mut reads, mut flags) = (i, now.late, now.reads, now.tests_dau);
        for ago in 1..4u32 {
            let Some(before) = above(at) else { break };
            let was = code[before].1;
            let ready = |after: u32| match after - ago {
                0 => "the instruction after this".to_string(),
                1 => "one instruction later".to_string(),
                n => format!("{n} instructions later"),
            };
            if let Some(a) = was.gives.filter(|a| ago < 3 && late >> a & 1 != 0) {
                warn(format!("this multiplies a{a} as it was before line {}: the new one can be multiplied {}", made[code[before].0].line + 1, ready(3)));
                late &= !(1 << a);
            }
            if let Some((z, false)) = was.into
                && reads & bit(z) != 0
            {
                warn(format!("what line {} stores at r{z} isn't there yet: it can be read {}", made[code[before].0].line + 1, ready(4)));
                reads &= !bit(z);
            }
            // Another place, once the pointer's been changed.
            if !was.dau {
                reads &= !was.refers;
            }
            if flags && was.flags {
                warn(format!("this goes by the flags as they were before line {}: its own can be tested {}", made[code[before].0].line + 1, ready(4)));
                flags = false;
            }
            at = before;
        }
    }
    listing.made = made;
}

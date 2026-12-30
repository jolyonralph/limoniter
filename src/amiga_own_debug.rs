//! The debugger of the built-in Amiga, whichever it is: it runs on the machine's own thread, an instruction at a time
//! while there's anything to look for, and tells the window what `amiga_debug` tells it of a program in another emulator,
//! so that they have the one panel.
//!
//! It finds the program by its code. LoadSeg puts each hunk where it likes, with its length in the longword before and
//! the next one's address in front of its code, so when the processor comes to code that's the first hunk's, but for the
//! addresses in it, that's the program, and the rest of its hunks follow from there. That works with any Kickstart.

use crate::amiga_debug::{A7, AmigaAsk, AmigaStop, CUSTOM, CUSTOM_SIZE, ChipsNow, DspNow, PC, Program, Shown, call_length, register_value, relocate_symbols};
use crate::debug_panel::{Wide, eval_wide};
use crate::i18n::{tf, tr};
use crate::remote_debug::{Ask, RemoteDebug, Stop, Told};
use crate::watchpoints::{Access, HitRule, Resolved, Touches, Watcher, Watchpoint};
use limoniter_amiga::debug::{Debugged, Mark, Registers};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

/// A breakpoint, by its address in the assembly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub at: i64,
    pub condition: Option<String>,
    pub rule: HitRule,
}

/// All that it's to stop for, as it's set in the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub points: Vec<Point>,
    /// Places by their address in the Amiga's memory.
    pub places: Vec<u32>,
    pub watches: Vec<Watchpoint>,
    pub symbols: BTreeMap<String, i64>,
    /// Whether it stops when the program crashes.
    pub crashes: bool,
    /// Where the signal processor stops, by its own addresses.
    pub dsp: Vec<u32>,
}

/// What the window can see without asking.
#[derive(Debug, Default)]
pub struct Live {
    /// How often each breakpoint that counts has been reached.
    pub hits: BTreeMap<i64, u64>,
    /// The program has been loaded, and hasn't ended.
    pub loaded: bool,
    /// How it ended, if it has.
    pub ended: Option<String>,
}

/// What it's doing until it next stops.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Going {
    /// On to whatever it's to stop for.
    On,
    /// To an address.
    To(u32),
    /// To the start of another line, over any calls or into them; and how many instructions that has taken.
    Line { over: bool, steps: u32 },
    /// One instruction.
    One,
}

/// In a call or an interrupt that a step is to come back from: to where, with the stack no deeper than what, and whether
/// the step's own instruction is still to be run there.
#[derive(Clone, Copy, Debug)]
struct Back {
    to: u32,
    least: u32,
    again: bool,
}

pub struct Debugger {
    program: Program,
    /// The first hunk's bytes, and where in it there are addresses, which are other ones once it's loaded.
    first: Vec<u8>,
    addresses: Vec<u32>,
    /// Where the hunks are, once they're anywhere.
    bases: Vec<u32>,
    /// The program's return to the Shell: to where, with the stack pointer at what.
    leaves: Option<(u32, u32)>,
    marks: Marks,
    /// Where it stops, worked out from the marks: the address, and which point.
    stops: Vec<(u32, Option<usize>)>,
    /// A bit for each of those by their low bits, so that most instructions are let by at once.
    sieve: u64,
    watched: Vec<Resolved>,
    watcher: Watcher,
    touches: Touches,
    /// What's watched for writing, as it last was: what the chips write there no instruction tells of.
    seen: Vec<(u32, u8)>,
    going: Going,
    back: Option<Back>,
    /// Where it carries on from, which isn't stopped at before it's been run: the address and the stack pointer.
    passing: Option<(u32, u32)>,
    pausing: bool,
    pub stopped: bool,
    /// The signal processor may stop it.
    dsp: bool,
    /// The registers as a crash found them, while it's stopped at one.
    crashed: Option<Registers>,
    reason: Option<String>,
    reads: Vec<(u32, u32)>,
    serial: u64,
    /// The frame and the instructions, counted since it was last stopped.
    ran: u64,
    /// The part-run frame it stopped in.
    mark: Option<Mark>,
    tell: Sender<Told>,
    live: Arc<Mutex<Live>>,
    wake: Box<dyn Fn() + Send>,
}

/// The exceptions that a program which hasn't provided for them has crashed with.
fn crash(vector: u8, in_program: bool, fpu: bool) -> Option<String> {
    Some(match vector {
        2 => tr("The program has crashed: a bus error, where nothing answered").into(),
        3 => tr("The program has crashed: an address error, a word or a long at an odd address").into(),
        4 if in_program => tr("The program has crashed: an illegal instruction").into(),
        4 => tr("The program has crashed: it has gone somewhere that isn't a program, to an illegal instruction").into(),
        5 if in_program => tr("The program has crashed: a division by zero").into(),
        6 if in_program => tr("The program has crashed: a CHK found a number out of bounds").into(),
        7 if in_program => tr("The program has crashed: TRAPV after an overflow").into(),
        8 if in_program => tr("The program has crashed: an instruction that's only for the supervisor").into(),
        10 if in_program => tr("The program has crashed: an instruction beginning with $A, which no Amiga has").into(),
        11 if in_program && !fpu => tr("The program has crashed: an instruction for an FPU, and this Amiga hasn't one").into(),
        _ => return None,
    })
}

/// What the chips are doing.
fn chips_now(machine: &impl Debugged) -> ChipsNow {
    let now = machine.chips();
    let copper = crate::amiga_aaa_hw::copper_list(&|at| machine.look(at), &now.copper, &now.lists, 12);
    // AAA's are there to be asked for only on AAA.
    let registers = crate::amiga_aaa_hw::parts().iter().flat_map(|(_, registers)| registers).filter_map(|register| Some((register.offset, machine.chip_register(register.offset)?)));
    ChipsNow { copper, registers: if now.raster.is_some() { registers.collect() } else { Vec::new() }, now }
}

/// The signal processor, if there's one.
fn dsp_now(machine: &mut impl Debugged) -> Option<DspNow> {
    let card = machine.dsp()?;
    let dsp = &card.dsp;
    let [last, earlier] = dsp.accumulators_before();
    let coming = dsp.coming();
    let mut now = DspNow {
        stopped: card.stops.as_ref().is_some_and(|stops| stops.stopped),
        coming,
        level: dsp.level,
        r: dsp.r,
        a: [std::array::from_fn(|n| dsp.a(n)), last, earlier],
        stores: dsp.stores_coming(),
        looping: dsp.looping(),
        flags: dsp.flags(),
        code: Vec::new(),
        first: Vec::new(),
        own: (0..8192).map_while(|n| dsp.own_byte(0x5003_E000 + n).or_else(|| dsp.own_byte(0xE000 + n))).collect(),
    };
    let own: Vec<Option<[u8; 4]>> = coming.map_or(Vec::new(), |at| (0..10).map(|n| (0..4).map(|b| dsp.own_byte(at + n * 4 + b)).collect::<Option<Vec<u8>>>()?.try_into().ok()).collect());
    for (at, own) in (coming.unwrap_or(0)..).step_by(4).zip(own) {
        let Some(bytes) = own.or_else(|| (0..4).map(|b| machine.look(at + b)).collect::<Option<Vec<u8>>>()?.try_into().ok()) else { break };
        if now.first.is_empty() {
            now.first = bytes.to_vec();
        }
        let word = u32::from_be_bytes(bytes);
        now.code.push((at, limoniter_dsp3210::disasm::decode(word, at).unwrap_or_else(|| format!(".word 0x{word:08X}"))));
    }
    Some(now)
}

/// Memory, or the chips' registers, as a byte.
fn byte(machine: &impl Debugged, address: u32) -> Option<u8> {
    machine.look(address).or_else(|| {
        let offset = address.wrapping_sub(CUSTOM);
        let long = machine.chip_register((offset < 0x1000).then_some(offset as u16)? & if offset < 0x200 { !1 } else { !3 })?;
        Some(if offset < 0x200 { (long as u16).to_be_bytes()[address as usize & 1] } else { long.to_be_bytes()[address as usize & 3] })
    })
}

fn long(machine: &impl Debugged, address: u32) -> Option<u32> {
    (0..4).try_fold(0, |all, n| Some(all << 8 | u32::from(machine.look(address.wrapping_add(n))?)))
}

fn word(machine: &impl Debugged, address: u32) -> Option<u16> {
    Some(u16::from_be_bytes([machine.look(address)?, machine.look(address.wrapping_add(1))?]))
}

impl Debugger {
    /// One for a program Limoniter assembled, and its executable; or for whatever's running, with neither. The other
    /// value is the window's end of it, which asks it things through `ask`.
    pub fn new(program: Program, executable: &[u8], ask: impl Fn(Ask) + Send + 'static, wake: impl Fn() + Send + 'static) -> (Debugger, RemoteDebug) {
        let (tell, told): (Sender<Told>, Receiver<Told>) = channel();
        let first = crate::asm::hunk::read_executable(executable).ok().and_then(|hunks| hunks.into_iter().next());
        let (first, mut addresses): (Vec<u8>, Vec<u32>) = first.map(|hunk| (hunk.bytes, hunk.relocations.into_iter().map(|(at, _)| at).collect())).unwrap_or_default();
        // An executable has them by the hunk they're of.
        addresses.sort_unstable();
        let live = Arc::<Mutex<Live>>::default();
        let mut watcher = Watcher::default();
        watcher.big_endian = true;
        let shown = Shown { program: program.clone(), live: Some(live.clone()), ..Shown::default() };
        let debugger = Debugger {
            program,
            first,
            addresses,
            bases: Vec::new(),
            leaves: None,
            marks: Marks::default(),
            stops: Vec::new(),
            sieve: 0,
            watched: Vec::new(),
            watcher,
            touches: Touches::default(),
            seen: Vec::new(),
            going: Going::On,
            back: None,
            passing: None,
            pausing: false,
            stopped: false,
            dsp: false,
            crashed: None,
            reason: None,
            reads: Vec::new(),
            serial: 0,
            ran: 0,
            mark: None,
            tell,
            live,
            wake: Box::new(wake),
        };
        (debugger, RemoteDebug::inside(ask, told, shown))
    }

    /// Whether there's anything to look for, or the machine can run as it would without it.
    pub fn looking(&self) -> bool {
        self.pausing || self.mark.is_some() || self.going != Going::On || self.dsp || !self.stops.is_empty() || !self.watched.is_empty() || self.waiting() || self.marks.crashes && self.leaves.is_some()
    }

    /// The program hasn't come yet, and there's a reason to look out for it.
    fn waiting(&self) -> bool {
        self.bases.is_empty() && !self.first.is_empty() && (self.marks.crashes || !self.marks.points.is_empty() || !self.marks.watches.is_empty())
    }

    /// The machine has been reset, and the program with it.
    pub fn forget(&mut self) {
        (self.leaves, self.back, self.passing) = (None, None, None);
        self.bases.clear();
        self.going = Going::On;
        self.live.lock().unwrap_or_else(PoisonError::into_inner).loaded = false;
    }

    /// A frame, or as much of one as there is before it stops.
    pub fn frame(&mut self, machine: &mut impl Debugged) {
        let mut mark = self.mark.take().unwrap_or_else(|| machine.mark());
        while !machine.ended(&mut mark) {
            self.step(machine);
            if self.stopped {
                self.mark = Some(mark);
                return;
            }
        }
    }

    fn step(&mut self, machine: &mut impl Debugged) {
        let before = machine.registers();
        let (pc, sp) = (before[PC], before[A7]);
        if self.stops_before(machine, &before) {
            return;
        }
        let taken = if self.watched.is_empty() {
            machine.one(None)
        } else {
            let touches = &mut self.touches;
            machine.one(Some(&mut |write, address, size, value| {
                let what = if write { Access::Write } else { Access::Read };
                for n in 0..size {
                    touches.note(what, address.wrapping_add(n), (value >> ((size - 1 - n) * 8)) as u8);
                }
            }))
        };
        self.ran += 1;
        if self.dsp && machine.dsp().is_some_and(|card| card.stops.as_ref().is_some_and(|stops| stops.stopped)) {
            return self.stop(machine, None);
        }
        let interrupted = (24..32).contains(&taken);
        if !interrupted {
            self.passing = None;
        }
        if !self.watched.is_empty()
            && let Some(reason) = self.watch(machine, pc)
        {
            return self.stop(machine, Some(reason));
        }
        if taken != 0 && !interrupted && self.marks.crashes && self.leaves.is_some() {
            let in_program = self.program.to_source(&self.bases, pc).is_some();
            // Not one whose handler is the program's own: it was ready for it.
            let provided = self.program.to_source(&self.bases, machine.registers()[PC]).is_some();
            if !provided && let Some(reason) = crash(taken, in_program, machine.has_fpu()) {
                self.crashed = Some(before);
                return self.stop(machine, Some(reason));
            }
        }
        if self.going != Going::On {
            self.stepped(machine, pc, sp, taken, interrupted);
        }
    }

    /// What's looked at before an instruction: whether it has stopped there.
    #[inline(always)]
    fn stops_before(&mut self, machine: &mut impl Debugged, r: &Registers) -> bool {
        let pc = r[PC];
        if self.pausing {
            self.pausing = false;
            self.stop(machine, None);
            return true;
        }
        if self.bases.is_empty() {
            // It's in RAM, wherever else it is.
            if !self.first.is_empty() && !(0xE0_0000..0x100_0000).contains(&pc) && self.starts(machine, r) {
                self.began(machine, r);
            }
        } else if let Some((to, at)) = self.leaves
            && pc == to
            && r[A7] == at
        {
            self.forget();
            let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
            live.ended = Some(tf!("The program has ended. It gave back {}.", r[0] as i32));
            drop(live);
            self.settle(machine);
            (self.wake)();
        }
        if self.sieve >> (pc >> 1 & 63) & 1 == 0 {
            return false;
        }
        self.reached(machine, r)
    }

    /// Whether a breakpoint is to stop it.
    fn reached(&mut self, machine: &mut impl Debugged, r: &Registers) -> bool {
        let Some(&(_, which)) = self.stops.iter().find(|(at, _)| *at == r[PC]) else { return false };
        if self.passing == Some((r[PC], r[A7])) {
            return false;
        }
        let mut reason = None;
        if let Some(point) = which.and_then(|which| self.marks.points.get(which)).cloned() {
            if let Some(condition) = &point.condition {
                match self.value(machine, r, condition) {
                    Ok(0) => return false,
                    Ok(_) => reason = Some(tf!("Stopped because {condition}")),
                    Err(problem) => reason = Some(tf!("The condition {condition} couldn't be worked out: {problem}")),
                }
            }
            if point.rule.is_counting() {
                let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
                if !point.rule.reached(live.hits.entry(point.at).or_default()) {
                    return false;
                }
            }
        }
        self.stop(machine, reason);
        true
    }

    /// Something written in the panel, worked out.
    fn value(&self, machine: &impl Debugged, r: &Registers, text: &str) -> Result<i64, String> {
        let labels = relocate_symbols(&self.marks.symbols, &self.program, &self.bases);
        let names = |name: &str| {
            register_value(name, r).or_else(|| {
                let register = crate::amiga_hw::named(name).filter(|register| !register.is_cia() && !labels.contains_key(name))?;
                machine.chip_register(register.offset() as u16).map(i64::from)
            })
        };
        eval_wide(text, &Wide { names: &names, peek: &|at| byte(machine, at).unwrap_or(0) }, Some(&labels))
    }

    /// Whether the first hunk is where the processor is.
    #[inline(always)]
    fn starts(&self, machine: &impl Debugged, r: &Registers) -> bool {
        machine.look(r[PC]) == Some(self.first[0]) && self.is_first(machine, r[PC])
    }

    fn is_first(&self, machine: &impl Debugged, at: u32) -> bool {
        // The addresses are in order; their longs are passed over.
        let mut places = self.addresses.iter().peekable();
        let mut n = 0;
        while n < self.first.len().min(0x4000) {
            while places.next_if(|&&place| (place as usize) < n).is_some() {}
            if places.peek().is_some_and(|&&place| place as usize == n) {
                n += 4;
                continue;
            }
            if machine.look(at.wrapping_add(n as u32)) != Some(self.first[n]) {
                return false;
            }
            n += 1;
        }
        true
    }

    /// The program is at its first instruction: where its hunks are, and what goes back to the Shell.
    fn began(&mut self, machine: &mut impl Debugged, r: &Registers) {
        let mut at = r[PC];
        let mut bases = vec![at];
        while bases.len() < self.program.hunks.len() {
            // The one before the code: the next hunk's, as AmigaDOS has addresses, in longwords.
            let Some(next) = long(machine, at.wrapping_sub(4)).filter(|&next| next != 0) else { break };
            at = next.wrapping_mul(4).wrapping_add(4);
            bases.push(at);
        }
        self.bases = bases;
        self.leaves = long(machine, r[A7]).map(|to| (to, r[A7].wrapping_add(4)));
        {
            let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
            (live.loaded, live.ended) = (true, None);
            live.hits.clear();
        }
        self.settle(machine);
        (self.wake)();
    }

    /// Works out where it stops, and what it watches, from what's marked and where the program is.
    fn settle(&mut self, machine: &mut impl Debugged) {
        self.dsp = !self.marks.dsp.is_empty();
        if let Some(card) = machine.dsp()
            && (card.stops.is_some() || self.dsp)
        {
            card.stops.get_or_insert_default().at.clone_from(&self.marks.dsp);
        }
        self.stops = self.marks.points.iter().enumerate().filter_map(|(n, point)| Some((self.program.to_runtime(&self.bases, point.at)?, Some(n)))).collect();
        self.stops.extend(self.marks.places.iter().map(|&at| (at, None)));
        if let Going::To(to) = self.going {
            self.stops.push((to, None));
        }
        self.sieve = self.stops.iter().fold(0, |all, (at, _)| all | 1 << (at >> 1 & 63));
        let r = machine.registers();
        // Not before the program's there, for its labels aren't anywhere yet.
        let there = !self.bases.is_empty() || self.first.is_empty();
        let list = if there { crate::watchpoints::resolve(&self.marks.watches, &[], &|text| self.value(machine, &r, text).ok()) } else { Vec::new() };
        if list != self.watched {
            self.touches.set(&list);
            self.watcher.set(list.clone(), &|at| byte(machine, at).unwrap_or(0));
            // The few places that can be looked at every time: writes that no instruction made.
            let written = list.iter().filter(|watch| watch.access.covers(Access::Write)).flat_map(|watch| watch.start..=watch.end);
            self.seen = written.take(64).filter_map(|at| Some((at, machine.look(at)?))).collect();
            self.watched = list;
        }
    }

    /// What the last instruction read and wrote, and what else has changed: why it stops, if it's to.
    fn watch(&mut self, machine: &impl Debugged, pc: u32) -> Option<String> {
        let touched = self.touches.take();
        let mut found = None;
        for &(what, address, value) in &touched {
            let hit = self.watcher.judge(what, address, value, &|at| byte(machine, at).unwrap_or(0));
            found = found.or(hit.map(|hit| hit.reason(Some(pc), 8)));
        }
        for (at, was) in &mut self.seen {
            let Some(now) = machine.look(*at).filter(|now| now != was) else { continue };
            *was = now;
            if touched.iter().any(|(what, address, _)| *what == Access::Write && address == at) {
                continue;
            }
            let hit = self.watcher.judge(Access::Write, *at, now, &|at| byte(machine, at).unwrap_or(0));
            found = found.or(hit.map(|hit| format!("{} {}", hit.reason(None, 8), tr("It was written by the blitter or a drive, and not by the processor."))));
        }
        found
    }

    /// After an instruction, on the way to somewhere.
    fn stepped(&mut self, machine: &mut impl Debugged, pc: u32, sp: u32, taken: u8, interrupted: bool) {
        if matches!(self.going, Going::On | Going::To(_)) {
            return;
        }
        let r = machine.registers();
        let source = self.program.to_source(&self.bases, r[PC]);
        if let Some(back) = self.back {
            if r[PC] != back.to || r[A7] < back.least {
                return;
            }
            self.back = None;
            if back.again {
                return;
            }
        } else if interrupted {
            self.back = Some(Back { to: pc, least: sp, again: true });
            return;
        } else if self.going == Going::One {
            return self.stop(machine, None);
        } else {
            let over = matches!(self.going, Going::Line { over: true, .. });
            let was_in = self.program.to_source(&self.bases, pc).is_some();
            let code: Vec<u8> = (0..6).map_while(|n| machine.look(pc.wrapping_add(n))).collect();
            if let Some(length) = call_length(&code)
                && (over || was_in && source.is_none())
            {
                let to = pc.wrapping_add(length);
                if r[PC] != to {
                    self.back = Some(Back { to, least: sp, again: false });
                    return;
                }
            }
            if source.is_none() {
                if self.leaves.is_some_and(|(to, _)| to == r[PC]) {
                    // That's its end, which is said when it gets there.
                    self.going = Going::On;
                    return;
                }
                return self.stop(machine, (was_in && taken == 0).then(|| tr("Stepped out of the program").into()));
            }
        }
        let Going::Line { steps, .. } = &mut self.going else { return };
        *steps += 1;
        let steps = *steps;
        if source.is_none_or(|source| self.program.is_line_start(source)) {
            self.stop(machine, None);
        } else if steps >= 1_000_000 {
            self.stop(machine, Some(tf!("Stepped {steps} instructions without reaching another line")));
        }
    }

    /// Stops it, and says so.
    fn stop(&mut self, machine: &mut impl Debugged, reason: Option<String>) {
        (self.stopped, self.going, self.back) = (true, Going::On, None);
        self.reason = reason;
        self.serial += 1;
        self.settle(machine);
        self.say(machine);
    }

    /// Where it's stopped, with its registers and the memory wanted.
    fn say(&mut self, machine: &mut impl Debugged) {
        let registers = self.crashed.unwrap_or_else(|| machine.registers());
        let mut regions = vec![(registers[PC] & !1, 16), (registers[A7] & !1, 256), (CUSTOM, CUSTOM_SIZE)];
        regions.extend(self.reads.iter().copied());
        let memory = regions.into_iter().filter_map(|(start, length)| Some((start, (0..length).map(|n| byte(machine, start.wrapping_add(n))).collect::<Option<Vec<u8>>>()?))).collect();
        let source = self.program.to_source(&self.bases, registers[PC]);
        let amiga = AmigaStop { registers, bases: self.bases.clone(), memory, source, serial: self.serial, output: String::from_utf8_lossy(machine.sent()).into_owned(), code: code_from(machine, registers[PC]), chips: Some(Box::new(chips_now(machine))), dsp: dsp_now(machine).map(Box::new) };
        let stop = Stop { pc: registers[PC] as u16, reason: self.reason.clone(), amiga: Some(Box::new(amiga)), counts: Some((0, self.ran)), ..Stop::default() };
        let _ = self.tell.send(Told::Stopped(stop));
        (self.wake)();
    }

    fn go(&mut self, machine: &mut impl Debugged, going: Going) {
        let r = machine.registers();
        (self.stopped, self.crashed, self.going, self.ran) = (false, None, going, 0);
        self.passing = Some((r[PC], r[A7]));
        self.settle(machine);
        // Never while it's stopped itself, for it would hold up the rest.
        if let Some(card) = machine.dsp() {
            match &mut card.stops {
                Some(stops) if !stops.at.is_empty() => stops.go(None),
                stops => *stops = None,
            }
        }
        let _ = self.tell.send(Told::Running);
    }

    /// Does what the window asks. False if that's the end of it.
    pub fn answer(&mut self, machine: &mut impl Debugged, ask: Ask) -> bool {
        match ask {
            Ask::Pause if !self.stopped => self.pausing = true,
            Ask::CarryOn if self.stopped => self.go(machine, Going::On),
            Ask::Step | Ask::StepOver if self.stopped => {
                // Where there are no lines, it's an instruction.
                let in_program = self.program.to_source(&self.bases, machine.registers()[PC]).is_some();
                let over = ask == Ask::StepOver;
                self.go(machine, if in_program || over { Going::Line { over, steps: 0 } } else { Going::One });
            }
            Ask::Amiga(AmigaAsk::StepInstruction) if self.stopped => self.go(machine, Going::One),
            Ask::Amiga(AmigaAsk::StepDsp) if self.stopped && machine.dsp().is_some() => {
                self.go(machine, Going::On);
                self.dsp = true;
                if let Some(card) = machine.dsp() {
                    card.stops.get_or_insert_default().go(Some(1));
                }
            }
            Ask::Amiga(AmigaAsk::RunTo(address)) if self.stopped => {
                if let Some(to) = self.program.to_runtime(&self.bases, address) {
                    self.go(machine, Going::To(to));
                }
            }
            Ask::Amiga(AmigaAsk::Marks(marks)) => {
                self.marks = *marks;
                self.settle(machine);
            }
            Ask::Amiga(AmigaAsk::Read(regions)) => {
                for region in regions {
                    if !self.reads.contains(&region) {
                        self.reads.push(region);
                    }
                }
                let excess = self.reads.len().saturating_sub(24);
                self.reads.drain(..excess);
                if self.stopped {
                    self.say(machine);
                }
            }
            Ask::Amiga(AmigaAsk::SetRegister(index, value)) if self.stopped && self.crashed.is_none() => {
                machine.set_register(index, value);
                self.say(machine);
            }
            Ask::Amiga(AmigaAsk::Write(at, bytes)) if self.stopped => {
                let there = (at..).zip(&bytes).filter(|(at, byte)| machine.change(*at, **byte)).count();
                self.reason = (there < bytes.len()).then(|| tf!("There's no RAM at ${at:08X} to change"));
                self.say(machine);
            }
            Ask::Finish => {
                if let Some(card) = machine.dsp() {
                    card.stops = None;
                }
                return false;
            }
            _ => {}
        }
        true
    }
}

/// The instructions from an address on, as text.
fn code_from(machine: &impl Debugged, pc: u32) -> Vec<(u32, String)> {
    let mut code = Vec::new();
    let mut at = pc & !1;
    while code.len() < 14 {
        let Some(first) = word(machine, at) else { break };
        let (words, length) = crate::m68k_disasm::line_for(&|a| word(machine, a), at, crate::m68k_disasm::Processor::M68040).unwrap_or_else(|| (format!("dc.w    ${first:X}"), 2));
        code.push((at, words));
        at = at.wrapping_add(length.max(2));
    }
    code
}

#[cfg(test)]
#[path = "amiga_own_debug_tests.rs"]
mod tests;

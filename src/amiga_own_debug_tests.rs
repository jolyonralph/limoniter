use super::*;
use limoniter_amiga::accelerator::Accelerator;
use limoniter_amiga::chip::Set;
use limoniter_amiga::{aaa, machine};

const SOURCE: &str = "\
        section code,code
start:  lea     table,a0
        moveq   #3,d1
loop:   bsr     add
        dbf     d1,loop
        move.l  d0,total
        rts
add:    add.w   (a0)+,d0
        rts
        section data,data
table:  dc.w    1,2,3,4
        section more,bss
total:  ds.l    1
";
/// Its lines, from 0.
const LEA: usize = 1;
const BSR: usize = 3;
const DBF: usize = 4;
const MOVE: usize = 5;
const ADD: usize = 7;
const HUNKS: [u32; 3] = [0x1_0008, 0x2_0008, 0x3_0008];

/// Waits for the vertical blank's interrupt, for ever.
fn rom() -> Vec<u8> {
    let mut rom = vec![0u8; 0x8_0000];
    rom[..8].copy_from_slice(&[0, 0, 0x40, 0, 0, 0xF8, 1, 0]);
    let start: [u16; 9] = [0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001, 0x60FE];
    for (n, word) in start.iter().enumerate() {
        rom[0x100 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    rom
}

struct Bench<M> {
    machine: M,
    debugger: Debugger,
    remote: RemoteDebug,
    live: Arc<Mutex<Live>>,
    assembly: crate::asm::Assembly,
}

impl<M: Debugged> Bench<M> {
    fn new(machine: M, source: &str) -> Bench<M> {
        let (assembly, executable) = crate::amiga_debug::tests::built(source);
        let (debugger, remote) = Debugger::new(Program::of(&assembly), &executable, |_| {}, || {});
        let live = remote.amiga.as_ref().unwrap().live.clone().unwrap();
        let mut bench = Bench { machine, debugger, remote, live, assembly };
        while bench.machine.registers()[PC] != 0xF8_0110 {
            bench.machine.one(None);
        }
        // As LoadSeg would leave it: each hunk with the next one's address before it.
        let hunks = crate::asm::hunk::read_executable(&executable).unwrap();
        for (n, hunk) in hunks.iter().enumerate() {
            let next = HUNKS.get(n + 1).filter(|_| n + 1 < hunks.len()).map_or(0, |next| (next - 4) / 4);
            let mut bytes = hunk.bytes.clone();
            for &(at, target) in &hunk.relocations {
                let at = at as usize;
                let value = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) + HUNKS[target as usize];
                bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
            }
            bench.put(HUNKS[n] - 4, &next.to_be_bytes());
            bench.put(HUNKS[n], &bytes);
        }
        // Called from the ROM's loop.
        bench.put(0x3_FFFC, &0x00F8_0110u32.to_be_bytes());
        bench.machine.set_register(A7, 0x3_FFFC);
        bench.machine.set_register(PC, HUNKS[0]);
        bench
    }

    fn put(&mut self, at: u32, bytes: &[u8]) {
        (at..).zip(bytes).for_each(|(at, byte)| assert!(self.machine.change(at, *byte)));
    }

    fn marks(&mut self, lines: &[usize], change: impl Fn(&mut Marks)) {
        let points = lines.iter().map(|line| Point { at: self.assembly.address_of(0, *line).unwrap(), condition: None, rule: HitRule::Always }).collect();
        let mut marks = Marks { points, crashes: true, symbols: self.assembly.symbols.clone(), ..Marks::default() };
        change(&mut marks);
        self.ask(Ask::Amiga(AmigaAsk::Marks(Box::new(marks))));
    }

    fn ask(&mut self, ask: Ask) {
        assert!(self.debugger.answer(&mut self.machine, ask));
    }

    /// Runs a few frames, or until it stops: the line it's at, and why.
    fn stops(&mut self) -> Option<(Option<usize>, Option<String>)> {
        for _ in 0..4 {
            assert!(self.debugger.looking());
            self.debugger.frame(&mut self.machine);
            if self.debugger.stopped {
                self.remote.check();
                let stop = self.remote.stopped.clone().unwrap();
                let source = stop.amiga.as_ref().unwrap().source;
                return Some((source.and_then(|at| self.assembly.line_at(at)).map(|(_, line)| line), stop.reason));
            }
        }
        None
    }

    fn at(&mut self) -> usize {
        self.stops().expect("it stops").0.expect("it's in the program")
    }
}

fn old() -> machine::Machine {
    machine::Machine::new(&machine::Setup { chips: Set::Ecs, ntsc: false, chip: 512, slow: 0, fast: 0, rom: rom(), accelerator: None }).unwrap()
}

fn new(accelerator: Option<Accelerator>) -> aaa::machine::Machine {
    aaa::machine::Machine::new(&aaa::machine::Setup { ntsc: false, rom: rom(), extension: Vec::new(), fast: 4, accelerator, dsp: true }).unwrap()
}

fn it_is_found_stopped_and_stepped(machine: impl Debugged) {
    let mut bench = Bench::new(machine, SOURCE);
    bench.marks(&[LEA], |_| {});
    assert_eq!(bench.at(), LEA);
    assert_eq!(bench.debugger.bases, HUNKS);
    let step = |bench: &mut Bench<_>, ask: Ask| {
        bench.ask(ask);
        bench.at()
    };
    assert_eq!(step(&mut bench, Ask::Step), LEA + 1);
    assert_eq!(step(&mut bench, Ask::Step), BSR);
    assert_eq!(step(&mut bench, Ask::Step), ADD, "into it");
    let calls = crate::amiga_debug::call_stack(bench.remote.stopped.as_ref().unwrap().amiga.as_ref().unwrap(), &bench.debugger.program);
    assert_eq!(calls, [bench.assembly.address_of(0, BSR).unwrap()]);
    assert_eq!(step(&mut bench, Ask::Step), ADD + 1);
    assert_eq!(step(&mut bench, Ask::Step), DBF, "and out");
    assert_eq!(step(&mut bench, Ask::Step), BSR);
    assert_eq!(step(&mut bench, Ask::StepOver), DBF, "over it");
    assert_eq!(bench.machine.registers()[0], 3);
    let to = bench.assembly.address_of(0, MOVE).unwrap();
    assert_eq!(step(&mut bench, Ask::Amiga(AmigaAsk::RunTo(to))), MOVE);
    assert_eq!(bench.machine.registers()[0], 10);
    // A breakpoint where it is isn't stopped at again, and then it ends.
    bench.marks(&[MOVE], |_| {});
    bench.ask(Ask::CarryOn);
    assert_eq!(bench.stops(), None);
    let live = bench.live.lock().unwrap();
    assert_eq!((live.loaded, live.ended.as_deref()), (false, Some("The program has ended. It gave back 10.")));
}

#[test]
fn a_program_on_the_68000_is_found_stopped_and_stepped() {
    it_is_found_stopped_and_stepped(old());
}

#[test]
fn a_program_on_the_aaa_machine_is_found_stopped_and_stepped() {
    it_is_found_stopped_and_stepped(new(None));
    it_is_found_stopped_and_stepped(new(Some(Accelerator::m68040(33))));
    it_is_found_stopped_and_stepped(new(Some(Accelerator::m68060(50))));
}

#[test]
fn conditions_and_counts_are_judged_as_it_runs() {
    let mut bench = Bench::new(old(), SOURCE);
    bench.marks(&[DBF, ADD], |marks| {
        marks.points[0].condition = Some("d1 == 1 && word[table+2] == 2".into());
        marks.points[1].rule = HitRule::Counter;
    });
    assert_eq!(bench.stops(), Some((Some(DBF), Some("Stopped because d1 == 1 && word[table+2] == 2".into()))));
    assert_eq!(bench.live.lock().unwrap().hits[&bench.assembly.address_of(0, ADD).unwrap()], 3);
    bench.marks(&[ADD], |marks| marks.points[0].rule = HitRule::Nth(4));
    bench.ask(Ask::CarryOn);
    assert_eq!(bench.at(), ADD);
}

#[test]
fn watchpoints_stop_after_the_instruction_that_did_it() {
    let watch = |address: &str, access: Access, bits: u8| Watchpoint { address: address.into(), access, bits, ..Watchpoint::default() };
    for machine in [new(None), new(Some(Accelerator::m68040(33)))] {
        let mut bench = Bench::new(machine, SOURCE);
        bench.marks(&[], |marks| marks.watches = vec![watch("total", Access::Write, 32), watch("table+4", Access::Read, 16)]);
        let (line, reason) = bench.stops().unwrap();
        assert_eq!(line, Some(ADD + 1), "{reason:?}");
        assert!(reason.unwrap().contains("read of $0002000C"));
        bench.ask(Ask::CarryOn);
        let (line, reason) = bench.stops().unwrap();
        assert_eq!(line, Some(MOVE + 1));
        assert!(reason.unwrap().contains("$00000000 becoming $0000000A"));
    }
}

#[test]
fn what_the_blitter_writes_is_seen_too() {
    // A word of ones to $50000.
    let source = "        section code,code
        lea     $dff000,a5
        move.w  #$8240,$96(a5)
        move.l  #$01f00000,$40(a5)
        move.l  #-1,$44(a5)
        move.w  #$ffff,$74(a5)
        move.l  #$50000,$54(a5)
        move.w  #$41,$58(a5)
wait:   bra.s   wait
";
    let mut bench = Bench::new(old(), source);
    bench.marks(&[], |marks| marks.watches = vec![Watchpoint { address: "$50000".into(), bits: 16, ..Watchpoint::default() }]);
    let reason = bench.stops().unwrap().1.unwrap();
    assert!(reason.contains("$0000 becoming $FFFF") && reason.ends_with("not by the processor."), "{reason}");
}

#[test]
fn a_crash_stops_on_the_line_that_did_it() {
    let source = "        section code,code
        moveq   #7,d3
        lea     1.w,a1
        move.w  (a1),d0
        illegal
        rts
";
    // An odd address is the 68000's to refuse, and the later ones read it.
    let mut bench = Bench::new(old(), source);
    bench.marks(&[], |_| {});
    let (line, reason) = bench.stops().unwrap();
    assert_eq!(line, Some(3));
    assert!(reason.unwrap().contains("odd address"));
    let registers = bench.remote.stopped.as_ref().unwrap().amiga.as_ref().unwrap().registers;
    assert_eq!((registers[3], registers[9], registers[A7]), (7, 1, 0x3_FFFC), "as they were");
    let mut bench = Bench::new(new(None), source);
    bench.marks(&[], |_| {});
    assert_eq!(bench.stops().unwrap().0, Some(4));
}

#[test]
fn it_can_be_stopped_with_no_program_of_ours_and_changed() {
    let mut machine = old();
    machine.frame();
    let (mut debugger, mut remote) = Debugger::new(Program::default(), &[], |_| {}, || {});
    assert!(!debugger.looking());
    debugger.answer(&mut machine, Ask::Pause);
    debugger.frame(&mut machine);
    remote.check();
    let stop = remote.stopped.clone().unwrap().amiga.unwrap();
    assert_eq!((stop.registers[PC], stop.code[0].1.replace(' ', "").as_str()), (0xF8_0110, "bra.s$F80110"));
    debugger.answer(&mut machine, Ask::Amiga(AmigaAsk::Write(0x100, vec![0x4E, 0x71, 0x60, 0xFC])));
    debugger.answer(&mut machine, Ask::Amiga(AmigaAsk::SetRegister(PC, 0x100)));
    debugger.answer(&mut machine, Ask::Amiga(AmigaAsk::Marks(Box::new(Marks { places: vec![0x102], ..Marks::default() }))));
    for want in [0x102, 0x100, 0x102] {
        debugger.answer(&mut machine, if want == 0x100 { Ask::Amiga(AmigaAsk::StepInstruction) } else { Ask::CarryOn });
        debugger.frame(&mut machine);
        assert!(debugger.stopped);
        assert_eq!(machine.registers()[PC], want);
    }
    assert!(!debugger.answer(&mut machine, Ask::Finish));
}

/// The program's interrupts go on while it's stepped, and a step isn't lost in one.
#[test]
fn a_step_comes_back_from_an_interrupt() {
    let source = "        section code,code
        move.l  #server,$6c.w
        move.w  #$c020,$dff09a
        move.w  #$2000,sr
again:  addq.l  #1,d2
        bra.s   again
server: addq.l  #1,d3
        move.w  #$20,$dff09c
        rte
";
    let mut bench = Bench::new(old(), source);
    bench.marks(&[4], |_| {});
    assert_eq!(bench.at(), 4);
    bench.marks(&[], |_| {});
    // 100,000 clocks of steps is most of a frame.
    for n in 0..20_000 {
        bench.ask(Ask::Step);
        assert_eq!(bench.at(), if n % 2 == 0 { 5 } else { 4 });
    }
    assert!(bench.machine.registers()[3] >= 1);
}

/// A signal processor's program stops at its own line, and is stepped, with the machine.
#[test]
fn the_signal_processor_stops_at_a_line_of_its_own() {
    // It runs where the hunk of data is put.
    let source = "        section code,code
        move.l  #dsp,0.w
        move.b  #$91,$dd0080
wait:   bra.s   wait
        section data,data
dsp:    incdsp  \"t.dsp\",$20008
";
    let mut bench = Bench::new(new(Some(Accelerator::m68040(33))), source);
    let lines: Vec<(usize, usize, i64)> = bench.assembly.dsp.iter().map(|line| (line.file, line.line, line.address)).collect();
    assert_eq!(lines[..2], [(1, 0, 0x2_0008), (1, 1, 0x2_000C)]);
    bench.marks(&[], |marks| marks.dsp = vec![0x2_000C]);
    let stop = |bench: &mut Bench<_>| {
        assert!(bench.stops().is_some());
        let stop = bench.remote.stopped.as_ref().unwrap().amiga.clone().unwrap();
        let dsp = stop.dsp.unwrap();
        assert!(dsp.stopped);
        let line = bench.assembly.dsp_line_at(dsp.coming.unwrap(), &dsp.first).map(|(_, line)| line);
        (line, dsp.r[1], dsp.code[0].1.clone())
    };
    let first = stop(&mut bench);
    assert_eq!((first.0, first.1), (Some(1), 1), "{first:?}");
    bench.ask(Ask::Amiga(AmigaAsk::StepDsp));
    let next = stop(&mut bench);
    assert_eq!((next.0, next.1), (Some(2), 2));
    bench.ask(Ask::CarryOn);
    assert_eq!((stop(&mut bench).0, bench.machine.dsp().unwrap().dsp.r[1]), (Some(1), 2), "round again");
    // Let go of, it runs.
    bench.marks(&[], |_| {});
    bench.ask(Ask::CarryOn);
    assert_eq!(bench.stops(), None);
    assert!(bench.machine.dsp().unwrap().dsp.r[1] > 100);
}

/// The chips and AAA's registers are told at a stop.
#[test]
fn a_stop_says_what_the_chips_are_doing() {
    let mut bench = Bench::new(new(None), SOURCE);
    bench.marks(&[LEA], |_| {});
    bench.at();
    let chips = bench.remote.stopped.as_ref().unwrap().amiga.clone().unwrap().chips.unwrap();
    assert!(chips.now.raster.is_some() && chips.registers.len() > 100);
    let mut bench = Bench::new(old(), SOURCE);
    bench.marks(&[LEA], |_| {});
    bench.at();
    let stop = bench.remote.stopped.as_ref().unwrap().amiga.clone().unwrap();
    assert!(stop.chips.unwrap().registers.is_empty() && stop.dsp.is_none());
}

/// Its addresses are in the executable by the hunk each is of, and not as they come in the code.
#[test]
fn a_program_with_addresses_of_every_hunk_is_found() {
    let source = "        section code,code
start:  move.l  total,d0
        move.l  table,d1
        lea     start,a0
        move.l  total,d2
        move.l  table,d3
        rts
        section data,data
table:  dc.l    start,total
        section more,bss
total:  ds.l    1
";
    let mut bench = Bench::new(old(), source);
    assert!(!bench.debugger.addresses.is_empty() && bench.debugger.addresses.is_sorted());
    bench.marks(&[5], |_| {});
    assert_eq!(bench.at(), 5);
    assert_eq!(bench.machine.registers()[1], HUNKS[0]);
}

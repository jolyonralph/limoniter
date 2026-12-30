//! The MMU: its tables, the pages it remembers, its instructions, and faults put right by bringing a page in.

use super::*;

const A: u32 = 0xA000;
const B: u32 = 0xB000;
const C: u32 = 0xC000;
/// 4K pages, and three fields of 8, 8 and 4 bits.
const TC: u32 = 0x80C0_8840;

/// A machine whose logical addresses are the physical ones, through three tables of short descriptors: the first
/// two have all their entries the same, so every 64K of the address space is the same 64K of memory.
fn mapped(words: &[u16]) -> (Machine, Cpu) {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, words);
    for n in 0..256 {
        machine.put_long(A + n * 4, B | 2);
        machine.put_long(B + n * 4, C | 2);
    }
    for n in 0..16 {
        machine.put_long(C + n * 4, n << 12 | 1);
    }
    cpu.state.model = Model::M68030;
    cpu.state.mmu = Mmu { tc: TC, crp: 0x7FFF_0002_0000_0000 | u64::from(A), ..Mmu::default() };
    cpu.mmu_changed();
    (machine, cpu)
}

/// The addresses of the tables that were read, and those written.
fn searched(machine: &Machine) -> (Vec<u32>, Vec<u32>) {
    let of = |wrote| {
        let tables = machine.seen.iter().filter(|(write, _, _, at)| *write == wrote && (0xA000..0xE000).contains(at));
        tables.map(|(_, _, _, at)| *at).collect()
    };
    (of(false), of(true))
}

#[test]
fn a_page_is_searched_for_once_and_marked_when_it_is_written() {
    // Read a long word at $12345678's page, again beside it, then write there, twice.
    let (mut machine, mut cpu) = mapped(&[0x2010, 0x2228, 4, 0x2140, 8, 0x2140, 12]);
    machine.put_long(C + 5 * 4, 0x7_0001);
    machine.put_long(0x7_0678, 0xCAFE_F00D);
    cpu.state.r[8] = 0x1234_5678;
    cpu.step(&mut machine);
    assert_eq!((cpu.state.r[0], cpu.state.pc), (0xCAFE_F00D, 0x1002));
    // The program's page and then the data's, each through three tables, and U set in each that hadn't it.
    let page = |a: u32, b: u32, c: u32| [A + a * 4, B + b * 4, C + c * 4];
    assert_eq!(searched(&machine), ([page(0, 0, 1), page(0x12, 0x34, 5)].concat(), [page(0, 0, 1), page(0x12, 0x34, 5)].concat()));
    assert_eq!((machine.long(C + 20), machine.long(A + 0x12 * 4), cpu.state.atc.len()), (0x7_0009, B | 0xA, 2));
    machine.seen.clear();
    cpu.step(&mut machine);
    assert_eq!(searched(&machine), (vec![], vec![]));
    // The first write searches again, to set M, and the next needn't.
    cpu.step(&mut machine);
    assert_eq!(searched(&machine), (page(0x12, 0x34, 5).to_vec(), vec![C + 20]));
    assert_eq!((machine.long(C + 20), machine.long(0x7_0680), cpu.state.atc.len()), (0x7_0019, 0xCAFE_F00D, 2));
    machine.seen.clear();
    cpu.step(&mut machine);
    assert_eq!((searched(&machine), machine.long(0x7_0684)), ((vec![], vec![]), 0xCAFE_F00D));
}

/// The MMU status register and A1 after PTESTR #1 or #5,(A0),#7,A1 of an address, or PTESTW.
fn tested(machine: &mut Machine, cpu: &mut Cpu, function: u16, address: u32, write: bool) -> (u16, u32) {
    let word = 0x9D30 | function | if write { 0 } else { 0x200 };
    machine.put(0x1800, &[0xF010, word]);
    cpu.state.pc = 0x1800;
    cpu.state.held_key = 0;
    cpu.state.r[8] = address;
    cpu.step(machine);
    assert_eq!(cpu.state.pc, 0x1804, "{word:04X}");
    (cpu.state.mmu.mmusr, cpu.state.r[9])
}

/// What a read or a write by the user or the supervisor gets: the physical address, or nothing for a fault.
fn reached(machine: &mut Machine, cpu: &mut Cpu, function: u8, address: u32, write: bool) -> Option<u32> {
    cpu.translate(machine, address, function, write).ok().map(|(at, _)| at)
}

#[test]
fn what_descriptors_can_say() {
    let (mut machine, mut cpu) = mapped(&[]);
    let (machine, cpu) = (&mut machine, &mut cpu);
    // Three levels, no more to say; PTEST marks nothing.
    assert_eq!(tested(machine, cpu, 1, 0x0000_3000, true), (3, C + 12));
    assert_eq!(machine.long(C + 12), 0x3001);
    // Protected at the bottom, and then at the top, where M is still set in the page.
    machine.put_long(C + 12, 0x3005);
    machine.put_long(A + 4, B | 6);
    machine.put_long(C + 16, 0x4011);
    assert_eq!(tested(machine, cpu, 5, 0x3000, false).0, 0x0803);
    assert_eq!(tested(machine, cpu, 5, 0x0100_4000, false).0, 0x0A03);
    assert_eq!(reached(machine, cpu, 5, 0x3004, false), Some(0x3004));
    assert_eq!(reached(machine, cpu, 5, 0x3004, true), None);
    assert_eq!(reached(machine, cpu, 5, 0x0100_4004, true), None);
    assert_eq!(machine.long(C + 12), 0x300D, "never M");
    // Not there, at either level.
    machine.put_long(C + 20, 0xFFFF_FFFC);
    machine.put_long(A + 8, 0);
    assert_eq!(tested(machine, cpu, 1, 0x5000, false), (0x0403, C + 20));
    assert_eq!(tested(machine, cpu, 1, 0x0200_0000, false), (0x0401, A + 8));
    assert_eq!(reached(machine, cpu, 1, 0x5000, false), None);
    assert_eq!(machine.long(C + 20), 0xFFFF_FFFC, "it's left alone");
    // An early termination: 16M at $20 0000 more than its place, one entry for each page.
    machine.put_long(A + 12, 0x0020_0001);
    assert_eq!(tested(machine, cpu, 1, 0x0312_3456, false), (1, A + 12));
    assert_eq!(reached(machine, cpu, 1, 0x0312_3456, false), Some(0x0032_3456));
    // Indirect: the page's descriptor is somewhere else, and only it is marked.
    machine.put_long(C + 24, 0xD000 | 2);
    machine.put_long(0xD000, 0x6_6001);
    assert_eq!(tested(machine, cpu, 1, 0x6000, false), (4, 0xD000));
    assert_eq!(reached(machine, cpu, 1, 0x6010, true), Some(0x6_6010));
    assert_eq!((machine.long(C + 24), machine.long(0xD000)), (0xD002, 0x6_6019));
    // One that points to another isn't a page.
    machine.put_long(C + 28, 0xD004 | 2);
    machine.put_long(0xD004, 0xD002);
    assert_eq!(tested(machine, cpu, 1, 0x7000, false).0, 0x0404);
    // Nothing answers where the tables should be.
    machine.missing = 0xE000..0xF000;
    machine.put_long(A + 16, 0xE002);
    assert_eq!(tested(machine, cpu, 1, 0x0400_0000, false).0, 0x8402);
    assert_eq!(reached(machine, cpu, 1, 0x0400_0000, false), None);
    // PTEST can stop sooner.
    machine.put(0x1900, &[0xF010, 0x8B31]);
    (cpu.state.pc, cpu.state.r[8]) = (0x1900, 0x3000);
    cpu.step(machine);
    assert_eq!((cpu.state.mmu.mmusr, cpu.state.r[9]), (2, B));
}

#[test]
fn long_descriptors() {
    let (mut machine, mut cpu) = mapped(&[]);
    let (machine, cpu) = (&mut machine, &mut cpu);
    // The top table's entries 0 and 1 are long, and so is what they point to.
    cpu.state.mmu.crp = 0x0001_0003_0000_0000 | 0xD000;
    let long = |machine: &mut Machine, at: u32, first: u32, second: u32| {
        machine.put_long(at, first);
        machine.put_long(at + 4, second);
    };
    // Entry 0: the supervisor's, with a table of short ones that has 2 entries at most.
    long(machine, 0xD000, 0x0001_FD02, B);
    // Entry 1: a page that goes on for 16M less what's below its lower limit.
    long(machine, 0xD008, 0x8010_FC41, 0x0040_0000);
    assert_eq!(tested(machine, cpu, 5, 0x0001_3000, false), (3, C + 12));
    assert_eq!(tested(machine, cpu, 1, 0x0001_3000, false).0, 0x2003);
    assert_eq!(tested(machine, cpu, 5, 0x0002_3000, false).0, 0x4401);
    machine.put_long(0xD000, 0x0001_FD02);
    assert_eq!(reached(machine, cpu, 1, 0x3000, true), None);
    assert_eq!((machine.long(0xD000), machine.long(C + 12)), (0x0001_FD02, 0x3001), "a user's search marks nothing of the supervisor's");
    assert_eq!(reached(machine, cpu, 5, 0x3000, true), Some(0x3000));
    assert_eq!((machine.long(0xD000), machine.long(C + 12)), (0x0001_FD0A, 0x3019));
    assert_eq!(reached(machine, cpu, 5, 0x0110_0000, false), Some(0x0050_0000));
    assert_eq!(cpu.translate(machine, 0x0110_0000, 5, false), Ok((0x0050_0000, true)), "not to be cached");
    assert_eq!(reached(machine, cpu, 5, 0x010F_FFFF, false), None);
    assert_eq!(tested(machine, cpu, 5, 0x010F_FFFF, false).0, 0x4401);
    // The root pointer's own limit.
    assert_eq!(tested(machine, cpu, 5, 0x0200_0000, false).0, 0x4400);
}

#[test]
fn roots() {
    let (mut machine, mut cpu) = mapped(&[]);
    let (machine, cpu) = (&mut machine, &mut cpu);
    // The supervisor's root is a page: everything's a fixed way off.
    cpu.state.mmu.srp = 0x7FFF_0001_0010_0000;
    assert_eq!(reached(machine, cpu, 5, 0x1234_5678, false), Some(0x5678));
    cpu.state.mmu.tc |= 1 << 25;
    cpu.state.atc = Atc::default();
    assert_eq!(reached(machine, cpu, 5, 0x1234_5678, true), Some(0x1244_5678));
    assert_eq!(reached(machine, cpu, 1, 0x1234_5678, true), Some(0x5678));
    // The first table by function code, whatever the root's limit: the user's data has A, and its program nothing.
    cpu.state.mmu.tc |= 1 << 24;
    cpu.state.mmu.crp = 2 << 32 | 0xD000;
    cpu.state.atc = Atc::default();
    machine.put_long(0xD004, A | 2);
    assert_eq!(reached(machine, cpu, 1, 0x1234_5678, false), Some(0x5678));
    assert_eq!(reached(machine, cpu, 2, 0x1234_5678, false), None);
    // CPU space is never translated.
    assert_eq!(reached(machine, cpu, 7, 0x1234_5678, false), Some(0x1234_5678));
}

#[test]
fn transparent_blocks() {
    let (mut machine, mut cpu) = mapped(&[]);
    let (machine, cpu) = (&mut machine, &mut cpu);
    // $40 to $43 for reads of the supervisor's data, not cached; $80 for the user, either way.
    cpu.state.mmu.tt = [0x4003_8650, 0x8000_8110 | 2 | 1];
    cpu.mmu_changed();
    let mut now = |cpu: &mut Cpu, function, address, write| cpu.translate(machine, address, function, write);
    assert_eq!(now(cpu, 5, 0x4312_3456, false), Ok((0x4312_3456, true)));
    assert_eq!(now(cpu, 5, 0x4312_3456, true), Ok((0x3456, false)));
    assert_eq!(now(cpu, 1, 0x4312_3456, false), Ok((0x3456, false)));
    assert_eq!(now(cpu, 5, 0x4412_3456, false), Ok((0x3456, false)));
    for function in [0, 1, 2, 3] {
        assert_eq!(now(cpu, function, 0x8000_0000, true), Ok((0x8000_0000, false)));
    }
    // Half of a read-modify-write only when it's for both.
    cpu.locked = true;
    assert_eq!(now(cpu, 5, 0x4312_3456, false), Ok((0x3456, false)));
    assert_eq!(now(cpu, 1, 0x8000_0000, false), Ok((0x8000_0000, false)));
    cpu.locked = false;
    // They work with the tables turned off.
    cpu.state.mmu.tc = 0;
    cpu.mmu_changed();
    assert!(cpu.state.translating);
    assert_eq!(now(cpu, 5, 0x4312_3456, false), Ok((0x4312_3456, true)));
    assert_eq!(now(cpu, 5, 0x4412_3456, false), Ok((0x4412_3456, false)));
}

#[test]
fn registers_and_what_loading_them_does() {
    for (word, wrote, read) in [
        (0x4000u16, vec![0x7F00_1234u32], vec![0x0300_1234u32]),
        (0x4800, vec![0xFFFF_FFFF, 0xFFFF_FFFF], vec![0xFFFF_0003, 0xFFFF_FFF0]),
        (0x4C00, vec![0x7FFF_0002, 0x0001_2345], vec![0x7FFF_0002, 0x0001_2340]),
        (0x0800, vec![0x1234_7FFF], vec![0x1234_0777]),
        (0x0C00, vec![0x1234_7000], vec![0x1234_0000]),
    ] {
        let mut machine = Machine::new();
        let mut cpu = at_start(&mut machine, &[0xF010, word, 0xF011, word | 0x200]);
        cpu.state.model = Model::M68030;
        for (n, long) in wrote.iter().enumerate() {
            machine.put_long(0x2000 + n as u32 * 4, *long);
        }
        cpu.step(&mut machine);
        cpu.step(&mut machine);
        assert_eq!(cpu.state.pc, 0x1008, "{word:04X}");
        assert_eq!((0..read.len()).map(|n| machine.long(0x2100 + n as u32 * 4)).collect::<Vec<_>>(), read, "{word:04X}");
    }
    // The configuration exception, after the register is loaded: fields that don't add up, a page size there isn't,
    // a root of no type. The frame has the next instruction's address and its own.
    for (word, long, held) in [(0x4000, 0x80C0_8830, 0x00C0_8830), (0x4000, 0x8070_FA00, 0x0070_FA00), (0x4C00, 0x7FFF_0000, 0x7FFF_0000)] {
        let (machine, state) = one(&[0xF010, word], |machine, state| {
            state.model = Model::M68030;
            machine.put_long(0x2000, long);
        });
        assert_eq!((state.pc, state.r[15], state.translating), (handler(56), 0x8FF4, false));
        assert_eq!(frame(&machine, 0x8FF4), (0x2700, 0x1004, 0x20E0, 0x1000));
        assert_eq!(if word == 0x4000 { state.mmu.tc } else { (state.mmu.crp >> 32) as u32 }, held);
    }
    // In user mode it's a privilege violation, and what the 68851 alone has is line F.
    let as_030 = |_: &mut Machine, state: &mut State| state.model = Model::M68030;
    let by_user = |machine: &mut Machine, state: &mut State| {
        as_030(machine, state);
        state.set_sr(0);
    };
    assert_eq!(one(&[0xF010, 0x4000], by_user).1.pc, handler(8));
    for words in [[0xF010, 0x5000], [0xF000, 0x3400], [0xF018, 0x4000], [0xF010, 0x8111], [0xF010, 0x2018 | 0x20]] {
        assert_eq!(one(&words, as_030).1.pc, handler(11), "{words:04X?}");
    }
}

#[test]
fn flushing_and_loading() {
    let run = |cpu: &mut Cpu, machine: &mut Machine, words: &[u16], address: u32| {
        machine.put(0x1800, words);
        (cpu.state.pc, cpu.state.r[8], cpu.state.held_key) = (0x1800, address, 0);
        cpu.step(machine);
        assert_eq!(cpu.state.pc, 0x1804);
    };
    // PTEST with level 0 says what's remembered.
    let known = |cpu: &mut Cpu, machine: &mut Machine, function: u16, address: u32| {
        run(cpu, machine, &[0xF010, 0x8210 | function], address);
        cpu.state.mmu.mmusr
    };
    let (mut machine, mut cpu) = mapped(&[]);
    let (machine, cpu) = (&mut machine, &mut cpu);
    assert_eq!(known(cpu, machine, 1, 0x3000), 0x0400);
    // PLOADR and PLOADW, which mark the page's descriptor as an access would.
    run(cpu, machine, &[0xF010, 0x2211], 0x3000);
    assert_eq!((known(cpu, machine, 1, 0x3FFF), machine.long(C + 12)), (0, 0x3009));
    run(cpu, machine, &[0xF010, 0x2011], 0x3000);
    assert_eq!((known(cpu, machine, 1, 0x3FFF), machine.long(C + 12)), (0x0200, 0x3019));
    // A page that isn't there is remembered as a fault, until it's flushed.
    machine.put_long(C + 16, 0);
    assert_eq!(reached(machine, cpu, 1, 0x4000, false), None);
    machine.put_long(C + 16, 0x4001);
    assert_eq!((reached(machine, cpu, 1, 0x4000, false), known(cpu, machine, 1, 0x4000)), (None, 0x8400));
    // PFLUSH #1,#7,(A0): not the supervisor's, and not another page.
    assert_eq!(reached(machine, cpu, 5, 0x4000, false), Some(0x4000));
    run(cpu, machine, &[0xF010, 0x38F1], 0x4000);
    assert_eq!([1, 5].map(|code| known(cpu, machine, code, 0x4000)), [0x0400, 0]);
    assert_eq!((known(cpu, machine, 1, 0x3000), reached(machine, cpu, 1, 0x4000, false)), (0x0200, Some(0x4000)));
    // PFLUSH #0,#4: all the user's. Then all of them.
    run(cpu, machine, &[0xF000, 0x3090], 0);
    assert_eq!([(1, 0x3000), (1, 0x4000), (5, 0x4000)].map(|(code, at)| known(cpu, machine, code, at)), [0x0400, 0x0400, 0]);
    run(cpu, machine, &[0xF000, 0x2400], 0);
    assert!(cpu.state.atc.is_empty());
    // It holds 22 and no more, and one that's used all the time stays.
    for page in 0..60 {
        reached(machine, cpu, 1, page << 12, false);
        reached(machine, cpu, 1, 0x3000, false);
        assert_eq!(cpu.state.atc.len(), 22.min(page as usize + if page < 3 { 2 } else { 1 }));
        machine.seen.clear();
        assert_eq!(reached(machine, cpu, 1, 0x3000, false), Some(0x3000));
        assert_eq!(searched(machine).0, vec![], "{page}");
    }
    // PMOVEFD leaves them, and PMOVE doesn't.
    machine.put_long(0x2000, TC);
    run(cpu, machine, &[0xF010, 0x4100], 0x2000);
    assert_eq!(cpu.state.atc.len(), 22);
    run(cpu, machine, &[0xF010, 0x4000], 0x2000);
    assert!(cpu.state.atc.is_empty());
}

#[test]
fn pages_not_to_be_cached_are_not() {
    for (inhibit, reads) in [(0, 1), (0x40, 2)] {
        // MOVE.B (A0),D0; MOVE.B 1(A0),D1.
        let (mut machine, mut cpu) = mapped(&[0x1010, 0x1228, 1]);
        cpu.state.set_cacr(ENABLE_DATA | WRITE_ALLOCATE);
        machine.put_long(C + 8, 0x7_0001 | inhibit);
        machine.put(0x7_0000, &[0x1234]);
        cpu.step(&mut machine);
        cpu.step(&mut machine);
        assert_eq!((cpu.state.r[0], cpu.state.r[1]), (0x12, 0x34));
        assert_eq!(machine.seen.iter().filter(|(_, _, _, at)| at >> 12 == 0x70).count(), reads);
    }
}

/// Random instructions with none of their pages in memory: each fault's handler brings one in, and returns. What's
/// left is to be what the same instruction leaves with no MMU.
#[test]
fn instructions_start_again_when_their_page_is_brought_in() {
    let mut random = 0x1234_5678_9ABC_DEF1u64;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    };
    // Where each page of the 64K is really. The tables and the program are as `mapped` has them, but higher up.
    let place = |at: u32| (at >> 12 & 15 ^ 5) << 12 | at & 0xFFF | 0x2_0000;
    let (mut faults, mut ran, mut wrong) = (0, 0, Vec::new());
    let mut plain = Machine { wrap: 0xFFFF, ..Machine::new() };
    for at in (0..0x1_0000).step_by(4) {
        plain.put_long(at, next());
    }
    let (mut paged, base) = mapped(&[]);
    for round in 0..60_000 {
        let op = next() as u16;
        // Not the MMU's, MOVEC, STOP or RESET.
        if op & 0xFE00 == 0xF000 || matches!(op, 0x4E7A | 0x4E7B | 0x4E72 | 0x4E70) {
            continue;
        }
        // The vectors, and RTE for the bus error's handler, which the last one may have written over.
        for vector in 0..=255 {
            plain.put_long(u32::from(vector) * 4, handler(vector));
        }
        plain.put(handler(2), &[0x4E73]);
        let at = 0x8000 + (next() & 0xFFE);
        plain.put(at, &[op]);
        for n in 1..6 {
            plain.put(at + n * 2, &[next() as u16 & if round % 4 != 0 { 0xFFFE } else { 0xFFFF }]);
        }
        let supervisor = next() & 1 != 0;
        let mut state = State { sr: if supervisor { S | 0x700 } else { 0 } | next() as u16 & 31, pc: at, sfc: 1, dfc: 1, ..base.state.clone() };
        for register in &mut state.r {
            *register = next() & !u32::from(round % 4 != 0);
            if next() & 3 == 0 {
                *register &= 0xFF;
            }
        }
        // The supervisor's stack is always there, with the vectors and the handlers.
        let stack = 0xF800;
        if supervisor {
            state.r[15] = stack;
        } else {
            state.isp = stack;
        }
        // They have the same memory after each round but for the program and the stack.
        let all = (0..if round == 0 { 0x1_0000 } else { 0 }).step_by(4);
        for at in all.chain((0xF600..stack).step_by(4)).chain((0..0x400).step_by(4)).chain([handler(2)]).chain((at & !3..at + 12).step_by(4)) {
            paged.put_long(place(at), plain.long(at));
        }
        for page in 0..16 {
            paged.put_long(C + page * 4, 0);
        }
        for page in [0, 4, 15] {
            paged.put_long(C + page * 4, place(page << 12) | 1);
        }
        let mut without = Cpu::new(State { translating: false, model: Model::Ec030, ..state.clone() });
        without.step(&mut plain);
        let mut with = Cpu::new(state);
        with.step(&mut paged);
        let mut tries = 0;
        while with.state.pc == handler(2) {
            tries += 1;
            if tries == 20 {
                break;
            }
            let sp = place(with.state.r[15]);
            let status = paged.word(sp + 10);
            let missing = paged.long(sp + if status & 0x100 != 0 { 16 } else { 36 }) >> 12 & 15;
            if paged.long(C + missing * 4) != 0 {
                wrong.push(format!("{op:04X} faulted on page {missing:X}, that's there: {status:04X}"));
                break;
            }
            paged.put_long(C + missing * 4, place(missing << 12) | 1);
            with.state.atc = Atc::default();
            // The RTE, and then the instruction again.
            with.step(&mut paged);
            with.step(&mut paged);
        }
        faults += tries;
        ran += 1;
        let of = |state: &State| (state.r, state.sr, state.pc, state.user_sp(), state.interrupt_sp(), state.master_sp());
        let mut same = of(&with.state) == of(&without.state) && with.state.halted == without.state.halted;
        // The memory too, but for what the faults' own frames left below the stack.
        let wrote = |machine: &Machine| machine.seen.iter().filter(|(write, ..)| *write).map(|seen| seen.3).collect::<Vec<_>>();
        let behind = wrote(&paged).into_iter().filter(|at| at >> 16 == 2).map(place).map(|at| at & 0xFFFF);
        for at in wrote(&plain).into_iter().map(|at| at & 0xFFFF).chain(behind).filter(|at| !(0xF600..stack).contains(at)) {
            same &= paged.long(place(at & !3)) == plain.long(at & !3);
        }
        // One that reads below the stack finds the faults' frames there, as it would on the chip.
        let below = plain.seen.iter().any(|&(write, _, _, at)| !write && (0xF600..stack).contains(&(at & 0xFFFF)));
        if !same || below {
            if !below {
                wrong.push(format!("{op:04X} after {tries} faults: {:X?}, not {:X?}", of(&with.state), of(&without.state)));
            }
            for at in (0..0x1_0000).step_by(4) {
                paged.put_long(place(at), plain.long(at));
            }
        }
        plain.seen.clear();
        paged.seen.clear();
    }
    println!("{ran} instructions, {faults} faults");
    assert!(wrong.is_empty(), "{} went wrong, such as:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n"));
    assert!(ran > 50_000 && faults > 50_000);
}

/// A debugger's way to an address changes nothing: no page is remembered and no descriptor marked.
#[test]
fn an_address_is_looked_up_without_a_trace() {
    let (mut machine, mut cpu) = mapped(&[]);
    machine.put_long(C + 5 * 4, 0x7_0001);
    machine.put_long(C + 6 * 4, 0);
    machine.seen.clear();
    let found = |cpu: &Cpu, address| cpu.look_up(address, |at| machine.long(at));
    assert_eq!((found(&cpu, 0x1234_5678), found(&cpu, 0x1234_6678)), (Some(0x7_0678), None));
    assert_eq!((cpu.state.atc.len(), machine.long(C + 20), machine.seen.len()), (0, 0x7_0001, 0));
    cpu.state.mmu.tc = 0;
    cpu.mmu_changed();
    assert_eq!(found(&cpu, 0x1234_6678), Some(0x1234_6678));
}

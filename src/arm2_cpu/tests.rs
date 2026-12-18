use super::*;
use std::path::Path;

/// Memory with nothing in the way: 64K from 0, an abort for everything from 8000 to 9000 hex, and a count of cycles.
struct Plain {
    memory: Vec<u8>,
    s: u32,
    n: u32,
    i: u32,
    irq: bool,
    fiq: bool,
    /// The last access's rights: whether it was made as user mode's.
    user: bool,
}

impl Plain {
    fn count(&mut self, sequential: bool) {
        if sequential { self.s += 1 } else { self.n += 1 }
    }

    fn word(&self, address: u32) -> u32 {
        let at = (address & !3) as usize;
        u32::from_le_bytes(self.memory[at..at + 4].try_into().unwrap())
    }

    fn set_word(&mut self, address: u32, value: u32) {
        self.memory[address as usize..address as usize + 4].copy_from_slice(&value.to_le_bytes());
    }
}

fn aborts(address: u32) -> bool {
    (0x8000..0x9000).contains(&address)
}

impl Bus for Plain {
    fn fetch(&mut self, address: u32, sequential: bool, _user: bool) -> Option<u32> {
        self.count(sequential);
        (!aborts(address)).then(|| self.word(address & 0xFFFF))
    }

    fn load(&mut self, address: u32, byte: bool, sequential: bool, user: bool) -> Option<u32> {
        self.count(sequential);
        self.user = user;
        (!aborts(address)).then(|| if byte { u32::from(self.memory[(address & 0xFFFF) as usize]) } else { self.word(address & 0xFFFF) })
    }

    fn store(&mut self, address: u32, value: u32, byte: bool, sequential: bool, user: bool) -> bool {
        self.count(sequential);
        self.user = user;
        if aborts(address) {
            return false;
        }
        if byte {
            self.memory[(address & 0xFFFF) as usize] = value as u8;
        } else {
            self.set_word(address & 0xFFFC, value);
        }
        true
    }

    fn internal(&mut self, cycles: u32) {
        self.i += cycles;
    }

    fn irq(&self) -> bool {
        self.irq
    }

    fn fiq(&self) -> bool {
        self.fiq
    }
}

/// Where the tests' programs go.
const HERE: u32 = 0x1000;

fn machine(source: &str) -> (Arm2, Plain) {
    let source = format!(" org &{HERE:X}\n{source}\n");
    let assembly = crate::asm::assemble(&crate::asm::arm::Arm, Path::new("test.s"), &source, &|_| Err("no files".into()));
    assert!(assembly.ok(), "{source}: {:?}", assembly.problems);
    let code = assembly.image(i64::from(HERE), assembly.highest().unwrap());
    let mut memory = vec![0; 0x1_0000];
    memory[HERE as usize..HERE as usize + code.len()].copy_from_slice(&code);
    let mut bus = Plain { memory, s: 0, n: 0, i: 0, irq: false, fiq: false, user: false };
    let mut cpu = Arm2::default();
    cpu.jump(HERE);
    // The pipeline is filled first, so what's counted is the program's own cycles.
    cpu.refill(&mut bus);
    (bus.s, bus.n) = (0, 0);
    (cpu, bus)
}

/// Runs a program's instructions, as many as it has lines of them.
fn run(source: &str, set: impl Fn(&mut Arm2, &mut Plain)) -> (Arm2, Plain) {
    let (mut cpu, mut bus) = machine(source);
    set(&mut cpu, &mut bus);
    for _ in source.lines().filter(|l| !l.trim().is_empty()) {
        cpu.step(&mut bus);
    }
    (cpu, bus)
}

/// A made-up but steady run of numbers, with the awkward ones often among them.
struct Numbers(u32);

impl Numbers {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        match self.0 & 0x700 {
            0 => [0, 1, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF, 31, 32, 33][(self.0 & 7) as usize],
            _ => self.0,
        }
    }
}

/// A shift worked out a bit at a time, as a check on the ones above.
fn slow_shift(mut value: u32, kind: &str, amount: u32, mut carry: bool) -> (u32, bool) {
    for _ in 0..amount {
        (value, carry) = match kind {
            "lsl" => (value << 1, value >> 31 != 0),
            "lsr" => (value >> 1, value & 1 != 0),
            "asr" => ((value >> 1) | (value & N), value & 1 != 0),
            "ror" => (value.rotate_right(1), value & 1 != 0),
            _ => ((value >> 1) | (u32::from(carry) << 31), value & 1 != 0),
        };
    }
    (value, carry)
}

#[test]
fn data_processing_agrees_with_sums_done_the_long_way() {
    let mut numbers = Numbers(0x1234_5679);
    for op in crate::asm::arm::DATA {
        for kind in ["lsl", "lsr", "asr", "ror", "rrx"] {
            for by_register in [false, true] {
                if by_register && kind == "rrx" {
                    continue;
                }
                let compares = matches!(op, "tst" | "teq" | "cmp" | "cmn");
                for _ in 0..40 {
                    let (a, b, amount, flags) = (numbers.next(), numbers.next(), numbers.next(), numbers.next() & (C | V | N | Z));
                    let amount = match (kind, by_register) {
                        ("rrx", _) => 1,
                        (_, true) => amount & 0xFF,
                        ("lsl", _) => amount & 31,
                        ("ror", _) => (amount & 31).max(1),
                        _ => (amount & 31) + 1,
                    };
                    let shift = if kind == "rrx" { "rrx".into() } else if by_register { format!("{kind} r3") } else { format!("{kind} #{amount}") };
                    let line = match op {
                        "mov" | "mvn" => format!(" {op}s r0,r2,{shift}"),
                        _ if compares => format!(" {op} r1,r2,{shift}"),
                        _ => format!(" {op}s r0,r1,r2,{shift}"),
                    };
                    let (cpu, _) = run(&line, |cpu, _| {
                        (cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3]) = (0xDEAD, a, b, amount);
                        cpu.psr |= flags;
                    });
                    let carry = flags & C != 0;
                    let (second, shifted_out) = slow_shift(b, kind, amount, carry);
                    // The sums in 64 bits, where the carry and the overflow can simply be seen.
                    let sum = |x: u32, y: u32, c: bool| {
                        let wide = u64::from(x) + u64::from(y) + u64::from(c);
                        let signed = i64::from(x as i32) + i64::from(y as i32) + i64::from(c);
                        (wide as u32, wide >> 32 != 0, i64::from(signed as i32) != signed)
                    };
                    let logic = |v: u32| (v, shifted_out, flags & V != 0);
                    let (result, c, v) = match op {
                        "and" | "tst" => logic(a & second),
                        "eor" | "teq" => logic(a ^ second),
                        "orr" => logic(a | second),
                        "bic" => logic(a & !second),
                        "mov" => logic(second),
                        "mvn" => logic(!second),
                        "add" | "cmn" => sum(a, second, false),
                        "adc" => sum(a, second, carry),
                        "sub" | "cmp" => sum(a, !second, true),
                        "sbc" => sum(a, !second, carry),
                        "rsb" => sum(second, !a, true),
                        _ => sum(second, !a, carry),
                    };
                    assert_eq!(cpu.r[0], if compares { 0xDEAD } else { result }, "{line} of {a:X} {b:X} by {amount}");
                    let want = (result & N) | if result == 0 { Z } else { 0 } | if c { C } else { 0 } | if v { V } else { 0 };
                    assert_eq!(cpu.psr & (N | Z | C | V), want, "{line}'s flags, of {a:X} {b:X} by {amount}");
                    assert_eq!(cpu.mode(), SVC);
                }
            }
        }
    }
}

#[test]
fn every_condition_follows_the_flags() {
    for (cond, name) in crate::asm::arm::CONDITIONS.iter().enumerate() {
        for flags in 0..16u32 {
            let (cpu, bus) = run(&format!(" mov{name} r0,#1"), |cpu, _| cpu.psr |= flags << 28);
            let (n, z, c, v) = (flags & 8 != 0, flags & 4 != 0, flags & 2 != 0, flags & 1 != 0);
            let pairs = [z, c, n, v, c && !z, n == v, n == v && !z, true];
            assert_eq!(cpu.r[0] == 1, pairs[cond / 2] ^ (cond % 2 != 0), "{name} with flags {flags:04b}");
            assert_eq!((bus.s, bus.n, bus.i), (1, 0, 0), "whether or not it runs");
        }
    }
}

#[test]
fn multiplying_agrees_with_adding_up() {
    let mut numbers = Numbers(77);
    for _ in 0..500 {
        let (a, b, c) = (numbers.next(), numbers.next(), numbers.next());
        let (cpu, bus) = run(" mlas r0,r1,r2,r3\n mul r4,r1,r2", |cpu, _| (cpu.r[1], cpu.r[2], cpu.r[3]) = (a, b, c));
        let slowly = (0..32).filter(|bit| b & (1 << bit) != 0).fold(0u32, |sum, bit| sum.wrapping_add(a << bit));
        assert_eq!((cpu.r[0], cpu.r[4]), (slowly.wrapping_add(c), slowly), "{a:X} by {b:X}");
        assert_eq!(cpu.psr & N, cpu.r[0] & N);
        assert_eq!(cpu.psr & Z != 0, cpu.r[0] == 0);
        // The cycles, from the data sheet's ranges.
        let m = (2..16).find(|m| b < 1 << (2 * m - 1)).unwrap_or(16);
        assert_eq!(bus.i, if b < 2 { 2 } else { 2 * m }, "{b:X}");
    }
    // Into the register it's multiplying: nothing, as the data sheet warns.
    let (cpu, _) = run(" dcd &E0010291", |cpu, _| (cpu.r[1], cpu.r[2]) = (5, 7));
    assert_eq!(cpu.r[1], 0);
}

#[test]
fn r15_is_read_and_written_as_the_data_sheet_says() {
    // As the first operand it's the address alone, eight on; as the second, with the status; and twelve on when a
    // register holds the shift.
    let psr = SVC | I | F | C;
    let (cpu, _) = run(" mov r0,pc\n add r1,pc,#0\n mov r2,pc,lsl r5\n add r3,pc,r6,lsl r5", |cpu, _| {
        cpu.psr |= C;
        cpu.r[5] = 0;
        cpu.r[6] = 0;
    });
    assert_eq!(cpu.r[0], (HERE + 8) | psr);
    assert_eq!(cpu.r[1], HERE + 4 + 8);
    assert_eq!(cpu.r[2], (HERE + 8 + 12) | psr);
    assert_eq!(cpu.r[3], HERE + 12 + 12);
    // Written without S the status stays; with it, it changes too.
    let (cpu, _) = run(" mov pc,r0", |cpu, _| cpu.r[0] = 0xF000_2000);
    assert_eq!((cpu.pc, cpu.psr), (0x2000, SVC | I | F));
    let (cpu, _) = run(" movs pc,r0", |cpu, _| cpu.r[0] = 0xF000_2000);
    assert_eq!((cpu.pc, cpu.psr), (0x2000, 0xF000_0000));
    // In user mode only the flags can be written.
    let (cpu, _) = run(" teqp pc,#0\n teqp pc,#&FC000003", |_, _| {});
    assert_eq!(cpu.psr, 0xF000_0000);
    // BL keeps the status as well as the address after it.
    let (cpu, _) = run(" bl &2000", |cpu, _| cpu.psr |= Z);
    assert_eq!((cpu.pc, cpu.r[14]), (0x2000, (HERE + 4) | SVC | I | F | Z));
    // Stored, it's twelve on.
    let (_, bus) = run(" str pc,[r0]\n stmia r1,{r2,pc}", |cpu, _| (cpu.r[0], cpu.r[1]) = (0x3000, 0x3010));
    assert_eq!(bus.word(0x3000), (HERE + 12) | SVC | I | F);
    assert_eq!(bus.word(0x3014), (HERE + 16) | SVC | I | F);
    // Loaded alone it's the address only.
    let (cpu, _) = run(" ldr pc,[r0]", |cpu, bus| {
        cpu.r[0] = 0x3000;
        bus.set_word(0x3000, 0xF000_2003);
    });
    assert_eq!((cpu.pc, cpu.psr), (0x2000, SVC | I | F));
}

#[test]
fn each_mode_has_its_own_registers() {
    let fill = |base: u32| (8..15).map(|n| format!(" mov r{n},#{}\n", base + n)).collect::<String>();
    let source = format!("{} teqp pc,#&0C000002\n mov r0,r0\n mov r13,#213\n mov r14,#214\n teqp pc,#&0C000001\n mov r0,r0\n{} teqp pc,#&0C000000\n mov r0,r0\n mov r13,#13\n mov r14,#14", fill(40), fill(100));
    let (mut cpu, _) = run(&source, |_, _| {});
    assert_eq!(cpu.mode(), USER);
    assert_eq!(cpu.r[8..15], [48, 49, 50, 51, 52, 13, 14]);
    assert_eq!((8..15).map(|n| cpu.banked(FIQ, n)).collect::<Vec<_>>(), (108..115).collect::<Vec<_>>());
    assert_eq!((cpu.banked(IRQ, 13), cpu.banked(IRQ, 14), cpu.banked(IRQ, 12)), (213, 214, 52));
    assert_eq!((cpu.banked(SVC, 13), cpu.banked(SVC, 14)), (53, 54));
    for mode in [FIQ, SVC, IRQ, FIQ, USER, IRQ, SVC] {
        cpu.enter_mode(mode);
        for n in 8..15 {
            assert_eq!(cpu.r[n], cpu.banked(mode, n));
        }
        assert_eq!((cpu.banked(USER, 8), cpu.banked(USER, 13)), (48, 13), "seen from mode {mode}");
        assert_eq!((cpu.banked(FIQ, 8), cpu.banked(SVC, 13), cpu.banked(IRQ, 13)), (108, 53, 213), "seen from mode {mode}");
    }
}

#[test]
fn words_off_their_boundary_come_rotated() {
    for offset in 0..4u32 {
        let (cpu, bus) = run(" ldr r0,[r1]\n ldrb r2,[r1]\n str r3,[r4]\n strb r3,[r5]", |cpu, bus| {
            bus.set_word(0x3000, 0x4433_2211);
            (cpu.r[1], cpu.r[3], cpu.r[4], cpu.r[5]) = (0x3000 + offset, 0xAABB_CCDD, 0x3010 + offset, 0x3020 + offset);
        });
        assert_eq!(cpu.r[0], 0x4433_2211u32.rotate_right(offset * 8));
        assert_eq!(cpu.r[2], 0x11 * (offset + 1));
        assert_eq!(bus.word(0x3010), 0xAABB_CCDD, "a store isn't rotated");
        assert_eq!(bus.word(0x3020), 0xDD << (offset * 8));
    }
}

#[test]
fn single_transfers_move_their_base_as_asked() {
    for (line, address, after) in [
        ("[r1,#8]", 0x3008, 0x3000),
        ("[r1,#-8]!", 0x2FF8, 0x2FF8),
        ("[r1],#12", 0x3000, 0x300C),
        ("[r1,r2,lsl #2]!", 0x3010, 0x3010),
        ("[r1],-r2", 0x3000, 0x2FFC),
    ] {
        let set = |cpu: &mut Arm2, bus: &mut Plain| {
            (cpu.r[0], cpu.r[1], cpu.r[2]) = (99, 0x3000, 4);
            bus.set_word(address, 1234);
        };
        let (cpu, _) = run(&format!(" ldr r0,{line}"), set);
        assert_eq!((cpu.r[0], cpu.r[1]), (1234, after), "ldr {line}");
        let (cpu, bus) = run(&format!(" str r0,{line}"), set);
        assert_eq!((bus.word(address), cpu.r[1]), (99, after), "str {line}");
    }
    // Loaded into its own base, what's loaded wins; stored from it, the base goes out as it was.
    let (cpu, _) = run(" ldr r1,[r1],#4", |cpu, bus| {
        cpu.r[1] = 0x3000;
        bus.set_word(0x3000, 7);
    });
    assert_eq!(cpu.r[1], 7);
    let (_, bus) = run(" str r1,[r1,#4]!", |cpu, _| cpu.r[1] = 0x3000);
    assert_eq!(bus.word(0x3004), 0x3000);
    // T makes the access user mode's.
    let (_, bus) = run(" ldrt r0,[r1],#4", |cpu, _| cpu.r[1] = 0x3000);
    assert!(bus.user);
    let (_, bus) = run(" ldr r0,[r1],#4", |cpu, _| cpu.r[1] = 0x3000);
    assert!(!bus.user);
}

#[test]
fn block_transfers_go_lowest_register_lowest_address_all_four_ways() {
    for (way, first, after) in [("ia", 0x3000, 0x300C), ("ib", 0x3004, 0x300C), ("da", 0x2FF8, 0x2FF4), ("db", 0x2FF4, 0x2FF4)] {
        let (cpu, bus) = run(&format!(" stm{way} r9!,{{r1,r3,r5}}"), |cpu, _| (cpu.r[1], cpu.r[3], cpu.r[5], cpu.r[9]) = (1, 3, 5, 0x3000));
        assert_eq!([bus.word(first), bus.word(first + 4), bus.word(first + 8), cpu.r[9]], [1, 3, 5, after], "stm{way}");
        let (cpu, _) = run(&format!(" ldm{way} r9!,{{r1,r3,r5}}"), |cpu, bus| {
            cpu.r[9] = 0x3000;
            for n in 0..3 {
                bus.set_word(first + n * 4, 100 + n);
            }
        });
        assert_eq!([cpu.r[1], cpu.r[3], cpu.r[5], cpu.r[9]], [100, 101, 102, after], "ldm{way}");
    }
    // The base in the list: stored as it was when it's first, as it will be when it isn't, and kept if it's loaded.
    let (_, bus) = run(" stmia r1!,{r1,r2}\n stmia r4!,{r3,r4}", |cpu, _| (cpu.r[1], cpu.r[4]) = (0x3000, 0x3010));
    assert_eq!((bus.word(0x3000), bus.word(0x3014)), (0x3000, 0x3018));
    let (cpu, _) = run(" ldmia r1!,{r0,r1}", |cpu, bus| {
        cpu.r[1] = 0x3000;
        bus.set_word(0x3004, 55);
    });
    assert_eq!(cpu.r[1], 55);
}

#[test]
fn the_hat_is_the_user_bank_or_the_status() {
    let (cpu, bus) = run(" stmia r0,{r12,r13,r14}^\n ldmia r1,{r13,r14}^", |cpu, bus| {
        cpu.user_bank[5..].copy_from_slice(&[13, 14]);
        (cpu.r[0], cpu.r[1], cpu.r[12], cpu.r[13], cpu.r[14]) = (0x3000, 0x3010, 12, 913, 914);
        bus.set_word(0x3010, 33);
        bus.set_word(0x3014, 44);
    });
    assert_eq!([bus.word(0x3000), bus.word(0x3004), bus.word(0x3008)], [12, 13, 14]);
    assert_eq!((cpu.r[13], cpu.r[14], cpu.banked(USER, 13), cpu.banked(USER, 14)), (913, 914, 33, 44));
    // A base that's changed is this mode's own, whoever's registers are moved.
    let (cpu, _) = run(" ldmia r13!,{r13,r14}^", |cpu, bus| {
        cpu.r[13] = 0x3000;
        bus.set_word(0x3000, 33);
    });
    assert_eq!((cpu.r[13], cpu.banked(USER, 13)), (0x3008, 33));
    // With R15 in a load, the registers are this mode's and the status comes back with the address.
    let (cpu, _) = run(" ldmia r0,{r13,pc}^", |cpu, bus| {
        cpu.r[0] = 0x3000;
        bus.set_word(0x3000, 77);
        bus.set_word(0x3004, 0x2000 | Z | IRQ);
    });
    assert_eq!((cpu.pc, cpu.psr, cpu.banked(SVC, 13)), (0x2000, Z | IRQ, 77));
    // Without the ^, the status is left.
    let (cpu, _) = run(" ldmia r0,{pc}", |cpu, bus| {
        cpu.r[0] = 0x3000;
        bus.set_word(0x3000, 0x2000 | Z | IRQ);
    });
    assert_eq!((cpu.pc, cpu.psr), (0x2000, SVC | I | F));
}

#[test]
fn exceptions_go_through_their_vectors_and_can_come_back() {
    let user = |cpu: &mut Arm2| {
        cpu.enter_mode(USER);
        cpu.psr = C;
    };
    // (the instruction, its vector, how far past it R14 points)
    for (source, vector, link) in [
        (" swi &123", 0x08, 4),
        (" dcd &E1000090", 0x04, 4),
        (" dcd &E7000010", 0x04, 4),
        (" dcd &EE000000", 0x04, 4),
        (" dcd &EC900100", 0x04, 4),
        (" ldr r0,[r1]", 0x10, 8),
        (" strb r0,[r1],#1", 0x10, 8),
        (" ldmia r1!,{r2,r3}", 0x10, 8),
        (" stmia r1,{r2,r3}", 0x10, 8),
        (" ldr r0,[r2]", 0x14, 8),
        (" str r0,[r2]", 0x14, 8),
        (" stmia r2,{r2,r3}", 0x14, 8),
    ] {
        let (cpu, bus) = run(source, |cpu, _| {
            user(cpu);
            (cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3]) = (9, 0x8100, 0x0400_0000, 3);
        });
        assert_eq!((cpu.pc, cpu.psr), (vector, SVC | I | C), "{source}");
        assert_eq!(cpu.r[14], (HERE + link) | C, "{source}: the way back, with the status as it was");
        if source.contains("ldr") || source.contains("strb") {
            assert_eq!((cpu.r[0], cpu.r[1]), (9, 0x8100), "{source} is as though it hadn't run");
        }
        if source.contains("ldmia") {
            assert_eq!((cpu.r[1], cpu.r[2], cpu.r[3]), (0x8108, 0x0400_0000, 3), "the base alone has moved");
        }
        assert!(bus.n >= 1);
    }
    // Somewhere that can't be fetched from: only when it comes to run.
    let (mut cpu, mut bus) = machine(" mov pc,r0");
    user(&mut cpu);
    cpu.r[0] = 0x8000;
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x8000);
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.r[14]), (0x0C, 0x8004 | C));
    // A jump over a place like that isn't troubled by its being fetched.
    let (mut cpu, mut bus) = machine(" mov r0,r0");
    bus.set_word(0x7FFC, 0xE1A0_F001);
    cpu.r[1] = 0x2000;
    cpu.jump(0x7FFC);
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.mode()), (0x2000, SVC));
}

#[test]
fn interrupts_wait_for_their_masks_and_fiq_goes_first() {
    let (mut cpu, mut bus) = machine(" mov r0,r0\n mov r0,#1\n mov r0,#2");
    (bus.irq, bus.fiq) = (true, true);
    // At the FIQ's vector, SUBS PC,R14,#4: back to the instruction that hadn't run, which lets the IRQ in.
    bus.set_word(0x1C, 0xE25E_F004);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, HERE + 4, "both masked");
    cpu.psr = USER;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.psr, cpu.r[14]), (0x1C, FIQ | I | F, HERE + 8));
    bus.fiq = false;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.psr), (HERE + 4, USER));
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.psr, cpu.r[14]), (0x18, IRQ | I, HERE + 8));
    assert_eq!(cpu.r[0], 0, "what was interrupted hasn't run");
}

#[test]
fn the_pipeline_has_already_fetched_what_comes_next() {
    // The program writes over the instruction two on from the store, and over the one after that.
    let (cpu, _) = run(" str r5,[r6]\n mov r0,r0\n mov r1,#1", |cpu, _| (cpu.r[5], cpu.r[6]) = (0xE3A0_1002, HERE + 8));
    assert_eq!(cpu.r[1], 1, "it had been fetched as it was");
    let (cpu, _) = run(" str r5,[r6]\n mov r0,r0\n mov r0,r0\n mov r1,#1", |cpu, _| (cpu.r[5], cpu.r[6]) = (0xE3A0_1002, HERE + 12));
    assert_eq!(cpu.r[1], 2);
}

#[test]
fn cycles_are_the_data_sheets() {
    // Each is followed by an instruction of one S cycle, so that a store's N cycle for the next fetch is seen.
    for (line, s, n, i) in [
        (" mov r0,r1", 1, 0, 0),
        (" mov r0,r1,lsl r2", 1, 0, 1),
        (" add pc,r7,#0", 2, 1, 0),
        (" ldr r0,[r7]", 1, 1, 1),
        (" ldr pc,[r7]", 2, 2, 1),
        (" str r0,[r7]", 0, 2, 0),
        (" ldmia r7,{r0-r3}", 4, 1, 1),
        (" ldmia r7,{r0-r3,pc}", 6, 2, 1),
        (" stmia r7,{r0-r3}", 3, 2, 0),
        (" b &2000", 2, 1, 0),
        (" swi 0", 2, 1, 0),
        (" mul r0,r1,r4", 1, 0, 1),
        (" mul r0,r1,r5", 1, 0, 16),
        (" dcd &EE000000", 2, 1, 1),
    ] {
        let (mut cpu, mut bus) = machine(line);
        (cpu.r[4], cpu.r[5], cpu.r[7]) = (1, 0xFFFF_FFFF, 0x3000);
        for at in [0x2000, 0x0, 0x4, 0x8, 0x3000, HERE + 4] {
            bus.set_word(at, 0xE1A0_0000);
        }
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        assert_eq!((bus.s - 1, bus.n, bus.i), (s, n, i), "{line}");
    }
}

#[test]
fn a_reset_masks_everything_and_starts_at_0() {
    let (mut cpu, _) = machine(" mov r0,r0");
    cpu.enter_mode(USER);
    cpu.psr = Z;
    cpu.reset();
    assert_eq!((cpu.pc, cpu.psr & 0x0FFF_FFFF, cpu.r[14]), (0, SVC | I | F, HERE | Z));
}

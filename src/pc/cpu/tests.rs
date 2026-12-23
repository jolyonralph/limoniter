//! Tests of the 8088 and 8086: small programs on a flat bus, and (ignored, as the sets are large and downloaded)
//! the SingleStepTests per-instruction sets, registers, memory and every clock's pins.

use super::common::*;
use super::*;
use crate::pc::bus::{FlatBus, Kind};

fn machine(model: Model, code: &[u8]) -> Cpu<FlatBus> {
    // Code at 0100:0000, a stack at 0000:8000, and the reset vector pointing at the code.
    let mut bus = FlatBus::default();
    bus.memory[0x1000..0x1000 + code.len()].copy_from_slice(code);
    let mut cpu = Cpu::new(model, bus);
    cpu.set_reset_vector(CpuAddress::Segmented(0x0100, 0));
    cpu.reset();
    cpu.set_register16(Register16::SP, 0x8000);
    cpu
}

fn run_to_halt(cpu: &mut Cpu<FlatBus>) {
    for _ in 0..100_000 {
        if cpu.halted {
            return;
        }
        cpu.step();
    }
    panic!("the program never halted");
}

#[test]
fn a_small_program_adds_and_loops() {
    for model in [Model::I8088, Model::I8086] {
        // mov ax,0 / mov cx,10 / l: add ax,cx / loop l / mov [0x200],ax / hlt
        let code = [0xB8, 0, 0, 0xB9, 10, 0, 0x01, 0xC8, 0xE2, 0xFC, 0xA3, 0x00, 0x02, 0xF4];
        let mut cpu = machine(model, &code);
        cpu.set_register16(Register16::DS, 0);
        run_to_halt(&mut cpu);
        assert_eq!(cpu.registers().ax, 55, "{model:?}");
        assert_eq!(cpu.bus.memory[0x200], 55);
        assert_eq!(cpu.registers().cx, 0);
    }
}

#[test]
fn flags_and_byte_registers_follow_the_chip() {
    // mov al,0x7F / add al,1 (overflow, sign, aux carry) / hlt
    let mut cpu = machine(Model::I8088, &[0xB0, 0x7F, 0x04, 0x01, 0xF4]);
    run_to_halt(&mut cpu);
    let r = cpu.registers();
    assert_eq!(r.ax & 0xFF, 0x80);
    assert_eq!(r.flags & (CPU_FLAG_OVERFLOW | CPU_FLAG_SIGN | CPU_FLAG_AUX_CARRY), CPU_FLAG_OVERFLOW | CPU_FLAG_SIGN | CPU_FLAG_AUX_CARRY);
    assert_eq!(r.flags & (CPU_FLAG_ZERO | CPU_FLAG_CARRY), 0);
    // The flags' bits that aren't there read as set on the 8088.
    assert_eq!(r.flags & 0xF000, 0xF000);
}

#[test]
fn a_divide_by_nought_goes_through_vector_nought_with_the_next_instructions_address() {
    // xor cx,cx / div cl / hlt, and the handler at 0000:0500 halts too.
    let mut cpu = machine(Model::I8088, &[0x31, 0xC9, 0xF6, 0xF1, 0xF4]);
    cpu.bus.memory[0..4].copy_from_slice(&[0x00, 0x05, 0x00, 0x00]);
    cpu.bus.memory[0x500] = 0xF4;
    run_to_halt(&mut cpu);
    let r = cpu.registers();
    assert_eq!((r.cs, r.ip), (0, 0x501));
    // The return address pushed is the one after DIV: the 8088's own way, unlike later chips.
    let sp = r.sp as usize;
    assert_eq!(u16::from_le_bytes([cpu.bus.memory[sp], cpu.bus.memory[sp + 1]]), 4);
}

#[test]
fn intr_wakes_a_halt_and_is_acknowledged_with_two_cycles() {
    // sti / hlt / hlt; the handler for vector 8 at 0000:0600 sets AL and halts.
    let mut cpu = machine(Model::I8088, &[0xFB, 0xF4, 0xF4]);
    cpu.bus.memory[0x20..0x24].copy_from_slice(&[0x00, 0x06, 0x00, 0x00]);
    cpu.bus.memory[0x600..0x603].copy_from_slice(&[0xB0, 0x42, 0xF4]);
    run_to_halt(&mut cpu);
    assert_eq!(cpu.registers().ax & 0xFF, 0);
    cpu.bus.record = true;
    cpu.bus.intr_line = true;
    for _ in 0..20 {
        cpu.step();
    }
    assert_eq!(cpu.registers().ax & 0xFF, 0x42);
    let acknowledges = cpu.bus.cycles.iter().filter(|(c, _)| c.kind == Kind::InterruptAcknowledge).count();
    assert_eq!(acknowledges, 2);
    // Taking the interrupt cleared IF, which IRET would put back.
    assert_eq!(cpu.registers().flags & CPU_FLAG_INT_ENABLE, 0);
}

#[test]
fn nmi_is_taken_once_on_its_rising_edge() {
    // A loop of NOPs; the NMI handler at 0000:0700 counts in BX and returns.
    let mut cpu = machine(Model::I8088, &[0x90, 0x90, 0xEB, 0xFC]);
    cpu.bus.memory[8..12].copy_from_slice(&[0x00, 0x07, 0x00, 0x00]);
    cpu.bus.memory[0x700..0x702].copy_from_slice(&[0x43, 0xCF]);
    for _ in 0..10 {
        cpu.step();
    }
    cpu.bus.nmi_line = true;
    for _ in 0..50 {
        cpu.step();
    }
    assert_eq!(cpu.registers().bx, 1);
}

#[test]
fn the_8088_fetches_bytes_and_the_8086_words() {
    let code = [0x90; 16];
    let mut a = machine(Model::I8088, &code);
    let mut b = machine(Model::I8086, &code);
    for cpu in [&mut a, &mut b] {
        cpu.bus.record = true;
        for _ in 0..8 {
            cpu.step();
        }
    }
    let fetches = |cpu: &Cpu<FlatBus>| cpu.bus.cycles.iter().filter(|(c, _)| c.kind == Kind::CodeFetch).map(|(c, _)| c.width).collect::<Vec<_>>();
    assert!(fetches(&a).iter().all(|w| *w == crate::pc::bus::Width::Byte));
    assert!(fetches(&b).iter().all(|w| *w == crate::pc::bus::Width::Word));
    // Each fetch is four clocks, and a NOP takes three, so the 8088 runs NOPs no faster than it fetches them.
    let clocks_8088 = a.clock();
    let clocks_8086 = b.clock();
    assert!(clocks_8086 < clocks_8088, "{clocks_8086} {clocks_8088}");
}

#[test]
fn rep_movsb_copies_and_counts_down() {
    // mov si,0x300 / mov di,0x400 / mov cx,5 / cld / rep movsb / hlt
    let code = [0xBE, 0x00, 0x03, 0xBF, 0x00, 0x04, 0xB9, 5, 0, 0xFC, 0xF3, 0xA4, 0xF4];
    let mut cpu = machine(Model::I8088, &code);
    cpu.set_register16(Register16::DS, 0);
    cpu.set_register16(Register16::ES, 0);
    cpu.bus.memory[0x300..0x305].copy_from_slice(b"hello");
    run_to_halt(&mut cpu);
    assert_eq!(&cpu.bus.memory[0x400..0x405], b"hello");
    assert_eq!(cpu.registers().cx, 0);
}

#[test]
fn an_interrupted_rep_comes_back_to_its_last_prefix_only() {
    // sti / es: rep movsb / hlt, with a long count; an interrupt part way returns to the REP, not to ES:, so the
    // 8088 carries on with DS: the bug in the chip that programs of the time had to step round.
    let code = [0xFB, 0x26, 0xF3, 0xA4, 0xF4];
    let mut cpu = machine(Model::I8088, &code);
    cpu.set_register16(Register16::CX, 1000);
    cpu.bus.memory[0x20..0x24].copy_from_slice(&[0x00, 0x06, 0x00, 0x00]);
    cpu.bus.memory[0x600] = 0xF4;
    for _ in 0..20 {
        cpu.step();
    }
    cpu.bus.intr_line = true;
    run_to_halt(&mut cpu);
    let r = cpu.registers();
    assert_eq!((r.cs, r.ip), (0, 0x601));
    assert!(r.cx > 0 && r.cx < 1000, "{}", r.cx);
    let sp = r.sp as usize;
    let pushed_ip = u16::from_le_bytes([cpu.bus.memory[sp], cpu.bus.memory[sp + 1]]);
    assert_eq!(pushed_ip, 2);
}

#[test]
fn wait_states_from_the_bus_slow_it_down() {
    struct Slow(FlatBus);
    impl Bus for Slow {
        fn memory_read(&mut self, c: crate::pc::bus::Cycle) -> crate::pc::bus::Answer {
            let mut a = self.0.memory_read(c);
            a.wait = 2;
            a
        }
        fn memory_write(&mut self, c: crate::pc::bus::Cycle, d: u16) -> u32 {
            self.0.memory_write(c, d)
        }
        fn io_read(&mut self, c: crate::pc::bus::Cycle) -> crate::pc::bus::Answer {
            self.0.io_read(c)
        }
        fn io_write(&mut self, c: crate::pc::bus::Cycle, d: u16) -> u32 {
            self.0.io_write(c, d)
        }
        fn acknowledge(&mut self, c: crate::pc::bus::Cycle, second: bool) -> crate::pc::bus::Answer {
            self.0.acknowledge(c, second)
        }
        fn intr(&mut self, _clock: u64) -> bool {
            false
        }
    }
    let mut fast = machine(Model::I8088, &[0x90; 32]);
    let mut bus = FlatBus::default();
    bus.memory[0x1000..0x1020].fill(0x90);
    let mut slow = Cpu::new(Model::I8088, Slow(bus));
    slow.set_reset_vector(CpuAddress::Segmented(0x0100, 0));
    slow.reset();
    for _ in 0..20 {
        fast.step();
        slow.step();
    }
    // Twenty NOPs: the fast one is held to four clocks a byte by its fetches, the slow one to six.
    assert!(slow.clock() > fast.clock() + 30, "{} {}", slow.clock(), fast.clock());
}

#[test]
fn registers_and_flags_read_as_text() {
    let mut cpu = machine(Model::I8088, &[0xF9, 0xF4]);
    run_to_halt(&mut cpu);
    let text = cpu.registers().text();
    assert!(text.contains("CS=0100"), "{text}");
    assert!(text.contains(" C"), "{text}");
}

// The SingleStepTests sets (github.com/SingleStepTests/8088 and /8086, MIT licence), read from a folder outside the
// tree: LIMONITER_8088_TESTS for the 8088's v2 folder, LIMONITER_8086_TESTS for the 8086's v1. Each file is one
// opcode (and reg field); the report gives how many of its tests left registers, memory and flags right, how many
// matched with the flags the chip leaves undefined masked, and how many matched every clock's pins too.

struct Outcome {
    exact: usize,
    masked: usize,
    cycles: usize,
    total: usize,
    first_failure: Option<String>,
}

fn reg(v: &serde_json::Value, name: &str) -> Option<u16> {
    v.get(name).and_then(|x| x.as_u64()).map(|x| x as u16)
}

fn segment_name(s: Segment) -> &'static str {
    match s {
        Segment::ES => "ES",
        Segment::SS => "SS",
        Segment::DS => "DS",
        _ => "CS",
    }
}

fn status_name(s: BusStatus) -> &'static str {
    match s {
        BusStatus::InterruptAck => "INTA",
        BusStatus::IoRead => "IOR",
        BusStatus::IoWrite => "IOW",
        BusStatus::Halt => "HALT",
        BusStatus::CodeFetch => "CODE",
        BusStatus::MemRead => "MEMR",
        BusStatus::MemWrite => "MEMW",
        BusStatus::Passive => "PASV",
    }
}

fn t_name(t: TCycle) -> &'static str {
    match t {
        TCycle::Ti | TCycle::Tinit => "Ti",
        TCycle::T1 => "T1",
        TCycle::T2 => "T2",
        TCycle::T3 => "T3",
        TCycle::Tw => "Tw",
        TCycle::T4 => "T4",
    }
}

/// Whether one clock of ours matches one of the test's, as MartyPC's validator compares them.
fn pins_match(ours: &Pins, theirs: &serde_json::Value) -> bool {
    let Some(f) = theirs.as_array() else { return false };
    let s = |i: usize| f.get(i).and_then(|x| x.as_str()).unwrap_or("");
    let n = |i: usize| f.get(i).and_then(|x| x.as_u64()).unwrap_or(0);
    let ale = n(0) & 1 != 0;
    let mem = s(3).as_bytes();
    let q = match s(9) {
        "F" => QueueOp::First,
        "S" => QueueOp::Subsequent,
        "E" => QueueOp::Flush,
        _ => QueueOp::Idle,
    };
    let t = s(8);
    let same = t_name(ours.t) == t
        && status_name(ours.status) == s(7)
        && ours.ale == ale
        && ours.mrdc == (mem.first() == Some(&b'R'))
        && ours.amwc == (mem.get(1) == Some(&b'A'))
        && ours.mwtc == (mem.get(2) == Some(&b'W'))
        && ours.iorc == (s(4).as_bytes().first() == Some(&b'R'))
        && ours.queue_op == q;
    same && match t {
        "Ti" => true,
        "T1" => !ale || ours.address == n(1) as u32,
        _ => {
            let theirs = if s(2) == "--" { "CS" } else { s(2) };
            segment_name(ours.segment) == theirs
        }
    }
}

fn describe(p: &Pins) -> String {
    format!(
        "{} {:05X} {} {}{}{} {} {} {:?} {:02X}",
        if p.ale { "A" } else { " " },
        p.address,
        segment_name(p.segment),
        if p.mrdc { "R" } else { "-" },
        if p.amwc { "A" } else { "-" },
        if p.mwtc { "W" } else { "-" },
        status_name(p.status),
        t_name(p.t),
        p.queue_op,
        p.queue_byte
    )
}

fn run_file(model: Model, path: &std::path::Path, mask: u16) -> Outcome {
    let bytes = std::fs::read(path).expect("test file");
    let json = crate::media::gunzip_bytes(&bytes).expect("gzip");
    let tests: serde_json::Value = serde_json::from_slice(&json).expect("json");
    let tests = tests.as_array().cloned().unwrap_or_default();
    let mut outcome = Outcome { exact: 0, masked: 0, cycles: 0, total: 0, first_failure: None };
    let mut cpu = Cpu::new(model, FlatBus::default());
    let names = ["ax", "bx", "cx", "dx", "cs", "ss", "ds", "es", "sp", "bp", "si", "di", "ip", "flags"];
    for test in &tests {
        outcome.total += 1;
        let initial = &test["initial"];
        let regs = &initial["regs"];
        let r = |n: &str| reg(regs, n).unwrap_or(0);
        cpu.bus.memory.fill(0);
        for e in initial["ram"].as_array().into_iter().flatten() {
            if let (Some(a), Some(v)) = (e.get(0).and_then(|x| x.as_u64()), e.get(1).and_then(|x| x.as_u64())) {
                cpu.bus.memory[a as usize & 0xF_FFFF] = v as u8;
            }
        }
        cpu.set_reset_vector(CpuAddress::Segmented(r("cs"), r("ip")));
        let queue: Vec<u8> = initial["queue"].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).map(|x| x as u8).collect();
        if !queue.is_empty() {
            cpu.set_reset_queue_contents(&queue);
        }
        cpu.reset();
        for (name, which) in [
            ("ax", Register16::AX),
            ("bx", Register16::BX),
            ("cx", Register16::CX),
            ("dx", Register16::DX),
            ("sp", Register16::SP),
            ("bp", Register16::BP),
            ("si", Register16::SI),
            ("di", Register16::DI),
            ("es", Register16::ES),
            ("ss", Register16::SS),
            ("ds", Register16::DS),
        ] {
            cpu.set_register16(which, r(name));
        }
        cpu.set_flags_safe(r("flags"));
        cpu.recording = true;
        cpu.pins.clear();
        cpu.step();
        let mut guard = 0;
        while cpu.in_rep && guard < 100_000 {
            cpu.step();
            guard += 1;
        }
        cpu.recording = false;

        let fin = &test["final"]["regs"];
        let got = cpu.registers();
        let ours = [got.ax, got.bx, got.cx, got.dx, got.cs, got.ss, got.ds, got.es, got.sp, got.bp, got.si, got.di, got.ip, got.flags];
        let mut regs_right = true;
        let mut flags_masked_right = true;
        let mut wrong = String::new();
        for (i, name) in names.iter().enumerate() {
            let want = reg(fin, name).unwrap_or_else(|| r(name));
            if *name == "flags" {
                if ours[i] != want {
                    regs_right = false;
                    wrong += &format!(" flags {:04X} not {want:04X}", ours[i]);
                }
                if ours[i] & mask != want & mask {
                    flags_masked_right = false;
                }
            } else if ours[i] != want {
                regs_right = false;
                flags_masked_right = false;
                wrong += &format!(" {name} {:04X} not {want:04X}", ours[i]);
            }
        }
        let mut memory_right = true;
        for e in test["final"]["ram"].as_array().into_iter().flatten() {
            if let (Some(a), Some(v)) = (e.get(0).and_then(|x| x.as_u64()), e.get(1).and_then(|x| x.as_u64()))
                && cpu.bus.memory[a as usize & 0xF_FFFF] != v as u8
            {
                memory_right = false;
                wrong += &format!(" [{a:05X}] {:02X} not {v:02X}", cpu.bus.memory[a as usize & 0xF_FFFF]);
            }
        }
        // Our clocks from the instruction's first byte read from the queue, against theirs.
        let start = cpu.pins.iter().position(|p| p.queue_op == QueueOp::First).unwrap_or(cpu.pins.len());
        let ours = &cpu.pins[start..];
        let theirs = test["cycles"].as_array().cloned().unwrap_or_default();
        let mut cycles_right = ours.len() == theirs.len();
        let mut first_bad = None;
        for (i, (o, t)) in ours.iter().zip(theirs.iter()).enumerate() {
            if !pins_match(o, t) {
                cycles_right = false;
                first_bad = Some(i);
                break;
            }
        }
        if regs_right && memory_right {
            outcome.exact += 1;
        }
        if flags_masked_right && memory_right {
            outcome.masked += 1;
        }
        if cycles_right {
            outcome.cycles += 1;
        }
        if outcome.first_failure.is_none() && (!(flags_masked_right && memory_right) || !cycles_right) {
            let mut text = format!("{} ({}):{wrong}", test["name"].as_str().unwrap_or(""), test["idx"].as_u64().or(test["test_num"].as_u64()).unwrap_or(0));
            if !cycles_right {
                text += &format!("\n  clocks: ours {} theirs {}, first different at {:?}", ours.len(), theirs.len(), first_bad);
                // LIMONITER_X86_FULL shows every clock rather than those round the first difference.
                let full = std::env::var("LIMONITER_X86_FULL").is_ok();
                let from = if full { 0 } else { first_bad.unwrap_or(0).saturating_sub(3) };
                let to = if full { ours.len().max(theirs.len()) } else { (from + 8).min(ours.len().max(theirs.len())) };
                for i in from..to {
                    let o = ours.get(i).map(describe).unwrap_or_default();
                    let t = theirs.get(i).map(|t| t.to_string()).unwrap_or_default();
                    text += &format!("\n  {i:3} {o:40} {t}");
                }
            }
            outcome.first_failure = Some(text);
        }
    }
    outcome
}

fn flag_masks(folder: &std::path::Path) -> std::collections::HashMap<String, u16> {
    let mut masks = std::collections::HashMap::new();
    let Ok(text) = std::fs::read_to_string(folder.join("metadata.json")).or_else(|_| std::fs::read_to_string(folder.join("../metadata.json"))) else {
        return masks;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { return masks };
    for (op, entry) in json["opcodes"].as_object().into_iter().flatten() {
        if let Some(m) = entry["flags-mask"].as_u64() {
            masks.insert(op.clone(), m as u16);
        }
        for (r, sub) in entry["reg"].as_object().into_iter().flatten() {
            if let Some(m) = sub["flags-mask"].as_u64() {
                masks.insert(format!("{op}.{r}"), m as u16);
            }
        }
    }
    masks
}

fn run_set(model: Model, variable: &str) {
    let Ok(folder) = std::env::var(variable) else {
        eprintln!("{variable} isn't set: nothing to run");
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    let only = std::env::var("LIMONITER_X86_ONLY").ok();
    let masks = flag_masks(&folder);
    let mut files: Vec<_> = std::fs::read_dir(&folder).expect("test folder").flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".json.gz")).collect();
    files.sort();
    let (mut exact, mut masked, mut cycles, mut total) = (0, 0, 0, 0);
    let mut failures = Vec::new();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().trim_end_matches(".json.gz").to_string();
        if let Some(only) = &only
            && !only.split(',').any(|o| name.eq_ignore_ascii_case(o))
        {
            continue;
        }
        let mask = masks.get(&name).copied().unwrap_or(0xFFFF);
        let o = run_file(model, &path, mask);
        println!("{name:5} {:5}/{:5} exact  {:5} masked  {:5} clocks", o.exact, o.total, o.masked, o.cycles);
        if let Some(f) = &o.first_failure {
            failures.push(format!("{name}: {f}"));
        }
        exact += o.exact;
        masked += o.masked;
        cycles += o.cycles;
        total += o.total;
    }
    for f in &failures {
        println!("{f}");
    }
    println!("{model:?}: {exact}/{total} exact, {masked}/{total} with undefined flags masked, {cycles}/{total} every clock");
}

#[test]
#[ignore]
fn singlesteptests_8088() {
    run_set(Model::I8088, "LIMONITER_8088_TESTS");
}

#[test]
#[ignore]
fn singlesteptests_8086() {
    run_set(Model::I8086, "LIMONITER_8086_TESTS");
}

#[test]
#[ignore]
fn speed() {
    // A loop of ordinary instructions, timed in release: how many million instructions a second, and how much
    // faster than a real 4.77 MHz 8088.
    let code = [0xB9, 0x00, 0x00, 0x01, 0xC8, 0x89, 0x07, 0x8B, 0x17, 0xD1, 0xE2, 0xE2, 0xF6, 0xEB, 0xF1];
    let mut cpu = machine(Model::I8088, &code);
    let start = std::time::Instant::now();
    let mut instructions = 0u64;
    while start.elapsed().as_secs_f64() < 2.0 {
        for _ in 0..10_000 {
            cpu.step();
        }
        instructions += 10_000;
    }
    let seconds = start.elapsed().as_secs_f64();
    let real = cpu.clock() as f64 / 4_772_727.0;
    println!("{:.1} MIPS, {:.1} times a real 8088", instructions as f64 / seconds / 1e6, real / seconds);
}

use super::*;
use crate::rebuild::{self, Original, Settings, assemble_for, assembled_memory, check_bytes, make, make_choosing};
use serde_json::json;
use std::path::{Path, PathBuf};

fn root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-rebuild-acorn-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The bytes a 6502 source assembles to, and where they start.
fn code(source: &str) -> (u16, Vec<u8>) {
    let assembly = assemble_for(Machine::Bbc, Path::new("t.asm"), source);
    assert!(assembly.ok(), "{:?}", assembly.problems.first().map(|p| (&p.message, p.line)));
    let low = assembly.chunks.iter().map(|c| c.address).min().unwrap();
    let high = assembly.chunks.iter().map(|c| c.address + c.bytes.len() as i64).max().unwrap();
    (low as u16, assembly.image(low, high))
}

/// A BBC program for the test MOS: a word on the mode 7 screen, then the key scan's number shown beside it for ever.
fn bbc_program(letter: &str) -> String {
    format!(
        "        org $1900
start   ldx #0
loop    lda msg,x
        beq scan
        sta $7C50,x
        inx
        bne loop
scan    ldx #$10
next    stx $FE4F
        lda $FE4F
        bmi found
        inx
        cpx #$80
        bne next
        lda #$20
        sta $7C60
        jmp scan
found   txa
        and #$0F
        tay
        lda hex,y
        sta $7C60
        jsr $FFF1
        jmp scan
msg     text \"{letter}ROG\"
        byte 0
hex     text \"0123456789ABCDEF\"
"
    )
}

fn bbc_disc_of(source: &str) -> Vec<u8> {
    let (load, bytes) = code(source);
    crate::running::bbc_code_disc("demo", &bytes, load, load)
}

fn test_bbc(machine: Machine) -> Option<Rig2> {
    (machine == Machine::Bbc).then(|| Rig2::Bbc(crate::bbc_machine::Bbc::new(crate::bbc_machine::Model::B, &crate::bbc_machine::tests::test_roms(), None)))
}

fn test_all(machine: Machine) -> Option<Rig2> {
    match machine {
        Machine::Bbc => test_bbc(machine),
        Machine::Electron => Some(Rig2::Electron(crate::electron_machine::tests::electron())),
        Machine::Atom => Some(Rig2::Atom(crate::atom_machine::tests::atom())),
        Machine::Spectrum => None,
    }
}

fn with_test_machines<T>(make: fn(Machine) -> Option<Rig2>, then: impl FnOnce() -> T) -> T {
    TEST_MAKER.with(|m| m.set(Some(make)));
    let out = then();
    TEST_MAKER.with(|m| m.set(None));
    out
}

/// A project of the BBC test program on a disc, made in a folder of its own.
fn made_bbc(tag: &str, source: &str) -> (PathBuf, PathBuf) {
    let dir = root(tag);
    let ssd = dir.join("demo.ssd");
    std::fs::write(&ssd, bbc_disc_of(source)).unwrap();
    let project = dir.join("project");
    make(&project, &ssd, Machine::Bbc, "Claude Code").unwrap();
    (dir, project)
}

// ---------- What a program is ----------

#[test]
fn a_disc_that_runs_its_file_by_star_run_gives_that_file_and_its_addresses() {
    let disc = bbc_disc_of(&bbc_program("P"));
    let picked = pick(Machine::Bbc, "demo.ssd", &disc, "").unwrap();
    assert_eq!(picked.file.name, "$.DEMO");
    assert_eq!((picked.file.load & 0xFFFF, picked.file.exec & 0xFFFF), (0x1900, 0x1900));
    assert!(picked.says.iter().any(|s| s.contains("!BOOT") && s.contains("$.DEMO")), "{:?}", picked.says);
    assert!(picked.says.last().unwrap().contains("loads at &1900"), "{:?}", picked.says);
}

fn two_files(boot: &str, loader: &[u8], extra: &str) -> Vec<u8> {
    let (load, bytes) = code(&bbc_program("P"));
    let files = [
        crate::running::DiscFile { name: "LOADER".into(), bytes: loader.to_vec(), load: 0xFF1900, exec: 0xFF8023 },
        crate::running::DiscFile { name: extra.into(), bytes, load: u32::from(load), exec: u32::from(load) },
    ];
    crate::running::bbc_files_disc("TEST", &files, Some(boot)).unwrap()
}

#[test]
fn a_basic_loader_is_followed_to_the_one_file_it_runs_and_says_so() {
    let loader = crate::basic_more::tokenise_bbc(&["10 *RUN GAME"]).unwrap();
    let disc = two_files("CHAIN \"LOADER\"", &loader, "GAME");
    let picked = pick(Machine::Bbc, "x.ssd", &disc, "").unwrap();
    assert_eq!(picked.file.name, "$.GAME");
    let said = picked.says.join("\n");
    assert!(said.contains("runs $.LOADER") && said.contains("BASIC program") && said.contains("$.GAME"), "{said}");
}

#[test]
fn a_basic_program_that_names_nothing_is_said_not_guessed_at() {
    let loader = crate::basic_more::tokenise_bbc(&["10 CALL &1900", "20 DATA 1,2,3"]).unwrap();
    let disc = two_files("CHAIN \"LOADER\"", &loader, "GAME");
    let message = pick(Machine::Bbc, "x.ssd", &disc, "").err().unwrap();
    assert!(message.contains("$.LOADER is a BASIC program") && message.contains("CALL") && message.contains("DATA") && message.contains("$.GAME"), "{message}");
    // Machine code after the program is said too.
    let mut after = crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap();
    after.extend([0xA9, 1, 0x60]);
    assert!(basic_findings(&after).iter().any(|f| f.contains("3 bytes follow the program's end")), "{:?}", basic_findings(&after));
    // A file the person names that is BASIC is refused plainly.
    let named = pick(Machine::Bbc, "x.ssd", &disc, "LOADER").err().unwrap();
    assert!(named.contains("BASIC program"), "{named}");
}

#[test]
fn a_boot_that_isnt_plain_is_said() {
    let loader = crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap();
    let disc = two_files("*FX 200,3", &loader, "GAME");
    let picked = pick(Machine::Bbc, "x.ssd", &disc, "GAME").unwrap();
    assert_eq!(picked.file.name, "$.GAME");
    let by_default = pick(Machine::Bbc, "x.ssd", &disc, "");
    // The only program the disc has that is BASIC names no file, so it is said and refused.
    assert!(by_default.is_err() || by_default.unwrap().says.iter().any(|s| s.contains("isn't plain")));
    assert!(pick(Machine::Bbc, "x.ssd", &disc, "NOPE").err().unwrap().contains("There's no file called NOPE"));
    let (names, _) = names_in(Machine::Bbc, "x.ssd", &disc).unwrap();
    assert!(names.contains(&"$.LOADER".to_string()) && names.contains(&"$.GAME".to_string()));
}

#[test]
fn a_tape_gives_its_first_file_and_a_file_put_together_from_blocks() {
    let (load, bytes) = code(&bbc_program("P"));
    let mut tape = Vec::new();
    let (first, second) = bytes.split_at(bytes.len() / 2);
    tape.extend(crate::bbc_tape::tests::cfs_block("GAME", u32::from(load), u32::from(load), 0, first, false));
    tape.extend(crate::bbc_tape::tests::cfs_block("GAME", u32::from(load), u32::from(load), 1, second, true));
    let uef = crate::bbc_tape::tests::uef(&[(0x0110, 100u16.to_le_bytes().to_vec()), (0x0100, tape)]);
    for machine in [Machine::Bbc, Machine::Electron] {
        let picked = pick(machine, "game.uef", &uef, "").unwrap();
        assert_eq!((picked.file.name.as_str(), picked.file.bytes.len(), picked.file.load & 0xFFFF), ("GAME", bytes.len(), u32::from(load)));
        assert_eq!(picked.file.bytes, bytes);
    }
    assert!(pick(Machine::Atom, "game.uef", &uef, "").is_err(), "an Atom tape's blocks start with four asterisks");
}

#[test]
fn an_adfs_disc_gives_the_files_in_its_root() {
    let (load, bytes) = code(&bbc_program("P"));
    let mut disc = vec![0u8; 0x1000];
    disc[0x201..0x205].copy_from_slice(b"Hugo");
    let entry = 0x205;
    disc[entry..entry + 4].copy_from_slice(b"GAME");
    disc[entry + 10..entry + 14].copy_from_slice(&u32::from(load).to_le_bytes());
    disc[entry + 14..entry + 18].copy_from_slice(&u32::from(load).to_le_bytes());
    disc[entry + 18..entry + 22].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    disc[entry + 22] = 8;
    disc[8 * 256..8 * 256 + bytes.len()].copy_from_slice(&bytes);
    let picked = pick(Machine::Bbc, "game.adf", &disc, "").unwrap();
    assert_eq!((picked.file.name.as_str(), picked.file.bytes), ("GAME", bytes));
    assert!(pick(Machine::Bbc, "game.adf", &vec![0u8; 0x1000], "").is_err());
}

#[test]
fn a_two_sided_adfs_disc_is_read_along_one_side_and_then_the_other() {
    // Each sector holds its own number, counted as ADFS counts them; the file starts a sector before track 1.
    let mut disc = vec![0u8; 655_360];
    for sector in 7..2560usize {
        let (track, side) = if sector < 1280 { (sector / 16, 0) } else { ((sector - 1280) / 16, 1) };
        let at = ((track * 2 + side) * 16 + sector % 16) * 256;
        disc[at] = (sector & 0xFF) as u8;
        disc[at + 1] = (sector >> 8) as u8;
    }
    disc[0x201..0x205].copy_from_slice(b"Hugo");
    for (n, (name, sector)) in [(b"ONE", 15u32), (b"TWO", 1279)].into_iter().enumerate() {
        let entry = 0x205 + n * 26;
        disc[entry..entry + 3].copy_from_slice(name);
        disc[entry + 10..entry + 14].copy_from_slice(&0x1900u32.to_le_bytes());
        disc[entry + 14..entry + 18].copy_from_slice(&0x1900u32.to_le_bytes());
        disc[entry + 18..entry + 22].copy_from_slice(&700u32.to_le_bytes());
        disc[entry + 22..entry + 25].copy_from_slice(&sector.to_le_bytes()[..3]);
    }
    for (name, sector) in [("ONE", 15usize), ("TWO", 1279)] {
        let file = pick(Machine::Bbc, "game.adl", &disc, name).unwrap().file;
        assert_eq!(file.bytes.len(), 700);
        for n in 0..3 {
            assert_eq!(usize::from(u16::from_le_bytes([file.bytes[n * 256], file.bytes[n * 256 + 1]])), sector + n, "{name}");
        }
    }
}

#[test]
fn a_tape_file_with_a_block_missing_or_damaged_is_left_out_and_said() {
    use crate::bbc_tape::tests::{cfs_block, uef};
    let block = |name: &str, number: u16, last: bool| cfs_block(name, 0x1900, 0x1900, number, &[number as u8 + 1; 40], last);
    let good = [block("GOOD", 0, false), block("GOOD", 1, true)].concat();
    let mut spoilt = block("BAD", 0, true);
    let end = spoilt.len() - 10;
    spoilt[end] ^= 1;
    for (bad, what) in [(spoilt, "a wrong byte"), ([block("BAD", 0, false), block("BAD", 2, true)].concat(), "a block missing"), (block("BAD", 0, false), "no end"), (block("BAD", 1, true), "no start")] {
        let both = uef(&[(0x0100, [bad.clone(), good.clone()].concat())]);
        let picked = pick(Machine::Electron, "t.uef", &both, "").unwrap();
        assert_eq!((picked.file.name.as_str(), picked.file.bytes.len()), ("GOOD", 80), "{what}");
        assert!(picked.says.iter().any(|s| s.contains("Not whole") && s.contains("BAD")), "{what}: {:?}", picked.says);
        assert!(pick(Machine::Electron, "t.uef", &both, "BAD").err().unwrap().contains("Not whole"), "{what}");
        assert!(pick(Machine::Electron, "t.uef", &uef(&[(0x0100, bad)]), "").err().unwrap().contains("Not whole"), "{what}");
    }
}

#[test]
fn an_atom_tape_file_with_a_block_missing_or_damaged_is_left_out_and_said() {
    let block = |number: u8, flag: u8| {
        let mut b = b"GAME\x0D".to_vec();
        b.extend([flag | 0x40, 0, number, 3, 0x29, 0, 0x29, 0, 1, 2, 3, 4]);
        b.push(b.iter().fold(0u8, |s, x| s.wrapping_add(*x)));
        [b"****".to_vec(), b].concat()
    };
    let tape = |blocks: &[Vec<u8>]| crate::bbc_tape::tests::uef(&[(0x0100, blocks.concat())]);
    let whole = tape(&[block(0, 0x80), block(1, 0xA0), block(2, 0x20)]);
    assert_eq!(pick(Machine::Atom, "t.uef", &whole, "").unwrap().file.bytes.len(), 12);
    let mut spoilt = block(1, 0xA0);
    *spoilt.last_mut().unwrap() ^= 1;
    for blocks in [vec![block(0, 0x80), block(2, 0x20)], vec![block(0, 0x80), spoilt.clone(), block(2, 0x20)], vec![block(0, 0x80), block(1, 0xA0)], vec![spoilt]] {
        assert!(pick(Machine::Atom, "t.uef", &tape(&blocks), "").err().unwrap().contains("Not whole"));
    }
}

#[test]
fn a_command_that_only_starts_like_run_is_a_files_own_name() {
    assert_eq!(command_target("*RUNNER").as_deref(), Some("RUNNER"));
    assert_eq!(command_target("*RUN GAME").as_deref(), Some("GAME"));
    assert_eq!(command_target("*RUN\"GAME\"").as_deref(), Some("GAME"));
}

#[test]
fn a_program_starts_once_the_interrupt_in_hand_is_done() {
    let Some(Rig2::Bbc(bbc)) = test_bbc(Machine::Bbc) else { panic!() };
    let mut rig = Rig::Bbc(Box::new(bbc));
    // Interrupts off, as in a handler, until the CLI after two NOPs.
    rig.acorn().poke(0x2000, &[0xEA, 0xEA, 0x58, 0xEA, 0xEA]);
    if let Rig::Bbc(m) = &mut rig {
        m.cpu.pc = 0x2000;
        m.cpu.i = true;
    }
    rig.jump(0x1900).unwrap();
    assert!(!rig.acorn().cpu().i && rig.acorn().cpu().pc == 0x1900);
    assert!(!rig.acorn().debug_ref().paused, "and the machine runs on");
}

#[test]
fn a_file_whose_start_is_elsewhere_is_taken_apart_but_not_run() {
    let dir = root("outside");
    let ssd = dir.join("part.ssd");
    std::fs::write(&ssd, crate::running::bbc_code_disc("part", &[0xA9, 1, 0x60], 0x1900, 0x8000)).unwrap();
    let project = dir.join("project");
    make(&project, &ssd, Machine::Bbc, "Claude Code").unwrap();
    let said = with_test_machines(test_bbc, || compare(&project, 5, json!([])));
    assert!(said.contains("isn't inside it") && said.contains("The same, every byte"), "{said}");
    assert!(rebuild::rounds(&project)[0].summary.contains("starts outside itself"));
}

#[test]
fn an_atom_program_and_the_endings_each_machine_takes() {
    let atm = crate::atom_machine::atm("HELLO", 0x2800, 0x2800, &[0xA9, 0x41, 0x60]);
    let picked = pick(Machine::Atom, "hello.atm", &atm, "").unwrap();
    assert_eq!((picked.file.name.as_str(), picked.file.load, picked.file.exec), ("HELLO", 0x2800, 0x2800));
    // Atom BASIC is said and not rebuilt.
    let basic = crate::atom_machine::atm("B", crate::atom_machine::TEXT_START, crate::atom_machine::BASIC_RUN, &[0x0D, 0xFF]);
    assert!(pick(Machine::Atom, "b.atm", &basic, "").err().unwrap().contains("BASIC program"));
    assert!(pick(Machine::Bbc, "hello.atm", &atm, "").is_err());
    assert!(pick(Machine::Atom, "hello.ssd", &atm, "").is_err());
    assert_eq!(Machine::for_ending("SSD"), Some(Machine::Bbc));
    assert_eq!(Machine::for_ending("uef"), None);
}

// ---------- The source ----------

/// Every case: the source made from a file assembles back to the file's bytes.
fn gives_back_all(machine: Machine, load: u16, exec: u16, bytes: &[u8]) {
    let segment = Segment { address: usize::from(load), bytes: bytes.to_vec(), name: "T".into() };
    let program = Program { machine, name: "T".into(), exec, says: vec!["One thing said.".into()] };
    let text = source(machine, "t", &segment, &program, &[exec]);
    let assembly = assemble_for(machine, Path::new("src/main.asm"), &text);
    assert!(assembly.ok(), "{:?}\n{text}", assembly.problems.first().map(|p| (&p.message, p.line)));
    let memory = assembled_memory(&assembly);
    for (i, byte) in bytes.iter().enumerate() {
        assert_eq!(memory[usize::from(load) + i], Some(*byte), "{machine:?} at offset {i} of {} bytes", bytes.len());
    }
}

#[test]
fn the_source_assembles_back_to_the_same_bytes_for_every_case() {
    let (load, small) = code(&bbc_program("P"));
    for machine in [Machine::Bbc, Machine::Electron, Machine::Atom] {
        gives_back_all(machine, load, load, &small);
        // Calls and hardware to name, indirect jumps, branches back and forward, zero page, the stack.
        let (low, calls) = code("        org $2000\nstart   lda #7\n        jsr $FFEE\n        jsr $FFE0\n        sta $FE40\n        lda $FE4D\n        ldx $B000,y\n        jmp ($FFFC)\n        lda $70\n        bne start\n        rts\n");
        gives_back_all(machine, low, low, &calls);
        // Data only, and one byte.
        gives_back_all(machine, 0x3000, 0x3000, &[0x60]);
        gives_back_all(machine, 0x3000, 0x3000, &[0x12, 0x34, 0x56]);
        // Bytes of every value, including the opcodes that jam the chip, in a run of 16K: the disassembler's own
        // check makes what won't assemble back into data.
        let blob: Vec<u8> = (0..16384u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 ^ (i >> 7) as u8).collect();
        gives_back_all(machine, 0x4000, 0x4000, &blob);
        let every: Vec<u8> = (0..=255u8).cycle().take(1024).collect();
        gives_back_all(machine, 0x1100, 0x1100, &every);
        // Up to the very top of memory.
        gives_back_all(machine, 0xFF00, 0xFF00, &(0..=255u8).collect::<Vec<_>>());
    }
}

#[test]
fn the_calls_and_the_hardware_are_named() {
    let (load, small) = code(&bbc_program("P"));
    let text = source(Machine::Bbc, "demo", &Segment { address: usize::from(load), bytes: small, name: "DEMO".into() }, &Program { machine: Machine::Bbc, name: "DEMO".into(), exec: load, says: Vec::new() }, &[load]);
    for word in ["OSWORD = $FFF1", "SYSVIA_ORA_NH = $FE4F", "jsr OSWORD", "lda SYSVIA_ORA_NH"] {
        assert!(text.contains(word), "{word} in\n{text}");
    }
    let atom = source(Machine::Atom, "a", &Segment { address: 0x2800, bytes: vec![0x20, 0xF4, 0xFF, 0x8D, 0x00, 0xB0, 0x60], name: "A".into() }, &Program { machine: Machine::Atom, name: "A".into(), exec: 0x2800, says: Vec::new() }, &[0x2800]);
    assert!(atom.contains("OSWRCH") && atom.contains("PPI_A"), "{atom}");
}

// ---------- The check ----------

#[test]
fn a_made_project_assembles_back_and_a_changed_byte_is_found() {
    let (_dir, project) = made_bbc("bytes", &bbc_program("P"));
    let settings = Settings::read(&project).unwrap();
    assert_eq!((settings.machine, settings.file.as_str(), settings.program.as_str()), (Machine::Bbc, "$.DEMO", "demo.ssd"));
    let text = std::fs::read_to_string(project.join(rebuild::SOURCE)).unwrap();
    assert!(text.contains("OSWORD"), "{text}");
    assert!(std::fs::read_to_string(project.join(rebuild::LOG_FILE)).unwrap().contains("$.DEMO"));
    let same = check_bytes(&project, &project).unwrap();
    assert!(same.same(), "{}", same.text());
    std::fs::write(project.join(rebuild::SOURCE), text.replacen("lda #$20", "lda #$21", 1)).unwrap();
    let changed = check_bytes(&project, &project).unwrap();
    assert!(!changed.same());
    assert_eq!(changed.total - changed.matching, 1);
    // The original on the disc is checked against its SHA-1 first.
    let disc = project.join("original/demo.ssd");
    let mut bytes = std::fs::read(&disc).unwrap();
    bytes[0x400] ^= 1;
    std::fs::write(&disc, bytes).unwrap();
    assert!(check_bytes(&project, &project).err().unwrap().contains("has been changed"));
}

#[test]
fn a_file_is_chosen_by_name_when_a_disc_has_several() {
    let loader = crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap();
    let disc = two_files("*FX 200,3", &loader, "GAME");
    let dir = root("choose");
    let ssd = dir.join("two.ssd");
    std::fs::write(&ssd, &disc).unwrap();
    assert!(make(&dir.join("a"), &ssd, Machine::Bbc, "Claude Code").is_err(), "the disc's only start is BASIC that names nothing");
    let settings = make_choosing(&dir.join("b"), &ssd, Machine::Bbc, "Claude Code", "GAME").unwrap();
    assert_eq!(settings.file, "$.GAME");
}

// ---------- The screens ----------

fn compare(project: &Path, frames: usize, keys: serde_json::Value) -> String {
    rebuild::call_in(project, project, "compare_screens", &json!({ "frames": frames, "keys": keys })).unwrap()
}

#[test]
fn the_original_and_the_rebuild_are_run_with_the_same_keys_and_their_screens_compared() {
    let (_dir, project) = made_bbc("screens", &bbc_program("P"));
    with_test_machines(test_bbc, || {
        let same = compare(&project, 20, json!([]));
        assert!(same.contains("The same picture after 20 frames"), "{same}");
        for picture in ["original", "rebuild", "different"] {
            assert!(project.join(format!(".limoniter/rebuild/round-1-{picture}.png")).is_file());
        }
        // The same keys at the same frames: Z is key &61, shown by the program.
        let pressed = compare(&project, 20, json!([{"frame": 5, "key": "z", "frames": 10}]));
        assert!(pressed.contains("The same picture"), "{pressed}");
        // A different letter on the rebuilt screen is seen.
        let file = project.join(rebuild::SOURCE);
        let text = std::fs::read_to_string(&file).unwrap();
        let other = text.replacen("lda #$20", "lda #$2A", 1);
        assert_ne!(text, other);
        std::fs::write(&file, other).unwrap();
        let differs = compare(&project, 20, json!([]));
        assert!(differs.contains("of the picture matches"), "{differs}");
        assert!(!differs.contains("The same picture"), "{differs}");
        // Keys decide what is drawn: with Z held the picture is not the one with nothing held.
        let (_, _, none) = picture(Machine::Bbc, 0x1900, 0x1900, &code(&bbc_program("P")).1, 20, &[]).unwrap();
        let (_, _, held) = picture(Machine::Bbc, 0x1900, 0x1900, &code(&bbc_program("P")).1, 20, &[KeyPress { frame: 2, key: 'z', hold: 40 }]).unwrap();
        assert_ne!(none, held, "the key scan shows the key");
    });
    let log = rebuild::rounds(&project);
    assert_eq!(log.len(), 3);
    assert!(log.iter().all(|r| r.check == "compare_screens" && r.screens.is_some()));
}

#[test]
fn the_electron_and_the_atom_are_run_too() {
    let programs = [(Machine::Electron, "        org $2000\nstart   lda #$FF\n        sta $5800\n        sta $5801\nforever jmp forever\n", "ssd"), (Machine::Atom, "        org $2800\nstart   lda #$55\n        sta $8000\n        sta $8001\nforever jmp forever\n", "atm")];
    for (machine, source, ending) in programs {
        let (load, bytes) = code(source);
        let dir = root(&format!("run-{}", machine.id()));
        let file = dir.join(format!("p.{ending}"));
        std::fs::write(&file, if ending == "atm" { crate::atom_machine::atm("P", load, load, &bytes) } else { crate::running::bbc_code_disc("p", &bytes, load, load) }).unwrap();
        let project = dir.join("project");
        make(&project, &file, machine, "Claude Code").unwrap();
        assert!(check_bytes(&project, &project).unwrap().same());
        let said = with_test_machines(test_all, || compare(&project, 10, json!([])));
        assert!(said.contains("The same picture"), "{machine:?}: {said}");
        let (_, _, blank) = with_test_machines(test_all, || picture(machine, load, load, &[0x4C, load as u8, (load >> 8) as u8], 10, &[]).unwrap());
        let (_, _, drawn) = with_test_machines(test_all, || picture(machine, load, load, &bytes, 10, &[]).unwrap());
        assert_ne!(blank, drawn, "{machine:?}: the program draws something");
    }
}

#[test]
fn without_the_persons_roms_it_says_so_and_compares_the_bytes() {
    let (_dir, project) = made_bbc("noroms", &bbc_program("P"));
    let said = compare(&project, 20, json!([]));
    assert!(said.contains("can't run here") && said.contains("ROMs"), "{said}");
    assert!(said.contains("The same, every byte"), "{said}");
    let log = rebuild::rounds(&project);
    assert_eq!(log.len(), 1);
    assert!(log[0].screens.is_none() && log[0].summary.contains("no ROMs"), "{:?}", log[0]);
}

#[test]
fn keys_are_taken_for_the_machine() {
    let keys = rebuild::keys_from_for(Machine::Bbc, &json!({"keys": [{"frame": 1, "key": "Enter"}, {"frame": 2, "key": "a", "frames": 3}, {"frame": 3, "key": "Space"}]})).unwrap();
    assert_eq!(keys.len(), 3);
    assert!(rebuild::keys_from_for(Machine::Atom, &json!({"keys": [{"frame": 1, "key": "banana"}]})).is_err());
    let original = Original::read_for(Machine::Atom, "a.atm", &crate::atom_machine::atm("A", 0x2800, 0x2800, &[0x60]), "").unwrap();
    assert_eq!((original.kind, original.starts), (rebuild::Kind::Acorn, vec![0x2800]));
    assert_eq!(Settings::from_text(&Settings { program: "a.atm".into(), sha1: "0".into(), machine: Machine::Atom, file: "A".into(), agent: String::new() }.to_text()).unwrap().machine, Machine::Atom);
}

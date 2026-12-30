//! Running programs: where they run, the box that asks, and real emulators where one is installed.

use super::tests::app_with;
use super::*;
use crate::deploy::{Device, Place};

fn listing(app: &mut Limoniter, lines: &[&str], machine: basic::Machine) {
    app.new_document();
    app.doc().text.set_content(lines.iter().map(|l| l.to_string()).collect());
    app.doc().listing_of = Some((machine, "test".into()));
}

#[test]
fn the_first_run_asks_where_and_the_answer_is_remembered() {
    let (mut app, _ctx) = app_with("");
    listing(&mut app, &["10 PRINT \"HI\""], basic::Machine::Spectrum);
    app.run_on_machine();
    let Dialog::Run(boxed) = &app.dialog else { panic!("it asks where") };
    let run_host::RunBox::Where { runnable, .. } = boxed.as_ref() else { panic!("it asks where") };
    assert_eq!(runnable.machine, crate::running::Machine::Spectrum48);
    // The built-in Spectrum takes it; with nothing else set up, it's the only place (the built-in 2600 says no, and
    // so does Fuse in Limoniter's window, with no core downloaded).
    let targets = app.targets_for(runnable);
    assert_eq!(targets.len(), 3);
    assert!(targets[0].2.is_ok());
    assert!(targets[1].2.is_err());
    assert_eq!(targets[2].0, run_host::Target::Retro(crate::running::Machine::Spectrum48));
    assert!(targets[2].2.is_err());
    let run = (**runnable).clone();
    app.close_dialog();
    app.running.defaults.push(("spectrum48".into(), run_host::BUILT_IN_NAME.into()));
    app.run_on_machine();
    assert!(matches!(app.dialog, Dialog::None), "the second time it doesn't ask");
    assert!(app.running.sessions.iter().any(|s| s.target == run_host::BUILT_IN_NAME && s.file == run.name));
    assert!(app.running.to_settings().contains("run_on=spectrum48\u{1}Built-in Spectrum"));
    app.stop_all_sessions();
    assert!(app.running.sessions.is_empty());
}

/// A 2600 cartridge's source: the built-in 2600 is offered for it (and the Spectrum isn't), and runs it beside the
/// source, drawing its frames.
#[test]
fn the_built_in_2600_runs_a_cartridge_s_source() {
    let (mut app, _ctx) = app_with("run_on=atari2600\u{1}Built-in Atari 2600\n");
    crate::highlight::load_now();
    app.new_document();
    app.doc().untitled = "rainbow.asm".into();
    app.doc().text.set_content(crate::atari2600::STARTER.lines().map(str::to_string).collect());
    app.doc().update_syntax();
    let run = app.runnable().expect("it builds").expect("a cartridge");
    assert_eq!(run.machine, crate::running::Machine::Atari2600);
    let targets = app.targets_for(&run);
    let said = |name: &str| targets.iter().find(|(_, n, _)| n == name).map(|(.., s)| s.clone()).unwrap();
    assert!(said(run_host::BUILT_IN_2600_NAME).is_ok());
    assert!(said(run_host::BUILT_IN_NAME).is_err());
    app.run_on_machine();
    assert!(matches!(app.dialog, Dialog::None), "{:?}", app.running.note);
    let session = app.running.sessions.iter_mut().find(|s| s.target == run_host::BUILT_IN_2600_NAME).expect("it runs");
    let run_host::SessionKind::Atari2600 { machine, .. } = &mut session.kind else { panic!() };
    for _ in 0..5 {
        machine.frame().unwrap();
    }
    assert!(machine.frames >= 4);
    assert!(machine.picture().chunks(4).any(|p| p[..3] != [0, 0, 0]), "something drawn");
}

#[test]
fn plain_text_is_run_as_the_basic_chosen() {
    let (mut app, _ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\n");
    app.new_document();
    app.doc().text.set_content(vec!["10 PRINT \"HI\"".into()]);
    app.run_on_machine();
    assert!(matches!(&app.dialog, Dialog::Run(b) if matches!(b.as_ref(), run_host::RunBox::Which { .. })), "it asks which BASIC");
    let id = app.docs[app.active].id;
    app.close_dialog();
    // As choosing ZX Spectrum 48K BASIC does.
    app.doc().listing_of = Some((basic::Machine::Spectrum, "test".into()));
    app.run_on_machine();
    assert!(app.running.sessions.iter().any(|s| matches!(s.kind, run_host::SessionKind::BuiltIn { doc_id, .. } if doc_id == id)));
}

#[test]
fn places_that_cant_take_a_program_say_why() {
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![
        Device { name: "VICE".into(), place: Place::Emulator { emulator: "vice".into(), program: "x64sc".into(), options: String::new() }, preset: None, eject: false },
        Device { name: "Next".into(), place: Place::NextSync { folder: "/".into(), inbox: String::new(), run: false }, preset: None, eject: false },
        Device { name: "Card".into(), place: Place::Folder { path: "/tmp".into() }, preset: None, eject: false },
    ];
    let next = crate::running::Runnable::from_listing(&["10 LAYER 2,1"], basic::Machine::Next, "n").unwrap();
    let targets = app.targets_for(&next);
    let said = |name: &str| targets.iter().find(|(_, n, _)| n == name).map(|(.., s)| s.clone()).unwrap();
    assert!(said(run_host::BUILT_IN_NAME).is_err(), "the built-in Spectrum isn't a Next");
    assert_eq!(said("VICE").unwrap_err(), "VICE doesn't run ZX Spectrum Next programs.");
    assert!(said("Next").is_ok());
    assert!(said("Card").is_ok(), "a card or folder takes anything");
}

/// A real ZEsarUX, where LIMONITER_ZESARUX says where one is: run starts it with the program, which prints; run
/// again loads the next program into the same one.
#[test]
fn a_program_runs_on_a_real_zesarux() {
    let Some(program) = std::env::var_os("LIMONITER_ZESARUX") else {
        return;
    };
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "ZEsarUX".into(), place: Place::Emulator { emulator: "zesarux".into(), program: program.into(), options: "--vo null --ao null".into() }, preset: None, eject: false }];
    listing(&mut app, &["10 PRINT \"HELLO\"", "20 GO TO 20"], basic::Machine::Spectrum);
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None));
    let port = match &app.running.sessions[0].kind {
        run_host::SessionKind::App { port: Some(port), .. } => *port,
        _ => panic!("it's reachable"),
    };
    let screen_says = |text: &str| {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(40) {
            if let Ok(mut link) = crate::machine_link::Zrcp::connect(port)
                && link.screen_text().is_ok_and(|screen| screen.contains(text))
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        false
    };
    assert!(screen_says("HELLO"), "the program ran and printed");
    // Its BASIC comes out through the remote protocol, too.
    let running = app.active;
    app.take_machine_basic();
    let lines: Vec<String> = (0..app.docs[app.active].text.line_count()).map(|i| app.docs[app.active].text.line(i).to_string()).collect();
    assert_eq!(lines, ["  10 PRINT \"HELLO\"", "  20 GO TO 20"]);
    app.active = running;
    let pid = match &app.running.sessions[0].kind {
        run_host::SessionKind::App { child: Some(child), .. } => child.id(),
        _ => unreachable!(),
    };
    listing(&mut app, &["10 PRINT \"AGAIN\"", "20 GO TO 20"], basic::Machine::Spectrum);
    app.run_on_target(run_host::Target::Device(0));
    assert_eq!(app.running.sessions.len(), 1);
    assert!(matches!(&app.running.sessions[0].kind, run_host::SessionKind::App { child: Some(child), .. } if child.id() == pid), "loaded into the same ZEsarUX");
    assert!(screen_says("AGAIN"), "the second program ran there");
    // A listing put in while a program runs stops it with BREAK, goes in, and is RUN.
    listing(&mut app, &["10 PRINT \"PUT BACK\"", "20 GO TO 20"], basic::Machine::Spectrum);
    app.put_machine_basic();
    assert!(matches!(app.dialog, Dialog::None), "{:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
    assert!(screen_says("PUT BACK"), "the listing put in was run");
    app.stop_all_sessions();
}

/// A real VICE, where LIMONITER_VICE says where x64sc is (and LIMONITER_VICE_OPTIONS anything it needs, such as
/// where its ROMs are): run starts it with the program, which prints; its BASIC comes out as a listing, and an
/// edited one goes back in and runs.
#[test]
fn a_program_runs_on_a_real_vice_and_its_basic_goes_both_ways() {
    let Some(program) = std::env::var_os("LIMONITER_VICE") else {
        return;
    };
    let options = std::env::var("LIMONITER_VICE_OPTIONS").unwrap_or_default();
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "VICE".into(), place: Place::Emulator { emulator: "vice".into(), program: program.into(), options }, preset: None, eject: false }];
    listing(&mut app, &["10 PRINT \"HELLO\"", "20 GOTO 20"], basic::Machine::Commodore(basic::CbmMachine::C64));
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
    let (reach, machine, _) = app.reachable().expect("VICE can be reached");
    let screen_says = |app: &mut Limoniter, text: &str| {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(60) {
            let seen = app.screen_of(reach, machine);
            if std::env::var_os("LIMONITER_DEBUG").is_some() {
                eprintln!("{seen:?}");
            }
            if seen.is_ok_and(|lines| lines.iter().any(|line| line.contains(text))) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        false
    };
    assert!(screen_says(&mut app, "HELLO"), "the program ran and printed");
    app.take_machine_basic();
    let lines: Vec<String> = (0..app.docs[app.active].text.line_count()).map(|i| app.docs[app.active].text.line(i).to_string()).collect();
    assert_eq!(lines, ["10 PRINT \"HELLO\"", "20 GOTO 20"]);
    // Putting it back while it runs is fine on a C64, as the RUN typed after starts it afresh.
    app.doc().text.set_content(vec!["10 PRINT \"AGAIN\"".into(), "20 GOTO 20".into()]);
    app.put_machine_basic();
    assert!(matches!(app.dialog, Dialog::None));
    assert!(screen_says(&mut app, "AGAIN"), "the program put back ran");
    app.stop_all_sessions();
}

/// An add-on's on_run runs just before a run, and what runs is the document as it left it.
#[test]
fn an_add_on_can_change_a_listing_before_it_runs() {
    let dir = std::env::temp_dir().join(format!("limoniter-run-addon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(crate::addons::FOLDER)).unwrap();
    let addon = dir.join(crate::addons::FOLDER).join("Shout.rhai");
    std::fs::write(&addon, "//! name: Shout\n//! on_run: before_running\nfn before_running() { replace_all(\"quiet\", \"LOUD\"); }\n").unwrap();
    let (mut app, ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\n");
    app.addons = crate::addons::AddOns::new(Some(dir.clone()));
    app.addons.refresh();
    app.addons.set_on(&addon, true);
    listing(&mut app, &["10 PRINT \"quiet\""], basic::Machine::Spectrum);
    app.run_on_machine();
    let began = std::time::Instant::now();
    while app.running.sessions.is_empty() {
        super::tests::draw(&mut app, &ctx, Vec::new());
        assert!(began.elapsed() < Duration::from_secs(30), "it never ran");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.docs[app.active].text.line(0).as_ref(), "10 PRINT \"LOUD\"");
    let run_host::SessionKind::BuiltIn { machine, .. } = &mut app.running.sessions[0].kind else { panic!() };
    for _ in 0..50 {
        machine.frame().unwrap();
    }
    let screen = crate::zx_machine::screen_text(|address| machine.peek(address));
    assert!(screen.iter().any(|row| row == "LOUD"), "{screen:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Emulators that can't be reached while they run, where LIMONITER_<NAME> says where each is: run starts it with
/// the program and it's still running a few seconds later. LIMONITER_GRAB names a folder to put a picture of the
/// screen in, to look at.
#[test]
fn programs_start_on_real_emulators_that_cant_be_reached() {
    let cases: [(&str, &str, &[&str], basic::Machine); 3] = [
        ("LIMONITER_FUSE", "fuse", &["10 BORDER 2: PRINT \"FUSE\"", "20 GO TO 20"], basic::Machine::Spectrum),
        ("LIMONITER_FUSE_128", "fuse", &["10 PRINT \"SECOND\"", "20 GO TO 20"], basic::Machine::Spectrum),
        ("LIMONITER_B2", "b2", &["10 PRINT \"B2\"", "20 GOTO 20"], basic::Machine::Bbc),
    ];
    for (variable, emulator, lines, machine) in cases {
        let Some(program) = std::env::var_os(variable) else {
            continue;
        };
        let (mut app, _ctx) = app_with("");
        app.sends.devices = vec![Device { name: emulator.into(), place: Place::Emulator { emulator: emulator.into(), program: program.into(), options: std::env::var(format!("{variable}_OPTIONS")).unwrap_or_default() }, preset: None, eject: false }];
        listing(&mut app, lines, machine);
        app.run_on_target(run_host::Target::Device(0));
        assert!(matches!(app.dialog, Dialog::None), "{variable}");
        std::thread::sleep(Duration::from_secs(6));
        app.check_sessions();
        assert_eq!(app.running.sessions.len(), 1, "{variable}: still running");
        assert!(matches!(app.dialog, Dialog::None), "{variable}: {:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
        if let Some(folder) = std::env::var_os("LIMONITER_GRAB") {
            let _ = crate::platform::command("import").args(["-window", "root"]).arg(PathBuf::from(folder).join(format!("{variable}.png"))).status();
        }
        app.stop_all_sessions();
    }
}

/// openMSX, where LIMONITER_OPENMSX says where it is, runs a cartridge.
#[test]
fn a_cartridge_starts_on_a_real_openmsx() {
    let Some(program) = std::env::var_os("LIMONITER_OPENMSX") else {
        return;
    };
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "openMSX".into(), place: Place::Emulator { emulator: "openmsx".into(), program: program.into(), options: String::new() }, preset: None, eject: false }];
    // A 16K cartridge that only says hello to the cartridge slot: "AB", its start address, and a loop there.
    let mut rom = vec![0u8; 0x4000];
    rom[0..4].copy_from_slice(&[b'A', b'B', 0x10, 0x40]);
    rom[0x10..0x13].copy_from_slice(&[0x18, 0xFE, 0x00]);
    app.new_document();
    app.docs[app.active].hex.load(rom);
    app.docs[app.active].hex_mode = true;
    app.docs[app.active].path = Some(std::env::temp_dir().join("hello.rom"));
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
    std::thread::sleep(Duration::from_secs(6));
    app.check_sessions();
    assert_eq!(app.running.sessions.len(), 1, "still running");
    if let Some(folder) = std::env::var_os("LIMONITER_GRAB") {
        let _ = crate::platform::command("import").args(["-window", "root"]).arg(PathBuf::from(folder).join("openmsx.png")).status();
    }
    app.stop_all_sessions();
}

fn z80_source(app: &mut Limoniter, lines: &[&str]) {
    crate::highlight::load_now();
    app.new_document();
    app.doc().untitled = "border.asm".into();
    app.doc().text.set_content(lines.iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
}

/// What F9 says it made: an Amiga program is a program, not a tape, and Limoniter's own builds give their bytes.
#[test]
fn what_was_made_is_named_for_what_it_is() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-made-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("demo.s");
    std::fs::write(&path, "start:  move.w #$0f00,$dff180\n        moveq #0,d0\n        lea $dff000,a5\n        rts\n").unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M68k), "{}", app.doc().language_name());
    let made = app.runnable();
    let said = app.script_output.join("\n");
    assert!(said.contains("A program was made: demo.exe for the Amiga") && !said.contains("tape"), "{said} {:?}", made.map(|r| r.map(|r| r.name)));
    app.script_output.clear();
    z80_source(&mut app, &["  org 32768", "start: ld a,2", "  out ($fe),a", "  ld hl,$4000", "  ld (hl),$ff", "loop: jr loop"]);
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::Z80), "{}", app.doc().language_name());
    let _ = app.runnable();
    let said = app.script_output.join("\n");
    assert!(said.contains("bytes from $8000") && said.contains(".tap for the ZX Spectrum 48K"), "{said}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn z80_source_is_assembled_and_runs_on_the_built_in_spectrum() {
    let (mut app, _ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\n");
    z80_source(&mut app, &["  org 32768", "start: ld a,2", "  out ($fe),a", "  ld hl,$4000", "  ld (hl),$ff", "loop: jr loop"]);
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::Z80), "{}", app.doc().language_name());
    app.assembly_tick();
    assert!(app.doc().text.code.is_some(), "assembler source gets its marks");
    app.run_on_machine();
    assert!(matches!(app.dialog, Dialog::None));
    assert!(app.script_output.iter().any(|l| l.contains("for the ZX Spectrum 48K")), "{:?}", app.script_output);
    let session = app.running.sessions.iter_mut().find(|s| s.target == run_host::BUILT_IN_NAME).expect("it runs");
    let run_host::SessionKind::BuiltIn { machine, .. } = &mut session.kind else { panic!() };
    let mut ran = false;
    for _ in 0..50 * 20 {
        machine.frame().unwrap();
        if machine.peek(0x4000) == 0xFF {
            ran = true;
            break;
        }
    }
    assert!(ran, "the code loaded from the tape and ran");
    app.stop_all_sessions();
}

/// The rainbow example: bright paper stripes in rainbow order, one colour on per row and per column, moving.
#[test]
fn the_rainbow_example_colours_the_screen_in_diagonal_stripes() {
    let (mut app, _ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\n");
    let text = include_str!("asm/testdata/rainbow.asm");
    z80_source(&mut app, &text.lines().collect::<Vec<_>>());
    app.run_on_machine();
    let session = app.running.sessions.iter_mut().find(|s| s.target == run_host::BUILT_IN_NAME).expect("it runs");
    let run_host::SessionKind::BuiltIn { machine, .. } = &mut session.kind else { panic!() };
    let rainbow = [64 + 2 * 8, 64 + 6 * 8, 64 + 4 * 8, 64 + 5 * 8, 64 + 8, 64 + 3 * 8];
    let at = |machine: &crate::zx_machine::BuiltIn, row: u16, column: u16| machine.peek(0x5800 + row * 32 + column);
    let mut seen = None;
    for _ in 0..50 * 20 {
        machine.frame().unwrap();
        if rainbow.contains(&at(machine, 23, 31)) {
            seen = Some(at(machine, 0, 0));
            break;
        }
    }
    let first = seen.expect("the stripes were drawn");
    let index = rainbow.iter().position(|c| *c == first).unwrap();
    for (row, column) in [(0, 1), (1, 0), (5, 7), (23, 31)] {
        assert_eq!(at(machine, row, column), rainbow[(index + usize::from(row + column)) % 6], "row {row}, column {column}");
    }
    for _ in 0..10 {
        machine.frame().unwrap();
    }
    assert_ne!(at(machine, 0, 0), first, "the stripes move");
    app.stop_all_sessions();
}

#[test]
fn every_processor_can_have_its_own_assembler_chosen_and_it_is_kept() {
    let (mut app, _ctx) = app_with("");
    app.open_assembler_box();
    let Dialog::Assembler(state) = &app.dialog else { panic!("the box opens with no source in front") };
    assert_eq!(state.rows.iter().map(|r| r.cpu).collect::<Vec<_>>(), crate::assemblers::Cpu::ALL, "every processor is offered");
    assert!(state.rows.iter().all(|r| r.chosen == crate::assemblers::Choice::Own), "Limoniter's own to begin with");
    z80_source(&mut app, &["  org 32768", "  ld a,1", "  ld b,a", "  ex de,hl", "  ret"]);
    app.open_assembler_box();
    let Dialog::Assembler(state) = &mut app.dialog else { panic!() };
    assert_eq!(state.rows[state.showing].cpu, crate::assemblers::Cpu::Z80, "it opens on the source's processor");
    state.rows[1].chosen = crate::assemblers::Choice::Program { id: "acme", path: "/usr/bin/acme".into() };
    let rows: Vec<_> = state.rows.iter().map(|r| (r.cpu, r.chosen.clone())).collect();
    app.dialog = Dialog::None;
    for (cpu, choice) in rows {
        app.set_assembler(cpu, &choice);
    }
    assert!(matches!(app.assembler_for(crate::assemblers::Cpu::M6502), crate::assemblers::Choice::Program { id: "acme", .. }));
    assert_eq!(app.assembler_for(crate::assemblers::Cpu::Z80), crate::assemblers::Choice::Own);
    let kept = app.running.to_settings();
    assert!(kept.contains("assembler=6502\u{1}acme\u{2}/usr/bin/acme"), "{kept}");
}

#[test]
fn a_basic_listing_stops_at_its_breakpoints_on_the_built_in_spectrum() {
    crate::highlight::load_now();
    let (mut app, ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\n");
    listing(&mut app, &["10 LET a=1", "20 LET a=a+1: LET b=a*2", "30 GO TO 20"], basic::Machine::Spectrum);
    let id = highlight::engine().and_then(|e| e.names().iter().find(|(n, _)| n == highlight::BASIC_SINCLAIR).map(|(_, s)| *s)).unwrap();
    app.doc().set_language(Language::Named(id));
    app.doc().update_syntax();
    app.assembly_tick();
    assert!(app.doc().text.code.is_some(), "a Spectrum listing can have breakpoints");
    app.doc().text.code.as_mut().unwrap().breakpoints.insert(1);
    app.run_on_target(run_host::Target::BuiltIn);
    assert_eq!(app.running.sessions.len(), 1, "{:?}", app.script_output);
    let mut stopped = None;
    for _ in 0..200 {
        ctx.run_ui(Default::default(), |ui| app.machine_panel(ui)).textures_delta.clear();
        if let run_host::SessionKind::BuiltIn { machine, .. } = &mut app.running.sessions[0].kind {
            for _ in 0..5 {
                machine.frame().unwrap();
            }
        }
        stopped = app.doc().text.code.as_ref().and_then(|c| c.stopped);
        if stopped.is_some() {
            break;
        }
    }
    assert_eq!(stopped, Some(1), "stopped at line 20, the listing's second line");
    let run_host::SessionKind::BuiltIn { machine, .. } = &mut app.running.sessions[0].kind else { panic!() };
    assert_eq!(machine.basic_stopped, Some((20, 1)));
    app.stop_all_sessions();
}

#[test]
fn source_is_assembled_to_just_its_bytes() {
    let (mut app, _ctx) = app_with("");
    z80_source(&mut app, &["  org 40000", "  ld a,2", "  ex de,hl", "  ld b,a", "data: db 1,2,3", "start: ret", "  end start"]);
    let (bytes, low, start) = app.assembled_bytes().unwrap();
    assert_eq!(bytes, [0x3E, 2, 0xEB, 0x47, 1, 2, 3, 0xC9], "no loader, no header");
    assert_eq!((low, start), (40000, 40007));
    // Even for the Next, where it would otherwise be a .nex.
    z80_source(&mut app, &["  device zxspectrumnext", "  org $8000", "  nextreg 7,3", "  ld a,1", "  ld b,a", "  ret"]);
    assert_eq!(app.assembled_bytes().unwrap().0, [0xED, 0x91, 7, 3, 0x3E, 1, 0x47, 0xC9]);
    z80_source(&mut app, &["  org 32768", "  ex de,hl", "  ld b,a", "  ld q,1"]);
    assert_eq!(app.assembled_bytes().unwrap_err(), None, "problems go in the Output panel");
    assert!(app.script_output.iter().any(|l| l.contains("border.asm(4)")), "{:?}", app.script_output);
}

#[test]
fn assembler_problems_are_listed_marked_and_gone_to() {
    let (mut app, _ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\n");
    z80_source(&mut app, &["  org 32768", "  ld a,1", "  ld q,1", "  jp nowhere"]);
    app.run_on_machine();
    assert!(app.running.sessions.is_empty(), "nothing runs");
    assert!(matches!(app.dialog, Dialog::None), "no box: the problems are in the Output panel");
    let problems = app.doc().text.code.as_ref().unwrap().problems.clone();
    assert_eq!(problems.iter().map(|p| p.0).collect::<Vec<_>>(), vec![2, 3]);
    let listed: Vec<&String> = app.script_output.iter().filter(|l| crate::assemblers::problem_line(l).is_some()).collect();
    assert_eq!(listed.len(), 2, "{:?}", app.script_output);
    assert!(listed[1].contains("border.asm(4): nowhere isn't defined"), "{listed:?}");
    assert_eq!(app.doc().text.caret_line, 2, "the cursor goes to the first");
    app.go_to_place("border.asm", 4);
    assert_eq!(app.doc().text.caret_line, 3);
}

#[test]
fn next_source_becomes_a_nex_file() {
    let (mut app, _ctx) = app_with("");
    z80_source(&mut app, &["  device zxspectrumnext", "  org $8000", "start: nextreg 7,3", "  ld a,2", "  out ($fe),a", "  jr start"]);
    assert!(app.doc_cpu(app.active).is_some(), "{}", app.doc().language_name());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Next, crate::running::Format::Nex, "border.nex"));
    assert!(app.suits(run_host::Target::BuiltIn, &run).is_err(), "the built-in Spectrum isn't a Next");
}

#[test]
fn source_for_the_6502_becomes_a_commodore_64_program() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    app.doc().untitled = "border.asm".into();
    app.doc().text.set_content(["  *=$c000", "start lda #2", "  sta $d020", "  ldx #0", "- inx", "  bne -", "  rts"].iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M6502), "{}", app.doc().language_name());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::C64, crate::running::Format::Prg, "border.prg"));
}

#[test]
fn source_for_the_6502_that_calls_the_bbcs_mos_runs_on_a_bbc_disc() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    app.doc().untitled = "hello.asm".into();
    let source = ["  *=$2000", "start ldx #0", "- lda message,x", "  beq +", "  jsr $ffee", "  inx", "  bne -", "+ rts", "message !text \"HELLO\",13,10,0"];
    app.doc().text.set_content(source.iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M6502), "{}", app.doc().language_name());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Bbc, crate::running::Format::Ssd, "hello.ssd"));
    // b2 takes it, and VICE doesn't.
    app.sends.devices = vec![
        Device { name: "b2".into(), place: Place::Emulator { emulator: "b2".into(), program: "b2".into(), options: String::new() }, preset: None, eject: false },
        Device { name: "VICE".into(), place: Place::Emulator { emulator: "vice".into(), program: "x64sc".into(), options: String::new() }, preset: None, eject: false },
    ];
    assert!(app.suits(run_host::Target::Device(0), &run).is_ok());
    assert!(app.suits(run_host::Target::Device(1), &run).is_err());
}

#[test]
fn source_for_the_6809_runs_as_a_color_computer_binary() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-6809-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("hello.asm");
    std::fs::write(&path, " org $3000\nstart ldx #$400\n lda #$41\nloop sta ,x+\n cmpx #$600\n bne loop\n leay 2,y\n pshs a,b\n rts\n end start\n").unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M6809), "{}", app.doc().language_name());
    // F9 runs it as a Color Computer program, in XRoar; Assemble and save saves it.
    let run = app.assemble_to_run(crate::assemblers::Cpu::M6809, true).unwrap();
    assert_eq!((run.machine, run.format), (crate::running::Machine::CoCo, crate::running::Format::CocoBin));
    assert_eq!(crate::running::Runnable::from_file("hello.bin", run.bytes.to_vec()).map(|r| r.machine), Some(crate::running::Machine::CoCo), "known again from its bytes");
    assert_eq!(crate::running::Runnable::from_file("other.bin", vec![1, 2, 3]).map(|r| r.machine), None, "any other .bin isn't");
    app.assemble_and_save();
    let saved = std::fs::read(folder.join("hello.bin")).expect("saved beside the source");
    assert_eq!(&saved[..5], &[0, 0, 17, 0x30, 0x00]);
    assert_eq!(&saved[saved.len() - 5..], &[0xFF, 0, 0, 0x30, 0x00]);
    assert!(app.script_output.iter().any(|l| l.starts_with("Saved ")), "{:?}", app.script_output);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn source_for_the_68000_is_saved_as_a_binary() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-68k-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("copper.s");
    std::fs::write(&path, "\torg $40000\nstart:\tmove.w #$0f00,$dff180\n\tlea data(pc),a0\n\tmoveq #3,d0\nloop:\tmove.l (a0)+,d1\n\tdbra d0,loop\n\trts\ndata:\tdc.l 1,2,3,4\n").unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M68k), "{}", app.doc().language_name());
    app.run_on_machine();
    let saved = std::fs::read(folder.join("copper.bin")).expect("saved beside the source");
    assert_eq!(&saved[..8], &[0x33, 0xFC, 0x0F, 0x00, 0x00, 0xDF, 0xF1, 0x80]);
    assert_eq!(saved.len(), 8 + 4 + 2 + 2 + 4 + 2 + 16);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A real ZEsarUX, where LIMONITER_ZESARUX says where one is: Z80 source run there stops at its breakpoint, with
/// the line marked, steps, and carries on to the next.
#[test]
fn assembler_source_is_debugged_in_a_real_zesarux() {
    let Some(program) = std::env::var_os("LIMONITER_ZESARUX") else {
        return;
    };
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![Device { name: "ZEsarUX".into(), place: Place::Emulator { emulator: "zesarux".into(), program: program.into(), options: "--vo null --ao null".into() }, preset: None, eject: false }];
    z80_source(&mut app, &["  org 32768", "start: ld a,7", "  ld bc,$1234", "  call sub", "  ld de,$5678", "loop: jr loop", "sub: ld hl,$abcd", "  ret"]);
    app.assembly_tick();
    app.doc().text.code.as_mut().unwrap().breakpoints.insert(2);
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", app.script_output);
    let stopped_at = |app: &mut Limoniter, ctx: &egui::Context| {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(30) {
            ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
            if let Some(line) = app.doc().text.code.as_ref().and_then(|c| c.stopped) {
                return Some(line);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    };
    assert_eq!(stopped_at(&mut app, &ctx), Some(2), "stopped at its breakpoint, on line 3");
    let debugging = |app: &mut Limoniter| match &mut app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.ask(crate::remote_debug::Ask::Step),
        _ => panic!("it's being debugged"),
    };
    debugging(&mut app);
    ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
    assert_eq!(stopped_at(&mut app, &ctx), Some(3), "a step on, at the CALL");
    app.stop_all_sessions();
}

/// A real VICE, where LIMONITER_VICE says where x64sc is (and LIMONITER_VICE_OPTIONS anything it needs): 6502
/// source run there stops at its breakpoint, steps, and steps over a JSR.
#[test]
fn assembler_source_is_debugged_in_a_real_vice() {
    let Some(program) = std::env::var_os("LIMONITER_VICE") else {
        return;
    };
    let options = std::env::var("LIMONITER_VICE_OPTIONS").unwrap_or_default();
    crate::highlight::load_now();
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![Device { name: "VICE".into(), place: Place::Emulator { emulator: "vice".into(), program: program.into(), options }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "colours.asm".into();
    app.doc().text.set_content(["  *=$c000", "start lda #7", "  ldx #$12", "  jsr sub", "  ldy #$34", "loop jmp loop", "sub inx", "  rts"].iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
    app.assembly_tick();
    app.doc().text.code.as_mut().unwrap().breakpoints.insert(2);
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", app.script_output);
    let stopped_at = |app: &mut Limoniter| {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(40) {
            ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
            if let Some(line) = app.doc().text.code.as_ref().and_then(|c| c.stopped) {
                return Some(line);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    };
    assert_eq!(stopped_at(&mut app), Some(2), "stopped at its breakpoint, on line 3");
    let memory = match &app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.stopped.clone().and_then(|s| s.memory),
        _ => None,
    };
    assert_eq!(memory.map(|m| (m.len(), m[0xC000], m[0xC001])), Some((65536, 0xA9, 7)), "VICE's memory comes with the stop: LDA #7 at $C000");
    let ask = |app: &mut Limoniter, ask: crate::remote_debug::Ask| match &mut app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.ask(ask),
        _ => panic!("it's being debugged"),
    };
    ask(&mut app, crate::remote_debug::Ask::Step);
    ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
    assert_eq!(stopped_at(&mut app), Some(3), "a step on, at the JSR");
    ask(&mut app, crate::remote_debug::Ask::StepOver);
    ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
    assert_eq!(stopped_at(&mut app), Some(4), "over the JSR");
    let words = match &app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.stopped.clone().map(|s| s.words.join(" ")).unwrap_or_default(),
        _ => String::new(),
    };
    assert!(words.contains("X 13"), "the subroutine ran: {words}");
    app.stop_all_sessions();
}

/// With LIMONITER_XROAR naming XRoar, and LIMONITER_XROAR_OPTIONS its ROMs (-bas, -extbas): 6809 source stops at
/// its breakpoint, steps, steps over a JSR, and gives its registers and memory.
#[test]
fn assembler_source_is_debugged_in_a_real_xroar() {
    let Some(program) = std::env::var_os("LIMONITER_XROAR") else {
        return;
    };
    let options = std::env::var("LIMONITER_XROAR_OPTIONS").unwrap_or_default();
    crate::highlight::load_now();
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![Device { name: "XRoar".into(), place: Place::Emulator { emulator: "xroar".into(), program: program.into(), options }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "colours.s09".into();
    app.doc().text.set_content(["  org $3000", "start lda #7", "  ldx #$1234", "  jsr sub", "  ldb #9", "loop bra loop", "sub leax 1,x", "  rts", "  end start"].iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M6809), "{}", app.doc().language_name());
    app.assembly_tick();
    app.doc().text.code.as_mut().unwrap().breakpoints.insert(2);
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", app.script_output);
    let stopped_at = |app: &mut Limoniter| {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(40) {
            ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
            if let Some(line) = app.doc().text.code.as_ref().and_then(|c| c.stopped) {
                return Some(line);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    };
    let stop = |app: &Limoniter| match &app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.stopped.clone(),
        _ => None,
    };
    assert_eq!(stopped_at(&mut app), Some(2), "stopped at its breakpoint, on line 3");
    let at = stop(&app).unwrap();
    assert!(at.words.contains(&"A 07".to_string()), "{:?}", at.words);
    assert_eq!(at.memory.map(|m| (m[0x3000], m[0x3001])), Some((0x86, 7)), "LDA #7 at $3000, in XRoar's memory");
    let ask = |app: &mut Limoniter, ask: crate::remote_debug::Ask| match &mut app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.ask(ask),
        _ => panic!("it's being debugged"),
    };
    ask(&mut app, crate::remote_debug::Ask::Step);
    ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
    assert_eq!(stopped_at(&mut app), Some(3), "a step on, at the JSR");
    ask(&mut app, crate::remote_debug::Ask::StepOver);
    ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
    assert_eq!(stopped_at(&mut app), Some(4), "over the JSR");
    assert!(stop(&app).unwrap().words.contains(&"X 1235".to_string()), "the subroutine ran");
    app.stop_all_sessions();
}

/// With LIMONITER_HATARI naming Hatari and LIMONITER_HATARI_OPTIONS its TOS: 68000 source stops at its
/// breakpoint, where it is in the program, and steps.
#[test]
fn assembler_source_is_debugged_in_a_real_hatari() {
    let Some(program) = std::env::var_os("LIMONITER_HATARI") else {
        return;
    };
    let options = std::env::var("LIMONITER_HATARI_OPTIONS").unwrap_or_default();
    crate::highlight::load_now();
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![Device { name: "Hatari".into(), place: Place::Emulator { emulator: "hatari".into(), program: program.into(), options }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "hello.s".into();
    app.doc().text.set_content(include_str!("asm/testdata/st_hello.s").lines().map(str::to_string).collect());
    app.doc().update_syntax();
    app.assembly_tick();
    // The second instruction, MOVE.W #9,-(SP).
    let line = app.doc().text.all_lines().iter().position(|l| l.contains("move.w") && l.contains("#9")).unwrap();
    app.doc().text.code.as_mut().unwrap().breakpoints.insert(line);
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", app.script_output);
    let stopped_at = |app: &mut Limoniter| {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(60) {
            ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
            if let Some(line) = app.doc().text.code.as_ref().and_then(|c| c.stopped) {
                return Some(line);
            }
            let problem = match &app.running.sessions.first().map(|s| &s.kind) {
                Some(run_host::SessionKind::App { debug: Some(d), .. }) => d.remote.problem.clone(),
                _ => None,
            };
            assert!(problem.is_none(), "{problem:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    };
    assert_eq!(stopped_at(&mut app), Some(line), "stopped at its breakpoint");
    let ask = |app: &mut Limoniter, ask: crate::remote_debug::Ask| match &mut app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.ask(ask),
        _ => panic!("it's being debugged"),
    };
    ask(&mut app, crate::remote_debug::Ask::Step);
    ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
    assert_eq!(stopped_at(&mut app), Some(line + 1), "a step on");
    app.stop_all_sessions();
}

/// Z80 source run on a Next over the debug cable: here, a stand-in for dezogif behind a socket, as dezogif over
/// Wi-Fi is. It's loaded into the Next's banks, stops at its breakpoint, and steps over a CALL.
#[test]
fn z80_source_is_run_and_debugged_on_a_next_through_dezogif() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        let mut next = crate::dzrp::tests::FakeNext::new();
        let mut buffer = [0u8; 4096];
        loop {
            match socket.read(&mut buffer) {
                Ok(0) => return,
                Ok(n) => {
                    next.write_all(&buffer[..n]).unwrap();
                }
                Err(_) => {}
            }
            while let Ok(n) = next.read(&mut buffer) {
                if socket.write_all(&buffer[..n]).is_err() {
                    return;
                }
            }
        }
    });
    crate::highlight::load_now();
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![Device { name: "My Next".into(), place: Place::NextCable { port: address.to_string() }, preset: None, eject: false }];
    // LD A,1; CALL sub; INC A; loop: JR loop; sub: INC A; RET
    z80_source(&mut app, &["  device zxspectrumnext", "  org $8000", "start: ld a,1", "  call sub", "  inc a", "loop: jr loop", "sub: inc a", "  ret", "  ld b,a"]);
    app.assembly_tick();
    app.doc().text.code.as_mut().unwrap().breakpoints.insert(3);
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", app.script_output);
    let stopped_at = |app: &mut Limoniter| {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
            if let Some(line) = app.doc().text.code.as_ref().and_then(|c| c.stopped) {
                return Some(line);
            }
            let problem = match &app.running.sessions.first().map(|s| &s.kind) {
                Some(run_host::SessionKind::App { debug: Some(d), .. }) => d.remote.problem.clone(),
                _ => None,
            };
            assert!(problem.is_none(), "{problem:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    };
    let registers = |app: &Limoniter| match &app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.stopped.clone().and_then(|s| s.z80),
        _ => None,
    };
    assert_eq!(stopped_at(&mut app), Some(3), "stopped at line 4, the CALL");
    assert_eq!(registers(&app).map(|r| (r.pc, r.af >> 8)), Some((0x8002, 1)));
    let ask = |app: &mut Limoniter, ask: crate::remote_debug::Ask| match &mut app.running.sessions[0].kind {
        run_host::SessionKind::App { debug: Some(d), .. } => d.remote.ask(ask),
        _ => panic!("it's being debugged"),
    };
    ask(&mut app, crate::remote_debug::Ask::StepOver);
    ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
    assert_eq!(stopped_at(&mut app), Some(4), "over the CALL");
    assert_eq!(registers(&app).map(|r| (r.pc, r.af >> 8)), Some((0x8005, 2)), "and the subroutine ran");
    app.stop_all_sessions();
}

#[test]
fn assembled_programs_are_saved_beside_their_source() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-asmsave-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("stripes.asm");
    std::fs::write(&path, "  org 32768\nstart: ld a,2\n  out ($fe),a\n  ld hl,$5800\n  djnz start\n  ret\n").unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    app.assemble_and_save();
    let tape = std::fs::read(folder.join("stripes.tap")).expect("the tape is saved beside the source");
    assert!(tape.windows(4).any(|w| w == [0x3E, 2, 0xD3, 0xFE]));
    assert!(app.running.sessions.is_empty(), "nothing runs");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn source_for_the_68000_without_an_org_becomes_an_atari_st_program() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    app.doc().untitled = "hello.s".into();
    app.doc().text.set_content(include_str!("asm/testdata/st_hello.s").lines().map(str::to_string).collect());
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M68k), "{}", app.doc().language_name());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::AtariSt, crate::running::Format::Tos, "hello.tos"));
    assert_eq!(run.bytes.as_slice(), include_bytes!("asm/testdata/st_hello.tos"));
    // Hatari runs it.
    assert!(crate::emulators::KNOWN.iter().any(|e| e.id == "hatari" && e.machines.contains(&crate::running::Machine::AtariSt)));
}

/// A real Hatari, where LIMONITER_HATARI says where it is (and LIMONITER_HATARI_OPTIONS anything it needs, such as
/// --tos): 68000 source runs there as an Atari ST program, and prints.
#[test]
fn an_atari_st_program_runs_on_a_real_hatari() {
    let Some(program) = std::env::var_os("LIMONITER_HATARI") else {
        return;
    };
    let options = std::env::var("LIMONITER_HATARI_OPTIONS").unwrap_or_default() + " --conout 2 --fast-forward on --sound off";
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "Hatari".into(), place: Place::Emulator { emulator: "hatari".into(), program: program.into(), options }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "hello.s".into();
    app.doc().text.set_content(include_str!("asm/testdata/st_hello.s").lines().map(str::to_string).collect());
    app.doc().update_syntax();
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", app.script_output);
    let log = match &app.running.sessions[0].kind {
        run_host::SessionKind::App { log, .. } => log.clone(),
        _ => panic!("it runs in Hatari"),
    };
    let began = std::time::Instant::now();
    let mut printed = false;
    while began.elapsed() < Duration::from_secs(40) && !printed {
        printed = std::fs::read(&log).is_ok_and(|said| String::from_utf8_lossy(&said).contains("Hello from Limoniter"));
        std::thread::sleep(Duration::from_millis(250));
    }
    app.stop_all_sessions();
    assert!(printed, "the program printed through TOS");
}

#[test]
fn an_sjasmplus_next_project_writes_its_own_nex_and_runs_it() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-savenex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("game.asm");
    // Code in bank 5, and data paged into slot 7 from page 40 (bank 20), saved with SAVENEX.
    std::fs::write(
        &path,
        "    DEVICE ZXSPECTRUMNEXT\n    ORG $6000\nstart: ld a,$$data\n    nextreg $57,a\n    jr $\n    MMU 7, 40, $E000\ndata: db 1,2,3\n    SAVENEX OPEN \"build/game.nex\", start, $FF00\n    SAVENEX CORE 3,0,0\n    SAVENEX AUTO\n    SAVENEX CLOSE\n",
    )
    .unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    let run = app.assemble_to_run(crate::assemblers::Cpu::Z80, true).unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Next, crate::running::Format::Nex, "game.nex"));
    let written = std::fs::read(folder.join("build/game.nex")).expect("written where the source says, its folder made");
    assert_eq!(written, *run.bytes);
    assert_eq!(&written[..8], b"NextV1.2");
    assert_eq!((written[18 + 5], written[18 + 20], written[9]), (1, 1, 2), "banks 5 and 20 stored");
    // Bank 5's first bytes are the code: LD A,40 (the page data's in).
    assert_eq!(&written[512 + 0x2000..512 + 0x2002], &[0x3E, 40]);
    assert!(app.script_output.iter().any(|l| l.starts_with("Wrote ") && l.contains("game.nex")), "{:?}", app.script_output);
    let _ = std::fs::remove_dir_all(&folder);
}

/// F9 on a program for the DSP3210 brings the 68000 source that takes it in to the front, with what's been typed saved.
#[test]
fn a_dsp_program_runs_by_the_source_that_takes_it_in() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-dsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("rings.dsp");
    std::fs::write(&path, "    .org 0x5003F220\nstart: nop\n").unwrap();
    std::fs::write(folder.join("another.s"), "\tnop\t; incdsp \"rings.dsp\"\n").unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::Dsp3210));
    // By itself it's saved as its bytes.
    app.leave_dsp_for_its_program();
    assert_eq!(app.doc().name(), "rings.dsp");
    app.assemble_and_save();
    assert_eq!(std::fs::read(folder.join("rings.bin")).unwrap(), [0x80, 0, 0, 0]);
    std::fs::write(folder.join("main.s"), "\tSECTION a,CODE\n\tmove.w\t$DFF006,d0\n\trts\nRings:\tINCDSP\t\"rings.dsp\"\n").unwrap();
    app.doc().text.move_caret(1, 0, false);
    app.doc().text.paste_text("    r1 = 5\n", false);
    app.leave_dsp_for_its_program();
    assert_eq!(app.doc().name(), "main.s");
    assert!(std::fs::read_to_string(&path).unwrap().contains("r1 = 5"), "what was typed is saved first");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_dot_command_is_saved_and_f9_says_where_it_goes() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-dot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("hello.asm");
    std::fs::write(&path, "    DEVICE ZXSPECTRUMNEXT\n    ORG $2000\n    ld a,'H' : rst $10\n    or a : ret\n    SAVEBIN \"HELLO\", $2000, $-$2000\n").unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    let problem = app.assemble_to_run(crate::assemblers::Cpu::Z80, true).unwrap_err();
    assert!(problem.contains("dot command") && problem.contains(".HELLO"), "{problem}");
    assert_eq!(std::fs::read(folder.join("HELLO")).unwrap(), [0x3E, b'H', 0xD7, 0xB7, 0xC9], "SAVEBIN wrote it beside the source");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_68000_assemblers_warnings_are_in_the_output_and_beside_their_lines_without_stopping_it() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    app.doc().untitled = "warn.s".into();
    app.doc().text.set_content(vec!["start:\tmoveq #143,d7".into(), "\tmove.w d7,$dff180".into(), "\trts".into()]);
    app.doc().update_syntax();
    let made = app.assemble_to_run(crate::assemblers::Cpu::M68k, true);
    assert!(made.is_ok(), "a warning doesn't stop the program being made: {:?}", made.map(|r| r.name));
    let marked = app.doc().text.code.as_ref().map(|c| c.problems.clone()).unwrap_or_default();
    assert_eq!(marked.len(), 1, "{marked:?}");
    assert!(marked[0].0 == 0 && marked[0].1.starts_with("warning: ") && marked[0].1.contains("-113"), "{marked:?}");
    assert!(app.script_output.iter().any(|l| l.contains("(1): warning: ") && l.contains("#143")), "{:?}", app.script_output);
    assert_eq!(app.doc().text.caret_line, 0);
}

#[test]
fn source_for_the_amiga_becomes_an_amiga_executable() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    app.doc().untitled = "demo.s".into();
    app.doc().text.set_content(include_str!("asm/testdata/amiga_demo.s").lines().map(str::to_string).collect());
    app.doc().update_syntax();
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Amiga, crate::running::Format::Hunk, "demo.exe"));
    assert_eq!(run.bytes.as_slice(), include_bytes!("asm/testdata/amiga_demo.exe"), "as vasm makes it");
    // What can't be made into hunks is marked on its line.
    app.doc().text.set_content(vec!["\tsection a,code".into(), "start:\tnop".into(), "\tsection b,data".into(), "\tdc.w\tstart".into()]);
    assert!(app.runnable().is_err());
    let marked = app.doc().text.code.as_ref().map(|c| c.problems.clone()).unwrap_or_default();
    assert!(marked.iter().any(|(line, message)| *line == 3 && message.contains("only a long")), "{marked:?}");
    assert!(crate::emulators::KNOWN.iter().filter(|e| e.machines.contains(&crate::running::Machine::Amiga)).count() >= 2);
}

/// A real FS-UAE, where LIMONITER_FS_UAE says where it is (with a screen for it, as xvfb-run gives): 68000 source
/// for the Amiga, made into an executable by Limoniter's own assembler, boots from its folder and writes a file
/// there through dos.library. On FS-UAE's own AROS, unless LIMONITER_KICKSTART names a Kickstart (and
/// LIMONITER_AMIGA the model: a500, a500plus or a1200).
#[test]
fn an_amiga_program_runs_on_a_real_fs_uae() {
    let Some(program) = std::env::var_os("LIMONITER_FS_UAE") else {
        return;
    };
    let mut settings = crate::amiga_run::Settings::default();
    if let Ok(model) = std::env::var("LIMONITER_AMIGA") {
        settings.model = crate::amiga_run::Model::ALL.into_iter().find(|m| m.id() == model).expect("a500, a500plus or a1200");
    }
    if let Some(rom) = std::env::var_os("LIMONITER_KICKSTART") {
        settings.set_kickstart(settings.model, Some(rom.into()));
    }
    crate::amiga_run::set_settings(settings);
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "FS-UAE".into(), place: Place::Emulator { emulator: "fs-uae".into(), program: program.into(), options: std::env::var("LIMONITER_FS_UAE_OPTIONS").unwrap_or_default() }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "hello.s".into();
    app.doc().text.set_content(include_str!("asm/testdata/amiga_hello.s").lines().map(str::to_string).collect());
    app.doc().update_syntax();
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
    let folder = match &app.running.sessions[0].kind {
        run_host::SessionKind::App { log, .. } => log.parent().unwrap().to_path_buf(),
        _ => panic!("it runs in FS-UAE"),
    };
    let began = std::time::Instant::now();
    let mut written = None;
    while began.elapsed() < Duration::from_secs(90) && written.is_none() {
        written = std::fs::read_to_string(folder.join("dh0/result.txt")).ok().filter(|t| !t.is_empty());
        std::thread::sleep(Duration::from_millis(250));
    }
    if let Some(grab) = std::env::var_os("LIMONITER_GRAB") {
        std::thread::sleep(Duration::from_secs(2));
        let _ = crate::platform::command("import").args(["-window", "root"]).arg(PathBuf::from(grab).join("fs-uae.png")).status();
    }
    app.check_sessions();
    app.stop_all_sessions();
    assert_eq!(written.as_deref(), Some("Hello from Limoniter\n"), "the program wrote its file, in {}s", began.elapsed().as_secs());
}

/// 6502 source whose code doesn't say which machine it's for is asked about; the answer is kept for the document,
/// and a `; machine:` line in the source says it without asking.
#[test]
fn ambiguous_6502_source_asks_whether_its_for_a_c64_or_a_bbc_micro() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    app.doc().untitled = "plain.asm".into();
    app.doc().text.set_content(["  *=$2000", "start lda #1", "  sta $70", "  rts"].iter().map(|l| l.to_string()).collect());
    let id = highlight::engine().and_then(|e| e.names().iter().find(|(n, _)| n == "Assembly 6502").map(|(_, s)| *s)).unwrap();
    app.doc().set_language(Language::Named(id));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M6502));
    let asked = |app: &Limoniter| matches!(&app.dialog, Dialog::Run(b) if matches!(b.as_ref(), run_host::RunBox::Which6502 { target: None, .. }));
    let machine = |app: &Limoniter| match &app.dialog {
        Dialog::Run(b) => match b.as_ref() {
            run_host::RunBox::Where { runnable, .. } => Some(runnable.machine),
            _ => None,
        },
        _ => None,
    };
    app.run_on_machine();
    assert!(asked(&app), "it asks which machine");
    app.close_dialog();
    // As choosing BBC Micro does: it runs as a BBC Micro's, and isn't asked about again.
    app.doc().machine_6502 = Some(crate::asm::output::Micro6502::Bbc);
    app.running.assembled = None;
    app.run_on_machine();
    assert_eq!(machine(&app), Some(crate::running::Machine::Bbc));
    app.close_dialog();
    // What the source says comes before what was chosen.
    app.doc().text.set_content(["; machine: c64", "  *=$2000", "start lda #1", "  sta $70", "  rts"].iter().map(|l| l.to_string()).collect());
    app.run_on_machine();
    assert_eq!(machine(&app), Some(crate::running::Machine::C64));
    app.close_dialog();
    // And code that says, by using the C64's chips, isn't asked about.
    app.doc().machine_6502 = None;
    app.doc().text.set_content(["  *=$2000", "start lda #2", "  sta $d020", "  rts"].iter().map(|l| l.to_string()).collect());
    app.run_on_machine();
    assert_eq!(machine(&app), Some(crate::running::Machine::C64));
}

#[test]
fn x86_source_becomes_a_dos_program_or_a_floppy_that_boots() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    app.doc().untitled = "hello.asm".into();
    let com = ["        org 100h", "start:  mov dx,message", "        mov ah,9", "        int 21h", "        mov ax,4c00h", "        int 21h", "message db 'Hello from Limoniter$'"];
    app.doc().text.set_content(com.iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::X86), "{}", app.doc().language_name());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Pc, crate::running::Format::Com, "hello.com"));
    assert_eq!(&run.bytes[..3], &[0xBA, 0x0C, 0x01], "MOV DX,message: 10Ch, after 12 bytes of code from 100h");
    // DOSBox takes it; QEMU, which only boots, doesn't.
    app.sends.devices = vec![
        Device { name: "DOSBox".into(), place: Place::Emulator { emulator: "dosbox".into(), program: "dosbox".into(), options: String::new() }, preset: None, eject: false },
        Device { name: "QEMU".into(), place: Place::Emulator { emulator: "qemu".into(), program: "qemu-system-i386".into(), options: String::new() }, preset: None, eject: false },
    ];
    assert!(app.suits(run_host::Target::Device(0), &run).is_ok());
    assert!(app.suits(run_host::Target::Device(1), &run).is_err());
    // A boot sector goes on a 1.44M floppy that boots, which both take.
    let boot = ["bits 16", "org 7c00h", "start: mov ah,0eh", "        mov al,'L'", "        int 10h", "        jmp $", "times 510-($-$$) db 0", "dw 0aa55h"];
    app.doc().text.set_content(boot.iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.bytes.len()), (crate::running::Machine::Pc, crate::running::Format::Img, 1_474_560));
    assert_eq!(&run.bytes[510..512], &[0x55, 0xAA]);
    assert!(app.suits(run_host::Target::Device(1), &run).is_ok());
    assert_eq!(crate::running::Runnable::from_file("boot.img", run.bytes.to_vec()).map(|r| r.machine), Some(crate::running::Machine::Pc));
    // Source with no ORG 100h is told how to be a .COM.
    app.doc().text.set_content(["mov ax,1", "ret"].iter().map(|l| l.to_string()).collect());
    let problem = app.runnable().unwrap_err();
    assert!(problem.contains("ORG 100h"), "{problem}");
}

#[test]
fn arm_source_is_known_and_saved_as_a_risc_os_application() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-arm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("hello.s");
    std::fs::write(&path, "        org &8000\nstart   adr r0,message\n        swi \"OS_Write0\"\n        swi \"OS_NewLine\"\n        mov r0,#0\n        swi \"OS_Exit\"\nmessage dcb \"Hello from Limoniter\",0\n        align\n").unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::Arm), "{}", app.doc().language_name());
    app.assemble_and_save();
    let saved = std::fs::read(folder.join("hello,ff8")).expect("saved beside the source as an Absolute file");
    assert_eq!(&saved[..4], &0xE28F_000Cu32.to_le_bytes(), "ADR R0,message: 12 bytes on from PC");
    let _ = std::fs::remove_dir_all(&folder);
}

/// GNU as's 68000 source is never given to an assembler that reads Motorola's, nor Motorola's to GNU as; a project
/// can say which assembler builds its source, and then nothing else does, wherever it's opened.
#[test]
fn source_is_built_only_with_the_assembler_for_its_way_of_writing() {
    use crate::assemblers::{Choice, Cpu, GNU_AS};
    let (mut app, _ctx) = app_with("");
    crate::highlight::load_now();
    app.new_document();
    app.doc().untitled = "demo.s".into();
    app.doc().text.set_content(["\t.text", "\t.globl _start", "_start:\tmovel #0,d0", "1:\tmovel a0@+,d1", "\taddql #1,d0", "\trts"].iter().map(|l| l.to_string()).collect());
    app.doc().update_syntax();
    assert_eq!(app.doc().language_name(), highlight::ASM_680X0_GNU);
    let installed = crate::assemblers::installed(Cpu::M68k).iter().any(|(e, _)| e.id == GNU_AS);
    if !installed {
        let refused = app.assemble_to_run(Cpu::M68k, false).unwrap_err();
        assert!(refused.contains("GNU as"), "{refused}");
    }
    // The quiet assembling for hints leaves GNU as's source alone: Limoniter's own would only find problems in it.
    app.assembly_tick();
    assert!(app.doc().text.code.as_ref().is_none_or(|c| c.problems.is_empty()));
    // A project that says GNU as builds its 68000 source with it, though the settings say vasm for other source.
    app.set_assembler(Cpu::M68k, &Choice::Program { id: "vasm", path: "/usr/bin/vasmm68k_mot".into() });
    let mut project = crate::project::Project::new(&std::env::temp_dir().join("limoniter-gnu-project").join("demo.limproj"));
    project.set_assembler("68000", Some(GNU_AS));
    app.project = Some(project);
    app.running.assemblers.push(("where:gnu-as".into(), Choice::Program { id: GNU_AS, path: "/opt/x/bin/m68k-amigaos-as".into() }.setting()));
    assert_eq!(app.assembler_for(Cpu::M68k), Choice::Program { id: GNU_AS, path: "/opt/x/bin/m68k-amigaos-as".into() }, "where it is, from the settings");
    assert_eq!(app.assembler_for_source(Cpu::M68k, highlight::ASM_680X0_GNU), Ok(Choice::Program { id: GNU_AS, path: "/opt/x/bin/m68k-amigaos-as".into() }));
    assert!(app.assembler_for_source(Cpu::M68k, "Assembly 680x0").is_err(), "Motorola's source isn't given to GNU as");
    // Not found on this computer: said, and nothing else is used instead.
    app.running.assemblers.retain(|(k, _)| k != "where:gnu-as");
    if !installed {
        let missing = app.assembler_for_source(Cpu::M68k, highlight::ASM_680X0_GNU).unwrap_err();
        assert!(missing.contains("wasn't found"), "{missing}");
    }
    // A project that says Limoniter's own refuses GNU as's source rather than build it wrongly.
    app.project.as_mut().unwrap().set_assembler("68000", Some(crate::assemblers::OWN));
    assert_eq!(app.assembler_for(Cpu::M68k), Choice::Own);
    assert!(app.assembler_for_source(Cpu::M68k, highlight::ASM_680X0_GNU).is_err());
    app.project = None;
    assert!(matches!(app.assembler_for(Cpu::M68k), Choice::Program { id: "vasm", .. }), "the settings' choice again");
}

/// Source for the teaching machines runs on F9 at once, beside the source, on the machine built in for it (there's
/// nowhere else to ask about), and its breakpoints are set by line.
#[test]
fn f9_runs_the_teaching_machines_source_on_its_built_in_machine() {
    let (mut app, _ctx) = app_with("");
    crate::highlight::load_now();
    for (name, source, machine) in [("first.ssem", crate::ssem::KILBURN, crate::running::Machine::Ssem), ("squares.edsac", crate::edsac::SQUARES, crate::running::Machine::Edsac), ("hello.pal", crate::pal8::HELLO, crate::running::Machine::Pdp8)] {
        app.new_document();
        app.doc().untitled = name.into();
        app.doc().text.set_content(source.lines().map(str::to_string).collect());
        app.doc().update_syntax();
        app.assembly_tick();
        assert!(app.doc().text.code.is_some(), "{name} has breakpoints");
        let run = app.runnable().expect("it reads").expect("a program");
        assert_eq!(run.machine, machine);
        app.run_on_machine();
        assert!(matches!(app.dialog, Dialog::None), "{name}: nothing to ask");
        let id = app.docs[app.active].id;
        assert!(app.running.sessions.iter().any(|s| matches!(s.kind, run_host::SessionKind::Teaching { doc_id, .. } if doc_id == id)), "{name} runs");
    }
    // A mistake is said, and marked at its line.
    app.new_document();
    app.doc().untitled = "wrong.pal".into();
    app.doc().text.set_content(vec!["*200".into(), "TAD NOWHERE".into()]);
    app.doc().update_syntax();
    app.assembly_tick();
    app.run_on_machine();
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("NOWHERE")));
    assert_eq!(app.doc().text.code.as_ref().map(|c| c.problems.iter().map(|p| p.0).collect::<Vec<_>>()), Some(vec![1]));
    app.stop_all_sessions();
}

/// QL source (the starter File, New as, QL program (68008) gives) becomes a QDOS executable: F9's program, saved
/// beside the source with its header kept after it, which sQLux, Q-emuLator and MAME's QL can each run.
#[test]
fn ql_source_becomes_a_qdos_program_saved_beside_it() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    let folder = std::env::temp_dir().join(format!("limoniter-qlsave-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("hello.asm");
    std::fs::write(&path, crate::ql::STARTER).unwrap();
    assert!(app.open_path(&path));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M68k), "{}", app.doc().language_name());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Ql, crate::running::Format::QdosExe, "hello_exe"));
    app.assemble_and_save();
    let saved = std::fs::read(folder.join("hello_exe")).expect("the program is saved beside the source");
    assert_eq!(saved, *run.bytes);
    assert_eq!(crate::ql::kept(&saved).map(|k| (k.kind, k.data_space)), Some((1, 4096)));
    assert!(app.running.sessions.is_empty(), "nothing runs");
    for id in ["sqlux", "qemulator", "mame"] {
        assert!(crate::emulators::by_id(id).unwrap().runs(run.machine, run.format), "{id}");
    }
    // The starter is one of File, New as's kinds, in a group of its own.
    let kind = super::new_kinds::NewKind::usual().into_iter().find(|k| k.name == "QL program (68008)").unwrap();
    assert_eq!((kind.group(), kind.starter.as_str()), ("Sinclair QL", crate::ql::STARTER));
    let _ = std::fs::remove_dir_all(&folder);
}

/// A stand-in for an emulator: a script that records where it was started, its arguments and what it was given, in
/// files beside it, as POSIX sh (the same on BSD and GNU), and then ends. `body` is run after the first two records,
/// one command to a line.
#[cfg(unix)]
fn stand_in(folder: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = folder.join(name);
    let text = format!("#!/bin/sh\npwd > \"{0}/cwd.txt\"\nfor a in \"$@\"\ndo\necho \"$a\" >> \"{0}/args.txt\"\ndone\n{body}\n", folder.display());
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// Waits for a file the stand-in writes, up to ten seconds.
#[cfg(unix)]
fn heard(file: &Path) -> String {
    let began = std::time::Instant::now();
    while began.elapsed() < Duration::from_secs(10) {
        if let Some(text) = std::fs::read_to_string(file).ok().filter(|t| !t.is_empty()) {
            return text;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{} never came", file.display());
}

#[cfg(unix)]
fn fresh_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("limoniter-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// BBC BASIC that says it's for the Agon is run in the Agon emulator: a card made for the run, the emulator given
/// it, and MOS told to start the program. Only a stand-in emulator, which records what it's given.
#[cfg(unix)]
#[test]
fn agon_basic_runs_from_a_card_made_for_the_run() {
    let folder = fresh_folder("agon-f9");
    std::fs::create_dir_all(folder.join("sdcard").join("mos")).unwrap();
    std::fs::write(folder.join("sdcard").join("mos").join("MOS.bin"), b"mos").unwrap();
    let program = stand_in(&folder, "fab-agon-emulator", "ls \"$2\" > \"$(dirname \"$0\")/card.txt\"\ncat \"$2/autoexec.txt\" > \"$(dirname \"$0\")/autoexec.txt\"\ncat \"$2/demo.bas\" > \"$(dirname \"$0\")/program.txt\"\nls \"$2/mos\" > \"$(dirname \"$0\")/mos.txt\"");
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "Agon".into(), place: Place::Emulator { emulator: "fab-agon".into(), program: program.clone(), options: String::new() }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "demo.bas".into();
    app.doc().text.set_content(["10 REM machine: agon", "20 PRINT \"HELLO\"", "30 END"].iter().map(|l| l.to_string()).collect());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format), (crate::running::Machine::Agon, crate::running::Format::AgonBas));
    assert!(app.suits(run_host::Target::Device(0), &run).is_ok());
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
    assert_eq!(heard(&folder.join("program.txt")), "10 REM machine: agon\n20 PRINT \"HELLO\"\n30 END\n");
    assert_eq!(heard(&folder.join("autoexec.txt")), "bbcbasic demo.bas\n");
    assert_eq!(heard(&folder.join("mos.txt")), "MOS.bin\n", "the card it comes with is copied");
    let args = heard(&folder.join("args.txt"));
    let lines: Vec<&str> = args.lines().collect();
    assert_eq!(lines[0], "--sdcard");
    assert!(lines[1].ends_with("sdcard") && lines[1].contains("limoniter-run-"), "{}", lines[1]);
    assert_eq!(lines.len(), 2);
    assert_eq!(std::fs::read_to_string(folder.join("cwd.txt")).unwrap().trim(), std::fs::canonicalize(&folder).unwrap().display().to_string(), "started in the emulator's own folder");
    assert!(!folder.join("sdcard").join("autoexec.txt").exists(), "the person's own card isn't changed");
    app.stop_all_sessions();
    let _ = std::fs::remove_dir_all(&folder);
}

/// 6502 source for the Neo6502 is run in its emulator, given the program with where it loads and starts.
#[cfg(unix)]
#[test]
fn neo6502_source_runs_with_its_load_and_start_addresses() {
    crate::highlight::load_now();
    let folder = fresh_folder("neo-f9");
    let program = stand_in(&folder, "neo", "cat \"${1%@*}\" | od -An -tx1 | tr -d ' \\n' > \"$(dirname \"$0\")/bytes.txt\"");
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "Neo".into(), place: Place::Emulator { emulator: "neo6502".into(), program, options: String::new() }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "demo.asm".into();
    app.doc().text.set_content(["; machine: neo6502", "  * = $0A00", "  lda #1", "start", "  sta $70", "  rts"].iter().map(|l| l.to_string()).collect());
    let id = highlight::engine().and_then(|e| e.names().iter().find(|(n, _)| n == "Assembly 6502").map(|(_, s)| *s)).unwrap();
    app.doc().set_language(Language::Named(id));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::M6502), "{}", app.doc().language_name());
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
    assert_eq!(heard(&folder.join("bytes.txt")), "a901857060");
    let args = heard(&folder.join("args.txt"));
    let lines: Vec<&str> = args.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].ends_with("demo.bin@A00"), "{}", lines[0]);
    assert!(lines[1].starts_with("run@"), "{}", lines[1]);
    app.stop_all_sessions();
    let _ = std::fs::remove_dir_all(&folder);
}

/// Z80 source at 100h is built as a CP/M .COM and RunCPM is started in a folder with it on drive A and an
/// AUTOEXEC.TXT to run it, in the Terminal panel. Only a stand-in RunCPM, which records the folder it was started in.
#[cfg(unix)]
#[test]
fn cpm_source_runs_in_runcpm_from_a_drive_folder() {
    crate::highlight::load_now();
    let folder = fresh_folder("cpm-f9");
    std::fs::create_dir_all(folder.join("A").join("0")).unwrap();
    std::fs::write(folder.join("CCP-DR.60K"), b"ccp").unwrap();
    let program = stand_in(&folder, "RunCPM", "d=\"$(dirname \"$0\")\"\nfind A -type f | sort > \"$d/tree.txt\"\ncat A/0/HELLO.COM | od -An -tx1 | tr -d ' \\n' > \"$d/com.txt\"\ncat AUTOEXEC.TXT > \"$d/sub.txt\"\nls CCP-DR.60K > \"$d/ccp.txt\"\npwd > \"$d/where.txt\"");
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![Device { name: "RunCPM".into(), place: Place::Emulator { emulator: "runcpm".into(), program, options: String::new() }, preset: None, eject: false }];
    app.new_document();
    app.doc().untitled = "hello.asm".into();
    app.doc().text.set_content(["; machine: cpm", "  org 100h", "  ld c,9", "  ld de,msg", "  call 5", "  ret", "msg: db 'Hi$'"].iter().map(|l| l.to_string()).collect());
    let id = highlight::engine().and_then(|e| e.names().iter().find(|(n, _)| n == "Assembly Z80").map(|(_, s)| *s)).unwrap();
    app.doc().set_language(Language::Named(id));
    app.doc().update_syntax();
    assert_eq!(app.doc_cpu(app.active), Some(crate::assemblers::Cpu::Z80), "{}", app.doc().language_name());
    let run = app.runnable().unwrap().unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Cpm, crate::running::Format::CpmCom, "hello.com"));
    app.run_on_target(run_host::Target::Device(0));
    assert!(matches!(app.dialog, Dialog::None), "{:?}", if let Dialog::Message { body, .. } = &app.dialog { body.clone() } else { String::new() });
    assert_eq!(heard(&folder.join("tree.txt")).lines().collect::<Vec<_>>(), ["A/0/HELLO.COM"]);
    assert_eq!(heard(&folder.join("com.txt")), "0e09110901cd0500c9486924");
    assert_eq!(heard(&folder.join("sub.txt")), "HELLO");
    assert_eq!(heard(&folder.join("ccp.txt")).trim(), "CCP-DR.60K");
    assert!(heard(&folder.join("where.txt")).contains("limoniter-run-"), "started in a folder made for the run");
    assert!(app.terminal.is_some(), "in the Terminal panel");
    let _ = std::fs::remove_dir_all(&folder);
}

// F9's remembered places: forgetting, changing, and the install button in the Where box.

/// A Spectrum BASIC listing run with F9, with whatever is remembered for it already set.
fn spectrum_f9(settings: &str) -> Limoniter {
    let (mut app, _ctx) = app_with(settings);
    listing(&mut app, &["10 PRINT \"HI\""], basic::Machine::Spectrum);
    app
}

#[test]
fn forgetting_a_remembered_place_makes_f9_ask_again() {
    let mut app = spectrum_f9("run_on=spectrum48\u{1}Built-in Spectrum\n");
    app.run_on_machine();
    assert!(matches!(app.dialog, Dialog::None), "it's remembered, so it doesn't ask");
    app.stop_all_sessions();
    app.forget_default("spectrum48");
    assert!(app.running.defaults.is_empty());
    app.run_on_machine();
    assert!(matches!(&app.dialog, Dialog::Run(b) if matches!(b.as_ref(), run_host::RunBox::Where { .. })), "it asks where");
    assert!(app.running.sessions.is_empty());
}

#[test]
fn changing_a_remembered_place_makes_f9_use_the_new_one() {
    // The place remembered is one that's gone, so F9 asks until it's changed.
    let mut app = spectrum_f9("run_on=spectrum48\u{1}Somewhere that's gone\n");
    let rows = app.default_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].machine_name, "ZX Spectrum 48K");
    assert!(!rows[0].exists, "it says the place no longer exists");
    assert!(rows[0].options.iter().any(|name| name == run_host::BUILT_IN_NAME), "{:?}", rows[0].options);
    app.run_on_machine();
    assert!(matches!(app.dialog, Dialog::Run(_)));
    app.close_dialog();
    app.change_default("spectrum48", run_host::BUILT_IN_NAME);
    assert_eq!(app.running.defaults, vec![("spectrum48".to_string(), run_host::BUILT_IN_NAME.to_string())]);
    app.run_on_machine();
    assert!(matches!(app.dialog, Dialog::None));
    assert!(app.running.sessions.iter().any(|s| s.target == run_host::BUILT_IN_NAME));
    app.stop_all_sessions();
}

#[test]
fn the_places_offered_for_a_machine_are_those_that_suit_it() {
    let (mut app, _ctx) = app_with("");
    app.sends.devices = vec![
        Device { name: "Fuse".into(), place: Place::Emulator { emulator: "fuse".into(), program: "/usr/bin/fuse".into(), options: String::new() }, preset: None, eject: false },
        Device { name: "FS-UAE".into(), place: Place::Emulator { emulator: "fs-uae".into(), program: "/usr/bin/fs-uae".into(), options: String::new() }, preset: None, eject: false },
        Device { name: "A card".into(), place: Place::Card { label: "X".into(), folder: String::new() }, preset: None, eject: false },
    ];
    let names = |machine| app.targets_for_machine(machine).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
    let amiga = names(crate::running::Machine::Amiga);
    assert!(amiga.contains(&"FS-UAE".to_string()) && !amiga.contains(&"Fuse".to_string()) && !amiga.contains(&"A card".to_string()), "{amiga:?}");
    assert!(amiga.contains(&crate::retro::target_name(crate::running::Machine::Amiga)));
    let spectrum = names(crate::running::Machine::Spectrum48);
    assert!(spectrum.contains(&"Fuse".to_string()) && spectrum.contains(&run_host::BUILT_IN_NAME.to_string()));
}

#[test]
fn the_settings_are_kept_without_a_forgotten_place() {
    let mut app = spectrum_f9("run_on=spectrum48\u{1}Built-in Spectrum\nrun_on=amiga\u{1}FS-UAE\n");
    app.forget_default("amiga");
    let saved = app.running.to_settings();
    assert!(saved.contains("run_on=spectrum48\u{1}Built-in Spectrum"));
    assert!(!saved.contains("amiga"));
    let again = run_host::Running::from_settings(&saved);
    assert_eq!(again.defaults, vec![("spectrum48".to_string(), run_host::BUILT_IN_NAME.to_string())]);
}

#[test]
fn the_install_button_is_named_for_what_it_gets() {
    use crate::retro;
    use crate::running::Runnable;
    use crate::running::Machine;
    let amiga = Runnable { machine: Machine::Amiga, format: crate::running::Format::Adf, name: "game.adf".into(), bytes: std::sync::Arc::new(vec![0; 16]) };
    let puae = retro::core_for(Machine::Amiga).unwrap();
    // Neither here, only the core missing, only the helper missing, nothing missing.
    let both = retro::missing_with_for_tests(Machine::Amiga, &amiga, false, |_| false).unwrap();
    assert!(both.helper && both.core.is_some_and(|c| c.core == puae.core));
    assert_eq!(both.button_for_tests("linux", "x86_64").unwrap(), "Install limoniter-retro and the PUAE core");
    let core = retro::missing_with_for_tests(Machine::Amiga, &amiga, true, |_| false).unwrap();
    assert!(!core.helper);
    assert_eq!(core.button_for_tests("windows", "x86_64").unwrap(), "Install the PUAE core");
    let helper = retro::missing_with_for_tests(Machine::Amiga, &amiga, false, |c| c == "puae").unwrap();
    assert!(helper.core.is_none());
    assert_eq!(helper.button_for_tests("linux", "x86_64").unwrap(), "Install limoniter-retro");
    assert!(retro::missing_with_for_tests(Machine::Amiga, &amiga, true, |c| c == "puae").is_none());
    // Not for another kind of file, or where this computer has no download.
    let wrong = Runnable { format: crate::running::Format::Tap, ..amiga.clone() };
    assert!(retro::missing_with_for_tests(Machine::Amiga, &wrong, false, |_| false).is_none());
    assert!(both.button_for_tests("freebsd", "x86_64").is_none());
}

#[test]
fn installing_downloads_what_is_missing_in_one_go_and_says_how_it_went() {
    use crate::retro::Missing;
    use std::cell::RefCell;
    let core = crate::retro::core_for(crate::running::Machine::Amiga);
    let seen = RefCell::new(Vec::new());
    let both = Missing { helper: true, core };
    let done = retro_host::install_job_for_tests(both, || { seen.borrow_mut().push("helper".to_string()); Ok("h".into()) }, |c| { seen.borrow_mut().push(c.to_string()); Ok("c".into()) });
    assert!(done.is_ok());
    assert_eq!(*seen.borrow(), ["helper", "puae"]);
    // A helper that fails stops the core being fetched, and says why.
    seen.borrow_mut().clear();
    let failed = retro_host::install_job_for_tests(both, || Err("No network.".to_string()), |c| { seen.borrow_mut().push(c.to_string()); Ok("c".into()) });
    assert_eq!(failed, Err("No network.".to_string()));
    assert!(seen.borrow().is_empty());
    // On the UI side: busy while it goes, then the result is the note.
    let mut install = retro_host::Install::default();
    install.start_for_tests(|| Err("The buildbot said no.".to_string()));
    for _ in 0..200 {
        if !install.poll() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!install.busy());
    assert_eq!(install.note, "The buildbot said no.");
}

#[test]
fn where_f9_runs_these_asks_again_though_a_place_is_remembered() {
    let (mut app, _ctx) = app_with("");
    listing(&mut app, &["10 PRINT \"HI\""], basic::Machine::Spectrum);
    app.running.set_default(crate::running::Machine::Spectrum48, run_host::BUILT_IN_NAME);
    app.ask_where_f9_runs();
    let Dialog::Run(boxed) = &app.dialog else { panic!("it asks where") };
    let run_host::RunBox::Where { remember, .. } = boxed.as_ref() else { panic!("it asks where") };
    assert!(*remember, "the answer is kept for F9");
}

#[test]
fn dos_system_files_start_their_disk_rather_than_run_alone() {
    for name in ["IBMBIO.COM", "ibmdos.com", "IO.SYS", "MSDOS.SYS", "A/KERNEL.SYS"] {
        assert!(run_host::is_dos_system_file(name), "{name}");
    }
    for name in ["COMMAND.COM", "BASIC.COM", "GAME.EXE"] {
        assert!(!run_host::is_dos_system_file(name), "{name}");
    }
}

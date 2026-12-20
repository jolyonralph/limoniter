use super::super::tests::app_with;
use super::*;
use crate::running::Format;

/// A floppy with a volume on it, and the marker of one that can be started from if it's to have that.
fn disk(bytes: usize, system: bool) -> Vec<u8> {
    let mut image = vec![0u8; bytes];
    image[1024..1026].copy_from_slice(b"BD");
    if system {
        image[..2].copy_from_slice(b"LK");
        image[1119] = 16;
    }
    image
}

/// A ROM that stays where it is with the overlay off, so that the RAM is at the bottom.
fn rom() -> Vec<u8> {
    let source = " org $400000\n dc.l $2000,start\nstart: move.b #$4f,$effffe\n move.b #$7f,$efe7fe\nhere: bra.s here\n";
    let assembly = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("rom.s"), source, &|_| Err("no files".into()));
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let mut rom = assembly.image(0x40_0000, assembly.highest().unwrap());
    rom.resize(0x2_0000, 0);
    rom
}

#[test]
fn its_floppies_and_hard_disks_are_taken() {
    let run = Runnable::from_file("a.dsk", disk(819_200, true)).expect("it runs");
    assert_eq!((run.machine, run.format), (Machine::Mac, Format::Dsk));
    assert!(takes(&run).is_ok());
    assert!(takes(&Runnable::from_file("a.img", disk(409_600, false)).unwrap()).is_ok());
    let large = Runnable::from_file("a.img", disk(1_474_560, false)).expect("another Mac's");
    assert!(large.machine == Machine::Mac && takes(&large).is_err());
    let mut hard = vec![0u8; 100 * 512];
    hard[..2].copy_from_slice(b"ER");
    hard[512..514].copy_from_slice(b"PM");
    for name in ["a.hda", "a.img", "a.dsk"] {
        let run = Runnable::from_file(name, hard.clone()).expect("a hard disk");
        assert!(run.machine == Machine::Mac && takes(&run).is_ok(), "{name}");
    }
    assert!(starts(&disk(819_200, true)) && !starts(&disk(819_200, false)));
    let mut no_folder = disk(819_200, true);
    no_folder[1119] = 0;
    assert!(!starts(&no_folder));
}

#[test]
fn the_pcs_keys_are_the_macs() {
    use egui::Key;
    for (key, code) in [(Key::A, 0x00), (Key::Z, 0x06), (Key::Num1, 0x12), (Key::Minus, 0x1B), (Key::Equals, 0x18), (Key::Quote, 0x27), (Key::Semicolon, 0x29), (Key::Backslash, 0x2A), (Key::Slash, 0x2C), (Key::Period, 0x2F), (Key::OpenBracket, 0x21), (Key::Backtick, 0x32), (Key::Enter, 0x24), (Key::Backspace, 0x33), (Key::ArrowUp, 0x4D)] {
        assert_eq!(mac_key(key), Some(code), "{key:?}");
    }
    assert_eq!((mac_key(Key::F5), mac_key(Key::Home)), (None, None));
}

#[test]
fn its_screen_is_drawn_in_whole_dots_where_it_can_be() {
    assert_eq!(screen_size(egui::vec2(1100.0, 900.0), 1.0), egui::vec2(1024.0, 684.0));
    assert_eq!(screen_size(egui::vec2(800.0, 900.0), 1.5).x * 1.5, 1024.0);
    assert!(screen_size(egui::vec2(300.0, 900.0), 1.0).x <= 300.0);
}

/// With no ROM chosen, which a test never has, it's offered first for a disk, and its panel asks for one.
#[test]
fn it_is_offered_for_its_disk_and_asks_for_its_rom() {
    use crate::access::tests::{find, listing, nodes};
    use egui::accesskit::Role;
    let dir = std::env::temp_dir().join(format!("limoniter-test-mac-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("system.dsk");
    std::fs::write(&path, disk(819_200, true)).unwrap();
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    assert!(app.open_path(&path));
    let run = Runnable::from_file("system.dsk", disk(819_200, true)).unwrap();
    let targets = app.targets_for(&run);
    assert!(targets[0].1 == TARGET_NAME && targets[0].2.is_ok());
    assert!(targets.iter().any(|(target, ..)| *target == run_host::Target::Retro(Machine::Mac)), "Mini vMac's still there to choose");
    app.run_on(run_host::Target::Mac, run.clone());
    let doc = app.docs[app.active].id;
    assert_eq!(app.mac_source(doc, &run), Some(path), "Save disk can write it back");
    let mut frame = || {
        let mut output = ctx.run_ui(Default::default(), |ui| app.mac_panel(ui));
        output.textures_delta.clear();
        output
    };
    frame();
    let found = nodes(&frame());
    assert!(find(&found, Role::Button, "Choose a folder they're in\u{2026}").is_some(), "{}", listing(&found));
    assert!(app.mac_tab_can_close(app.active) && app.running.sessions.is_empty(), "it goes with its tab");
    let _ = std::fs::remove_dir_all(&dir);
}

fn on(app: &mut Limoniter) -> &mut Running {
    app.mac_on(0).expect("it's on")
}

/// A window with a Plus in it, its ROM one of our own.
fn with_a_mac() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.new_document();
    app.run_mac(Runnable::from_file("a.dsk", disk(819_200, true)).unwrap()).unwrap();
    let SessionKind::Mac { machine, .. } = &mut app.running.sessions.last_mut().unwrap().kind else { panic!() };
    **machine = MacRun::Running(Running::new(Box::new(Mac::new(Model::Plus, &rom(), 1024, None, 0, None))));
    (app, ctx)
}

/// Typing and clicks reach the machine once the screen's been clicked, and clicked away from it holds nothing.
#[test]
fn typing_and_the_mouse_reach_the_machine() {
    let (mut app, ctx) = with_a_mac();
    let frame = |app: &mut Limoniter, events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, ..Default::default() };
        ctx.run_ui(input, |ui| app.mac_panel(ui)).textures_delta.clear();
    };
    frame(&mut app, Vec::new());
    frame(&mut app, Vec::new());
    let at = egui::pos2(1060.0, 250.0);
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    frame(&mut app, vec![button(true)]);
    frame(&mut app, vec![button(false)]);
    // This ROM moves no pointer, so the press is let through once it's waited for long enough.
    let mut pressed = 0;
    for _ in 0..400 {
        on(&mut app).machine.frame();
        pressed += usize::from(on(&mut app).machine.board.mouse_down);
    }
    assert!(pressed > 0 && !on(&mut app).machine.board.mouse_down, "{pressed}");
    let key = |key, pressed| egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    let held = |app: &mut Limoniter, code: u8| on(app).machine.board.keys_down() >> code & 1 != 0;
    frame(&mut app, vec![key(egui::Key::B, true)]);
    assert!(held(&mut app, 0x0B));
    frame(&mut app, vec![key(egui::Key::B, false), egui::Event::Copy]);
    assert!(!held(&mut app, 0x0B) && held(&mut app, keys::COMMAND) && on(&mut app).machine.typing());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("elsewhere")));
    frame(&mut app, Vec::new());
    frame(&mut app, Vec::new());
    assert!(!held(&mut app, keys::COMMAND));
    app.stop_all_sessions();
}

/// The debugger's text has the registers and the program, and what's been put out can go back in.
#[test]
fn it_can_be_looked_at_and_its_disks_changed() {
    let (mut app, _) = with_a_mac();
    let running = on(&mut app);
    running.machine.frame();
    running.machine.step();
    let text = stopped_text(&running.machine);
    assert!(text.contains("SR 2700") && text.contains("bra.s   $4000"), "{text}");
    running.insert(0, Floppy::new(&disk(819_200, true)).unwrap(), "a.dsk".into(), None);
    assert!(!running.unsaved());
    let drive = &mut running.machine.board.iwm.drives[0];
    drive.tell(6, true, 0);
    assert!(drive.disk.is_none() && drive.out.is_some());
    running.floppy(0).unwrap().changed = true;
    assert!(running.unsaved());
    app.mac_do(0, Asked::PutBack(0));
    assert!(on(&mut app).machine.board.iwm.drives[0].disk.is_some());
    app.mac_do(0, Asked::Blank(1));
    assert_eq!(on(&mut app).floppy(1).map(|d| d.sides), Some(2));
    on(&mut app).floppy(0).unwrap().changed = false;
    app.stop_all_sessions();
    assert!(app.running.sessions.is_empty());
}

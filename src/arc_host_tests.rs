use super::super::tests::app_with;
use super::*;

/// An image RISC OS would call its own: E's mark where its first directory is, and the option its record starts with.
fn disc(option: u8) -> Vec<u8> {
    let mut image = vec![0u8; 819_200];
    image[0x801..0x805].copy_from_slice(b"Nick");
    image[0x0B] = option;
    image
}

#[test]
fn a_disc_of_risc_oss_own_is_the_archimedes() {
    let run = Runnable::from_file("game.adf", disc(0)).expect("it runs");
    assert_eq!((run.machine, run.format), (Machine::Archimedes, Format::Adf));
    assert!(takes(&run).is_ok());
    assert!(!crate::arc_machine::starts_by_itself(&disc(0)) && crate::arc_machine::starts_by_itself(&disc(2)));
    let mut old = vec![0u8; 819_200];
    old[0x401..0x405].copy_from_slice(b"Hugo");
    old[0x1FD] = 3;
    assert!(crate::arc_machine::is_disc(&old) && crate::arc_machine::starts_by_itself(&old));
    assert!(Runnable::from_file("other.adf", vec![0; 819_200]).is_none());
    let amiga = Runnable { machine: Machine::Amiga, format: Format::Adf, name: "a.adf".into(), bytes: std::sync::Arc::new(vec![0; 901_120]) };
    assert!(takes(&amiga).is_err());
}

#[test]
fn the_pcs_keys_are_where_they_are() {
    use egui::Key;
    for (key, number) in [(Key::Escape, 0x00), (Key::F1, 0x01), (Key::F12, 0x0C), (Key::Num1, 0x11), (Key::A, 0x3C), (Key::Z, 0x4E), (Key::Enter, 0x47), (Key::Minus, 0x1B), (Key::Equals, 0x1C), (Key::Backslash, 0x33), (Key::Semicolon, 0x45), (Key::Quote, 0x46), (Key::Backtick, 0x10), (Key::OpenBracket, 0x31), (Key::Slash, 0x57), (Key::ArrowUp, 0x59)] {
        assert_eq!(matrix_key(key), Some(number), "{key:?}");
    }
    assert_eq!(matrix_key(Key::F20), None);
}

/// With no RISC OS chosen, which a test never has, it's offered first for a disc, and its panel asks for one.
#[test]
fn it_is_offered_for_its_disc_and_asks_for_its_roms() {
    use crate::access::tests::{find, listing, nodes};
    use egui::accesskit::Role;
    let dir = std::env::temp_dir().join(format!("limoniter-test-archimedes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("game.adf");
    std::fs::write(&path, disc(0)).unwrap();
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    assert!(app.open_path(&path));
    let run = Runnable::from_file("game.adf", disc(0)).unwrap();
    let targets = app.targets_for(&run);
    assert!(targets[0].1 == TARGET_NAME && targets[0].2.is_ok());
    app.run_on(run_host::Target::Archimedes, run);
    let index = app.running.sessions.iter().position(|s| matches!(s.kind, SessionKind::Archimedes { .. })).expect("it's there");
    assert_eq!(app.archimedes_disc_source(index), Some(path), "Save disc can write it back");
    let mut frame = || {
        let mut output = ctx.run_ui(Default::default(), |ui| app.archimedes_panel(ui));
        output.textures_delta.clear();
        output
    };
    frame();
    let found = nodes(&frame());
    assert!(find(&found, Role::Button, "Choose a folder they're in\u{2026}").is_some(), "{}", listing(&found));
    app.stop_all_sessions();
    assert!(app.running.sessions.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The panel with a machine in it, its ROM no more than a program that stays where it is: typing and clicks reach the
/// keyboard, a click holds the mouse as there's no pointer out, and Esc lets it go.
#[test]
fn typing_and_the_mouse_reach_the_machine() {
    let (mut app, ctx) = app_with("");
    app.new_document();
    let run = Runnable::from_file("game.adf", disc(0)).unwrap();
    app.run_archimedes(run).unwrap();
    // B to itself.
    let rom: Vec<u8> = [0xEAFF_FFFEu32; 64].iter().flat_map(|w| w.to_le_bytes()).collect();
    let machine = Box::new(Archimedes::new(&rom, 1 << 20, Some([0; 256]), None));
    let session = app.running.sessions.last_mut().unwrap();
    let SessionKind::Archimedes { machine: state, .. } = &mut session.kind else { panic!() };
    **state = ArcRun::Running(Running { machine, os: &crate::arc_roms::KNOWN[0], hold: Hold::No, pointer_out: 0, had_keys: false, kept: Instant::now(), second: None, break_at: String::new() });
    let frame = |app: &mut Limoniter, events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, ..Default::default() };
        ctx.run_ui(input, |ui| app.archimedes_panel(ui)).textures_delta.clear();
    };
    fn on(app: &mut Limoniter) -> &mut Running {
        match &mut app.running.sessions.last_mut().unwrap().kind {
            SessionKind::Archimedes { machine, .. } => match machine.as_mut() {
                ArcRun::Running(on) => on,
                ArcRun::NeedsRoms => panic!("it's on"),
            },
            _ => panic!("an Archimedes"),
        }
    }
    frame(&mut app, Vec::new());
    frame(&mut app, Vec::new());
    let at = egui::pos2(1060.0, 250.0);
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    frame(&mut app, vec![button(true)]);
    frame(&mut app, vec![button(false)]);
    assert_eq!(on(&mut app).hold, Hold::ForNow);
    frame(&mut app, vec![button(true)]);
    assert!(on(&mut app).machine.board.keyboard.held(keys::matrix::SELECT));
    let key = |key, pressed| egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    frame(&mut app, vec![button(false), key(egui::Key::Escape, true)]);
    assert_eq!(on(&mut app).hold, Hold::No);
    assert!(!on(&mut app).machine.board.keyboard.held(keys::matrix::ESCAPE), "that one was for the panel");
    // egui takes a second press with no release between as the key repeating.
    frame(&mut app, vec![key(egui::Key::Escape, false), key(egui::Key::A, true)]);
    assert!(on(&mut app).machine.board.keyboard.held(0x3C));
    frame(&mut app, vec![key(egui::Key::A, false), key(egui::Key::Escape, true)]);
    assert!(!on(&mut app).machine.board.keyboard.held(0x3C));
    assert!(on(&mut app).machine.board.keyboard.held(keys::matrix::ESCAPE), "and this one the machine's");
    // Clicked away from, it holds nothing.
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("elsewhere")));
    frame(&mut app, Vec::new());
    frame(&mut app, Vec::new());
    assert!(!on(&mut app).machine.board.keyboard.held(keys::matrix::ESCAPE));
    app.stop_all_sessions();
}

/// A program by itself, or made from source, goes in the drive on a disc that starts it; a 1.6 MB disc is refused.
#[test]
fn programs_go_in_its_drive_on_a_disc_of_their_own() {
    let code = vec![0xEFu8; 64];
    let run = Runnable::from_file("Hello,ff8", code.clone()).expect("machine code for &8000");
    assert!(takes(&run).is_ok());
    let disc = on_a_disc(run).unwrap();
    assert_eq!((disc.machine, disc.format, disc.name.as_str(), disc.bytes.len()), (Machine::Archimedes, Format::Adf, "Hello.adf", 819_200));
    assert!(crate::arc_machine::starts_by_itself(&disc.bytes) && Floppy::from_image(&disc.bytes).is_ok());
    assert_eq!(crate::archimedes_run::program_of(&disc).map(|(_, bytes)| bytes), Some(code));
    // A disc already made, as F9 makes from source, goes in as it is.
    let same = on_a_disc(disc.clone()).unwrap();
    assert!(takes(&disc).is_ok() && std::sync::Arc::ptr_eq(&same.bytes, &disc.bytes));
    let mut large = disc;
    large.bytes = std::sync::Arc::new(vec![0; 1_638_400]);
    assert!(takes(&large).is_err());
}

use super::super::tests::app_with;
use super::*;
use crate::running::Format;

thread_local! {
    /// What's answered to a question, and those that have been asked.
    static ANSWER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static QUESTIONS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn answer(_title: &str, question: &str) -> bool {
    QUESTIONS.with_borrow_mut(|all| all.push(question.into()));
    ANSWER.get()
}

/// What's been asked since the last time, and what's answered from now on.
fn asked_then(next: bool) -> usize {
    ANSWER.set(next);
    QUESTIONS.take().len()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-mac-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A hard disk with a driver's and a volume's partitions, and a System on it or not.
fn hard_disk_image(system: bool) -> Vec<u8> {
    let mut image = vec![0u8; 64 * 512];
    image[..2].copy_from_slice(b"ER");
    for (n, kind, first) in [(1, "Apple_Driver", 4u32), (2, "Apple_HFS", 16)] {
        let entry = &mut image[n * 512..(n + 1) * 512];
        entry[..2].copy_from_slice(b"PM");
        entry[4..8].copy_from_slice(&2u32.to_be_bytes());
        entry[8..12].copy_from_slice(&first.to_be_bytes());
        entry[48..48 + kind.len()].copy_from_slice(kind.as_bytes());
    }
    image[16 * 512..19 * 512].copy_from_slice(&disk(1536, system));
    image
}

/// Its own tab open, the ROM being one of ours.
fn with_its_own_tab() -> (Limoniter, Context) {
    crate::mac_roms::choose_for_test(0x4D1F_8172, rom());
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    app.open_mac_tab();
    (app, ctx)
}

/// A frame of the window's middle, as the tab draws it, with these done to it.
fn tab_frame(app: &mut Limoniter, ctx: &Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.mac_tab_view(ui));
    output.textures_delta.clear();
    output
}

fn button(at: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
}

/// Clicks the button that says this, wherever it's been drawn.
fn click_on(app: &mut Limoniter, ctx: &Context, words: &str) {
    use crate::access::tests::{find, listing, nodes};
    tab_frame(app, ctx, Vec::new());
    let found = nodes(&tab_frame(app, ctx, Vec::new()));
    let node = find(&found, egui::accesskit::Role::Button, words).unwrap_or_else(|| panic!("no {words}: {}", listing(&found)));
    let bounds = node.bounds().expect("it's drawn");
    let at = egui::pos2(((bounds.x0 + bounds.x1) / 2.0) as f32, ((bounds.y0 + bounds.y1) / 2.0) as f32);
    tab_frame(app, ctx, vec![egui::Event::PointerMoved(at)]);
    tab_frame(app, ctx, vec![button(at, true)]);
    tab_frame(app, ctx, vec![button(at, false)]);
}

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
    assert_eq!(screen_size((512, 342), egui::vec2(1100.0, 900.0), 1.0), egui::vec2(1024.0, 684.0));
    assert_eq!(screen_size((512, 342), egui::vec2(800.0, 900.0), 1.5).x * 1.5, 1024.0);
    assert!(screen_size((512, 342), egui::vec2(300.0, 900.0), 1.0).x <= 300.0);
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
        let mut output = ctx.run_ui(Default::default(), |ui| app.mac_panel(ui, false));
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
    **machine = MacRun::Running(Box::new(Running::new(Box::new(Mac::new(Model::Plus, &rom(), 1024, None, 0, None)))));
    (app, ctx)
}

/// Typing and clicks reach the machine once the screen's been clicked, and clicked away from it holds nothing.
#[test]
fn typing_and_the_mouse_reach_the_machine() {
    let (mut app, ctx) = with_a_mac();
    let frame = |app: &mut Limoniter, events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, ..Default::default() };
        ctx.run_ui(input, |ui| app.mac_panel(ui, false)).textures_delta.clear();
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
    app.mac_do(0, Asked::Blank(1, false));
    assert_eq!(on(&mut app).floppy(1).map(|d| d.sides), Some(2));
    on(&mut app).floppy(0).unwrap().changed = false;
    app.stop_all_sessions();
    assert!(app.running.sessions.is_empty());
}

/// Retro, Apple, Macintosh: one tab, that says what to do with no disk, and has what was put in it the next time.
#[test]
fn it_has_a_tab_of_its_own_and_remembers_its_disks() {
    let dir = folder("tab");
    let (data, system) = (dir.join("data.dsk"), dir.join("system.dsk"));
    std::fs::write(&data, disk(819_200, false)).unwrap();
    std::fs::write(&system, disk(819_200, true)).unwrap();
    let (mut app, ctx) = with_its_own_tab();
    let tabs = app.docs.len();
    app.open_mac_tab();
    assert_eq!((app.docs.len(), app.running.sessions.len()), (tabs, 1), "it's shown, not opened twice");
    assert!(on(&mut app).note.as_deref().unwrap().contains("no disk in it"));
    assert_eq!(on(&mut app).machine.board.model, Model::Plus);
    // Let go over its screen, each goes in a drive that's empty.
    tab_frame(&mut app, &ctx, Vec::new());
    let screen = on(&mut app).screen;
    assert!(screen.width() >= 1024.0, "the panel fills the tab: {screen:?}");
    tab_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(egui::pos2(2.0, 2.0))]);
    assert!(!app.drop_on_mac(&ctx, std::slice::from_ref(&data)), "not over the screen");
    tab_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(screen.center())]);
    let text = dir.join("notes.txt");
    std::fs::write(&text, "notes").unwrap();
    assert!(!app.drop_on_mac(&ctx, &[text]), "a text is opened");
    assert!(app.drop_on_mac(&ctx, &[data.clone(), system.clone()]));
    let names = |app: &mut Limoniter| on(app).labels.iter().map(|l| l.as_ref().map(|l| l.name.clone()).unwrap_or_default()).collect::<Vec<_>>();
    assert_eq!(names(&mut app), ["data.dsk", "system.dsk"]);
    assert!(app.drop_on_mac(&ctx, std::slice::from_ref(&data)) && matches!(app.dialog, Dialog::Message { .. }), "both are full");
    // Switched off and on, it has them again.
    app.mac_do(0, Asked::Stop);
    assert!(app.running.sessions.is_empty());
    click_on(&mut app, &ctx, "Switch it on");
    assert_eq!(names(&mut app), ["data.dsk", "system.dsk"]);
    assert!(on(&mut app).note.is_none());
    // With a System on a hard disk, that starts it, and the floppy that would have waits.
    let hard = dir.join("hard.img");
    std::fs::write(&hard, hard_disk_image(true)).unwrap();
    asked_then(true);
    tab_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(screen.center())]);
    assert!(app.drop_on_mac(&ctx, std::slice::from_ref(&hard)));
    assert_eq!(asked_then(false), 1, "it's asked whether to write to it");
    let running = on(&mut app);
    assert!(running.machine.board.scsi.drives[0].is_some());
    let drives = &running.machine.board.iwm.drives;
    assert!(drives[0].disk.is_some() && drives[1].disk.is_none() && drives[1].out.is_some());
    // A disk that's been written to is asked about as its tab closes.
    on(&mut app).floppy(0).unwrap().changed = true;
    let tab = app.active;
    app.close_tab(tab);
    assert!(app.docs.iter().any(|d| d.mac_tab) && asked_then(false) == 1);
    app.close_all(None);
    assert!(app.docs.iter().any(|d| d.mac_tab) && asked_then(true) == 1, "closing them all asks too");
    app.close_tab(tab);
    assert!(app.running.sessions.is_empty() && !app.docs.iter().any(|d| d.mac_tab));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hard_disk_is_known_to_start_by_its_volume() {
    let starts = |bytes| hard_disk_starts(&mut HardDisk::in_memory(bytes));
    assert!(starts(hard_disk_image(true)) && !starts(hard_disk_image(false)) && !starts(vec![0; 64 * 512]));
    let mut nonsense = hard_disk_image(true);
    nonsense[512 + 4..512 + 8].fill(0xFF);
    nonsense[1024 + 8..1024 + 12].fill(0xFF);
    assert!(!starts(nonsense));
}

/// A blank hard disk made from the menu; what's written to it is in its file at once; and it's replaced only when that's said.
#[test]
fn a_hard_disk_is_made_from_the_menu_and_kept() {
    let dir = folder("hard");
    let path = dir.join("made").join("mac-hard-disk.img");
    crate::mac_roms::TEST_HARD_DISK.set(Some(path.clone()));
    let (mut app, ctx) = with_its_own_tab();
    asked_then(false);
    click_on(&mut app, &ctx, "Hard disk\u{2026}");
    click_on(&mut app, &ctx, "Make a blank one: 20 MB");
    let length = u64::from(hard_disk::SIZES[0]) * 512;
    assert_eq!((std::fs::metadata(&path).unwrap().len(), asked_then(false)), (length, 0));
    let write = |app: &mut Limoniter, byte: u8| {
        let drive = on(app).machine.board.scsi.drives[0].as_mut().expect("it's in");
        assert!(matches!(drive.command(&[0x0A, 0, 0, 5, 1, 0]), hard_disk::Answer::Take(512)));
        assert!(drive.finish(&[0x0A, 0, 0, 5, 1, 0], &[byte; 512]));
    };
    write(&mut app, 0x5A);
    let there = |path: &Path| std::fs::read(path).unwrap()[5 * 512];
    assert_eq!(there(&path), 0x5A, "it's in the file before anything's closed");
    // Another Mac can't have the same one at the same time.
    assert!(open_hard_disk(&path).is_err());
    app.mac_do(0, Asked::MakeHardDisk(hard_disk::SIZES[0]));
    assert_eq!((there(&path), asked_then(true)), (0x5A, 1), "No leaves it as it was");
    drop(app);
    // Closed, it's free again. Another test starting a program shares the lock for a moment between fork and exec
    // (files close on exec), so it's given a few tries when the machine is busy.
    let free = (0..50).any(|_| open_hard_disk(&path).is_ok() || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        false
    });
    assert!(free && there(&path) == 0x5A);
    let (mut app, _) = with_its_own_tab();
    assert!(on(&mut app).machine.board.scsi.drives[0].is_some(), "it's in the next one");
    app.mac_do(0, Asked::MakeHardDisk(hard_disk::SIZES[0]));
    assert_eq!((there(&path), asked_then(false)), (0, 1), "Yes makes a blank one");
    drop(app);
    crate::mac_roms::TEST_HARD_DISK.set(None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Save disk writes over the disk's file only when that's said, and then has nothing left to save.
#[test]
fn a_floppy_is_saved_over_its_file_once_asked() {
    let dir = folder("save");
    let path = dir.join("data.dsk");
    let before = disk(819_200, false);
    std::fs::write(&path, &before).unwrap();
    let (mut app, _) = with_its_own_tab();
    app.mac_insert_file(0, 0, &path);
    let mut written = before.clone();
    written[5000] = 0x77;
    *on(&mut app).floppy(0).unwrap() = Floppy::new(&written).unwrap();
    on(&mut app).floppy(0).unwrap().changed = true;
    asked_then(false);
    app.mac_do(0, Asked::Save { drive: 0, over: true });
    assert!(std::fs::read(&path).unwrap() == before && on(&mut app).unsaved());
    assert_eq!(asked_then(true), 1);
    app.mac_do(0, Asked::Save { drive: 0, over: true });
    assert!(std::fs::read(&path).unwrap() == written && !on(&mut app).unsaved());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Held, the mouse moves the Mac's by how far it goes, wherever it is, until Esc.
#[test]
fn the_mouse_can_be_held_and_let_go() {
    let (mut app, ctx) = with_its_own_tab();
    click_on(&mut app, &ctx, "Press\u{2026}");
    click_on(&mut app, &ctx, "Hold the mouse");
    tab_frame(&mut app, &ctx, Vec::new());
    assert!(on(&mut app).held && has_keys(&ctx));
    let away = egui::pos2(1390.0, 890.0);
    tab_frame(&mut app, &ctx, vec![button(away, true), egui::Event::MouseMoved(egui::vec2(9.0, 4.0))]);
    on(&mut app).machine.frame();
    assert!(on(&mut app).machine.board.mouse_down, "pressed away from its screen");
    tab_frame(&mut app, &ctx, vec![button(away, false)]);
    tab_frame(&mut app, &ctx, Vec::new());
    assert!(on(&mut app).held && has_keys(&ctx), "a click there doesn't let go of it");
    let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    tab_frame(&mut app, &ctx, vec![escape]);
    assert!(!on(&mut app).held);
}

/// In a window of its own its panel fills that, and its tab says where it's gone.
#[test]
fn it_goes_to_a_window_of_its_own() {
    use crate::access::tests::{listing, nodes};
    let (mut app, ctx) = with_its_own_tab();
    let id = app.docs[app.active].id;
    app.pop_out_panel(crate::popout::Held::Machine(id));
    assert!(app.front_machine_popped());
    let found = nodes(&tab_frame(&mut app, &ctx, Vec::new()));
    assert!(listing(&found).contains("window of its own"), "{}", listing(&found));
    let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 900.0))), ..Default::default() };
    let mut asked = Default::default();
    for _ in 0..2 {
        ctx.run_ui(input(), |ui| app.popout_frame(ui, crate::popout::Held::Machine(id), false, &mut asked)).textures_delta.clear();
    }
    assert!(on(&mut app).screen.width() >= 1024.0, "{:?}", on(&mut app).screen);
    app.put_back_panel(crate::popout::Held::Machine(id));
    assert!(!app.front_machine_popped() && app.running.sessions.len() == 1);
}

/// A hard disk's volume by itself is a Mac's, whatever it's called, and it's said why another has to run it.
#[test]
fn a_volume_by_itself_is_for_mini_vmac() {
    let image = crate::classic_mac::tests::volume(3_000_320);
    for name in ["a.img", "a.dsk", "a.hda", "a.hfs"] {
        let run = Runnable::from_file(name, image.clone()).expect("a Mac's");
        assert_eq!(run.machine, Machine::Mac, "{name}");
        assert!(takes(&run).unwrap_err().contains("volume by itself"));
        assert!(why_elsewhere(&run).unwrap().contains("Mini vMac"));
    }
    let large = Runnable::from_file("a.img", disk(1_474_560, true)).unwrap();
    assert!(why_elsewhere(&large).unwrap().contains("1.4 MB"));
    assert!(why_elsewhere(&Runnable::from_file("a.img", disk(819_200, true)).unwrap()).is_none());
    // Chosen as this Mac's hard disk, it's turned down in the same way.
    let dir = folder("volume");
    let path = dir.join("a.hfs");
    std::fs::write(&path, image).unwrap();
    let (mut app, _) = with_its_own_tab();
    asked_then(true);
    app.mac_choose_hard_disk(0, &path);
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("press F9")) && asked_then(false) == 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A saved machine's own Mac: its model, memory, disks and settings, which the Mac that isn't saved doesn't share.
#[test]
fn a_saved_machine_has_a_tab_and_settings_of_its_own() {
    let dir = folder("saved");
    let store = crate::machine_store::Store::at(dir.join("machines"));
    let mut saved = store.create("Old Plus", "mac", vec![("model".into(), "plus".into()), ("memory".into(), "2048".into())]).unwrap();
    for (n, system) in [(0, true), (1, false)] {
        let name = format!("hd{n}.img");
        std::fs::write(saved.folder.join(&name), hard_disk_image(system)).unwrap();
        saved.disks.push(name);
    }
    saved.save().unwrap();
    let floppy = dir.join("data.dsk");
    std::fs::write(&floppy, disk(819_200, false)).unwrap();

    let (mut app, ctx) = with_its_own_tab();
    let others = crate::mac_roms::chosen();
    app.open_saved_mac(saved.clone()).unwrap();
    assert_eq!((app.docs.len(), app.running.sessions.len(), app.docs[app.active].name().as_str()), (2, 2, "Old Plus"));
    let its = |app: &Limoniter| app.mac_of(app.docs[app.active].id).expect("it's on");
    let index = its(&app);
    let running = app.mac_on(index).unwrap();
    assert!(running.machine.board.scsi.drives.iter().flatten().count() == 2 && running.note.is_none(), "{:?}", running.note);
    assert_eq!(setup(running.its()).memory(Model::Plus), 2048);
    assert!(crate::machine_store::lock_is_held(&saved.folder));
    // Started again it's shown; anywhere else, it's refused while it's on.
    app.open_saved_mac(saved.clone()).unwrap();
    assert_eq!((app.docs.len(), app.running.sessions.len()), (2, 2));
    app.new_document();
    let refused = app.run_mac_with(Runnable::from_file("a.dsk", disk(819_200, true)).unwrap(), Some(saved.clone())).unwrap_err();
    assert!(refused.contains("Old Plus"), "{refused}");
    app.open_saved_mac(saved.clone()).unwrap();
    assert_eq!((its(&app), app.running.sessions.len()), (index, 2));
    // Its memory, floppies and battery are its own.
    app.mac_insert_file(index, 0, &floppy);
    let on = app.mac_on(index).unwrap();
    change(on.its(), |c| c.kilobytes = Some(4096));
    on.machine.board.clock.changes += 1;
    app.mac_do(index, Asked::Restart);
    let on = app.mac_on(index).expect("it's on again, its lock and disks having been let go");
    assert!(on.floppy(0).is_some(), "the floppy is in it again");
    assert_eq!(setup(on.its()).memory(Model::Plus), 4096);
    assert!(saved.folder.join("mac-pram-plus.bin").is_file());
    assert_eq!(saved.now().setting("floppy"), Some(floppy.display().to_string().as_str()));
    assert_eq!(crate::mac_roms::chosen(), others, "the other Mac's are as they were");
    // The box to pick a hard disk is the other's alone.
    tab_frame(&mut app, &ctx, Vec::new());
    let found = crate::access::tests::nodes(&tab_frame(&mut app, &ctx, Vec::new()));
    assert!(crate::access::tests::find(&found, egui::accesskit::Role::Button, "Hard disk\u{2026}").is_none());
    app.mac_do(index, Asked::Stop);
    assert!(!crate::machine_store::lock_is_held(&saved.folder));
    app.switch_mac_tab_on();
    assert!(crate::machine_store::lock_is_held(&saved.folder), "switched on from its tab, it's the same machine");
    app.open_mac_tab();
    assert!(app.docs[app.active].mac_saved.is_none());
    app.stop_all_sessions();

    // On one with no ROM for its model, that's said.
    let mut small = saved.now();
    small.set_setting("model", "512k");
    small.save().unwrap();
    app.run_mac_with(Runnable::from_file("a.dsk", disk(409_600, true)).unwrap(), Some(small)).unwrap();
    let SessionKind::Mac { machine, error, .. } = &app.running.sessions[0].kind else { panic!("a Mac") };
    assert!(matches!(**machine, MacRun::NeedsRom) && error.as_deref().is_some_and(|e| e.contains("Macintosh 512K")), "{error:?}");
    app.stop_all_sessions();
    let _ = std::fs::remove_dir_all(&dir);
}

use super::super::tests::{app_with, draw};
use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-send-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Draws frames until sends and add-ons have finished.
fn settle(app: &mut Limoniter, ctx: &Context) {
    let began = Instant::now();
    loop {
        draw(app, ctx, Vec::new());
        if app.sends.jobs.is_empty() && app.script.is_none() && app.addon_queue.is_empty() && app.send_pending.is_none() {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "the send never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn folder_device(name: &str, path: &Path, preset: Option<&str>) -> Device {
    Device { name: name.into(), place: Place::Folder { path: path.to_path_buf() }, preset: preset.map(str::to_string), eject: false }
}

#[test]
fn a_file_is_sent_to_a_folder_and_sent_again_in_one_go() {
    let dir = scratch("folder");
    let file = dir.join("game.bas");
    std::fs::write(&file, "10 PRINT \"HELLO\"\n20 GOTO 10\n").unwrap();
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![folder_device("Share", &dir.join("share"), None), folder_device("Commodore", &dir.join("c64"), Some("commodore"))];
    assert!(app.open_path(&file));
    // The box offers the file's own name, and sends it as it's saved.
    app.open_send_box(0);
    let Dialog::Send(state) = &mut app.dialog else { panic!("the send box is open") };
    assert_eq!(state.name, "game.bas");
    state.name = "GAME.BAS".into();
    let name = state.name.clone();
    app.close_dialog();
    app.begin_send(app.active, app.sends.devices[0].clone(), name);
    settle(&mut app, &ctx);
    assert_eq!(std::fs::read(dir.join("share").join("GAME.BAS")).unwrap(), b"10 PRINT \"HELLO\"\n20 GOTO 10\n");
    assert!(app.send_status().unwrap().0.contains("Sent GAME.BAS to Share"));
    // The file itself is still where it was, and still saves there.
    assert_eq!(app.docs[app.active].path.as_deref(), Some(file.as_path()));
    // Changed and sent again: same place, same name, no questions.
    app.doc().text.set_line_keeping_cursor(1, vec!["20 GOTO 20".into()]);
    app.send_again();
    settle(&mut app, &ctx);
    assert_eq!(std::fs::read_to_string(dir.join("share").join("GAME.BAS")).unwrap(), "10 PRINT \"HELLO\"\n20 GOTO 20\n");
    // A device with its own encoding: PETSCII with CR line endings, upper case letters as PETSCII has them.
    app.open_send_box(1);
    app.close_dialog();
    app.begin_send(app.active, app.sends.devices[1].clone(), "game.seq".into());
    settle(&mut app, &ctx);
    let sent = std::fs::read(dir.join("c64").join("game.seq")).unwrap();
    assert!(sent.contains(&b'\r') && !sent.contains(&b'\n'), "{sent:?}");
    // Send again now goes to the device used last.
    assert_eq!(app.sends.last[0].1, "Commodore");
    // What was sent is remembered with the settings, and read back.
    let back = Sends::from_settings(&app.sends.to_settings());
    assert_eq!(back.devices, app.sends.devices);
    assert_eq!(back.last.first().map(|(_, device, name)| (device.as_str(), name.as_str())), Some(("Commodore", "game.seq")));
    assert_eq!(back.stamps.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_add_on_can_rename_a_file_on_its_way_out() {
    let dir = scratch("addon");
    std::fs::create_dir_all(dir.join(crate::addons::FOLDER)).unwrap();
    let addon = dir.join(crate::addons::FOLDER).join("Names.rhai");
    std::fs::write(&addon, "//! name: Eight-three names\n//! on_send: before_sending\nfn before_sending() { if send_device() == \"Card\" { set_send_name(\"GAME.BAS\"); } }\n").unwrap();
    let file = dir.join("my long game name.bas");
    std::fs::write(&file, "10 REM\n").unwrap();
    let (mut app, ctx) = app_with("");
    app.addons = crate::addons::AddOns::new(Some(dir.clone()));
    app.addons.refresh();
    app.addons.set_on(&addon, true);
    app.sends.devices = vec![folder_device("Card", &dir.join("card"), None)];
    assert!(app.open_path(&file));
    app.begin_send(app.active, app.sends.devices[0].clone(), "my long game name.bas".into());
    settle(&mut app, &ctx);
    assert!(dir.join("card").join("GAME.BAS").is_file());
    assert!(!dir.join("card").join("my long game name.bas").exists());
    assert_eq!(app.sends.last[0].2, "GAME.BAS");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_waits_for_the_next_to_fetch_it() {
    let dir = scratch("next");
    let file = dir.join("hello.bas");
    std::fs::write(&file, "10 PRINT 1\n").unwrap();
    let (mut app, ctx) = app_with("");
    app.sends.next_port = 0;
    app.sends.devices = vec![Device { name: "Next".into(), place: Place::NextSync { folder: "/home/me".into(), inbox: String::new(), run: false }, preset: None, eject: false }];
    assert!(app.open_path(&file));
    app.begin_send(app.active, app.sends.devices[0].clone(), "hello.bas".into());
    settle(&mut app, &ctx);
    let server = app.sends.nextsync.as_ref().expect("listening for the Next");
    let waiting: Vec<(String, Vec<u8>)> = server.shared.lock().unwrap().waiting.iter().map(|w| (w.path.clone(), w.data.to_vec())).collect();
    assert_eq!(waiting, [("/home/me/hello.bas".to_string(), b"10 PRINT 1\n".to_vec())]);
    assert!(app.send_status().unwrap().0.contains("waiting for .sync"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_basic_listing_is_sent_as_the_program_it_lists() {
    let dir = scratch("listing");
    let file = dir.join("stars.bas");
    let program = crate::basic::tokenise_spectrum(&["  10 BORDER 1: LAYER 2,1", "  20 PRINT \"hi\""], crate::basic::ZxDialect::Next).unwrap();
    std::fs::write(&file, crate::basic::plus3dos_file(&program, None)).unwrap();
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![folder_device("Card", &dir.join("card"), Some("commodore"))];
    assert!(app.open_path(&file));
    app.open_basic_listing();
    assert_eq!(app.docs[app.active].listing_of, Some((crate::basic::Machine::Next, "stars".to_string())));
    // Edited, and sent: it goes as the program, under the program's name, whatever the device does to text.
    app.doc().text.set_line_keeping_cursor(1, vec!["  20 PRINT \"changed\"".into()]);
    app.open_send_box(0);
    let Dialog::Send(state) = &app.dialog else { panic!("the send box is open") };
    assert_eq!(state.name, "stars.bas");
    let name = state.name.clone();
    app.close_dialog();
    app.begin_send(app.active, app.sends.devices[0].clone(), name);
    settle(&mut app, &ctx);
    let sent = std::fs::read(dir.join("card").join("stars.bas")).unwrap();
    let edited = crate::basic::tokenise_spectrum(&["  10 BORDER 1: LAYER 2,1", "  20 PRINT \"changed\""], crate::basic::ZxDialect::Next).unwrap();
    assert_eq!(sent, crate::basic::plus3dos_file(&edited, None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_listing_knows_its_machine_only_when_that_is_clear() {
    use crate::basic::{CbmMachine, Machine, machine_of};
    let next = crate::basic::ZxDialect::Next.name();
    let spectrum = crate::basic::ZxDialect::Spectrum.name();
    assert_eq!(machine_of(next, "bas", &[]), Some(Machine::Next));
    assert_eq!(machine_of(spectrum, "tap", &[]), Some(Machine::Spectrum));
    assert_eq!(machine_of(spectrum, "bas", &[]), None, "a 48K program in a +3DOS file could go back either way");
    assert_eq!(machine_of("Commodore BASIC 2.0", "prg", &[0x01, 0x08]), Some(Machine::Commodore(CbmMachine::C64)));
    assert_eq!(machine_of("Commodore BASIC 2.0", "prg", &[0x01, 0x10]), Some(Machine::Commodore(CbmMachine::Vic20)));
    assert_eq!(machine_of("Commodore BASIC 7.0", "prg", &[0x01, 0x1C]), Some(Machine::Commodore(CbmMachine::C128)));
    assert_eq!(machine_of("Atari BASIC", "bas", &[]), None);
}

#[test]
fn the_devices_box_lists_emulators_to_get_and_adds_one_downloaded() {
    let (mut app, ctx) = app_with("");
    app.open_devices_box();
    let Dialog::Devices(state) = &mut app.dialog else { panic!("no Devices box") };
    state.getting = Some(crate::emulators::KNOWN.iter().filter(|e| !e.programs.is_empty()).map(|e| (e, None)).collect());
    // As a download finishing would hand it back.
    let vice = crate::emulators::by_id("vice").unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    send.send(Ok(PathBuf::from("emulators/vice/bin/x64sc"))).unwrap();
    state.download = Some((vice, receive));
    draw(&mut app, &ctx, Vec::new());
    let Dialog::Devices(state) = &app.dialog else { panic!("the box closed") };
    assert!(state.download.is_none());
    assert!(state.get_note.contains("VICE is installed"));
    assert!(state.devices.iter().any(|d| matches!(&d.place, Place::Emulator { emulator, .. } if emulator == "vice")));
}

#[test]
fn a_file_goes_straight_to_a_listening_next_and_is_checked() {
    use crate::next_listen::tests::Fake;
    let dir = scratch("next-live");
    let file = dir.join("hello.bas");
    std::fs::write(&file, "10 PRINT 1\n").unwrap();
    let (mut app, ctx) = app_with("");
    app.sends.next_port = 0;
    app.sends.devices = vec![Device { name: "Next".into(), place: Place::NextSync { folder: "/home/me".into(), inbox: dir.join("inbox").display().to_string(), run: false }, preset: None, eject: false }];
    // The server is there for the Next to find as soon as there is a device for one.
    draw(&mut app, &ctx, Vec::new());
    let port = app.sends.nextsync.as_ref().expect("listening for the Next").port;
    let fake = Fake::new(Some(("sync", "5.9.17")));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let _handle = fake.clone().connect(port, stop.clone());
    let began = Instant::now();
    while !app.sends.nextsync.as_ref().unwrap().hub().is_listening() {
        draw(&mut app, &ctx, Vec::new());
        assert!(began.elapsed() < Duration::from_secs(10), "the Next never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.open_path(&file));
    app.begin_send(app.active, app.sends.devices[0].clone(), "hello.bas".into());
    let began = Instant::now();
    loop {
        draw(&mut app, &ctx, Vec::new());
        if app.sends.next_puts.is_empty() && app.send_pending.is_none() && app.send_status().is_some_and(|(words, _)| words.contains("Sent")) {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "the file never reached the Next: {:?}", app.send_status());
        std::thread::sleep(Duration::from_millis(5));
    }
    // On the card at once, checked by its CRC-32, and nothing left waiting for .sync.
    assert_eq!(fake.card.lock().unwrap().files["/home/me/hello.bas"], b"10 PRINT 1\n");
    let (words, more) = app.send_status().unwrap();
    assert!(words.contains("/home/me/hello.bas") && more.contains("checked"), "{words} / {more}");
    assert!(app.sends.nextsync.as_ref().unwrap().shared.lock().unwrap().waiting.is_empty());
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(&dir);
}

fn waiting_of(app: &Limoniter) -> Vec<(String, Vec<u8>)> {
    app.sends.nextsync.as_ref().expect("listening for the Next").shared.lock().unwrap().waiting.iter().map(|w| (w.path.clone(), w.data.to_vec())).collect()
}

#[test]
fn send_and_run_queues_a_listings_program_and_then_the_launcher() {
    let dir = scratch("sendrun-listing");
    let file = dir.join("stars.bas");
    let program = crate::basic::tokenise_spectrum(&["  10 BORDER 1", "  20 PRINT \"hi\""], crate::basic::ZxDialect::Next).unwrap();
    std::fs::write(&file, crate::basic::plus3dos_file(&program, None)).unwrap();
    let (mut app, ctx) = app_with("");
    app.sends.next_port = 0;
    app.sends.devices = vec![Device { name: "Next".into(), place: Place::NextSync { folder: "/games".into(), inbox: String::new(), run: false }, preset: None, eject: false }];
    assert!(app.open_path(&file));
    app.open_basic_listing();
    app.send_and_run_command();
    settle(&mut app, &ctx);
    let waiting = waiting_of(&app);
    assert_eq!(waiting.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["/games/stars listing.bas", "/limoniter/run.bas"], "the launcher comes after the program");
    assert_eq!(u16::from_le_bytes([waiting[0].1[18], waiting[0].1[19]]), 10, "autostart at the first line");
    assert_eq!(waiting[1].1, crate::next_run::launcher(crate::next_run::Kind::Basic, "/games/stars listing.bas").unwrap());
    assert!(!app.sends.force_run, "only the one send");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_device_with_send_and_run_ticked_runs_a_nex_and_refuses_what_it_cannot_start() {
    let dir = scratch("sendrun-nex");
    let (mut app, ctx) = app_with("");
    app.sends.next_port = 0;
    app.sends.devices = vec![Device { name: "Next".into(), place: Place::NextSync { folder: "/".into(), inbox: String::new(), run: true }, preset: None, eject: false }];
    let nex = dir.join("game.nex");
    std::fs::write(&nex, b"Next\x00\x01\x02").unwrap();
    assert!(app.open_path(&nex));
    app.begin_send(app.active, app.sends.devices[0].clone(), "game.nex".into());
    settle(&mut app, &ctx);
    let waiting = waiting_of(&app);
    assert_eq!(waiting[0], ("/game.nex".to_string(), b"Next\x00\x01\x02".to_vec()));
    assert_eq!(waiting[1].0, "/limoniter/run.bas");
    // Something it can't start goes as a plain copy, with a word, and no launcher.
    let other = dir.join("notes.txt");
    std::fs::write(&other, b"hello").unwrap();
    assert!(app.open_path(&other));
    app.begin_send(app.active, app.sends.devices[0].clone(), "notes.txt".into());
    settle(&mut app, &ctx);
    assert!(waiting_of(&app).iter().any(|(p, _)| p == "/notes.txt"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_send_and_run_tick_is_kept_in_the_settings() {
    let device = Device { name: "Next".into(), place: Place::NextSync { folder: "/".into(), inbox: String::new(), run: true }, preset: None, eject: false };
    let line = device.to_setting();
    assert_eq!(Device::from_setting(line.trim_end().strip_prefix("send_device=").unwrap()), Some(device));
}

#[test]
fn a_flashair_send_shows_its_steps_in_the_send_box() {
    let dir = scratch("flashair");
    let file = dir.join("game.bas");
    std::fs::write(&file, "TAPE").unwrap();
    let (host, card) = crate::wifi_stick::tests::fake_flashair(false);
    let (mut app, ctx) = app_with("");
    app.sends.devices = vec![Device { name: "DivMMC".into(), place: Place::FlashAir { host: host.clone(), folder: "GAMES".into() }, preset: None, eject: false }];
    assert!(app.open_path(&file));
    // Sent from the box: the box stays, following the steps, and says how it ended.
    app.open_send_box(0);
    let Dialog::Send(state) = &mut app.dialog else { panic!("the send box is open") };
    state.watching = true;
    app.begin_send(app.active, app.sends.devices[0].clone(), "GAME.BAS".into());
    settle(&mut app, &ctx);
    if let Dialog::Message { body, .. } = &app.dialog {
        panic!("a message instead: {body}");
    }
    let Dialog::Send(state) = &app.dialog else { panic!("the box is still open") };
    let steps = state.steps.as_ref().unwrap().lock().unwrap().clone();
    assert_eq!(steps.len(), 5, "{steps:?}");
    assert!(steps[1].contains("writing") && steps[4] == "Done.", "{steps:?}");
    assert!(matches!(&state.finished, Some(Ok(words)) if words.contains("Sent GAME.BAS to DivMMC")), "{:?}", state.finished);
    assert_eq!(card.files.lock().unwrap()[0].2, b"TAPE");
    // The card's stamp is kept, so sending again replaces it without asking.
    assert_eq!(app.sends.stamps.len(), 1);
    app.close_dialog();
    app.send_again();
    settle(&mut app, &ctx);
    assert_eq!(card.heard.lock().unwrap().iter().filter(|h| h.starts_with("POST")).count(), 2);
    assert!(app.send_status().unwrap().0.contains("Sent GAME.BAS to DivMMC"));
    // A card that refuses says why in the box, not in a box of its own.
    let (refusing, _) = crate::wifi_stick::tests::fake_flashair(true);
    app.sends.devices[0].place = Place::FlashAir { host: refusing, folder: String::new() };
    app.open_send_box(0);
    if let Dialog::Send(state) = &mut app.dialog {
        state.watching = true;
    }
    app.begin_send(app.active, app.sends.devices[0].clone(), "GAME.BAS".into());
    settle(&mut app, &ctx);
    let Dialog::Send(state) = &app.dialog else { panic!("the box is still open") };
    assert!(matches!(&state.finished, Some(Err(problem)) if problem.contains("UPLOAD=1")), "{:?}", state.finished);
    let _ = std::fs::remove_dir_all(&dir);
}

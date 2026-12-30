use super::super::tests::{app_with, draw};
use super::*;
use std::sync::Arc;

fn disk(name: &str) -> Runnable {
    Runnable { machine: Machine::Amiga, format: Format::Adf, name: name.into(), bytes: Arc::new(crate::media::write::Blank::AmigaDd.make("Empty")) }
}

#[test]
fn with_no_kickstart_it_asks_for_one_and_still_shows_its_panel() {
    let (mut app, ctx) = app_with("");
    app.start_built_in_amiga(disk("game.adf"), None, None, None).unwrap();
    let doc = app.docs[app.active].id;
    let index = app.built_in_amiga_of(doc).unwrap();
    let SessionKind::Amiga { machine, .. } = &app.running.sessions[index].kind else { panic!("an Amiga") };
    assert!(machine.amiga.is_none());
    assert_eq!(machine.floppy_labels(), [("DF0:".to_string(), Some("game.adf".to_string()))]);
    ctx.enable_accesskit();
    let words = crate::access::tests::listing(&crate::access::tests::nodes(&draw(&mut app, &ctx, Vec::new())));
    assert!(words.contains("needs its Kickstart"), "{words}");
    // Started again, it's still the one.
    app.start_built_in_amiga(disk("other.adf"), None, None, None).unwrap();
    assert_eq!(app.running.sessions.len(), 1);
}

#[test]
fn it_takes_floppies_and_programs_and_is_offered_after_what_there_was() {
    let (app, _ctx) = app_with("");
    let run = disk("game.adf");
    assert!(takes(&run).is_ok());
    assert!(takes(&Runnable { machine: Machine::Pc, ..run.clone() }).is_err());
    assert!(takes(&Runnable { bytes: Arc::new(vec![0; 1_802_240]), ..run.clone() }).is_ok(), "a high-density disk");
    assert!(takes(&Runnable { bytes: Arc::new(vec![0; 737_280]), ..run.clone() }).is_err());
    let targets = app.targets_for(&run);
    let at = |target| targets.iter().position(|(t, ..)| *t == target);
    assert!(at(run_host::Target::Amiga) > at(run_host::Target::Retro(Machine::Amiga)));
    assert_eq!(app.target_named(TARGET_NAME), Some(run_host::Target::Amiga));
}

#[test]
fn drives_are_added_changed_and_taken_away_and_keep_their_disks_over_a_restart() {
    let (mut app, _ctx) = app_with("");
    app.start_built_in_amiga(disk("game.adf"), None, None, None).unwrap();
    let index = app.running.sessions.len() - 1;
    let SessionKind::Amiga { machine: on, .. } = &mut app.running.sessions[index].kind else { panic!("an Amiga") };
    let floppy = |name: &str, length: usize| Floppy::loose(name, Arc::new(vec![0; length]));
    assert!(on.insert(1, "none.adf", vec![0; 901_120]).is_err(), "there's only the one");
    on.drive_act(2, Act::Add).unwrap();
    assert!(on.drives.added);
    // The Machines panel counts the drives there are: its second is DF2.
    on.insert(1, "data.adf", vec![0; 901_120]).unwrap();
    assert_eq!(on.floppy_labels()[1], ("DF2:".to_string(), Some("data.adf".to_string())));
    let refused = on.put(2, floppy("big.adf", 1_802_240)).unwrap_err();
    assert!(refused.contains("DF2"), "{refused}");
    on.drive_act(2, Act::Kind(1)).unwrap();
    on.put(2, floppy("big.adf", 1_802_240)).unwrap();
    on.drive_act(2, Act::Eject).unwrap();
    assert_eq!(on.floppy_labels()[1].1, None);
    on.drive_act(2, Act::Reinsert).unwrap();
    assert_eq!(on.floppy_labels()[1].1.as_deref(), Some("big.adf"));
    // Made ordinary, it can't keep it.
    let drives = on.drives.clone();
    on.drive_act(2, Act::Kind(0)).unwrap();
    assert_eq!(on.floppy_labels()[1].1, None);
    on.drive_act(2, Act::Disconnect).unwrap();
    assert_eq!(on.floppy_labels().len(), 1);
    // Another, with the same drives, is given what was in them.
    on.drives.all[2] = Some(Drive { kind: 1, ..Drive::default() });
    on.take_disks(drives);
    assert_eq!(on.floppy_labels()[1].1.as_deref(), Some("big.adf"));
}

#[test]
fn a_saved_aaa_machine_keeps_its_own_settings_and_starts_with_no_floppy() {
    let (mut app, _ctx) = app_with("");
    let root = std::env::temp_dir().join(format!("limoniter-saved-aaa-{}", std::process::id()));
    let store = crate::machine_store::Store::at(root.clone());
    let saved = store.create("Dream", "amiga", vec![("model".into(), crate::machine_settings::AAA.into())]).unwrap();
    let nothing = Runnable { machine: Machine::Amiga, format: Format::Adf, name: "Dream".into(), bytes: Arc::default() };
    app.start_built_in_amiga(nothing, Some(saved.clone()), None, None).unwrap();
    let SessionKind::Amiga { machine: on, .. } = &mut app.running.sessions.last_mut().unwrap().kind else { panic!("an Amiga") };
    assert_eq!((on.model, on.floppy_labels()), (Model::Aaa, vec![("DF0:".to_string(), None)]));
    assert!(crate::machine_store::lock_is_held(&saved.folder));
    let mut chosen = on.settings();
    chosen.ntsc = true;
    chosen.drives[1] = Some(true);
    on.set(chosen).unwrap();
    assert!(!amiga::chosen().ntsc, "the others' settings are as they were");
    let again = settings_of(&store.get("Dream").unwrap());
    assert_eq!((again.model, again.ntsc, again.drives[1]), (Some(Model::Aaa), true, Some(true)));
    app.running.sessions.clear();
    assert!(!crate::machine_store::lock_is_held(&saved.folder));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn f9_on_a_hard_disk_asks_once_then_starts_an_amiga_with_it_and_changes_no_setting() {
    let dir = std::env::temp_dir().join(format!("limoniter-f9-hdf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("work.hdf");
    crate::hard_disk::make_formatted_hdf(&path, 10, "DH0", "Work").unwrap();
    let blank = dir.join("blank.hdf");
    std::fs::write(&blank, vec![0; 1 << 20]).unwrap();
    let (mut app, ctx) = app_with("");
    let before = amiga::chosen();
    assert!(app.open_path(&path));
    app.run_on_machine();
    assert!(app.running.asked_disk.is_some() && app.running.sessions.is_empty(), "it asks first");
    // A copy is made beside it, opened and run, and this one's still to be asked about.
    app.running.asked_disk.as_mut().unwrap().copying = Some(crate::disk_take::Taking::start(path.clone(), crate::disk_take::free_copy_name(&path)));
    for _ in 0..2000 {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| app.hard_disk_question(ui.ctx()));
        if app.running.asked_disk.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let copy = dir.join("work copy.hdf");
    assert_eq!(app.docs[app.active].path.as_deref(), Some(copy.as_path()));
    let SessionKind::Amiga { machine: on, .. } = &app.running.sessions.last().unwrap().kind else { panic!("an Amiga") };
    assert!(on.model.has_hard_disk());
    assert_eq!((on.settings().hard_disk, on.floppy_labels()), (copy.display().to_string(), vec![("DF0:".to_string(), None)]));
    assert!(!crate::disk_take::is_allowed(&path));
    // Another chosen in its panel is for this run too.
    let SessionKind::Amiga { machine: on, .. } = &mut app.running.sessions.last_mut().unwrap().kind else { panic!("an Amiga") };
    let changed = Chosen { model: Some(Model::Aaa), hard_disk: String::new(), ..on.settings() };
    on.set(changed).unwrap();
    assert_eq!((on.settings().model, on.settings().hard_disk), (Some(Model::Aaa), String::new()));
    assert_eq!((amiga::chosen().model, amiga::chosen().hard_disk), (before.model, before.hard_disk));
    // The copy isn't asked about again.
    app.run_on_machine();
    assert!(app.running.asked_disk.is_none() && app.running.sessions.len() == 1);
    // One with nothing on it can't be started from, and it says so.
    assert!(app.open_path(&blank));
    app.run_on_machine();
    assert!(app.running.asked_disk.is_none() && matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("AmigaDOS")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn f9_on_a_cd_image_starts_an_aaa_amiga_with_it_in_the_drive() {
    let dir = std::env::temp_dir().join(format!("limoniter-f9-cd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The mark of a CD's file system is in its seventeenth block.
    let mut disc = vec![0u8; 40 * 2048];
    disc[16 * 2048..16 * 2048 + 6].copy_from_slice(b"\x01CD001");
    let (iso, sheet, other) = (dir.join("AAA Tests.iso"), dir.join("music.cue"), dir.join("rom.bin"));
    std::fs::write(&iso, &disc).unwrap();
    std::fs::write(&other, vec![0u8; 80 * 1024]).unwrap();
    std::fs::write(&sheet, "FILE \"AAA Tests.iso\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n").unwrap();
    assert!(crate::cd_drive::is_image(&iso) && crate::cd_drive::is_image(&sheet) && !crate::cd_drive::is_image(&other));
    let (mut app, _ctx) = app_with("");
    assert!(app.open_path(&iso));
    app.run_on_machine();
    let SessionKind::Amiga { machine: on, .. } = &app.running.sessions.last().expect("an Amiga is started").kind else { panic!("an Amiga") };
    assert!(on.model.is_aaa() && on.settings().hard_disk.is_empty());
    // Without a Kickstart there's no machine yet for the disc to go in.
    assert_eq!(on.cd.name().is_some(), on.amiga.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_aaa_machines_drives_are_high_density_and_leave_the_others_settings_alone() {
    let (mut app, _ctx) = app_with("");
    let own = Own { model: Model::Aaa, disk: String::new() };
    app.start_built_in_amiga(disk("game.adf"), None, Some(own), None).unwrap();
    let SessionKind::Amiga { machine: on, .. } = &mut app.running.sessions.last_mut().unwrap().kind else { panic!("an Amiga") };
    assert_eq!(on.drives.kinds(), [Some(1), None, None, None]);
    on.drive_act(1, Act::Add).unwrap();
    let big = Floppy::loose("big.adf", Arc::new(vec![0; 1_802_240]));
    on.put(1, big).unwrap();
    let mut chosen = Chosen { drives: [Some(false), None, None, Some(true)], ..Chosen::default() };
    on.keep_drives(&mut chosen);
    assert_eq!(chosen.drives, [Some(false), Some(false), None, None]);
    // And it has a CD-ROM drive, which an A500 hasn't.
    assert!(on.cd_row().is_some_and(|cd| cd.name == "CD0" && cd.holds.is_none()));
    on.model = Model::A500;
    assert!(on.cd_row().is_none());
}

#[test]
fn a_new_disk_made_for_a_drive_can_be_written_to_and_another_cannot() {
    let (mut app, _ctx) = app_with("");
    app.start_built_in_amiga(disk("game.adf"), None, None, None).unwrap();
    let SessionKind::Amiga { machine: on, .. } = &mut app.running.sessions.last_mut().unwrap().kind else { panic!("an Amiga") };
    let folder = std::env::temp_dir().join(format!("limoniter-new-disk-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    on.drive_act(1, Act::Add).unwrap();
    for (which, (_, high, _)) in blanks().into_iter().enumerate() {
        on.drive_act(1, Act::Kind(usize::from(high))).unwrap();
        on.new_disk(1, which, folder.join(format!("Work {which}.{}", blanks()[which].2.ending()))).unwrap();
        assert!(on.drives.all[1].as_ref().unwrap().disk.as_ref().unwrap().ours);
    }
    let copy = folder.join("copy.adf");
    std::fs::copy(folder.join("Work 0.adf"), &copy).unwrap();
    assert!(!Floppy::read(copy).unwrap().ours, "a copy made elsewhere is anyone's");
    // Changed since, it goes back in as it is now.
    let path = folder.join("Work 0.adf");
    on.put(1, Floppy::read(path.clone()).unwrap()).unwrap();
    crate::own_disks::write(&path, &vec![7; 901_120]).unwrap();
    on.drive_act(1, Act::Reinsert).unwrap();
    let held = on.drives.all[1].as_ref().unwrap().disk.as_ref().unwrap();
    assert!(held.ours && held.bytes[0] == 7);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_aaa_demo_disk_is_for_aaa_with_kickstart_33_and_goes_in_the_first_drive() {
    assert!(has_demo_disk(Model::Aaa, false) && !has_demo_disk(Model::Aaa, true) && !has_demo_disk(Model::A1200, false));
    let on = AmigaRun::start(&demo_disk(), None, None, None, None, false).unwrap();
    assert_eq!(on.floppy_labels()[0].1.as_deref(), Some("AAA-Demo-Disk.adf"));
}

#[test]
fn a_click_on_the_demo_disks_button_starts_the_amiga_again_with_it() {
    use egui::accesskit::Role;
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    app.start_built_in_amiga(disk("game.adf"), None, Some(Own { model: Model::Aaa, disk: String::new() }), None).unwrap();
    let nodes = crate::access::tests::nodes(&draw(&mut app, &ctx, Vec::new()));
    let button = crate::access::tests::find(&nodes, Role::Button, "AAA demo disk").unwrap_or_else(|| panic!("{}", crate::access::tests::listing(&nodes)));
    let place = button.bounds().unwrap();
    let pos = egui::pos2(((place.x0 + place.x1) / 2.0) as f32, ((place.y0 + place.y1) / 2.0) as f32);
    for pressed in [true, false] {
        draw(&mut app, &ctx, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
    }
    let [session] = &app.running.sessions[..] else { panic!("one Amiga") };
    let SessionKind::Amiga { machine, .. } = &session.kind else { panic!("an Amiga") };
    assert!(machine.model.is_aaa());
    assert_eq!(machine.floppy_labels()[0].1.as_deref(), Some("AAA-Demo-Disk.adf"));
}

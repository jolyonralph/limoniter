use super::super::tests::{app_with, draw};
use super::*;

/// The place of a built-in machine in the panel's list.
fn built_in(target: Target) -> usize {
    built_ins().iter().position(|b| b.target == target).expect("listed")
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-machines-panel-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A .COM that prints a letter and waits.
fn com(dir: &Path) -> PathBuf {
    let path = dir.join("HELLO.COM");
    std::fs::write(&path, [0xB4, 0x02, 0xB2, b'A', 0xCD, 0x21, 0xEB, 0xFE]).unwrap();
    path
}

/// A blank 360K PC floppy.
fn floppy(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, crate::media::write::Blank::PcFloppy360.make("GAMES")).unwrap();
    path
}

/// What the panel would do with a file dropped on a machine.
fn decided(app: &mut Limoniter, row: &Row, carried: &Carried) -> Result<Vec<Choice>, String> {
    let facts = app.machines_facts(carried);
    app.machines_panel.facts = Some(facts);
    let spot = app.machines_spot(row).expect("the machine is there");
    let facts = app.machines_panel.facts.as_ref().unwrap();
    mp::decide(&spot, facts.is_file, facts.size)
}

#[test]
fn the_panel_lists_whats_running_and_runs_the_one_chosen_inside_it() {
    use crate::access::tests::{listing, nodes};
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    app.machines_panel_screenshot_step("right");
    app.machines_start_built_in(built_in(Target::BuiltIn)).unwrap();
    assert_eq!(app.running.sessions.len(), 1, "a fresh Spectrum is running");
    let id = app.docs[app.active].id;
    assert_eq!(app.machines_panel.shown, Some(id), "and shown in the panel");
    assert!(app.machines_panel_has_front(), "so the main window leaves it out");
    let found = nodes(&draw(&mut app, &ctx, Vec::new()));
    let words = listing(&found);
    assert!(words.contains("Running now") && words.contains("Saved machines") && words.contains("Built into Limoniter"), "{words}");
    assert!(app.machines_panel.rows.iter().any(|(_, row)| matches!(row, Row::Running(t, _) if t == run_host::BUILT_IN_NAME)), "the running Spectrum is a row");
    // Stop, from its row.
    let row = app.machines_panel.rows.iter().find(|(_, r)| matches!(r, Row::Running(..))).unwrap().1.clone();
    app.machines_act(row, "stop");
    assert!(app.running.sessions.is_empty());
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.machines_panel.rows.iter().any(|(_, row)| matches!(row, Row::Running(..))));
}

#[test]
fn a_program_runs_on_a_machine_that_takes_it_and_others_say_why_not() {
    let (mut app, _ctx) = app_with("");
    let dir = scratch("program");
    let program = Carried::file(com(&dir));
    assert_eq!(decided(&mut app, &Row::BuiltIn(built_in(Target::Pc)), &program), Ok(vec![Choice::Run]));
    let refused = decided(&mut app, &Row::BuiltIn(built_in(Target::BuiltIn)), &program).unwrap_err();
    assert!(refused.contains("Spectrum"), "{refused}");
    // Dropped on the PC, it's opened and run there, and the PC is shown in the panel.
    app.machines_drop(Row::BuiltIn(built_in(Target::Pc)), program);
    assert_eq!(app.running.sessions.len(), 1, "{:?}", app.machines_panel.note);
    assert_eq!(app.running.sessions[0].file, "HELLO.COM");
    assert_eq!(app.docs[app.active].path.as_deref(), Some(dir.join("HELLO.COM").as_path()));
    assert_eq!(app.machines_panel.shown, Some(app.docs[app.active].id));
    // A text file, on a machine with no hard disk: nothing fits, and it says so.
    let text = dir.join("notes.txt");
    std::fs::write(&text, "hello").unwrap();
    assert!(decided(&mut app, &Row::BuiltIn(built_in(Target::Pc)), &Carried::file(text)).is_err());
    // A folder is refused.
    assert!(decided(&mut app, &Row::BuiltIn(built_in(Target::Pc)), &Carried::file(dir.clone())).unwrap_err().contains("Folders"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_disk_starts_a_stopped_pc_and_goes_in_the_empty_drive_of_a_running_one() {
    let (mut app, _ctx) = app_with("");
    let dir = scratch("disk");
    let disk = Carried::file(floppy(&dir, "GAMES.IMG"));
    assert_eq!(decided(&mut app, &Row::BuiltIn(built_in(Target::Pc)), &disk), Ok(vec![Choice::StartWith]));
    // A PC running a program from its floppy in A:: the disk goes in B:, at once.
    app.machines_drop(Row::BuiltIn(built_in(Target::Pc)), Carried::file(com(&dir)));
    let row = Row::Running(super::pc_host::TARGET_NAME.into(), app.running.sessions[0].started);
    assert_eq!(decided(&mut app, &row, &disk), Ok(vec![Choice::Drive(1)]));
    app.machines_drop(row.clone(), disk.clone());
    let SessionKind::Pc { machine, .. } = &app.running.sessions[0].kind else { panic!("a PC") };
    assert_eq!(machine.floppy_labels()[1].1.as_deref(), Some("GAMES.IMG"));
    assert_eq!(app.running.sessions.len(), 1, "it kept running");
    // With both drives full, which one is asked, and a file from a disk image's list goes in as its bytes.
    let from_image = Carried::from_image("OTHER.IMG", crate::media::write::Blank::PcFloppy360.make("OTHER"));
    assert_eq!(decided(&mut app, &row, &from_image), Ok(vec![Choice::Drive(0), Choice::Drive(1)]));
    app.machines_drop(row.clone(), from_image.clone());
    let asking = app.machines_panel.asking.take().expect("a choice is asked");
    app.machines_do(&asking.row, &asking.carried, &asking.spot, Choice::Drive(0));
    let SessionKind::Pc { machine, .. } = &app.running.sessions[0].kind else { panic!("a PC") };
    assert_eq!(machine.floppy_labels()[0].1.as_deref(), Some("OTHER.IMG"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_is_copied_onto_a_saved_machines_hard_disk_but_not_while_it_runs() {
    let (mut app, _ctx) = app_with("");
    let dir = scratch("copy");
    let store = Store::standard().unwrap();
    let name = format!("Panel test {}", std::process::id());
    let mut saved = store.create(&name, "pc", Vec::new()).unwrap();
    crate::hard_disk::make_pc(&saved.folder.join("hd0.img"), 10, crate::hard_disk::PcDisk::Dos331, "WORK").unwrap();
    saved.disks.push("hd0.img".into());
    saved.save().unwrap();
    app.machines_panel.saved_read = None;
    app.machines_saved();
    let row = Row::Saved(name.clone());
    let text = dir.join("notes.txt");
    std::fs::write(&text, "hello\r\n").unwrap();
    assert_eq!(decided(&mut app, &row, &Carried::file(text.clone())), Ok(vec![Choice::Copy]));
    // A program: run it, or copy it on.
    assert_eq!(decided(&mut app, &row, &Carried::file(com(&dir))), Ok(vec![Choice::Run, Choice::Copy]));
    app.machines_drop(row.clone(), Carried::file(text.clone()));
    assert!(app.machines_panel.note.as_deref().is_some_and(|n| n.contains("C:\\DOWNLOADS\\notes.txt")), "{:?}", app.machines_panel.note);
    let image = std::fs::read(saved.folder.join("hd0.img")).unwrap();
    let volume = crate::media::open(Arc::new(image), "hd0.img").unwrap();
    let downloads = volume.list(None).unwrap().into_iter().find(|e| e.name == "DOWNLOADS").expect("the folder was made");
    assert!(volume.list(Some(&downloads)).unwrap().iter().any(|e| e.name == "notes.txt"));
    // The folder can be changed: the top of the disk.
    app.machines_set_folder(&name, "");
    app.machines_saved();
    app.machines_drop(row.clone(), Carried::file(text.clone()));
    assert!(app.machines_panel.note.as_deref().is_some_and(|n| n.contains("C:\\notes.txt")), "{:?}", app.machines_panel.note);
    // Running, it's refused, saying to stop it first.
    let lock = crate::machine_store::Lock::acquire(&store.get(&name).unwrap()).unwrap();
    let refused = decided(&mut app, &row, &Carried::file(text)).unwrap_err();
    assert!(refused.contains("stop it first"), "{refused}");
    drop(lock);
    let _ = store.delete(&name);
    let _ = std::fs::remove_dir_all(&dir);
}

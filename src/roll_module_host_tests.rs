//! A module made in the piano roll's box, and a module opened in the piano roll, through the window.

use super::super::tests::{app_with, command, draw};
use super::*;
use crate::tracker::play::notes::tests::{module, put, step};

fn wait(app: &mut Limoniter, ctx: &egui::Context, what: impl Fn(&Limoniter) -> bool) {
    let until = std::time::Instant::now() + Duration::from_secs(120);
    while !what(app) {
        assert!(std::time::Instant::now() < until, "it never came");
        draw(app, ctx, vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn from_the_tracker_to_the_roll_and_back() {
    let (mut app, ctx) = app_with("");
    let mut m = module(crate::tracker::doc::Target::Pc(8), 32);
    put(&mut m, 0, 0, step(49, 1, 0, 0));
    put(&mut m, 8, 1, step(53, 3, 0, 0));
    app.open_tracker(Editor::new(m), None, Some("tune.xm".into()), None);
    draw(&mut app, &ctx, vec![]);
    assert!(app.can(Command::EditInRoll));
    command(&mut app, &ctx, Command::EditInRoll);
    draw(&mut app, &ctx, vec![]);
    assert!(app.roll_front());
    assert_eq!(app.roll_tab().unwrap().song().tracks.len(), 3);
    let index = app.active;
    app.make_module(index);
    wait(&mut app, &ctx, |app| app.module_maker.as_ref().is_some_and(|m| m.is_ready()));
    // Another choice has it looked at again.
    app.module_maker.as_mut().unwrap().options.target = Target::Amiga8;
    draw(&mut app, &ctx, vec![]);
    wait(&mut app, &ctx, |app| app.module_maker.as_ref().is_some_and(|m| m.is_ready()));
    app.module_maker.as_mut().unwrap().make();
    wait(&mut app, &ctx, |app| app.module_maker.is_none());
    let tab = app.docs[app.active].tracker.as_deref().unwrap();
    assert!(tab.editor.module.target.is_amiga());
    assert_eq!(tab.editor.module.patterns[0].steps.iter().filter(|s| s.sample > 0).count(), 2);
    assert_eq!(app.docs[app.active].name(), "tune.mod");
}

#[test]
fn a_module_in_the_preview_is_opened_in_the_roll() {
    let dir = std::env::temp_dir().join(format!("limoniter-roll-module-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tune.mod");
    let mut m = module(crate::tracker::doc::Target::Amiga(4), 64);
    put(&mut m, 0, 0, step(13, 1, 0, 0));
    std::fs::write(&path, m.to_bytes()).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, vec![]);
    assert!(app.can(Command::EditInRoll));
    command(&mut app, &ctx, Command::EditInRoll);
    assert!(app.roll_front() && app.docs[app.active].path.is_none(), "it's a song of its own, and the module's left as it is");
    let tab = app.roll_tab().unwrap();
    assert_eq!(tab.song().tracks[1].notes[0].key, 60);
    // Another of the module's instruments, from the menu's list.
    tab.open_samples(&path);
    assert!(matches!(tab.instrument(1), crate::midi_doc::setup::Instrument::Sampled(s) if s.name == "Tone"));
    tab.use_samples(&crate::roll::samples::Pick::Module(2));
    assert!(matches!(tab.instrument(1), crate::midi_doc::setup::Instrument::Sampled(s) if s.name == "Short"));
    std::fs::remove_dir_all(&dir).unwrap();
}

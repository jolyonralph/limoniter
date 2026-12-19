//! The synthesizer's tab in the window: opened, saved, opened again, undone, and silent when it isn't in front.

use super::super::tests::{app_with, command, draw};
use super::*;
use crate::fm::patch::{CUTOFF, DRIVE};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-synth-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_menus_open_it_once_and_undo_works_in_it() {
    let (mut app, ctx) = app_with("");
    command(&mut app, &ctx, Command::Synthesizer);
    draw(&mut app, &ctx, vec![]);
    assert!(app.synth_front());
    let tabs = app.docs.len();
    command(&mut app, &ctx, Command::Synthesizer);
    assert_eq!(app.docs.len(), tabs, "the one there comes to the front");
    assert!(!app.docs[app.active].is_modified() && !app.can(Command::Undo));
    app.synth_tab().unwrap().set(DRIVE, 0.5);
    draw(&mut app, &ctx, vec![]);
    assert!(app.docs[app.active].is_modified() && app.can(Command::Undo));
    let ctrl_z = egui::Event::Key { key: egui::Key::Z, physical_key: Some(egui::Key::Z), pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND };
    draw(&mut app, &ctx, vec![ctrl_z]);
    assert!(!app.docs[app.active].is_modified());
    let tab = app.synth_tab().unwrap();
    assert!(!tab.is_held(60), "Ctrl+Z isn't the piano's Z");
    command(&mut app, &ctx, Command::Redo);
    assert!(app.docs[app.active].is_modified());
}

#[test]
fn a_sound_is_saved_and_opened_again_with_what_wasnt_understood() {
    let dir = folder("files");
    let path = dir.join("Mine.limfm");
    let (mut app, ctx) = app_with("");
    app.show_synth();
    app.synth_tab().unwrap().set(CUTOFF, 1234.0);
    app.synth_tab().unwrap().rename("Mine");
    assert!(app.synth_write(app.active, &path));
    draw(&mut app, &ctx, vec![]);
    assert!(!app.docs[app.active].is_modified());
    assert_eq!((app.docs[app.active].path.as_deref(), app.docs[app.active].name().as_str()), (Some(path.as_path()), "Mine.limfm"));

    let text = std::fs::read_to_string(&path).unwrap() + "\nfuture thing = 12\n";
    std::fs::write(&path, &text).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, vec![]);
    let tab = app.synth_tab().unwrap();
    assert_eq!((tab.patch().get(CUTOFF), tab.name()), (1234.0, "Mine"));
    assert!(tab.said.is_some(), "it says there's something it doesn't know");
    tab.set(DRIVE, 0.5);
    assert!(app.save(app.active));
    assert!(std::fs::read_to_string(&path).unwrap().contains("future thing = 12"));
    // Changed by something else: read again as a sound.
    let doc = app.reopened(app.active, &path).unwrap();
    assert_eq!(doc.synth.as_ref().unwrap().patch().get(DRIVE), 0.5);
    std::fs::write(dir.join("not.limfm"), [0xFF, 0, 1, 2]).unwrap();
    assert!(!app.open_path(&dir.join("not.limfm")), "a file that isn't a sound says so");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dx7_file_opens_with_its_list_and_other_syx_files_dont() {
    let dir = folder("syx");
    let (bank, other) = (dir.join("bank.syx"), dir.join("other.syx"));
    std::fs::write(&bank, crate::synth::syx::tests::bank()).unwrap();
    std::fs::write(&other, [0xF0, 0x41, 0x10, 0x16, 0x12, 0xF7]).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&bank));
    draw(&mut app, &ctx, vec![]);
    let tab = app.synth_tab().unwrap();
    assert_eq!(tab.bank.as_ref().unwrap().voices.len(), 32);
    assert!(!tab.is_modified() && tab.path().is_none(), "Save won't write over the DX7's file");
    app.open_path(&other);
    assert!(!app.synth_front());
    app.active = app.docs.iter().position(|d| d.synth.is_some()).unwrap();
    crate::synth::library::choose_folder(&dir).unwrap();
    app.synth_keep_bank(app.active);
    app.synth_keep_bank(app.active);
    for name in ["bank", "bank 2"] {
        assert_eq!(std::fs::read_dir(dir.join(name)).unwrap().count(), 32, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn it_gives_up_the_keyboards_for_settings_and_for_other_tabs() {
    let (mut app, ctx) = app_with("");
    app.show_synth();
    draw(&mut app, &ctx, vec![]);
    assert!(app.synth_tab().unwrap().playing.is_holding());
    app.dialog = Dialog::Settings(settings::WindowState::default());
    draw(&mut app, &ctx, vec![]);
    draw(&mut app, &ctx, vec![]);
    assert!(!app.synth_tab().unwrap().playing.is_holding());
    app.dialog = Dialog::None;
    draw(&mut app, &ctx, vec![]);
    assert!(app.synth_tab().unwrap().playing.is_holding());
    app.new_document();
    draw(&mut app, &ctx, vec![]);
    draw(&mut app, &ctx, vec![]);
    assert!(app.docs.iter().filter_map(|d| d.synth.as_ref()).all(|t| !t.playing.is_holding()));
}

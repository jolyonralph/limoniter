//! The chip tracker in the whole window: made from New as, its keys only while it has the focus, saved and read back,
//! exported, and drawn frames for every machine. Nothing here plays: no sound device is opened.

use super::tracker_host::TrackerCmd;
use super::*;
use crate::chiptrack::edit::CField;
use crate::chiptrack::{Machine, TableKind};
use egui::{Event, Modifiers, Pos2};

fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<Event>) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn app_with(machine: Machine) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.tracker_command(TrackerCmd::NewChip(machine));
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    (app, ctx)
}

fn tab(app: &mut Limoniter) -> &mut chip_screen::ChipTab {
    let at = app.active;
    app.docs[at].chip.as_deref_mut().unwrap()
}

fn key(app: &mut Limoniter, ctx: &Context, key: egui::Key, modifiers: Modifiers) {
    frame(app, ctx, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
}

#[test]
fn new_as_offers_each_machine_and_the_piano_and_digits_write() {
    let (mut app, ctx) = app_with(Machine::Spectrum128);
    assert!(app.chip_front());
    frame(&mut app, &ctx, vec![Event::Text("z".into())]);
    assert_eq!(tab(&mut app).editor.song.cell(0, 0, 0).note, 37);
    assert_eq!(tab(&mut app).editor.row, 1);
    assert!(app.docs[app.active].is_modified());
    key(&mut app, &ctx, egui::Key::F2, Modifiers::NONE);
    frame(&mut app, &ctx, vec![Event::Text("z".into())]);
    assert_eq!(tab(&mut app).editor.song.cell(0, 1, 0).note, 49);
    // Tab goes to the next track; the arrows through the fields.
    key(&mut app, &ctx, egui::Key::Tab, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.track, 1);
    key(&mut app, &ctx, egui::Key::ArrowRight, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.field, CField::InstrumentHigh);
    // Space turns editing off.
    frame(&mut app, &ctx, vec![Event::Text(" ".into())]);
    assert!(!tab(&mut app).editor.edit_mode);
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    assert_eq!(tab(&mut app).editor.song.cell(0, 0, 0).note, 0);
}

#[test]
fn the_keys_only_act_while_the_chip_tracker_has_the_focus() {
    let (mut app, ctx) = app_with(Machine::Bbc);
    app.new_document();
    assert!(!app.chip_front());
    frame(&mut app, &ctx, vec![Event::Text("z".into())]);
    app.active = app.docs.iter().position(|d| d.chip.is_some()).unwrap();
    assert_eq!(tab(&mut app).editor.song.cell(0, 0, 0).note, 0);
}

#[test]
fn every_machine_draws_in_both_views_and_has_its_tracks() {
    for machine in Machine::ALL {
        let (mut app, ctx) = app_with(machine);
        assert_eq!(tab(&mut app).editor.song.tracks(), machine.tracks());
        assert_eq!(tab(&mut app).vu.len(), machine.tracks());
        key(&mut app, &ctx, egui::Key::I, Modifiers::ALT);
        assert!(tab(&mut app).instruments_view);
        for _ in 0..2 {
            frame(&mut app, &ctx, Vec::new());
        }
        // The instrument editor's keys draw into the table.
        key(&mut app, &ctx, egui::Key::ArrowUp, Modifiers::NONE);
        frame(&mut app, &ctx, vec![Event::Text("]".into())]);
        assert!(!tab(&mut app).editor.current_instrument().unwrap().table(TableKind::Volume).values.is_empty());
        key(&mut app, &ctx, egui::Key::I, Modifiers::ALT);
        // The cursor goes through every track.
        for _ in 0..machine.tracks() {
            key(&mut app, &ctx, egui::Key::Tab, Modifiers::NONE);
        }
        assert_eq!(tab(&mut app).editor.track, 0);
        assert!(!tab(&mut app).status_words().is_empty());
    }
}

#[test]
fn a_song_is_saved_read_back_and_exported() {
    let dir = std::env::temp_dir().join(format!("chip-host-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, ctx) = app_with(Machine::MasterSystem);
    frame(&mut app, &ctx, vec![Event::Text("zxc".into())]);
    let at = app.active;
    let song = tab(&mut app).editor.song.clone();
    let path = dir.join("tune.lcs");
    assert!(app.chip_write(at, &path));
    assert!(!app.docs[at].is_modified());
    assert_eq!(file::read(&std::fs::read(&path).unwrap()).unwrap(), song);
    app.open_chip_bytes(&std::fs::read(&path).unwrap(), Some(path.clone())).unwrap();
    assert_eq!(tab(&mut app).editor.song, song);
    let (wav, vgm) = (dir.join("tune.wav"), dir.join("tune.vgm"));
    app.chip_export_to(app.active, &wav, false);
    app.chip_export_to(app.active, &vgm, true);
    assert_eq!(&std::fs::read(&wav).unwrap()[..4], b"RIFF");
    assert_eq!(&std::fs::read(&vgm).unwrap()[..4], b"Vgm ");
    // The TIA has no VGM, and it says so.
    let (mut app2, _) = app_with(Machine::Atari2600);
    let at = app2.active;
    let missing = dir.join("none.vgm");
    app2.chip_export_to(at, &missing, true);
    assert!(!missing.exists());
    assert!(tab(&mut app2).said.contains("TIA"));
    std::fs::remove_dir_all(&dir).ok();
}

use crate::chiptrack::file;

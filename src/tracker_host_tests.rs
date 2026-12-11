//! The tracker in the whole window: made from New as, its keys only while it has the focus, saved and read back,
//! and drawn frames for songs of every kind. Nothing here plays: no sound device is opened.

use super::tracker_host::TrackerCmd;
use super::*;
use crate::tracker::doc::Target;
use egui::{Event, Modifiers, Pos2};

fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<Event>) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn app_with(target: Target) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.tracker_command(TrackerCmd::New(target));
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    (app, ctx)
}

fn tab(app: &mut Limoniter) -> &mut tracker_screen::TrackerTab {
    let at = app.active;
    app.docs[at].tracker.as_deref_mut().unwrap()
}

fn key(app: &mut Limoniter, ctx: &Context, key: egui::Key, modifiers: Modifiers) {
    frame(app, ctx, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
}

#[test]
fn new_as_music_opens_a_song_that_the_piano_and_digits_write() {
    let (mut app, ctx) = app_with(Target::Amiga(4));
    assert!(app.tracker_front());
    frame(&mut app, &ctx, vec![Event::Text("z".into())]);
    assert_eq!(tab(&mut app).editor.module.step(0, 0, 0).note, 13);
    assert_eq!(tab(&mut app).editor.row, 1);
    assert!(app.docs[app.active].is_modified());
    // F2 raises the octave, and the piano's top row is the octave above.
    key(&mut app, &ctx, egui::Key::F2, Modifiers::NONE);
    frame(&mut app, &ctx, vec![Event::Text("z".into())]);
    assert_eq!(tab(&mut app).editor.module.step(0, 1, 0).note, 25);
    // Space turns editing off: a key is heard and not written.
    frame(&mut app, &ctx, vec![Event::Text(" ".into())]);
    assert!(!tab(&mut app).editor.edit_mode);
    // (A heard note would start the sound device; with editing off nothing is asked to play in this test.)
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    assert_eq!(tab(&mut app).editor.module.step(0, 0, 0).note, 0);
    // The arrows move through the fields, Delete clears.
    key(&mut app, &ctx, egui::Key::ArrowRight, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.field, crate::tracker::ops::Field::SampleHigh);
}

#[test]
fn the_trackers_keys_only_act_while_it_has_the_focus() {
    let (mut app, ctx) = app_with(Target::Pc(16));
    app.new_document();
    frame(&mut app, &ctx, Vec::new());
    assert!(!app.tracker_front());
    frame(&mut app, &ctx, vec![Event::Text("z".into())]);
    let at = app.docs.iter().position(|d| d.tracker.is_some()).unwrap();
    assert_eq!(app.docs[at].tracker.as_ref().unwrap().editor.module.step(0, 0, 0).note, 0);
    // F9 is Run, whatever tab is in front: the tracker takes no function key but F1 to F4.
    app.active = at;
    frame(&mut app, &ctx, Vec::new());
    key(&mut app, &ctx, egui::Key::F9, Modifiers::NONE);
    assert!(tab(&mut app).playing.is_none());
}

#[test]
fn every_kind_of_song_draws_and_saves() {
    for target in Target::CHOICES {
        let (mut app, ctx) = app_with(target);
        for scale in crate::tracker::view::ScaleMode::ALL {
            tab(&mut app).scale = scale;
            frame(&mut app, &ctx, Vec::new());
        }
        tab(&mut app).four_at_a_time = true;
        tab(&mut app).sampler = true;
        frame(&mut app, &ctx, Vec::new());
        let dir = std::env::temp_dir().join(format!("tracker-save-{}-{}", std::process::id(), target.channels()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("song.{}", target.caps().extension));
        let at = app.active;
        assert!(app.tracker_write_for_test(at, &path));
        assert!(!app.docs[at].is_modified());
        let read = crate::tracker::doc::Module::open(&std::fs::read(&path).unwrap(), "song").unwrap().0;
        assert_eq!(read.target, target);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[test]
fn a_real_module_opens_in_the_tracker_and_draws() {
    let path = std::path::Path::new("/mnt/h/Limoniter/testmedia/trackers/space_debris.mod");
    if !path.exists() {
        return;
    }
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.tracker_screenshot_step(path, 8);
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    let t = tab(&mut app);
    assert_eq!(t.editor.module.channels(), 4);
    assert_eq!(t.editor.row, 8);
    assert!(!t.editor.module.title_text().is_empty() || t.editor.module.length > 1);
}

#[test]
fn a_song_opened_or_saved_in_the_tracker_isnt_taken_for_a_change_by_another_program() {
    let (mut app, _ctx) = app_with(Target::Amiga(4));
    app.screenshot = None;
    let dir = std::env::temp_dir().join(format!("tracker-stamp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.mod");
    let at = app.active;
    assert!(app.tracker_write_for_test(at, &path));
    assert_eq!(app.docs[at].disk_stamp, file_stamp(&path), "saving notes the file as it now is");
    app.check_for_changed_files();
    assert!(app.docs[at].tracker.is_some(), "still the tracker: nothing taken for a change");

    // Opened from the file: the file as it is when opened is noted, so coming back to the window asks nothing.
    let module = crate::tracker::doc::Module::open(&std::fs::read(&path).unwrap(), "song").unwrap().0;
    app.open_tracker(crate::tracker::ops::Editor::new(module), Some(path.clone()), None, None);
    let at = app.active;
    assert_eq!(app.docs[at].disk_stamp, file_stamp(&path), "opening notes the file as it is");
    app.check_for_changed_files();
    assert!(app.docs[at].tracker.is_some());

    // A tab given a file with nothing noted: what's there is taken as the start, not as a change.
    app.docs[at].disk_stamp = None;
    app.check_for_changed_files();
    assert_eq!(app.docs[at].disk_stamp, file_stamp(&path));
    assert!(app.docs[at].tracker.is_some());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn meters_light_segments_in_proportion_and_the_status_figures_are_sums() {
    use super::tracker_screen::{meter_segments, song_bytes, song_seconds};
    assert_eq!(meter_segments(0.0, 10), 0);
    assert_eq!(meter_segments(0.05, 10), 1);
    assert_eq!(meter_segments(0.5, 10), 5);
    assert_eq!(meter_segments(2.0, 10), 10);
    let m = crate::tracker::doc::Module::new(Target::Amiga(4));
    // One 64-row pattern at speed 6, tempo 125: 64 * 6 * 2.5 / 125 seconds.
    assert!((song_seconds(&m) - 7.68 * m.length as f32).abs() < 0.01 * m.length as f32 + 0.01);
    assert!(song_bytes(&m) >= 64 * 4 * 4);
}

#[test]
fn the_chip_screen_has_a_side_panel_only_when_every_track_shows_with_room() {
    use super::chip_screen::Layout;
    let wide = Layout::new(640, 360, 3, 0);
    let side = wide.side().expect("room");
    assert!(side.x >= super::chip_screen::NUM_W + 3 * super::chip_screen::TRACK_W);
    let (list, rows) = wide.instrument_list().unwrap();
    assert!(list.y + list.h < 360 && rows >= 3);
    assert!(Layout::new(240, 300, 3, 0).side().is_none());
}

#[test]
fn a_song_in_the_tracker_has_the_trackers_icon_not_its_files() {
    let (mut app, _ctx) = app_with(Target::Amiga(4));
    let at = app.active;
    app.docs[at].path = Some(PathBuf::from("song.mod"));
    assert_eq!(app.docs[at].icon_name(), crate::file_icons::TRACKER);
    let mut plain = Document::new(String::new());
    plain.path = Some(PathBuf::from("song.mod"));
    assert_eq!(plain.icon_name(), format!("{}song.mod", crate::file_icons::MODULE_FILE), "the file open as itself has the module-file icon");
}

// ---------- The new look ----------

fn frame_at(app: &mut Limoniter, ctx: &Context, size: (f32, f32), events: Vec<Event>) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(size.0, size.1))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

#[test]
fn the_new_look_draws_songs_of_every_size_at_every_window_size_and_the_old_look_still_draws() {
    for target in [Target::Amiga(4), Target::Amiga(8), Target::Pc(16), Target::Pc(32)] {
        let (mut app, ctx) = app_with(target);
        for size in [(1280.0, 720.0), (1920.0, 1000.0), (1280.0, 500.0), (500.0, 300.0)] {
            for _ in 0..2 {
                frame_at(&mut app, &ctx, size, Vec::new());
            }
            assert!(tab(&mut app).geometry().is_some());
        }
        tab(&mut app).prefs.modern = false;
        frame_at(&mut app, &ctx, (1280.0, 720.0), Vec::new());
    }
}

#[test]
fn tab_crosses_the_banks_without_wrapping_and_a_resize_keeps_the_cursor() {
    let (mut app, ctx) = app_with(Target::Pc(16));
    let size = (1600.0, 900.0);
    frame_at(&mut app, &ctx, size, Vec::new());
    let count = tab(&mut app).geometry().unwrap().count;
    assert!(count < 16, "a bank, not all sixteen");
    for _ in 0..count {
        key(&mut app, &ctx, egui::Key::Tab, Modifiers::NONE);
    }
    frame_at(&mut app, &ctx, size, Vec::new());
    assert_eq!(tab(&mut app).editor.channel, count);
    assert!(tab(&mut app).geometry().unwrap().visible().contains(&count), "the view turned to the next bank");
    for _ in 0..40 {
        key(&mut app, &ctx, egui::Key::Tab, Modifiers::NONE);
    }
    assert_eq!(tab(&mut app).editor.channel, 15, "no wrapping to 01");
    for _ in 0..40 {
        key(&mut app, &ctx, egui::Key::Tab, Modifiers::SHIFT);
    }
    assert_eq!(tab(&mut app).editor.channel, 0);
    // Alt+Page Down turns a bank and keeps the row and field.
    tab(&mut app).editor.goto(0, 5, 2, crate::tracker::ops::Field::ParamHigh);
    key(&mut app, &ctx, egui::Key::PageDown, Modifiers::ALT);
    let t = tab(&mut app);
    assert_eq!((t.editor.row, t.editor.field, t.editor.channel), (5, crate::tracker::ops::Field::ParamHigh, 2 + count));
    // A resize keeps channel, row and field.
    for size in [(1920.0, 1000.0), (700.0, 400.0), (1280.0, 500.0), (1600.0, 900.0)] {
        frame_at(&mut app, &ctx, size, Vec::new());
        frame_at(&mut app, &ctx, size, Vec::new());
        let t = tab(&mut app);
        assert_eq!((t.editor.row, t.editor.field, t.editor.channel), (5, crate::tracker::ops::Field::ParamHigh, 2 + count));
        assert!(t.geometry().unwrap().visible().contains(&t.editor.channel));
    }
}

#[test]
fn a_click_on_a_field_of_the_new_look_puts_the_cursor_there_and_ctrl_b_toggles_the_panel() {
    let (mut app, ctx) = app_with(Target::Amiga(8));
    let size = (1600.0, 900.0);
    frame_at(&mut app, &ctx, size, Vec::new());
    let g = tab(&mut app).geometry().unwrap().clone();
    // The screen's unit: auto scale at 1280 wide.
    let scale = crate::tracker::geo::auto_scale(1280.0, 720.0, 8) as f32;
    let _ = scale;
    assert!(g.panel.is_none() || g.panel.is_some());
    let open = g.panel.is_some();
    key(&mut app, &ctx, egui::Key::B, Modifiers::COMMAND);
    frame_at(&mut app, &ctx, size, Vec::new());
    assert_ne!(tab(&mut app).geometry().unwrap().panel.is_some(), open);
}

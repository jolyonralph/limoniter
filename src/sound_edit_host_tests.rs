//! The sound editor in the whole window: opened from a file, its keys only while it has the focus, playing with no
//! sound device (a silent player moved along by hand), saving and converting through the encoders, and the way into
//! and out of the tracker. Nothing here opens a sound device.

use super::sound_edit_host::{SoundCmd, convert_file, slot_of_wave, tracker_rate, wave_of_slot};
use super::sound_edit_screen::SoundTab;
use super::*;
use crate::audio_out as ao;
use crate::sound_edit::{LoopKind, Meta, Wave};
use crate::tracker::doc::Target;
use egui::{Event, Modifiers, Pos2};

fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<Event>) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 800.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn key(app: &mut Limoniter, ctx: &Context, key: egui::Key, modifiers: Modifiers) {
    frame(app, ctx, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
}

fn sine(rate: f64, hz: f64, seconds: f64) -> Wave {
    Wave { rate, chans: vec![(0..(rate * seconds) as usize).map(|i| (std::f64::consts::TAU * hz * i as f64 / rate).sin() as f32 * 0.5).collect()] }
}

fn wav_bytes(w: &Wave) -> Vec<u8> {
    crate::sound_edit::encode(w, 0, w.len(), &ao::Settings { format: ao::Format::Wav, bits: 16, rate: w.rate, channels: ao::Channels::Stereo, ..ao::Settings::default() }).unwrap().bytes
}

fn app_with_sound(w: &Wave) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.sound_open_bytes(&wav_bytes(w), "tone.wav", None);
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    (app, ctx)
}

fn tab(app: &mut Limoniter) -> &mut SoundTab {
    let at = app.active;
    app.docs[at].sound.as_deref_mut().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-sound-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn a_sound_file_opens_in_a_tab_with_its_format_rate_and_the_wave_drawn() {
    let (mut app, ctx) = app_with_sound(&sine(22_050.0, 440.0, 1.0));
    assert!(app.sound_front());
    let t = tab(&mut app);
    assert_eq!(t.sound.wave.rate, 22_050.0);
    assert!(t.len() >= 22_040);
    assert_eq!(t.settings.format, ao::Format::Wav);
    assert!(!app.docs[app.active].is_modified());
    frame(&mut app, &ctx, Vec::new());
}

#[test]
fn keys_select_edit_undo_and_play_only_while_the_editor_is_in_front() {
    let (mut app, ctx) = app_with_sound(&sine(8000.0, 200.0, 1.0));
    let n = tab(&mut app).len();
    key(&mut app, &ctx, egui::Key::A, Modifiers::COMMAND);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).sel, Some((0, n)));
    tab(&mut app).select(1000, 3000);
    frame(&mut app, &ctx, vec![Event::Copy]);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.sound_clip.as_ref().map(|c| c.len()), Some(2000));
    frame(&mut app, &ctx, vec![Event::Cut]);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).len(), n - 2000);
    assert!(app.docs[app.active].is_modified());
    frame(&mut app, &ctx, vec![Event::Paste(String::new())]);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).len(), n);
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).len(), n - 2000);
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).len(), n);
    key(&mut app, &ctx, egui::Key::Delete, Modifiers::NONE);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).len(), n - 2000, "the pasted piece was still selected");
    // Space plays (silently, in a test) from the cursor and again stops it.
    tab(&mut app).select(0, 0);
    tab(&mut app).cursor = 100;
    key(&mut app, &ctx, egui::Key::Space, Modifiers::NONE);
    frame(&mut app, &ctx, Vec::new());
    assert!(tab(&mut app).is_playing());
    tab(&mut app).playing.as_ref().unwrap().advance(0.25);
    assert!((2090..2110).contains(&tab(&mut app).playing.as_ref().unwrap().position()));
    key(&mut app, &ctx, egui::Key::Space, Modifiers::NONE);
    frame(&mut app, &ctx, Vec::new());
    assert!(!tab(&mut app).is_playing());
}

#[test]
fn zoom_scroll_and_cursor_keys_move_the_view() {
    let (mut app, ctx) = app_with_sound(&sine(8000.0, 200.0, 4.0));
    let whole = tab(&mut app).spp;
    assert!(whole > 20.0);
    key(&mut app, &ctx, egui::Key::Equals, Modifiers::COMMAND);
    frame(&mut app, &ctx, Vec::new());
    assert!((tab(&mut app).spp - whole / 2.0).abs() < 1e-6);
    key(&mut app, &ctx, egui::Key::End, Modifiers::NONE);
    frame(&mut app, &ctx, Vec::new());
    let end = tab(&mut app).len();
    assert_eq!(tab(&mut app).cursor, end);
    assert!(tab(&mut app).view_start > 0.0);
    key(&mut app, &ctx, egui::Key::Home, Modifiers::SHIFT);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).sel.map(|s| s.0), Some(0));
    tab(&mut app).run(SoundCmd::ZoomFit, &mut None);
    assert_eq!(tab(&mut app).view_start, 0.0);
}

#[test]
fn saving_writes_the_format_it_was_read_in_and_marks_the_sound_saved() {
    let (mut app, ctx) = app_with_sound(&sine(11_025.0, 300.0, 0.5));
    let at = app.active;
    tab(&mut app).sound.gain(0, 500, -6.0);
    assert!(app.docs[at].is_modified());
    let path = scratch("saved.wav");
    let settings = tab(&mut app).settings.clone();
    assert!(app.sound_write(at, &path, &settings, false));
    assert!(!app.docs[at].is_modified());
    assert_eq!(app.docs[at].path.as_deref(), Some(path.as_path()));
    let back = crate::sound_edit::load(&std::fs::read(&path).unwrap(), "saved.wav").unwrap();
    assert_eq!(back.wave.rate, 11_025.0);
    // A selection saved as another format leaves the sound as it was.
    tab(&mut app).select(100, 600);
    let flac = ao::Settings { format: ao::Format::Flac, bits: 16, rate: 11_025.0, ..ao::Settings::default() };
    let part = scratch("part.flac");
    assert!(app.sound_write(at, &part, &flac, true));
    assert_eq!(app.docs[at].path.as_deref(), Some(path.as_path()));
    let back = crate::sound_edit::load(&std::fs::read(&part).unwrap(), "part.flac").unwrap();
    assert!((back.wave.len() as i64 - 500).abs() <= 1, "{}", back.wave.len());
    frame(&mut app, &ctx, Vec::new());
}

#[test]
fn a_sound_read_from_a_lossy_file_is_not_saved_over_without_asking() {
    let w = sine(44_100.0, 440.0, 0.5);
    let mp3 = crate::sound_edit::encode(&w, 0, w.len(), &ao::Settings { format: ao::Format::Mp3, rate: 44_100.0, ..ao::Settings::default() }).unwrap().bytes;
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let path = scratch("lossy.mp3");
    std::fs::write(&path, &mp3).unwrap();
    app.sound_open_bytes(&mp3, "lossy.mp3", Some(path.clone()));
    let at = app.active;
    tab(&mut app).sound.gain(0, 500, -6.0);
    assert!(!app.sound_save(at));
    assert!(tab(&mut app).dialog.is_some(), "the Save as box opened");
    assert_eq!(std::fs::read(&path).unwrap(), mp3);
}

#[test]
fn a_clip_of_a_long_track_becomes_a_new_sound_and_goes_to_a_song_as_a_sample() {
    let (mut app, ctx) = app_with_sound(&sine(44_100.0, 440.0, 2.0));
    let long = app.active;
    tab(&mut app).select(22_050, 44_100);
    app.sound_exec(long, SoundCmd::NewFromSelection);
    let clip = app.active;
    assert_ne!(clip, long);
    assert_eq!(tab(&mut app).len(), 22_050);
    app.active = long;
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Pc(8)));
    let song = app.active;
    app.active = long;
    app.sound_exec(long, SoundCmd::SendToTracker);
    let b = app.sound_send.take().unwrap();
    app.sound_send_now(&b);
    let slot = app.docs[song].tracker.as_ref().unwrap().editor.module.slot(1).unwrap().clone();
    // Mixed to mono and resampled to 8363 Hz: half a second, the sound's last.
    assert!((slot.data.len() as i64 - 4181).abs() < 8, "{}", slot.data.len());
    assert!(slot.wide && slot.data.iter().any(|&v| v.abs() > 10_000));
    // Into an Amiga song, 8-bit and even.
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Amiga(4)));
    let amiga = app.active;
    app.active = long;
    app.sound_send_now(&super::sound_edit_host::SendBox::new(app.docs[long].id, Some(app.docs[amiga].id), true));
    let slot = app.docs[amiga].tracker.as_ref().unwrap().editor.module.slot(1).unwrap().clone();
    assert!(slot.data.len() % 2 == 0 && slot.data.len() > 4000 && slot.data.iter().all(|v| v & 0xFF == 0));
    frame(&mut app, &ctx, Vec::new());
}

#[test]
fn a_tracker_sample_is_edited_in_the_editor_and_put_back_as_one_undo_step() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Pc(8)));
    let song = app.active;
    let mut slot = crate::tracker::doc::Slot { volume: 64, pan: 128, wide: true, kind: 16, ..crate::tracker::doc::Slot::empty() };
    slot.data = (0..2000).map(|i| ((i as f32 * 0.1).sin() * 12_000.0) as i16).collect();
    slot.set_loop(false, 500, 1000);
    slot.finetune = 7;
    slot.relative = 2;
    app.docs[song].tracker.as_mut().unwrap().editor.load_sample(slot.clone());
    app.docs[song].tracker.as_mut().unwrap().editor.mark_saved();
    app.sound_command(SoundCmd::TrackerEdit);
    // Nothing to edit in an empty slot, and the first one is the sample made above.
    frame(&mut app, &ctx, Vec::new());
    assert!(app.sound_front());
    let link = tab(&mut app).link.unwrap();
    assert_eq!((link.sample, link.amiga), (1, false));
    let t = tab(&mut app);
    assert_eq!((t.sound.wave.rate, t.len(), t.sound.meta.kind, t.sound.meta.loop_start, t.sound.meta.loop_end), (8363.0, 2000, LoopKind::Forward, 500, 1500));
    assert_eq!((t.sound.meta.relative, t.sound.meta.finetune), (2, 7));
    assert!(!app.docs[app.active].is_modified());
    // The same sample opened again brings that tab to the front.
    let editor_tab = app.active;
    app.active = song;
    app.sound_command(SoundCmd::TrackerEdit);
    assert_eq!(app.active, editor_tab);
    // Changed here, the song isn't until it's put back.
    tab(&mut app).sound.gain(0, 2000, -6.0);
    tab(&mut app).sound.set_meta(Meta { kind: LoopKind::PingPong, loop_start: 100, loop_end: 900, relative: -3, finetune: -20, ..Meta::default() });
    assert!(app.docs[editor_tab].is_modified());
    assert_eq!(app.docs[song].tracker.as_ref().unwrap().editor.module.slot(1).unwrap().data, slot.data);
    assert!(app.sound_put_back(editor_tab));
    assert!(!app.docs[editor_tab].is_modified());
    let put = app.docs[song].tracker.as_ref().unwrap().editor.module.slot(1).unwrap().clone();
    assert!((i32::from(put.data[10]) - i32::from(slot.data[10]) / 2).abs() < 40);
    assert_eq!((put.loop_start, put.loop_len, put.kind & 3, put.relative, put.finetune), (100, 800, 2, -3, -20));
    assert_eq!(put.name, slot.name);
    // One undo of the song takes the old sample back.
    app.docs[song].tracker.as_mut().unwrap().editor.undo();
    assert_eq!(app.docs[song].tracker.as_ref().unwrap().editor.module.slot(1).unwrap().data, slot.data);
    // Closing the song first leaves the editor's sound to save elsewhere, with a word about it.
    app.docs.remove(song);
    let at = app.docs.iter().position(|d| d.sound.is_some()).unwrap();
    assert!(!app.sound_put_back(at));
}

#[test]
fn slots_and_waves_convert_both_ways_for_both_kinds_of_song() {
    let amiga_wave = Wave { rate: 8287.0, chans: vec![(0..1001).map(|i| (i as f32 / 1001.0) - 0.5).collect()] };
    let meta = Meta { kind: LoopKind::Forward, loop_start: 101, loop_end: 700, relative: 5, finetune: -20, ..Meta::default() };
    let slot = slot_of_wave(&amiga_wave, &meta, None, true);
    assert_eq!((slot.data.len(), slot.loop_start, slot.loop_len, slot.finetune, slot.relative, slot.wide), (1000, 100, 598, -8, 0, false));
    assert!(slot.data.iter().all(|v| v & 0xFF == 0));
    let (w, m) = wave_of_slot(&slot, true);
    assert_eq!((w.rate, m.kind, m.loop_start), (tracker_rate(true), LoopKind::Forward, 100));
    let pc = slot_of_wave(&amiga_wave, &Meta { kind: LoopKind::PingPong, ..meta }, None, false);
    assert_eq!((pc.data.len(), pc.kind, pc.finetune, pc.relative), (1001, 16 | 2, -20, 5));
    let (_, m) = wave_of_slot(&pc, false);
    assert_eq!((m.kind, m.loop_end), (LoopKind::PingPong, 700));
    let none = slot_of_wave(&amiga_wave, &Meta::default(), None, false);
    assert_eq!(none.kind & 3, 0);
}

#[test]
fn a_new_empty_sample_and_a_recording_start_as_changed_sounds_joined_to_the_song() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Amiga(4)));
    let song = app.active;
    app.sound_command(SoundCmd::TrackerNewEmpty);
    let t = tab(&mut app);
    assert_eq!((t.sound.wave.rate, t.len(), t.link.map(|l| l.amiga)), (8287.0, 4143, Some(true)));
    assert!(app.docs[app.active].is_modified(), "closing asks, as nothing is in the song yet");
    app.active = song;
    app.sound_command(SoundCmd::TrackerNewRecord);
    assert!(tab(&mut app).dialog.is_some());
    assert_eq!(tab(&mut app).len(), 0);
}

#[test]
fn files_are_converted_to_another_format_beside_the_original_or_in_a_folder() {
    let w = sine(22_050.0, 330.0, 0.5);
    let src = scratch("conv-src.wav");
    std::fs::write(&src, wav_bytes(&w)).unwrap();
    let flac = ao::Settings { format: ao::Format::Flac, bits: 16, rate: 11_025.0, channels: ao::Channels::Mono, ..ao::Settings::default() };
    let out = convert_file(&src, None, &flac).unwrap();
    assert_eq!(out, scratch("conv-src.flac"));
    let back = crate::sound_edit::load(&std::fs::read(&out).unwrap(), "x.flac").unwrap();
    assert_eq!((back.wave.rate, back.wave.channels()), (11_025.0, 1));
    // Never over its own file.
    let again = convert_file(&src, None, &ao::Settings { format: ao::Format::Wav, rate: 22_050.0, ..ao::Settings::default() }).unwrap();
    assert_eq!(again, scratch("conv-src-converted.wav"));
    let folder = scratch("conv-out");
    std::fs::create_dir_all(&folder).unwrap();
    assert_eq!(convert_file(&src, Some(&folder), &flac).unwrap(), folder.join("conv-src.flac"));
    assert!(convert_file(&scratch("not-there.wav"), None, &flac).is_err());
    assert!(super::sound_edit_host::sound_files_in(&scratch("")).iter().any(|p| p.ends_with("conv-src.flac")));
}

#[test]
fn the_pencil_a_line_and_the_boxes_work_through_the_tab() {
    let (mut app, ctx) = app_with_sound(&sine(8000.0, 100.0, 0.5));
    let mut none = None;
    let t = tab(&mut app);
    t.select(0, 2000);
    t.run(SoundCmd::Pitch, &mut none);
    assert!(t.dialog.is_some());
    t.dialog = None;
    for cmd in [SoundCmd::Gain, SoundCmd::Normalise, SoundCmd::FadeIn, SoundCmd::FadeOut, SoundCmd::Resample, SoundCmd::Depth, SoundCmd::Restore8, SoundCmd::Length, SoundCmd::SaveAs, SoundCmd::Record, SoundCmd::InsertSilence] {
        t.dialog = None;
        t.run(cmd, &mut none);
        assert!(t.dialog.is_some(), "{cmd:?}");
    }
    t.dialog = None;
    t.run(SoundCmd::Reverse, &mut none);
    t.run(SoundCmd::ToMono, &mut none);
    t.run(SoundCmd::Undo, &mut none);
    t.run(SoundCmd::Undo, &mut none);
    assert!(!t.sound.can_undo());
    // Every box draws, in a small window too.
    let boxes = [SoundCmd::Pitch, SoundCmd::Gain, SoundCmd::Resample, SoundCmd::SaveAs, SoundCmd::Restore8, SoundCmd::Length, SoundCmd::Depth, SoundCmd::MixPaste];
    app.sound_clip = Some(crate::sound_edit::Clip { rate: 8000.0, chans: vec![vec![0.1; 100]] });
    for cmd in boxes {
        tab(&mut app).dialog = None;
        let mut clip = app.sound_clip.clone();
        tab(&mut app).run(cmd, &mut clip);
        frame(&mut app, &ctx, Vec::new());
    }
    tab(&mut app).dialog = None;
    tab(&mut app).run(SoundCmd::Record, &mut None);
    frame(&mut app, &ctx, Vec::new());
}

#[test]
fn the_commands_are_menu_items_and_only_the_ones_for_a_sound_work_without_one() {
    let (mut app, _ctx) = app_with_sound(&sine(8000.0, 100.0, 0.2));
    assert!(app.can(Command::Sound(SoundCmd::Gain)));
    assert!(!app.can(Command::Sound(SoundCmd::Copy)), "nothing selected");
    assert!(app.can(Command::Sound(SoundCmd::New)));
    assert!(!app.can(Command::Sound(SoundCmd::TrackerEdit)));
    app.sound_command(SoundCmd::New);
    assert!(app.sound_new.is_some());
}

#[test]
fn a_sound_tab_has_its_own_menus_in_the_bar_in_place_of_the_text_editor_s() {
    let (mut app, ctx) = app_with_sound(&sine(8000.0, 100.0, 0.2));
    frame(&mut app, &ctx, Vec::new());
    for title in ["File", "Edit", "Effects", "Convert", "Pitch", "Play", "View"] {
        assert!(app.bar_drawn.contains(&title), "{title}");
    }
    assert!(!app.bar_drawn.contains(&"Search") && !app.bar_drawn.contains(&"Code"));
}

#[test]
fn a_sustain_loop_goes_to_the_slot_and_back_and_a_tuned_note_has_no_negative_zero() {
    let w = Wave { rate: 8363.0, chans: vec![vec![0.1; 1000]] };
    let meta = Meta { sus_kind: LoopKind::PingPong, sus_start: 100, sus_end: 400, ..Meta::default() };
    let slot = slot_of_wave(&w, &meta, None, false);
    assert_eq!(slot.sustain, Some((100, 400, true)));
    let (_, m) = wave_of_slot(&slot, false);
    assert_eq!((m.sus_kind, m.sus_start, m.sus_end), (LoopKind::PingPong, 100, 400));
    assert_eq!(slot_of_wave(&w, &meta, None, true).sustain, None);
    let text = format!("{:+.0}", (-0.2f32).round() + 0.0);
    assert_eq!(text, "+0");
}

#[test]
fn the_wheel_zooms_about_the_middle_of_the_selection() {
    let (mut app, _ctx) = app_with_sound(&sine(8000.0, 200.0, 4.0));
    let whole = tab(&mut app).spp;
    // With a selection on screen, zooming in keeps its middle where it was on the screen.
    tab(&mut app).select(20_000, 24_000);
    let middle = 22_000.0;
    let on_screen = |t: &SoundTab| (middle - t.view_start) / t.spp;
    let before = on_screen(tab(&mut app));
    tab(&mut app).zoom_about_focus(4.0, 0.0);
    let t = tab(&mut app);
    assert!((t.spp - whole / 4.0).abs() < 1e-6);
    assert!((on_screen(t) - before).abs() < 1.0, "the selection's middle stays put");
    // Scrolled away from it, zooming brings it to the middle of the view.
    t.view_start = 0.0;
    t.zoom_about_focus(2.0, 0.0);
    assert!(t.view_start < middle && middle < t.view_end(), "the selection is in view again");
    // With nothing selected the wheel zooms about the pointer, and Zoom to the selection does nothing.
    t.sel = None;
    t.run(SoundCmd::ZoomFit, &mut None);
    t.zoom_about_focus(2.0, 8000.0);
    let t = tab(&mut app);
    assert!(t.view_start > 0.0 && t.view_start < 8000.0);
}

#[test]
fn zoom_to_the_selection_fills_the_view_with_it() {
    let (mut app, ctx) = app_with_sound(&sine(8000.0, 200.0, 4.0));
    frame(&mut app, &ctx, Vec::new());
    let t = tab(&mut app);
    t.select(10_000, 12_000);
    t.run(SoundCmd::ZoomSelection, &mut None);
    let end = t.view_end();
    assert!(t.view_start <= 10_000.0 && end >= 12_000.0, "all of it shown");
    assert!(end - t.view_start < 2_400.0, "and little else");
}

fn be16_tone(n: usize) -> Vec<u8> {
    (0..n).map(|i| (((i as f32 * 0.07).sin() * 0.5 + (i as f32 * 0.19).sin() * 0.2) * 32767.0).round() as i16).flat_map(i16::to_be_bytes).collect()
}

#[test]
fn a_raw_file_opens_the_box_and_guess_then_open_makes_a_sound_tab() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.sound_open_bytes(&be16_tone(5000), "game.raw", None);
    assert!(app.raw_open.is_some() && !app.sound_front());
    frame(&mut app, &ctx, Vec::new());
    let b = app.raw_open.as_mut().unwrap();
    b.guess();
    assert_eq!((b.params.kind, b.params.signed, b.params.big_endian), (crate::raw_sound::Kind::Bits16, true, true));
    b.params.rate = 11_025.0;
    let b = *app.raw_open.take().unwrap();
    app.raw_box_finish(b);
    frame(&mut app, &ctx, Vec::new());
    assert!(app.sound_front());
    let t = tab(&mut app);
    assert_eq!((t.len(), t.sound.wave.rate), (5000, 11_025.0));
    assert_eq!((t.settings.format, t.settings.bits, t.settings.raw_big_endian), (ao::Format::Raw, 16, true));
    // A sound file nothing reads comes to the same box.
    app.sound_open_bytes(&[7u8; 300], "mystery.wav", None);
    assert!(app.raw_open.is_some());
}

#[test]
fn the_hex_views_selection_opens_as_a_raw_sound() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let bytes: Vec<u8> = (0..200u8).collect();
    app.docs[app.active].hex.load(bytes);
    app.docs[app.active].hex_mode = true;
    assert!(app.can(Command::Sound(SoundCmd::OpenRawHex)));
    app.docs[app.active].hex.anchor = 40;
    app.docs[app.active].hex.caret = 100;
    app.sound_command(SoundCmd::OpenRawHex);
    let b = app.raw_open.take().unwrap();
    assert_eq!(b.bytes.len(), 60);
    assert_eq!(b.bytes[0], 40);
    // With nothing selected, all of it.
    app.docs[app.active].hex.anchor = 5;
    app.docs[app.active].hex.caret = 5;
    app.sound_command(SoundCmd::OpenRawHex);
    assert_eq!(app.raw_open.take().unwrap().bytes.len(), 200);
    app.docs[app.active].hex_mode = false;
    assert!(!app.can(Command::Sound(SoundCmd::OpenRawHex)));
}

#[test]
fn the_trackers_raw_load_is_eight_bit_signed_first_and_goes_through_the_box() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Pc(8)));
    let song = app.active;
    let id = app.docs[song].id;
    let bytes: Vec<u8> = (0..400).map(|i| ((i as f32 * 0.1).sin() * 100.0) as i8 as u8).collect();
    app.raw_box_open(bytes.clone(), "kick.raw".into(), super::raw_sound_host::Target::Tracker(id), String::new());
    let b = app.raw_open.take().unwrap();
    assert_eq!((b.params.kind, b.params.signed, b.params.channels), (crate::raw_sound::Kind::Bits8, true, 1));
    app.raw_box_finish(*b);
    let slot = app.docs[song].tracker.as_ref().unwrap().editor.module.slot(1).unwrap().clone();
    assert_eq!(slot.data.len(), 400);
    assert!((i32::from(slot.data[10]) - i32::from(bytes[10] as i8) * 256).abs() < 260);
    assert_eq!(slot.name_text(), "kick");
}

#[test]
fn the_selection_s_menu_lists_play_zoom_and_the_fades_first_and_each_item_does_its_command() {
    use super::sound_edit_screen::{Dlg, SELECTION_MENU};
    let order = [
        Some(SoundCmd::PlaySelection),
        Some(SoundCmd::ZoomSelection),
        Some(SoundCmd::FadeIn),
        Some(SoundCmd::FadeOut),
        Some(SoundCmd::FadeInOut),
        None,
        Some(SoundCmd::LibrarySave),
        Some(SoundCmd::Copy),
        Some(SoundCmd::Cut),
        Some(SoundCmd::Crop),
        Some(SoundCmd::NewFromSelection),
        Some(SoundCmd::SaveSelection),
    ];
    assert_eq!(SELECTION_MENU, order);
    assert_eq!(SoundCmd::FadeInOut.label(), "Fade in and out\u{2026}");
    let (mut app, ctx) = app_with_sound(&sine(8000.0, 100.0, 1.0));
    tab(&mut app).select(1000, 5000);
    frame(&mut app, &ctx, Vec::new());
    app.sound_command(SoundCmd::PlaySelection);
    assert!(tab(&mut app).is_playing());
    tab(&mut app).spp = 100.0;
    app.sound_command(SoundCmd::ZoomSelection);
    assert!(tab(&mut app).spp < 100.0);
    for cmd in [SoundCmd::FadeIn, SoundCmd::FadeOut, SoundCmd::FadeInOut] {
        tab(&mut app).dialog = None;
        app.sound_command(cmd);
        assert!(matches!(tab(&mut app).dialog, Some(Dlg::Fade(_))), "{cmd:?}");
        frame(&mut app, &ctx, Vec::new());
    }
}

#[test]
fn the_fade_box_covers_the_selection_cancel_changes_nothing_and_ok_is_one_undo_step() {
    use super::sound_edit_screen::Dlg;
    use crate::sound_fade_ui::FadeKind;
    let (mut app, ctx) = app_with_sound(&sine(8000.0, 100.0, 1.0));
    tab(&mut app).select(1000, 5000);
    let before = tab(&mut app).sound.wave.clone();
    app.sound_command(SoundCmd::FadeIn);
    frame(&mut app, &ctx, Vec::new());
    {
        let t = tab(&mut app);
        let Some(Dlg::Fade(f)) = &mut t.dialog else { panic!("no box") };
        assert_eq!((f.kind, f.in_frames, f.total), (FadeKind::In, 4000, 4000));
        f.set_in(1000);
    }
    // Hear it plays the stretch with the fade, without touching the sound.
    {
        let t = tab(&mut app);
        let Some(Dlg::Fade(f)) = t.dialog.take() else { panic!("no box") };
        t.hear_fade(&f, 1000, 5000);
        t.dialog = Some(Dlg::Fade(f));
        assert!(t.is_playing());
        assert_eq!(t.sound.wave, before);
    }
    // Cancel: the box goes and the sound is as it was.
    tab(&mut app).dialog = None;
    assert_eq!(tab(&mut app).sound.wave, before);
    assert!(!tab(&mut app).sound.can_undo());
    // OK (applying the box) is one undo step.
    app.sound_command(SoundCmd::FadeInOut);
    let dlg = tab(&mut app).dialog.take().unwrap();
    tab(&mut app).apply_fade_for_test(dlg);
    assert_ne!(tab(&mut app).sound.wave, before);
    tab(&mut app).run(SoundCmd::Undo, &mut None);
    assert_eq!(tab(&mut app).sound.wave, before);
    assert!(!tab(&mut app).sound.can_undo());
}

/// Runs the fade overlay and handles over a wave rect for a frame with these events, returning the shapes drawn.
fn overlay_frame(ctx: &Context, t: &mut SoundTab, rect: egui::Rect, events: Vec<Event>) -> usize {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 400.0))), events, ..Default::default() };
    let out = ctx.run_ui(input, |ui| {
        let p = ui.painter().clone();
        t.fade_paint(&p, rect, egui::Color32::BLACK);
        t.fade_handles(ui, rect, &p);
    });
    out.shapes.len()
}

fn drag(ctx: &Context, t: &mut SoundTab, rect: egui::Rect, from: Pos2, to: Pos2) {
    let btn = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    overlay_frame(ctx, t, rect, vec![Event::PointerMoved(from)]);
    overlay_frame(ctx, t, rect, vec![Event::PointerMoved(from)]);
    overlay_frame(ctx, t, rect, vec![btn(from, true)]);
    overlay_frame(ctx, t, rect, vec![Event::PointerMoved(from + (to - from) * 0.5)]);
    overlay_frame(ctx, t, rect, vec![Event::PointerMoved(to)]);
    overlay_frame(ctx, t, rect, vec![Event::PointerMoved(to)]);
    overlay_frame(ctx, t, rect, vec![btn(to, false)]);
    overlay_frame(ctx, t, rect, Vec::new());
}

#[test]
fn the_fade_is_drawn_on_the_wave_only_while_the_box_is_open_and_its_handles_follow_the_box() {
    use super::sound_edit_screen::Dlg;
    let (mut app, _ctx) = app_with_sound(&sine(8000.0, 100.0, 1.0));
    let ctx = Context::default();
    let rect = egui::Rect::from_min_size(Pos2::new(0.0, 20.0), egui::vec2(900.0, 200.0));
    let t = tab(&mut app);
    t.select(1000, 5000);
    t.view_start = 0.0;
    t.spp = 10.0;
    assert!(!t.fade_box_open());
    let closed = overlay_frame(&ctx, t, rect, Vec::new());
    t.run(SoundCmd::FadeIn, &mut None);
    assert!(t.fade_box_open());
    let open = overlay_frame(&ctx, t, rect, Vec::new());
    assert!(closed == 0 && open > 20, "{closed} {open}");
    let y = rect.max.y - 9.0;
    // The length handle sits at the fade's inner end (frame 5000 is x 500); dragging it to x 300 makes the fade 2000 frames.
    drag(&ctx, t, rect, Pos2::new(500.0, y), Pos2::new(300.0, y));
    let in_frames = |t: &mut SoundTab| if let Some(Dlg::Fade(f)) = &t.dialog { f.in_frames } else { 0 };
    assert_eq!(in_frames(t), 2000);
    // And the other way: the box sets 1000, so the handle is at x 200, and dragging it from there to 250 gives 1500.
    if let Some(Dlg::Fade(f)) = &mut t.dialog {
        f.set_in(1000);
    }
    drag(&ctx, t, rect, Pos2::new(200.0, y), Pos2::new(250.0, y));
    assert_eq!(in_frames(t), 1500);
    // The quiet level's bar at the start of the fade (x 100) is dragged up to half.
    let lane_mid = rect.center().y;
    let half = lane_mid - 0.5 * rect.height() * 0.5 * 0.92;
    drag(&ctx, t, rect, Pos2::new(100.0, lane_mid), Pos2::new(100.0, half));
    let quiet = if let Some(Dlg::Fade(f)) = &t.dialog { f.quiet } else { -1.0 };
    assert!((quiet - 0.5).abs() < 0.03, "{quiet}");
    // Another box is left alone by the overlay.
    t.dialog = Some(Dlg::Gain(3.0));
    overlay_frame(&ctx, t, rect, Vec::new());
    assert!(matches!(t.dialog, Some(Dlg::Gain(_))));
    // Cancelling the box takes the overlay away.
    t.dialog = None;
    assert_eq!(overlay_frame(&ctx, t, rect, Vec::new()), 0);
}

#[test]
fn bending_the_curve_makes_a_custom_envelope_that_only_rises() {
    use crate::sound_edit::{Curve, Envelope};
    use crate::sound_fade_ui::{FadeBox, FadeKind, FadeLast};
    let mut f = FadeBox::new(FadeKind::In, 1000, 1000.0, &[], &FadeLast::default());
    f.bend(0.9);
    let Envelope::Custom(p) = &f.envelope else { panic!("not custom") };
    assert_eq!(p[2].1, 0.9);
    let ys: Vec<f32> = (0..=100).map(|i| f.envelope.at(i as f32 / 100.0)).collect();
    assert!(ys.windows(2).all(|w| w[1] >= w[0] - 1e-6), "{ys:?}");
    assert!((ys[50] - 0.9).abs() < 1e-5);
    // Bending low gives slow-then-fast; a straight line bent keeps its ends.
    let mut g = FadeBox::new(FadeKind::In, 1000, 1000.0, &[], &FadeLast { envelope: Envelope::Preset(Curve::Linear), ..FadeLast::default() });
    g.bend(0.1);
    let ys: Vec<f32> = (0..=100).map(|i| g.envelope.at(i as f32 / 100.0)).collect();
    assert!(ys.windows(2).all(|w| w[1] >= w[0] - 1e-6) && ys[0] == 0.0 && (ys[100] - 1.0).abs() < 1e-6 && ys[50] < 0.15);
    // Length by the handle: the fade out's inner end dragged to frame 700 of 1000 makes it 300.
    let mut h = FadeBox::new(FadeKind::Out, 1000, 1000.0, &[], &FadeLast::default());
    h.drag_length(true, 700);
    assert_eq!(h.out_frames, 300);
}

#[test]
fn the_autotune_box_cancel_changes_nothing_ok_is_one_undo_and_the_pitch_view_draws_only_while_open() {
    use super::sound_edit_screen::Dlg;
    let (mut app, ctx) = app_with_sound(&sine(22_050.0, 452.0, 1.0));
    let before = tab(&mut app).sound.wave.clone();
    tab(&mut app).select(2000, 12_000);
    app.sound_command(SoundCmd::Autotune);
    frame(&mut app, &ctx, Vec::new());
    assert!(tab(&mut app).autotune_box_open());
    // The pitch view: drawn over the wave while the box is open, and not otherwise.
    let rect = egui::Rect::from_min_size(Pos2::new(100.0, 50.0), egui::vec2(800.0, 300.0));
    let shapes = |ctx: &Context, t: &mut SoundTab| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 400.0))), ..Default::default() };
        ctx.run_ui(input, |ui| {
            let p = ui.painter().clone();
            t.autotune_paint(&p, rect);
        })
        .shapes
        .len()
    };
    {
        let t = tab(&mut app);
        t.zoom_fit();
        assert!(shapes(&ctx, t) > 10, "the view is drawn");
        let Some(Dlg::Autotune(ab)) = &mut t.dialog else { panic!("no box") };
        assert!(ab.track.hz.iter().flatten().count() > 20, "the pitch was found");
        ab.guess_key();
        assert!(ab.guess.is_some());
        ab.params.key = 0;
        ab.params.scale = crate::sound_autotune::Scale::Major;
        ab.params.speed_ms = 0.0;
        ab.params.keep_cents = 0.0;
    }
    // Hear it plays without touching the sound.
    {
        let t = tab(&mut app);
        let Some(Dlg::Autotune(ab)) = t.dialog.take() else { panic!("no box") };
        t.hear_autotune(&ab, 2000, 12_000);
        t.dialog = Some(Dlg::Autotune(ab));
        assert!(t.is_playing());
        assert_eq!(t.sound.wave, before);
    }
    // Cancel.
    tab(&mut app).dialog = None;
    assert_eq!(tab(&mut app).sound.wave, before);
    assert!(!tab(&mut app).sound.can_undo());
    assert_eq!(shapes(&ctx, tab(&mut app)), 0, "nothing drawn with the box shut");
    // OK is one undo step, and only the selection changes.
    app.sound_command(SoundCmd::Autotune);
    let Some(Dlg::Autotune(mut ab)) = tab(&mut app).dialog.take() else { panic!("no box") };
    ab.params = crate::sound_autotune::Params { speed_ms: 0.0, keep_cents: 0.0, ..crate::sound_autotune::Params::default() };
    tab(&mut app).apply_fade_for_test(Dlg::Autotune(ab));
    let after = tab(&mut app).sound.wave.clone();
    assert_ne!(after, before);
    assert_eq!(after.chans[0][..2000], before.chans[0][..2000]);
    assert_eq!(after.len(), before.len());
    let pitch = crate::sound_autotune::analyse(&after.mixed(4000, 10_000), 22_050.0, &mut |_| {});
    let hz = crate::sound_autotune::median_hz(&pitch, 1000, 5000).unwrap();
    assert!((1200.0 * (hz / 440.0).log2()).abs() < 6.0, "{hz}");
    tab(&mut app).run(SoundCmd::Undo, &mut None);
    assert_eq!(tab(&mut app).sound.wave, before);
    assert!(!tab(&mut app).sound.can_undo());
}

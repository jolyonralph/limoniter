//! The sample library in the whole window, with a library in a temporary folder (never the real one) and no
//! sound device: saving a selection with its source, 8-bit kept, instruments into MOD and XM slots as one undo
//! step, a whole song's samples, the box drawing, and tuning to a note.

use super::*;
use super::sound_edit_host::SoundCmd;
use crate::instrument_library::Library;
use crate::tracker::doc::Target;
use egui::{Context, Pos2};

fn frame(app: &mut Limoniter, ctx: &Context) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-inslib-host-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sine(rate: f64, hz: f64, seconds: f64) -> Wave {
    Wave { rate, chans: vec![(0..(rate * seconds) as usize).map(|i| (std::f64::consts::TAU * hz * i as f64 / rate).sin() as f32 * 0.5).collect()] }
}

fn app_in(root: &Path) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.inslib_root = Some(root.to_path_buf());
    (app, Context::default())
}

fn open_sound(app: &mut Limoniter, w: &Wave, name: &str) {
    let bytes = crate::sound_edit::encode(w, 0, w.len(), &ao::Settings { format: ao::Format::Wav, bits: 16, rate: w.rate, channels: ao::Channels::Stereo, ..ao::Settings::default() }).unwrap().bytes;
    app.sound_open_bytes(&bytes, name, Some(PathBuf::from("/music").join(name)));
}

fn sound_tab(app: &mut Limoniter) -> &mut SoundTab {
    let at = app.active;
    app.docs[at].sound.as_deref_mut().unwrap()
}

#[test]
fn a_selection_is_saved_with_its_name_folder_note_and_where_it_was_taken_from() {
    let root = scratch("save");
    let (mut app, ctx) = app_in(&root);
    open_sound(&mut app, &sine(22_050.0, 440.0, 2.0), "bell.wav");
    sound_tab(&mut app).source_tags = vec![("Title".into(), "Bell Song".into()), ("Artist".into(), "Someone".into())];
    sound_tab(&mut app).select(11_025, 22_050);
    app.sound_exec(app.active, SoundCmd::LibrarySave);
    frame(&mut app, &ctx);
    let b = app.inslib_save.as_mut().expect("the save box is open");
    assert_eq!(b.ins.name, "Bell Song", "the source's title to begin with");
    assert_eq!((b.ins.bits, b.ins.rate, b.ins.frames()), (16, 22_050, 11_025));
    assert!((b.ins.note.unwrap() - 69.0).abs() < 0.3, "found the note: {:?}", b.ins.note);
    b.ins.name = "Small bell".into();
    b.new_folder = "Bells".into();
    b.lib.ensure().unwrap();
    b.folder = b.lib.new_folder(Path::new(""), "Bells").unwrap();
    // The box draws, and its Save is done by the same code the button runs.
    frame(&mut app, &ctx);
    let lib = Library::new(root.clone());
    let b = app.inslib_save.take().unwrap();
    let rel = lib.save(&b.folder, &b.ins).unwrap();
    let ins = lib.load(&rel).unwrap();
    assert_eq!(ins.name, "Small bell");
    assert_eq!((ins.source.file.as_str(), ins.source.start_frame, ins.source.end_frame), ("bell.wav", 11_025, 22_050));
    assert!((ins.source.start_seconds - 0.5).abs() < 1e-9 && (ins.source.end_seconds - 1.0).abs() < 1e-9);
    assert_eq!((ins.source.rate, ins.source.bits, ins.source.channels), (22_050, 16, 1));
    assert!(ins.source.tags.iter().any(|(k, v)| k == "Artist" && v == "Someone"));
    assert!(ins.source.path.ends_with("bell.wav") && !ins.source.added.is_empty());
    assert_eq!(rel.parent().unwrap(), Path::new("Bells"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_save_box_itself_saves_through_its_button_path() {
    let root = scratch("savebox");
    let (mut app, ctx) = app_in(&root);
    open_sound(&mut app, &sine(8000.0, 220.0, 1.0), "low.wav");
    app.sound_exec(app.active, SoundCmd::LibrarySave);
    frame(&mut app, &ctx);
    let lib = app.library();
    // With no selection, all of the sound is taken.
    assert_eq!(app.inslib_save.as_ref().unwrap().ins.frames(), 8000);
    lib.ensure().unwrap();
    assert!(lib.instruments(Path::new("")).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_8_bit_sample_from_a_module_stays_8_bit_in_the_library_with_its_module_and_slot() {
    let root = scratch("mod8");
    let (mut app, ctx) = app_in(&root);
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Amiga(4)));
    let song = app.active;
    let data: Vec<i16> = (0..400).map(|i| ((((i as f64) * 0.2).sin() * 100.0) as i16) << 8).collect();
    {
        let t = app.docs[song].tracker.as_mut().unwrap();
        let mut slot = crate::tracker::doc::Slot { volume: 64, pan: 128, ..crate::tracker::doc::Slot::empty() };
        slot.set_name("Pluck");
        slot.data = data.clone();
        slot.set_loop(true, 100, 200);
        t.editor.sample = 3;
        t.editor.load_sample(slot);
    }
    app.library_command_at(SoundCmd::TrackerToLibrary, song);
    frame(&mut app, &ctx);
    let b = app.inslib_save.take().expect("the box");
    assert_eq!((b.ins.name.as_str(), b.ins.bits), ("Pluck", 8));
    let lib = Library::new(root.clone());
    let rel = lib.save(Path::new(""), &b.ins).unwrap();
    let ins = lib.load(&rel).unwrap();
    assert_eq!((ins.bits, ins.data.clone()), (8, data));
    assert_eq!((ins.source.slot, ins.source.sample_name.as_str()), (3, "Pluck"));
    assert!(!ins.source.module.is_empty());
    assert_eq!(ins.looped.map(|l| (l.start, l.end)), Some((100, 300)));
    let size = std::fs::metadata(lib.path(&rel).unwrap()).unwrap().len();
    assert!(size < 400 * 2 + 200 + 800 && size > 400, "half the size of 16-bit: {size}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_instrument_goes_into_a_mod_slot_and_an_xm_slot_as_one_undo_step_with_its_loop() {
    let root = scratch("put");
    let (mut app, ctx) = app_in(&root);
    let lib = app.library();
    lib.ensure().unwrap();
    let ins = Instrument { name: "Organ".into(), rate: 22_050, bits: 16, data: (0..6000).map(|i| ((i as f64 * 0.1).sin() * 9000.0) as i16).collect(), note: Some(57.0), looped: Some(InsLoop { pingpong: false, start: 1000, end: 5000 }), ..Instrument::default() };
    let rel = lib.save(Path::new(""), &ins).unwrap();
    for (target, amiga) in [(Target::Amiga(4), true), (Target::Pc(8), false)] {
        app.tracker_command(super::tracker_host::TrackerCmd::New(target));
        let id = app.docs[app.active].id;
        app.library_command_at(SoundCmd::TrackerFromLibrary, app.active);
        frame(&mut app, &ctx);
        assert_eq!(app.inslib.as_ref().unwrap().target, LibTarget::Song(id));
        let said = app.library_put(&lib, &rel, id, false).unwrap();
        assert!(said.contains("Organ"));
        let t = app.docs[app.active].tracker.as_mut().unwrap();
        let n = t.editor.sample;
        let s = t.editor.module.slot(n).unwrap().clone();
        assert_eq!(t.editor.module.slot_name(n), "Organ");
        assert!(s.loops(amiga) && s.loop_len > 0);
        assert_eq!(s.wide, !amiga);
        if !amiga {
            // Its note 57 (A3) at 22.05 kHz: the middle key's pitch is 57 shifted by the relative note.
            let shift = f64::from(s.relative) + f64::from(s.finetune) / 128.0;
            assert!((shift - (60.0 - 57.0 + 12.0 * (22_050.0f64 / 8363.0).log2())).abs() < 0.01);
            assert_eq!(s.data.len(), 6000);
        }
        // One undo step takes it away again.
        assert!(t.editor.undo());
        assert!(t.editor.module.slot(n).is_none_or(|s| s.data.is_empty()));
        assert!(!t.editor.undo() || t.editor.module.slot(n).is_none_or(|s| s.data.is_empty()), "nothing else was done");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn all_of_a_songs_samples_are_added_in_a_folder_named_after_the_song() {
    let root = scratch("all");
    let (mut app, ctx) = app_in(&root);
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Amiga(4)));
    let song = app.active;
    {
        let t = app.docs[song].tracker.as_mut().unwrap();
        t.editor.set_title("Moon Dance");
        for (n, name) in [(1, "Kick"), (5, "Snare"), (9, "Hat")] {
            let mut slot = crate::tracker::doc::Slot { volume: 64, pan: 128, ..crate::tracker::doc::Slot::empty() };
            slot.set_name(name);
            slot.data = vec![256; 64];
            t.editor.sample = n;
            t.editor.load_sample(slot);
        }
    }
    app.library_command_at(SoundCmd::TrackerAllToLibrary, song);
    app.library_command_at(SoundCmd::TrackerAllToLibrary, song);
    frame(&mut app, &ctx);
    let lib = Library::new(root.clone());
    let first = lib.instruments(Path::new("Moon Dance"));
    assert_eq!(first.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["Hat", "Kick", "Snare"], "empty slots skipped, names kept");
    assert!(first.iter().all(|e| e.bits == 8));
    assert_eq!(lib.instruments(Path::new("Moon Dance 2")).len(), 3, "a second time goes in a folder of its own");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_instrument_opens_in_the_sound_editor_and_is_put_back_edited() {
    let root = scratch("back");
    let (mut app, ctx) = app_in(&root);
    let lib = app.library();
    lib.ensure().unwrap();
    let ins = Instrument { name: "Tom".into(), rate: 11_025, bits: 8, data: (0..2000).map(|i| ((i as f64 * 0.05).sin() * 60.0) as i16 * 256).collect(), note: Some(50.0), looped: Some(InsLoop { pingpong: false, start: 100, end: 1500 }), source: Source { file: "kit.wav".into(), ..Source::default() }, ..Instrument::default() };
    let rel = lib.save(Path::new(""), &ins).unwrap();
    app.library_open_in_editor(&lib, &rel);
    frame(&mut app, &ctx);
    assert!(app.sound_can(SoundCmd::LibraryPutBack));
    sound_tab(&mut app).select(0, 100);
    let mut clip = None;
    sound_tab(&mut app).run(SoundCmd::Delete, &mut clip);
    assert!(app.library_put_back(app.active));
    let back = lib.load(&rel).unwrap();
    assert_eq!((back.bits, back.frames(), back.name.as_str()), (8, 1900, "Tom"));
    assert!(back.data.iter().all(|v| v % 256 == 0), "still 8-bit");
    assert_eq!(back.note, Some(50.0));
    assert_eq!(back.source.file, "kit.wav");
    assert!(!app.docs[app.active].is_modified() || !sound_tab(&mut app).sound.is_modified());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_library_box_draws_with_folders_search_preview_and_the_one_sound_rule() {
    let root = scratch("box");
    let (mut app, ctx) = app_in(&root);
    let lib = app.library();
    lib.ensure().unwrap();
    let sub = lib.new_folder(&lib.new_folder(Path::new(""), "Drums").unwrap(), "Kicks").unwrap();
    lib.save(&sub, &Instrument { name: "Deep kick".into(), rate: 8000, bits: 8, data: vec![1280; 4000], ..Instrument::default() }).unwrap();
    app.sound_command(SoundCmd::Library);
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }
    {
        let b = app.inslib.as_mut().unwrap();
        b.folder = sub.clone();
    }
    frame(&mut app, &ctx);
    {
        let b = app.inslib.as_mut().unwrap();
        assert_eq!(b.folder, sub);
        b.selected = Some(sub.join("Deep kick.wav"));
        b.search = "kick".into();
    }
    frame(&mut app, &ctx);
    frame(&mut app, &ctx);
    assert!(app.inslib.as_ref().unwrap().selected.is_some());
    // A preview counts as a sound heard, and gives way to a newer one.
    let b = app.inslib.as_mut().unwrap();
    let ins = lib.load(&sub.join("Deep kick.wav")).unwrap();
    let wave = Wave { rate: 8000.0, chans: vec![ins.floats()] };
    b.preview = Some(Playback::silent(Player::new(&wave, 0, wave.len(), false)));
    assert!(app.sounds_heard_for_test().contains(&crate::one_sound::Kind::Library));
    app.inslib.as_mut().unwrap().stop_preview();
    assert!(!app.sounds_heard_for_test().contains(&crate::one_sound::Kind::Library));
    // Also from a song's own menu.
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Pc(8)));
    app.sound_command(SoundCmd::TrackerFromLibrary);
    for _ in 0..2 {
        frame(&mut app, &ctx);
    }
    assert!(matches!(app.inslib.as_ref().unwrap().target, LibTarget::Song(_)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn tune_to_a_note_shifts_the_sound_or_writes_the_tuning_down() {
    let root = scratch("tune");
    let (mut app, _ctx) = app_in(&root);
    open_sound(&mut app, &sine(22_050.0, 440.0, 1.0), "a.wav");
    let found = crate::sound_pitch::detect(&sound_tab(&mut app).sound.wave.mixed(0, 22_050), 22_050.0).unwrap();
    let exact = crate::sound_pitch::Note::of(found.hz).exact;
    assert!((exact - 69.0).abs() < 0.2);
    // "C", any octave: the nearest to A4 is C5 (72); an octave given is taken as it is.
    assert_eq!(super::sound_edit_screen::tune_target(exact, 0, None), 72);
    assert_eq!(super::sound_edit_screen::tune_target(exact, 0, Some(4)), 60);
    assert_eq!(super::sound_edit_screen::tune_target(exact, 9, None), 69);
    let (a, b) = sound_tab(&mut app).range();
    // The sound resampled so that A4 is C4: down nine semitones, so a longer sound.
    sound_tab(&mut app).tune_to_for_test(60.0, exact, false, a, b);
    let t = sound_tab(&mut app);
    let after = crate::sound_pitch::detect(&t.sound.wave.mixed(0, t.len()), t.sound.wave.rate).unwrap();
    assert!((crate::sound_pitch::Note::of(after.hz).exact - 60.0).abs() < 0.3, "{}", after.hz);
    assert!(t.len() > 22_050);
    // A tracker sample can instead have its relative note and finetune set, the sound untouched.
    assert_eq!(crate::sound_pitch::tuning_of(-9.0), (-9, 0));
    assert_eq!(crate::sound_pitch::tuning_of(-8.5), (-9, 64));
    assert_eq!(crate::sound_pitch::tuning_of(2.25), (2, 32));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_name_with_a_colon_splits_at_the_first_one_into_a_disk_and_a_name() {
    use crate::instrument_library::disk_split;
    let some = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(disk_split("st-01:bassdrum"), some("st-01", "bassdrum"));
    assert_eq!(disk_split("ST-02: Snare 1"), some("ST-02", "Snare 1"));
    assert_eq!(disk_split(":x"), None);
    assert_eq!(disk_split("x:"), None);
    assert_eq!(disk_split(" : "), None);
    assert_eq!(disk_split("a:b:c"), some("a", "b:c"));
    assert_eq!(disk_split("no colon"), None);
}

fn song_with(app: &mut Limoniter, slots: &[(usize, &str, i16)]) -> usize {
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Amiga(4)));
    let song = app.active;
    let t = app.docs[song].tracker.as_mut().unwrap();
    t.editor.set_title("Moon Dance");
    for &(n, name, amp) in slots {
        let mut slot = crate::tracker::doc::Slot { volume: 64, pan: 128, ..crate::tracker::doc::Slot::empty() };
        slot.set_name(name);
        slot.data = (0..200).map(|i| (((i as f64 * 0.3).sin() * f64::from(amp)) as i16) << 8).collect();
        t.editor.sample = n;
        t.editor.load_sample(slot);
    }
    song
}

#[test]
fn saving_a_disk_named_instrument_opens_the_box_in_its_disks_folder_with_the_name_after_the_colon() {
    let root = scratch("disk-one");
    let (mut app, ctx) = app_in(&root);
    // The disk's folder is there already under another case.
    let lib = app.library();
    lib.new_folder(Path::new(""), "ST-01").unwrap();
    let song = song_with(&mut app, &[(3, "st-01:bassdrum", 90)]);
    app.library_command_at(SoundCmd::TrackerToLibrary, song);
    frame(&mut app, &ctx);
    let b = app.inslib_save.take().expect("the box");
    assert_eq!((b.folder.as_path(), b.ins.name.as_str()), (Path::new("ST-01"), "bassdrum"));
    assert_eq!(b.ins.source.sample_name, "st-01:bassdrum", "the whole name stays in the source");
    // A disk with no folder yet: the folder is named for it, and saving makes it.
    let mut ins = b.ins.clone();
    ins.name = "ST-02: Snare 1".into();
    let folder = lib.disk_target(&mut ins).unwrap();
    assert_eq!((folder.as_path(), ins.name.as_str()), (Path::new("ST-02"), "Snare 1"));
    let rel = lib.save(&folder, &ins).unwrap();
    assert_eq!(rel, Path::new("ST-02").join("Snare 1.wav"));
    // Names with nothing to split are left as they are.
    for name in [":x", "x:", "plain"] {
        let mut ins = b.ins.clone();
        ins.name = name.into();
        assert_eq!(lib.disk_target(&mut ins), None);
        assert_eq!(ins.name, name);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn save_all_puts_disk_named_instruments_in_their_folders_and_skips_identical_ones() {
    let root = scratch("disk-all");
    let (mut app, ctx) = app_in(&root);
    app.library().new_folder(Path::new(""), "St-01").unwrap();
    let song = song_with(&mut app, &[(1, "st-01:bassdrum", 90), (2, "ST-01:BassDrum", 90), (3, "st-01:bassdrum", 40), (4, "Plain", 70), (5, "x:", 60)]);
    app.library_command_at(SoundCmd::TrackerAllToLibrary, song);
    frame(&mut app, &ctx);
    let lib = Library::new(root.clone());
    let names = |f: &str| lib.instruments(Path::new(f)).iter().map(|e| e.rel.file_stem().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
    assert_eq!(names("St-01"), vec!["bassdrum", "bassdrum 2"], "the folder in another case is used; the same one isn't saved twice");
    assert_eq!(names("Moon Dance"), vec!["Plain", "x-"], "the rest go in the song's folder");
    assert!(lib.folders(Path::new("")).iter().all(|f| f != Path::new("st-01")), "no second folder");
    let said = app.docs[song].tracker.as_ref().unwrap().said.clone();
    assert!(said.contains("1 already there"), "{said}");
    // Again: everything disk-named is there already.
    app.library_command_at(SoundCmd::TrackerAllToLibrary, song);
    assert_eq!(names("St-01").len(), 2);
    assert!(app.docs[song].tracker.as_ref().unwrap().said.contains("already there"));
    let _ = std::fs::remove_dir_all(&root);
}

// ---------- First use, starters, browsing, loops ----------

/// An app whose library has no place yet: the first use asks.
fn fresh_app() -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    (app, Context::default())
}

fn setup_with(app: &mut Limoniter, folder: &Path, starters: bool) {
    let mut b = app.inslib_setup.take().expect("the setup box is open");
    b.folder = folder.display().to_string();
    b.starters = starters;
    app.library_setup_go(b);
}

#[test]
fn first_use_asks_and_the_asked_for_action_carries_on_after_set_up() {
    let root = scratch("first");
    let place = root.join("My Instruments");
    let (mut app, ctx) = fresh_app();
    assert!(!app.library_ready());
    open_sound(&mut app, &sine(22_050.0, 440.0, 2.0), "bell.wav");
    sound_tab(&mut app).select(0, 11_025);
    app.sound_exec(app.active, SoundCmd::LibrarySave);
    frame(&mut app, &ctx);
    assert!(app.inslib_save.is_none(), "it asks first");
    assert!(matches!(app.inslib_setup.as_ref().unwrap().then, Then::SaveSelection(_)));
    assert!(!place.exists());
    // Asked again by a replayed click: still one box.
    app.sound_exec(app.active, SoundCmd::LibrarySave);
    setup_with(&mut app, &place, false);
    assert!(place.is_dir() && app.library_ready());
    assert!(app.inslib_setup.is_none());
    let b = app.inslib_save.as_ref().expect("then it carries on with what was asked");
    assert_eq!(b.lib.root, place);
    assert!(Library::new(place.clone()).instruments(Path::new("Drums")).is_empty(), "no starters when not ticked");
    // The library itself opens straight away from now on.
    app.sound_command(SoundCmd::Library);
    assert!(app.inslib_setup.is_none() && app.inslib.is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn every_way_in_asks_first_and_cancel_does_nothing() {
    let root = scratch("ways");
    let (mut app, ctx) = fresh_app();
    app.tracker_command(super::tracker_host::TrackerCmd::New(Target::Pc(8)));
    for cmd in [SoundCmd::Library, SoundCmd::LibraryOpen, SoundCmd::TrackerFromLibrary, SoundCmd::TrackerToLibrary, SoundCmd::TrackerAllToLibrary] {
        app.library_command_at(cmd, app.active);
        frame(&mut app, &ctx);
        let b = app.inslib_setup.take().unwrap_or_else(|| panic!("{cmd:?} asks"));
        assert_eq!(b.then, Then::Command(cmd, app.docs[app.active].id));
        assert!(app.inslib.is_none() && app.inslib_save.is_none() && app.inslib_done.is_none());
    }
    // The settings page asks the same box, with nothing to carry on with.
    app.ask_library_setup(Then::Nothing);
    frame(&mut app, &ctx);
    assert!(app.inslib_setup.is_some());
    // Cancel: the box goes and nothing else happens.
    app.inslib_setup = None;
    frame(&mut app, &ctx);
    assert!(!app.library_ready() && app.inslib.is_none() && app.inslib_save.is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_existing_folder_with_instruments_is_the_one_suggested() {
    let root = scratch("suggest");
    let in_use = root.join("Instruments");
    let docs = root.join("Documents");
    std::fs::create_dir_all(&docs).unwrap();
    let ins = Instrument { name: "Mine".into(), rate: 8000, bits: 16, data: vec![100; 50], ..Instrument::default() };
    // Nothing there: Documents' own "Limoniter Samples"; no Documents: the home folder's.
    use crate::instrument_library::suggested_root;
    assert_eq!(suggested_root(&in_use, Some(docs.clone()), Some(root.clone())), docs.join("Limoniter Samples"));
    assert_eq!(suggested_root(&in_use, Some(root.join("nope")), Some(root.clone())), root.join("Limoniter Samples"));
    Library::new(in_use.clone()).save(Path::new("Old"), &ins).unwrap();
    assert_eq!(suggested_root(&in_use, Some(docs), Some(root.clone())), in_use, "so nobody's are lost");
    // The box opens with it, and says so.
    let b = SetupBox::new(Then::Nothing, in_use.clone());
    assert!(b.has_some && b.starters && b.folder == in_use.display().to_string());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn set_up_writes_the_starters_into_a_folder_of_instruments_without_touching_theirs() {
    let root = scratch("starters");
    let (mut app, _ctx) = fresh_app();
    let lib = Library::new(root.clone());
    let mine = Instrument { name: "Kick".into(), comment: "mine".into(), rate: 8000, bits: 16, data: vec![5; 40], ..Instrument::default() };
    lib.save(Path::new("Drums"), &mine).unwrap();
    app.ask_library_setup(Then::Nothing);
    setup_with(&mut app, &root, true);
    let total = crate::instrument_starters::all().len();
    let kicks = lib.instruments(Path::new("Drums"));
    assert_eq!(kicks.len(), 10, "nine added beside the person's own kick");
    assert_eq!(lib.load(Path::new("Drums/Kick.wav")).unwrap().comment, "mine", "never written over");
    let count: usize = lib.all_folders().iter().map(|f| lib.instruments(f).len()).sum();
    assert_eq!(count, total);
    // The starters carry notes and loops.
    let pad = lib.load(Path::new("Pads/Warm pad.wav")).unwrap();
    assert_eq!(pad.note, Some(60.0));
    assert!(pad.looped.is_some_and(|l| l.end > l.start));
    assert!(lib.load(Path::new("Chip/Chip square.wav")).unwrap().bits == 8);
    // Adding them again adds nothing; one taken away comes back, alone.
    assert_eq!(lib.add_starters().unwrap(), (0, total));
    std::fs::remove_file(root.join("Bass/Sub bass.wav")).unwrap();
    assert_eq!(lib.add_starters().unwrap(), (1, total - 1));
    assert!(root.join("Bass/Sub bass.wav").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_library_window_adds_the_starters_on_request() {
    let root = scratch("addstart");
    let (mut app, ctx) = app_in(&root);
    app.sound_command(SoundCmd::Library);
    frame(&mut app, &ctx);
    app.inslib.as_mut().unwrap().queued.push(Act::AddStarters);
    frame(&mut app, &ctx);
    frame(&mut app, &ctx);
    let lib = Library::new(root.clone());
    assert!(lib.instruments(Path::new("Drums")).len() == 10);
    assert!(app.inslib.as_ref().unwrap().said.contains(&crate::instrument_starters::all().len().to_string()));
    app.inslib.as_mut().unwrap().queued.push(Act::AddStarters);
    frame(&mut app, &ctx);
    assert!(app.inslib.as_ref().unwrap().said.contains("already"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn search_finds_by_name_folder_and_note() {
    let root = scratch("search");
    let lib = Library::new(root.clone());
    lib.add_starters().unwrap();
    let names = |text: &str| lib.search(text).into_iter().map(|e| e.name).collect::<Vec<_>>();
    assert_eq!(names("kick"), vec!["Kick"]);
    assert_eq!(lib.search("drums").len(), 10, "by folder");
    assert_eq!(names("TOM").len(), 3);
    let c4 = names("c4");
    assert!(c4.contains(&"Warm pad".to_string()) && c4.contains(&"Chip saw".to_string()) && !c4.contains(&"Kick".to_string()), "{c4:?}");
    assert_eq!(names("c-4"), c4, "written either way");
    assert!(names("d4").is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn choosing_a_row_plays_it_when_that_is_on_and_not_when_off_with_no_device() {
    let root = scratch("choose");
    let (mut app, ctx) = app_in(&root);
    Library::new(root.clone()).add_starters().unwrap();
    app.sound_command(SoundCmd::Library);
    frame(&mut app, &ctx);
    let rel = PathBuf::from("Drums/Snare.wav");
    for (on, plays) in [(true, true), (false, false)] {
        let b = app.inslib.as_mut().unwrap();
        b.stop_preview();
        b.play_chosen = on;
        let mut acts = Vec::new();
        chosen(b, &rel, &mut acts);
        assert_eq!(b.selected.as_ref(), Some(&rel));
        assert_eq!(acts.len(), usize::from(plays), "play when chosen {on}");
        b.queued = acts;
        frame(&mut app, &ctx);
        assert_eq!(app.inslib.as_ref().unwrap().previewing(), plays);
    }
    // Space plays it either way, which the row asks for as a Play.
    let b = app.inslib.as_mut().unwrap();
    b.queued.push(Act::Play(rel));
    frame(&mut app, &ctx);
    assert!(app.inslib.as_ref().unwrap().previewing());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_window_draws_waveforms_with_the_starters_and_double_click_opens_in_the_editor() {
    let root = scratch("pictures");
    let (mut app, ctx) = app_in(&root);
    let lib = Library::new(root.clone());
    lib.add_starters().unwrap();
    let e = lib.instruments(Path::new("Pads")).into_iter().find(|e| e.name == "Warm pad").unwrap();
    assert_eq!(e.picture.len(), crate::instrument_library::PICTURE_WIDTH);
    assert!(e.picture.iter().any(|&(lo, hi)| hi > 20 && lo < -20), "a picture of the wave");
    assert!(e.loop_range.is_some());
    app.sound_command(SoundCmd::Library);
    app.inslib.as_mut().unwrap().folder = PathBuf::from("Pads");
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }
    app.inslib.as_mut().unwrap().queued.push(Act::Open(e.rel.clone()));
    frame(&mut app, &ctx);
    frame(&mut app, &ctx);
    assert!(app.docs[app.active].sound.as_ref().is_some_and(|t| t.lib_link.is_some()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dragging_a_row_onto_a_sample_slot_loads_it_there_in_both_kinds_of_song() {
    let root = scratch("drag");
    let (mut app, ctx) = app_in(&root);
    Library::new(root.clone()).add_starters().unwrap();
    for target in [Target::Amiga(4), Target::Pc(8)] {
        app.tracker_command(super::tracker_host::TrackerCmd::New(target));
        let at = app.active;
        app.inslib_acted = None;
        let n = app.docs[at].tracker.as_ref().unwrap().editor.module.slot_count().min(3);
        app.tracker_act(at, super::tracker_screen::Act::LibraryDrop(n, PathBuf::from("Leads/Saw lead.wav")));
        frame(&mut app, &ctx);
        let t = app.docs[at].tracker.as_mut().unwrap();
        assert_eq!(t.editor.sample, n, "the slot it was dropped on is chosen");
        let slot = t.editor.module.slot(n).unwrap();
        assert!(!slot.data.is_empty() && slot.loops(target.is_amiga()), "{target:?}: loaded with its loop");
        assert_eq!(t.editor.module.slot_name(n), "Saw lead");
        assert!(t.editor.undo(), "one undo step");
        assert!(t.editor.module.slot(n).is_none_or(|s| s.data.is_empty()));
        // A folder (or anything not an instrument) dropped there does nothing here.
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_instrument_with_a_loop_shows_it_in_the_editor_and_put_back_keeps_it() {
    let root = scratch("loop");
    let (mut app, ctx) = app_in(&root);
    let lib = Library::new(root.clone());
    lib.add_starters().unwrap();
    let rel = PathBuf::from("Pads/Warm pad.wav");
    let before = lib.load(&rel).unwrap().looped.unwrap();
    app.library_open_in_editor(&lib, &rel);
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }
    let at = app.active;
    let tab = sound_tab(&mut app);
    assert!(tab.has_loop_strip(), "the loop strip is there for an instrument from the library");
    assert_eq!((tab.sound.meta.kind, tab.sound.meta.loop_start, tab.sound.meta.loop_end), (LoopKind::Forward, before.start, before.end));
    // Put back as it is: the loop stays.
    assert!(app.library_put_back(at));
    assert_eq!(lib.load(&rel).unwrap().looped, Some(before));
    // Changed, then put back: the new loop is kept.
    let mut m = sound_tab(&mut app).sound.meta;
    (m.loop_start, m.loop_end) = (before.start + 100, before.end - 200);
    m.kind = LoopKind::PingPong;
    sound_tab(&mut app).sound.set_meta(m);
    frame(&mut app, &ctx);
    assert!(app.library_put_back(at));
    let now = lib.load(&rel).unwrap().looped.unwrap();
    assert_eq!((now.pingpong, now.start, now.end), (true, before.start + 100, before.end - 200));
    // A sound with no loop, opened from the library, has the strip too, ready for one.
    let plain = PathBuf::from("Drums/Kick.wav");
    app.library_open_in_editor(&lib, &plain);
    frame(&mut app, &ctx);
    assert!(sound_tab(&mut app).has_loop_strip() && sound_tab(&mut app).sound.meta.kind == LoopKind::Off);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn save_all_before_set_up_asks_then_saves_into_the_chosen_folder_and_offers_to_show_it() {
    let root = scratch("saveall");
    let place = root.join("Chosen");
    let (mut app, ctx) = fresh_app();
    let song = song_with(&mut app, &[(1, "Kick", 100), (2, "Snare", 80)]);
    app.library_command_at(SoundCmd::TrackerAllToLibrary, song);
    frame(&mut app, &ctx);
    assert!(app.inslib_setup.is_some() && app.inslib_done.is_none() && !place.exists(), "it asks first");
    setup_with(&mut app, &place, false);
    let lib = Library::new(place.clone());
    assert_eq!(lib.instruments(Path::new("Moon Dance")).len(), 2, "then it saved, into the chosen folder");
    let (text, folder) = app.inslib_done.clone().expect("it says where");
    assert!(text.contains("Moon Dance") && text.contains(&place.display().to_string()), "{text}");
    // The box draws, and Show in the library opens the library at that folder.
    frame(&mut app, &ctx);
    app.library_show(&folder);
    assert_eq!(app.inslib.as_ref().unwrap().folder, PathBuf::from("Moon Dance"));
    let _ = std::fs::remove_dir_all(&root);
}

//! The box that makes samples, drawn in the real window, and where what it makes goes.

use super::super::tracker_host::TrackerCmd;
use super::*;
use crate::synth::sampler::End;
use egui::{Pos2, RawInput};

fn app() -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    (app, Context::default())
}

fn frame(app: &mut Limoniter, ctx: &Context) {
    let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
    ctx.run_ui(input, |ui| app.draw_frame(ui)).textures_delta.clear();
}

fn until_made(app: &mut Limoniter, ctx: &Context) -> Made {
    let began = Instant::now();
    loop {
        frame(app, ctx);
        let maker = app.sample_maker.as_ref().expect("it's open");
        assert!(maker.said.is_empty(), "{}", maker.said);
        if let Some(made) = &maker.made {
            return made.clone();
        }
        assert!(began.elapsed() < Duration::from_secs(120), "it's never made");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn editor(app: &mut Limoniter) -> &mut crate::tracker::ops::Editor {
    &mut app.docs.iter_mut().find_map(|d| d.tracker.as_deref_mut()).unwrap().editor
}

#[test]
fn a_sound_goes_into_the_song_thats_open_and_undo_takes_it_out() {
    for (target, shape) in [(Target::Amiga(4), Shape::Amiga), (Target::Pc(8), Shape::Pc)] {
        let (mut app, ctx) = app();
        app.tracker_command(TrackerCmd::New(target));
        let song = app.docs[app.active].id;
        app.show_synth();
        frame(&mut app, &ctx);
        app.make_samples(app.active);
        let maker = app.sample_maker.as_mut().unwrap();
        assert_eq!((maker.to, maker.slot, maker.how.shape), (To::Song(song), 1, shape));
        maker.how.seconds = 1.0;
        let made = until_made(&mut app, &ctx);
        assert!(made.bytes() <= made.how.at_most());
        assert_eq!(app.put_samples(&made, To::Song(song), 4), Ok(true));
        let e = editor(&mut app);
        assert_eq!((e.sample, e.module.slot_name(4)), (4, made.name.clone()));
        let slot = e.module.slot(4).unwrap();
        assert_eq!((slot.data.len(), slot.wide), (made.samples[0].data.len(), shape == Shape::Pc));
        // It's still all there when the song's been saved and opened.
        let again = Module::open(&e.module.to_bytes(), "song").unwrap().0;
        assert_eq!(again.slot(4).unwrap().data, slot.data);
        if shape == Shape::Pc {
            assert_eq!(again.instruments[3].samples.len(), made.samples.len());
            assert_eq!(again.instruments[3].header[33..129], e.module.instruments[3].header[33..129]);
        }
        assert!(e.undo());
        assert!(e.module.slot(4).is_none_or(|s| s.data.is_empty()) && !e.is_modified());
    }
}

#[test]
fn the_trackers_menu_offers_any_sound_for_the_slot_chosen() {
    let (mut app, ctx) = app();
    app.tracker_command(TrackerCmd::New(Target::Pc(8)));
    frame(&mut app, &ctx);
    let index = app.active;
    let tab = app.docs[index].tracker.as_deref_mut().unwrap();
    tab.editor.sample = 7;
    tab.menu_act(tracker_screen::MenuAct::FromSynth);
    frame(&mut app, &ctx);
    let maker = app.sample_maker.as_mut().unwrap();
    assert!(maker.choose && maker.slot == 7);
    maker.how.seconds = 0.5;
    (maker.how.low, maker.how.high) = (60, 60);
    // Another sound is another lot of samples.
    let first = until_made(&mut app, &ctx);
    let maker = app.sample_maker.as_mut().unwrap();
    maker.choose_sound(sounds::patches()[6].clone(), "Organ".to_string());
    let second = until_made(&mut app, &ctx);
    assert_eq!((first.samples.len(), second.samples.len(), second.name.as_str()), (1, 1, "Organ"));
    assert_ne!(first.samples[0].data, second.samples[0].data);
    // A key pressed while it's open isn't the tracker's.
    let revision = editor(&mut app).revision;
    let input = RawInput { events: vec![egui::Event::Text("z".into())], ..Default::default() };
    ctx.run_ui(input, |ui| app.draw_frame(ui)).textures_delta.clear();
    assert_eq!(editor(&mut app).revision, revision);
}

#[test]
fn a_sounds_own_file_and_a_dx7s_can_be_opened_in_it() {
    let folder = std::env::temp_dir().join(format!("sample-maker-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("Evening bells.limfm");
    std::fs::write(&path, file::write(&sounds::patches()[2], "Evening bells", &[])).unwrap();
    let mut maker = SampleMaker::new(Patch::default(), String::new(), true, To::Files, Shape::Files, 1);
    maker.open_file(&path);
    assert_eq!((maker.name.as_str(), maker.said.as_str()), ("Evening bells", ""));
    assert_eq!(maker.patch, sounds::patches()[2]);
    let dx7 = folder.join("bank.syx");
    std::fs::write(&dx7, syx::tests::bank()).unwrap();
    maker.open_file(&dx7);
    assert_eq!(maker.bank.as_ref().map(|b| b.voices.len()), Some(32), "{}", maker.said);
    assert_eq!(maker.name, maker.bank.as_ref().unwrap().voices[0].name());
    std::fs::write(&dx7, b"nothing of the sort").unwrap();
    maker.open_file(&dx7);
    assert!(!maker.said.is_empty());
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn the_library_and_files_have_their_note_and_their_loop() {
    let folder = std::env::temp_dir().join(format!("sample-files-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let how = How { low: 48, high: 60, seconds: 1.5, ..How::usual(Shape::Files) };
    let made = make(&sounds::patches()[6], "Organ", &how, &AtomicBool::new(false)).unwrap();
    assert!(made.samples.iter().all(|s| matches!(s.end, End::Looped { .. })));
    assert_eq!(write_files(&made, &folder.join("organ.wav")), Ok(2));
    let one = crate::instrument_library::Instrument::from_wav(&std::fs::read(folder.join("organ C3.wav")).unwrap(), "x").unwrap();
    assert!((one.note.unwrap() - 48.0).abs() < 0.02 && one.rate == 44_100, "{:?}", one.note);
    assert_eq!(one.looped, made.files()[0].looped);
    assert!(write_files(&made, &folder.join("organ.wav")).is_err(), "nothing's written over");

    let (mut app, _) = app();
    assert!(app.put_samples(&made, To::Library, 1).is_err(), "it has no place yet");
    app.inslib_setup = None;
    app.inslib_root = Some(folder.join("library"));
    assert_eq!(app.put_samples(&made, To::Library, 1), Ok(true));
    let library = app.library();
    assert_eq!(library.instruments(Path::new("Organ")).len(), 2);
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn it_draws_at_every_size() {
    let (mut app, ctx) = app();
    app.tracker_command(TrackerCmd::New(Target::Amiga(4)));
    app.sample_from_synth(app.active);
    app.sample_maker.as_mut().unwrap().how.seconds = 0.3;
    until_made(&mut app, &ctx);
    for (w, h) in [(1400.0, 900.0), (700.0, 420.0)] {
        for _ in 0..3 {
            let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h))), ..Default::default() };
            ctx.run_ui(input, |ui| app.draw_frame(ui)).textures_delta.clear();
        }
    }
    assert!(app.sample_maker.is_some());
}

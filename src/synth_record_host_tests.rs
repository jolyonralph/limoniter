//! What's recorded in the synthesizer's tab, through its box, into each of the places it can go.

use super::super::tests::{app_with, command, draw};
use super::super::tracker_host::TrackerCmd;
use super::*;
use crate::tracker::doc::Target;

/// The synthesizer in front with the box open over it, of a riff or a held note.
fn app(what: &str) -> (Limoniter, egui::Context, PathBuf) {
    let (mut app, ctx) = app_with("");
    // Each call has a folder of its own: tests run side by side, and one clearing its folder mustn't take another's.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("limoniter-take-{what}-{}-{call}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    app.show_synth();
    draw(&mut app, &ctx, vec![]);
    app.synth_tab().unwrap().record_for_picture(what);
    draw(&mut app, &ctx, vec![]);
    draw(&mut app, &ctx, vec![]);
    assert!(app.take_box.is_some());
    (app, ctx, dir)
}

/// Clicks on some words, wherever they are.
fn click(app: &mut Limoniter, ctx: &egui::Context, words: &str) {
    draw(app, ctx, vec![]);
    let at = place(app, ctx, words).unwrap_or_else(|| panic!("{words} isn't there"));
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![button(true)]);
    draw(app, ctx, vec![button(false)]);
}

fn place(app: &mut Limoniter, ctx: &egui::Context, words: &str) -> Option<egui::Pos2> {
    fn within(shape: &egui::Shape, words: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.0),
            egui::Shape::Vec(all) => all.iter().find_map(|s| within(s, words)),
            _ => None,
        }
    }
    let out = draw(app, ctx, vec![]);
    // The last drawn is what's over the rest.
    out.shapes.iter().rev().find_map(|s| within(&s.shape, words))
}

#[test]
fn a_riff_is_saved_to_the_library_once_it_has_a_place() {
    let (mut app, ctx, dir) = app("riff");
    let b = app.take_box.as_mut().unwrap();
    assert_eq!((b.start, b.note, b.said.as_str()), (0, Some(60), ""));
    b.name = "A riff".into();
    b.looped = true;
    let n = b.end;
    assert_eq!(b.find_round(), Some(Round { start: 0, end: n, blend: 0, cost: None }), "a riff goes round from end to end");
    click(&mut app, &ctx, "Save to the sample library\u{2026}");
    assert_eq!(app.inslib_setup.as_ref().unwrap().then, Then::SaveTake);
    let mut setup = app.inslib_setup.take().unwrap();
    (setup.folder, setup.starters) = (dir.display().to_string(), false);
    app.library_setup_go(setup);
    draw(&mut app, &ctx, vec![]);
    assert!(app.take_box.is_some() && app.inslib_save.is_some());
    click(&mut app, &ctx, "Save");
    assert!(app.take_box.is_none() && app.inslib_save.is_none());
    let library = app.library();
    let all = library.instruments(Path::new(""));
    assert_eq!(all.len(), 1);
    let saved = library.load(&all[0].rel).unwrap();
    assert_eq!((saved.name.as_str(), saved.note, saved.frames(), saved.rate), ("A riff", Some(60.0), n, 48_000));
    assert_eq!(saved.looped, Some(InsLoop { pingpong: false, start: 0, end: n }));
    let loudest = saved.data.iter().map(|s| s.unsigned_abs()).max().unwrap();
    assert!((32_300..32_500).contains(&loudest), "{loudest}");
    assert!(app.synth_tab().unwrap().said.as_ref().is_some_and(|(said, wrong)| said.contains("A riff") && !wrong));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn it_goes_into_the_song_thats_open_and_the_sound_editor() {
    for target in [Target::Pc(8), Target::Amiga(4)] {
        let (mut app, ctx, _) = app("riff");
        let kept = app.take_box.take().unwrap();
        app.tracker_command(TrackerCmd::New(target));
        command(&mut app, &ctx, Command::Synthesizer);
        app.take_box = Some(kept);
        app.take_box.as_mut().unwrap().name = "Riff".into();
        click(&mut app, &ctx, "Put in the song");
        assert!(app.take_box.is_none());
        let tab = app.docs.iter_mut().find_map(|d| d.tracker.as_deref_mut()).unwrap();
        let slot = tab.editor.module.slot(1).unwrap();
        assert!(slot.data.len() > 4000 && slot.wide != target.is_amiga() && tab.editor.module.slot_name(1) == "Riff");
        tab.editor.undo();
        assert!(tab.editor.module.slot(1).is_none_or(|s| s.data.is_empty()));
    }
    let (mut app, ctx, _) = app("riff");
    let frames = app.take_box.as_ref().unwrap().end;
    click(&mut app, &ctx, "Open in the sound editor");
    let tab = app.sound_tab().unwrap();
    assert_eq!((tab.sound.wave.channels(), tab.sound.wave.len(), tab.sound.is_modified()), (2, frames, true));
    assert!(app.take_box.is_none());
}

#[test]
fn a_held_note_has_a_loop_found_in_it() {
    let (mut app, ctx, _) = app("note");
    // A sound that holds, as it's the steady part that goes round.
    let b = app.take_box.as_mut().unwrap();
    assert_eq!(b.note, Some(57));
    let off = b.held().unwrap().1;
    b.looped = true;
    if let Some(round) = b.find_round() {
        assert!(round.start < round.end && round.end <= off && round.cost.is_some());
        let done = b.finished(true);
        assert_eq!(done.wave.len(), round.end, "it ends where its loop does");
        // It goes on from the end to the start as it does within.
        for chan in &done.wave.chans {
            let step = (chan[round.start] - chan[round.end - 1]).abs();
            let usual = chan[round.start..round.end].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            assert!(step <= usual * 1.5 + 1e-4, "{step} {usual}");
        }
        assert_eq!(b.instrument().looped.unwrap().end, round.end);
    }
    // Heard, and stopped.
    click(&mut app, &ctx, "Hear it");
    assert!(app.take_box.as_ref().unwrap().is_playing());
    click(&mut app, &ctx, "Stop");
    assert!(!app.take_box.as_ref().unwrap().is_playing());
}

#[test]
fn handles_cut_it_and_its_files_say_what_they_should() {
    let (mut app, ctx, _) = app("riff");
    let b = app.take_box.as_mut().unwrap();
    // From the third note, a G, to the fourth.
    b.move_handles(29_000, 43_000);
    assert_eq!((b.note, b.end - b.start), (Some(67), 14_000));
    (b.normalise, b.stereo) = (false, true);
    let wave = b.finished(true).wave;
    assert_eq!((wave.channels(), wave.len()), (2, 14_000));
    assert!(wave.chans.iter().all(|c| c[0] == 0.0 && c[13_999] == 0.0), "cut into, it's faded at both ends");
    assert!(wave.chans[0][1000..13_000] == b.wave.chans[0][30_000..42_000]);
    let file = se::load(&b.wav().unwrap(), "x.wav").unwrap();
    assert_eq!((file.wave.channels(), file.wave.len(), file.settings.bits), (2, 14_000, 24));
    assert!(file.wave.chans[0].iter().zip(&wave.chans[0]).all(|(a, b)| (a - b).abs() < 1e-5));
    (b.stereo, b.looped) = (false, true);
    let file = Instrument::from_wav(&b.wav().unwrap(), "x").unwrap();
    assert_eq!((file.frames(), file.note, file.looped.map(|l| l.end)), (14_000, Some(67.0), Some(14_000)));
    // Dragged on the picture: the nearer handle comes.
    let end = b.end;
    let at = place(&mut app, &ctx, "Name").unwrap();
    let left = egui::pos2(at.x - 10.0, at.y - 100.0);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(left)]);
    draw(&mut app, &ctx, vec![button(left, true)]);
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(left + egui::vec2(5.0, 0.0))]);
    draw(&mut app, &ctx, vec![button(left + egui::vec2(5.0, 0.0), false)]);
    let b = app.take_box.as_ref().unwrap();
    assert!(b.start < 29_000 && b.end == end, "{} {}", b.start, b.end);
}

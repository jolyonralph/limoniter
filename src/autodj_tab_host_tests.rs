use super::super::limamp_host::{Act, Transport};
use super::super::tests::{app_with, draw};
use super::*;
use crate::limamp::ListRef;
use crate::theme_audio::lock;

/// A short WAV of a steady tone, in a folder of its own for these tests, a file for each call.
fn tone(name: &str, hertz: f32) -> String {
    let dir = std::env::temp_dir().join(format!("limoniter-autodj-tab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rate = 8000u32;
    let frames: Vec<f32> = (0..rate * 30)
        .flat_map(|i| {
            let v = (i as f32 * hertz / rate as f32 * std::f32::consts::TAU).sin() * 0.4;
            [v, v]
        })
        .collect();
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("{made}-{name}"));
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path.to_string_lossy().into_owned()
}

/// An app with LimAmp's list holding some tones, and the Auto DJ tab in front.
fn with_tab(names: &[&str]) -> (Limoniter, egui::Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    app.limamp.prefs.dock = crate::limamp::Dock::Floating;
    app.limamp_run(Act::Toggle);
    let list = app.limamp.prefs.list.name().to_string();
    let files: Vec<String> = names.iter().enumerate().map(|(i, n)| tone(n, 200.0 + 60.0 * i as f32)).collect();
    app.limamp.own.get_mut(&list).unwrap().extend(files);
    app.limamp_run(Act::AutoDjTab);
    draw(&mut app, &ctx, Vec::new());
    (app, ctx)
}

/// Draws frames until `done` is true of the app, or a few seconds pass.
fn until(app: &mut Limoniter, ctx: &egui::Context, done: impl Fn(&mut Limoniter) -> bool) -> bool {
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(8) {
        draw(app, ctx, Vec::new());
        // The speakers aren't there: the mixer is rendered to memory, as the sound would be taken from it.
        let mut out = vec![0.0f32; 1024];
        lock(&app.theme_music.engine.mixer).render(&mut out);
        if done(app) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    false
}

#[test]
fn the_tab_opens_once_from_the_menu_and_the_command_and_is_not_a_file() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav"]);
    assert!(app.docs[app.active].autodj.is_some(), "Show the Auto DJ tab brings it to the front");
    let count = |app: &Limoniter| app.docs.iter().filter(|d| d.autodj.is_some()).count();
    assert_eq!(count(&app), 1);
    app.limamp_run(Act::AutoDjTab);
    assert_eq!(count(&app), 1, "asked again, the one open is shown");
    assert!(!app.save(app.active), "there's no file to save it as");
    assert_eq!(app.docs[app.active].icon_name(), crate::file_icons::PAGE, "its tab has the icon of Limoniter's own pages");
    app.new_document();
    assert_ne!(app.docs[app.active].icon_name(), crate::file_icons::PAGE, "a new document, to be saved, keeps a file's");
    // It's in the menus (LimAmp's own, and so the command box finds it).
    assert!(crate::app::menus::every_command().iter().any(|f| matches!(f.command, super::super::Command::LimAmp(Act::AutoDjTab)) && f.path.contains("Auto DJ")), "the command box can find it");
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn the_tab_shows_the_list_limamp_plays_and_follows_a_change_of_track() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    let files = app.limamp_files();
    let model = app.autodj_model();
    assert_eq!(model.rows.iter().map(|r| r.file.clone()).collect::<Vec<_>>(), files, "the list LimAmp plays, in its order");
    assert_eq!(model.current, None, "nothing playing yet");
    app.limamp_run(Act::Play);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(0)), "the first track is on");
    let on = app.autodj_model();
    assert_eq!((on.decks[0].row, on.decks[1].row), (Some(0), Some(1)), "a on deck A, b cued on B");
    // The next track: the tab follows.
    app.limamp_run(Act::Next);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(1)), "and follows the change");
    let on = app.autodj_model();
    assert_eq!(on.decks[1].row, Some(1), "b is on deck B now");
    // The person's own playlist changing is seen too.
    let list = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&list).unwrap().push(tone("d.wav", 500.0));
    assert_eq!(app.autodj_model().rows.len(), 4);
}

#[test]
fn the_dial_sets_the_mode_for_the_playlist_and_tells_the_mixer() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav"]);
    let list = app.limamp.prefs.list.clone();
    assert_eq!(app.limamp.autodj.of(&list).mode, crate::autodj::Mode::Off);
    app.autodj_ask(Ask::Mode(crate::autodj::Mode::Smooth));
    assert_eq!(app.limamp.autodj.of(&list).mode, crate::autodj::Mode::Smooth);
    assert_eq!(lock(&app.theme_music.engine.mixer).autodj().mode, crate::autodj::Mode::Smooth);
    assert_eq!(app.autodj_model().choice.mode, crate::autodj::Mode::Smooth);
    // Another playlist keeps its own.
    app.limamp.own.add("Party", &[]);
    app.limamp.prefs.list = ListRef::Own("Party".into());
    assert_eq!(app.autodj_model().choice.mode, crate::autodj::Mode::Off);
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn a_transition_changed_by_hand_goes_into_the_by_hand_part_and_back_to_automatic_clears_it() {
    use crate::autodj::Kind;
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav"]);
    app.autodj_ask(Ask::Mode(crate::autodj::Mode::Smooth));
    let files = app.limamp_files();
    let shelf = lock(&app.theme_music.engine.mixer).shelf();
    // Not listened to yet: nothing to put it in.
    let hand = Hand { kind: Kind::Overlap, length: 3.0, at: Some(10.0) };
    app.autodj_ask(Ask::Hand(files[0].clone(), Some(hand)));
    assert!(!app.autodj_model().links[0].analysed && app.autodj_model().links[0].hand.is_none());
    let analysed = |file: &str| crate::autodj_store::Analysis { file: file.to_string(), silence: crate::autodj_store::Silence { version: 1, length: 30.0, made: false, start: crate::autodj_store::Sure::new(0.2, 90), end: crate::autodj_store::Sure::new(29.0, 90) }, ..Default::default() };
    shelf.put(&files[0], analysed(&files[0]));
    shelf.put(&files[1], analysed(&files[1]));
    assert!(app.autodj_model().links[0].analysed && app.autodj_model().links[0].hand.is_none());
    app.autodj_ask(Ask::Hand(files[0].clone(), Some(hand)));
    let model = app.autodj_model();
    assert_eq!(model.links[0].hand, Some(hand), "it's in the track's by-hand part");
    assert!(shelf.peek(&files[0]).unwrap().by_hand.iter().any(|l| l.starts_with("transition overlap 3.0")));
    let plan = model.links[0].plan.unwrap();
    assert_eq!((plan.kind, plan.mix_at, plan.confidence), (Kind::Overlap, 10.0, 100), "and the plan is by it: {plan:?}");
    draw(&mut app, &ctx, Vec::new());
    // Set back to automatic.
    app.autodj_ask(Ask::Hand(files[0].clone(), None));
    let model = app.autodj_model();
    assert!(model.links[0].hand.is_none() && shelf.peek(&files[0]).unwrap().by_hand.is_empty(), "cleared");
    assert_ne!(model.links[0].plan.unwrap().confidence, 100, "Auto DJ's own again");
}

#[test]
fn files_dropped_on_the_tab_join_limamps_list_and_elsewhere_they_do_not() {
    let (mut app, ctx) = with_tab(&["a.wav"]);
    let before = app.limamp_files().len();
    let (new1, new2) = (tone("n1.wav", 330.0), tone("n2.wav", 440.0));
    let rect = app.docs[app.active].autodj.as_ref().unwrap().rect;
    assert!(rect.width() > 100.0, "the tab was drawn");
    // Over the tab.
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(rect.center())]);
    assert!(app.drop_on_autodj_tab(&ctx, &[std::path::PathBuf::from(&new1), std::path::PathBuf::from(&new2)]));
    let files = app.limamp_files();
    assert_eq!(files.len(), before + 2, "both join the list");
    assert!(files.contains(&new1) && files.contains(&new2));
    assert_eq!(app.autodj_model().rows.len(), before + 2, "and the mix shows them");
    // Nothing dropped isn't a drop, and off the tab it isn't the tab's.
    assert!(!app.drop_on_autodj_tab(&ctx, &[]));
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(pos2(-50.0, -50.0))]);
    assert!(!app.drop_on_autodj_tab(&ctx, &[std::path::PathBuf::from(tone("n3.wav", 550.0))]));
    assert_eq!(app.limamp_files().len(), before + 2);
}

#[test]
fn the_tab_draws_wide_and_narrow_in_every_decade_and_in_the_middle_of_a_transition() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    app.limamp.demo_tab = Some((None, None));
    for decade in Decade::ALL {
        app.prefs.theme_music.decade = decade;
        for width in [None, Some(420.0), Some(260.0)] {
            app.limamp.demo_tab = Some((width, if width.is_some() { Some(300.0) } else { None }));
            draw(&mut app, &ctx, Vec::new());
            draw(&mut app, &ctx, Vec::new());
        }
    }
    assert_eq!(app.limamp.state, Transport::Stopped);
}

#[test]
fn the_transition_editor_draws_for_automatic_set_by_hand_and_unanalysed_transitions() {
    use crate::autodj::Kind;
    let ctx = egui::Context::default();
    let mut model = crate::autodj_tab::demo(Choice { mode: Mode::Smooth, ..Choice::default() });
    model.links[1].hand = Some(Hand { kind: Kind::Overlap, length: 2.0, at: Some(100.0) });
    model.links[2].hand = Some(Hand { kind: Kind::Gapless, length: 0.0, at: None });
    model.links[3].analysed = false;
    model.links[0].rateable = true;
    model.links[0].rating = Some(3);
    model.links[1].rateable = true;
    for i in 0..model.links.len() {
        let mut asks = Vec::new();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| transition_editor(ui, &model, i, &mut asks));
        assert!(asks.is_empty(), "drawing it asks for nothing: {asks:?}");
    }
    // Out of range is ignored.
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| transition_editor(ui, &model, 99, &mut Vec::new()));
}

/// Puts a cover `size` pixels across into a track's own tags, so each track's picture can be told apart.
fn give_cover(path: &str, size: u32) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    let mut tags = crate::sound_tags::read(&bytes).unwrap();
    let png = crate::cover_art::tests::png_of(size, size);
    tags.pictures.push(crate::sound_tags::Picture { kind: 3, media_type: "image/png".into(), description: String::new(), bytes: png.clone().into() });
    std::fs::write(path, crate::sound_tags::write(&bytes, &tags).unwrap()).unwrap();
    png
}

#[test]
fn each_deck_shows_its_own_tracks_cover_read_from_its_own_file() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    let files = app.limamp_files();
    let pngs: Vec<Vec<u8>> = files.iter().enumerate().map(|(i, f)| give_cover(f, 4 + 4 * i as u32)).collect();
    let tab_of = |app: &Limoniter| app.docs.iter().find_map(|d| d.autodj.as_ref()).map(|t| (t.pictures.clone(), t.covers.iter().filter(|(_, c)| c.is_some()).count(), t.cover_for.clone()));
    let picture = |app: &Limoniter, f: &str| tab_of(app).and_then(|(p, _, _)| p.get(f).cloned().flatten()).map(|p| p.bytes.to_vec());
    app.limamp_run(Act::Play);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(0)), "the first track is on");
    // Both decks' covers: A's own and the cued B's own (the cued deck used to get none).
    assert!(until(&mut app, &ctx, |a| tab_of(a).is_some_and(|(p, _, _)| p.contains_key(&files[0]) && p.contains_key(&files[1]))), "both decks' covers are read");
    assert_eq!(picture(&app, &files[0]).as_deref(), Some(&pngs[0][..]), "deck A shows a's cover");
    assert_eq!(picture(&app, &files[1]).as_deref(), Some(&pngs[1][..]), "deck B shows b's cover, not another's");
    assert!(tab_of(&app).unwrap().1 >= 2, "both made into pictures for the decks");
    // The next track: its own cover, never the one before (the player runs ahead of what's heard).
    app.limamp_run(Act::Next);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(1) && tab_of(a).is_some_and(|(_, _, c)| c.as_deref() == Some(files[1].as_str()))), "the decade looks get b's cover");
    assert!(until(&mut app, &ctx, |a| tab_of(a).is_some_and(|(p, _, _)| p.contains_key(&files[2]))), "and the next cued track's");
    assert_eq!(picture(&app, &files[2]).as_deref(), Some(&pngs[2][..]));
    assert_eq!(picture(&app, &files[1]).as_deref(), Some(&pngs[1][..]), "b's is still b's");
}

// ---------------------------------------------------------------------------------------------------------------
// The vertical list, dragging, and the transport buttons

fn test_look() -> Look {
    Look::of(crate::limamp_skin::PlColours { normal: [0, 255, 0], current: [255, 255, 255], normal_bg: [0, 0, 0], selected_bg: [0, 0, 198] })
}

/// Draws the list alone in a window, a frame at a time, with the events of that frame; the asks it makes come back.
struct Bench {
    ctx: egui::Context,
    tab: AutoDjTab,
    model: Model,
    wide: bool,
}

impl Bench {
    fn new(model: Model, wide: bool) -> Bench {
        let mut bench = Bench { ctx: egui::Context::default(), tab: AutoDjTab::new(), model, wide };
        bench.frame(Vec::new());
        bench
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<Ask> {
        let mut asks = Vec::new();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(if self.wide { 1000.0 } else { 420.0 }, 700.0))), events, ..Default::default() };
        let (tab, model, wide) = (&mut self.tab, &self.model, self.wide);
        let _ = self.ctx.run_ui(input, |ui| {
            tab.rect = ui.available_rect_before_wrap();
            list::show(ui, tab, model, test_look(), wide, 0.0, &mut asks);
        });
        asks
    }

    /// The middle of song `i`'s line.
    fn at(&self, i: usize) -> egui::Pos2 {
        let (top, next) = (self.tab.row_tops[i], self.tab.row_tops.get(i + 1).copied().unwrap_or(0.0));
        let height = if self.wide { 30.0 } else { 46.0 };
        let _ = next;
        pos2(self.tab.rect.center().x, top + height / 2.0)
    }

    fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// Takes song `from` with the pointer and goes to `to`, a few points below the middle of that song's line;
    /// stops with the button still down.
    fn drag(&mut self, from: usize, to: egui::Pos2) -> Vec<Ask> {
        let start = self.at(from);
        let mut asks = self.frame(vec![egui::Event::PointerMoved(start), Bench::press(start, true)]);
        asks.extend(self.frame(vec![egui::Event::PointerMoved(start + egui::vec2(0.0, 12.0))]));
        asks.extend(self.frame(vec![egui::Event::PointerMoved(to)]));
        asks.extend(self.frame(vec![egui::Event::PointerMoved(to)]));
        asks
    }
}

#[test]
fn the_list_has_a_line_for_each_song_and_one_between_each_pair_wide_and_narrow() {
    for wide in [true, false] {
        let bench = Bench::new(autodj_tab::demo(Choice { mode: Mode::Dj, ..Choice::default() }), wide);
        assert_eq!(bench.tab.row_tops.len(), 6, "five songs, and the foot of the last");
        let step: Vec<f32> = bench.tab.row_tops.windows(2).map(|w| w[1] - w[0]).collect();
        let row = if wide { 30.0 } else { 46.0 };
        assert!(step.iter().enumerate().all(|(i, s)| (s - (row + if i < 4 { 22.0 } else { 0.0 })).abs() < 0.5), "{step:?}: a song's line, and a slim one for the transition after it");
        assert!(bench.tab.row_tops.windows(2).all(|w| w[1] > w[0]), "one under the other: a vertical list");
    }
}

#[test]
fn a_song_dragged_to_a_new_place_is_asked_for_there_and_escape_lets_go_of_it() {
    let model = autodj_tab::demo(Choice { mode: Mode::Smooth, ..Choice::default() });
    let files: Vec<String> = model.rows.iter().map(|r| r.file.clone()).collect();
    let mut bench = Bench::new(model, true);
    // The first song, taken to just under the middle of the third: it ends up third.
    let to = bench.at(2) + egui::vec2(0.0, 4.0);
    let asks = bench.drag(0, to);
    assert!(asks.is_empty(), "nothing is done until it is let go: {asks:?}");
    assert_eq!(bench.tab.drag, Some(list::Drag { from: 0 }), "the song is being dragged");
    let asks = bench.frame(vec![Bench::press(to, false)]);
    assert!(asks.contains(&Ask::Reorder(files[0].clone(), 2)), "{asks:?}");
    assert!(bench.tab.drag.is_none());
    // Taken to above the first, the last is first; and to where it was, nothing is asked.
    let asks = {
        let to = bench.at(0) - egui::vec2(0.0, 8.0);
        bench.drag(4, to);
        bench.frame(vec![Bench::press(to, false)])
    };
    assert!(asks.contains(&Ask::Reorder(files[4].clone(), 0)), "{asks:?}");
    let to = bench.at(1) + egui::vec2(0.0, 2.0);
    bench.drag(1, to);
    assert!(bench.frame(vec![Bench::press(to, false)]).iter().all(|a| !matches!(a, Ask::Reorder(..))), "put back where it was: nothing to do");
    // Escape lets go of a drag: letting go of the button then does nothing.
    let to = bench.at(3) + egui::vec2(0.0, 4.0);
    bench.drag(0, to);
    assert!(bench.tab.drag.is_some());
    let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    bench.frame(vec![escape]);
    assert!(bench.tab.drag.is_none(), "Escape cancels it");
    let asks = bench.frame(vec![Bench::press(to, false)]);
    assert!(asks.iter().all(|a| !matches!(a, Ask::Reorder(..) | Ask::Said(_))), "{asks:?}");
}

#[test]
fn a_drag_the_rules_refuse_says_so_and_a_swap_being_suggested_stops_dragging() {
    let mut model = autodj_tab::demo(Choice { mode: Mode::Smooth, ..Choice::default() });
    let files: Vec<String> = model.rows.iter().map(|r| r.file.clone()).collect();
    model.ends = crate::autodj_pairs::Ends { start: Some(files[0].clone()), end: None };
    let mut bench = Bench::new(model, false);
    // Something dragged to the top would shift the start of the mix along.
    let to = bench.at(0) - egui::vec2(0.0, 8.0);
    bench.drag(3, to);
    let asks = bench.frame(vec![Bench::press(to, false)]);
    assert!(asks.iter().any(|a| matches!(a, Ask::Said(words) if words.contains("tied down"))), "{asks:?}");
    assert!(!asks.iter().any(|a| matches!(a, Ask::Reorder(..))));
    // The start itself isn't moved at all.
    let to = bench.at(3) + egui::vec2(0.0, 4.0);
    bench.drag(0, to);
    let asks = bench.frame(vec![Bench::press(to, false)]);
    assert!(asks.iter().any(|a| matches!(a, Ask::Said(words) if words.contains("isn't moved"))), "{asks:?}");
}

#[test]
fn reordering_changes_limamps_playlist_and_the_old_order_comes_back_and_a_rule_in_the_way_refuses_it() {
    let (mut app, _ctx) = with_tab(&["a.wav", "b.wav", "c.wav", "d.wav"]);
    let before = app.limamp_files();
    app.autodj_ask(Ask::Reorder(before[0].clone(), 2));
    let after = app.limamp_files();
    assert_eq!(after, vec![before[1].clone(), before[2].clone(), before[0].clone(), before[3].clone()]);
    assert!(app.limamp.order_undo.is_some(), "it can be undone, as an accepted order is");
    app.autodj_ask(Ask::UndoOrder);
    assert_eq!(app.limamp_files(), before, "the old order is back");
    // A place that isn't one, or the same one, does nothing.
    app.autodj_ask(Ask::Reorder(before[1].clone(), 1));
    app.autodj_ask(Ask::Reorder(before[1].clone(), 40));
    app.autodj_ask(Ask::Reorder("/not/in/the/list.wav".into(), 0));
    assert_eq!(app.limamp_files(), before);
    // The first song kept as the start: nothing is put before it, and the order stays.
    let list = app.limamp.prefs.list.clone();
    app.limamp.autodj.set_ends(&list, crate::autodj_pairs::Ends { start: Some(before[0].clone()), end: None });
    app.autodj_ask(Ask::Reorder(before[2].clone(), 0));
    assert_eq!(app.limamp_files(), before, "refused");
    assert!(app.limamp.note.contains("tied down"), "and said: {}", app.limamp.note);
    app.autodj_ask(Ask::Reorder(before[3].clone(), 1));
    assert_eq!(app.limamp_files()[1], before[3], "but the others move freely");
}

#[test]
fn the_song_playing_can_be_dragged_and_the_mix_carries_on_with_it() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    app.autodj_ask(Ask::Mode(Mode::Smooth));
    let files = app.limamp_files();
    app.limamp_run(Act::Play);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(0) && a.autodj_model().decks[0].position > 1.0), "a is playing");
    let was = app.autodj_model().decks[0].position;
    app.autodj_ask(Ask::Reorder(files[0].clone(), 2));
    assert_eq!(app.limamp_files()[2], files[0], "a is last now");
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(2) && a.autodj_model().decks.iter().any(|d| d.row == Some(2) && d.audible && d.position > 0.0)), "and it is still the one playing, at its new place");
    let model = app.autodj_model();
    assert_eq!(model.rows[2].file, files[0]);
    assert!(model.decks.iter().any(|d| d.row == Some(2) && d.position >= was - 0.8), "from where it was ({was}), not from the start: {:?}", model.decks);
}

#[test]
fn the_transport_buttons_do_what_limamps_own_do() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    app.autodj_ask(Ask::Mode(Mode::Smooth));
    app.autodj_ask(Ask::Transport(Act::Play));
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(0)));
    // Pause pauses, and the mixer is told so (it fades out over a second and a half with Auto DJ on).
    app.autodj_ask(Ask::Transport(Act::Pause));
    assert_eq!(app.limamp.state, Transport::Paused);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().paused && lock(&a.theme_music.engine.mixer).pause_fading()), "it is fading out");
    // Pause again, during the fade: it finishes at once, and it stays paused.
    app.autodj_ask(Ask::Transport(Act::Pause));
    assert_eq!(app.limamp.state, Transport::Paused);
    assert!(!lock(&app.theme_music.engine.mixer).pause_fading());
    // Play carries on; Next goes on.
    app.autodj_ask(Ask::Transport(Act::Play));
    assert_eq!(app.limamp.state, Transport::Playing);
    app.autodj_ask(Ask::Transport(Act::Next));
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(1)));
    app.autodj_ask(Ask::Transport(Act::Previous));
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(0)));
}

#[test]
fn the_tab_draws_with_the_list_and_the_summary_and_the_transport_in_every_state() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    for mode in [Mode::Off, Mode::Radio, Mode::Smooth, Mode::Dj, Mode::Club, Mode::Album, Mode::Crazy] {
        app.autodj_ask(Ask::Mode(mode));
        draw(&mut app, &ctx, Vec::new());
        let model = app.autodj_model();
        assert!(!model.summary.is_empty(), "{mode:?}");
        assert!(model.summary.starts_with(&mode.label()) || mode == Mode::Off, "the summary is for the mode: {}", model.summary);
    }
    app.limamp_run(Act::Play);
    draw(&mut app, &ctx, Vec::new());
    app.limamp_run(Act::Pause);
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn the_stars_give_the_rating_clicked_and_the_same_star_again_takes_it_away() {
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(STARS_W, 16.0));
    let click = |x: f32, rating: Option<u8>| {
        let at = egui::pos2(rect.left() + STARS_W * x, rect.center().y);
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let mut got = None;
        for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![]] {
            let input = egui::RawInput { events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                let colours = LookStars { on: egui::Color32::YELLOW, off: egui::Color32::TRANSPARENT, edge: egui::Color32::GRAY };
                if let Some(r) = star_picker(ui, rect, egui::Id::unique("stars-test"), rating, colours) {
                    got = Some(r);
                }
            });
        }
        got
    };
    assert_eq!(click(0.7, None), Some(Some(4)), "the fourth star");
    assert_eq!(click(0.05, Some(4)), Some(Some(1)), "the first");
    assert_eq!(click(0.99, Some(2)), Some(Some(5)), "the last");
    assert_eq!(click(0.7, Some(4)), Some(None), "the same one again takes it away");
}

#[test]
fn a_beatmatched_join_offers_the_ways_of_changing_the_speed_and_others_do_not() {
    use crate::sound_stretch::Way;
    let ctx = egui::Context::default();
    let mut model = crate::autodj_tab::demo(Choice { mode: Mode::Dj, ..Choice::default() });
    let i = model.links.iter().position(|l| l.plan.is_some_and(|p| p.beat.is_some())).expect("DJ beatmatches some of the made-up mix");
    model.links[i].rateable = true;
    model.links[i].way = Way::Crisp;
    let shown = |model: &Model, click: Option<Pos2>| {
        let mut asks = Vec::new();
        let events = click.map_or(Vec::new(), |pos| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }, egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
        let out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| transition_editor(ui, model, i, &mut asks));
        let label = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == Way::Turntable.label() => Some(t.pos + t.galley.size() / 2.0),
            _ => None,
        });
        (asks, label)
    };
    let (asks, label) = shown(&model, None);
    assert!(asks.is_empty());
    let (asks, _) = shown(&model, label);
    assert_eq!(asks, vec![Ask::Way(model.rows[i].file.clone(), model.rows[i + 1].file.clone(), Way::Turntable)]);
    // A join that isn't beatmatched has no speed to change.
    if let Some(p) = model.links[i].plan.as_mut() {
        p.beat = None;
    }
    assert_eq!(shown(&model, None).1, None);
}

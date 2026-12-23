use super::super::tests::{app_with, draw};
use super::*;
use super::super::limamp_host::Act;
use crate::autodj_order::{Traits, suggest};

/// A short WAV of a steady tone at a level, in a folder of its own.
fn tone(name: &str, level: f32) -> String {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-autodj-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rate = 8000u32;
    let frames: Vec<f32> = (0..rate * 6)
        .flat_map(|i| {
            let v = (i as f32 * 300.0 / rate as f32 * std::f32::consts::TAU).sin() * level;
            [v, v]
        })
        .collect();
    let path = dir.join(name);
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path.to_string_lossy().into_owned()
}

fn app_with_list(files: &[String]) -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    app.limamp.prefs.dock = crate::limamp::Dock::Floating;
    app.limamp_run(Act::Toggle);
    let name = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&name).unwrap().extend(files.iter().cloned());
    draw(&mut app, &ctx, Vec::new());
    (app, ctx)
}

/// Draws until the box has its suggestion.
fn wait_for_suggestion(app: &mut Limoniter, ctx: &Context) -> Suggestion {
    let began = std::time::Instant::now();
    loop {
        draw(app, ctx, Vec::new());
        if let Dialog::AutoDjOrder(b) = &app.dialog
            && b.working.is_none()
            && b.files.is_empty()
            && let Some(s) = &b.suggestion
        {
            return s.clone();
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(30), "no suggestion came");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_suggested_order_changes_nothing_until_accepted_and_can_be_undone() {
    // Loud, quiet, loud, quiet: the suggestion puts the loud ones together.
    let files = vec![tone("a.wav", 0.5), tone("b.wav", 0.02), tone("c.wav", 0.45), tone("d.wav", 0.025)];
    let (mut app, ctx) = app_with_list(&files);
    app.limamp_run(Act::AutoDjSuggest);
    assert!(matches!(app.dialog, Dialog::AutoDjOrder(_)));
    let s = wait_for_suggestion(&mut app, &ctx);
    assert_eq!(s.old, files);
    assert_eq!(s.new, vec![files[0].clone(), files[2].clone(), files[1].clone(), files[3].clone()], "{:?}", s.moves);
    assert!(s.moves.iter().all(|m| !m.why.is_empty()));
    // Drawn and left: the playlist is as it was.
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp_files(), files);
    assert!(app.limamp.order_undo.is_none());
    // Not accepted: closing the box changes nothing either.
    app.close_dialog();
    assert_eq!(app.limamp_files(), files);
    // Accepted.
    let list = app.limamp.prefs.list.clone();
    app.autodj_accept_order(&list, s.clone());
    assert_eq!(app.limamp_files(), s.new);
    // Undone.
    app.limamp_run(Act::AutoDjUndoOrder);
    assert_eq!(app.limamp_files(), files);
    assert!(app.limamp.order_undo.is_none());
}

#[test]
fn an_order_isnt_put_in_or_taken_back_over_changes_made_since() {
    let files = vec![tone("e.wav", 0.5), tone("f.wav", 0.02), tone("g.wav", 0.45)];
    let (mut app, _ctx) = app_with_list(&files);
    let list = app.limamp.prefs.list.clone();
    let s = suggest(&files, &[Traits { energy: Some(-10.0), ..Traits::default() }, Traits { energy: Some(-40.0), ..Traits::default() }, Traits { energy: Some(-11.0), ..Traits::default() }]);
    assert_ne!(s.new, files);
    // The list changed while the suggestion was made: it's left alone.
    app.limamp_files_mut().unwrap().pop();
    app.autodj_accept_order(&list, s.clone());
    assert_eq!(app.limamp_files(), files[..2]);
    assert!(app.limamp.order_undo.is_none());
    // Accepted, then the list changed: the old order isn't put back over the change.
    app.limamp_files_mut().unwrap().push(files[2].clone());
    let s = suggest(&app.limamp_files(), &[Traits { energy: Some(-10.0), ..Traits::default() }, Traits { energy: Some(-40.0), ..Traits::default() }, Traits { energy: Some(-11.0), ..Traits::default() }]);
    app.autodj_accept_order(&list, s.clone());
    assert_eq!(app.limamp_files(), s.new);
    app.limamp_files_mut().unwrap().push("/x/more.wav".into());
    let changed = app.limamp_files();
    app.autodj_undo_order();
    assert_eq!(app.limamp_files(), changed);
}

#[test]
fn the_export_box_opens_for_the_playlist_and_an_empty_one_says_so() {
    let (mut app, ctx) = app_with_list(&[]);
    app.limamp_run(Act::AutoDjExport);
    assert!(matches!(app.dialog, Dialog::None));
    assert!(!app.limamp.note.is_empty());
    let (mut app, ctx2) = app_with_list(&[tone("h.wav", 0.3), tone("i.wav", 0.3)]);
    app.limamp_run(Act::AutoDjExport);
    assert!(matches!(&app.dialog, Dialog::AutoDjExport(b) if b.files.len() == 2 && b.job.is_none()));
    draw(&mut app, &ctx2, Vec::new());
    drop(ctx);
    // Escape closes it.
    app.close_dialog();
    assert!(matches!(app.dialog, Dialog::None));
}


/// Draws until a swap has its scores.
fn wait_for_swap(app: &mut Limoniter, ctx: &Context) {
    let began = std::time::Instant::now();
    while !app.limamp.swap.as_ref().is_some_and(|s| s.scores.is_some() && !s.tints.is_empty()) {
        draw(app, ctx, Vec::new());
        assert!(began.elapsed() < std::time::Duration::from_secs(30), "no scores came");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn the_start_and_end_the_person_chose_are_kept_first_and_last_remembered_and_forgotten_with_the_track() {
    let files = vec![tone("m1.wav", 0.5), tone("m2.wav", 0.02), tone("m3.wav", 0.45), tone("m4.wav", 0.025), tone("m5.wav", 0.3)];
    let (mut app, ctx) = app_with_list(&files);
    app.autodj_want(Want::Start(files[3].clone()));
    app.autodj_want(Want::End(files[0].clone()));
    // Kept with Auto DJ's other choices for the playlist, on lines of their own.
    let text = app.limamp.autodj.to_text();
    assert!(text.lines().any(|l| l.starts_with("ends\t")), "{text}");
    app.limamp_run(Act::AutoDjSuggest);
    let s = wait_for_suggestion(&mut app, &ctx);
    assert_eq!((s.new.first(), s.new.last()), (Some(&files[3]), Some(&files[0])), "{:?}", s.new);
    // Nothing changed in the playlist, until Accept; and Accept and undo work as ever.
    assert_eq!(app.limamp_files(), files);
    let list = app.limamp.prefs.list.clone();
    app.autodj_accept_order(&list, s.clone());
    assert_eq!(app.limamp_files(), s.new);
    app.limamp_run(Act::AutoDjUndoOrder);
    assert_eq!(app.limamp_files(), files);
    app.close_dialog();
    // A track can't both start and end the mix: refused, with the reason, and the choices stay as they were.
    app.autodj_want(Want::Start(files[0].clone()));
    assert!(app.limamp.note.contains("can't both start and end"), "{}", app.limamp.note);
    assert_eq!(app.autodj_ends(), crate::autodj_pairs::Ends { start: Some(files[3].clone()), end: Some(files[0].clone()) });
    // Each can be cleared.
    app.autodj_want(Want::ClearEnd);
    assert_eq!(app.autodj_ends().end, None);
    app.autodj_want(Want::End(files[1].clone()));
    // A track taken out of the playlist is just forgotten.
    app.limamp_files_mut().unwrap().retain(|f| *f != files[1]);
    assert_eq!(app.autodj_ends(), crate::autodj_pairs::Ends { start: Some(files[3].clone()), end: None });
    // The text reads back as it was written.
    let kept = crate::autodj::Choices::from_text(&app.limamp.autodj.to_text());
    assert_eq!(kept.ends_of(&list).start.as_deref(), Some(files[3].as_str()));
}

#[test]
fn a_swap_is_suggested_tinted_made_and_undone() {
    let files = vec![tone("w1.wav", 0.5), tone("w2.wav", 0.02), tone("w3.wav", 0.45), tone("w4.wav", 0.025)];
    let (mut app, ctx) = app_with_list(&files);
    app.autodj_want(Want::Swap(files[1].clone()));
    wait_for_swap(&mut app, &ctx);
    let (tints, order) = {
        let s = app.limamp.swap.as_ref().unwrap();
        (s.tints.clone(), s.order.clone())
    };
    assert_eq!(order, files);
    assert_eq!(tints.len(), 4);
    assert_eq!(tints[1].kind, crate::autodj_swap::Kind::Chosen);
    assert!(tints.iter().enumerate().all(|(i, t)| i == 1 || t.kind == crate::autodj_swap::Kind::Swap), "{tints:?}");
    // Loud, quiet, loud, quiet: swapping the quiet one with the third puts the loud ones together, the best there is.
    assert!(tints[2].delta < -0.5 && tints[2].delta < tints[3].delta, "{tints:?}");
    // Drawing changes nothing; Escape lets go of the tints.
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp_files(), files);
    let escape = [true, false].map(|pressed| egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE }).to_vec();
    draw(&mut app, &ctx, escape);
    assert!(app.limamp.swap.is_none());
    // Swapped by a click on a tinted track, and put back by undo.
    app.autodj_want(Want::Swap(files[1].clone()));
    wait_for_swap(&mut app, &ctx);
    app.autodj_want(Want::SwapWith(files[1].clone(), files[2].clone()));
    assert_eq!(app.limamp_files(), vec![files[0].clone(), files[2].clone(), files[1].clone(), files[3].clone()]);
    assert!(app.limamp.swap.is_none() && app.limamp.order_undo.is_some());
    app.limamp_run(Act::AutoDjUndoOrder);
    assert_eq!(app.limamp_files(), files);
}

#[test]
fn kept_places_groups_and_the_shape_are_chosen_remembered_and_kept_by_the_suggestion() {
    let files = vec![tone("k1.wav", 0.5), tone("k2.wav", 0.02), tone("k3.wav", 0.45), tone("k4.wav", 0.025), tone("k5.wav", 0.3), tone("k6.wav", 0.01)];
    let (mut app, ctx) = app_with_list(&files);
    // Kept at the place it has now (the fourth), and two tracks from different places kept together.
    app.autodj_want(Want::Pin(files[3].clone()));
    app.autodj_want(Want::Group(vec![files[1].clone(), files[5].clone()]));
    let text = app.limamp.autodj.to_text();
    assert!(text.contains("pin\t") && text.contains("group\t"), "{text}");
    app.limamp_run(Act::AutoDjSuggest);
    let s = wait_for_suggestion(&mut app, &ctx);
    assert_eq!(s.new[3], files[3], "kept at its place: {:?}", s.new);
    let p = s.new.iter().position(|f| *f == files[1]).unwrap();
    assert_eq!(s.new[p + 1], files[5], "kept together: {:?}", s.new);
    assert!(s.notes.is_empty(), "{:?}", s.notes);
    app.close_dialog();
    // Refused with a word: a track in a group can't also be pinned; two tracks can't hold one place.
    app.autodj_want(Want::Pin(files[1].clone()));
    assert!(app.limamp.note.contains("kept together with others"), "{}", app.limamp.note);
    app.autodj_want(Want::PinAt(files[4].clone(), 3));
    assert!(app.limamp.note.contains("already kept for"), "{}", app.limamp.note);
    // A kept track can't start the mix as well.
    app.autodj_want(Want::Start(files[3].clone()));
    app.autodj_want(Want::Pin(files[3].clone()));
    assert!(app.limamp.note.contains("already kept in its place") || app.limamp.note.contains("starts or ends"), "{}", app.limamp.note);
    // Let go again.
    app.autodj_want(Want::Unpin(files[3].clone()));
    app.autodj_want(Want::Ungroup(files[1].clone()));
    assert!(app.autodj_wishes().is_empty());
    // The shape is kept, and the suggestion builds up.
    app.autodj_want(Want::Shape(crate::autodj_rules::Shape::BuildUp));
    assert_eq!(crate::autodj::Choices::from_text(&app.limamp.autodj.to_text()).wishes_of(&app.limamp.prefs.list).shape, crate::autodj_rules::Shape::BuildUp);
}

#[test]
fn from_here_leaves_what_has_played_and_the_track_playing_where_they_are() {
    let files = vec![tone("h1.wav", 0.5), tone("h2.wav", 0.02), tone("h3.wav", 0.45), tone("h4.wav", 0.025), tone("h5.wav", 0.3)];
    let (mut app, ctx) = app_with_list(&files);
    app.limamp_run(Act::AutoDjSuggest);
    let first = wait_for_suggestion(&mut app, &ctx);
    assert_ne!(first.new[..2], files[..2], "without it the second track moves");
    // Playing the second track: only what comes after it is put in a new order.
    if let Dialog::AutoDjOrder(b) = &mut app.dialog {
        b.playing = Some(1);
        b.from_here = true;
        b.files = b.old.clone();
        b.suggestion = None;
    }
    let s = wait_for_suggestion(&mut app, &ctx);
    assert_eq!(s.new[..2], files[..2], "{:?}", s.new);
    let mut rest = s.new[2..].to_vec();
    rest.sort();
    let mut left = files[2..].to_vec();
    left.sort();
    assert_eq!(rest, left);
}

#[test]
fn a_move_is_suggested_made_and_undone_and_lets_go_of_what_the_track_was_kept_with() {
    let files = vec![tone("v1.wav", 0.5), tone("v2.wav", 0.02), tone("v3.wav", 0.45), tone("v4.wav", 0.025), tone("v5.wav", 0.3)];
    let (mut app, ctx) = app_with_list(&files);
    app.autodj_want(Want::Move(files[1].clone()));
    wait_for_swap(&mut app, &ctx);
    {
        let s = app.limamp.swap.as_ref().unwrap();
        assert_eq!(s.mode, crate::autodj_swap::Mode::Move);
        assert_eq!(s.tints[1].kind, crate::autodj_swap::Kind::Chosen);
    }
    app.autodj_want(Want::MoveTo(files[1].clone(), files[3].clone()));
    assert_eq!(app.limamp_files(), vec![files[0].clone(), files[2].clone(), files[3].clone(), files[1].clone(), files[4].clone()]);
    app.limamp_run(Act::AutoDjUndoOrder);
    assert_eq!(app.limamp_files(), files);
    // A track kept in its place that is swapped hands the place on, and one in a group lets the group go, in words.
    app.autodj_want(Want::PinAt(files[2].clone(), 2));
    app.autodj_want(Want::SwapWith(files[2].clone(), files[4].clone()));
    assert_eq!(app.autodj_wishes().pins, [(files[4].clone(), 2)]);
    app.autodj_want(Want::Group(vec![files[0].clone(), files[1].clone()]));
    app.autodj_want(Want::SwapWith(files[1].clone(), files[3].clone()));
    assert!(app.autodj_wishes().groups.is_empty() && app.limamp.note.contains("let go"), "{}", app.limamp.note);
}

fn nine_tracks(prefix: &str) -> Vec<String> {
    (0..9).map(|i| tone(&format!("{prefix}{i}.wav"), 0.1 + 0.05 * i as f32)).collect()
}

#[test]
fn a_track_is_moved_into_its_third_now_and_refused_when_it_cant_be() {
    let files = nine_tracks("t");
    let (mut app, _ctx) = app_with_list(&files);
    // The first track goes to the middle of the last third (places 7 to 9), the others shifting along.
    app.autodj_want(Want::Third(files[0].clone(), Some(2)));
    let now = app.limamp_files();
    assert_eq!(now.iter().position(|f| *f == files[0]), Some(7), "{now:?}");
    assert_eq!(app.autodj_wishes().third_of(&files[0]), Some(2));
    assert_eq!(now[..7], files[1..8]);
    assert!(app.limamp.order_undo.is_some(), "it can be undone like any new order");
    // Already inside its third: kept without moving anything.
    let before = app.limamp_files();
    app.autodj_want(Want::Third(files[0].clone(), Some(2)));
    assert_eq!(app.limamp_files(), before);
    // Let go: the rule goes, the track stays where it is.
    app.autodj_want(Want::Third(files[0].clone(), None));
    assert!(app.autodj_wishes().third_of(&files[0]).is_none() && app.limamp_files() == before);
    // Refused: a track kept elsewhere, the start of the mix, and a move that would shift a track kept in place.
    app.limamp_run(Act::AutoDjUndoOrder);
    let order = app.limamp_files();
    app.autodj_want(Want::Pin(order[4].clone()));
    app.autodj_want(Want::Third(order[4].clone(), Some(0)));
    assert!(app.limamp.note.contains("kept at a place"), "{}", app.limamp.note);
    app.autodj_want(Want::Third(order[0].clone(), Some(2)));
    assert!(app.limamp.note.contains("tied down"), "{}", app.limamp.note);
    assert_eq!(app.limamp_files(), order);
    app.autodj_want(Want::Start(order[1].clone()));
    app.autodj_want(Want::Third(order[1].clone(), Some(2)));
    assert!(app.limamp.note.contains("starts or ends"), "{}", app.limamp.note);
    assert!(app.autodj_wishes().third_of(&order[1]).is_none());
}

#[test]
fn a_third_is_saved_with_the_wishes_and_a_short_list_takes_none() {
    let files = nine_tracks("s");
    let (mut app, _ctx) = app_with_list(&files);
    app.autodj_want(Want::ThirdRule(files[2].clone(), Some(0)));
    app.autodj_want(Want::ThirdRule(files[5].clone(), Some(2)));
    let text = app.limamp.autodj.to_text();
    let back = crate::autodj::Choices::from_text(&text).wishes_of(&app.limamp.prefs.list);
    assert_eq!(back.thirds, vec![(files[2].clone(), 0), (files[5].clone(), 2)]);
    assert_eq!(app.limamp_files(), files, "the rule alone moves nothing");
    // Two tracks have no thirds.
    let (mut short, _ctx) = app_with_list(&files[..2]);
    short.autodj_want(Want::Third(files[0].clone(), Some(1)));
    assert!(short.autodj_wishes().thirds.is_empty() && short.limamp.note.contains("three tracks"), "{}", short.limamp.note);
}

#[test]
fn a_third_belongs_to_its_playlist_and_another_with_the_track_doesnt_have_it() {
    let files = nine_tracks("r");
    let (mut app, ctx) = app_with_list(&files);
    app.autodj_want(Want::Third(files[3].clone(), Some(1)));
    assert_eq!(app.autodj_wishes().third_of(&files[3]), Some(1));
    let first = app.limamp.prefs.list.clone();
    // A second playlist with that track in it: the same track may open one set and close another.
    let mut other: Vec<String> = files.iter().rev().cloned().collect();
    other.truncate(6);
    other.push(files[3].clone());
    other.dedup();
    let name = app.limamp.own.add("Other", &[]);
    *app.limamp.own.get_mut(&name).unwrap() = other;
    app.limamp.prefs.list = crate::limamp::ListRef::Own(name);
    for _ in 0..10 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(app.autodj_wishes().third_of(&files[3]).is_none());
    app.limamp.prefs.list = first;
    assert_eq!(app.autodj_wishes().third_of(&files[3]), Some(1), "the first playlist keeps it");
}

#[test]
fn suggesting_an_order_in_the_box_keeps_a_track_in_its_third() {
    let files = nine_tracks("q");
    let (mut app, ctx) = app_with_list(&files);
    app.autodj_want(Want::ThirdRule(files[8].clone(), Some(0)));
    app.limamp_run(Act::AutoDjSuggest);
    let s = wait_for_suggestion(&mut app, &ctx);
    assert!(s.new.iter().position(|f| *f == files[8]).unwrap() < 3, "{:?}", s.new);
}

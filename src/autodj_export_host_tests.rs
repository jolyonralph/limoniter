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

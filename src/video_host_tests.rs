use super::super::tests::app_with;
use super::*;
use crate::ffmpeg::tests::{Folder, counting, here, make};

fn draw(app: &mut Limoniter, ctx: &Context) {
    ctx.run_ui(Default::default(), |ui| {
        app.videos_tick(ui.ctx());
        app.draw_video_preview(ui);
    })
    .textures_delta
    .clear();
}

/// Draws until the video in front shows its frame.
fn settle(app: &mut Limoniter, ctx: &Context) {
    app.screenshot = Some(ScreenshotRun { path: "silent.png".into(), frames: 0, requested: false, saved: Default::default(), steps: Default::default(), quiet: 0 });
    for _ in 0..30_000 {
        draw(app, ctx);
        if !app.videos.busy() {
            return;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    panic!("the video was never shown");
}

#[test]
fn a_video_opens_beside_its_bytes_and_is_let_go_of_with_its_tab() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("host");
    let path = make(&tools, &folder, "a.mp4", &format!("{} -c:v mpeg4", counting("64x48", 10, 3.0)));
    let (mut app, ctx) = app_with("");
    app.open_path(&path);
    assert_eq!(Limoniter::preview_kind(&app.docs[app.active]), Some(preview::Kind::Video));
    assert_eq!(app.docs[app.active].preview_view, settings::PreviewView::Split);
    settle(&mut app, &ctx);
    let id = app.docs[app.active].id;
    let player = app.videos.shown[0].opening.player().unwrap();
    assert!(!player.playing && player.at == 0.0 && player.trouble.is_none());
    player.go_to(1.5, &ctx);
    settle(&mut app, &ctx);
    assert_eq!(app.videos.place_of(&path), Some(1.5));
    // Behind another tab it's let go of, and carries on from there when it's back.
    app.new_document();
    for _ in 0..4 {
        app.videos_tick(&ctx);
    }
    assert!(app.videos.shown.is_empty());
    app.active = app.docs.iter().position(|d| d.id == id).unwrap();
    settle(&mut app, &ctx);
    assert_eq!(app.videos.place_of(&path), Some(1.5));
    // A file changed by something else is read again.
    std::fs::write(&path, "no longer a video").unwrap();
    app.videos.shown[0].checked = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
    settle(&mut app, &ctx);
    assert!(matches!(&app.videos.shown[0].opening, Opening::Failed(_)));
    app.docs.retain(|d| d.id != id);
    app.active = 0;
    app.videos_tick(&ctx);
    assert!(app.videos.shown.is_empty() && app.videos.places.is_empty());
}

#[test]
fn a_playing_video_is_one_of_the_sounds() {
    let mut videos = Videos::default();
    assert!(!videos.sounding() && !videos.busy());
    videos.pause();
    videos.step = Some("play".into());
    assert!(videos.busy(), "a picture of the window waits for it");
}

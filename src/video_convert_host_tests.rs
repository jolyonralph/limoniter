use super::super::tests::app_with;
use super::*;
use crate::ffmpeg::tests::{Folder, counting, here, make};

fn draw(app: &mut Limoniter, ctx: &Context) {
    ctx.run_ui(Default::default(), |ui| app.convert_window(ui.ctx())).textures_delta.clear();
}

#[test]
fn the_box_reads_the_files_and_a_press_converts_one() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("convert-host");
    let path = make(&tools, &folder, "a.mp4", &format!("{} -c:v mpeg4", counting("64x48", 10, 1.0)));
    std::fs::create_dir(folder.0.join("deeper")).unwrap();
    std::fs::copy(&path, folder.0.join("deeper/b.webm")).unwrap();
    std::fs::write(folder.0.join("notes.txt"), "x").unwrap();
    let (mut app, ctx) = app_with("");
    app.convert_videos_in(&folder.0, &ctx);
    for _ in 0..30_000 {
        draw(&mut app, &ctx);
        if !app.converting.busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(app.converting.files.len(), 2, "the videos, in the folders inside too");
    assert!(app.converting.files.iter().all(|f| f.info().is_some_and(|i| i.picture.is_some())));
    assert_eq!(app.converting.choices().to, To::WebM);
    if !ffmpeg::abilities(&tools).encoders.contains("libvpx-vp9") {
        return;
    }
    app.convert_video_now(&path, To::WebM, true, &ctx);
    for _ in 0..30_000 {
        draw(&mut app, &ctx);
        if !app.converting.queue.working() {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(folder.0.join("a.webm").is_file(), "{:?}", app.converting.queue.jobs()[0].state());
    // Cleared off the list, the file stays.
    app.converting.queue.clear();
    assert!(app.converting.queue.jobs().is_empty() && folder.0.join("a.webm").is_file());
}

#[test]
fn time_left_is_said_roughly() {
    assert_eq!([left_text(0.2), left_text(41.6), left_text(200.0)], ["a few seconds left", "about 42 seconds left", "about 3 minutes left"]);
}

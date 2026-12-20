use super::super::tests::app_with;
use super::*;
use crate::gif::Disposal;
use crate::gif_write::{Frame, Writer};

/// 20 by 40: three frames, the top half of each one colour and the bottom another.
fn moving() -> Vec<u8> {
    let mut w = Writer::new(20, 40, Some(&[[250, 0, 0], [0, 250, 0], [0, 0, 250], [0; 3]]), 0, 0, Some(0));
    for n in 0..3u8 {
        let indexes: Vec<u8> = (0..800).map(|i| if i < 400 { n } else { 3 }).collect();
        w.frame(&Frame { x: 0, y: 0, width: 20, height: 40, delay: 10, disposal: Disposal::Keep, waits: false, transparent: None, table: None, indexes: indexes.into() });
    }
    w.finish()
}

fn draw(app: &mut Limoniter, ctx: &Context) {
    ctx.run_ui(Default::default(), |ui| app.gif_window(ui.ctx())).textures_delta.clear();
}

/// Draws until the new GIF is ready.
fn finish(app: &mut Limoniter, ctx: &Context) -> Vec<u8> {
    for _ in 0..30_000 {
        draw(app, ctx);
        if let Some(Ok(made)) = app.gif_box.as_ref().unwrap().result() {
            return made.clone();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the GIF was never made");
}

#[test]
fn the_gif_in_front_is_cropped_to_80_by_80_from_the_top_and_opened() {
    let (mut app, ctx) = app_with("");
    app.open_bytes_as_new("cat.gif", moving());
    assert_eq!(app.docs[app.active].picture, Some(crate::pictures::Format::Gif));
    assert_eq!(app.docs[app.active].preview_view, settings::PreviewView::Split, "it opens as a picture");
    app.assets_command(assets_host::Action::CropGif);
    draw(&mut app, &ctx);
    let b = app.gif_box.as_mut().unwrap();
    assert!(b.wanted.sharp && (b.wanted.width, b.wanted.height) == (20, 40), "small pixel art, at its own size");
    b.choose("80x80/top");
    assert_eq!(b.wanted.at, [0.5, 0.0]);
    assert_eq!(b.new_name(), "cat-80x80.gif");
    let made = crate::gif::read(finish(&mut app, &ctx)).unwrap();
    assert_eq!((made.width, made.height, made.frames.len(), made.loops), (80, 80, 3, Some(0)));
    let (_, first) = crate::gif::first_frame(&made.bytes).unwrap();
    assert!(first.as_chunks::<4>().0.iter().all(|p| *p == [250, 0, 0, 255]), "only the top half");
}

#[test]
fn a_shape_gives_the_size_and_the_original_is_never_written_over_unasked() {
    let dir = std::env::temp_dir().join(format!("limoniter-gif-box-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cat.gif");
    std::fs::write(&path, moving()).unwrap();
    let (mut app, ctx) = app_with("");
    let mut b = GifBox::new();
    b.open(&ctx, "cat.gif".into(), Some(path.clone()), moving());
    b.choose("16:9");
    assert_eq!((b.wanted.width, b.wanted.height), (20, 11));
    b.choose("1:1/bottom right");
    assert_eq!((b.wanted.width, b.wanted.height, b.wanted.at), (20, 20, [1.0, 1.0]));
    app.gif_box = Some(Box::new(b));
    let made = finish(&mut app, &ctx);
    let b = app.gif_box.as_mut().unwrap();
    save_gif(b, path.clone(), false);
    assert_eq!(b.over.as_ref(), Some(&path));
    assert_eq!(std::fs::read(&path).unwrap(), moving(), "still the original");
    save_gif(b, path.clone(), true);
    assert_eq!(std::fs::read(&path).unwrap(), made);
    save_gif(b, dir.join("new.gif"), false);
    assert_eq!(std::fs::read(dir.join("new.gif")).unwrap(), made);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_box_opens_with_nothing_and_says_whats_wrong_with_a_broken_file() {
    let (mut app, ctx) = app_with("");
    app.assets_command(assets_host::Action::CropGif);
    draw(&mut app, &ctx);
    assert!(app.gif_box.as_ref().unwrap().source.is_none() && !app.gif_box_busy());
    app.gif_box.as_mut().unwrap().open(&ctx, "bad.gif".into(), None, b"GIF89a".to_vec());
    draw(&mut app, &ctx);
    assert!(app.gif_box.as_ref().unwrap().problem.contains("bad.gif"));
}

#[test]
fn resize_and_convert_leaves_one_that_moves_alone() {
    let dir = std::env::temp_dir().join(format!("limoniter-gif-batch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cat.gif");
    std::fs::write(&path, moving()).unwrap();
    let said = crate::picture_resize::batch(std::slice::from_ref(&path), None, &Default::default());
    assert!(said[0].contains("Crop, resize and trim a GIF"), "{said:?}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_clip_alone_is_kept_and_told_and_all_frames_brings_it_back() {
    let (mut app, ctx) = app_with("");
    app.open_bytes_as_new("cat.gif", moving());
    app.assets_command(assets_host::Action::CropGif);
    draw(&mut app, &ctx);
    let b = app.gif_box.as_mut().unwrap();
    b.choose("2-3");
    let Some(Source { of: Of::Gif { player: playing, .. }, .. }) = &b.source else { panic!() };
    assert_eq!((b.wanted.clip, playing.clip), (Some((1, 2)), Some((1, 2))));
    assert_eq!(b.new_name(), "cat-frames-2-3.gif", "the size is as it was");
    let made = crate::gif::read(finish(&mut app, &ctx)).unwrap();
    assert_eq!((made.width, made.height, made.frames.len(), made.loops), (20, 40, 2, Some(0)));
    assert_eq!(crate::gif::first_frame(&made.bytes).unwrap().1[..4], [0, 250, 0, 255], "it starts with the second frame");
    let b = app.gif_box.as_mut().unwrap();
    b.choose("40x40/1-1");
    assert_eq!((b.wanted.clip, b.new_name()), (Some((0, 0)), "cat-40x40-frames-1-1.gif".into()));
    b.set_clip((0, 2));
    assert_eq!(b.wanted.clip, None, "all of them is no clip");
    // Another GIF starts with all its frames.
    b.set_clip((1, 1));
    b.open(&ctx, "dog.gif".into(), None, moving());
    assert_eq!(b.wanted.clip, None);
}

#[test]
fn a_frame_is_typed_by_number_or_by_time() {
    let gif = crate::gif::read(moving()).unwrap();
    // Three frames of a tenth of a second.
    for (text, frame) in [("2", Some(1)), ("3 (0.20 s)", Some(2)), ("0", Some(0)), ("99", Some(2)), ("0.1 s", Some(1)), ("0.19s", Some(1)), ("0:00.2", Some(2)), ("1:00", Some(2)), ("two", None)] {
        assert_eq!(read_frame(&gif, text), frame, "{text}");
    }
}

#[test]
fn a_video_becomes_a_gif_in_the_same_box() {
    use crate::ffmpeg::tests::{Folder, counting, here, make, numbered};
    let Some(tools) = here() else { return };
    let folder = Folder::new("gif-box");
    let path = make(&tools, &folder, "count.mp4", &format!("{} -c:v mpeg4 -qscale:v 1", counting("640x360", 10, 4.0)));
    let (mut app, ctx) = app_with("");
    app.open_path(&path);
    app.assets_command(assets_host::Action::GifFromVideo);
    let made = {
        for _ in 0..30_000 {
            draw(&mut app, &ctx);
            if app.gif_box.as_ref().unwrap().source.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let b = app.gif_box.as_mut().unwrap();
        assert_eq!((b.wanted.width, b.wanted.height, b.shape), (480, 270, Shape::Own), "{}", b.problem);
        b.choose("64x36");
        let Some(Source { of: Of::Video { choices, .. }, .. }) = &mut b.source else { panic!() };
        assert_eq!((choices.start, choices.end, choices.rate), (0.0, 4.0, 10.0));
        (choices.start, choices.end) = (1.0, 2.0);
        crate::gif::read(finish(&mut app, &ctx)).unwrap()
    };
    assert_eq!((made.width, made.height, made.frames.len(), made.loops), (64, 36, 10, Some(0)));
    let (_, first) = crate::gif::first_frame(&made.bytes).unwrap();
    assert_eq!(numbered(first[2000]), 10);
    let b = app.gif_box.as_mut().unwrap();
    assert_eq!(b.new_name(), "count.gif");
    // The largest square, no larger than it was, and a huge one waits to be asked for.
    b.choose("1:1");
    assert_eq!((b.wanted.width, b.wanted.height), (64, 64));
    b.choose("3000x3000");
    for _ in 0..3 {
        draw(&mut app, &ctx);
    }
    let b = app.gif_box.as_ref().unwrap();
    assert!(b.job.is_none() && b.cancelled == Some(b.order()) && !app.gif_box_busy());
    // The GIF tool asked for again doesn't keep the video.
    app.open_gif_box();
    draw(&mut app, &ctx);
    assert!(app.gif_box.as_ref().unwrap().source.is_none());
}

#[test]
fn a_gif_from_a_video_starts_no_larger_than_is_sensible() {
    assert_eq!(no_larger((1920, 1080), 480), (480, 270));
    assert_eq!(no_larger((1080, 1920), 480), (270, 480));
    assert_eq!(no_larger((200, 100), 480), (200, 100));
}

//! The tags in the window: edited in the open file's bytes (lit in the hex view, undone with its undo), pictures put
//! back from Paint, and the sound editor keeping the tags of what it saves. No sound device, no dialogs.

use super::super::sound_edit_screen::SoundTab;
use super::*;
use crate::audio_out as ao;
use crate::sound_tags::Std;

/// A path for a test's file, in a folder of its own for each call: the tests run side by side, and several of them
/// write and change a "bells.mp3", which they mustn't do to one another's.
fn scratch(name: &str) -> PathBuf {
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("limoniter-sound-tags-host-{}", std::process::id())).join(made.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn frame(app: &mut Limoniter, ctx: &Context) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 800.0))), ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn png(n: u32) -> Vec<u8> {
    crate::cover_art::tests::png_of(n, n)
}

/// An app with a tagged MP3 open as a file in hex, its preview beside it.
fn app_with_mp3() -> (Limoniter, Context, Vec<u8>) {
    let bytes = crate::sound::tests::tagged_mp3("Bells", "The Ringers", Some(("image/png", &png(8))));
    let path = scratch("bells.mp3");
    std::fs::write(&path, &bytes).unwrap();
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    assert!(app.open_path(&path));
    let ctx = Context::default();
    app.docs[app.active].preview_view = settings::PreviewView::Split;
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }
    (app, ctx, bytes)
}

#[test]
fn a_tag_edited_in_the_preview_changes_the_open_files_bytes_and_lights_them() {
    let (mut app, ctx, original) = app_with_mp3();
    let at = app.active;
    assert!(app.docs[at].hex_mode);
    app.sound_tags_sync(at).unwrap();
    assert_eq!(app.sound_tags.as_ref().unwrap().working.get(Std::Title), "Bells");
    let before = app.docs[at].hex.bytes();
    assert_eq!(before, original);

    // Typing a title: the bytes change at once, as an edit that isn't saved yet.
    app.sound_tags.as_mut().unwrap().working.set(Std::Title, "Rung");
    app.sound_tags_apply(at).unwrap();
    assert!(app.docs[at].hex.is_modified());
    let now = app.docs[at].hex.bytes();
    assert_eq!(crate::sound_tags::read(&now).unwrap().get(Std::Title), "Rung");
    let flash = app.docs[at].hex.flash.clone().expect("the changed bytes are lit");
    assert!(!flash.ranges.is_empty());
    assert!(flash.ranges.iter().all(|r| r.0 < r.1 && r.1 <= now.len()));
    // The new tag is as long as the old one (the padding took it): nothing moved.
    assert_eq!((flash.moved_by, now.len()), (None, before.len()));

    // More typing is the same step of undo; the hex view's undo takes it all back, to a file with no change.
    for text in ["Rung a", "Rung as", "Rung as one"] {
        app.sound_tags.as_mut().unwrap().working.set(Std::Title, text);
        app.sound_tags_apply(at).unwrap();
    }
    assert_eq!(crate::sound_tags::read(&app.docs[at].hex.bytes()).unwrap().get(Std::Title), "Rung as one");
    app.docs[at].hex.undo();
    assert_eq!(app.docs[at].hex.bytes(), before);
    assert!(!app.docs[at].hex.is_modified());
    // The window sees the bytes have changed under it and reads the tags again.
    app.sound_tags_sync(at).unwrap();
    assert_eq!(app.sound_tags.as_ref().unwrap().working.get(Std::Title), "Bells");
    frame(&mut app, &ctx);

    // A new step after clicking elsewhere: two steps, two undos.
    app.sound_tags.as_mut().unwrap().working.set(Std::Artist, "A");
    app.sound_tags.as_mut().unwrap().new_step = true;
    app.sound_tags_apply(at).unwrap();
    app.sound_tags.as_mut().unwrap().working.set(Std::Album, "B");
    app.sound_tags.as_mut().unwrap().new_step = true;
    app.sound_tags_apply(at).unwrap();
    app.docs[at].hex.undo();
    assert_eq!(crate::sound_tags::read(&app.docs[at].hex.bytes()).unwrap().get(Std::Artist), "A");
    assert_eq!(crate::sound_tags::read(&app.docs[at].hex.bytes()).unwrap().get(Std::Album), "");
    // A tag that grows past the room there is moves the rest of the file, and the view says so.
    let size = app.docs[at].hex.len();
    app.sound_tags.as_mut().unwrap().working.set(Std::Comment, &"x".repeat(3000));
    app.sound_tags.as_mut().unwrap().new_step = true;
    app.sound_tags_apply(at).unwrap();
    let flash = app.docs[at].hex.flash.clone().unwrap();
    assert!(flash.moved_by.is_some_and(|d| d > 2900), "{:?}", flash.moved_by);
    assert_eq!(app.docs[at].hex.len() as i64 - size as i64, flash.moved_by.unwrap());
    frame(&mut app, &ctx);
}

#[test]
fn a_change_that_fits_the_padding_lights_only_the_bytes_that_changed_and_moves_nothing() {
    let (mut app, _ctx, _) = app_with_mp3();
    let at = app.active;
    app.sound_tags_sync(at).unwrap();
    // The first change makes room (the file had none).
    app.sound_tags.as_mut().unwrap().working.set(Std::Comment, "first");
    app.sound_tags_apply(at).unwrap();
    let size = app.docs[at].hex.len();
    app.sound_tags.as_mut().unwrap().new_step = true;
    app.sound_tags.as_mut().unwrap().working.set(Std::Comment, "other");
    app.sound_tags_apply(at).unwrap();
    assert_eq!(app.docs[at].hex.len(), size);
    let flash = app.docs[at].hex.flash.clone().unwrap();
    assert_eq!(flash.moved_by, None);
    let lit: usize = flash.ranges.iter().map(|r| r.1 - r.0).sum();
    assert!((1..=5).contains(&lit), "{:?}", flash.ranges);
    assert!(flash.covers(flash.ranges[0].0) && !flash.covers(0));
}

#[test]
fn a_picture_painted_in_paint_is_put_back_into_the_tags_by_paints_save() {
    let (mut app, ctx, _) = app_with_mp3();
    let sound = app.active;
    let owner = app.docs[sound].id;
    app.sound_tags_sync(sound).unwrap();
    let before = app.sound_tags.as_ref().unwrap().working.pictures.clone();
    assert_eq!(before.len(), 1);
    // A new square picture: not in the tags until Paint's Save.
    app.tags_open_in_paint(owner, None, crate::sound_tags_ui::blank_square(40).unwrap(), false, "bells.mp3");
    let paint = app.active;
    assert!(app.docs[paint].paint.as_deref().is_some_and(|t| t.tag_link.is_some()));
    assert_eq!(app.docs[paint].paint.as_deref().unwrap().editor.page.width, 40);
    assert!(app.paint_save(paint));
    frame(&mut app, &ctx);
    let tags = crate::sound_tags::read(&app.docs[sound].hex.bytes()).unwrap();
    assert_eq!(tags.pictures.len(), 2);
    assert_eq!(tags.pictures[1].size(), Some((40, 40)));
    assert_eq!(tags.pictures[0], crate::sound_tags::Picture { kind: before[0].kind, media_type: before[0].media_type.clone(), description: String::new(), bytes: before[0].bytes.clone() });
    // The sound file is marked changed, the picture's tab is saved, and a second Save replaces that picture.
    assert!(app.docs[sound].hex.is_modified());
    assert!(!app.docs[paint].paint.as_deref().unwrap().editor.modified());
    assert_eq!(app.docs[paint].paint.as_deref().unwrap().tag_link.as_ref().unwrap().picture, Some(1));
    assert!(app.paint_save(paint));
    assert_eq!(crate::sound_tags::read(&app.docs[sound].hex.bytes()).unwrap().pictures.len(), 2);

    // Edit the cover: it opens in Paint as the picture it is, and Save puts a PNG back in its place.
    let cover = tags.pictures[0].bytes.to_vec();
    app.tags_open_in_paint(owner, Some(0), cover, false, "bells.mp3");
    let edit = app.active;
    assert_eq!((app.docs[edit].paint.as_deref().unwrap().editor.page.width, app.docs[edit].paint.as_deref().unwrap().editor.page.height), (8, 8));
    assert!(app.paint_save(edit));
    let again = crate::sound_tags::read(&app.docs[sound].hex.bytes()).unwrap();
    assert_eq!(again.pictures.len(), 2);
    assert_eq!(again.pictures[0].media_type, "image/png");
    assert_eq!(again.pictures[0].size(), Some((8, 8)));
    // The file closed, Save has nowhere to put the picture and says so.
    app.docs[sound].id = owner + 1000;
    assert!(app.tags_put_picture(owner, Some(0), png(4)).is_err());
}

/// The sound editor opened on a FLAC with tags and a picture.
fn app_with_flac() -> (Limoniter, Context, PathBuf) {
    let mut settings = ao::Settings { format: ao::Format::Flac, rate: 22_050.0, ..ao::Settings::default() };
    settings.fix();
    let frames: Vec<f32> = (0..8000).flat_map(|i| [((i as f32) * 0.05).sin() * 0.4, 0.1]).collect();
    let flac = ao::encode(&frames, 22_050, &settings).unwrap().bytes;
    let mut tags = crate::sound_tags::read(&flac).unwrap();
    tags.set(Std::Title, "Flute");
    tags.set(Std::Artist, "Pan");
    tags.pictures.push(crate::sound_tags::Picture::from_bytes(3, png(6)).unwrap());
    let bytes = crate::sound_tags::write(&flac, &tags).unwrap();
    let path = scratch("flute.flac");
    std::fs::write(&path, &bytes).unwrap();
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.sound_open_bytes(&bytes, "flute.flac", Some(path.clone()));
    frame(&mut app, &ctx);
    (app, ctx, path)
}

fn tab(app: &mut Limoniter) -> &mut SoundTab {
    let at = app.active;
    app.docs[at].sound.as_deref_mut().unwrap()
}

#[test]
fn the_sound_editor_keeps_a_sounds_tags_and_writes_them_into_what_it_saves_in_any_format() {
    let (mut app, _ctx, path) = app_with_flac();
    let at = app.active;
    assert_eq!(tab(&mut app).tags.get(Std::Title), "Flute");
    assert_eq!(tab(&mut app).tags.pictures.len(), 1);
    assert!(!tab(&mut app).tags_changed() && !app.docs[at].is_modified());

    // Saved as other kinds of file, the tags and the picture go with it.
    tab(&mut app).tags.set(Std::Album, "Reeds");
    assert!(app.docs[at].is_modified());
    for (format, name) in [(ao::Format::Mp3, "flute.mp3"), (ao::Format::Vorbis, "flute.ogg"), (ao::Format::Wav, "flute.wav"), (ao::Format::Aiff, "flute.aiff")] {
        let to = scratch(name);
        let settings = ao::Settings { format, rate: 22_050.0, ..ao::Settings::default() };
        assert!(app.sound_write(at, &to, &settings, false), "{name}");
        let tags = crate::sound_tags::read(&std::fs::read(&to).unwrap()).unwrap();
        assert_eq!(tags.get(Std::Title), "Flute", "{name}");
        assert_eq!(tags.get(Std::Artist), "Pan", "{name}");
        assert_eq!(tags.get(Std::Album), "Reeds", "{name}");
        assert_eq!(tags.pictures.len(), 1, "{name}");
        assert_eq!(tags.pictures[0].size(), Some((6, 6)), "{name}");
        // Reading what was saved, nothing in the tab is waiting to be saved.
        assert!(!tab(&mut app).tags_changed(), "{name}");
        // And the player's own reading finds the title.
        let info = crate::sound::info(&std::fs::read(&to).unwrap(), name).unwrap();
        assert!(info.tags.contains(&("Title".to_string(), "Flute".to_string())), "{name}: {:?}", info.tags);
    }

    // Only the tags changed: Save writes just them into the file, which keeps its sound byte for byte.
    let (mut app, _ctx, path2) = app_with_flac();
    let at = app.active;
    let before = std::fs::read(&path2).unwrap();
    tab(&mut app).tags.set(Std::Title, "Flute, again");
    tab(&mut app).tags.pictures.clear();
    assert!(app.sound_save(at));
    let after = std::fs::read(&path2).unwrap();
    let tags = crate::sound_tags::read(&after).unwrap();
    assert_eq!((tags.get(Std::Title).as_str(), tags.pictures.len()), ("Flute, again", 0));
    assert_eq!(decode_all(&after, "a.flac"), decode_all(&before, "a.flac"));
    assert!(!app.docs[at].is_modified());
    let _ = path;
}

fn decode_all(bytes: &[u8], name: &str) -> Vec<f32> {
    let loaded = crate::sound_edit::load(bytes, name).unwrap();
    loaded.wave.interleaved(0, loaded.wave.len())
}

#[test]
fn converting_files_carries_the_tags_and_pictures() {
    let (_app, _ctx, path) = app_with_flac();
    let out = scratch("converted");
    std::fs::create_dir_all(&out).unwrap();
    for format in [ao::Format::Vorbis, ao::Format::Mp3, ao::Format::Wav] {
        let settings = ao::Settings { format, rate: 22_050.0, ..ao::Settings::default() };
        let to = super::super::sound_edit_host::convert_file(&path, Some(&out), &settings).unwrap();
        let tags = crate::sound_tags::read(&std::fs::read(&to).unwrap()).unwrap();
        assert_eq!(tags.get(Std::Title), "Flute", "{format:?}");
        assert_eq!(tags.pictures.len(), 1, "{format:?}");
    }
}

#[test]
fn a_picture_from_a_file_is_a_png_or_jpeg_as_it_is_or_else_a_png() {
    let png = png(5);
    assert_eq!(tags_ui::picture_from_file("a.png", png.clone()).unwrap(), png);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
    jpeg.extend_from_slice(&[0; 16]);
    assert_eq!(tags_ui::picture_from_file("a.jpg", jpeg.clone()).unwrap(), jpeg);
    // A BMP is made a PNG.
    let page = crate::paint::files::load("x.png", png.clone()).unwrap();
    let bmp = crate::paint::files::bmp_bytes(&page).unwrap();
    let made = tags_ui::picture_from_file("x.bmp", bmp).unwrap();
    assert!(made.starts_with(b"\x89PNG"));
    assert_eq!(crate::sound_tags::image_size(&made), Some((5, 5)));
    assert!(tags_ui::picture_from_file("x.txt", b"not a picture".to_vec()).is_err());
}

#[test]
fn the_tags_editor_draws_for_each_kind_of_file_without_a_window() {
    let ctx = Context::default();
    let mut state = TagsUi::default();
    for container in [Container::Mp3, Container::Flac, Container::Ogg, Container::Wav, Container::Aiff, Container::Svx] {
        let mut tags = Tags::empty(container);
        tags.set(Std::Title, "Drawn");
        tags.set(Std::Artist, "Someone");
        tags.fields.push(crate::sound_tags::Field::new(&crate::sound_tags::normal_id(container, "mood"), "calm"));
        if container.pictures() {
            tags.pictures.push(Picture::from_bytes(3, png(9)).unwrap());
        }
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 900.0))), ..Default::default() };
        let mut seen = false;
        let _ = ctx.run_ui(input, |ui| {
            let out = tags_ui::show(ui, &mut tags, &mut state, true, true);
            seen = !out.changed;
        });
        assert!(seen, "{container:?}");
        assert_eq!(tags.get(Std::Title), "Drawn");
    }
}

#[test]
fn a_field_that_grew_is_lit_and_the_fields_after_it_that_only_moved_are_not() {
    let (mut app, _ctx, _) = app_with_mp3();
    let at = app.active;
    app.sound_tags_sync(at).unwrap();
    let longer = "Bells of the longer kind, rung at dawn";
    app.sound_tags.as_mut().unwrap().working.set(Std::Title, longer);
    app.sound_tags_apply(at).unwrap();
    let flash = app.docs[at].hex.flash.clone().unwrap();
    assert!(flash.moved_by.is_some_and(|d| d > 0), "{:?}", flash.moved_by);
    assert_eq!(flash.ranges.len(), 1, "{:?}", flash.ranges);
    let (from, to) = flash.ranges[0];
    let lit = app.docs[at].hex.read(from, to - from);
    assert!(to - from < 80, "only the one field is lit: {}", to - from);
    assert!(lit.windows(longer.len()).any(|w| w == longer.as_bytes()) || String::from_utf8_lossy(&lit).contains("longer kind"));
}

/// Every piece of text drawn in a frame, in the order drawn.
fn texts_drawn(app: &mut Limoniter, ctx: &Context) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    // Tall enough that nothing in the preview is scrolled out of sight (what isn't seen isn't drawn).
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 3000.0))), ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
    let mut out = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

#[test]
fn a_sound_files_preview_has_its_player_first_and_its_tags_last() {
    let (mut app, ctx, _) = app_with_mp3();
    let texts = texts_drawn(&mut app, &ctx);
    let at = |wanted: &str| texts.iter().position(|t| t.contains(wanted));
    let play = at("Play").or_else(|| at("Pause")).expect("the player's Play or Pause button is drawn");
    let edit = at("Edit in the sound editor").expect("the way into the sound editor is drawn");
    let tags = texts.iter().position(|t| t == "Tags").expect("the Tags heading is drawn");
    assert!(play < tags && edit < tags, "the player and its buttons come before the tags");
}

#[test]
fn a_title_and_artist_edited_here_show_at_once_in_limamps_list_and_go_when_closed_unsaved() {
    let (mut app, _ctx, _) = app_with_mp3();
    let at = app.active;
    let path = app.docs[at].path.clone().unwrap();
    // The file is on one of LimAmp's own lists, written another way (as a folder added it might be).
    let spelt = path.parent().unwrap().join(".").join(path.file_name().unwrap()).to_string_lossy().into_owned();
    let list = app.limamp.prefs.list.name().to_string();
    let list = app.limamp.own.get(&list).map(|_| list).unwrap_or_else(|| app.limamp.own.add("Mine", &[]));
    app.limamp.own.get_mut(&list).unwrap().push(spelt.clone());
    app.sound_tags_sync(at).unwrap();
    app.sound_tags.as_mut().unwrap().working.set(Std::Title, "Rung");
    app.sound_tags.as_mut().unwrap().working.set(Std::Artist, "New Ringers");
    app.sound_tags_apply(at).unwrap();
    assert_eq!(app.limamp_list_title(&spelt), "New Ringers - Rung", "LimAmp's list shows it at once");
    // Closing the tab without saving: the edit wasn't kept, so LimAmp reads the file again.
    app.docs[at].hex.undo();
    app.remove_tab(at);
    assert_ne!(app.limamp_list_title(&spelt), "New Ringers - Rung", "read from the file again");
}

// ---------- Tab icons ----------

#[test]
fn a_sound_file_wears_its_cover_on_its_tab_and_the_editor_and_a_module_have_icons_of_their_own() {
    use crate::file_icons::{COVER, MODULE_FILE, SOUND_EDIT};
    let (mut app, ctx, _) = app_with_mp3();
    let at = app.active;
    // The cover is found on another thread; frames go by until it's ready.
    for _ in 0..300 {
        frame(&mut app, &ctx);
        if app.docs[at].icon_name().starts_with(COVER) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app.docs[at].icon_name().starts_with(COVER), "the tagged cover is the icon");
    assert!(crate::tab_cover::texture_for(&app.docs[at].icon_name()).is_some());
    assert_eq!(app.docs[at].tab_cover.started, 1, "found once, not every frame");

    // No picture in the tags: the standard sound-file icon, which is the name's own badge.
    let bare = scratch("bare.mp3");
    std::fs::write(&bare, crate::sound::tests::tagged_mp3("Bare", "Nobody", None)).unwrap();
    assert!(app.open_path(&bare));
    let b = app.active;
    for _ in 0..30 {
        frame(&mut app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.docs[b].icon_name(), "bare.mp3");

    // The same kind of file in the sound editor.
    let wav = crate::tab_cover::tests::wav_with(Vec::new());
    app.sound_open_bytes(&wav, "tone.wav", Some(PathBuf::from("/music/tone.wav")));
    assert_eq!(app.docs[app.active].icon_name(), SOUND_EDIT);

    // A module open as a file has a badge of its own, not the tracker's.
    let mut module = Document::new(String::new());
    module.path = Some(PathBuf::from("song.xm"));
    assert_eq!(module.icon_name(), format!("{MODULE_FILE}song.xm"));
    assert_ne!(module.icon_name(), crate::file_icons::TRACKER);
}

/// Where a piece of text was drawn in a frame (the last place it was: the tags come last), in a tall window.
fn where_drawn(app: &mut Limoniter, ctx: &Context, wanted: &str, events: Vec<egui::Event>) -> Option<egui::Pos2> {
    fn walk(shape: &egui::Shape, wanted: &str, out: &mut Option<egui::Pos2>) {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == wanted => *out = Some(t.pos + t.galley.rect.center().to_vec2()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, wanted, out)),
            _ => {}
        }
    }
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 3000.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
    let mut out = None;
    for clipped in &output.shapes {
        walk(&clipped.shape, wanted, &mut out);
    }
    out
}

#[test]
fn typing_into_a_tag_of_an_mp3_that_opened_read_only_never_brings_up_the_read_only_box() {
    let (mut app, ctx, _) = app_with_mp3();
    let at = app.active;
    assert!(app.docs[at].fragile.is_some() && app.docs[at].hex.read_only, "an MP3 opens read-only for its bytes");
    let field = where_drawn(&mut app, &ctx, "Bells", Vec::new()).expect("the title's box is drawn");
    let click = |pressed| egui::Event::PointerButton { pos: field, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    where_drawn(&mut app, &ctx, "", vec![egui::Event::PointerMoved(field), click(true)]);
    where_drawn(&mut app, &ctx, "", vec![click(false)]);
    let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    // Typed, then Enter, then more typed: 0.22.0's hex view took the keys back after Enter and refused them.
    for event in [egui::Event::Text("!".into()), key(egui::Key::Enter), egui::Event::Text("?".into()), key(egui::Key::Backspace)] {
        where_drawn(&mut app, &ctx, "", vec![event]);
        assert!(matches!(app.dialog, crate::app::Dialog::None), "no read-only box");
    }
    assert!(crate::sound_tags::read(&app.docs[at].hex.bytes()).unwrap().get(Std::Title).contains('!'), "the tag took what was typed");
    // Clicking the bytes still gives them the keys, and typing there still says why it can't.
    let bytes_at = egui::pos2(200.0, 200.0);
    let press = |pressed| egui::Event::PointerButton { pos: bytes_at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    where_drawn(&mut app, &ctx, "", vec![egui::Event::PointerMoved(bytes_at), press(true)]);
    where_drawn(&mut app, &ctx, "", vec![press(false)]);
    where_drawn(&mut app, &ctx, "", vec![egui::Event::Text("a".into())]);
    where_drawn(&mut app, &ctx, "", Vec::new());
    assert!(matches!(app.dialog, crate::app::Dialog::FragileReadOnly { .. }), "typed into the bytes themselves");
}

/// One frame of the tags editor on its own, with these events, AccessKit on.
fn tags_frame(ctx: &Context, tags: &mut Tags, state: &mut TagsUi, events: Vec<egui::Event>) -> (egui::FullOutput, bool) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 1200.0))), events, ..Default::default() };
    let mut changed = false;
    let mut output = ctx.run_ui(input, |ui| changed = tags_ui::show(ui, tags, state, true, true).changed);
    output.textures_delta.clear();
    (output, changed)
}

#[test]
fn scale_to_500_makes_a_big_picture_a_500_pixel_jpeg_and_says_how_much_smaller_it_is() {
    use crate::access::tests::{find, listing, nodes};
    use egui::accesskit::Role;
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut tags = Tags::empty(Container::Mp3);
    tags.pictures.push(Picture::from_bytes(3, crate::cover_art::tests::png_of(1500, 1500)).unwrap());
    let mut state = TagsUi::default();
    tags_frame(&ctx, &mut tags, &mut state, Vec::new());
    let (output, _) = tags_frame(&ctx, &mut tags, &mut state, Vec::new());
    let found = nodes(&output);
    let button = find(&found, Role::Button, "Scale to 500 px").unwrap_or_else(|| panic!("{}", listing(&found)));
    assert!(!button.is_disabled());
    let b = button.bounds().unwrap();
    let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let mut changed = false;
    for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
        changed |= tags_frame(&ctx, &mut tags, &mut state, events).1;
    }
    assert!(changed);
    let p = &tags.pictures[0];
    assert!(p.is_jpeg() && p.media_type == "image/jpeg");
    assert_eq!((p.kind, p.size()), (3, Some((500, 500))));
    assert!(state.note.starts_with("Scaled to 500 \u{D7} 500: "), "{}", state.note);
    // Done once, the button has nothing more to do.
    let (output, _) = tags_frame(&ctx, &mut tags, &mut state, Vec::new());
    let found = nodes(&output);
    assert!(find(&found, Role::Button, "Scale to 500 px").is_some_and(|n| n.is_disabled()), "{}", listing(&found));
}

/// Typing into an empty field (the album, here) keeps the keys there: the first letter makes the field, and the box
/// mustn't lose the focus to it (it did in 0.23's previews, so only the first letter went in).
#[test]
fn typing_into_an_empty_album_keeps_the_focus_for_every_letter() {
    let (mut app, ctx, _) = app_with_mp3();
    let at = app.active;
    assert!(crate::sound_tags::read(&app.docs[at].hex.bytes()).unwrap().get(Std::Album).is_empty());
    let label = where_drawn(&mut app, &ctx, "Album", Vec::new()).expect("the album's row is drawn");
    let field = egui::pos2(label.x + 200.0, label.y);
    let click = |pressed| egui::Event::PointerButton { pos: field, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    where_drawn(&mut app, &ctx, "", vec![egui::Event::PointerMoved(field), click(true)]);
    where_drawn(&mut app, &ctx, "", vec![click(false)]);
    for letter in ["B", "e", "s", "t"] {
        where_drawn(&mut app, &ctx, "", vec![egui::Event::Text(letter.into())]);
        where_drawn(&mut app, &ctx, "", Vec::new());
    }
    assert_eq!(crate::sound_tags::read(&app.docs[at].hex.bytes()).unwrap().get(Std::Album), "Best", "every letter went in");
}

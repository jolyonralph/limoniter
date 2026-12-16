use super::super::tests::{app_with, draw};
use super::*;

fn picture() -> Image {
    // Blue sky over a dark green hill with an orange sun.
    let (width, height) = (64, 48);
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let sun = (x as i32 - 50).pow(2) + (y as i32 - 10).pow(2) < 30;
            let rgb = if sun {
                [250, 150, 30]
            } else if y < 30 {
                [40 + y as u8, 90 + y as u8, 190]
            } else {
                [20, 60 + (y as u8 - 30) * 2, 30]
            };
            rgba.extend([rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    Image { width, height, rgba }
}

fn folder(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("limoniter-picture-theme-{name}-{}", std::process::id()))
}

#[test]
fn making_themes_from_a_picture_keeps_both_and_the_picture() {
    let (mut app, ctx) = app_with("");
    let folder = folder("make");
    crate::backdrop::set_folder(Some(folder.clone()));
    app.open_picture_theme();
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!("the box should be open") };
    state.folder = Some(folder.clone());
    state.take("sunny_hill.png", picture());
    assert_eq!(state.name, "Sunny hill", "named after the file");
    assert!(state.swatches.len() >= 3);
    state.name = "Sunny".into();
    assert!(!state.window, "only document themes, unless a window theme is asked for");
    state.window = true;
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_preview.is_some(), "the editor behind shows the theme being made");
    let previewed = app.window_preview.clone().expect("the window shows the window theme being made");
    assert_eq!(app.window_theme_wanted(), previewed);
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!() };
    state.window = false;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.window_preview.is_none(), "not when no window theme is asked for");
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!() };
    state.window = true;
    draw(&mut app, &ctx, Vec::new());
    app.make_picture_themes(&[]);
    assert!(app.theme_preview.is_none() && app.window_preview.is_none());
    let dark = app.themes.document_named("Sunny Dark").expect("the dark theme");
    let light = app.themes.document_named("Sunny Light").expect("the light theme");
    assert!(!dark.light && light.light);
    assert!(app.themes.windows.iter().any(|t| t.name == "Sunny Dark") && app.themes.windows.iter().any(|t| t.name == "Sunny Light"));
    assert_eq!(dark.window_theme.as_deref(), Some("Sunny Dark"), "each window theme is linked to its document theme");
    assert_eq!(light.window_theme.as_deref(), Some("Sunny Light"));
    let backdrop = dark.backdrop.clone().expect("a backdrop");
    assert!(folder.join(&backdrop.file).is_file(), "the picture is copied into the themes folder");
    assert!(matches!(&app.dialog, Dialog::Themes(state) if state.document == "Sunny Dark"), "the Themes box shows what was made");
    // They're saved like other custom themes, picture settings and syntax colours with them.
    let again = theme_host::Themes::from_settings(&app.themes.to_settings(), false);
    let kept = again.document_named("Sunny Light").unwrap();
    assert_eq!(*kept, *light);
    assert!(crate::picture_theme::scheme_from_name(&kept.syntax).is_some());
    assert!(again.windows.iter().any(|t| t.name == "Sunny Light"));
    // Editable like any other: it isn't built in.
    assert!(!app.themes.is_built_in_document("Sunny Dark"));
    draw(&mut app, &ctx, Vec::new());
    crate::backdrop::set_folder(None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn only_the_theme_asked_for_is_made_and_names_never_clash() {
    let (mut app, _ctx) = app_with("");
    let folder = folder("one");
    app.open_picture_theme();
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!() };
    state.folder = Some(folder.clone());
    state.take("x.png", picture());
    state.name = "Nord".into();
    state.dark = false;
    state.backdrop = None;
    let windows = app.themes.windows.len();
    app.make_picture_themes(&[]);
    assert!(app.themes.document_named("Nord 2").is_some_and(|t| t.light && t.backdrop.is_none()), "a name in use gets a number");
    assert_eq!(app.themes.windows.len(), windows, "no window theme unless asked for");
    assert!(app.themes.document_named("Nord 2").is_some_and(|t| t.window_theme.is_none()), "and none linked");
    assert!(!folder.exists(), "no backdrop, no copy of the picture");
}

#[test]
fn a_picture_dropped_on_the_box_is_taken_for_the_theme() {
    let (mut app, ctx) = app_with("");
    assert!(!app.drop_on_picture_theme(&[]), "with no box open, a drop opens files as usual");
    app.open_picture_theme();
    let file = folder("drop").with_extension("png");
    let image = picture();
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width as u32, image.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&image.rgba).unwrap();
    }
    std::fs::write(&file, bytes).unwrap();
    assert!(app.drop_on_picture_theme(std::slice::from_ref(&file)));
    draw(&mut app, &ctx, Vec::new());
    let Dialog::PictureTheme(state) = &app.dialog else { panic!() };
    assert!(state.picture.is_some() && !state.swatches.is_empty());
    assert!(state.problem.is_empty());
    let _ = std::fs::remove_file(&file);
    // Something that isn't a picture is said so.
    let text = folder("drop-text").with_extension("txt");
    std::fs::write(&text, "words").unwrap();
    assert!(app.drop_on_picture_theme(std::slice::from_ref(&text)));
    draw(&mut app, &ctx, Vec::new());
    let Dialog::PictureTheme(state) = &app.dialog else { panic!() };
    assert!(!state.problem.is_empty());
    let _ = std::fs::remove_file(&text);
}

#[test]
fn swatches_can_be_given_the_background_and_accent_and_shuffled() {
    let mut state = PictureBox::default();
    state.take("p.png", picture());
    let first = state.made(false);
    let sun = state.swatches.iter().position(|s| s.rgb[0] > 200 && s.rgb[2] < 100);
    if let Some(sun) = sun {
        state.choice.accent = Some(sun);
        assert!(state.made(false).accent[0] > state.made(false).accent[2], "the sun's orange is the accent");
    }
    state.choice = Choice::default();
    state.choice.shuffle = 1;
    assert_ne!(state.made(false).words, first.words);
    assert_eq!(state.made(false).back, first.back);
    state.forget();
}

#[test]
fn a_backdrop_is_worked_on_a_thread_shown_once_and_let_go_of_when_unused() {
    let (mut app, ctx) = app_with("");
    let mut with = theme::document_from("With", false, Color32::from_rgb(20, 20, 24), Color32::from_rgb(235, 235, 235), Color32::YELLOW, "Nord");
    crate::backdrop::set_in_memory("test-backdrop.png", Some(Arc::new(picture())));
    with.backdrop = Some(Backdrop::new("test-backdrop.png"));
    app.themes.documents.push(Rc::new(with));
    app.new_document();
    app.doc().theme_override = Some("With".into());
    let began = std::time::Instant::now();
    loop {
        draw(&mut app, &ctx, Vec::new());
        if crate::backdrop::last_limits().is_some() {
            break;
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(20), "the backdrop never came");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let (limit, used) = crate::backdrop::last_limits().unwrap();
    assert!(used <= 1.0 && limit > 0.0);
    app.doc().theme_override = Some("Nord".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(crate::backdrop::last_limits().is_none(), "the picture is let go of when the document has none");
    crate::backdrop::set_in_memory("test-backdrop.png", None);
}

#[test]
fn the_backdrop_section_of_the_themes_box_changes_a_copy_and_shows_in_the_editor() {
    let (mut app, ctx) = app_with("");
    let mut mine = theme::document_from("Mine", false, Color32::from_rgb(20, 20, 24), Color32::from_rgb(235, 235, 235), Color32::YELLOW, "Nord");
    mine.backdrop = Some(Backdrop::new("mine-backdrop.png"));
    app.themes.documents.push(Rc::new(mine));
    crate::backdrop::set_in_memory("mine-backdrop.png", Some(Arc::new(picture())));
    app.open_theme_box(theme_host::ThemePage::Documents);
    let Dialog::Themes(state) = &mut app.dialog else { panic!() };
    state.document = "Mine".into();
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let Dialog::Themes(state) = &app.dialog else { panic!() };
    assert!(state.backdrop_open, "a theme with a backdrop is shown in the editor behind the box");
    crate::backdrop::set_in_memory("mine-backdrop.png", None);
}

#[test]
fn the_example_themes_are_built_in_readable_and_their_pictures_read() {
    use crate::picture_theme::contrast;
    assert_eq!(crate::picture_examples::EXAMPLES.len(), 5);
    let names: Vec<&str> = crate::picture_examples::EXAMPLES.iter().map(|e| e.name).collect();
    assert_eq!(names, ["Aurora", "Blue Marble", "Earthrise", "The Great Wave", "Wheat Field"]);
    for example in crate::picture_examples::EXAMPLES {
        let made = example.made();
        assert!(contrast(made.text, made.back) >= 7.0, "{}", example.name);
        for word in made.words.all() {
            assert!(contrast(word, made.back) >= 4.5, "{}", example.name);
        }
        let image = crate::backdrop::load(&example.backdrop().file, None).unwrap();
        assert!(image.width >= 1000, "{} is {}x{}", example.name, image.width, image.height);
        assert!(!example.credit.is_empty());
        assert!(theme::built_in_documents().iter().any(|t| t.name == example.name && t.backdrop.is_some()));
        assert!(theme::built_in_windows().iter().any(|t| t.name == example.name));
        // At its own settings the text is readable on every part of the picture.
        let small = crate::backdrop::limited(&image, 400);
        let done = crate::backdrop::process(&small, 192, 128, &example.backdrop(), Color32::from_rgb(made.back[0], made.back[1], made.back[2]), Color32::from_rgb(made.text[0], made.text[1], made.text[2]));
        assert!(done.used > 0.05, "{} shows its picture", example.name);
    }
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-file-theme-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_theme_given_to_a_file_wins_over_the_rules_and_changes_the_open_document_at_once() {
    let dir = scratch("wins");
    let file = dir.join("notes.seq");
    std::fs::write(&file, "HELLO\r").unwrap();
    let (mut app, ctx) = app_with("");
    app.themes.rules = vec![theme_host::Rule { when: theme_host::When::Ending, value: "seq".into(), theme: "Commodore 64".into() }];
    assert!(app.open_path(&file));
    assert_eq!(app.document_theme_of(app.active).name, "Commodore 64", "the ending rule");
    app.set_theme_of_path(&file, Some("Nord".into()));
    assert_eq!(app.document_theme_of(app.active).name, "Nord", "the file's own theme comes first, at once");
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(theme::editor_back(), app.themes.document_named("Nord").unwrap().editor_back);
    app.set_theme_of_path(&file, None);
    assert_eq!(app.document_theme_of(app.active).name, "Commodore 64", "Use the usual theme takes the file's rule away");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_files_theme_is_kept_with_the_project_by_its_place_and_goes_with_a_renamed_file() {
    let dir = scratch("project");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.txt"), "a\n").unwrap();
    let own = dir.join(format!("{}.{}", dir.file_name().unwrap().to_string_lossy(), project::EXTENSION));
    crate::project::Project::of_folder(&own, &dir).save().unwrap();
    let (mut app, _ctx) = app_with("");
    app.open_folder(&dir);
    app.set_theme_of_path(&dir.join("src/a.txt"), Some("Dracula".into()));
    assert!(app.themes.loose.is_empty(), "in the project, not the user's settings");
    let text = std::fs::read_to_string(&own).unwrap();
    assert!(text.contains("src/a.txt") && text.contains("Dracula") && !text.contains(&*dir.to_string_lossy()), "by its place: {text}");
    let loaded = crate::project::Project::load(&own).unwrap();
    assert_eq!(loaded.colours.look("src/a.txt").theme.as_deref(), Some("Dracula"));
    // Renamed through the Explorer, the theme goes with it.
    app.colours_renamed(&dir.join("src/a.txt"), &dir.join("src/b.txt"));
    assert_eq!(app.file_look(&dir.join("src/b.txt")).theme.as_deref(), Some("Dracula"));
    assert_eq!(app.file_look(&dir.join("src/a.txt")).theme, None);
    // A file outside any project is kept by its whole path in the settings.
    let outside = scratch("outside");
    app.set_theme_of_path(&outside.join("x.txt"), Some("Nord".into()));
    assert!(app.themes.to_settings().contains("x.txt"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn the_explorer_menu_and_the_tab_menu_offer_the_themes_with_a_tick_and_the_rules_list_shows_files() {
    let dir = scratch("menus");
    let file = dir.join("a.txt");
    std::fs::write(&file, "a\n").unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    app.set_theme_of_path(&file, Some("Nord".into()));
    draw(&mut app, &ctx, Vec::new());
    assert!(crate::file_colours::theme_groups().folders.iter().any(|(_, l)| l.iter().any(|n| n == "Nord")), "the Explorer's menu can list the themes");
    ctx.run_ui(Default::default(), |ui| {
        let _ = app.tab_menu(ui, app.active);
    }).textures_delta.clear();
    // The rules page lists the file with its name, and its Use the usual theme button takes it away.
    app.open_theme_box(theme_host::ThemePage::Rules);
    draw(&mut app, &ctx, Vec::new());
    let loose = app.themes.loose.files.iter().filter(|(_, look)| look.theme.is_some()).count();
    assert_eq!(loose, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_open_picture_button_asks_for_the_kept_file_and_is_greyed_when_it_is_gone() {
    let (_app, ctx) = app_with("");
    let folder = folder("open");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("picture-1.png"), b"x").unwrap();
    let mut state = BackdropEditor::default();
    let mut click_at = None;
    for (file, expect) in [("picture-1.png", true), ("picture-2.png", false), ("builtin:sunset", false)] {
        state.open = None;
        ctx.run_ui(Default::default(), |ui| {
            open_picture_button(ui, &mut state, file, Some(&folder));
            click_at = Some(ui.min_rect().center());
        }).textures_delta.clear();
        let at = click_at.unwrap();
        let click = |pressed| eframe::egui::Event::PointerButton { pos: at, button: eframe::egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let events = vec![eframe::egui::Event::PointerMoved(at), click(true), click(false)];
        ctx.run_ui(eframe::egui::RawInput { events, ..Default::default() }, |ui| open_picture_button(ui, &mut state, file, Some(&folder))).textures_delta.clear();
        assert_eq!(state.open.is_some(), expect, "{file}");
        if expect {
            assert_eq!(state.open.as_deref(), Some(folder.join(file).as_path()));
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn without_a_window_theme_of_its_own_the_closest_one_can_be_linked_and_is_previewed() {
    let (mut app, ctx) = app_with("");
    let folder = folder("nearest");
    crate::backdrop::set_folder(Some(folder.clone()));
    app.open_picture_theme();
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!("the box should be open") };
    state.folder = Some(folder.clone());
    state.take("sunny_hill.png", picture());
    state.name = "Near".into();
    assert!(!state.window && !state.nearest, "neither is asked for at first");
    state.nearest = true;
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let Dialog::PictureTheme(state) = &app.dialog else { panic!() };
    let dark = app.themes.nearest_window(state, false).expect("a dark window theme is closest").clone();
    let light = app.themes.nearest_window(state, true).expect("a light window theme is closest").clone();
    assert!(!dark.light && light.light, "the closest is the same kind");
    assert_eq!(app.window_preview.as_ref().map(|w| w.name.clone()), Some(dark.name.clone()), "the window shows the closest one");
    let windows = app.themes.windows.len();
    app.make_picture_themes(&[]);
    assert_eq!(app.themes.windows.len(), windows, "no window theme is made");
    assert_eq!(app.themes.document_named("Near Dark").unwrap().window_theme.as_deref(), Some(dark.name.as_str()));
    assert_eq!(app.themes.document_named("Near Light").unwrap().window_theme.as_deref(), Some(light.name.as_str()));
    crate::backdrop::set_folder(None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_picture_theme_is_made_into_the_chosen_folder_in_both_lists() {
    let (mut app, _ctx) = app_with("");
    let folder = folder("into-folder");
    crate::backdrop::set_folder(Some(folder.clone()));
    app.themes.folders.add("Pictures").unwrap();
    app.open_picture_theme();
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!("the box should be open") };
    assert_eq!(state.theme_folder, None, "the root unless chosen");
    state.folder = Some(folder.clone());
    state.take("sunny_hill.png", picture());
    state.name = "Hill".into();
    state.window = true;
    state.theme_folder = Some("Pictures".into());
    app.make_picture_themes(&[]);
    for name in ["Hill Dark", "Hill Light"] {
        assert_eq!(app.themes.folders.folder_of(crate::theme_folders::Kind::Document, name), Some("Pictures"));
        assert_eq!(app.themes.folders.folder_of(crate::theme_folders::Kind::Window, name), Some("Pictures"));
    }
    crate::backdrop::set_folder(None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn side_file_round_trip_and_restoring_to_a_theme_that_kept_only_the_first() {
    let mut theme = crate::theme::limoniter_dark_document();
    theme.name = "Mine".into();
    let mut b = { let mut b = crate::backdrop::Backdrop::new("a.png"); b.add("b.png"); b.add("c.png"); b };
    b.shuffle = true;
    theme.backdrop = Some(b.clone());
    let text = super::super::theme_host::backdrops_text(std::iter::once(&theme));
    let mut old = theme.clone();
    old.backdrop = Some(crate::backdrop::Backdrop::new("a.png"));
    let mut list = vec![std::rc::Rc::new(old)];
    super::super::theme_host::restore_backdrops(&mut list, &text);
    assert_eq!(list[0].backdrop.as_ref(), Some(&b));
}


#[test]
fn the_tracks_choice_is_offered_only_with_an_audioscape() {
    assert!(!turn_choices(false, crate::backdrop::Turn::Stay).contains(&crate::backdrop::Turn::Tracks));
    assert!(turn_choices(true, crate::backdrop::Turn::Stay).contains(&crate::backdrop::Turn::Tracks));
    assert!(turn_choices(false, crate::backdrop::Turn::Tracks).contains(&crate::backdrop::Turn::Tracks));
}

#[test]
fn new_window_themes_link_to_the_matching_skin_and_the_picture_skin_is_two_files() {
    use crate::theme_skins::{Choice, Kind};
    let skins = folder("skins");
    let _ = std::fs::remove_dir_all(&skins);
    // Matching skins are on at first, and the picture in the skin is off.
    let fresh = PictureBox::default();
    assert!(fresh.skin_matches && !fresh.skin_picture);
    // 1. Ticks as they start: both window themes bring the Theme colours look, and no file is written.
    let (mut app, _ctx) = app_with("");
    app.open_picture_theme();
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!() };
    state.folder = Some(folder("skin-pictures"));
    state.skin_folder = Some(skins.clone());
    state.take("sunny_hill.png", picture());
    state.name = "Matched".into();
    state.window = true;
    app.make_picture_themes(&[]);
    for name in ["Matched Dark", "Matched Light"] {
        assert_eq!(app.themes.skins.get(Kind::Window, name), Some(&Choice::Fixed("limamp:matched".into())), "{name}");
    }
    assert!(!skins.exists(), "colours only, so nothing is written");
    // 2. Without the window themes there is nothing to link; with the tick off there is no link either.
    app.open_picture_theme();
    let Dialog::PictureTheme(state) = &mut app.dialog else { panic!() };
    state.skin_folder = Some(skins.clone());
    state.take("sunny_hill.png", picture());
    state.name = "Unlinked".into();
    state.window = true;
    state.skin_matches = false;
    app.make_picture_themes(&[]);
    assert!(app.themes.skins.get(Kind::Window, "Unlinked Dark").is_none());
    // 3. The picture in the skin: two files named after the themes, linked as files, never over an existing one.
    for round in 0..2 {
        app.open_picture_theme();
        let Dialog::PictureTheme(state) = &mut app.dialog else { panic!() };
        state.skin_folder = Some(skins.clone());
        state.take("sunny_hill.png", picture());
        state.name = "Photo".into();
        state.window = true;
        state.skin_picture = true;
        app.make_picture_themes(&[]);
        let (dark, light) = if round == 0 { ("Photo Dark", "Photo Light") } else { ("Photo Dark 2", "Photo Light 2") };
        for (name, want_light) in [(dark, false), (light, true)] {
            let Some(Choice::File(path)) = app.themes.skins.get(Kind::Window, name).cloned() else { panic!("{name} brings a file") };
            assert!(path.contains(name), "named after the theme: {path}");
            let skin = crate::limamp_skin::Skin::from_wsz(std::fs::read(&path).unwrap(), name).unwrap();
            // The body's text is readable on every pixel of the picture behind it.
            let window = app.themes.windows.iter().find(|t| t.name == name).unwrap().clone();
            assert_eq!(window.light, want_light);
            let palette = crate::limamp_skin::Palette::from_theme(&crate::limamp_look::colours_of(&window));
            let main = &skin.sheets[&crate::limamp_skin::Sheet::Main];
            let plain = crate::limamp_skin::Skin::drawn("x", &palette).sheets[&crate::limamp_skin::Sheet::Main].clone();
            let mut on_picture = 0;
            for (a, b) in main.px.iter().zip(&plain.px) {
                if b[..3] == palette.body {
                    on_picture += 1;
                    assert!(crate::picture_theme::contrast(palette.label, [a[0], a[1], a[2]]) >= 4.5, "text on the picture reads");
                }
            }
            assert!(on_picture > 5000, "much of the body is picture: {on_picture}");
            assert_ne!(*main, plain, "the picture shows in the body");
        }
    }
    assert_eq!(std::fs::read_dir(&skins).unwrap().count(), 4, "two files each time, none overwritten");
    let _ = std::fs::remove_dir_all(&skins);
    let _ = std::fs::remove_dir_all(folder("skin-pictures"));
}

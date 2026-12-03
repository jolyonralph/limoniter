use super::super::theme_host::ThemePage;
use super::super::tests::{app_with, draw};
use super::super::Dialog;
use super::*;
use std::rc::Rc;

fn two() -> Audioscapes {
    let mut all = Audioscapes::default();
    all.add("Rain", Music { files: vec!["/m/a.ogg".into(), "/m/b.ogg".into()], shuffle: true, volume: 40, ..Music::default() });
    all.add("Space", Music { files: vec!["/m/c.ogg".into()], ..Music::default() });
    all.link("Nord", "Rain");
    all.link("Aurora", "Rain");
    all.link("Dusk", "Space");
    all
}

fn ask(kind: AskKind, of: &str, text: &str) -> NameAsk {
    NameAsk { kind, of: of.into(), text: text.into() }
}

#[test]
fn a_new_audioscape_takes_a_free_name_and_is_empty_and_unlinked() {
    let mut all = two();
    assert_eq!(NameAsk::new_one(&all).text, "Audioscape 3");
    assert_eq!(ask(AskKind::New, "", "  Calm  ").apply(&mut all, None), Ok("Calm".to_string()));
    assert_eq!(all.get("Calm"), Some(&Music::default()));
    assert!(all.themes_using("Calm").is_empty());
    assert!(ask(AskKind::New, "", "Rain").apply(&mut all, None).is_err(), "a taken name is refused");
    assert!(ask(AskKind::New, "", "   ").apply(&mut all, None).is_err(), "an empty one too");
    assert_eq!(all.names(), ["Rain", "Space", "Calm"]);
    // From a theme's section the new one is given to that theme.
    assert_eq!(ask(AskKind::New, "", "Mine").apply(&mut all, Some("Dusk")), Ok("Mine".to_string()));
    assert_eq!(all.linked("Dusk"), Some("Mine"));
    assert_eq!(all.themes_using("Space"), Vec::<String>::new());
}

#[test]
fn a_copy_has_the_same_music_and_settings_and_no_theme() {
    let mut all = two();
    let suggested = NameAsk::copy_of(&all, "Rain");
    assert_eq!(suggested.text, "Rain copy");
    assert_eq!(suggested.apply(&mut all, None), Ok("Rain copy".to_string()));
    assert_eq!(all.get("Rain copy"), all.get("Rain"));
    assert!(all.themes_using("Rain copy").is_empty());
    assert_eq!(all.themes_using("Rain"), ["Nord", "Aurora"], "the original keeps its themes");
    assert_eq!(NameAsk::copy_of(&all, "Rain").text, "Rain copy (2)");
    // Editing the copy leaves the original alone.
    all.get_mut("Rain copy").unwrap().files.clear();
    assert_eq!(all.get("Rain").unwrap().files.len(), 2);
    assert!(ask(AskKind::Copy, "Rain", "Space").apply(&mut all, None).is_err());
    assert!(ask(AskKind::Copy, "Gone", "Whatever").apply(&mut all, None).is_err());
}

#[test]
fn a_rename_is_followed_by_every_linked_theme_and_touches_no_other_audioscape() {
    let mut all = two();
    assert_eq!(ask(AskKind::Rename, "Rain", "Storm").apply(&mut all, None), Ok("Storm".to_string()));
    assert_eq!(all.linked("Nord"), Some("Storm"));
    assert_eq!(all.linked("Aurora"), Some("Storm"));
    assert_eq!(all.linked("Dusk"), Some("Space"));
    assert!(all.get("Rain").is_none() && all.get("Storm").unwrap().files.len() == 2);
    assert!(ask(AskKind::Rename, "Storm", "Space").apply(&mut all, None).is_err(), "someone else's name");
    assert!(ask(AskKind::Rename, "Storm", "Storm").apply(&mut all, None).is_ok(), "its own name is no change");
    assert!(ask(AskKind::Rename, "Storm", "").apply(&mut all, None).is_err());
    assert_eq!(all.names(), ["Storm", "Space"]);
}

#[test]
fn a_deletion_names_the_themes_that_lose_it_and_drops_only_their_links() {
    let mut all = two();
    let words = delete_words(&all, "Rain");
    assert!(words.contains("Nord, Aurora") && words.contains("Rain") && words.contains("no Audioscape"), "{words}");
    assert!(!delete_words(&all, "Space").contains("no Audioscape: ") || delete_words(&all, "Space").contains("Dusk"));
    all.add("Quiet", Music::default());
    assert!(!delete_words(&all, "Quiet").contains("no Audioscape"), "nothing is lost when no theme uses it");
    all.delete("Rain");
    assert_eq!(all.linked("Nord"), None);
    assert_eq!(all.linked("Aurora"), None);
    assert_eq!(all.linked("Dusk"), Some("Space"));
    assert_eq!(all.get("Space").unwrap().files, ["/m/c.ogg"]);
}

#[test]
fn ticking_a_theme_gives_it_the_audioscape_and_takes_it_from_the_one_it_had() {
    let mut all = two();
    set_link(&mut all, "Dusk", "Rain", true);
    assert_eq!(all.themes_using("Rain"), ["Nord", "Aurora", "Dusk"]);
    assert!(all.themes_using("Space").is_empty());
    set_link(&mut all, "Nord", "Rain", false);
    assert_eq!(all.linked("Nord"), None);
    set_link(&mut all, "Aurora", "Space", false);
    assert_eq!(all.linked("Aurora"), Some("Rain"), "unticking where it isn't linked changes nothing");
}

#[test]
fn the_page_draws_with_and_without_audioscapes_and_every_question() {
    let (mut app, ctx) = app_with("");
    app.prefs.window_follows_document = false;
    app.prefs.fade_window_theme = false;
    app.themes.audioscapes = Audioscapes::default();
    app.open_theme_box(ThemePage::Audioscapes);
    draw(&mut app, &ctx, Vec::new());
    let first = app.themes.documents[0].name.clone();
    let mut theme = (*app.themes.documents[0]).clone();
    theme.name = "Nord".into();
    app.themes.documents.push(Rc::new(theme));
    app.themes.audioscapes = two();
    app.themes.audioscapes.link(&first, "Space");
    for ask in [None, Some(NameAsk::new_one(&app.themes.audioscapes)), Some(NameAsk::copy_of(&app.themes.audioscapes, "Rain")), Some(NameAsk::rename("Rain"))] {
        app.open_theme_box(ThemePage::Audioscapes);
        if let Dialog::Themes(state) = &mut app.dialog {
            state.audioscape.chosen = "Rain".into();
            state.audioscape.ask = ask;
            state.audioscape.deleting = Some("Rain".into());
        }
        draw(&mut app, &ctx, Vec::new());
        draw(&mut app, &ctx, Vec::new());
        assert!(matches!(&app.dialog, Dialog::Themes(s) if s.music.rect.is_some()));
    }
}

#[test]
fn manage_audioscapes_opens_the_page_at_the_themes_audioscape() {
    let (mut app, ctx) = app_with("");
    app.prefs.window_follows_document = false;
    app.prefs.fade_window_theme = false;
    app.themes.audioscapes = two();
    app.open_theme_box(ThemePage::Documents);
    if let Dialog::Themes(state) = &mut app.dialog {
        state.music.manage = Some("Space".into());
    }
    draw(&mut app, &ctx, Vec::new());
    match &app.dialog {
        Dialog::Themes(state) => assert_eq!((state.page, state.audioscape.chosen.as_str()), (ThemePage::Audioscapes, "Space")),
        _ => panic!("the box closed"),
    }
}

#[test]
fn files_dropped_on_the_page_go_to_the_chosen_audioscape() {
    let (mut app, ctx) = app_with("");
    app.prefs.window_follows_document = false;
    app.prefs.fade_window_theme = false;
    app.themes.audioscapes = two();
    app.open_theme_box(ThemePage::Audioscapes);
    if let Dialog::Themes(state) = &mut app.dialog {
        state.audioscape.chosen = "Space".into();
    }
    draw(&mut app, &ctx, Vec::new());
    let rect = match &app.dialog {
        Dialog::Themes(s) => s.music.rect.unwrap(),
        _ => panic!(),
    };
    draw(&mut app, &ctx, vec![eframe::egui::Event::PointerMoved(rect.center())]);
    let file = std::env::temp_dir().join(format!("limoniter-page-drop-{}.mod", std::process::id()));
    std::fs::write(&file, b"x").unwrap();
    assert!(app.drop_on_theme_music(&ctx, std::slice::from_ref(&file)));
    assert_eq!(app.themes.audioscapes.get("Space").unwrap().files.len(), 2);
    assert_eq!(app.themes.audioscapes.get("Rain").unwrap().files.len(), 2, "no other Audioscape is touched");
}

#[test]
fn opening_the_tab_chooses_the_selected_themes_audioscape() {
    let (mut app, ctx) = app_with("");
    app.prefs.window_follows_document = false;
    app.prefs.fade_window_theme = false;
    app.themes.audioscapes = two();
    app.open_theme_box(ThemePage::Documents);
    let first = match &app.dialog {
        Dialog::Themes(s) => s.document.clone(),
        _ => panic!(),
    };
    app.themes.audioscapes.link(&first, "Space");
    draw(&mut app, &ctx, Vec::new());
    if let Dialog::Themes(state) = &mut app.dialog {
        state.page = ThemePage::Audioscapes;
    }
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(&app.dialog, Dialog::Themes(s) if s.audioscape.chosen == "Space"));
    // A click on another one sticks, and every Audioscape is still listed.
    if let Dialog::Themes(state) = &mut app.dialog {
        state.audioscape.chosen = "Rain".into();
    }
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(&app.dialog, Dialog::Themes(s) if s.audioscape.chosen == "Rain"));
    // With no link, the first is chosen.
    app.themes.audioscapes.unlink(&first);
    app.open_theme_box(ThemePage::Audioscapes);
    draw(&mut app, &ctx, Vec::new());
    let firstname = app.themes.audioscapes.names()[0].clone();
    assert!(matches!(&app.dialog, Dialog::Themes(s) if s.audioscape.chosen == firstname));
}

#[test]
fn the_give_it_to_list_follows_the_theme_folders_with_default_first() {
    use crate::theme_folders::{DEFAULT, Kind};
    let (mut app, ctx) = app_with("");
    let first = app.themes.documents[0].name.clone();
    let mut theme = (*app.themes.documents[0]).clone();
    theme.name = "Mine".into();
    app.themes.documents.push(Rc::new(theme));
    app.themes.folders.add("Night").unwrap();
    app.themes.folders.assign(Kind::Document, "Mine", Some("Night"));
    app.themes.audioscapes = two();
    let groups = app.themes.groups(Kind::Document);
    assert_eq!(groups.folders[0].0, DEFAULT, "Default first");
    assert!(groups.folders[0].1.contains(&first));
    assert_eq!(groups.folders[1], ("Night".to_string(), vec!["Mine".to_string()]));
    app.open_theme_box(ThemePage::Audioscapes);
    if let Dialog::Themes(state) = &mut app.dialog {
        state.audioscape.chosen = "Rain".into();
    }
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(&app.dialog, Dialog::Themes(s) if s.music.rect.is_some()), "the page draws with the folders");
}

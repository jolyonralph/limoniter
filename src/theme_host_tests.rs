use super::super::tests::{app_with, draw};
use super::*;

fn open_named(app: &mut Limoniter, name: &str, text: &str) {
    let dir = std::env::temp_dir().join(format!("limoniter-themes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, text).unwrap();
    assert!(app.open_path(&file));
}

#[test]
fn each_document_gets_the_theme_its_rules_give_it() {
    let (mut app, ctx) = app_with("");
    app.prefs.window_follows_document = false;
    app.prefs.fade_window_theme = false;
    app.themes.document = "Nord".into();
    app.themes.rules = vec![Rule::new(When::Ending, ".seq, PRG", "Commodore 64"), Rule::new(When::Language, "rust", "Monokai"), Rule::new(When::Hex, "", "Green screen")];
    open_named(&mut app, "notes.txt", "plain words\n");
    assert_eq!(app.themes.document_for(&app.docs[app.active]).name, "Nord", "no rule fits, so the usual theme");
    open_named(&mut app, "game.seq", "HELLO\r");
    assert_eq!(app.themes.document_for(&app.docs[app.active]).name, "Commodore 64", "endings are matched without dots or case");
    // Languages are known once the grammars have loaded and the document has been drawn.
    crate::highlight::start_loading(ctx.clone());
    let began = std::time::Instant::now();
    while crate::highlight::engine().is_none() {
        assert!(began.elapsed() < std::time::Duration::from_secs(60), "the grammars never loaded");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    open_named(&mut app, "main.rs", "fn main() {}\n");
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.themes.document_for(&app.docs[app.active]).name, "Monokai");
    app.doc().hex_mode = true;
    assert_eq!(app.themes.document_for(&app.docs[app.active]).name, "Green screen", "hex view has no language, so the hex rule fits");
    app.doc().hex_mode = false;
    // A theme chosen for one document comes before every rule.
    app.doc().theme_override = Some("Dracula".into());
    assert_eq!(app.themes.document_for(&app.docs[app.active]).name, "Dracula");
    // Drawing sets the theme of the document in front, and leaves the window's alone.
    app.themes.window = "Paper".into();
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(theme::editor_back(), app.themes.document_named("Dracula").unwrap().editor_back);
    assert_eq!(theme::window(), app.themes.window_theme().window);
    assert!(theme::is_light() && !theme::document_is_light());
}

#[test]
fn character_sets_pick_their_machines_theme_as_suggested() {
    let (mut app, _ctx) = app_with("");
    assert_eq!(app.themes.rules, suggested_rules(), "a first run has the suggested rules");
    app.new_document();
    for (id, theme) in [("petscii-c64", "Commodore 64"), ("screen-vic20", "Commodore 64"), ("atascii", "Atari 8-bit"), ("zx81", "ZX Spectrum"), ("teletext-de", "BBC Micro and teletext"), ("bbc-mode7", "BBC Micro and teletext"), ("amiga-text", "Amiga Workbench"), ("cp437", "Limoniter Light")] {
        app.doc().text.format.charset = crate::charset::known(id);
        assert_eq!(app.themes.document_for(&app.docs[app.active]).name, theme, "{id}");
    }
}

#[test]
fn themes_and_rules_are_kept_with_the_settings() {
    let (mut app, _ctx) = app_with("");
    let mut mine = theme::document_from("Mine", false, Color32::from_rgb(1, 2, 3), Color32::WHITE, Color32::YELLOW, "Nord");
    mine.caret = Color32::RED;
    app.themes.documents.push(Rc::new(mine.clone()));
    app.themes.windows.push(Rc::new(theme::window_from("My window", true, Color32::WHITE, Color32::BLACK, Color32::BLUE)));
    app.themes.window = "My window".into();
    app.themes.document = "Mine".into();
    app.themes.rules = vec![Rule::new(When::CharacterSet, "ebcdic", "Green screen")];
    let (again, _) = app_with(&app.current_settings());
    assert_eq!(again.themes.window, "My window");
    assert_eq!(again.themes.document, "Mine");
    assert_eq!(*again.themes.document_named("Mine").unwrap(), mine);
    assert_eq!(again.themes.rules, app.themes.rules);
    // No rules, once chosen, stays no rules.
    app.themes.rules.clear();
    let (again, _) = app_with(&app.current_settings());
    assert!(again.themes.rules.is_empty());
    // Someone who chose dark before there were themes keeps it.
    let (old, _) = app_with("theme=dark\n");
    assert_eq!((old.themes.window.as_str(), old.themes.document.as_str()), ("Limoniter Dark", "Limoniter Dark"));
}

#[test]
fn the_themes_box_draws_every_page_and_every_theme() {
    let (mut app, ctx) = app_with("");
    app.prefs.window_follows_document = false;
    app.prefs.fade_window_theme = false;
    app.doc().text.type_text("some text\nmore");
    for page in [ThemePage::Documents, ThemePage::Window, ThemePage::Rules, ThemePage::Audioscapes] {
        app.open_theme_box(page);
        draw(&mut app, &ctx, Vec::new());
        assert!(matches!(app.dialog, Dialog::Themes(_)));
    }
    // Every theme in use, window and document, draws the window and every menu.
    let windows: Vec<String> = app.themes.windows.iter().map(|t| t.name.clone()).collect();
    let documents: Vec<String> = app.themes.documents.iter().map(|t| t.name.clone()).collect();
    app.close_dialog();
    for (window, document) in windows.iter().zip(documents.iter().cycle()) {
        app.themes.window.clone_from(window);
        app.themes.document.clone_from(document);
        for menu in 0..menus::MENUS.len() {
            app.shown_menu = Some((menu, true));
            draw(&mut app, &ctx, Vec::new());
        }
        assert_eq!(theme::window(), app.themes.window_theme().window);
    }
}

/// The window colours as drawn, and the person's own choice, with the app at a given time in seconds.
fn shown_at(app: &mut Limoniter, ctx: &Context, now: f64) -> Rc<WindowTheme> {
    app.apply_themes_at(ctx, now);
    theme::window_theme()
}

/// An app with two documents, the first in a theme that goes with the Graphite window and the second in one that
/// goes with Paper, and the usual window theme Nord.
fn two_partnered_documents() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.themes.window = "Nord".into();
    app.documents_named_for_test();
    (app, ctx)
}

impl Limoniter {
    fn documents_named_for_test(&mut self) {
        self.new_document();
        self.docs[0].theme_override = Some("Dracula".into());
        self.docs[1].theme_override = Some("GitHub Light".into());
        self.active = 0;
    }
}

#[test]
fn a_document_theme_keeps_its_partner_and_so_do_picture_themes_and_built_ins() {
    let mut mine = theme::document_from("Mine", false, Color32::from_rgb(1, 2, 3), Color32::WHITE, Color32::YELLOW, "Nord");
    assert_eq!(mine.window_theme, None);
    assert!(!mine.to_text().contains("window_theme"));
    mine.window_theme = Some("Workbench".into());
    assert_eq!(DocumentTheme::from_text(&mine.to_text()).unwrap(), mine);
    let (mut app, _ctx) = app_with("");
    app.themes.documents.push(Rc::new(mine.clone()));
    let (again, _) = app_with(&app.current_settings());
    assert_eq!(again.themes.document_named("Mine").unwrap().window_theme.as_deref(), Some("Workbench"));
    for example in crate::picture_examples::EXAMPLES {
        let (window, document) = example.themes();
        assert_eq!(document.window_theme.as_deref(), Some(window.name.as_str()), "{}", example.name);
    }
    // Every built-in partner is a window theme that exists.
    let windows: Vec<String> = theme::built_in_windows().into_iter().map(|t| t.name).collect();
    for document in theme::built_in_documents() {
        if let Some(partner) = &document.window_theme {
            assert!(windows.contains(partner), "{}: {partner}", document.name);
        }
    }
    let limoniter = |name: &str| theme::built_in_documents().into_iter().find(|t| t.name == name).unwrap().window_theme;
    assert_eq!(limoniter("Limoniter Dark").as_deref(), Some("Limoniter Dark"));
    assert_eq!(limoniter("Green screen"), None);
}

#[test]
fn switching_tabs_changes_the_window_shown_and_not_the_one_chosen() {
    let (mut app, ctx) = two_partnered_documents();
    assert!(app.prefs.window_follows_document, "on unless it's turned off");
    let graphite = app.themes.windows.iter().find(|t| t.name == "Graphite").unwrap().clone();
    let paper = app.themes.windows.iter().find(|t| t.name == "Paper").unwrap().clone();
    assert_eq!(*shown_at(&mut app, &ctx, 0.0), *graphite);
    assert_eq!(app.themes.window, "Nord", "the choice stays");
    app.prefs.fade_window_theme = false;
    app.active = 1;
    assert_eq!(*shown_at(&mut app, &ctx, 1.0), *paper);
    assert_eq!(app.themes.window, "Nord");
    assert!(app.current_settings().contains("window_theme=Nord\n"));
    assert!(app.current_settings().contains("theme=dark\n"), "the choice's lightness is what's kept, not what's shown");
    // A document theme with no partner brings the chosen one back.
    app.docs[1].theme_override = Some("Green screen".into());
    assert_eq!(shown_at(&mut app, &ctx, 2.0).name, "Nord");
    // A partner that's been deleted is the same as none.
    if let Some(dracula) = app.themes.documents.iter_mut().find(|t| t.name == "Dracula") {
        Rc::make_mut(dracula).window_theme = Some("Gone".into());
    }
    app.active = 0;
    assert_eq!(shown_at(&mut app, &ctx, 3.0).name, "Nord");
}

#[test]
fn with_the_switch_off_the_window_stays_as_chosen() {
    let (mut app, ctx) = two_partnered_documents();
    app.prefs.window_follows_document = false;
    app.prefs.fade_window_theme = false;
    assert_eq!(shown_at(&mut app, &ctx, 0.0).name, "Nord");
    app.active = 1;
    assert_eq!(shown_at(&mut app, &ctx, 1.0).name, "Nord");
    assert!(!app.window_fade.running());
}

#[test]
fn the_window_fades_over_a_third_of_a_second_and_not_when_nothing_changes() {
    let (mut app, ctx) = two_partnered_documents();
    let graphite = app.themes.windows.iter().find(|t| t.name == "Graphite").unwrap().clone();
    let paper = app.themes.windows.iter().find(|t| t.name == "Paper").unwrap().clone();
    shown_at(&mut app, &ctx, 0.0);
    // Staying put starts nothing, however long it goes on, and a panel taking the focus changes nothing.
    for now in [1.0, 2.0, 3.0] {
        assert_eq!(*shown_at(&mut app, &ctx, now), *graphite);
        assert!(!app.window_fade.running());
    }
    app.active = 1;
    assert_eq!(*shown_at(&mut app, &ctx, 10.0), *graphite, "time 0 of the fade");
    assert!(app.window_fade.running());
    let half = shown_at(&mut app, &ctx, 10.0 + theme_fade::SECONDS / 2.0);
    assert_eq!(half.window, theme_fade::mix(graphite.window, paper.window, 0.5));
    assert_eq!(theme::window(), half.window, "what's drawn with is the mixture");
    // Switching again part way starts from the colours on show.
    app.active = 0;
    let back = shown_at(&mut app, &ctx, 10.0 + theme_fade::SECONDS / 2.0);
    assert_eq!(back.window, half.window, "no jump");
    let end = shown_at(&mut app, &ctx, 10.0 + theme_fade::SECONDS * 3.0);
    assert_eq!(*end, *graphite);
    assert!(!app.window_fade.running());
    // Two tabs in the same theme don't fade.
    app.docs[1].theme_override = Some("Dracula".into());
    app.active = 1;
    shown_at(&mut app, &ctx, 20.0);
    assert!(!app.window_fade.running());
}

#[test]
fn backdrops_come_back_after_an_older_limoniter_drops_them() {
    let mut theme = crate::theme::limoniter_dark_document();
    theme.name = "Sea".into();
    let mut backdrop = crate::backdrop::Backdrop::new("picture-0123456789abcdef.png");
    backdrop.strength = 42;
    backdrop.follows_file = true;
    theme.backdrop = Some(backdrop.clone());
    let text = backdrops_text(std::iter::once(&theme));
    // What 0.18 wrote back: the same theme without its backdrop.
    let mut other = theme.clone();
    other.name = "Plain".into();
    other.backdrop = None;
    let mut lost = theme.clone();
    lost.backdrop = None;
    let mut themes = vec![Rc::new(lost), Rc::new(other)];
    restore_backdrops(&mut themes, &text);
    assert_eq!(themes[0].backdrop, Some(backdrop));
    assert_eq!(themes[1].backdrop, None, "only the theme the backdrop was written for");
    // A backdrop the settings still have isn't replaced.
    let mut changed = theme.clone();
    changed.backdrop.as_mut().unwrap().strength = 7;
    let mut themes = vec![Rc::new(changed)];
    restore_backdrops(&mut themes, &text);
    assert_eq!(themes[0].backdrop.as_ref().unwrap().strength, 7);
}

#[test]
fn lines_a_newer_limoniter_wrote_are_kept() {
    let mut text = crate::theme::limoniter_dark_document().to_text();
    text += "sparkle = lots\n";
    let theme = DocumentTheme::from_text(&text).unwrap();
    assert!(theme.to_text().contains("sparkle = lots\n"));
    let again = DocumentTheme::from_text(&theme.to_text()).unwrap();
    assert_eq!(again.kept, theme.kept);
    assert!(!crate::theme::limoniter_dark_document().to_text().contains("kept"));
}

fn app_with_two_own_themes() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    for name in ["Mine", "Other"] {
        app.themes.documents.push(Rc::new(theme::document_from(name, false, Color32::BLACK, Color32::WHITE, Color32::YELLOW, "Nord")));
        app.themes.windows.push(Rc::new(theme::window_from(name, false, Color32::BLACK, Color32::WHITE, Color32::BLUE)));
    }
    (app, ctx)
}

#[test]
fn built_in_themes_are_in_default_and_cannot_be_moved() {
    let (mut app, _ctx) = app_with_two_own_themes();
    app.themes.folders.add("Mine too").unwrap();
    assert!(!app.themes.move_theme(Kind::Document, "Nord", Some("Mine too")));
    assert!(!app.themes.move_theme(Kind::Window, "Limoniter Dark", None));
    let groups = app.themes.groups(Kind::Document);
    assert_eq!(groups.folders[0].0, "Default");
    assert!(groups.folders[0].1.iter().any(|n| n == "Nord"));
    assert_eq!(groups.root, vec!["Mine".to_string(), "Other".to_string()]);
}

#[test]
fn folders_are_shared_and_a_pair_moves_together_and_deleting_a_folder_keeps_themes() {
    let (mut app, _ctx) = app_with_two_own_themes();
    app.themes.folders.add("Work").unwrap();
    // Moving through the menu's request and through a drop is the same request.
    let mut state = ThemeBox::default();
    assert!(folder_ask(&mut app.themes, &mut state, Kind::Document, super::super::theme_folders_host::ListAsk::Move("Mine".into(), Some("Work".into()))));
    assert_eq!(app.themes.groups(Kind::Document).folders[1].1, vec!["Mine".to_string()]);
    assert_eq!(app.themes.groups(Kind::Window).folders[1].1, vec!["Mine".to_string()], "the window theme of the same name went too");
    assert_eq!(app.themes.groups(Kind::Window).root, vec!["Other".to_string()]);
    // Moving the window theme back moves the document theme.
    assert!(app.themes.move_theme(Kind::Window, "Mine", None));
    assert_eq!(app.themes.groups(Kind::Document).root.len(), 2);
    app.themes.move_theme(Kind::Window, "Mine", Some("Work"));
    // Renaming a folder renames it in both lists; deleting puts the themes at the root.
    app.themes.folders.rename("Work", "Play").unwrap();
    assert_eq!(app.themes.groups(Kind::Window).folders[1].0, "Play");
    app.themes.folders.delete("Play");
    assert_eq!(app.themes.groups(Kind::Document).root.len(), 2);
    assert_eq!(app.themes.groups(Kind::Window).root.len(), 2);
    assert!(app.themes.document_named("Mine").is_some(), "no theme is deleted");
}

#[test]
fn a_new_copy_goes_into_the_selected_folder() {
    let (mut app, _ctx) = app_with_two_own_themes();
    app.themes.folders.add("Work").unwrap();
    assert_eq!(app.themes.target_folder(Kind::Document, Some("Work"), "Nord"), Some("Work".to_string()));
    app.themes.move_theme(Kind::Document, "Mine", Some("Work"));
    assert_eq!(app.themes.target_folder(Kind::Document, None, "Mine"), Some("Work".to_string()));
    assert_eq!(app.themes.target_folder(Kind::Document, None, "Nord"), None, "a built-in's copy goes to the root");
}

#[test]
fn folders_round_trip_through_the_settings_even_empty_and_old_settings_have_none() {
    let (mut app, _ctx) = app_with_two_own_themes();
    app.themes.folders.add("Empty").unwrap();
    app.themes.folders.add("Work").unwrap();
    app.themes.move_theme(Kind::Document, "Mine", Some("Work"));
    let settings = app.themes.to_settings();
    // The themes themselves are still in the same lines an older Limoniter reads.
    assert_eq!(settings.matches("custom_theme=").count(), 4);
    let again = Themes::from_settings(&settings, false);
    assert!(again.folders.exists("Empty") && again.folders.exists("Work"));
    assert_eq!(again.folders.folder_of(Kind::Document, "Mine"), Some("Work"));
    assert_eq!(again.folders.folder_of(Kind::Window, "Mine"), Some("Work"));
    // Settings from before folders put everything at the root.
    let without: String = settings.lines().filter(|l| !l.starts_with("theme_folder") && !l.starts_with("theme_in=")).map(|l| format!("{l}\n")).collect();
    let old = Themes::from_settings(&without, false);
    assert!(old.folders.names().is_empty());
    assert_eq!(old.groups(Kind::Document).root.len(), 2);
}

#[test]
fn the_themes_box_and_the_menus_draw_with_folders() {
    let (mut app, ctx) = app_with_two_own_themes();
    app.themes.folders.add("Work").unwrap();
    app.themes.move_theme(Kind::Document, "Mine", Some("Work"));
    for page in [ThemePage::Documents, ThemePage::Window, ThemePage::Rules] {
        app.open_theme_box(page);
        draw(&mut app, &ctx, Vec::new());
    }
    ctx.run_ui(Default::default(), |ui| {
        let groups = app.themes.groups(Kind::Document);
        let mut seen = Vec::new();
        crate::theme_folders::grouped_menu(ui, &groups, |_, name| seen.push(name.to_string()));
        assert_eq!(seen, vec!["Other".to_string()], "the root themes are listed in the menu itself; the others sit in submenus");
    }).textures_delta.clear();
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(crate::file_colours::theme_groups().folders[1], ("Work".to_string(), vec!["Mine".to_string()]));
}

#[test]
fn the_side_file_for_old_settings_brings_panel_backdrops_and_gradients_back() {
    let mut theme = crate::theme::document_from("Mine", false, Color32::BLACK, Color32::WHITE, Color32::YELLOW, "Nord");
    theme.panels.agents = Some(crate::panel_pictures::Picture { file: "gradient:linear,90,#102030@0,#405060@100".into(), strength: 33 });
    // With a backdrop for the editor too, and with none.
    let text = backdrops_text(std::iter::once(&theme));
    assert!(text.contains("theme = Mine") && text.contains("panel_backdrop_agents"));
    let mut themes = vec![Rc::new(crate::theme::document_from("Mine", false, Color32::BLACK, Color32::WHITE, Color32::YELLOW, "Nord"))];
    restore_backdrops(&mut themes, &text);
    assert_eq!(themes[0].panels, theme.panels);
    assert!(themes[0].backdrop.is_none());
    theme.backdrop = Some(crate::backdrop::Backdrop::new("gradient:radial,50,50,#000000@0,#ffffff@100"));
    let text = backdrops_text(std::iter::once(&theme));
    let mut themes = vec![Rc::new(crate::theme::document_from("Mine", false, Color32::BLACK, Color32::WHITE, Color32::YELLOW, "Nord"))];
    restore_backdrops(&mut themes, &text);
    assert_eq!(themes[0].panels, theme.panels);
    assert_eq!(themes[0].backdrop, theme.backdrop);
    // One that already has its panels keeps them.
    let mut kept = vec![Rc::new(theme.clone())];
    restore_backdrops(&mut kept, &text);
    assert_eq!(*kept[0], theme);
}

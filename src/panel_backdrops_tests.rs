use super::*;
use crate::theme::{DocumentTheme, document_from};
use eframe::egui::Color32;

const GRADIENT: &str = "gradient:linear,135,#102030@0,#405060@100";

fn theme() -> DocumentTheme {
    document_from("Mine", false, Color32::from_rgb(20, 20, 24), Color32::from_rgb(235, 235, 235), Color32::YELLOW, "Nord")
}

fn picture(file: &str, strength: i32) -> Picture {
    Picture { file: file.to_string(), strength }
}

#[test]
fn a_theme_keeps_its_panel_backdrops_in_its_file() {
    let mut t = theme();
    t.panels.project = Some(picture("a.png", 25));
    t.panels.agents = Some(picture(GRADIENT, 60));
    t.panels.others = Some(picture(SAME_AS_EDITOR, 10));
    let text = t.to_text();
    assert!(text.contains("panel_backdrop_agents = gradient:linear,135"));
    assert!(text.contains("panel_backdrop_project_strength = 25"));
    assert!(!text.contains("panel_backdrop_functions"));
    let back = DocumentTheme::from_text(&text).unwrap();
    assert_eq!(back.panels, t.panels);
    assert_eq!(back, t);
    // The picture and the gradient may both be the editor's too, and a gradient in each place round trips.
    t.backdrop = Some(crate::backdrop::Backdrop::new(GRADIENT));
    let again = DocumentTheme::from_text(&t.to_text()).unwrap();
    assert_eq!(again.backdrop.as_ref().map(|b| b.file.as_str()), Some(GRADIENT));
    assert_eq!(again, t);
}

#[test]
fn a_theme_from_before_has_no_panel_lines_and_reads_as_before() {
    let old = "kind = document\nname = Old\nlight = no\nsyntax = Nord\nbackdrop = a.png\nbackdrop_strength = 30\n";
    let t = DocumentTheme::from_text(old).unwrap();
    assert!(t.panels.is_empty() && t.backdrop.is_some());
    // Written again, a theme with no panel backdrops says nothing about them: its file is what it always was.
    assert!(!t.to_text().contains("panel_backdrop"));
    assert!(!theme().to_text().contains("panel_backdrop"));
    // Out of range strengths are brought in; a missing strength is the usual one; a line with no file is nothing.
    let wild = DocumentTheme::from_text("kind = document\nname = A\npanel_backdrop_project = a.png\npanel_backdrop_project_strength = 900\npanel_backdrop_agents = b.png\npanel_backdrop_functions =\n").unwrap();
    assert_eq!(wild.panels.project.as_ref().map(|p| p.strength), Some(100));
    assert_eq!(wild.panels.agents.as_ref().map(|p| p.strength), Some(40));
    assert!(wild.panels.functions.is_none());
}

#[test]
fn an_older_reader_skips_the_new_lines_and_keeps_them() {
    // What an older Limoniter does with a line it doesn't know is to keep it and write it back: it reads each line as
    // `key = value`, ignores any key that isn't a colour or one it knows, and its `kept` list is written out again.
    // Here that is the same path: a key this one doesn't know (a later one) is kept and written back, and the new keys
    // are plain `key = value` lines that are no colour's name, so the older reader's colour reading never sees them.
    let mut t = theme();
    t.panels.project = Some(picture(GRADIENT, 30));
    t.backdrop = Some(crate::backdrop::Backdrop::new(GRADIENT));
    for line in t.to_text().lines() {
        let (key, value) = line.split_once('=').expect("every line is key = value");
        assert!(!value.trim().is_empty());
        if key.trim().starts_with("panel_backdrop") || key.trim().starts_with("backdrop") {
            assert!(!DocumentTheme::COLOURS.iter().any(|(colour, _, _)| *colour == key.trim()), "{key}");
        }
    }
    let later = format!("{}panel_backdrop_menus = c.png\nbackdrop_future = 7\n", t.to_text());
    let read = DocumentTheme::from_text(&later).unwrap();
    assert!(read.kept.iter().any(|(k, v)| k == "panel_backdrop_menus" && v == "c.png"));
    let written = read.to_text();
    assert!(written.contains("panel_backdrop_menus = c.png"));
    assert_eq!(DocumentTheme::from_text(&written).unwrap().panels, t.panels);
    // The gradient is a name that is no file, so the older way of reading a backdrop (a file in the themes folder)
    // finds nothing and shows none, without an error that stops the theme.
    let folder = std::env::temp_dir().join(format!("limoniter-test-data-gradient-old-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    assert!(!folder.join(GRADIENT).is_file());
    assert!(std::fs::read(folder.join(GRADIENT)).is_err());
    assert!(crate::quantise::read_picture(GRADIENT, b"").is_err());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn each_panel_takes_the_projects_picture_before_the_themes() {
    let mut t = theme();
    t.panels = PanelBackdrops { project: Some(picture("t-project.png", 20)), functions: Some(picture(GRADIENT, 30)), agents: Some(picture("t-agents.png", 40)), others: Some(picture("t-others.png", 50)) };
    // No project: the theme's, panel by panel.
    let r = resolve(None, false, &t);
    assert_eq!(r.project.as_ref().map(|b| (b.file.as_str(), b.strength)), Some(("t-project.png", 20)));
    assert_eq!(r.functions.as_ref().map(|b| b.file.as_str()), Some(GRADIENT));
    assert_eq!(r.agents.as_ref().map(|b| b.file.as_str()), Some("t-agents.png"));
    assert_eq!(r.others.as_ref().map(|b| b.file.as_str()), Some("t-others.png"));
    assert!(r.both.is_none());
    // A project with its own for two of them: those win, and the rest are still the theme's.
    let own = PanelPictures { project: Some(picture("p-project.png", 70)), agents: Some(picture("gradient:radial,50,50,#000000@0,#ffffff@100", 15)), ..Default::default() };
    let r = resolve(Some(&own), false, &t);
    assert_eq!(r.project.as_ref().map(|b| (b.file.as_str(), b.strength)), Some(("p-project.png", 70)));
    assert_eq!(r.functions.as_ref().map(|b| b.file.as_str()), Some(GRADIENT));
    assert!(r.agents.as_ref().unwrap().file.starts_with("gradient:radial"));
    assert_eq!(r.others.as_ref().map(|b| b.file.as_str()), Some("t-others.png"));
    // A project with none takes all of the theme's.
    assert_eq!(resolve(Some(&PanelPictures::default()), false, &t), resolve(None, false, &t));
    // Stacked with one over both: it covers the two; the others stay.
    let both = PanelPictures { one_over_both: true, both: Some(picture("p-both.png", 80)), ..Default::default() };
    let r = resolve(Some(&both), true, &t);
    assert_eq!(r.both.as_ref().map(|b| b.file.as_str()), Some("p-both.png"));
    assert!(r.project.is_none() && r.functions.is_none());
    assert_eq!(r.agents.as_ref().map(|b| b.file.as_str()), Some("t-agents.png"));
    // Not stacked, the one over both isn't used; and with none chosen for it the theme's own show.
    assert!(resolve(Some(&both), false, &t).both.is_none());
    let empty_both = PanelPictures { one_over_both: true, ..Default::default() };
    assert!(resolve(Some(&empty_both), true, &t).project.is_some());
    // A theme with nothing, and a project with nothing, give nothing to draw.
    assert!(resolve(None, false, &theme()).is_empty());
}

#[test]
fn same_as_the_editors_shows_the_editors_backdrop_at_the_panels_strength() {
    let mut t = theme();
    t.panels.agents = Some(picture(SAME_AS_EDITOR, 55));
    // With no backdrop behind the editor there is nothing to share.
    assert!(resolve(None, false, &t).agents.is_none());
    let mut editor = crate::backdrop::Backdrop::new("sky.png");
    editor.strength = 90;
    editor.brightness = -20;
    editor.fit = crate::backdrop::Fit::Tile;
    editor.follows_file = true;
    t.backdrop = Some(editor);
    let b = resolve(None, false, &t).agents.unwrap();
    assert_eq!((b.file.as_str(), b.strength, b.brightness), ("sky.png", 55, -20));
    assert!(b.keep_readable && b.stays_put && !b.follows_file && b.fit == crate::backdrop::Fit::Fill);
    // A project's picture for the panel still wins over it.
    let own = PanelPictures { agents: Some(picture("mine.png", 10)), ..Default::default() };
    assert_eq!(resolve(Some(&own), false, &t).agents.unwrap().file, "mine.png");
}

#[test]
fn a_project_keeps_gradients_and_the_agents_picture_and_reads_one_from_before() {
    let pictures = PanelPictures { project: Some(picture(GRADIENT, 25)), agents: Some(picture("a.png", 35)), ..Default::default() };
    let back = PanelPictures::from_json(Some(&pictures.to_json()));
    assert_eq!(back, pictures);
    // A project written before: no agents, and reads as it did.
    let old = serde_json::json!({ "project": { "file": "a.png", "strength": 55 }, "one_over_both": true });
    let read = PanelPictures::from_json(Some(&old));
    assert!(read.agents.is_none() && read.project.is_some() && read.one_over_both);
    assert_eq!(read.to_json()["project"]["strength"], 55);
    assert!(read.to_json().get("agents").is_none());
}

#[test]
fn the_agents_panel_keeps_its_writing_readable_over_any_backdrop() {
    // The panel's colours are the window's. A pale picture behind pale writing is held back, whichever way it was chosen.
    let back = Color32::from_rgb(30, 30, 36);
    let text = Color32::from_rgb(225, 225, 230);
    let white = crate::quantise::Image { width: 16, height: 16, rgba: (0..16 * 16).flat_map(|_| [255, 255, 255, 255]).collect() };
    let mut t = theme();
    t.panels.agents = Some(picture("white.png", 100));
    let b = resolve(None, false, &t).agents.unwrap();
    assert!(b.keep_readable);
    let done = crate::backdrop::process_picture(&white, &b, back, text);
    assert!(done.limit < 0.5 && done.used <= done.limit + 1e-6);
    let worst = done.rgba.chunks(4).map(|p| crate::picture_theme::contrast_of_luminances(crate::picture_theme::luminance([p[0], p[1], p[2]]), crate::picture_theme::luminance([text.r(), text.g(), text.b()]))).fold(f32::MAX, f32::min);
    assert!(worst >= 4.4, "{worst}");
    // A gradient chosen for it is held to the same rule, at strength 100 too.
    t.panels.agents = Some(picture("gradient:linear,0,#ffffff@0,#f0f0ff@100", 100));
    let g = resolve(None, false, &t).agents.unwrap();
    let done = crate::backdrop::process_picture(&crate::backdrop::load(&g.file, None).unwrap(), &g, back, text);
    let worst = done.rgba.chunks(4).map(|p| crate::picture_theme::contrast_of_luminances(crate::picture_theme::luminance([p[0], p[1], p[2]]), crate::picture_theme::luminance([text.r(), text.g(), text.b()]))).fold(f32::MAX, f32::min);
    assert!(done.used < 0.5 && worst >= 4.3, "{} {worst}", done.used);
}

#[test]
fn a_docks_id_says_which_panel_it_is() {
    assert_eq!(Which::of_dock("project-panel"), Which::Project);
    assert_eq!(Which::of_dock("functions-panel"), Which::Functions);
    assert_eq!(Which::of_dock("agents-panel"), Which::Agents);
    assert_eq!(Which::of_dock("explorer-panel"), Which::Others);
    for which in Which::ALL {
        assert!(PanelBackdrops::knows(&format!("panel_backdrop_{}", which.key())));
    }
    assert!(!PanelBackdrops::knows("panel_backdrop_menus") && !PanelBackdrops::knows("backdrop"));
}

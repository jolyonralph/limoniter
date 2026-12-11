//! Profiles in the window: that every menu, sub-menu, ribbon tab and group, New as group and start page section is
//! classified, what each profile shows of each, a project's own profile, a Custom choice kept and read back, and the
//! welcome showing only on a real first run.

use super::super::tests::{app_with, draw};
use super::*;
use crate::access::tests::{find, listing, nodes};
use crate::profiles::{START_FOLDERS, START_HOW_TO_CODE, START_IMAGES, START_LEARN, START_NEW_AS, START_RECENT, START_TIP};
use eframe::egui::accesskit::Role;

fn classified(part: Part, name: &str) -> bool {
    profiles::classified(part, name).is_some()
}

/// Every menu, sub-menu, ribbon tab and group and New as group there is, as the table names them. The sub-menus
/// are Code's, Retro's and Tools', and the sub-menus inside those.
fn everything_there_is() -> Vec<(Part, String)> {
    let mut all = Vec::new();
    for (title, entries) in menus::MENUS {
        all.push((Part::Menu, title.to_string()));
        if ["Code", "Retro", "Tools"].contains(&title) {
            for entry in entries {
                if let Entry::Sub(label, inner) = entry {
                    all.push((Part::SubMenu, format!("{title}/{label}")));
                    for inside in inner.iter() {
                        if let Entry::Sub(name, _) = inside {
                            all.push((Part::SubMenu, format!("{title}/{label}/{name}")));
                        }
                    }
                }
            }
        }
    }
    let mut tabs: Vec<ribbon_bar::Tab> = ribbon_bar::Tab::FIXED.to_vec();
    tabs.extend(ribbon_bar::Kind::ALL.map(ribbon_bar::Tab::Kind));
    for tab in tabs {
        all.push((Part::RibbonTab, tab.name().to_string()));
        for group in tab.groups() {
            all.push((Part::RibbonGroup, format!("{}/{}", tab.name(), group.name)));
        }
    }
    for group in new_kinds::GROUPS {
        all.push((Part::NewAs, group.to_string()));
    }
    for name in [START_NEW_AS, START_FOLDERS, START_IMAGES, START_LEARN, START_HOW_TO_CODE, START_RECENT, START_TIP] {
        all.push((Part::Start, name.to_string()));
    }
    all
}

#[test]
fn every_menu_group_and_section_is_classified() {
    for (part, name) in everything_there_is() {
        assert!(classified(part, &name), "{part:?} {name} isn't in profiles::ITEMS");
    }
}

#[test]
fn nothing_is_classified_that_isnt_there() {
    let there = everything_there_is();
    for each in profiles::ITEMS {
        assert!(there.iter().any(|(part, name)| *part == each.part && name == each.name), "{:?} {} isn't a menu, group or section", each.part, each.name);
    }
}

#[test]
fn new_as_groups_follow_the_kinds_each_profile_is_for() {
    // The usual kinds of a machine are only in a machine's group, so Modern never has the Amiga's.
    let machines = ["Amiga", "Commodore", "Atari", "ZX Spectrum, ZX80, ZX81 and Jupiter Ace"];
    for name in machines {
        assert!(profiles::profile_shows(Profile::Retro, Part::NewAs, name));
        assert!(!profiles::profile_shows(Profile::Modern, Part::NewAs, name));
        assert!(!profiles::profile_shows(Profile::Writer, Part::NewAs, name));
    }
    assert!(profiles::profile_shows(Profile::Writer, Part::NewAs, "Creative writing"));
    assert!(!profiles::profile_shows(Profile::Retro, Part::NewAs, "Creative writing"));
    assert!(profiles::profile_shows(Profile::Modern, Part::NewAs, "Modern languages"));
    // All keeps every one.
    for group in new_kinds::GROUPS {
        assert!(profiles::profile_shows(Profile::All, Part::NewAs, group));
    }
}

#[test]
fn the_menu_bar_has_each_profiles_menus() {
    let (mut app, ctx) = app_with("");
    let bar = |app: &mut Limoniter| {
        draw(app, &ctx, Vec::new());
        draw(app, &ctx, Vec::new());
        app.bar_drawn.clone()
    };
    // All is what everyone has had: every menu.
    assert_eq!(bar(&mut app), menus::MENUS.iter().map(|(title, _)| *title).collect::<Vec<_>>());
    app.profile = State::of(Profile::Modern);
    let modern = bar(&mut app);
    assert!(modern.contains(&"Code") && !modern.contains(&"Retro"), "{modern:?}");
    app.profile = State::of(Profile::Retro);
    let retro = bar(&mut app);
    assert!(retro.contains(&"Code") && retro.contains(&"Retro"), "{retro:?}");
    app.profile = State::of(Profile::Writer);
    let writer = bar(&mut app);
    assert!(!writer.contains(&"Code") && !writer.contains(&"Retro"), "{writer:?}");
    for kept in ["File", "Edit", "Search", "View", "Window", "Help", "Tools"] {
        for shown in [&modern, &retro, &writer] {
            assert!(shown.contains(&kept), "{kept} in {shown:?}");
        }
    }
}

#[test]
fn hiding_a_menu_takes_no_command_away() {
    let (mut app, _ctx) = app_with("");
    let before = menus::every_command().len();
    app.profile = State::of(Profile::Writer);
    assert_eq!(menus::every_command().len(), before);
    // The command box finds an Amiga command, marked as hidden by the profile.
    let found = menus::matching("amiga", menus::every_command());
    assert!(!found.is_empty());
    let retro_ones: Vec<_> = found.iter().filter(|each| each.under.0 == "Retro").collect();
    assert!(!retro_ones.is_empty());
    assert!(app.hidden_by_profile(retro_ones[0].under));
    app.profile = State::of(Profile::Retro);
    assert!(!app.hidden_by_profile(retro_ones[0].under));
    // A sub-menu hidden, in a menu that shows, and one inside a sub-menu that shows.
    app.profile = State::of(Profile::Modern);
    assert!(app.hidden_by_profile(("Tools", "Writing", "Words")));
    assert!(!app.hidden_by_profile(("Tools", "Writing", "Spelling")));
    assert!(!app.hidden_by_profile(("Code", "Developer tools", "")));
    assert!(!app.hidden_by_profile(("File", "", "")));
    app.profile = State::of(Profile::Retro);
    assert!(app.hidden_by_profile(("Code", "Developer tools", "Web")) && !app.hidden_by_profile(("Code", "Developer tools", "")));
    assert!(app.hidden_by_profile(("Code", "Languages", "PHP")));
}

#[test]
fn sub_menus_a_profile_hides_leave_the_menu_tidy() {
    let (mut app, _ctx) = app_with("");
    let count = |app: &Limoniter| app.profile_entries("Code", menus::CODE).len();
    let all = count(&app);
    app.profile = State::of(Profile::Retro);
    let retro = app.profile_entries("Code", menus::CODE);
    assert!(retro.len() < all);
    assert!(!retro.iter().any(|entry| matches!(entry, Entry::Sub("Languages", _))));
    assert!(retro.iter().any(|entry| matches!(entry, Entry::Sub("Developer tools", _))));
    assert!(!matches!(retro.last(), Some(Entry::Line)) && !matches!(retro.first(), Some(Entry::Line)));
    // Inside a sub-menu: Tools, Writing for Modern keeps Spelling and the counts, without Words, Song lyrics and
    // Screenplay, and without a line left at the top.
    app.profile = State::of(Profile::Modern);
    let modern = app.profile_entries("Tools/Writing", menus::WRITING_TOOLS);
    assert!(!modern.iter().any(|entry| matches!(entry, Entry::Sub("Words" | "Song lyrics" | "Screenplay", _))));
    assert!(matches!(modern.first(), Some(Entry::Sub("Spelling", _))));
    assert!(modern.iter().any(|entry| matches!(entry, Entry::Item("Count words", _))));
    app.profile = State::of(Profile::Writer);
    let writer = app.profile_entries("Tools/Writing", menus::WRITING_TOOLS);
    assert!(writer.iter().any(|entry| matches!(entry, Entry::Sub("Words", _))));
    assert_eq!(app.profile_entries("Tools/Music and sound", menus::MUSIC_AND_SOUND).iter().filter(|entry| matches!(entry, Entry::Sub(..))).count(), 2, "LimAmp and Spotify, without the sound editor");
}

/// The menus as drawn, opened out, for a profile: every command drawn, by where it is.
fn drawn_commands(app: &mut Limoniter, ctx: &Context) -> Vec<Command> {
    let mut all = Vec::new();
    for index in 0..menus::MENUS.len() {
        if !app.profile_shows(Part::Menu, menus::MENUS[index].0) {
            continue;
        }
        app.shown_menu = Some((index, true));
        let take = || ctx.data_mut(|d| d.remove_temp::<Vec<ribbon_bar::Drawn>>(ribbon_bar::drawn_key())).unwrap_or_default();
        take();
        draw(app, ctx, Vec::new());
        all.extend(take().into_iter().filter(|seen| !seen.ribbon).map(|seen| seen.command));
    }
    app.shown_menu = None;
    all
}

/// What changed for a profile when the menus were tidied, on purpose: a 0.21 place (or the start of one), the
/// profiles whose menus no longer show it, and those whose menus show it now.
const CHANGED_ON_PURPOSE: &[(&str, &str, &str)] = &[
    // Running on a machine and setting one up are in Retro now, which is the Retro profile's.
    ("File \u{203A} Run on machine", "MW", ""),
    ("File \u{203A} Run on \u{203A} ", "MW", ""),
    ("File \u{203A} Send to device \u{203A} ", "MW", ""),
    ("Help \u{203A} Check for a newer OpticOS ROM", "MW", ""),
    // In Code now, which isn't the Writer's.
    ("Tools \u{203A} Convert a number", "W", ""),
    ("Tools \u{203A} Fingerprint (SHA-256)", "W", ""),
    ("Tools \u{203A} Add a .gitignore\u{2026}", "W", ""),
    ("Tools \u{203A} Add a licence\u{2026}", "W", ""),
    ("View \u{203A} Limoniter command in WSL\u{2026}", "W", ""),
    // The developer's tools are in Code, Developer tools, beside Convert a number, which the Retro profile has.
    ("Tools \u{203A} Developer \u{203A} ", "", "R"),
    // Beside LimAmp and Spotify in Tools, Music and sound, which every profile has.
    ("Tools \u{203A} Music \u{203A} Restore 8-bit samples\u{2026}", "", "W"),
    ("Tools \u{203A} Music \u{203A} Sample library\u{2026}", "", "W"),
];

#[test]
fn each_profile_shows_what_it_showed_before_the_menus_were_tidied() {
    let (mut app, _ctx) = app_with("");
    let now = menus::every_command_in_english();
    let mut wrong = Vec::new();
    for (letter, profile) in [('R', Profile::Retro), ('M', Profile::Modern), ('W', Profile::Writer)] {
        app.profile = State::of(profile);
        for (place, shown_by) in menus::tests::places_0_21() {
            let found = now.iter().find(|found| found.path == menus::place_now(place)).expect("checked in menus_tests");
            let (before, after) = (shown_by.contains(letter), !app.hidden_by_profile(found.under));
            let changed = CHANGED_ON_PURPOSE.iter().find(|(start, _, _)| place == *start || (start.ends_with(' ') && place.starts_with(start)));
            let expected = match changed {
                Some((_, lost, _)) if lost.contains(letter) => false,
                Some((_, _, gained)) if gained.contains(letter) => true,
                _ => before,
            };
            if after != expected {
                wrong.push(format!("{profile:?}: {place} (now {}) was {}, is {}", found.path, if before { "shown" } else { "hidden" }, if after { "shown" } else { "hidden" }));
            }
        }
    }
    assert!(wrong.is_empty(), "{} changed:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_menus_drawn_for_each_profile_are_what_the_profile_shows() {
    let (mut app, ctx) = app_with("");
    let now = menus::every_command_in_english();
    for profile in [Profile::All, Profile::Retro, Profile::Modern, Profile::Writer] {
        app.profile = State::of(profile);
        let drawn = drawn_commands(&mut app, &ctx);
        for found in &now {
            let shown = !app.hidden_by_profile(found.under);
            // A command in two places is drawn if either shows.
            let anywhere = now.iter().any(|other| other.command == found.command && !app.hidden_by_profile(other.under));
            assert_eq!(drawn.contains(&found.command), anywhere, "{profile:?}: {} ({})", found.path, if shown { "shown" } else { "hidden" });
        }
    }
}

#[test]
fn the_ribbon_has_each_profiles_tabs_and_groups() {
    let (mut app, _ctx) = app_with("");
    let names = |app: &Limoniter| app.ribbon_tabs().iter().map(|tab| tab.name()).collect::<Vec<_>>();
    assert_eq!(names(&app), ribbon_bar::Tab::FIXED.map(|tab| tab.name()).to_vec());
    for tab in ribbon_bar::Tab::FIXED {
        assert_eq!(app.ribbon_groups(tab).len(), tab.groups().len());
    }
    app.profile = State::of(Profile::Modern);
    assert!(!names(&app).contains(&"Retro") && names(&app).contains(&"Code"));
    assert!(app.ribbon_groups(ribbon_bar::Tab::Code).len() == ribbon_bar::Tab::Code.groups().len());
    app.profile = State::of(Profile::Retro);
    assert!(names(&app).contains(&"Retro"));
    assert!(!app.ribbon_groups(ribbon_bar::Tab::Code).iter().any(|group| group.name == "Assistant"));
    app.profile = State::of(Profile::Writer);
    assert!(!names(&app).contains(&"Retro") && !names(&app).contains(&"Code"));
    assert!(names(&app).contains(&"Home") && names(&app).contains(&"Tools"));
    // A tab chosen and then hidden falls back to Home.
    app.ribbon.tab = ribbon_bar::Tab::Retro;
    assert_eq!(app.ribbon_tab(), ribbon_bar::Tab::Home);
    // The Settings group of Tools is never hidden.
    assert!(app.ribbon_groups(ribbon_bar::Tab::Tools).iter().any(|group| group.name == "Settings"));
}

fn start_links(app: &mut Limoniter, ctx: &Context) -> String {
    draw(app, ctx, Vec::new());
    listing(&nodes(&draw(app, ctx, Vec::new())))
}

fn start_page_app() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.close_tab(0);
    ctx.enable_accesskit();
    (app, ctx)
}

#[test]
fn the_start_page_has_each_profiles_sections() {
    let (mut app, ctx) = start_page_app();
    let all = start_links(&mut app, &ctx);
    for name in ["New disk or tape image", "Open a folder", "How To Code", "Spectrum BASIC", "Learn"] {
        assert!(all.contains(name), "{name}: {all}");
    }
    app.profile = State::of(Profile::Modern);
    let modern = start_links(&mut app, &ctx);
    assert!(!modern.contains("New disk or tape image") && !modern.contains("How To Code") && !modern.contains("Spectrum BASIC"), "{modern}");
    assert!(modern.contains("Open a folder") && modern.contains("Rust"), "{modern}");
    app.profile = State::of(Profile::Writer);
    let writer = start_links(&mut app, &ctx);
    assert!(!writer.contains("Open a folder") && !writer.contains("Clone a Git"), "{writer}");
    assert!(writer.contains("Markdown") && writer.contains("Open a file"), "{writer}");
    app.profile = State::of(Profile::Retro);
    let retro = start_links(&mut app, &ctx);
    assert!(retro.contains("New disk or tape image") && retro.contains("Spectrum BASIC"), "{retro}");
}

#[test]
fn a_custom_profile_hides_what_was_unticked_and_the_start_page_follows() {
    let (mut app, ctx) = start_page_app();
    app.profile.set_shown(Part::Start, START_LEARN, false);
    app.profile.set_shown(Part::Start, START_TIP, false);
    let links = start_links(&mut app, &ctx);
    assert!(!links.contains("Getting started") && links.contains("New file"), "{links}");
    let output = nodes(&draw(&mut app, &ctx, Vec::new()));
    assert!(find(&output, Role::Link, "Try it").is_none());
    assert_eq!(app.profile.profile, Profile::Custom);
}

#[test]
fn a_project_names_its_profile_over_the_persons_own() {
    let (mut app, _ctx) = app_with("");
    assert_eq!(app.profile_now(), Profile::All);
    let dir = std::env::temp_dir().join(format!("limoniter-profile-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut project = crate::project::Project::new(&dir.join("book.limproj"));
    project.prefs.profile = Some("writer".into());
    project.save().unwrap();
    // Kept with the project, and read back.
    let read = crate::project::Project::load(&project.path).unwrap();
    assert_eq!(read.prefs.profile.as_deref(), Some("writer"));
    app.project = Some(read);
    assert_eq!(app.profile_now(), Profile::Writer);
    assert!(!app.profile_shows(Part::Menu, "Retro"));
    assert!(app.profile_shows(Part::SubMenu, "Tools/Writing/Words"));
    // The person's own is untouched, and back once the project's closed.
    assert_eq!(app.profile.profile, Profile::All);
    app.project = None;
    assert!(app.profile_shows(Part::Menu, "Retro"));
    // A project can't name Custom, or something unknown.
    let said = crate::project_prefs::Prefs::from_json(Some(&serde_json::json!({"profile": "custom"})));
    assert_eq!(said.profile, None);
    let said = crate::project_prefs::Prefs::from_json(Some(&serde_json::json!({"profile": "nonsense"})));
    assert_eq!(said.profile, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_custom_choice_is_kept_in_its_file_and_read_back() {
    let (mut app, _ctx) = app_with("");
    let dir = std::env::temp_dir().join(format!("limoniter-profile-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join(FILE_NAME);
    app.profile_file = Some(file.clone());
    app.save_profile_if_changed();
    let kept = std::fs::read_to_string(&file).unwrap();
    assert_eq!(State::from_text(&kept), State::default());
    app.profile = State::of(Profile::Modern);
    app.profile.set_shown(Part::Menu, "Retro", true);
    app.profile.set_shown(Part::Start, START_TIP, false);
    app.save_profile_if_changed();
    let back = State::from_text(&std::fs::read_to_string(&file).unwrap());
    assert_eq!(back, app.profile);
    assert_eq!(back.profile, Profile::Custom);
    assert!(back.shows(Part::Menu, "Retro") && !back.shows(Part::Start, START_TIP) && !back.shows(Part::SubMenu, "Tools/Writing/Words"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_welcome_is_only_for_a_real_first_run() {
    let dir = std::env::temp_dir().join(format!("limoniter-profile-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.txt");
    assert!(is_first_run(Some(&settings)), "nothing there yet");
    // An existing user has a settings file.
    std::fs::write(&settings, "ruler=true\n").unwrap();
    assert!(!is_first_run(Some(&settings)));
    // Once a profile is kept, it's not a first run either.
    std::fs::remove_file(&settings).unwrap();
    std::fs::write(dir.join(FILE_NAME), "profile=all\n").unwrap();
    assert!(!is_first_run(Some(&settings)));
    // With nowhere to keep settings it isn't one.
    assert!(!is_first_run(None));
    let _ = std::fs::remove_dir_all(&dir);
    // A test's or a screenshot's app never opens it.
    let (mut app, ctx) = app_with("");
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(matches!(app.dialog, Dialog::None));
}

#[test]
fn the_box_chooses_a_profile_and_the_welcome_offers_coming_from() {
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    app.open_profile_box(true);
    draw(&mut app, &ctx, Vec::new());
    let output = nodes(&draw(&mut app, &ctx, Vec::new()));
    for name in ["All", "Retro", "Modern", "Writer"] {
        assert!(find(&output, Role::RadioButton, name).is_some(), "{name}: {}", listing(&output));
    }
    assert!(find(&output, Role::Button, "Coming from another editor?").is_some(), "{}", listing(&output));
    assert!(find(&output, Role::Button, "Start with this profile").is_some());
    // Choosing and accepting sets the profile.
    if let Dialog::Profile(state) = &mut app.dialog {
        state.state.choose(Profile::Writer);
    }
    app.open_profile_box(false);
    assert!(matches!(&app.dialog, Dialog::Profile(state) if !state.welcome && state.state.profile == Profile::All));
}

#[test]
fn the_ribbons_more_drop_downs_follow_the_profile() {
    let (mut app, _ctx) = app_with("");
    let all = app.ribbon_drop_entries(menus::TOOLS);
    assert_eq!(all.len(), menus::TOOLS.len());
    app.profile = State::of(Profile::Modern);
    let modern = app.ribbon_drop_entries(menus::TOOLS);
    assert!(modern.len() == all.len() && modern.iter().any(|entry| matches!(entry, Entry::Sub("References", _))));
    app.profile = State::of(Profile::Writer);
    let writer = app.ribbon_drop_entries(menus::TOOLS);
    assert!(writer.len() < all.len());
    assert!(!writer.iter().any(|entry| matches!(entry, Entry::Sub("References", _))));
    assert!(!matches!(writer.last(), Some(Entry::Line)) && !matches!(writer.first(), Some(Entry::Line)));
    // The sub-menus inside are left out as the menus leave them out: the drop-down knows which menu it is.
    assert_eq!(app.ribbon_drop_menu(menus::TOOLS), "Tools");
    assert_eq!(app.ribbon_drop_menu(menus::SELECT), "");
    // A list that is not a menu's own is left whole.
    assert_eq!(app.ribbon_drop_entries(menus::SELECT).len(), menus::SELECT.len());
}

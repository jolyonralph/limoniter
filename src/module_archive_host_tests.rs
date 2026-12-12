use super::*;
use crate::module_archive::parse_index;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-modules-host-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_box_with_no_kept_list_asks_nothing_of_the_web_until_told() {
    let dir = temp("none");
    let found = ModuleBox::new("Mine".into(), Some(dir), Some("file:///nowhere/allmods.zip".into()));
    assert!(matches!(found.index, Index::NotAsked));
    assert!(!found.busy());
}

#[test]
fn a_kept_list_is_read_without_the_web_and_searched() {
    let dir = temp("kept");
    std::fs::write(dir.join("modland-index.txt"), "5\tProtracker/Jester/elysium.mod\n6\tFasttracker 2/Skaven/strange plans.xm\n").unwrap();
    let mut found = ModuleBox::new("Mine".into(), Some(dir), None);
    for _ in 0..200 {
        found.poll();
        if matches!(found.index, Index::Ready(_)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    found.query = "skaven".into();
    found.search();
    assert_eq!(found.results, [1]);
}

fn wait(found: &mut ModuleBox) {
    for _ in 0..500 {
        found.poll();
        if !found.busy() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the fetch didn't finish");
}

#[test]
fn adding_a_module_keeps_it_in_the_modules_folder_and_hands_it_over() {
    let dir = temp("add");
    std::fs::write(dir.join("src.mod"), b"M.K. pretend").unwrap();
    let source = format!("file://{}", dir.join("src.mod").display().to_string().replace('\\', "/"));
    let mut found = ModuleBox::with_entries(parse_index("12\tProtracker/Je:ster/elysium.mod\n"), Some(dir.join("modules")));
    found.url = Arc::new(move |_| source.clone());
    found.get(0, false);
    assert!(found.busy());
    wait(&mut found);
    let added = found.take_added();
    assert_eq!(added, [dir.join("modules").join("Je_ster - elysium.mod")]);
    assert_eq!(std::fs::read(&added[0]).unwrap(), b"M.K. pretend");
    assert!(found.take_added().is_empty());
}

#[test]
fn a_failed_fetch_is_a_problem_shown_and_adds_nothing() {
    let dir = temp("fail");
    let mut found = ModuleBox::with_entries(parse_index("12\tProtracker/A/b.mod\n"), Some(dir.join("modules")));
    found.url = Arc::new(|_| "file:///nowhere/at/all.mod".to_string());
    found.get(0, false);
    wait(&mut found);
    assert!(found.take_added().is_empty());
    assert!(found.problems.contains_key(&0));
}

#[test]
fn a_preview_is_kept_out_of_the_modules_folder_and_left_to_be_played() {
    let dir = temp("preview");
    std::fs::write(dir.join("src.mod"), b"M.K. pretend").unwrap();
    let source = format!("file://{}", dir.join("src.mod").display().to_string().replace('\\', "/"));
    let mut found = ModuleBox::with_entries(parse_index("12\tProtracker/A/b.mod\n"), Some(dir.join("modules")));
    found.url = Arc::new(move |_| source.clone());
    found.get(0, true);
    wait(&mut found);
    let path = found.open.take().expect("left to be played");
    assert!(path.starts_with(std::env::temp_dir()) && !path.starts_with(dir.join("modules")));
    assert!(found.take_added().is_empty() && !dir.join("modules").exists());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn opened_from_the_file_menu_it_opens_modules_rather_than_adding_them() {
    let opening = ModuleBox::for_opening(None, Some("http://127.0.0.1:9/none".into()));
    assert!(opening.opening, "Open, not Add");
    assert!(opening.target.is_empty(), "no Audioscape");
    let themes = ModuleBox::new("Space".into(), None, Some("http://127.0.0.1:9/none".into()));
    assert!(!themes.opening);
}

#[test]
fn opening_a_module_from_modland_is_there_whatever_tab_is_in_front() {
    use super::super::Command;
    let (mut app, ctx) = super::super::tests::app_with("");
    assert!(app.can(Command::OpenModuleOnline), "with a text tab in front");
    // A picture in front (not text): the File menu's ways in from elsewhere are all still there.
    app.paint_act(super::super::paint_host::PaintAct::NewSkin);
    super::super::tests::draw(&mut app, &ctx, Vec::new());
    assert!(app.paint_is_skin(app.active));
    for (name, command) in [("Modland", Command::OpenModuleOnline), ("web", Command::OpenUrl), ("audio", Command::OpenFromAudio), ("new image", Command::NewImage), ("open", Command::Open), ("Clambers", Command::Clambers), ("PHP", Command::DebugPhpListen)] {
        assert!(app.can(command), "{name} with a picture in front");
    }
}

#[test]
fn opening_a_module_already_heard_keeps_the_previewed_copy_and_closing_clears_them() {
    let entries = parse_index("5\tProtracker/Jester/elysium.mod\n");
    let entry = entries[0].clone();
    // Fetched for a preview: a whole file in the preview folder.
    let heard = archive::path_of(&preview_folder(), &entry);
    std::fs::create_dir_all(heard.parent().unwrap()).unwrap();
    std::fs::write(&heard, b"M.K. a module heard first").unwrap();
    let keep = temp("kept-preview");
    let mut found = ModuleBox::for_opening(Some(keep.clone()), Some("http://127.0.0.1:9/none".into()));
    found.index = Index::Ready(entries);
    found.get(0, false);
    assert!(!found.busy(), "nothing is fetched again");
    let added = found.take_added();
    assert_eq!(added, [archive::path_of(&keep, &entry)]);
    assert_eq!(std::fs::read(&added[0]).unwrap(), b"M.K. a module heard first");
    // Closing the box clears every preview away.
    clear_previews();
    assert!(!preview_folder().exists());
}

#[test]
fn a_preview_in_the_open_a_module_box_plays_on_until_stopped_or_the_box_closes() {
    use super::super::music_host::{Music, PREVIEW};
    let (mut app, ctx) = super::super::tests::app_with("");
    app.open_module_online_box();
    // As the box's Preview leaves it: a module playing with no tab of its own (silent in a test).
    let frames: Vec<f32> = (0..8000 * 10).flat_map(|i| [(i as f32 * 0.05).sin() * 0.4; 2]).collect();
    app.music = Some(Music::start_silent(PREVIEW, crate::music_export::wav(&frames, 8000), "heard.wav").unwrap());
    for _ in 0..5 {
        super::super::tests::draw(&mut app, &ctx, Vec::new());
    }
    // 0.22.0 stopped it at once: the Audioscape's upkeep knew only the Themes box's previews.
    assert!(app.music.as_ref().is_some_and(|m| m.doc == PREVIEW), "the preview plays on");
    app.close_dialog();
    super::super::tests::draw(&mut app, &ctx, Vec::new());
    assert!(app.music.is_none(), "closing the box stops it");
}

use super::popout_host::Asked;
use super::tests::{app_with, draw, input};
use super::*;
use crate::popout::{Held, Place};
use eframe::egui::{self, Context};

/// A window with `count` tabs, named by number, the last in front.
fn with_tabs(count: usize) -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    for _ in 1..count {
        app.new_document();
    }
    (app, ctx)
}

fn id_of(app: &Limoniter, index: usize) -> u64 {
    app.docs[index].id
}

fn text_of(app: &Limoniter, index: usize) -> String {
    app.docs[index].text.all_lines().concat()
}

fn files(names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let dir = settings::data_folder().unwrap().join(format!("popout-{}", names.join("-")));
    std::fs::create_dir_all(&dir).unwrap();
    let paths = names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            std::fs::write(&path, format!("this is {name}")).unwrap();
            path
        })
        .collect();
    (dir, paths)
}

#[test]
fn a_tab_moved_out_leaves_the_strip_and_goes_in_the_list() {
    let (mut app, ctx) = with_tabs(3);
    let moved = id_of(&app, 1);
    let tabs_before = app.all_tabs().len();
    assert!(app.pop_out_doc(1, Place::default()));
    assert!(app.popouts.holds_doc(moved));
    assert_eq!(app.all_tabs().len(), tabs_before - 1);
    assert!(!app.all_tabs().iter().any(|(i, _)| *i == 1), "not among the tabs");
    assert!(app.side_entries().iter().all(|e| e.doc != 1), "nor in the list at the side");
    assert!(!app.pop_out_doc(1, Place::default()), "not twice");
    // Drawn for a few frames, with its window, nothing changes about it.
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(app.popouts.holds_doc(moved));
    assert_eq!(app.docs.len(), 3, "the file is still open");
}

#[test]
fn the_tab_in_front_moving_out_gives_the_front_to_another() {
    let (mut app, _ctx) = with_tabs(3);
    assert_eq!(app.active, 2);
    app.pop_out_doc(2, Place::default());
    assert_eq!(app.active, 1, "the nearest tab the main window still has");
    assert!(!app.doc_popped(app.active));
}

#[test]
fn the_last_tab_in_the_main_window_stays() {
    let (mut app, _ctx) = with_tabs(2);
    assert!(app.pop_out_doc(0, Place::default()));
    assert!(!app.can_pop_out(1), "the main window keeps one");
    assert!(!app.pop_out_doc(1, Place::default()));
    let (single, _ctx) = with_tabs(1);
    assert!(!single.can_pop_out(0));
}

#[test]
fn putting_it_back_returns_the_tab_to_its_place_and_to_the_front() {
    let (mut app, ctx) = with_tabs(3);
    let moved = id_of(&app, 1);
    app.pop_out_doc(1, Place { position: Some([2000, 30]), ..Place::default() });
    app.put_back_doc(moved);
    assert!(!app.popouts.holds_doc(moved));
    assert_eq!(app.all_tabs().iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1, 2], "its tab is where it was in the order");
    assert_eq!(app.active, 1);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.active, 1);
}

#[test]
fn closing_the_document_closes_its_window() {
    let (mut app, ctx) = with_tabs(3);
    app.pop_out_doc(1, Place::default());
    app.close_tab(1);
    draw(&mut app, &ctx, Vec::new());
    assert!(app.popouts.list.is_empty());
    assert_eq!(app.docs.len(), 2);
}

#[test]
fn choosing_a_tab_that_is_in_a_window_never_makes_it_the_main_windows_front() {
    let (mut app, ctx) = with_tabs(3);
    app.pop_out_doc(1, Place::default());
    app.active = 1;
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.doc_popped(app.active), "{}", app.active);
    assert!(app.popouts.list.len() == 1);
}

#[test]
fn keys_typed_in_a_window_reach_its_document_and_not_the_front_one() {
    let (mut app, ctx) = with_tabs(2);
    let front = app.active;
    let other = 1 - front;
    let moved = id_of(&app, other);
    app.pop_out_doc(other, Place::default());
    assert_eq!(app.active, front);
    let mut asked = Asked::default();
    for events in [Vec::new(), vec![egui::Event::Text("window".into())]] {
        ctx.run_ui(input(events), |ui| app.popout_doc_frame(ui, moved, true, &mut asked)).textures_delta.clear();
    }
    assert_eq!(text_of(&app, other), "window", "typed into the one in the window");
    assert_eq!(text_of(&app, front), "", "and not into the front one");
    assert_eq!(app.active, front, "the main window's own front tab is put back after");
}

#[test]
fn a_command_from_a_windows_keys_is_about_its_own_document() {
    let (mut app, ctx) = with_tabs(2);
    let front = app.active;
    let other = 1 - front;
    let moved = id_of(&app, other);
    app.pop_out_doc(other, Place::default());
    let mut asked = Asked::default();
    ctx.run_ui(input(Vec::new()), |ui| app.popout_doc_frame(ui, moved, true, &mut asked)).textures_delta.clear();
    ctx.run_ui(input(vec![egui::Event::Text("abc".into())]), |ui| app.popout_doc_frame(ui, moved, true, &mut asked)).textures_delta.clear();
    ctx.run_ui(input(vec![egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }]), |ui| app.popout_doc_frame(ui, moved, true, &mut asked)).textures_delta.clear();
    assert!(app.docs[other].text.has_selection(), "Select all in the window selected its text");
    assert!(!app.docs[front].text.has_selection());
}

#[test]
fn the_layout_is_saved_with_the_project_and_asked_for_again_when_it_opens() {
    let (dir, paths) = files(&["a.txt", "b.txt", "c.txt"]);
    let (mut app, ctx) = app_with("");
    for path in &paths {
        app.open_path(path);
    }
    let at = |app: &Limoniter, path: &Path| app.docs.iter().position(|d| d.path.as_deref() == Some(path)).unwrap();
    let place = Place { position: Some([1920, 40]), size: Some([800, 600]), maximised: false, full_screen: true };
    let b = at(&app, &paths[1]);
    assert!(app.pop_out_doc(b, place));
    let kept = app.popouts_kept();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].what, crate::popout::KeptWhat::File(paths[1].clone()));

    let mut project = project::Project::new(&dir.join("layout.limproj"));
    project.popouts = kept.clone();
    project.save().unwrap();
    let again = project::Project::load(&dir.join("layout.limproj")).unwrap();
    assert_eq!(again.popouts, kept, "read back as it was written");

    // A new run with the same files open asks for the same window in the same place.
    let (mut next, _ctx) = app_with("");
    for path in &paths {
        next.open_path(path);
    }
    assert!(next.popouts.list.is_empty());
    next.restore_popouts(&again.popouts);
    let b = at(&next, &paths[1]);
    assert_eq!(next.popouts.list.len(), 1);
    assert_eq!(next.popouts.list[0].held, Held::Doc(next.docs[b].id));
    assert_eq!(next.popouts.list[0].place, place);
    assert!(!next.doc_popped(next.active));
    draw(&mut next, &ctx, Vec::new());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_window_for_a_file_that_is_not_open_is_left_alone() {
    let (mut app, _ctx) = with_tabs(2);
    app.restore_popouts(&[crate::popout::Kept { what: crate::popout::KeptWhat::File(PathBuf::from("/nowhere/x.txt")), place: Place::default() }]);
    assert!(app.popouts.list.is_empty());
}

#[test]
fn where_a_window_is_comes_from_the_desktop_and_is_kept_while_it_is_maximised() {
    let ctx = Context::default();
    let mut raw = input(Vec::new());
    let mut info = egui::ViewportInfo {
        outer_rect: Some(egui::Rect::from_min_size(egui::pos2(1930.4, 41.0), egui::vec2(820.0, 640.0))),
        inner_rect: Some(egui::Rect::from_min_size(egui::pos2(1932.0, 70.0), egui::vec2(800.0, 600.0))),
        ..Default::default()
    };
    raw.viewports.insert(egui::ViewportId::ROOT, info.clone());
    let mut found = Place::default();
    ctx.run_ui(raw, |ui| found = Limoniter::seen_place(ui.ctx(), Place::default())).textures_delta.clear();
    assert_eq!((found.position, found.size), (Some([1930, 41]), Some([800, 600])));
    info.maximized = Some(true);
    info.inner_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(2560.0, 1400.0)));
    let mut raw = input(Vec::new());
    raw.viewports.insert(egui::ViewportId::ROOT, info);
    let mut maximised = Place::default();
    ctx.run_ui(raw, |ui| maximised = Limoniter::seen_place(ui.ctx(), found)).textures_delta.clear();
    assert!(maximised.maximised);
    assert_eq!((maximised.position, maximised.size), (found.position, found.size), "the size it comes back to is kept");
}

#[test]
fn the_terminals_go_to_a_window_and_the_main_window_leaves_them_out() {
    let (mut app, ctx) = with_tabs(1);
    app.new_terminal(None);
    assert!(app.terminal.is_some());
    draw(&mut app, &ctx, Vec::new());
    app.terminal_choice(terminal_kept_host::Choice::OwnWindow);
    assert!(app.popouts.holds(Held::Terminals));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.popouts.holds(Held::Terminals), "still there after a frame with the terminals running");
    assert!(app.terminal_menu_info(app.terminal_number).popped, "its menu then offers to put it back");
    app.terminal_choice(terminal_kept_host::Choice::OwnWindow);
    assert!(!app.popouts.holds(Held::Terminals));
    app.terminal_choice(terminal_kept_host::Choice::OwnWindow);
    // Closing the terminal ends its window.
    app.terminal = None;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.popouts.list.is_empty());
}

#[test]
fn the_terminals_window_is_kept_and_waits_for_the_terminals_to_start() {
    let (mut app, ctx) = with_tabs(1);
    let place = Place { position: Some([100, 100]), size: Some([700, 300]), ..Place::default() };
    app.restore_popouts(&[crate::popout::Kept { what: crate::popout::KeptWhat::Terminals, place }]);
    assert!(app.popouts.list.is_empty(), "nothing yet");
    draw(&mut app, &ctx, Vec::new());
    assert!(app.popouts.list.is_empty(), "no terminals, so no window");
    app.new_terminal(None);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.popouts.list.len(), 1);
    assert_eq!(app.popouts.list[0].place.size, Some([700, 300]));
    assert_eq!(app.popouts_kept().len(), 1);
}

#[test]
fn a_machines_window_ends_with_its_machine_and_the_debugger_goes_with_its_session() {
    let (mut app, ctx) = with_tabs(1);
    let id = app.docs[0].id;
    app.pop_out_panel(Held::Machine(id));
    app.pop_out_panel(Held::Debugger);
    draw(&mut app, &ctx, Vec::new());
    assert!(app.popouts.list.is_empty(), "no machine or debugger is running, so neither has a window");
}

use super::super::tests::{app_with, draw};
use super::*;
use crate::popout::{Held, Place};
use crate::running::{Format, Machine, Runnable};
use eframe::egui::{Event, Key, Modifiers};

/// Two files, the front one with a built-in PC running, its screen having the keyboard.
fn with_a_pc() -> (Limoniter, Context, u64) {
    let (mut app, ctx) = app_with("");
    app.new_document();
    let run = Runnable { machine: Machine::Pc, format: Format::Com, name: "HI.COM".into(), bytes: std::sync::Arc::new(vec![0xEB, 0xFE]) };
    app.start_built_in_pc(run, None, None).unwrap();
    // Nothing a test on another monitor kept.
    app.full_screen_machine.read = true;
    draw(&mut app, &ctx, Vec::new());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("built-in-pc-screen")));
    draw(&mut app, &ctx, Vec::new());
    let doc = app.docs[app.active].id;
    (app, ctx, doc)
}

fn press(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
}

fn monitors(count: usize) -> Vec<Monitor> {
    (0..count).map(|n| Monitor { name: format!("M{n}"), position: [1920 * n as i32, 0], size: [1920, 1080] }).collect()
}

#[test]
fn with_one_monitor_f11_goes_straight_there_and_back() {
    let (mut app, ctx, doc) = with_a_pc();
    app.full_screen_monitors(monitors(1), Some(0));
    draw(&mut app, &ctx, press(Key::F11, Modifiers::NONE));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.machine_full_screen(doc) && !app.choosing_monitor());
    assert!(!app.full_screen, "it's the machine's, and not Limoniter's own window");
    assert!(app.front_machine_popped(), "and the main window leaves it out");
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(app.machine_full_screen(doc), "it stays");
    draw(&mut app, &ctx, press(Key::F11, Modifiers::NONE));
    assert!(!app.machine_full_screen(doc));
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(!app.machine_full_screen(doc) && !app.choosing_monitor() && app.running.sessions.len() == 1, "still running, and not sent back");
}

#[test]
fn f11_isnt_the_machines_while_it_hasnt_the_keyboard() {
    let (mut app, ctx, doc) = with_a_pc();
    ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique("built-in-pc-screen")));
    draw(&mut app, &ctx, press(Key::F11, Modifiers::NONE));
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.machine_full_screen(doc) && !app.choosing_monitor());
}

#[test]
fn with_two_it_asks_which_and_remembers_only_if_told_to() {
    let (mut app, ctx, doc) = with_a_pc();
    app.full_screen_monitors(monitors(2), Some(0));
    let ask = |app: &mut Limoniter| {
        crate::full_screen::ask(&ctx);
        draw(app, &ctx, Vec::new());
        draw(app, &ctx, Vec::new());
    };
    ask(&mut app);
    assert!(app.choosing_monitor() && !app.machine_full_screen(doc));
    draw(&mut app, &ctx, press(Key::Escape, Modifiers::NONE));
    assert!(!app.choosing_monitor() && !app.machine_full_screen(doc), "Esc is no");
    ask(&mut app);
    draw(&mut app, &ctx, press(Key::Num2, Modifiers::NONE));
    assert_eq!(app.full_screen_machine.on.as_ref().unwrap().monitor, 1);
    assert_eq!(app.kept_monitor(), None);
    app.full_screen_machine.on = None;
    ask(&mut app);
    assert!(app.choosing_monitor(), "asked again");
    app.full_screen_machine.remember = true;
    draw(&mut app, &ctx, press(Key::Num2, Modifiers::NONE));
    assert_eq!(app.kept_monitor(), Some(&monitors(2)[1]));
    app.full_screen_machine.on = None;
    ask(&mut app);
    assert!(!app.choosing_monitor() && app.machine_full_screen(doc), "straight there");
    assert_eq!(app.full_screen_machine.on.as_ref().unwrap().monitor, 1);
    // The next run reads it back.
    app.full_screen_machine.kept = None;
    app.full_screen_machine.read = false;
    app.read_kept_monitor();
    assert_eq!(app.kept_monitor(), Some(&monitors(2)[1]));
    // Away from that monitor, it asks, and still remembers it for when it's back.
    app.full_screen_machine.on = None;
    let mut others = monitors(2);
    others[1] = Monitor { name: "Hotel".into(), position: [0, 1080], size: [1280, 720] };
    app.full_screen_monitors(others, Some(0));
    ask(&mut app);
    assert!(app.choosing_monitor() && app.kept_monitor().is_some());
}

#[test]
fn an_unplugged_monitor_gives_the_machine_back() {
    let (mut app, ctx, doc) = with_a_pc();
    app.full_screen_monitors(monitors(3), Some(0));
    app.full_screen_on(doc, 2, egui::ViewportId::ROOT);
    draw(&mut app, &ctx, Vec::new());
    let mut left = monitors(3);
    left.remove(1);
    app.full_screen_monitors(left, Some(0));
    assert_eq!(app.full_screen_machine.on.as_ref().unwrap().monitor, 1, "the same one, now the second");
    app.full_screen_monitors(monitors(1), Some(0));
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.machine_full_screen(doc) && app.running.sessions.len() == 1);
}

#[test]
fn it_ends_with_its_machine_and_comes_back_to_its_own_window() {
    let (mut app, ctx, doc) = with_a_pc();
    app.full_screen_monitors(monitors(1), Some(0));
    app.popouts.add(Held::Machine(doc), Place::default());
    let mut asked = super::super::popout_host::Asked { full_screen: Some(true), ..Default::default() };
    ctx.run_ui(super::super::tests::input(Vec::new()), |ui| app.popout_frame(ui, Held::Machine(doc), false, &mut asked)).textures_delta.clear();
    assert!(asked.full_screen.is_none(), "the window's own button is the machine's full screen");
    draw(&mut app, &ctx, Vec::new());
    assert!(app.machine_full_screen(doc) && app.popouts.holds_machine(doc));
    app.running.sessions.clear();
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.machine_full_screen(doc));
}

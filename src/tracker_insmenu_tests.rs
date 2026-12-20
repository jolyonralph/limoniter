//! The instrument menu in both looks: it opens on a right click on a row of the list, chooses the slot, and lists its
//! items (greyed on an empty slot); Rename types in place; Play is the audition act; the Save all button is there.

use super::*;
use crate::tracker::doc::{Slot, Target};
use egui::{Event, Modifiers, PointerButton, Pos2};

fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<Event>) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn app_with(modern: bool) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.tracker_command(super::super::tracker_host::TrackerCmd::New(Target::Amiga(4)));
    tab(&mut app).prefs.modern = modern;
    {
        let t = tab(&mut app);
        let mut slot = Slot { volume: 64, pan: 128, ..Slot::empty() };
        slot.set_name("Pluck");
        slot.data = (0..300).map(|i| (((i as f64 * 0.2).sin() * 90.0) as i16) << 8).collect();
        t.editor.sample = 2;
        t.editor.load_sample(slot);
        t.editor.sample = 1;
    }
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    settle(&mut app, &ctx);
    (app, ctx)
}

/// Frames until the tab takes the mouse: no dialog, nothing pending, the document not busy. Something started as the
/// app opens can still be finishing after the first frames on a busy machine, and a click then goes nowhere.
fn settle(app: &mut Limoniter, ctx: &Context) {
    let open = |app: &Limoniter| (app.script.is_none(), matches!(app.dialog, Dialog::None), app.pending.is_none(), !app.docs[app.active].is_busy(), app.tracker_convert.is_none());
    for _ in 0..400 {
        if open(app) == (true, true, true, true, true) {
            return;
        }
        frame(app, ctx, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("the tab never took the mouse (no script, no dialog, nothing pending, not busy, no convert box): {:?}", open(app));
}

fn tab(app: &mut Limoniter) -> &mut TrackerTab {
    let at = app.active;
    app.docs[at].tracker.as_deref_mut().unwrap()
}

/// Where on screen the list's row `n` is, and the Save all button.
fn spots(app: &mut Limoniter, n: usize) -> (Pos2, Pos2) {
    let t = tab(app);
    let (origin, unit) = t.shot.expect("drawn");
    let at = |r: R, dy: i32| Pos2::new(origin.x + (r.x + r.w / 2) as f32 * unit, origin.y + (r.y + dy) as f32 * unit);
    if t.prefs.modern {
        let g = t.geo.as_ref().expect("laid out");
        let parts = g.panel_parts().expect("the panel is open");
        let first = t.plist_first(parts.list);
        let row = (n - first) as i32 * crate::tracker::geo::ROW_PITCH + 4;
        (at(parts.list, row), at(t.head_save_all_rect(parts.head), 4))
    } else {
        let l = t.layout.as_ref().expect("laid out");
        let list = l.sample_list().expect("a side panel");
        let first = t.list_first(&list);
        let row = (n - first) as i32 * ROW_H + 3;
        (at(list, row), at(TrackerTab::save_all_rect(l).expect("room for it"), 4))
    }
}

fn click(app: &mut Limoniter, ctx: &Context, p: Pos2, button: PointerButton) {
    if std::env::var_os("LIMONITER_TRACE_TRACKER_CLICK").is_some() {
        let t = tab(app);
        eprintln!("click {button:?} at {p:?}: shot {:?}, sample {}, menu {:?}, modern {}", t.shot, t.editor.sample, t.ins_menu, t.prefs.modern);
    }
    frame(app, ctx, vec![Event::PointerMoved(p)]);
    frame(app, ctx, vec![Event::PointerButton { pos: p, button, pressed: true, modifiers: Modifiers::NONE }]);
    frame(app, ctx, vec![Event::PointerButton { pos: p, button, pressed: false, modifiers: Modifiers::NONE }]);
    frame(app, ctx, Vec::new());
}

#[test]
fn a_right_click_on_a_row_chooses_the_slot_and_opens_the_menu_in_both_looks() {
    for modern in [true, false] {
        let (mut app, ctx) = app_with(modern);
        let (row, _) = spots(&mut app, 2);
        click(&mut app, &ctx, row, PointerButton::Secondary);
        assert_eq!((tab(&mut app).editor.sample, tab(&mut app).ins_menu), (2, Some(2)), "modern: {modern}; under the pointer: {:?}", ctx.layer_id_at(row));
        assert!(egui::Popup::is_any_open(&ctx), "the menu is open (modern: {modern})");
        let items = tab(&mut app).ins_menu_items(2);
        assert_eq!(items.len(), 10);
        assert!(items.iter().all(|i| i.2), "every item can be used on a slot with a sample");
        // Another row: the menu moves to it; an empty slot greys what needs a sample.
        let (row5, _) = spots(&mut app, 5);
        // (The first click away only shuts the open menu.)
        click(&mut app, &ctx, row5, PointerButton::Primary);
        assert_eq!(tab(&mut app).ins_menu, None);
        click(&mut app, &ctx, row5, PointerButton::Secondary);
        assert_eq!(tab(&mut app).ins_menu, Some(5));
        let items = tab(&mut app).ins_menu_items(5);
        let on: Vec<InsItem> = items.iter().filter(|i| i.2).map(|i| i.0).collect();
        assert_eq!(on, vec![InsItem::Rename, InsItem::SaveAll, InsItem::Replace, InsItem::LoadFile, InsItem::FromSynth], "modern: {modern}");
    }
}

#[test]
fn rename_types_in_place_and_keeps_its_keys_and_escape_puts_the_name_back() {
    for modern in [true, false] {
        let (mut app, ctx) = app_with(modern);
        let (row, _) = spots(&mut app, 2);
        click(&mut app, &ctx, row, PointerButton::Secondary);
        assert_eq!(tab(&mut app).ins_menu, Some(2), "modern: {modern}; under the pointer: {:?}", ctx.layer_id_at(row));
        tab(&mut app).ins_choose(InsItem::Rename);
        let note_before = tab(&mut app).editor.module.step(0, 0, 0).note;
        frame(&mut app, &ctx, vec![Event::Text("z".into())]);
        // The letter went into the name, not the pattern.
        assert_eq!(tab(&mut app).naming.as_ref().map(|n| n.1.as_str()), Some("Pluckz"));
        assert_eq!(tab(&mut app).editor.module.step(0, 0, 0).note, note_before);
        frame(&mut app, &ctx, vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert!(tab(&mut app).naming.is_none());
        assert_eq!(tab(&mut app).editor.module.slot_name(2), "Pluck", "Esc puts it back");
        tab(&mut app).ins_choose(InsItem::Rename);
        frame(&mut app, &ctx, vec![Event::Text("!".into())]);
        frame(&mut app, &ctx, vec![Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert_eq!(tab(&mut app).editor.module.slot_name(2), "Pluck!", "modern: {modern}");
        assert!(tab(&mut app).editor.undo());
        assert_eq!(tab(&mut app).editor.module.slot_name(2), "Pluck");
        // An empty slot can be named too.
        tab(&mut app).editor.sample = 4;
        tab(&mut app).ins_choose(InsItem::Rename);
        assert!(tab(&mut app).naming.is_some());
    }
}

#[test]
fn the_items_do_what_the_disk_menu_does() {
    let (mut app, _ctx) = app_with(true);
    let t = tab(&mut app);
    t.editor.sample = 2;
    let note = t.ins_own_note();
    assert_eq!(note, 13, "ProTracker's C-2");
    t.acts.clear();
    for (item, act) in [
        (InsItem::Play, Act::Audition(13, 2)),
        (InsItem::SaveOne, Act::Sound(SoundCmd::TrackerToLibrary)),
        (InsItem::SaveAll, Act::Sound(SoundCmd::TrackerAllToLibrary)),
        (InsItem::Edit, Act::Sound(SoundCmd::TrackerEdit)),
        (InsItem::Replace, Act::Sound(SoundCmd::TrackerFromLibrary)),
        (InsItem::LoadFile, Act::LoadSample),
        (InsItem::SaveWav, Act::SaveSampleWav),
        (InsItem::Clear, Act::ClearSample),
    ] {
        t.ins_choose(item);
        assert_eq!(t.acts.pop(), Some(act), "{item:?}");
    }
    // On an empty slot what needs a sample does nothing.
    t.editor.sample = 6;
    t.ins_choose(InsItem::Play);
    t.ins_choose(InsItem::Clear);
    assert!(t.acts.is_empty());
}

#[test]
fn the_save_all_button_is_in_the_panel_of_both_looks_and_asks_for_the_library() {
    for modern in [true, false] {
        let (mut app, ctx) = app_with(modern);
        // A library with a place already (the first use asks before anything else, which has its own tests).
        app.inslib_root = Some(std::env::temp_dir().join(format!("limoniter-insmenu-test-library-{}", std::process::id())));
        // A song with no samples says so; this one has one, so empty the song first.
        tab(&mut app).editor.sample = 2;
        tab(&mut app).editor.clear_sample();
        let (_, button) = spots(&mut app, 2);
        click(&mut app, &ctx, button, PointerButton::Primary);
        assert!(tab(&mut app).said.contains("no samples"), "the click ran Save all (modern: {modern}): {}", tab(&mut app).said);
    }
}

/// Something drawn above the tab for the first time between the button going down and coming up (however small) leaves
/// the tab the same thing to egui, so the click still counts and its menu stays.
#[test]
fn a_right_click_counts_though_something_new_is_drawn_above_the_tab_meanwhile() {
    for modern in [true, false] {
        let (mut app, _) = app_with(modern);
        let ctx = Context::default();
        let draw = |app: &mut Limoniter, above: usize, events: Vec<Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                for _ in 0..above {
                    ui.allocate_rect(egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::ZERO), egui::Sense::hover());
                }
                tab(app).draw(ui, true);
            });
            output.textures_delta.clear();
        };
        for _ in 0..3 {
            draw(&mut app, 0, Vec::new());
        }
        let (row, _) = spots(&mut app, 2);
        let button = |pressed| Event::PointerButton { pos: row, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        draw(&mut app, 0, vec![Event::PointerMoved(row)]);
        draw(&mut app, 0, vec![button(true)]);
        draw(&mut app, 1, vec![button(false)]);
        draw(&mut app, 2, Vec::new());
        draw(&mut app, 0, Vec::new());
        assert_eq!(tab(&mut app).ins_menu, Some(2), "modern: {modern}");
    }
}

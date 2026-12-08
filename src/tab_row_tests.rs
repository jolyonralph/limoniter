use super::tests::{app_with, draw, input};
use super::tabs::{RowState, row_id};
use super::*;
use eframe::egui::{self, Context};

fn with_tabs(settings: &str, count: usize) -> (Limoniter, Context) {
    let (mut app, ctx) = app_with(settings);
    for _ in 1..count {
        app.new_document();
    }
    (app, ctx)
}

fn settle(app: &mut Limoniter, ctx: &Context) {
    for _ in 0..5 {
        draw(app, ctx, Vec::new());
    }
}

fn state(ctx: &Context) -> RowState {
    ctx.data(|d| d.get_temp(row_id().with("state"))).unwrap_or_default()
}

/// How tall the panel holding the tabs is.
fn bar_height(app: &mut Limoniter, ctx: &Context) -> f32 {
    let mut height = 0.0;
    for _ in 0..3 {
        ctx.run_ui(input(Vec::new()), |ui| {
            app.draw_frame(ui);
            height = egui::containers::panel::PanelState::load(ui.ctx(), ui.scope_id().with_salt(egui::IdSalt::new("tabs"))).map_or(0.0, |s| s.size().y);
        }).textures_delta.clear();
    }
    height
}

#[test]
fn forty_tabs_stay_on_one_row_when_the_row_scrolls() {
    let (mut app, ctx) = with_tabs("", 40);
    assert!(app.prefs.tabs_scroll, "on unless turned off");
    let one = bar_height(&mut app, &ctx);
    let (mut few, few_ctx) = with_tabs("", 2);
    let single = bar_height(&mut few, &few_ctx);
    assert!(one > 0.0 && (one - single).abs() < 1.0, "{one} against {single}");
    let row = state(&ctx);
    assert!(row.content > row.visible * 2.0, "the tabs overflow: {row:?}");
}

#[test]
fn forty_tabs_wrap_onto_more_rows_when_the_setting_is_off() {
    let (mut app, ctx) = with_tabs("tabs_scroll=false\n", 40);
    assert!(!app.prefs.tabs_scroll);
    let wrapped = bar_height(&mut app, &ctx);
    let (mut few, few_ctx) = with_tabs("tabs_scroll=false\n", 2);
    let single = bar_height(&mut few, &few_ctx);
    assert!(wrapped > single * 1.5, "{wrapped} against {single}");
}

#[test]
fn the_front_tab_is_scrolled_into_view() {
    let (mut app, ctx) = with_tabs("", 40);
    settle(&mut app, &ctx);
    let row = state(&ctx);
    assert!(row.at_end(), "the last, new, tab is in front, so the row is at its end: {row:?}");
    app.active = 0;
    settle(&mut app, &ctx);
    assert!(state(&ctx).offset < 2.0, "back at the start for the first tab: {:?}", state(&ctx));
    app.active = 20;
    settle(&mut app, &ctx);
    assert_eq!(app.active, 20);
    let row = state(&ctx);
    assert!(row.offset > 50.0 && row.offset < row.most() - 50.0, "the middle tab is somewhere in between: {row:?}");
}

#[test]
fn the_buttons_scroll_the_row_and_grey_at_its_ends() {
    let (mut app, ctx) = with_tabs("", 40);
    app.active = 0;
    settle(&mut app, &ctx);
    let start = state(&ctx);
    assert!(start.at_start() && !start.at_end());
    let buttons: [egui::Rect; 3] = ctx.data(|d| d.get_temp(row_id().with("buttons"))).expect("the buttons are drawn");
    let click = |app: &mut Limoniter, ctx: &Context, at: egui::Pos2| {
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
        draw(app, ctx, vec![egui::Event::PointerMoved(at), press(true)]);
        draw(app, ctx, vec![press(false)]);
        settle(app, ctx);
    };
    click(&mut app, &ctx, buttons[1].center());
    let after = state(&ctx);
    assert!(after.offset > start.offset + 10.0, "› moved the row: {start:?} then {after:?}");
    click(&mut app, &ctx, buttons[0].center());
    let back = state(&ctx);
    assert!(back.offset < after.offset - 10.0, "‹ moved it back: {after:?} then {back:?}");
}

#[test]
fn the_setting_is_kept_in_the_settings_text() {
    let (mut app, _ctx) = app_with("");
    app.prefs.tabs_scroll = false;
    let text = app.current_settings();
    assert!(text.contains("tabs_scroll=false"));
    assert!(!crate::settings::Prefs::from_settings(&text).tabs_scroll);
    app.prefs.tabs_scroll = true;
    assert!(crate::settings::Prefs::from_settings(&app.current_settings()).tabs_scroll);
}

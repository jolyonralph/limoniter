//! The mix as a vertical list on the Auto DJ tab: one song to a line, with the transition between each pair on a slim
//! line of its own, saying what it will do in the mode chosen and why it falls back where it does. A song's line is
//! dragged to put it somewhere else. (A child of `autodj_tab_host`, which holds the tab's other drawing.)

use super::{Ask, AutoDjTab, Look, LookStars, STARS_W, end_mark, fitted, star_picker, tinted, track_response, transition_editor};
use crate::autodj_list;
use crate::autodj_rules::Rules;
use crate::autodj_says::Fate;
use crate::autodj_store::Listen;
use crate::autodj_tab::{Model, Row};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Sense, Ui, pos2, vec2};

/// The height of a song's line, wide and narrow (narrow has a second line for the tempo, key and marks), and of the
/// transition line between two.
const ROW_H: f32 = 30.0;
const ROW_H_NARROW: f32 = 46.0;
const LINK_H: f32 = 22.0;
/// The shortest the list is made, and how close to its edge the pointer scrolls it while a song is dragged.
const LEAST_HEIGHT: f32 = 260.0;
const EDGE: f32 = 28.0;

/// A song being dragged to another place.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drag {
    pub from: usize,
}

/// Why a drag to a place can't be, as the words to show: None when it can.
fn refusal(model: &Model, from: usize, to: usize) -> Option<String> {
    let order: Vec<String> = model.rows.iter().map(|r| r.file.clone()).collect();
    autodj_list::refused(&Rules { ends: model.ends.clone(), wishes: model.wishes.clone(), frozen: 0 }, &order, from, to)
}

/// The tempo of a song's line, with how sure the analysis is ("124 BPM 90%"), or nothing while it isn't known.
pub(super) fn tempo_words(row: &Row) -> String {
    match row.analysis.as_deref().and_then(crate::autodj_beats::Grid::of) {
        Some(g) if g.by_hand => crate::i18n::tf!("{bpm} BPM, by hand", bpm = format!("{:.0}", g.bpm)),
        Some(g) => crate::i18n::tf!("{bpm} BPM {sure}%", bpm = format!("{:.0}", g.bpm), sure = g.bpm_confidence),
        None => String::new(),
    }
}

/// The key of a song's line, with how sure ("8A 70%").
pub(super) fn key_words(row: &Row) -> String {
    let Some(a) = row.analysis.as_deref() else { return String::new() };
    match a.key_overall() {
        Some((k, _)) if a.key_by_hand().is_some() => crate::i18n::tf!("{key}, by hand", key = k.name()),
        Some((k, sure)) => crate::i18n::tf!("{key} {sure}%", key = k.name(), sure = sure),
        None => String::new(),
    }
}

/// What a song's line says of its analysis, and the colour it is in.
fn listen_words(row: &Row, look: Look) -> (String, Color32) {
    match row.listen {
        Listen::Done => (crate::i18n::tr("listened to").to_string(), look.lit),
        Listen::Listening(p) => (crate::i18n::tf!("listening {percent}%", percent = (p * 100.0).round() as u32), look.current),
        Listen::Waiting => (crate::i18n::tr("waiting to be listened to").to_string(), look.dim),
        Listen::Failed => (crate::i18n::tr("couldn't be listened to").to_string(), look.warn),
        Listen::Idle => (crate::i18n::tr("not listened to").to_string(), look.faint),
    }
}

/// The hover for a song's analysis state.
fn listen_hover(row: &Row) -> String {
    match row.listen {
        Listen::Done => crate::i18n::tr("Auto DJ has listened to this song: its tempo, key, loudness and ending are known.").to_string(),
        Listen::Listening(_) => crate::i18n::tr("Auto DJ is listening to this song now.").to_string(),
        Listen::Waiting => crate::i18n::tr("Auto DJ will listen to this song as it listens to the list, the ones playing first.").to_string(),
        Listen::Failed => crate::i18n::tr("Auto DJ couldn't read this song (it may be missing or not a kind of file it can play), so it isn't tried again. Its transitions are plain ones.").to_string(),
        Listen::Idle => crate::i18n::tr("Auto DJ listens to the songs once it is on (any mode but Off).").to_string(),
    }
}

/// The colour of a transition line's words, by what it comes to.
fn link_colour(fate: Fate, hand: bool, look: Look) -> Color32 {
    if hand {
        return look.current;
    }
    match fate {
        Fate::Matched | Fate::Phrase | Fate::Trick => look.lit,
        Fate::Fallback(_) | Fate::NotYet => look.warn,
        _ => look.dim,
    }
}

/// The list, with its own scroll, filling what's left of the tab's height below `used` points of what's above it.
pub(super) fn show(ui: &mut Ui, tab: &mut AutoDjTab, model: &Model, look: Look, wide: bool, used: f32, asks: &mut Vec<Ask>) {
    let height = (tab.rect.height() - used - 16.0).max(LEAST_HEIGHT);
    let scroll_to = (tab.scrolled_for != model.current).then_some(model.current).flatten();
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if escape && tab.drag.take().is_some() {
        ui.ctx().request_repaint();
    }
    let row_h = if wide { ROW_H } else { ROW_H_NARROW };
    let mut middles: Vec<f32> = Vec::with_capacity(model.rows.len());
    let mut tops: Vec<f32> = Vec::with_capacity(model.rows.len() + 1);
    let mut released = false;
    let mut started = None;
    let area = egui::ScrollArea::vertical().id_salt("autodj-mix-list").max_height(height).min_scrolled_height(height).auto_shrink([false, false]);
    let shown = area.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        for (i, row) in model.rows.iter().enumerate() {
            let current = model.current == Some(i);
            let (rect, response) = ui.allocate_exact_size(vec2(width, row_h), Sense::click_and_drag());
            if scroll_to == Some(i) {
                ui.scroll_to_rect(rect.expand2(vec2(0.0, 2.0 * row_h)), None);
            }
            middles.push(rect.center().y);
            tops.push(rect.top());
            let tint = model.swap.as_ref().and_then(|s| s.tint(i).copied());
            let dragging = tab.drag.as_ref().is_some_and(|d| d.from == i);
            song_line(ui.painter_at(rect), rect, i, row, current, dragging, wide, look, tint.as_ref(), &end_mark(model, i));
            let response = track_response(ui, response, model, i, row, tint.as_ref(), asks);
            if response.double_clicked() {
                asks.push(Ask::Play(row.file.clone()));
            }
            if response.drag_started() && model.swap.is_none() {
                started = Some(i);
            }
            if response.drag_stopped() {
                released = true;
            }
            // The state of its analysis answers on its own hover, over the right of the line.
            let state_box = Rect::from_min_max(pos2(rect.right() - 150.0, rect.top()), rect.right_bottom());
            if wide && !response.dragged() && ui.rect_contains_pointer(state_box) && tab.drag.is_none() {
                response.clone().on_hover_text(listen_hover(row));
            }
            if let Some(link) = model.links.get(i) {
                let (rect, response) = ui.allocate_exact_size(vec2(width, LINK_H), Sense::click());
                link_line(ui.painter_at(rect), rect, model, i, link, &response, look);
                // The stars, at the right of the line, to rate it as it's heard.
                if let (Some(plan), true, Some(next)) = (link.plan, link.rateable, model.rows.get(i + 1)) {
                    let place = Rect::from_center_size(pos2(rect.right() - 8.0 - STARS_W / 2.0, rect.center().y), vec2(STARS_W, LINK_H - 6.0));
                    if let Some(stars) = star_picker(ui, place, egui::Id::unique(("autodj-rate", i)), link.rating, LookStars::of(look)) {
                        asks.push(Ask::Rate(row.file.clone(), next.file.clone(), plan, stars));
                    }
                }
                crate::fit::popup_menu_kept_open(&response, |ui| transition_editor(ui, model, i, asks));
            }
        }
        tops.push(ui.cursor().top());
    });
    tab.scrolled_for = model.current;
    tab.row_tops.clone_from(&tops);
    if let Some(i) = started {
        tab.drag = Some(Drag { from: i });
    }
    // The drag: where it would put the song (a line there), the song's name by the pointer, and the scroll when the
    // pointer is at the list's edge.
    // (A picture can hold a drag of its own over a song.)
    if let Some((from, _)) = tab.demo_drag {
        tab.drag = Some(Drag { from });
    }
    let Some(drag) = tab.drag.clone() else { return };
    let view = shown.inner_rect;
    let held = tab.demo_drag.and_then(|(_, over)| tops.get(over).map(|top| pos2(view.center().x, top + row_h / 2.0 + 4.0)));
    let pointer = held.or_else(|| ui.input(|i| i.pointer.latest_pos()));
    if let Some(at) = pointer {
        let slot = autodj_list::slot_at(&middles, at.y);
        let to = autodj_list::lands_at(drag.from, slot);
        let why = refusal(model, drag.from, to);
        let y = tops.get(slot).copied().unwrap_or_else(|| tops.last().copied().unwrap_or(view.top()));
        let inside = view.x_range().contains(at.x) && view.y_range().expand(40.0).contains(at.y);
        if released {
            tab.drag = None;
            if inside && to != drag.from {
                match why {
                    None => asks.push(Ask::Reorder(model.rows[drag.from].file.clone(), to)),
                    Some(note) => asks.push(Ask::Said(note)),
                }
            }
        } else if inside {
            let clip = view.expand2(vec2(0.0, 2.0));
            let painter = ui.painter().with_clip_rect(clip);
            let (colour, noop) = (if why.is_some() { look.warn } else { look.lit }, to == drag.from);
            drop_marker(&painter, view, y.clamp(view.top(), view.bottom()), if noop { look.faint } else { colour });
            if at.y < view.top() + EDGE {
                ui.scroll_with_delta(vec2(0.0, 14.0));
                ui.ctx().request_repaint();
            } else if at.y > view.bottom() - EDGE {
                ui.scroll_with_delta(vec2(0.0, -14.0));
                ui.ctx().request_repaint();
            }
        }
        if tab.drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            ghost(ui, at, &model.rows[drag.from].name(), look);
        }
    } else if released {
        tab.drag = None;
    }
}

/// A line where a dragged song would go, with a tab at each end.
fn drop_marker(painter: &Painter, view: Rect, y: f32, colour: Color32) {
    painter.line_segment([pos2(view.left() + 4.0, y), pos2(view.right() - 4.0, y)], egui::Stroke::new(3.0, colour));
    for x in [view.left() + 4.0, view.right() - 4.0] {
        painter.circle_filled(pos2(x, y), 4.5, colour);
    }
}

/// The name of the song being dragged, floating by the pointer.
fn ghost(ui: &Ui, at: Pos2, name: &str, look: Look) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("autodj-drag-ghost")));
    let galley = painter.layout_no_wrap(name.to_string(), egui::FontId::proportional(13.0), look.text);
    let rect = Rect::from_min_size(at + vec2(14.0, 8.0), galley.size() + vec2(14.0, 8.0));
    painter.rect(rect, 4.0, look.panel, egui::Stroke::new(1.0, look.current), egui::StrokeKind::Inside);
    painter.galley(rect.min + vec2(7.0, 4.0), galley, look.text);
}

/// A song's line: grip, number, title and artist, length, tempo and key (with how sure), marks, and the state of its
/// analysis. Narrow, the second row of it has the tempo, key, marks and state.
#[allow(clippy::too_many_arguments)]
fn song_line(painter: Painter, rect: Rect, i: usize, row: &Row, current: bool, lifted: bool, wide: bool, look: Look, tint: Option<&crate::autodj_swap::Tint>, ends: &str) {
    let body = rect.shrink2(vec2(0.0, 1.0));
    painter.rect(body, 3.0, if current { look.selected } else if i.is_multiple_of(2) { look.panel } else { look.bg }, egui::Stroke::new(if current { 1.5 } else { 0.0 }, look.current), egui::StrokeKind::Inside);
    if let Some(c) = tint.and_then(crate::autodj_swap::Tint::colour) {
        painter.rect_filled(body, 3.0, tinted(c));
    }
    if tint.is_some_and(|t| t.kind == crate::autodj_swap::Kind::Chosen) {
        painter.rect_stroke(body, 3.0, egui::Stroke::new(2.0, look.lit), egui::StrokeKind::Inside);
    }
    if lifted {
        // The song being dragged is left dim where it was.
        painter.rect_filled(body, 3.0, Color32::from_rgba_unmultiplied(look.bg.r(), look.bg.g(), look.bg.b(), 150));
    }
    // The grip: three short lines, which says the line can be dragged.
    let grip = pos2(rect.left() + 10.0, if wide { rect.center().y } else { rect.top() + 14.0 });
    for k in -1..=1 {
        painter.line_segment([grip + vec2(-4.0, k as f32 * 3.5), grip + vec2(4.0, k as f32 * 3.5)], egui::Stroke::new(1.5, look.faint));
    }
    let colour = if current { look.current } else { look.text };
    let tag = format!("{} {}", ends, tint.map_or("", |t| t.mark())).trim().to_string();
    let tag = if tag.is_empty() { String::new() } else { format!("[{tag}]") };
    let length = row.length().map_or_else(String::new, crate::limamp::clock);
    let (tempo, key) = (tempo_words(row), key_words(row));
    let (state, state_colour) = listen_words(row, look);
    let number = format!("{}", i + 1);
    if wide {
        let y = rect.center().y;
        painter.text(pos2(rect.left() + 38.0, y), egui::Align2::RIGHT_CENTER, number, egui::FontId::monospace(12.0), look.dim);
        // The columns from the right: state, key, tempo, length, marks; the title and artist share what's left.
        let mut x = rect.right() - 8.0;
        let column = |width: f32, text: &str, align: egui::Align2, font: egui::FontId, c: Color32, x: &mut f32| {
            let at = if align == egui::Align2::RIGHT_CENTER { pos2(*x, y) } else { pos2(*x - width, y) };
            fitted_in(&painter, at, text, font, c, width, align == egui::Align2::RIGHT_CENTER);
            *x -= width + 8.0;
        };
        column(138.0, &state, egui::Align2::LEFT_CENTER, egui::FontId::proportional(11.0), state_colour, &mut x);
        column(66.0, &key, egui::Align2::LEFT_CENTER, egui::FontId::proportional(11.5), look.text, &mut x);
        column(96.0, &tempo, egui::Align2::LEFT_CENTER, egui::FontId::proportional(11.5), look.text, &mut x);
        column(46.0, &length, egui::Align2::RIGHT_CENTER, egui::FontId::monospace(12.0), look.dim, &mut x);
        // (The column is kept whether or not there is a mark, so the artists line up.)
        column(90.0, &tag, egui::Align2::LEFT_CENTER, egui::FontId::proportional(11.0), look.current, &mut x);
        let room = (x - (rect.left() + 48.0)).max(60.0);
        let title_w = if row.artist.is_empty() { room } else { room * 0.62 };
        fitted(&painter, pos2(rect.left() + 48.0, y), &row.title, egui::FontId::proportional(13.0), colour, title_w);
        if !row.artist.is_empty() {
            fitted(&painter, pos2(rect.left() + 48.0 + title_w + 8.0, y), &row.artist, egui::FontId::proportional(12.0), look.dim, room - title_w - 8.0);
        }
    } else {
        let y1 = rect.top() + 14.0;
        painter.text(pos2(rect.left() + 34.0, y1), egui::Align2::RIGHT_CENTER, number, egui::FontId::monospace(12.0), look.dim);
        painter.text(pos2(rect.right() - 8.0, y1), egui::Align2::RIGHT_CENTER, length, egui::FontId::monospace(12.0), look.dim);
        fitted(&painter, pos2(rect.left() + 42.0, y1), &row.name(), egui::FontId::proportional(13.0), colour, rect.width() - 42.0 - 60.0);
        let y2 = rect.top() + 33.0;
        let line: Vec<String> = [tempo, key, tag].into_iter().filter(|t| !t.is_empty()).collect();
        let left = line.join("  ");
        fitted(&painter, pos2(rect.left() + 42.0, y2), &left, egui::FontId::proportional(11.0), look.dim, rect.width() * 0.5);
        fitted_right(&painter, pos2(rect.right() - 8.0, y2), &state, egui::FontId::proportional(11.0), state_colour, rect.width() * 0.45);
    }
    // While it is being listened to, a thin bar along the foot of the line shows how far.
    if let Listen::Listening(p) = row.listen {
        let bar = Rect::from_min_max(pos2(body.left() + 4.0, body.bottom() - 3.0), pos2(body.right() - 4.0, body.bottom() - 1.0));
        painter.rect_filled(bar, 1.0, look.faint);
        painter.rect_filled(Rect::from_min_max(bar.min, pos2(bar.left() + bar.width() * p.clamp(0.0, 1.0), bar.bottom())), 1.0, look.current);
    }
}

/// Text in a column from `at` (its left, or its right edge when `right`), cut short with an ellipsis.
fn fitted_in(painter: &Painter, at: Pos2, text: &str, font: egui::FontId, colour: Color32, most: f32, right: bool) {
    if right {
        fitted_right(painter, at, text, font, colour, most);
    } else {
        fitted(painter, at, text, font, colour, most);
    }
}

/// Text ending at `at` (its right edge, vertically centred), cut short with an ellipsis if wider than `most`.
fn fitted_right(painter: &Painter, at: Pos2, text: &str, font: egui::FontId, colour: Color32, most: f32) {
    let mut chars: Vec<char> = text.chars().collect();
    let mut shown = text.to_string();
    loop {
        let galley = painter.layout_no_wrap(shown.clone(), font.clone(), colour);
        if galley.size().x <= most || chars.is_empty() {
            painter.galley(pos2(at.x - galley.size().x, at.y - galley.size().y / 2.0), galley, colour);
            return;
        }
        chars.pop();
        shown = format!("{}\u{2026}", chars.iter().collect::<String>().trim_end());
    }
}

/// The slim line between two songs: what the transition will do, and why where it falls back. Lit by how far a
/// transition going on now has come.
fn link_line(painter: Painter, rect: Rect, model: &Model, i: usize, link: &crate::autodj_tab::Link, response: &egui::Response, look: Look) {
    let hand = link.hand.is_some();
    if response.hovered() {
        painter.rect_filled(rect, 3.0, look.selected);
    }
    // A transition going on now, into the song that's playing, fills along its line.
    if let (Some(progress), true) = (model.going, model.current == Some(i + 1)) {
        let done = Rect::from_min_max(rect.left_top(), pos2(rect.left() + rect.width() * progress.clamp(0.0, 1.0), rect.bottom()));
        painter.rect_filled(done, 3.0, Color32::from_rgba_unmultiplied(look.lit.r(), look.lit.g(), look.lit.b(), 60));
    }
    let y = rect.center().y;
    // The arrow and a mark of what it comes to (a plain fade is a hollow circle where a blend is a solid one).
    let blend = matches!(link.says.fate, Fate::Matched | Fate::Phrase | Fate::Trick);
    let dot = pos2(rect.left() + 20.0, y);
    let colour = link_colour(link.says.fate, hand, look);
    if blend {
        painter.circle_filled(dot, 3.5, colour);
    } else {
        painter.circle_stroke(dot, 3.5, egui::Stroke::new(1.5, colour));
    }
    // How sure the analysis is, as a few dots at the right (the same sureness the blocks showed as a bar).
    let sure = link.plan.map_or(String::new(), |p| crate::i18n::tf!("{sure}% sure", sure = p.confidence));
    // (The stars, when it can be rated, are at the right, so the sureness goes before them.)
    let stars_room = if link.rateable { STARS_W + 10.0 } else { 0.0 };
    painter.text(pos2(rect.right() - 8.0 - stars_room, y), egui::Align2::RIGHT_CENTER, &sure, egui::FontId::proportional(10.5), look.faint);
    let room = rect.width() - 36.0 - 70.0 - stars_room;
    fitted(&painter, pos2(rect.left() + 32.0, y), &link.says.words, egui::FontId::proportional(11.5), colour, room);
    let mut hover = link.says.words.clone();
    if link.hand.is_none()
        && let Some(why) = link.plan.as_ref().and_then(crate::autodj_tab::why_text)
    {
        hover = format!("{hover}\n{why}");
    }
    response.clone().on_hover_text(format!("{hover}\n{}", crate::i18n::tr("Click to change this transition")));
}

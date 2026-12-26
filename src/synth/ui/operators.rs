//! The six operators as blocks with the joins between them as lines. What's pushed is under what pushes it, and what's
//! heard is at the bottom, over the speakers. Dragging from one block to another joins them, and the number on a line
//! is dragged for how much. All of it can be done without dragging too, from the menus and the chosen operator's page.

use super::super::SynthTab;
use super::super::settings;
use super::field::short_text;
use crate::fm::order::Order;
use crate::fm::patch::*;
use crate::i18n::{tf, tr};
use crate::theme;
use eframe::egui::{self, Align2, Color32, FontId, Key, Modifiers, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, epaint::CubicBezierShape, pos2, vec2};

/// What a join dragged from one block to another begins with.
const PUSH: f32 = 1.5;
const ITSELF: f32 = 0.5;
/// The strip at the bottom that's the speakers.
const SPEAKERS: f32 = 20.0;
/// How far a number on a line is dragged to go from one end to the other.
const DRAG: f32 = 260.0;

/// Where a block is: how many rows up from the speakers, and how far across, from 0 to 1.
pub type Places = [(usize, f32); OPS];

/// An operator's own colour.
pub fn colour(i: usize) -> Color32 {
    theme::rainbow()[i % OPS]
}

/// Puts each operator over those it pushes. One that's joined to nothing is at the top.
pub fn arrange(patch: &Patch) -> Places {
    let mut mask = 0u64;
    let mut weight = [0.0; OPS * OPS];
    for from in 0..OPS {
        mask |= u64::from(patch.get(op(from, HEARD)) > 0.0) << (OPS * OPS + from);
        for to in 0..OPS {
            if patch.get(joins(from, to)) != 0.0 {
                mask |= 1 << (from * OPS + to);
                // Round a ring, the higher number is the one that's over the other, as the DX7 has them.
                weight[from * OPS + to] = if from > to { 1.0 } else { 0.5 };
            }
        }
    }
    let order = Order::new(mask, &weight);
    let onwards = |from: usize, to: usize| patch.get(joins(from, to)) != 0.0 && order.place[from] < order.place[to];
    let mut rows = [0usize; OPS];
    for i in order.ops.iter().rev().map(|i| usize::from(*i)) {
        rows[i] = (0..OPS).filter(|to| onwards(i, *to)).map(|to| rows[to] + 1).max().unwrap_or(0);
    }
    let top = rows.iter().max().copied().unwrap_or(0);
    let alone = |i: usize| patch.get(op(i, HEARD)) == 0.0 && (0..OPS).all(|to| to == i || patch.get(joins(i, to)) == 0.0);
    for (i, row) in rows.iter_mut().enumerate() {
        if alone(i) && (0..OPS).all(|from| from == i || patch.get(joins(from, i)) == 0.0) {
            *row = top.max(1);
        }
    }
    let mut x = [0.5f32; OPS];
    let top = rows.iter().max().copied().unwrap_or(0);
    let apart = 1.0 / rows.iter().fold([0; OPS + 1], |mut n, r| { n[*r] += 1; n }).into_iter().max().unwrap_or(1).max(3) as f32;
    for row in 0..=top {
        let mut here: Vec<usize> = (0..OPS).filter(|i| rows[*i] == row).collect();
        if row == 0 {
            for (k, i) in here.iter().enumerate() {
                x[*i] = (k as f32 + 0.5) / here.len() as f32;
            }
            continue;
        }
        // Each over the middle of those it pushes, and then moved off each other.
        for i in &here {
            let under: Vec<f32> = (0..OPS).filter(|to| onwards(*i, *to)).map(|to| x[to]).collect();
            x[*i] = if under.is_empty() { 1.0 } else { under.iter().sum::<f32>() / under.len() as f32 };
        }
        here.sort_by(|a, b| x[*a].total_cmp(&x[*b]).then(a.cmp(b)));
        for _ in 0..60 {
            for pair in here.windows(2) {
                let over = apart - (x[pair[1]] - x[pair[0]]);
                if over > 1e-4 {
                    x[pair[0]] -= over / 2.0;
                    x[pair[1]] += over / 2.0;
                }
            }
            for i in &here {
                x[*i] = x[*i].clamp(apart / 2.0, 1.0 - apart / 2.0);
            }
        }
    }
    std::array::from_fn(|i| (rows[i], x[i]))
}

/// The size of the blocks and where they are in so much room.
fn blocks(places: &Places, rect: Rect) -> [Rect; OPS] {
    let rows = places.iter().map(|(row, _)| row + 1).max().unwrap_or(1);
    let mut count = [0usize; OPS + 1];
    places.iter().for_each(|(row, _)| count[*row] += 1);
    let most = count.into_iter().max().unwrap_or(1).max(3) as f32;
    // With room at the right for one there that pushes itself.
    let room = Rect::from_min_max(rect.min, pos2(rect.right() - 12.0, rect.bottom() - SPEAKERS));
    let pitch = (room.height() / rows as f32).min(200.0);
    let size = vec2((room.width() / most - 30.0).clamp(40.0, 136.0), (pitch - 32.0).clamp(26.0, 64.0));
    let spare = room.height() - pitch * rows as f32;
    std::array::from_fn(|i| {
        let (row, x) = places[i];
        Rect::from_center_size(pos2(egui::lerp(room.left()..=room.right(), x), room.bottom() - spare / 2.0 - pitch * (row as f32 + 0.5) - 2.0), size)
    })
}

/// The line of a join: its four points.
fn line(blocks: &[Rect; OPS], places: &Places, from: usize, to: usize) -> [Pos2; 4] {
    let (a, b) = (blocks[from], blocks[to]);
    if from == to {
        // Out at the right, round and in at the top.
        let (w, h) = (a.width() * 0.3 + 10.0, a.height() * 0.5 + 12.0);
        return [pos2(a.right(), a.center().y + 4.0), pos2(a.right() + w, a.center().y + 4.0), pos2(a.right() + w * 0.8, a.top() - h), pos2(a.right() - 12.0, a.top())];
    }
    // Lines that come to one block come side by side.
    let lean = ((a.center().x - b.center().x) / 6.0).clamp(-b.width() * 0.3, b.width() * 0.3);
    let (start, end) = (pos2(a.center().x - lean * 0.6, a.bottom()), pos2(b.center().x + lean, b.top()));
    if places[from].0 > places[to].0 {
        let half = (end.y - start.y) * 0.5;
        [start, start + vec2(0.0, half), end - vec2(0.0, half), end]
    } else {
        // Back up, or across: round the side.
        let side = if a.center().x <= b.center().x { -1.0 } else { 1.0 };
        let out = a.width() * 0.5 + 34.0;
        let start = pos2(if side < 0.0 { a.left() } else { a.right() }, a.center().y);
        let end = pos2(b.center().x + side * b.width() * 0.36, b.top());
        [start, start + vec2(side * out, 0.0), end + vec2(side * out * 0.8, -40.0), end]
    }
}

fn on_line(p: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    (p[0].to_vec2() * (u * u * u) + p[1].to_vec2() * (3.0 * u * u * t) + p[2].to_vec2() * (3.0 * u * t * t) + p[3].to_vec2() * (t * t * t)).to_pos2()
}

impl SynthTab {
    pub(super) fn operators(&mut self, ui: &mut Ui, size: egui::Vec2) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, theme::mix(theme::window(), theme::field(), 0.5));
        let inner = rect.shrink2(vec2(14.0, 8.0));
        // They stay where they are while anything's being dragged, whatever comes to nothing on the way.
        if self.ui.places.is_none() || !ui.input(|i| i.pointer.any_down()) {
            self.ui.places = Some(arrange(&self.now.patch));
        }
        let places = self.ui.places.unwrap_or([(0, 0.5); OPS]);
        let mut blocks = blocks(&places, inner);
        for (i, block) in blocks.iter_mut().enumerate() {
            // From the corner of the picture, so that they only move when they change places.
            let slide = |what: &str, to: f32| ui.ctx().animate_value_with_time(ui.scope_id().with(("synth-block", what, i)), to, 0.16);
            let centre = rect.min + vec2(slide("x", block.center().x - rect.left()), slide("y", block.center().y - rect.top()));
            *block = Rect::from_center_size(centre, block.size());
        }
        let speakers = Rect::from_min_max(pos2(inner.left(), inner.bottom() - SPEAKERS + 2.0), inner.max);
        let onto = self.joining_onto(ui, &blocks, speakers);

        // Lines first, so that the blocks are over them.
        for from in 0..OPS {
            let heard = self.now.patch.get(op(from, HEARD));
            if heard > 0.0 {
                let x = blocks[from].center().x;
                painter.line_segment([pos2(x, blocks[from].bottom()), pos2(x, speakers.top())], Stroke::new(1.5 + 3.5 * heard, colour(from)));
            }
            for to in 0..OPS {
                let amount = self.now.patch.get(joins(from, to));
                if amount != 0.0 {
                    let points = line(&blocks, &places, from, to);
                    let wide = 1.5 + 4.0 * (amount.abs() / DEEPEST).sqrt();
                    painter.add(CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::new(wide, colour(from))));
                    let (tip, way) = (points[3], (points[3] - on_line(&points, 0.9)).normalized());
                    let side = vec2(-way.y, way.x);
                    painter.add(Shape::convex_polygon(vec![tip + way * 2.0, tip - way * 7.0 + side * 5.0, tip - way * 7.0 - side * 5.0], colour(from), Stroke::NONE));
                }
            }
        }
        painter.rect_filled(speakers, 4.0, if onto == Some(OPS) { theme::selected() } else { theme::field() });
        short_text(&painter, speakers.center(), Align2::CENTER_CENTER, tr("Speakers"), 11.5, theme::text_dim(), speakers.width());

        for (i, block) in blocks.iter().enumerate() {
            self.block(ui, i, *block, onto == Some(i));
        }
        for from in 0..OPS {
            let heard = op(from, HEARD);
            if self.now.patch.get(heard) > 0.0 || self.ui.dragging.is_some_and(|(place, _)| place == heard) {
                let gap = (speakers.top() - blocks[from].bottom()).max(0.0);
                self.number(ui, pos2(blocks[from].center().x, blocks[from].bottom() + gap * 0.5), heard, colour(from));
            }
            for to in 0..OPS {
                let place = joins(from, to);
                if self.now.patch.get(place) != 0.0 || self.ui.dragging.is_some_and(|(p, _)| p == place) {
                    let points = line(&blocks, &places, from, to);
                    // Numbers on lines that cross are kept from being on top of each other.
                    let t = if from == to { 0.5 } else { [0.42, 0.5, 0.58][(from + to) % 3] };
                    self.number(ui, on_line(&points, t), place, colour(from));
                }
            }
        }
        if let Some(from) = self.ui.joining
            && let Some(pointer) = ui.input(|i| i.pointer.latest_pos())
        {
            let start = blocks[from].center();
            let painter = ui.painter();
            painter.line_segment([start, pointer], Stroke::new(2.5, colour(from)));
            painter.circle_filled(pointer, 4.0, colour(from));
        }
    }

    /// The block (or, as one more, the speakers) under a join being dragged; and joins them when it's let go.
    fn joining_onto(&mut self, ui: &Ui, blocks: &[Rect; OPS], speakers: Rect) -> Option<usize> {
        let from = self.ui.joining?;
        let pointer = ui.input(|i| i.pointer.latest_pos())?;
        let onto = if speakers.expand(6.0).contains(pointer) { Some(OPS) } else { (0..OPS).find(|i| *i != from && blocks[*i].expand(6.0).contains(pointer)) };
        if ui.input(|i| i.pointer.any_down()) {
            return onto;
        }
        self.ui.joining = None;
        match onto {
            Some(OPS) if self.now.patch.get(op(from, HEARD)) == 0.0 => self.set(op(from, HEARD), 1.0),
            Some(to) if to < OPS && self.now.patch.get(joins(from, to)) == 0.0 => self.set(joins(from, to), PUSH),
            _ => {}
        }
        None
    }

    fn block(&mut self, ui: &mut Ui, i: usize, rect: Rect, onto: bool) {
        let response = ui.interact(rect, ui.make_persistent_id(("synth-operator", i)), Sense::click_and_drag());
        let get = |s: usize| self.now.patch.get(op(i, s));
        let used = get(HEARD) > 0.0 || (0..OPS).any(|to| to != i && self.now.patch.get(joins(i, to)) != 0.0);
        let chosen = self.chosen == i && self.section == super::super::Section::Operator;
        let painter = ui.painter().clone();
        let own = colour(i);
        let back = if onto { theme::selected() } else { theme::mix(theme::field(), own, if used { 0.16 } else { 0.0 }) };
        painter.rect_filled(rect, 6.0, back);
        // Its level as a bar along the bottom.
        let level = Rect::from_min_max(pos2(rect.left() + 5.0, rect.bottom() - 6.0), pos2(rect.right() - 5.0, rect.bottom() - 3.0));
        painter.rect_filled(level, 1.5, theme::mix(theme::field(), theme::text_faint(), 0.3));
        painter.rect_filled(Rect::from_min_size(level.min, vec2(level.width() * get(LEVEL), level.height())), 1.5, if used { own } else { theme::mix(theme::field(), theme::text_faint(), 0.6) });
        let border = if response.has_focus() || chosen { Stroke::new(2.0, theme::accent()) } else { Stroke::new(1.0, if response.hovered() { theme::text_dim() } else { theme::mix(theme::border(), own, if used { 0.6 } else { 0.0 }) }) };
        painter.rect_stroke(rect, 6.0, border, StrokeKind::Inside);
        let ink = if used { theme::text() } else { theme::text_faint() };
        let pitch = if get(FIXED) >= 0.5 { settings::say(op(i, HERTZ), get(HERTZ)) } else { settings::say(op(i, RATIO), get(RATIO)) };
        let dim = theme::mix(theme::field(), theme::text_faint(), 0.8);
        let wave = Wave::of(get(WAVE));
        let stroke = Stroke::new(1.5, if used { own } else { dim });
        if rect.height() >= 46.0 {
            // Two lines: the pitch has the whole width of the second.
            let first = rect.top() + 16.0;
            painter.text(pos2(rect.left() + 8.0, first), Align2::LEFT_CENTER, i + 1, FontId::proportional(17.0), ink);
            let half = ((rect.width() - 34.0) / 2.0).min(16.0);
            draw_wave(&painter, Rect::from_center_size(pos2(rect.right() - 9.0 - half, first), vec2(half * 2.0, 14.0)), wave, stroke);
            short_text(&painter, pos2(rect.center().x, rect.bottom() - 18.0), Align2::CENTER_CENTER, &pitch, 12.0, ink, rect.width() - 8.0);
        } else {
            let middle = rect.center().y - 2.0;
            painter.text(pos2(rect.left() + 6.0, middle), Align2::LEFT_CENTER, i + 1, FontId::proportional(14.0), ink);
            if rect.width() >= 100.0 {
                draw_wave(&painter, Rect::from_center_size(pos2(rect.left() + 34.0, middle), vec2(22.0, 12.0)), wave, stroke);
            }
            short_text(&painter, pos2(rect.right() - 6.0, middle), Align2::RIGHT_CENTER, &pitch, 11.0, ink, rect.width() - if rect.width() >= 100.0 { 56.0 } else { 24.0 });
        }
        if response.drag_started() {
            self.ui.joining = Some(i);
        }
        if response.clicked() || response.drag_started() || response.secondary_clicked() {
            self.chosen = i;
            self.section = super::super::Section::Operator;
            response.request_focus();
        }
        let name = tf!("Operator {}", i + 1);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &name));
        crate::fit::context_menu(&response, |ui| {
            ui.label(RichText::new(&name).strong());
            for to in 0..OPS {
                let place = joins(i, to);
                let mut on = self.now.patch.get(place) != 0.0;
                let words = if to == i { tr("Pushes itself").to_string() } else { tf!("Pushes operator {}", to + 1) };
                if ui.checkbox(&mut on, words).changed() {
                    self.set(place, if !on { 0.0 } else if to == i { ITSELF } else { PUSH });
                }
            }
            ui.separator();
            let mut on = self.now.patch.get(op(i, HEARD)) > 0.0;
            if ui.checkbox(&mut on, tr("Heard in the speakers")).changed() {
                self.set(op(i, HEARD), f32::from(u8::from(on)));
            }
        });
        response.on_hover_text(tr("Click for its settings. Drag to another to push its wave, or to the speakers to hear it. Right-click to do the same from a list."));
    }

    /// The number on a line, dragged for how much.
    fn number(&mut self, ui: &mut Ui, at: Pos2, place: usize, own: Color32) {
        let id = ui.make_persistent_id(("synth-join", place));
        let value = self.now.patch.get(place);
        let shown = settings::say(place, value);
        let size = vec2(8.0 + 6.3 * shown.chars().count() as f32, 16.0);
        let edge = ui.max_rect().right() - size.x / 2.0 - 2.0;
        let rect = Rect::from_center_size(pos2(at.x.min(edge), at.y), size);
        if self.typing(ui, id, rect.expand2(vec2(14.0, 3.0))) {
            return;
        }
        let response = ui.interact(rect.expand(2.0), id, Sense::click_and_drag());
        self.turn(ui, &response, place, DRAG);
        if response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace)) {
            self.set(place, 0.0);
        }
        let learning = self.learning(place);
        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, if learning { theme::selected() } else { theme::window() });
        let lit = response.hovered() || response.dragged() || response.has_focus() || learning;
        painter.rect_stroke(rect, 8.0, Stroke::new(if lit { 2.0 } else { 1.0 }, if lit { theme::accent() } else { own }), StrokeKind::Inside);
        painter.text(rect.center(), Align2::CENTER_CENTER, shown, FontId::proportional(11.0), theme::text());
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), settings::whole_label(place)));
        self.menu(&response, id, place);
        response.on_hover_ui(|ui| {
            ui.set_max_width(300.0);
            ui.label(RichText::new(settings::whole_label(place)).strong());
            ui.label(settings::about(place));
            ui.label(RichText::new(tr("Drag up for more and down for less. Right-click to take it away.")).color(theme::text_dim()));
        });
    }
}

/// One of the DX7's arrangements, to choose from.
pub fn small(painter: &egui::Painter, rect: Rect, of: &super::super::arrange::Arrangement) {
    let mut patch = Patch::usual();
    for (from, to) in of.joins {
        patch.set(joins(usize::from(*from) - 1, usize::from(*to) - 1), 1.0);
    }
    for i in of.heard {
        patch.set(op(usize::from(*i) - 1, HEARD), 1.0);
    }
    let places = arrange(&patch);
    let centre = |i: usize| pos2(egui::lerp(rect.left()..=rect.right(), places[i].1), rect.bottom() - 5.0 - places[i].0 as f32 * 12.5);
    for (from, to) in of.joins {
        let (from, to) = (usize::from(*from) - 1, usize::from(*to) - 1);
        let (a, b) = (centre(from), centre(to));
        let line = Stroke::new(1.2, theme::text_dim());
        if from == to {
            painter.circle_stroke(a + vec2(4.5, -3.5), 3.0, line);
        } else if places[from].0 > places[to].0 {
            painter.line_segment([a, b], line);
        } else {
            painter.add(Shape::line(vec![a, a + vec2(8.0, 0.0), b + vec2(8.0, 0.0), b], line));
        }
    }
    for i in 0..OPS {
        painter.rect_filled(Rect::from_center_size(centre(i), vec2(7.0, 7.0)), 1.5, if patch.get(op(i, HEARD)) > 0.0 { theme::accent() } else { theme::text_dim() });
    }
}

/// Once round of a wave.
pub fn draw_wave(painter: &egui::Painter, rect: Rect, wave: Wave, stroke: Stroke) {
    draw_line(painter, rect, stroke, |x| {
        if wave == Wave::Noise {
            // Always the same, so that it doesn't flicker.
            ((x * 32.0) as usize * 7919 + 13) as f32 % 17.0 / 8.5 - 1.0
        } else {
            crate::fm::waves::drawn(wave, f64::from(x)) as f32
        }
    });
}

/// A line whose height, from -1 to 1, is worked out for each place from 0 to 1.
pub fn draw_line(painter: &egui::Painter, rect: Rect, stroke: Stroke, height: impl Fn(f32) -> f32) {
    let points = (0..=32).map(|i| {
        let x = i as f32 / 32.0;
        let y = height(x.min(0.9999));
        pos2(egui::lerp(rect.left()..=rect.right(), x), rect.center().y - y * rect.height() / 2.0)
    });
    painter.add(Shape::line(points.collect(), stroke));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_pushed_is_under_what_pushes_it() {
        let mut all: Vec<Patch> = crate::fm::sounds::patches().to_vec();
        for i in 0..32 {
            let mut patch = Patch::default();
            super::super::super::arrange::apply(&mut patch, i);
            let places = arrange(&patch);
            for (from, to) in super::super::super::arrange::ALL[i].joins.split_last().unwrap().1 {
                let (from, to) = (usize::from(*from) - 1, usize::from(*to) - 1);
                assert!(places[from].0 > places[to].0, "{}: {from} over {to}", i + 1);
            }
            all.push(patch);
        }
        // Every one of them pushing every other.
        let mut full = Patch::default();
        (0..OPS).for_each(|from| (0..OPS).for_each(|to| full.set(joins(from, to), 1.0)));
        all.push(full);
        all.push(Patch::usual());
        for patch in &all {
            let places = arrange(patch);
            for size in [vec2(380.0, 260.0), vec2(700.0, 500.0)] {
                let rect = Rect::from_min_size(Pos2::ZERO, size);
                let blocks = blocks(&places, rect);
                for (i, a) in blocks.iter().enumerate() {
                    assert!(rect.contains_rect(*a), "{i}: {a:?} in {size:?}");
                    for b in &blocks[..i] {
                        assert!(!a.shrink(1.0).intersects(*b), "{a:?} on {b:?} in {size:?}: {places:?}");
                    }
                }
            }
        }
    }
}

//! An envelope as a picture with points to drag: up and down for a level, across for a time or a rate. A time's way
//! across the picture is its own control's, so short times have room and nothing changes size under the pointer.

use super::super::SynthTab;
use super::super::settings;
use crate::fm::envelope::curve;
use crate::fm::patch::*;
use crate::i18n::tr;
use crate::theme;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

/// Whose it is.
#[derive(Clone, Copy, PartialEq)]
pub enum Whose {
    Operator(usize),
    Filter,
    Pitch,
    Loudness,
}

impl Whose {
    pub fn place(self, setting: usize) -> usize {
        match self {
            Whose::Operator(i) => op_envelope(i, setting),
            Whose::Filter => filter_envelope(setting),
            Whose::Pitch => pitch_envelope(setting),
            Whose::Loudness => amp_envelope(setting),
        }
    }
}

/// The most of the picture that each stage can take.
const STAGES: [(usize, f32); 5] = [(DELAY, 0.14), (ATTACK, 0.23), (HOLD, 0.14), (DECAY, 0.23), (RELEASE, 0.2)];
const HELD: f32 = 0.06;
/// And each of the four rates.
const RATE: f32 = 0.235;

/// Where a rate is across its share: the fastest takes hardly any.
fn slow(rate: f32) -> f32 {
    0.04 + 0.96 * (1.0 - rate / 99.0)
}

/// A point that can be dragged: what it moves across and up, and where its share begins.
struct Handle {
    at: Pos2,
    across: Option<(usize, f32, f32)>,
    up: Option<usize>,
    /// It bends the line, and is smaller.
    bend: bool,
}

struct Picture {
    line: Vec<Pos2>,
    handles: Vec<Handle>,
    /// Where the key's let go.
    let_go: f32,
}

/// `zoom` is how much wider it's drawn than would fit every time at its longest.
fn picture(patch: &Patch, whose: Whose, r: Rect, zoom: f32) -> Picture {
    let get = |s: usize| patch.get(whose.place(s));
    let y = |level: f32| egui::lerp(r.bottom()..=r.top(), level);
    let mut line = Vec::new();
    let mut handles = Vec::new();
    let mut x = r.left();
    if get(FOUR_RATES) >= 0.5 {
        let share = RATE * r.width() * zoom;
        let level = |n: usize| get(LEVEL_1 + n) / 99.0;
        line.push(pos2(x, y(level(3))));
        let mut let_go = x;
        for n in 0..4 {
            if n == 3 {
                x += HELD * r.width();
                line.push(pos2(x, y(level(2))));
                let_go = x;
            }
            let from = x;
            x += share * slow(get(RATE_1 + n));
            line.push(pos2(x, y(level(n))));
            handles.push(Handle { at: pos2(x, y(level(n))), across: Some((RATE_1 + n, from, share)), up: Some(LEVEL_1 + n), bend: false });
        }
        return Picture { line, handles, let_go };
    }
    let wide = |s: usize| STAGES.iter().find(|(which, _)| *which == s).map_or(0.0, |(_, w)| w * r.width() * zoom);
    let long = |s: usize| settings::at(whose.place(s), get(s)) as f32 * wide(s);
    let sustain = get(SUSTAIN);
    let mut bent = |line: &mut Vec<Pos2>, x: &mut f32, s: usize, from: f32, to: f32, bend: usize| {
        let w = long(s);
        let height = |t: f32| from + (to - from) * curve(t, get(bend));
        line.extend((0..=24).map(|i| i as f32 / 24.0).map(|t| pos2(*x + w * t, y(height(t)))));
        if w > 26.0 && (to - from).abs() > 0.05 {
            handles.push(Handle { at: pos2(*x + w * 0.5, y(height(0.5))), across: None, up: Some(bend), bend: true });
        }
        *x += w;
    };
    let starts = x;
    line.push(pos2(x, y(0.0)));
    x += long(DELAY);
    let attack = x;
    bent(&mut line, &mut x, ATTACK, 0.0, 1.0, ATTACK_CURVE);
    let hold = x;
    x += long(HOLD);
    line.push(pos2(x, y(1.0)));
    let decay = x;
    bent(&mut line, &mut x, DECAY, 1.0, sustain, DECAY_CURVE);
    let held = x;
    x += HELD * r.width();
    line.push(pos2(x, y(sustain)));
    let let_go = x;
    bent(&mut line, &mut x, RELEASE, sustain, 0.0, RELEASE_CURVE);
    let mut point = |at: Pos2, across: usize, from: f32, up: Option<usize>| handles.push(Handle { at, across: Some((across, from, wide(across))), up, bend: false });
    // Those that are often at nothing are put on top last, or first, so each can be got at.
    point(pos2(x, y(0.0)), RELEASE, let_go, None);
    point(pos2(held, y(sustain)), DECAY, decay, Some(SUSTAIN));
    point(pos2(decay, y(1.0)), HOLD, hold, None);
    point(pos2(hold, y(1.0)), ATTACK, attack, None);
    point(pos2(attack, y(0.0)), DELAY, starts, None);
    Picture { line, handles, let_go }
}

impl SynthTab {
    pub(super) fn envelope(&mut self, ui: &mut Ui, whose: Whose, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 5.0, theme::field());
        let r = rect.shrink2(vec2(12.0, 12.0));
        // Short envelopes are drawn wider, to use the room. It's settled while nothing's being dragged, so that
        // nothing but the point in hand moves under the pointer.
        let end = |zoom: f32| picture(&self.now.patch, whose, r, zoom).line.last().map_or(r.right(), |p| p.x);
        let key = whose.place(0);
        if !self.ui.zoom.contains_key(&key) || !ui.input(|i| i.pointer.any_down()) {
            let at_one = ((end(1.0) - r.left()) / r.width()).max(0.05);
            self.ui.zoom.insert(key, (0.85 / at_one).clamp(1.0, 3.0));
        }
        let shown = picture(&self.now.patch, whose, r, self.ui.zoom.get(&key).copied().unwrap_or(1.0));
        let own = match whose {
            Whose::Operator(i) => super::operators::colour(i),
            _ => theme::accent(),
        };
        let faint = theme::mix(theme::field(), theme::text_faint(), 0.45);
        painter.line_segment([pos2(shown.let_go, rect.top()), pos2(shown.let_go, rect.bottom())], Stroke::new(1.0, faint));
        painter.text(pos2(shown.let_go + 4.0, rect.top() + 2.0), Align2::LEFT_TOP, tr("let go"), FontId::proportional(10.0), theme::text_faint());
        if whose == Whose::Pitch {
            // Where it's as played.
            let y = egui::lerp(r.bottom()..=r.top(), self.now.patch.get(PITCH_CENTRE));
            painter.extend(Shape::dashed_line(&[pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, faint), 4.0, 4.0));
        }
        // Under the line, a strip at a time, as the whole isn't a shape that can be filled in one.
        let under = theme::mix(theme::field(), own, 0.18);
        for pair in shown.line.windows(2).filter(|p| p[1].x > p[0].x) {
            painter.add(Shape::convex_polygon(vec![pair[0], pair[1], pos2(pair[1].x, r.bottom()), pos2(pair[0].x, r.bottom())], under, Stroke::NONE));
        }
        painter.add(Shape::line(shown.line.clone(), Stroke::new(2.0, own)));
        for (n, handle) in shown.handles.iter().enumerate() {
            let across = handle.across.map(|(s, ..)| whose.place(s));
            let up = handle.up.map(|s| whose.place(s));
            let id = ui.make_persistent_id(("synth-envelope", whose.place(0), handle.across.map(|a| a.0), handle.up, n));
            let response = ui.interact(Rect::from_center_size(handle.at, Vec2::splat(if handle.bend { 14.0 } else { 18.0 })), id, Sense::drag());
            if response.drag_started() {
                // Held where it was taken, so it doesn't jump to the pointer.
                self.ui.grip = response.interact_pointer_pos().map_or(Vec2::ZERO, |p| handle.at - p);
            }
            if response.dragged()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                let to = pointer + self.ui.grip;
                if let Some((setting, from, wide)) = handle.across {
                    let part = ((to.x - from) / wide).clamp(0.0, 1.0);
                    let place = whose.place(setting);
                    let value = if setting >= RATE_1 { ((1.0 - (part - 0.04) / 0.96) * 99.0).round() } else { settings::value_at(place, f64::from(part)) };
                    self.set(place, value);
                }
                let high = ((r.bottom() - to.y) / r.height()).clamp(0.0, 1.0);
                match up {
                    Some(place) if handle.bend => {
                        let by = response.drag_delta().y / -70.0 * if matches!(handle.up, Some(ATTACK_CURVE)) { 1.0 } else { -1.0 };
                        self.set(place, self.now.patch.get(place) + by);
                    }
                    Some(place) if handle.up != Some(SUSTAIN) => self.set(place, (high * 99.0).round()),
                    Some(place) => self.set(place, (high * 100.0).round() / 100.0),
                    None => {}
                }
            }
            let lit = response.hovered() || response.dragged();
            let size = if handle.bend { 3.0 } else { 4.5 } + if lit { 1.5 } else { 0.0 };
            painter.circle(handle.at, size, if handle.bend { theme::field() } else { own }, Stroke::new(1.5, if lit { theme::strong_text() } else if handle.bend { own } else { theme::field() }));
            response.on_hover_ui(|ui| {
                for place in across.into_iter().chain(up) {
                    ui.label(format!("{}: {}", settings::label(place), settings::say(place, self.now.patch.get(place))));
                }
            });
        }
    }

    /// All the settings of an envelope's kind, as fields.
    pub(super) fn envelope_fields(&mut self, ui: &mut Ui, whose: Whose) {
        let four = self.now.patch.get(whose.place(FOUR_RATES)) >= 0.5;
        if four {
            let places = [RATE_1, RATE_2, RATE_3, RATE_4, LEVEL_1, LEVEL_2, LEVEL_3, LEVEL_4].map(|s| whose.place(s));
            for four in places.chunks(4) {
                self.fields(ui, four);
            }
        } else {
            let places = [DELAY, ATTACK, HOLD, DECAY, SUSTAIN, RELEASE, ATTACK_CURVE, DECAY_CURVE, RELEASE_CURVE].map(|s| whose.place(s));
            self.fields(ui, &places);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_envelope_stays_in_its_picture() {
        let r = Rect::from_min_size(pos2(10.0, 10.0), vec2(500.0, 120.0));
        for part in [0.0, 0.3, 0.7, 1.0] {
            for kind in [0.0, 1.0] {
                let mut patch = Patch::default();
                for s in DELAY..=LEVEL_4 {
                    patch.set(op_envelope(0, s), settings::value_at(op_envelope(0, s), part));
                }
                patch.set(op_envelope(0, FOUR_RATES), kind);
                let shown = picture(&patch, Whose::Operator(0), r, 1.0);
                for at in shown.line.iter().copied().chain(shown.handles.iter().map(|h| h.at)) {
                    assert!(r.expand(0.5).contains(at), "{at:?} at {part}");
                }
                assert!(shown.line.windows(2).all(|p| p[1].x >= p[0].x - 0.01));
            }
        }
    }
}

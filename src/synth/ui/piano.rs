//! The piano along the bottom, played by the mouse and by the computer's keys, and showing every key that's down.

use super::super::{Held, SynthTab};
use crate::i18n::{tf, tr};
use crate::theme;
use eframe::egui::{self, Align2, Color32, Event, FontId, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// How hard the computer's keys strike.
pub(crate) const STRUCK: u8 = 100;
/// The least a white key may be wide.
const NARROWEST: f32 = 20.0;
pub const OCTAVES: std::ops::RangeInclusive<u8> = 0..=8;

/// The computer's keys in the order of a piano's from Z, as in the trackers: how many semitones up each is.
const KEYS: [(Key, u8); 29] = [
    (Key::Z, 0), (Key::S, 1), (Key::X, 2), (Key::D, 3), (Key::C, 4), (Key::V, 5), (Key::G, 6), (Key::B, 7), (Key::H, 8), (Key::N, 9), (Key::J, 10), (Key::M, 11),
    (Key::Q, 12), (Key::Num2, 13), (Key::W, 14), (Key::Num3, 15), (Key::E, 16), (Key::R, 17), (Key::Num5, 18), (Key::T, 19), (Key::Num6, 20), (Key::Y, 21), (Key::Num7, 22), (Key::U, 23),
    (Key::I, 24), (Key::Num9, 25), (Key::O, 26), (Key::Num0, 27), (Key::P, 28),
];

/// How many semitones above the octave's C one of the computer's keys plays, if it plays at all.
pub(crate) fn semitones_up(key: Key) -> Option<u8> {
    KEYS.iter().find(|(k, _)| *k == key).map(|(_, up)| *up)
}

pub(crate) fn is_black(key: u8) -> bool {
    matches!(key % 12, 1 | 3 | 6 | 8 | 10)
}

impl SynthTab {
    /// The computer's keys. `on` is whether they're the piano's: not while something's being typed, or a box is open.
    pub fn computer_keys(&mut self, ctx: &egui::Context, on: bool) {
        if !on || !ctx.input(|i| i.focused) {
            self.release_all(Held::Computer);
            self.ui.computer.clear();
            return;
        }
        let events: Vec<(Key, bool, bool)> = ctx.input(|i| {
            let of = |e: &Event| match e {
                // By where the key is, so that the piano's the same shape on every country's keyboard.
                Event::Key { key, physical_key, pressed, repeat, modifiers } => Some((physical_key.unwrap_or(*key), *pressed, *repeat || modifiers.any() && *pressed)),
                _ => None,
            };
            i.events.iter().filter_map(of).collect()
        });
        for (key, down, other) in events {
            match (key, down, other) {
                (Key::PageUp, true, false) => self.move_octave(1),
                (Key::PageDown, true, false) => self.move_octave(-1),
                (Key::Escape, true, false) if self.ui.typing.is_none() => self.stop_all(),
                (_, true, false) => {
                    let Some(up) = semitones_up(key) else { continue };
                    let note = self.octave * 12 + 12 + up;
                    if note < 128 && self.ui.computer.insert(key, note).is_none() {
                        self.press(Held::Computer, note, STRUCK);
                    }
                }
                (_, false, _) => {
                    // The note it began, though the octave may have been changed since.
                    if let Some(note) = self.ui.computer.remove(&key)
                        && !self.ui.computer.values().any(|n| *n == note)
                    {
                        self.release(Held::Computer, note);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn move_octave(&mut self, by: i8) {
        self.octave = self.octave.saturating_add_signed(by).clamp(*OCTAVES.start(), *OCTAVES.end());
    }

    pub(super) fn piano(&mut self, ui: &mut Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.allocate_ui_with_layout(vec2(62.0, height), egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                ui.label(egui::RichText::new(tr("Octave")).size(11.0).color(theme::text_dim()));
                ui.horizontal(|ui| {
                    for (words, by) in [("\u{2212}", -1), ("+", 1)] {
                        let button = egui::Button::new(words).min_size(vec2(28.0, 24.0));
                        if ui.add(button).on_hover_text(tr("Which keys the computer's letters play. Page Up and Page Down do it too")).clicked() {
                            self.move_octave(by);
                        }
                    }
                });
                ui.label(egui::RichText::new(tf!("Z is C{}", self.octave)).size(11.0).color(theme::text_dim()));
            });
            self.draw_piano(ui, height);
        });
    }

    fn draw_piano(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        // As many whole octaves as there's room for, round the one that Z plays.
        let octaves = ((rect.width() / NARROWEST - 1.0) / 7.0).floor().clamp(2.0, 8.0) as u8;
        let from = (self.octave + 2).saturating_sub(octaves / 2 + 1).min(9 - octaves) * 12 + 12;
        let to = from + octaves * 12;
        let whites = f32::from(octaves) * 7.0 + 1.0;
        let wide = rect.width() / whites;
        let white = |key: u8| f32::from(key / 12 * 7 + [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6][usize::from(key % 12)]) - f32::from(from / 12 * 7);
        let place = |key: u8| {
            let x = rect.left() + white(key) * wide;
            if is_black(key) {
                Rect::from_min_size(pos2(x + wide * 0.68, rect.top()), vec2(wide * 0.64, rect.height() * 0.6))
            } else {
                Rect::from_min_size(pos2(x, rect.top()), vec2(wide, rect.height()))
            }
        };
        let response = ui.interact(rect, ui.make_persistent_id("synth-piano"), Sense::click_and_drag());
        self.mouse_on_piano(&response, (from..=to).map(|key| (key, place(key))).collect());

        let painter = ui.painter_at(rect);
        let keys = |black: bool| (from..=to).filter(move |k| is_black(*k) == black);
        // Ivory and ebony in both themes, a little softer in the dark.
        let (ivory, ebony, line) = if theme::is_light() { (Color32::from_gray(255), Color32::from_gray(48), Color32::from_gray(176)) } else { (Color32::from_gray(214), Color32::from_gray(30), Color32::from_gray(120)) };
        for black in [false, true] {
            for key in keys(black) {
                let (r, held) = (place(key), self.is_held(key));
                let plain = if black { ebony } else { ivory };
                let round = egui::CornerRadius { nw: 0, ne: 0, sw: 3, se: 3 };
                painter.rect_filled(r, round, if held { theme::mix(plain, theme::accent(), 0.8) } else { plain });
                painter.rect_stroke(r, round, Stroke::new(1.0, if black { Color32::from_gray(18) } else { line }), StrokeKind::Inside);
                let ink = if black && !held { Color32::from_gray(170) } else { Color32::from_gray(if held { 0 } else { 95 }) };
                let letter = key.checked_sub(self.octave * 12 + 12).and_then(|up| KEYS.iter().find(|(_, u)| *u == up)).map(|(key, _)| key.symbol_or_name());
                let foot = r.bottom() - 4.0;
                if key % 12 == 0 {
                    painter.text(pos2(r.center().x, foot), Align2::CENTER_BOTTOM, crate::sound_pitch::midi_name(key.into()), FontId::proportional(9.5), ink);
                }
                if let Some(letter) = letter
                    && wide >= 15.0
                {
                    let up = if key % 12 == 0 { 13.0 } else { 0.0 };
                    painter.text(pos2(r.center().x, foot - up), Align2::CENTER_BOTTOM, letter, FontId::proportional(10.0), ink);
                }
            }
        }
        response.on_hover_text_at_pointer(tr("Lower down a key is louder. The letters on the keys are the computer's"));
    }

    /// The mouse plays the key under it, and slides from one to the next.
    fn mouse_on_piano(&mut self, response: &egui::Response, keys: Vec<(u8, Rect)>) {
        let down = response.is_pointer_button_down_on();
        let at = response.interact_pointer_pos().filter(|_| down);
        // The black ones are on top.
        let over = at.and_then(|at| keys.iter().filter(|(_, r)| r.contains(at)).max_by_key(|(key, _)| is_black(*key)).map(|(key, r)| (*key, (at.y - r.top()) / r.height())));
        let before = self.held_by(Held::Mouse);
        match over {
            Some((key, _)) if before == [key] => {}
            Some((key, low)) => {
                self.release_all(Held::Mouse);
                self.press(Held::Mouse, key, (45.0 + 80.0 * low.clamp(0.0, 1.0)) as u8);
            }
            None if !before.is_empty() => self.release_all(Held::Mouse),
            None => {}
        }
    }
}

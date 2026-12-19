//! One setting on the screen: a bar to drag with its name and value in it, a list or a tick. Each can be worked from
//! the computer's keys, typed into, and given a knob of a MIDI keyboard, all in the space of one line.

use super::super::SynthTab;
use super::super::settings::{self, Unit};
use crate::fm::patch::{self, Belongs, HEARD, Kind, SETTINGS, belongs, op};
use crate::i18n::{tf, tr};
use crate::midi_learn::Source;
use crate::theme;
use eframe::egui::{self, Align2, FontId, Key, Modifiers, Painter, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

pub const HEIGHT: f32 = 22.0;
/// The narrowest a bar may be, for its name and its value both to be read.
const NARROWEST: f32 = 118.0;
const GAP: f32 = 6.0;
const FONT: f32 = 12.0;

/// Text cut off with dots where it would be wider than its room; how wide it came out.
pub fn short_text(painter: &Painter, at: Pos2, anchor: Align2, text: &str, size: f32, colour: egui::Color32, room: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    let galley = painter.layout_job(job);
    let rect = anchor.anchor_size(at, galley.size());
    let wide = rect.width();
    painter.galley(rect.min, galley, colour);
    wide
}

impl SynthTab {
    /// Settings side by side, as many to a row as there's room for, all of one width.
    pub(super) fn fields(&mut self, ui: &mut Ui, places: &[usize]) {
        self.fields_this_wide(ui, places, NARROWEST);
    }

    /// The same, for names so short, or so many to a row, that they can be `narrowest` wide.
    pub(super) fn fields_this_wide(&mut self, ui: &mut Ui, places: &[usize], narrowest: f32) {
        let room = ui.available_width();
        let columns = (((room + GAP) / (narrowest + GAP)) as usize).max(1);
        let width = ((room + GAP) / columns as f32 - GAP).min(220.0);
        for row in places.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for place in row {
                    self.setting(ui, *place, width);
                }
            });
        }
    }

    /// One setting, as what it is has it shown.
    pub(super) fn setting(&mut self, ui: &mut Ui, place: usize, width: f32) -> Response {
        match settings::unit(place) {
            Unit::Choice => self.choice(ui, place, width),
            Unit::Switch => self.tick(ui, place, width),
            _ => self.bar(ui, place, width),
        }
    }

    fn bar(&mut self, ui: &mut Ui, place: usize, width: f32) -> Response {
        let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
        let id = ui.make_persistent_id(("synth-setting", place));
        if self.typing(ui, id, rect) {
            return ui.interact(rect, id.with("under"), Sense::hover());
        }
        let response = ui.interact(rect, id, Sense::click_and_drag());
        if self.learning(place) {
            return self.draw_learning(ui, rect, response);
        }
        self.turn(ui, &response, place, width.max(160.0));
        let value = self.now.patch.get(place);
        let shown = settings::say(place, value);
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), settings::whole_label(place)));
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 4.0, theme::field());
        let x = |at: f64| egui::lerp(rect.left()..=rect.right(), at as f32);
        // From nothing, where that's in the middle.
        let nothing = if SETTINGS[place].low < 0.0 { settings::at(place, 0.0) } else { 0.0 };
        let at = settings::at(place, value);
        let filled = Rect::from_min_max(pos2(x(nothing.min(at)), rect.top()), pos2(x(nothing.max(at)), rect.bottom()));
        painter.rect_filled(filled, 4.0, theme::mix(theme::field(), theme::accent(), 0.3));
        self.outline(&painter, rect, &response);
        let mark = self.mark(ui, rect, id, place, response.hovered());
        let middle = rect.center().y;
        let wide = short_text(&painter, pos2(rect.right() - mark - 4.0, middle), Align2::RIGHT_CENTER, &shown, FONT, theme::text(), rect.width() - mark - 12.0);
        short_text(&painter, pos2(rect.left() + 7.0, middle), Align2::LEFT_CENTER, settings::label(place), FONT, theme::text_dim(), rect.width() - mark - wide - 16.0);
        self.menu(&response, id, place);
        response.on_hover_ui(|ui| about(ui, place))
    }

    fn outline(&self, painter: &Painter, rect: Rect, response: &Response) {
        let colour = if response.has_focus() { theme::accent() } else if response.hovered() || response.dragged() { theme::text_faint() } else { theme::border() };
        painter.rect_stroke(rect, 4.0, Stroke::new(1.0, colour), StrokeKind::Inside);
    }

    fn choice(&mut self, ui: &mut Ui, place: usize, width: f32) -> Response {
        let choices = settings::choices(place).unwrap_or_default();
        let now = self.now.patch.get(place) as usize;
        let mut chosen = now;
        let can_learn = settings::control(place).is_some();
        let id = ui.make_persistent_id(("synth-setting", place));
        let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
        if self.learning(place) {
            let response = ui.interact(rect, id, Sense::click());
            return self.draw_learning(ui, rect, response);
        }
        let mark = if can_learn { self.mark(ui, rect, id, place, ui.rect_contains_pointer(rect)) } else { 0.0 };
        let inner = Rect::from_min_max(rect.min, pos2(rect.right() - mark, rect.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.spacing_mut().interact_size.y = HEIGHT;
        let shown = choices.get(now).map_or("", |(shown, _)| shown);
        let response = egui::ComboBox::from_id_salt(("synth-choice", place))
            .width(inner.width())
            .truncate()
            .height(320.0)
            .selected_text(RichText::new(shown).size(FONT))
            .show_ui(&mut child, |ui| {
                for (i, (shown, _)) in choices.iter().enumerate() {
                    ui.selectable_value(&mut chosen, i, *shown);
                }
            })
            .response;
        if chosen != now {
            self.set(place, chosen as f32);
        }
        self.menu(&response, id, place);
        response.on_hover_ui(|ui| about(ui, place))
    }

    fn tick(&mut self, ui: &mut Ui, place: usize, width: f32) -> Response {
        // No wider than its words, so that its knob's mark is beside them.
        let words = ui.painter().layout_no_wrap(settings::label(place).to_string(), FontId::proportional(FONT), theme::text()).size().x;
        let width = width.min(words + 54.0);
        let id = ui.make_persistent_id(("synth-setting", place));
        let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
        if self.learning(place) {
            let response = ui.interact(rect, id, Sense::click());
            return self.draw_learning(ui, rect, response);
        }
        let mark = self.mark(ui, rect, id, place, ui.rect_contains_pointer(rect));
        let inner = Rect::from_min_max(rect.min, pos2(rect.right() - mark, rect.bottom()));
        let mut on = self.now.patch.get(place) >= 0.5;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let response = child.add(egui::Checkbox::new(&mut on, RichText::new(settings::label(place)).size(FONT)));
        if response.changed() {
            self.set(place, f32::from(u8::from(on)));
        }
        self.menu(&response, id, place);
        response.on_hover_ui(|ui| about(ui, place))
    }

    /// Drags, arrow keys and a double click on anything that stands for a setting. `across` is how far from one end
    /// to the other: to the right or up is more.
    pub(super) fn turn(&mut self, ui: &Ui, response: &Response, place: usize, across: f32) {
        let value = self.now.patch.get(place);
        if response.drag_started() {
            self.ui.dragging = Some((place, settings::at(place, value)));
        }
        if response.dragged()
            && let Some((which, at)) = &mut self.ui.dragging
            && *which == place
        {
            let by = response.drag_delta();
            let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
            *at = (*at + f64::from((by.x - by.y) / across * fine)).clamp(0.0, 1.0);
            if by != egui::Vec2::ZERO {
                let to = settings::value_at(place, *at);
                self.now.patch.set(place, if fine < 1.0 { to } else { settings::tidy(place, to) });
            }
        }
        if response.drag_stopped() {
            self.ui.dragging = None;
        }
        if response.clicked() {
            response.request_focus();
        }
        if response.double_clicked() {
            self.begin_typing(response.id, place);
        }
        if response.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            let (mut by, mut type_it) = (0i32, false);
            ui.input_mut(|i| {
                for (key, way) in [(Key::ArrowRight, 1), (Key::ArrowUp, 1), (Key::ArrowLeft, -1), (Key::ArrowDown, -1)] {
                    by += way * 5 * i.count_and_consume_key(Modifiers::NONE, key) as i32;
                    by += way * i.count_and_consume_key(Modifiers::SHIFT, key) as i32;
                }
                type_it = i.consume_key(Modifiers::NONE, Key::Enter);
            });
            if type_it {
                self.begin_typing(response.id, place);
            } else if by != 0 {
                let to = if SETTINGS[place].kind == Kind::Step || matches!(settings::unit(place), Unit::Key | Unit::Hundred) {
                    value + by.signum() as f32
                } else {
                    let to = settings::value_at(place, settings::at(place, value) + f64::from(by) * 0.002);
                    let tidied = settings::tidy(place, to);
                    if tidied == value { to } else { tidied }
                };
                self.set(place, to);
            }
        }
    }

    pub(super) fn begin_typing(&mut self, id: egui::Id, place: usize) {
        let shown = settings::say(place, self.now.patch.get(place));
        self.ui.typing = Some(super::Typing { id, place, text: shown.trim_start_matches('\u{d7}').to_string(), fresh: true });
        self.ui.dragging = None;
    }

    /// The box its value is being typed in, if it is.
    pub(super) fn typing(&mut self, ui: &mut Ui, id: egui::Id, rect: Rect) -> bool {
        let Some(super::Typing { place, text, fresh, .. }) = self.ui.typing.as_mut().filter(|t| t.id == id) else { return false };
        let place = *place;
        let mut out = egui::TextEdit::singleline(text).id(id.with("typed")).font(FontId::proportional(FONT)).margin(vec2(6.0, 3.0)).desired_width(rect.width());
        out = out.min_size(rect.size());
        let response = ui.put(rect, out);
        if std::mem::take(fresh) {
            response.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
            state.store(ui.ctx(), response.id);
        } else if !response.has_focus() {
            let typed = std::mem::take(text);
            self.ui.typing = None;
            if !ui.input(|i| i.key_pressed(Key::Escape))
                && let Some(value) = settings::read(place, &typed)
            {
                self.set(place, value);
            }
        }
        true
    }

    // Knobs.

    pub(super) fn learning(&self, place: usize) -> bool {
        self.learner.learning().is_some_and(|c| settings::control(place).is_some_and(|own| own.id == c.id))
    }

    fn draw_learning(&mut self, ui: &Ui, rect: Rect, response: Response) -> Response {
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, theme::selected());
        painter.rect_stroke(rect, 4.0, Stroke::new(1.5, theme::accent()), StrokeKind::Inside);
        let fader = self.learner.learning().is_some_and(|c| c.kind == crate::midi_learn::Kind::Fader);
        let words = if fader { tr("Turn a knob now\u{2026}") } else { tr("Press a pad or button now\u{2026}") };
        short_text(painter, rect.center(), Align2::CENTER_CENTER, words, FONT, theme::strong_text(), rect.width() - 8.0);
        if response.clicked() {
            self.learner.stop();
        }
        response.on_hover_text(tr("Click to cancel"))
    }

    /// The small round socket at the right of a setting, with the number of the controller it has; how wide it is.
    fn mark(&mut self, ui: &Ui, rect: Rect, id: egui::Id, place: usize, hovered: bool) -> f32 {
        let Some(control) = settings::control(place) else { return 0.0 };
        let learned = self.learner.learned(control.id);
        let number = learned.first().map(|(_, entry)| match &entry.source {
            Source::Knob { number, .. } | Source::Fine { number, .. } => number.to_string(),
            _ => "\u{2022}".to_string(),
        });
        let width = if number.is_some() { 24.0 } else { 15.0 };
        let place_ = Rect::from_min_max(pos2(rect.right() - width, rect.top()), rect.max);
        let response = ui.interact(place_, ui.make_persistent_id(("synth-knob", place)), Sense::click());
        let painter = ui.painter();
        match number {
            Some(number) => {
                let badge = place_.shrink2(vec2(2.0, 4.0));
                painter.rect_filled(badge, 5.0, theme::accent());
                let ink = if theme::accent().intensity() > 0.55 { egui::Color32::BLACK } else { egui::Color32::WHITE };
                painter.text(badge.center(), Align2::CENTER_CENTER, number, FontId::proportional(10.0), ink);
            }
            None => {
                let colour = if response.hovered() { theme::accent() } else if hovered { theme::text_dim() } else { theme::mix(theme::field(), theme::text_faint(), 0.6) };
                painter.circle_stroke(place_.center(), 3.5, Stroke::new(1.2, colour));
            }
        }
        if response.clicked() {
            self.learner.learn(*control);
        }
        self.menu(&response, id, place);
        response.on_hover_ui(|ui| {
            if learned.is_empty() {
                ui.label(tr("Assign controller"));
                ui.label(RichText::new(tr("Click, then turn the knob or move the slider that's to work this")).color(theme::text_dim()));
            }
            for (keyboard, entry) in &learned {
                ui.label(format!("{keyboard}: {}", entry.source.words()));
            }
            if !learned.is_empty() {
                ui.label(RichText::new(tr("Click to assign another. Right-click for how it works.")).color(theme::text_dim()));
            }
        });
        width
    }

    /// What a right click on a setting offers. `id` is the setting's own, where its value is typed.
    pub(super) fn menu(&mut self, response: &Response, id: egui::Id, place: usize) {
        crate::fit::context_menu(response, |ui| {
            ui.label(RichText::new(settings::whole_label(place)).strong());
            if let Some(control) = settings::control(place) {
                if ui.button(tr("Assign controller")).clicked() {
                    self.learner.learn(*control);
                    ui.close();
                }
                if !self.learner.learned(control.id).is_empty() {
                    if ui.button(tr("Take the controller off this")).clicked() {
                        self.learner.forget(control.id);
                        ui.close();
                    }
                    ui.separator();
                    self.learner.how_it_works(ui, control);
                }
                ui.separator();
            }
            if settings::choices(place).is_none() && ui.button(tr("Type a value\u{2026}")).clicked() {
                self.begin_typing(id, place);
                ui.close();
            }
            let usual = SETTINGS[place].usual;
            let gone = matches!(belongs(place), Belongs::Join(..)) || (0..patch::OPS).any(|i| op(i, HEARD) == place);
            let words = if gone { tr("Take it away").to_string() } else { tf!("Put back to {}", settings::say(place, usual)) };
            if ui.add_enabled(self.now.patch.get(place) != usual, egui::Button::new(words)).clicked() {
                self.set(place, usual);
                ui.close();
            }
        });
    }
}

/// What a setting is, when it's pointed at.
fn about(ui: &mut Ui, place: usize) {
    ui.set_max_width(300.0);
    ui.label(RichText::new(settings::whole_label(place)).strong());
    let words = settings::about(place);
    if !words.is_empty() {
        ui.label(words);
    }
    if settings::choices(place).is_none() {
        ui.label(RichText::new(tr("Drag it (with Shift, finely), or double-click to type. Right-click for more.")).color(theme::text_dim()));
    }
}

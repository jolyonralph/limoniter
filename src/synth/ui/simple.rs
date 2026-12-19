//! The Simple page: six large knobs that work on any sound, and *Surprise me*.

use super::super::SynthTab;
use super::super::settings;
use crate::fm::patch::*;
use crate::theme;
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Sense, Shape, Stroke, Ui, pos2, vec2};

const SIX: [usize; 6] = [BRIGHTNESS, BITE, SIMPLE_ATTACK, SIMPLE_RELEASE, WIDTH, SPACE];
/// A knob's ends, in turns from straight down.
const FROM: f32 = 0.125;
const TO: f32 = 0.875;

impl SynthTab {
    pub(super) fn simple(&mut self, ui: &mut Ui) {
        let room = ui.available_size();
        let across = if room.x < 660.0 { 3 } else { 6 };
        let rows = 6 / across;
        // The pictures have a third, and the knobs what's left when the buttons are in.
        let pictures = (room.y * 0.3).clamp(64.0, 260.0);
        let knobs = room.y - pictures - 34.0 - 36.0;
        let each = vec2((room.x / across as f32).min(290.0), (knobs / rows as f32).max(110.0));
        let spare = (room.x - each.x * across as f32) / 2.0;
        for row in SIX.chunks(across) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(spare);
                for place in row {
                    ui.allocate_ui_with_layout(each, Layout::top_down(Align::Center), |ui| {
                        ui.set_min_size(each);
                        self.knob(ui, *place, each.y);
                    });
                }
            });
        }
        ui.horizontal(|ui| {
            // In the middle, as near as can be told: it's as wide as it was.
            let id = ui.scope_id().with("synth-surprise");
            let was: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(290.0);
            ui.add_space(((ui.available_width() - was) / 2.0).max(0.0));
            let from = ui.cursor().left();
            self.surprise_buttons(ui, true);
            let wide = ui.min_rect().right() - from;
            ui.data_mut(|d| d.insert_temp(id, wide));
        });
        ui.add_space(8.0);
        self.pictures(ui, pictures);
    }

    fn knob(&mut self, ui: &mut Ui, place: usize, height: f32) {
        ui.spacing_mut().item_spacing.y = 4.0;
        // What's round it: its name, its value and its button.
        let radius = ((height - 24.0 - 20.0 - 30.0 - 16.0) / 2.0).min(ui.available_width() * 0.38).clamp(18.0, 108.0);
        ui.add_space(((height - radius * 2.0 - 96.0) / 2.0).max(0.0));
        ui.label(egui::RichText::new(settings::label(place)).size(15.0).color(theme::strong_text()));
        ui.add_space(5.0);
        let (rect, _) = ui.allocate_exact_size(vec2(radius * 2.0, radius * 2.0), Sense::hover());
        let id = ui.make_persistent_id(("synth-knob-large", place));
        let value = self.now.patch.get(place);
        let at = settings::at(place, value) as f32;
        let response = ui.interact(rect, id, Sense::click_and_drag());
        self.turn(ui, &response, place, 220.0);
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), settings::whole_label(place)));
        let painter = ui.painter();
        let centre = rect.center();
        let wide = (radius * 0.11).max(3.0);
        let around = |turn: f32, far: f32| {
            let a = turn * std::f32::consts::TAU;
            pos2(centre.x - a.sin() * far, centre.y + a.cos() * far)
        };
        let arc = |from: f32, to: f32, far: f32| -> Vec<egui::Pos2> { (0..=48).map(|i| around(egui::lerp(from..=to, i as f32 / 48.0), far)).collect() };
        let ring = radius - wide / 2.0 - 1.0;
        let turn = egui::lerp(FROM..=TO, at);
        painter.add(Shape::line(arc(FROM, TO, ring), Stroke::new(wide, theme::mix(theme::window(), theme::text_faint(), 0.35))));
        // From the middle, where the sound is as it was made.
        if (turn - 0.5).abs() > 0.002 {
            painter.add(Shape::line(arc(0.5, turn, ring), Stroke::new(wide, theme::accent())));
        }
        let cap = radius - wide * 2.4;
        let lit = response.hovered() || response.dragged();
        let face = theme::mix(theme::field(), theme::ribbon(), 0.5);
        painter.circle_filled(centre + vec2(0.0, radius * 0.04), cap, Color32::from_black_alpha(if theme::is_light() { 28 } else { 80 }));
        painter.circle(centre, cap, face, Stroke::new(if response.has_focus() { 2.0 } else { 1.0 }, if response.has_focus() { theme::accent() } else if lit { theme::text_dim() } else { theme::border() }));
        painter.line_segment([around(turn, cap * 0.45), around(turn, cap * 0.88)], Stroke::new((radius * 0.07).max(2.5), theme::accent()));
        painter.line_segment([around(0.5, radius + 1.0), around(0.5, radius + 5.0)], Stroke::new(1.5, theme::text_faint()));

        let (value_rect, _) = ui.allocate_exact_size(vec2(70.0, 20.0), Sense::hover());
        if !self.typing(ui, id, value_rect) {
            let click = ui.interact(value_rect, id.with("value"), Sense::click());
            if click.clicked() {
                self.begin_typing(id, place);
            }
            ui.painter().text(value_rect.center(), Align2::CENTER_CENTER, settings::say(place, value), FontId::proportional(14.0), theme::text());
        }
        self.menu(&response, id, place);
        response.on_hover_ui(|ui| {
            ui.set_max_width(280.0);
            ui.label(format!("{}. {}", settings::about(place), crate::i18n::tr("50% is the sound as it was made.")));
        });
        if let Some(control) = settings::control(place) {
            // In the middle under it, as wide as it was last time.
            let wide_id = id.with("wide");
            let was: f32 = ui.data(|d| d.get_temp(wide_id)).unwrap_or(110.0);
            let room = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(((room - was) / 2.0).max(0.0));
                let from = ui.cursor().left();
                let now = self.place(control);
                self.learner.assign_button(ui, control, now);
                let wide = ui.min_rect().right() - from;
                ui.data_mut(|d| d.insert_temp(wide_id, wide));
            });
        }
    }
}

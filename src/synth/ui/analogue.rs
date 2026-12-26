//! The analogue synthesizer's side of the Full page: what goes into the filter, from the top down. Its settings after
//! that are `full`'s, as FM's are.

use super::super::SynthTab;
use super::super::settings::shape_name;
use super::operators::{colour, draw_line};
use crate::fm::analogue::drawn;
use crate::fm::patch::{Shape, *};
use crate::i18n::{tf, tr};
use crate::theme;
use eframe::egui::{self, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

impl SynthTab {
    /// The three oscillators, each its waves and four settings, and the noise.
    pub(super) fn oscillators(&mut self, ui: &mut Ui, size: Vec2) {
        ScrollArea::vertical().id_salt("synth-oscillators").max_height(size.y).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(size.x - 8.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
            self.simple_moved(ui);
            // What room there is goes to the pictures of the waves.
            let pictures = ((size.y - 230.0) / 3.0).clamp(26.0, 64.0);
            for i in 0..OSCS {
                self.oscillator(ui, i, pictures);
            }
            Self::heading(ui, tr("Noise and drift"));
            self.fields(ui, &[NOISE, NOISE_SOFT, DRIFT]);
        });
    }

    fn oscillator(&mut self, ui: &mut Ui, i: usize, height: f32) {
        let place = osc(i, O_WAVE);
        let on = self.now.patch.get(osc(i, O_LEVEL)) > 0.0;
        let words = if on { tf!("Oscillator {}", i + 1) } else { tf!("Oscillator {}: off, until it has a level", i + 1) };
        ui.label(RichText::new(words).size(12.0).color(if on { colour(i) } else { theme::text_faint() }));
        let now = self.now.patch.get(place) as usize;
        let pulse = self.now.patch.get(osc(i, O_PULSE));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let count = Shape::ALL.len() as f32;
            let wide = ((ui.available_width() - 4.0 * (count - 1.0)) / count).max(30.0);
            for (n, shape) in Shape::ALL.into_iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(vec2(wide, height), Sense::click());
                let chosen = now == n;
                let painter = ui.painter();
                painter.rect_filled(rect, 4.0, if chosen { theme::selected() } else { theme::field() });
                if chosen || response.hovered() || response.has_focus() {
                    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, if chosen || response.has_focus() { theme::accent() } else { theme::text_faint() }), StrokeKind::Inside);
                }
                let line = Stroke::new(1.6, if chosen && on { colour(i) } else { theme::text_dim() });
                // Not stretched so far that a saw is a slope.
                let picture = egui::Rect::from_center_size(rect.center(), vec2((rect.width() - 14.0).min(height * 1.8), rect.height() - 12.0));
                draw_line(painter, picture, line, |x| drawn(shape, pulse, f64::from(x)) as f32);
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, shape_name(shape)));
                let response = response.on_hover_text(shape_name(shape));
                if response.clicked() {
                    self.set(place, n as f32);
                }
                let id = response.id;
                self.menu(&response, id, place);
            }
        });
        let settings = [osc(i, O_LEVEL), osc(i, O_SEMITONES), osc(i, O_FINE), osc(i, O_PULSE)];
        // A width is only a pulse's.
        self.fields(ui, &settings[..if Shape::of(now as f32) == Shape::Pulse { 4 } else { 3 }]);
        if i == 1 {
            self.setting(ui, SYNC, 260.0);
        }
        ui.add_space(3.0);
    }
}

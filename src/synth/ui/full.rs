//! The Full page: the operators and what's sounding at the left, and the settings of whatever's chosen at the right.
//! With room for it, the operator chosen and another part of the sound are side by side.

use super::super::settings::{self, wave_name};
use super::super::{Section, SynthTab, arrange};
use super::envelope::Whose;
use super::operators::{colour, draw_wave};
use crate::fm::patch::*;
use crate::i18n::{tf, tr};
use crate::theme;
use eframe::egui::{self, Align, Button, Layout, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};

/// The right side is in two from this width.
const TWO: f32 = 900.0;

impl SynthTab {
    pub(super) fn full(&mut self, ui: &mut Ui) {
        let room = ui.available_size();
        let analogue = self.synth() == Synth::Analogue;
        let left = (room.x * 0.43).clamp(300.0, 760.0);
        ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui_with_layout(vec2(left, room.y), Layout::top_down(Align::Min), |ui| {
                let pictures = (room.y * 0.22).clamp(56.0, 180.0);
                if analogue {
                    let height = ui.available_height() - pictures - 6.0;
                    self.oscillators(ui, vec2(left, height.max(150.0)));
                } else {
                    self.arrangements(ui);
                    let height = ui.available_height() - pictures - 6.0;
                    self.operators(ui, vec2(left, height.max(150.0)));
                }
                self.pictures(ui, pictures);
            });
            let right = vec2(ui.available_width(), room.y);
            ui.allocate_ui_with_layout(right, Layout::top_down(Align::Min), |ui| {
                let two = right.x >= TWO;
                self.sections(ui, two);
                let height = ui.available_height();
                if two {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 18.0;
                        let half = (ui.available_width() - 18.0) / 2.0;
                        self.scrolled(ui, half, height, if analogue { Section::Filter } else { Section::Operator });
                        let other = self.beside();
                        self.scrolled(ui, half, height, other);
                    });
                } else {
                    let section = self.alone();
                    self.scrolled(ui, right.x, height, section);
                }
            });
        });
    }

    /// What's beside the operator when there's room for two and only it's been chosen.
    fn beside(&self) -> Section {
        match (self.synth(), self.section) {
            // The filter's always there.
            (Synth::Analogue, Section::Operator | Section::Filter) => Section::Loudness,
            (Synth::Fm, Section::Operator | Section::Loudness) => Section::Filter,
            (_, section) => section,
        }
    }

    /// What's shown when there's only room for one.
    fn alone(&self) -> Section {
        match (self.synth(), self.section) {
            (Synth::Analogue, Section::Operator) => Section::Filter,
            (Synth::Fm, Section::Loudness) => Section::Operator,
            (_, section) => section,
        }
    }

    fn scrolled(&mut self, ui: &mut Ui, width: f32, height: f32, section: Section) {
        ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
            // Each section, and each operator, is where it was left.
            ScrollArea::vertical().id_salt(("synth-section", section as u8)).max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(width - 10.0);
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                match section {
                    Section::Operator => self.operator(ui),
                    Section::Filter => self.filter(ui),
                    Section::Loudness => self.loudness(ui),
                    Section::Pitch => self.pitch(ui),
                    Section::Waves => self.slow_waves(ui),
                    Section::Routes => self.routes(ui),
                    Section::Whole => self.whole(ui),
                }
            });
        });
    }

    /// The row over the operators: the arrangement they're in.
    fn arrangements(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let now = arrange::of(&self.now.patch);
            let words = now.map_or_else(|| tr("Your own arrangement").to_string(), |n| tf!("DX7's arrangement {}", n + 1));
            let button = crate::fit::menu_button(ui, words, |ui| {
                ui.label(RichText::new(tr("Begin from one of the DX7's 32. Only the joins and what's heard change.")).color(theme::text_dim()));
                let mut chosen = None;
                egui::Grid::new("synth-arrangements").num_columns(8).spacing([4.0, 4.0]).show(ui, |ui| {
                    for (n, a) in arrange::ALL.iter().enumerate() {
                        let (rect, response) = ui.allocate_exact_size(vec2(66.0, 62.0), Sense::click());
                        let on = now == Some(n);
                        let painter = ui.painter();
                        painter.rect_filled(rect, 4.0, if on || response.hovered() { theme::selected() } else { theme::field() });
                        if on || response.has_focus() {
                            painter.rect_stroke(rect, 4.0, Stroke::new(1.5, theme::accent()), StrokeKind::Inside);
                        }
                        painter.text(rect.min + vec2(4.0, 2.0), egui::Align2::LEFT_TOP, n + 1, egui::FontId::proportional(10.0), theme::text_dim());
                        super::operators::small(painter, rect.shrink2(vec2(5.0, 7.0)).translate(vec2(0.0, 3.0)), a);
                        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tf!("DX7's arrangement {}", n + 1)));
                        if response.clicked() {
                            chosen = Some(n);
                        }
                        if n % 8 == 7 {
                            ui.end_row();
                        }
                    }
                });
                if let Some(n) = chosen {
                    self.arrange(n);
                    ui.close();
                }
            });
            if std::mem::take(&mut self.ui.show_arrangements) {
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button.response));
            }
            self.simple_moved(ui);
        });
    }

    /// The simple controls are over whatever's here, so it isn't a puzzle why it sounds as it does.
    pub(super) fn simple_moved(&mut self, ui: &mut Ui) {
        let used = [BRIGHTNESS, BITE, SIMPLE_ATTACK, SIMPLE_RELEASE, WIDTH, SPACE].into_iter().filter(|p| self.now.patch.get(*p) != 0.5).count();
        if used > 0 {
            let words = tf!("Simple's controls: {} moved", used);
            if ui.add(Button::new(RichText::new(words).color(theme::accent())).small()).on_hover_text(tr("They're working on top of what's here. Click to put them back to the middle")).clicked() {
                for place in [BRIGHTNESS, BITE, SIMPLE_ATTACK, SIMPLE_RELEASE, WIDTH, SPACE] {
                    self.set(place, 0.5);
                }
            }
        }
    }

    fn sections(&mut self, ui: &mut Ui, two: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let analogue = self.synth() == Synth::Analogue;
            for i in 0..if analogue { 0 } else { OPS } {
                let on = self.chosen == i && (two || self.section == Section::Operator);
                let words = RichText::new((i + 1).to_string()).strong().color(if on { theme::strong_text() } else { theme::text() });
                let response = ui.add(Button::selectable(on, words).frame_when_inactive(true).min_size(vec2(26.0, 24.0))).on_hover_text(tf!("Operator {}", i + 1));
                ui.painter().line_segment([response.rect.left_bottom() + vec2(5.0, -2.5), response.rect.right_bottom() + vec2(-5.0, -2.5)], Stroke::new(2.0, colour(i)));
                if response.clicked() {
                    self.chosen = i;
                    if !two {
                        self.section = Section::Operator;
                    }
                }
            }
            if !analogue {
                ui.add_space(6.0);
            }
            let shown = if two { self.beside() } else { self.alone() };
            for (section, words) in [(Section::Filter, tr("Filter")), (Section::Loudness, tr("Loudness")), (Section::Pitch, tr("Pitch")), (Section::Waves, tr("Slow waves")), (Section::Routes, tr("Routes")), (Section::Whole, tr("Whole sound"))] {
                // The analogue synthesizer's filter needs no button when it's always there, and FM has no loudness of its own.
                if section == Section::Loudness && !analogue || section == Section::Filter && analogue && two {
                    continue;
                }
                if ui.add(Button::selectable(shown == section, words).frame_when_inactive(true).min_size(vec2(0.0, 24.0))).clicked() {
                    self.section = section;
                }
            }
        });
    }

    pub(super) fn heading(ui: &mut Ui, words: &str) {
        ui.add_space(3.0);
        ui.label(RichText::new(words).size(12.0).color(theme::text_dim()));
    }

    fn operator(&mut self, ui: &mut Ui) {
        let i = self.chosen;
        // The waves as pictures, the whole row one setting.
        let place = op(i, WAVE);
        let now = self.now.patch.get(place);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            let wide = ((ui.available_width() - 35.0) / 12.0).floor().clamp(34.0, 52.0);
            for (n, wave) in Wave::ALL.into_iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(vec2(wide, 24.0), Sense::click());
                let on = now as usize == n;
                let painter = ui.painter();
                painter.rect_filled(rect, 4.0, if on { theme::selected() } else { theme::field() });
                if on || response.hovered() || response.has_focus() {
                    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, if on || response.has_focus() { theme::accent() } else { theme::text_faint() }), StrokeKind::Inside);
                }
                draw_wave(painter, rect.shrink2(vec2(6.0, 6.0)), wave, Stroke::new(1.5, if on { colour(i) } else { theme::text_dim() }));
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, wave_name(wave)));
                let response = response.on_hover_text(wave_name(wave));
                if response.clicked() {
                    self.set(place, n as f32);
                }
                let id = response.id;
                self.menu(&response, id, place);
            }
        });
        let pitch = if self.now.patch.get(op(i, FIXED)) >= 0.5 { HERTZ } else { RATIO };
        self.fields(ui, &[op(i, FIXED), op(i, pitch), op(i, FINE), op(i, PHASE), op(i, LEVEL), op(i, HEARD), op(i, PAN)]);
        Self::heading(ui, &tf!("How far operator {} pushes", i + 1));
        self.fields_this_wide(ui, &std::array::from_fn::<usize, OPS, _>(|to| joins(i, to)), 84.0);
        self.envelope_part(ui, Whose::Operator(i), tr("Envelope"));
        Self::heading(ui, tr("By touch and by key"));
        self.fields(ui, &[op(i, TOUCH), op(i, TOUCH_SPEED), op(i, KEY_POINT), op(i, KEY_BELOW), op(i, KEY_ABOVE), op(i, KEY_SPEED)]);
    }

    fn envelope_part(&mut self, ui: &mut Ui, whose: Whose, words: &str) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(words).size(12.0).color(theme::text_dim()));
            self.setting(ui, whose.place(FOUR_RATES), 120.0);
        });
        let height = (ui.ctx().content_rect().height() * 0.15).clamp(96.0, 240.0);
        self.envelope(ui, whose, height);
        self.envelope_fields(ui, whose);
    }

    fn loudness(&mut self, ui: &mut Ui) {
        self.envelope_part(ui, Whose::Loudness, tr("Loudness envelope"));
        self.fields(ui, &[TOUCHED, VOLUME, PANNING]);
    }

    fn filter(&mut self, ui: &mut Ui) {
        if self.synth() == Synth::Analogue {
            Self::heading(ui, tr("Ladder filter"));
            self.fields(ui, &[CUTOFF, RESONANCE, FOLLOW, FILTER_DEPTH, DRIVE]);
            if self.now.patch.get(RESONANCE) > 0.9 {
                ui.label(RichText::new(tr("It whistles by itself. With Follow keys at 100% it can be played.")).color(theme::text_faint()));
            }
            self.envelope_part(ui, Whose::Filter, tr("Filter's envelope"));
            return;
        }
        self.fields(ui, &[FILTER, STEEP, CUTOFF, RESONANCE, FOLLOW, FILTER_DEPTH]);
        if self.now.patch.get(FILTER) == 0.0 {
            ui.label(RichText::new(tr("There's no filter until a kind is chosen. Its envelope can still be a route's.")).color(theme::text_faint()));
        }
        self.envelope_part(ui, Whose::Filter, tr("Filter's envelope"));
    }

    fn pitch(&mut self, ui: &mut Ui) {
        self.fields(ui, &[TUNE, BEND_RANGE, GLIDE]);
        self.setting(ui, LEGATO, 260.0);
        self.setting(ui, MONO, 260.0);
        self.fields(ui, &[PITCH_DEPTH, PITCH_CENTRE]);
        if self.now.patch.get(PITCH_DEPTH) == 0.0 {
            ui.label(RichText::new(tr("The envelope moves nothing while its depth is 0.")).color(theme::text_faint()));
        }
        self.envelope_part(ui, Whose::Pitch, tr("Pitch envelope"));
    }

    fn slow_waves(&mut self, ui: &mut Ui) {
        for i in 0..LFOS {
            Self::heading(ui, &tf!("Slow wave {}", i + 1));
            self.fields(ui, &[LFO_WAVE, LFO_RATE, LFO_DELAY, LFO_FADE, LFO_PHASE].map(|s| lfo(i, s)));
            self.setting(ui, lfo(i, LFO_SYNC), 200.0);
            // Where it's sent, so it isn't a puzzle why it does nothing.
            let source = if i == 0 { Source::Lfo1 } else { Source::Lfo2 } as usize as f32;
            let to: Vec<String> = (0..ROUTES)
                .filter(|r| (self.now.patch.get(route(*r, FROM)) == source || self.now.patch.get(route(*r, BY)) == source) && self.now.patch.get(route(*r, AMOUNT)) != 0.0)
                .map(|r| settings::whole_label(self.now.patch.get(route(r, TO)) as usize))
                .collect();
            let words = if to.is_empty() { tr("It moves nothing yet: send it somewhere in Routes.").to_string() } else { tf!("It moves: {}", to.join(", ")) };
            ui.label(RichText::new(words).color(theme::text_faint()));
            ui.add_space(6.0);
        }
    }

    fn routes(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(tr("Each takes one thing, multiplied by another if you like, and moves a setting with it.")).color(theme::text_dim()));
        let room = ui.available_width() - 10.0 - 18.0 - GAPS;
        let (source, to, amount) = (room * 0.24, room * 0.3, room * 0.22);
        for r in 0..ROUTES {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_sized(vec2(10.0, 22.0), egui::Label::new(RichText::new((r + 1).to_string()).color(theme::text_dim())));
                self.setting(ui, route(r, FROM), source);
                ui.add_sized(vec2(8.0, 22.0), egui::Label::new(RichText::new("\u{d7}").color(theme::text_dim())));
                self.setting(ui, route(r, BY), source);
                self.target(ui, r, to);
                self.setting(ui, route(r, AMOUNT), amount);
            });
        }
        ui.label(RichText::new(tr("What goes in steps, such as a wave, can't be moved.")).color(theme::text_faint()));
    }

    /// What a route moves, from a menu of every setting in its groups.
    fn target(&mut self, ui: &mut Ui, r: usize, width: f32) {
        let place = route(r, TO);
        let now = self.now.patch.get(place) as usize;
        let moves = |p: usize| SETTINGS[p].kind != Kind::Step;
        let analogue = self.synth() == Synth::Analogue;
        let used = self.now.patch.get(route(r, FROM)) != 0.0;
        let words = if moves(now) { settings::whole_label(now) } else { tr("Choose what it moves").to_string() };
        let mut chosen = None;
        ui.allocate_ui_with_layout(vec2(width, 22.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            let text = RichText::new(words.clone()).size(12.0).color(if used { theme::text() } else { theme::text_faint() });
            let button = ui.add(Button::new(text).truncate().min_size(vec2(width, 22.0))).on_hover_text(words);
            crate::fit::popup_menu(&button, |ui| {
                let mut group = |ui: &mut Ui, words: &str, places: &mut dyn Iterator<Item = usize>| {
                    crate::fit::menu_button(ui, words, |ui| {
                        for p in places.filter(|p| moves(*p)) {
                            if ui.selectable_label(p == now, settings::label(p)).clicked() {
                                chosen = Some(p);
                                ui.close();
                            }
                        }
                    });
                };
                group(ui, tr("Pitch"), &mut [TUNE, GLIDE, BEND_RANGE, PITCH_DEPTH].into_iter());
                group(ui, tr("Filter"), &mut [CUTOFF, RESONANCE, FOLLOW, FILTER_DEPTH].into_iter());
                group(ui, tr("Whole sound"), &mut [VOLUME, PANNING, DETUNE, SPREAD, DRIVE, PHASER, PHASER_RATE, PHASER_AGAIN, CHORUS, REVERB, ECHO, ECHO_TIME, ECHO_AGAIN, ECHO_TONE].into_iter());
                if analogue {
                    group(ui, tr("Noise and drift"), &mut [NOISE, NOISE_SOFT, DRIFT].into_iter());
                }
                group(ui, tr("Simple controls"), &mut [BRIGHTNESS, BITE, SIMPLE_ATTACK, SIMPLE_RELEASE, WIDTH, SPACE].into_iter());
                ui.separator();
                for i in 0..if analogue { OSCS } else { 0 } {
                    group(ui, &tf!("Oscillator {}", i + 1), &mut (O_WAVE..=O_PULSE).map(|s| osc(i, s)));
                }
                for i in 0..if analogue { 0 } else { OPS } {
                    group(ui, &tf!("Operator {}", i + 1), &mut (WAVE..=KEY_SPEED).map(|s| op(i, s)).chain((0..OPS).map(|to| joins(i, to))));
                }
                ui.separator();
                for i in 0..LFOS {
                    group(ui, &tf!("Slow wave {}", i + 1), &mut (LFO_WAVE..=LFO_SYNC).map(|s| lfo(i, s)));
                }
            });
        });
        if let Some(to) = chosen {
            self.set(place, to as f32);
        }
    }

    fn whole(&mut self, ui: &mut Ui) {
        self.fields(ui, &[VOLUME, PANNING]);
        Self::heading(ui, tr("Copies of each note"));
        self.fields(ui, &[UNISON, DETUNE, SPREAD]);
        Self::heading(ui, tr("Effects"));
        self.fields(ui, &[DRIVE, CHORUS, REVERB]);
        self.fields(ui, &[PHASER, PHASER_RATE, PHASER_AGAIN]);
        self.fields(ui, &[ECHO, ECHO_TIME, ECHO_AGAIN, ECHO_TONE]);
        Self::heading(ui, tr("Simple controls"));
        self.fields(ui, &[BRIGHTNESS, BITE, SIMPLE_ATTACK, SIMPLE_RELEASE, WIDTH, SPACE]);
    }
}

/// The gaps between a route's parts, in all.
const GAPS: f32 = 30.0;

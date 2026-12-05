//! The Gradient maker's window contents: the stop bar, the target, mix and dither, and the three tabs. What they hold
//! and write is `gradient_maker`; this only draws them and says what's been asked for.

use crate::colour_picker::Machine;
use crate::gradient::{Ease, Mix, Rgb};
use crate::gradient_css::{Kind, Scale};
use crate::gradient_maker::{AmigaAs, Asked, Drag, Format, Maker, Tab, Target};
use crate::i18n::{tf, tr};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};

/// What the window needs to know about the editor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Env {
    /// A Paint picture is in front, so a range can go into its palette.
    pub paint: bool,
}

const BAR_WIDTH: f32 = 520.0;
const PAD: f32 = 10.0;
const TOP: f32 = 16.0;
const STRIP: f32 = 34.0;
const BOTTOM: f32 = 22.0;

fn c32(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn target_name(target: Target) -> String {
    match target {
        Target::Web => tr("The web (full colour)").to_string(),
        Target::Machine(m) => tr(m.name()).to_string(),
    }
}

impl Maker {
    pub fn draw(&mut self, ui: &mut Ui, env: Env) -> Option<Asked> {
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("For"));
            let mut target = self.target;
            egui::ComboBox::from_id_salt("gradient-target").selected_text(target_name(target)).width(230.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut target, Target::Web, target_name(Target::Web));
                for m in Machine::ALL {
                    ui.selectable_value(&mut target, Target::Machine(m), target_name(Target::Machine(m)));
                }
            });
            self.set_target(target);
            ui.label(tr("Mixed in"));
            let mut mix = self.gradient.mix;
            egui::ComboBox::from_id_salt("gradient-mix").selected_text(tr(mix.name())).width(190.0).show_ui(ui, |ui| {
                for m in Mix::ALL {
                    ui.selectable_value(&mut mix, m, tr(m.name()));
                }
            });
            if mix != self.gradient.mix {
                self.set_mix(mix);
            }
            let mut dither = self.dither;
            if ui.checkbox(&mut dither, tr("Dither lines")).on_hover_text(tr("Lines alternate between the two nearest colours the machine has, in proportion, as raster bars fake the shades between")).changed() {
                self.set_dither(dither);
            }
        });
        ui.add_space(4.0);
        self.stop_bar(ui);
        self.stop_controls(ui);
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Web, tr("CSS and the web"));
            ui.selectable_value(&mut self.tab, Tab::Range, tr("Palette range"));
            ui.selectable_value(&mut self.tab, Tab::Lines, tr("Per line"));
        });
        ui.add_space(2.0);
        match self.tab {
            Tab::Web => self.web_tab(ui, &mut asked),
            Tab::Range => self.range_tab(ui, env, &mut asked),
            Tab::Lines => self.lines_tab(ui, &mut asked),
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.save_if_changed();
        }
        asked
    }

    /// The bar: what the target shows, a marker for each stop under it and a diamond over each gap's midpoint. A click
    /// adds a stop, dragging moves one (off the bar takes it away), Delete takes the chosen one away.
    fn stop_bar(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(vec2(BAR_WIDTH, TOP + STRIP + BOTTOM), Sense::click_and_drag());
        let (left, width) = (rect.min.x + PAD, rect.width() - 2.0 * PAD);
        let x_of = |t: f32| left + t * width;
        let t_of = |x: f32| ((x - left) / width).clamp(0.0, 1.0);
        let strip = Rect::from_min_max(pos2(left, rect.min.y + TOP), pos2(left + width, rect.min.y + TOP + STRIP));
        let painter = ui.painter_at(rect.expand(2.0));
        // What the target shows, a column of it to each pixel.
        let columns = width as usize;
        for (i, c) in self.shown(columns).iter().enumerate() {
            painter.rect_filled(Rect::from_min_max(pos2(strip.min.x + i as f32, strip.min.y), pos2(strip.min.x + i as f32 + 1.0, strip.max.y)), 0.0, c32(c.rgb));
        }
        painter.rect_stroke(strip, 0.0, Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Outside);
        let stops = self.gradient.sorted();
        // Where things are, for the pointer.
        let diamonds: Vec<f32> = stops.windows(2).map(|p| x_of(p[0].at + (p[1].at - p[0].at) * p[0].mid)).collect();
        let hit = |p: Pos2| -> Option<Drag> {
            if p.y < strip.min.y {
                diamonds.iter().enumerate().map(|(i, x)| (i, (x - p.x).abs())).filter(|(_, d)| *d < 9.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| Drag::Mid(i))
            } else if p.y > strip.center().y {
                stops.iter().enumerate().map(|(i, s)| (i, (x_of(s.at) - p.x).abs())).filter(|(_, d)| *d < 9.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| Drag::Stop(i))
            } else {
                None
            }
        };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let pressed = ui.input(|i| i.pointer.primary_pressed());
        if pressed && let Some(p) = pointer.filter(|p| rect.contains(*p)) {
            self.drag = hit(p);
            if let Some(Drag::Stop(i)) = self.drag {
                self.selected = Some(i);
            }
            if let Some(Drag::Mid(i)) = self.drag {
                self.selected = Some(i);
            }
        }
        let mut leaving = false;
        if let (Some(drag), Some(p)) = (self.drag, pointer)
            && ui.input(|i| i.pointer.primary_down())
        {
            {
                match drag {
                    Drag::Stop(i) => {
                        leaving = p.y < rect.min.y - 36.0 || p.y > rect.max.y + 36.0;
                        if !leaving {
                            let place = self.move_stop(i, t_of(p.x));
                            self.drag = Some(Drag::Stop(place));
                        }
                    }
                    Drag::Mid(i) => {
                        if let (Some(a), Some(b)) = (stops.get(i), stops.get(i + 1))
                            && b.at > a.at
                        {
                            let share = ((t_of(p.x) - a.at) / (b.at - a.at)).clamp(0.02, 0.98);
                            self.gradient.stops.sort_by(|x, y| x.at.total_cmp(&y.at));
                            self.gradient.stops[i].mid = share;
                        }
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        if ui.input(|i| i.pointer.primary_released()) {
            if let (Some(Drag::Stop(i)), Some(p)) = (self.drag, pointer)
                && (p.y < rect.min.y - 36.0 || p.y > rect.max.y + 36.0)
            {
                self.remove_stop(i);
            }
            self.drag = None;
        }
        if response.clicked()
            && let Some(p) = response.interact_pointer_pos()
            && hit(p).is_none()
            && p.y >= rect.min.y + TOP * 0.5
        {
            self.add_stop(t_of(p.x));
        }
        if response.double_clicked()
            && let Some(Drag::Mid(i)) = response.interact_pointer_pos().and_then(hit)
        {
            self.gradient.stops.sort_by(|x, y| x.at.total_cmp(&y.at));
            if let Some(stop) = self.gradient.stops.get_mut(i) {
                stop.mid = 0.5;
            }
        }
        if ui.rect_contains_pointer(ui.max_rect()) && !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Delete)) && let Some(i) = self.selected {
            self.remove_stop(i);
        }
        // The diamonds and markers.
        let strong = ui.visuals().strong_text_color();
        let stops = self.gradient.sorted();
        for (i, pair) in stops.windows(2).enumerate() {
            let x = x_of(pair[0].at + (pair[1].at - pair[0].at) * pair[0].mid);
            let y = rect.min.y + TOP / 2.0;
            let on = self.selected == Some(i) || self.drag == Some(Drag::Mid(i));
            let points = vec![pos2(x, y - 6.0), pos2(x + 6.0, y), pos2(x, y + 6.0), pos2(x - 6.0, y)];
            painter.add(Shape::convex_polygon(points, if on { strong } else { ui.visuals().widgets.inactive.bg_fill }, Stroke::new(1.0, strong)));
        }
        for (i, stop) in stops.iter().enumerate() {
            let x = x_of(stop.at);
            let on = self.selected == Some(i);
            let fade = leaving && on;
            painter.add(Shape::convex_polygon(vec![pos2(x, strip.max.y + 1.0), pos2(x + 5.0, strip.max.y + 7.0), pos2(x - 5.0, strip.max.y + 7.0)], if on { strong } else { ui.visuals().text_color() }, Stroke::NONE));
            let swatch = Rect::from_min_size(pos2(x - 7.0, strip.max.y + 7.0), vec2(14.0, 13.0));
            painter.rect_filled(swatch, 2.0, if fade { c32(stop.rgb).gamma_multiply(0.3) } else { c32(stop.rgb) });
            painter.rect_stroke(swatch, 2.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { strong } else { ui.visuals().text_color() }), egui::StrokeKind::Outside);
        }
        response.on_hover_text(tr("Click to add a stop. Drag a marker to move it, off the bar to take it away. Drag a diamond to move the midpoint (double-click puts it back in the middle). Delete takes the chosen stop away."));
    }

    /// The chosen stop's colour, place, midpoint and easing, and the buttons.
    fn stop_controls(&mut self, ui: &mut Ui) {
        self.gradient.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        let count = self.gradient.stops.len();
        let selected = self.selected.filter(|i| *i < count).unwrap_or(0);
        self.selected = Some(selected);
        let machine = self.target.machine();
        let mut remove = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(tf!("Stop {} of {count}", selected + 1));
            let stop = &mut self.gradient.stops[selected];
            let mut rgb = stop.rgb;
            let options = crate::colour_edit::Options::new(crate::colour_edit::Alpha::Opaque);
            let options = if let Some(m) = machine { options.machine(m) } else { options };
            crate::colour_edit::colour_button_rgb_options(ui, &mut rgb, &options).on_hover_text(tr("The stop's colour"));
            stop.rgb = rgb;
            let mut at = stop.at * 100.0;
            ui.label(tr("at"));
            if ui.add(egui::DragValue::new(&mut at).range(0.0..=100.0).speed(0.5).suffix("%").max_decimals(1)).changed() {
                self.move_stop(selected, at / 100.0);
            }
            if ui.add_enabled(count > 2, egui::Button::new(tr("Remove"))).clicked() {
                remove = true;
            }
        });
        if remove {
            self.remove_stop(selected);
        }
        let selected = self.selected.unwrap_or(0).min(self.gradient.stops.len() - 1);
        ui.horizontal_wrapped(|ui| {
            if selected + 1 < self.gradient.stops.len() {
                let stop = &mut self.gradient.stops[selected];
                ui.label(tr("To the next stop:"));
                egui::ComboBox::from_id_salt("gradient-ease").selected_text(tr(stop.ease.name())).width(120.0).show_ui(ui, |ui| {
                    for e in Ease::ALL {
                        ui.selectable_value(&mut stop.ease, e, tr(e.name()));
                    }
                });
                let mut mid = stop.mid * 100.0;
                ui.label(tr("midpoint"));
                if ui.add(egui::DragValue::new(&mut mid).range(1.0..=99.0).speed(0.5).suffix("%")).on_hover_text(tr("Where the colour is half-way between the two (CSS's colour hint); 50% is even")).changed() {
                    stop.mid = mid / 100.0;
                }
            }
            if ui.button(tr("Add a stop")).clicked() {
                let t = self.widest_gap();
                self.add_stop(t);
            }
            if ui.button(tr("Reverse")).clicked() {
                self.reverse();
            }
            if ui.button(tr("Even out")).on_hover_text(tr("Spread the stops evenly from the start to the end")).clicked() {
                self.even_out();
            }
        });
    }

    fn web_tab(&mut self, ui: &mut Ui, asked: &mut Option<Asked>) {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("gradient-format").selected_text(tr(self.format.name())).width(170.0).show_ui(ui, |ui| {
                for f in Format::ALL {
                    ui.selectable_value(&mut self.format, f, tr(f.name()));
                }
            });
            if self.format == Format::Scale {
                egui::ComboBox::from_id_salt("gradient-scale").selected_text(tr(self.scale.name())).width(200.0).show_ui(ui, |ui| {
                    for s in Scale::ALL {
                        ui.selectable_value(&mut self.scale, s, tr(s.name()));
                    }
                });
                if self.scale != Scale::Tailwind {
                    ui.label(tr("Steps"));
                    ui.add(egui::DragValue::new(&mut self.scale_steps).range(1..=256));
                }
                ui.label(tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(100.0));
            } else {
                for k in Kind::ALL {
                    if k == Kind::Conic && self.format == Format::Svg {
                        continue;
                    }
                    ui.selectable_value(&mut self.css.kind, k, tr(k.name()));
                }
            }
        });
        if self.format == Format::Svg && self.css.kind == Kind::Conic {
            self.css.kind = Kind::Linear;
        }
        if self.format != Format::Scale {
            let c = &mut self.css;
            ui.horizontal_wrapped(|ui| match c.kind {
                Kind::Linear => {
                    ui.label(tr("Angle"));
                    let mut angle = c.angle;
                    if ui.add_enabled(c.side.is_none(), egui::DragValue::new(&mut angle).range(0.0..=360.0).suffix("\u{B0}")).changed() {
                        c.angle = angle;
                    }
                    let mut side = c.side;
                    egui::ComboBox::from_id_salt("gradient-side").selected_text(side.map_or_else(|| tr("or to a side").to_string(), |i| tr(crate::gradient_css::SIDES[i]).to_string())).width(150.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut side, None, tr("Use the angle"));
                        for (i, name) in crate::gradient_css::SIDES.iter().enumerate() {
                            ui.selectable_value(&mut side, Some(i), tr(name));
                        }
                    });
                    c.side = side;
                }
                Kind::Radial => {
                    ui.selectable_value(&mut c.circle, true, tr("Circle"));
                    ui.selectable_value(&mut c.circle, false, tr("Ellipse"));
                    egui::ComboBox::from_id_salt("gradient-size").selected_text(c.size_name()).width(140.0).show_ui(ui, |ui| {
                        for (i, name) in crate::gradient_css::SIZES.iter().enumerate() {
                            ui.selectable_value(&mut c.size, i, *name);
                        }
                    });
                    ui.label(tr("at"));
                    ui.add(egui::DragValue::new(&mut c.at[0]).suffix("%"));
                    ui.add(egui::DragValue::new(&mut c.at[1]).suffix("%"));
                }
                Kind::Conic => {
                    ui.label(tr("From"));
                    ui.add(egui::DragValue::new(&mut c.from).range(0.0..=360.0).suffix("\u{B0}"));
                    ui.label(tr("at"));
                    ui.add(egui::DragValue::new(&mut c.at[0]).suffix("%"));
                    ui.add(egui::DragValue::new(&mut c.at[1]).suffix("%"));
                }
            });
            if self.format == Format::Css {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut c.repeating, tr("Repeating"));
                    if c.repeating {
                        ui.add(egui::DragValue::new(&mut c.repeat).range(1.0..=1000.0).suffix("%")).on_hover_text(tr("How much of the gradient each repeat takes"));
                    }
                    ui.checkbox(&mut c.fallback, tr("sRGB fallback line")).on_hover_text(tr("A plain sRGB gradient before the one that says `in`, for browsers that don't know it"));
                    ui.checkbox(&mut c.eased, tr("Eased stops")).on_hover_text(tr("The mix and the easing written as extra stops in plain sRGB, so a browser without `in` shows the same"));
                    if c.eased {
                        ui.add(egui::DragValue::new(&mut c.steps).range(2..=64)).on_hover_text(tr("Extra stops in each gap"));
                    }
                    ui.checkbox(&mut c.hard, tr("Hard stops")).on_hover_text(tr("Each colour held as a band to the next stop"));
                });
            }
            if let Some(Target::Machine(_)) = Some(self.target).filter(|t| *t != Target::Web) {
                ui.label(RichText::new(tr("The web forms are the gradient as designed; the target's own colours are in Palette range and Per line.")).small().color(crate::theme::text_dim()));
            }
            for note in crate::gradient_css::css_notes(&self.gradient, &self.css) {
                ui.label(RichText::new(tr(note)).small().color(ui.visuals().warn_fg_color));
            }
        }
        let text = self.web_text();
        output(ui, "gradient-web-text", &text);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Insert at the cursor")).clicked() && !text.is_empty() {
                *asked = Some(Asked::Insert(format!("{text}\n")));
            }
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(text.clone());
            }
            if ui.button(tr("Save GIMP gradient\u{2026}")).on_hover_text(tr("A .ggr file for GIMP's gradients folder")).clicked() {
                *asked = Some(Asked::Save(self.ggr_text(), format!("{}.ggr", file_name(&self.name)), "ggr"));
            }
            if ui.button(tr("Save GIMP palette\u{2026}")).on_hover_text(tr("A .gpl file of the colour scale's steps")).clicked() {
                *asked = Some(Asked::Save(self.gpl_text(), format!("{}.gpl", file_name(&self.name)), "gpl"));
            }
        });
    }

    fn range_tab(&mut self, ui: &mut Ui, env: Env, asked: &mut Option<Asked>) {
        let machine = self.target.machine();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Colours"));
            ui.add(egui::DragValue::new(&mut self.range.count).range(1..=256));
            if let Some(m) = machine {
                ui.label(tr("from register"));
                ui.add(egui::DragValue::new(&mut self.range.first).range(0..=Maker::most_registers(m)));
                if matches!(m, Machine::Amiga | Machine::AmigaAga) {
                    egui::ComboBox::from_id_salt("gradient-amiga-as").selected_text(tr(self.range.amiga.name())).width(190.0).show_ui(ui, |ui| {
                        for a in AmigaAs::ALL {
                            ui.selectable_value(&mut self.range.amiga, a, tr(a.name()));
                        }
                    });
                }
            }
        });
        let Some(machine) = machine else {
            ui.label(RichText::new(tr("Choose a machine under For to write its palette registers. A range can still go into Paint's palette in full colour.")).small().color(crate::theme::text_dim()));
            if ui.add_enabled(env.paint, egui::Button::new(tr("Into Paint's palette"))).on_hover_text(tr("As a range from this register on, in the picture in front")).clicked() {
                *asked = Some(Asked::Paint(self.range.first.min(255) as u8, self.colours_rgb(self.range.count.clamp(1, 256))));
            }
            return;
        };
        let as_data = !matches!(machine, Machine::Amiga | Machine::AmigaAga) || self.range.amiga == AmigaAs::Table;
        if as_data {
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("gradient-range-form").selected_text(tr(self.range.form.name())).width(230.0).show_ui(ui, |ui| {
                    for f in crate::table_gen::Form::ALL {
                        ui.selectable_value(&mut self.range.form, f, tr(f.name()));
                    }
                });
                ui.selectable_value(&mut self.range.base, crate::table_gen::Base::Hex, tr("Hex"));
                ui.selectable_value(&mut self.range.base, crate::table_gen::Base::Decimal, tr("Decimal"));
                ui.label(tr("Per line"));
                ui.add(egui::DragValue::new(&mut self.range.per_line).range(1..=64));
                ui.label(tr("Label"));
                ui.add(egui::TextEdit::singleline(&mut self.range.label).desired_width(90.0));
            });
        }
        ui.horizontal_wrapped(|ui| {
            // The colours the range comes to, as blocks.
            let colours = self.colours_rgb(self.range.count.clamp(1, 256));
            swatches(ui, &colours);
        });
        let text = self.range_text().unwrap_or_default();
        output(ui, "gradient-range-text", &text);
        for note in self.range_notes() {
            ui.label(RichText::new(note).small().color(crate::theme::text_dim()));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Insert at the cursor")).clicked() && !text.is_empty() {
                *asked = Some(Asked::Insert(format!("{text}\n")));
            }
            if ui.button(tr("Copy")).clicked() {
                ui.ctx().copy_text(text.clone());
            }
            if ui.add_enabled(env.paint, egui::Button::new(tr("Into Paint's palette"))).on_hover_text(tr("As a range from this register on, in the picture in front")).clicked() {
                *asked = Some(Asked::Paint(self.range.first.min(255) as u8, self.colours_rgb(self.range.count.clamp(1, 256))));
            }
        });
    }

    fn lines_tab(&mut self, ui: &mut Ui, asked: &mut Option<Asked>) {
        let machines = crate::raster_lines::machines();
        let current = self.target.machine().filter(|m| machines.contains(m));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Machine"));
            let mut chosen = current;
            egui::ComboBox::from_id_salt("gradient-lines-machine").selected_text(chosen.map_or_else(|| tr("Choose one").to_string(), |m| tr(m.name()).to_string())).width(230.0).show_ui(ui, |ui| {
                for m in &machines {
                    ui.selectable_value(&mut chosen, Some(*m), tr(m.name()));
                }
            });
            if chosen != current && let Some(m) = chosen {
                self.set_target(Target::Machine(m));
            }
        });
        let Some(machine) = self.target.machine().filter(|m| machines.contains(m)) else {
            ui.label(RichText::new(tr("A gradient down the screen, a colour a line, written as the code that changes a colour register as the beam goes down. Choose a machine that does it.")).small().color(crate::theme::text_dim()));
            return;
        };
        let hex = matches!(machine, Machine::Amiga | Machine::AmigaAga);
        let (lowest, highest) = crate::raster_lines::lines(machine);
        ui.horizontal_wrapped(|ui| {
            let range = lowest.min(highest)..=highest.max(lowest).max(lowest + 1);
            let line = |ui: &mut Ui, value: &mut u16| {
                let drag = egui::DragValue::new(value).range(range.clone());
                ui.add(if hex { drag.hexadecimal(3, false, true).prefix("$") } else { drag });
            };
            ui.label(tr("First line"));
            line(ui, &mut self.lines.first_line);
            ui.label(tr("last"));
            line(ui, &mut self.lines.last_line);
            ui.label(tr("every"));
            ui.add(egui::DragValue::new(&mut self.lines.every).range(1..=64));
            ui.label(tr("lines"));
            let registers = crate::raster_lines::registers(machine);
            let name = registers.iter().find(|r| r.0 == self.lines.register).map_or_else(|| self.lines.register.to_string(), |r| r.1.clone());
            egui::ComboBox::from_id_salt("gradient-lines-register").selected_text(name).width(110.0).show_ui(ui, |ui| {
                for (n, name) in &registers {
                    ui.selectable_value(&mut self.lines.register, *n, name);
                }
            });
        });
        if self.lines.last_line < self.lines.first_line {
            self.lines.last_line = self.lines.first_line;
        }
        let colours = self.line_colours().unwrap_or_default();
        let written = self.lines_written();
        ui.horizontal_top(|ui| {
            // A strip down the screen, a row to each colour.
            let height = 220.0;
            let (rect, response) = ui.allocate_exact_size(vec2(36.0, height), Sense::hover());
            for (i, c) in colours.iter().enumerate() {
                let (y0, y1) = (rect.min.y + height * i as f32 / colours.len() as f32, rect.min.y + height * (i + 1) as f32 / colours.len() as f32);
                ui.painter().rect_filled(Rect::from_min_max(pos2(rect.min.x, y0), pos2(rect.max.x, y1.max(y0 + 1.0))), 0.0, c32(c.rgb));
            }
            response.on_hover_text(tf!("{} colours, one each {} lines", colours.len(), self.lines.every));
            ui.vertical(|ui| match &written {
                Some(w) => {
                    output(ui, "gradient-lines-text", &w.source);
                    for note in &w.notes {
                        ui.label(RichText::new(note).small().color(crate::theme::text_dim()));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("Insert at the cursor")).clicked() && !w.source.is_empty() {
                            *asked = Some(Asked::Insert(format!("{}\n", w.source)));
                        }
                        if let Some(program) = &w.program
                            && ui.button(tr("Open the program as a new file")).clicked()
                        {
                            *asked = Some(Asked::Program(program.clone()));
                        }
                        if ui.button(tr("Copy")).clicked() {
                            ui.ctx().copy_text(w.source.clone());
                        }
                    });
                }
                None => {
                    ui.label(tr("Nothing to write for this machine yet."));
                }
            });
        });
    }
}

impl crate::gradient_css::CssOptions {
    fn size_name(&self) -> &'static str {
        crate::gradient_css::SIZES[self.size.min(crate::gradient_css::SIZES.len() - 1)]
    }
}

/// Text that's written, in a box that scrolls and can be selected.
fn output(ui: &mut Ui, id: &str, text: &str) {
    egui::ScrollArea::both().id_salt(id).max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
        let mut shown = text;
        ui.add(egui::TextEdit::multiline(&mut shown).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(4));
    });
}

/// A row of squares of colour.
fn swatches(ui: &mut Ui, colours: &[Rgb]) {
    let size = (BAR_WIDTH / colours.len().max(1) as f32).clamp(2.0, 14.0);
    let per_row = ((BAR_WIDTH / size) as usize).max(1);
    let rows = colours.len().div_ceil(per_row).max(1);
    let (rect, _) = ui.allocate_exact_size(vec2(per_row.min(colours.len().max(1)) as f32 * size, rows as f32 * size), Sense::hover());
    for (i, c) in colours.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2((i % per_row) as f32 * size, (i / per_row) as f32 * size), vec2(size, size));
        ui.painter().rect_filled(r, 0.0, c32(*c));
    }
}

/// A name as a file's: letters, digits and dashes.
fn file_name(name: &str) -> String {
    let cleaned: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    if cleaned.is_empty() { "gradient".into() } else { cleaned }
}

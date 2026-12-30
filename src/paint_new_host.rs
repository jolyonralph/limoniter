//! The New picture box: machines down the left, that machine's presets beside them, and what a preset means (its
//! size, colours, pixel shape and limits) at the right. Presets whose limits Paint doesn't keep yet are shown and
//! greyed. A search box looks through every machine; Recent remembers the last few chosen.

use super::*;
use crate::paint::format::{self, Format, Kind};
use egui::{Color32, RichText, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Machine {
    Recent,
    Group(&'static str),
    Custom,
}

pub(super) struct NewBox {
    search: String,
    machine: Machine,
    machines: Vec<Machine>,
    presets: Vec<Format>,
    recent: Vec<String>,
    /// The id of the preset chosen, if one is.
    pub(super) chosen: Option<&'static str>,
    custom_choice: bool,
    /// The bitplanes chosen in the Depth box, if it has been used (else the preset's own).
    planes: Option<u8>,
    width: String,
    height: String,
    colours: String,
    /// The search box asks for the keyboard until it has it (its box may not be up on the first frame).
    focus: bool,
    /// Set when the box is asking what to convert the picture in front into: that picture's id and its own preset.
    pub(super) convert: Option<Converting>,
    /// A palette loaded from a file for the new picture, by its file's name, used in place of the machine's own.
    pub(super) palette_file: Option<(String, Vec<crate::paint::palette::Rgb>)>,
    /// The bottom layer starts empty (shown as a grey checkerboard) rather than filled with a colour of the palette.
    pub(super) see_through: bool,
}

/// The picture being converted to another format.
#[derive(Clone, Copy, Debug)]
pub(super) struct Converting {
    /// The picture's tab, by its document's number.
    pub(super) doc: u64,
    /// The preset the picture is in now.
    pub(super) from: &'static str,
}

pub(super) enum Outcome {
    Open,
    Cancel,
    Create(Box<Format>),
}

/// Whether Paint keeps this format's limits: palette pictures, true colour and HAM.
pub(super) fn usable(f: &Format) -> bool {
    f.kind.uses_palette() || matches!(f.kind, Kind::TrueColour | Kind::Ham6 | Kind::Ham8 | Kind::Ham10)
}

/// A pixel's shape as the smallest whole ratio that says it ("10:11"), or square.
pub(super) fn pixel_shape(aspect: f32) -> String {
    if (aspect - 1.0).abs() < 0.005 {
        return crate::i18n::tr("Square").to_string();
    }
    for q in 1..=24u32 {
        let p = (aspect * q as f32).round();
        if p >= 1.0 && (p / q as f32 - aspect).abs() < 0.004 {
            return format!("{}:{}", p as u32, q);
        }
    }
    format!("{aspect:.2}:1")
}

/// A depth as the Depth box words it: "4 colours (2 bitplanes)".
pub(super) fn depth_label(planes: u8) -> String {
    let n = 1usize << planes;
    if planes == 1 { crate::i18n::tr("2 colours (1 bitplane)").to_string() } else { crate::i18n::tf!("{n} colours ({planes} bitplanes)") }
}

impl NewBox {
    pub(super) fn new(recent: &[String]) -> NewBox {
        let presets: Vec<Format> = Format::presets();
        let mut machines = Vec::new();
        if !recent.is_empty() {
            machines.push(Machine::Recent);
        }
        for g in Format::groups() {
            if presets.iter().any(|f| f.group == g) {
                machines.push(Machine::Group(g));
            }
        }
        machines.push(Machine::Custom);
        // The first machine, and in it the first preset that can be used.
        let machine = machines.first().copied().unwrap_or(Machine::Custom);
        let mut b = NewBox { search: String::new(), machine, machines, presets, recent: recent.to_vec(), chosen: None, custom_choice: false, planes: None, width: "320".into(), height: "256".into(), colours: "32".into(), focus: true, convert: None, palette_file: None, see_through: false };
        b.pick_first();
        b
    }

    /// The box as Convert to opens it: the picture's own preset is the one marked, in its own machine.
    pub(super) fn for_convert(recent: &[String], doc: u64, from: &str) -> NewBox {
        let mut b = NewBox::new(recent);
        if let Some(f) = b.presets.iter().find(|f| f.id == from) {
            let (id, group, ok) = (f.id, f.group, usable(f));
            b.convert = Some(Converting { doc, from: id });
            if b.machines.contains(&Machine::Group(group)) {
                b.machine = Machine::Group(group);
                b.pick_first();
                if ok {
                    b.choose(id);
                }
            }
        } else {
            b.convert = Some(Converting { doc, from: "" });
        }
        b
    }

    #[cfg(test)]
    pub(super) fn search_text(&self) -> &str {
        &self.search
    }

    #[cfg(test)]
    pub(super) fn set_search(&mut self, text: &str) {
        self.search = text.to_string();
        self.pick_first();
    }

    #[cfg(test)]
    pub(super) fn listed_all(&self) -> &[Format] {
        &self.presets
    }

    fn name_of(&self, m: Machine) -> String {
        match m {
            Machine::Recent => crate::i18n::tr("Recent").to_string(),
            Machine::Group(g) => g.to_string(),
            Machine::Custom => crate::i18n::tr("Custom").to_string(),
        }
    }

    /// The presets listed now: a search's, else the machine's.
    pub(super) fn listed(&self) -> Vec<&Format> {
        let words: Vec<String> = self.search.split_whitespace().map(str::to_lowercase).collect();
        if !words.is_empty() {
            return self.presets.iter().filter(|f| words.iter().all(|w| format!("{} {} {} {}", f.name, f.group, f.id, f.colours()).to_lowercase().contains(w))).collect();
        }
        match self.machine {
            Machine::Recent => self.recent.iter().filter_map(|id| self.presets.iter().find(|f| f.id == id)).collect(),
            Machine::Group(g) => self.presets.iter().filter(|f| f.group == g).collect(),
            Machine::Custom => Vec::new(),
        }
    }

    fn pick_first(&mut self) {
        self.custom_choice = self.machine == Machine::Custom && self.search.is_empty();
        let first = if self.custom_choice { None } else { self.listed().into_iter().find(|f| usable(f)).map(|f| f.id) };
        match first {
            Some(id) => self.choose(id),
            None => self.chosen = None,
        }
    }

    /// Chooses a preset: its own size and depth are the starting point for the boxes.
    pub(super) fn choose(&mut self, id: &'static str) {
        self.chosen = Some(id);
        self.custom_choice = false;
        self.planes = None;
        if let Some(f) = format::preset(id) {
            self.width = f.width.to_string();
            self.height = f.height.to_string();
        }
    }

    /// The bitplanes chosen, or the preset's own.
    #[cfg(test)]
    pub(super) fn set_planes(&mut self, planes: u8) {
        self.planes = Some(planes);
    }

    pub(super) fn select_machine(&mut self, m: Machine) {
        self.machine = m;
        self.search.clear();
        self.pick_first();
    }

    /// The format that Create would make.
    pub(super) fn format(&self) -> Option<Format> {
        if self.custom_choice {
            let (w, h, c) = (self.width.trim().parse::<usize>().ok()?, self.height.trim().parse::<usize>().ok()?, self.colours.trim().parse::<usize>().ok()?);
            return ((1..=4096).contains(&w) && (1..=4096).contains(&h) && (3..=256).contains(&c)).then(|| Format::custom(w, h, c));
        }
        let f = format::preset(self.chosen?)?;
        let f = match self.planes {
            Some(p) => f.with_planes(p),
            None => f,
        };
        if f.size_fixed {
            return Some(f);
        }
        let (w, h) = (self.width.trim().parse::<usize>().ok().filter(|v| (1..=4096).contains(v)), self.height.trim().parse::<usize>().ok().filter(|v| (1..=4096).contains(v)));
        Some(f.with_size(w.unwrap_or(f.width), h.unwrap_or(f.height)))
    }

    /// The Depth choice: how many bitplanes, and so colours, the picture has. HAM and Extra Halfbrite have a fixed
    /// number, which is shown but can't be changed.
    fn depth_row(&mut self, ui: &mut egui::Ui, f: &Format) {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Depth"));
            if f.depth_choosable() {
                let now = self.planes.unwrap_or(f.planes).clamp(1, f.max_planes);
                egui::ComboBox::from_id_salt("paint-depth").selected_text(depth_label(now)).show_ui(ui, |ui| {
                    for p in 1..=f.max_planes {
                        if ui.selectable_label(p == now, depth_label(p)).clicked() {
                            self.planes = Some(p);
                        }
                    }
                });
            } else {
                let p = usize::from(f.planes);
                ui.add_enabled_ui(false, |ui| {
                    egui::ComboBox::from_id_salt("paint-depth-fixed").selected_text(crate::i18n::tf!("{p} bitplanes (fixed by the mode)")).show_ui(ui, |_| {});
                });
            }
        });
    }

    fn describe(f: &Format) -> String {
        if f.kind == Kind::TrueColour {
            return crate::i18n::tf!("{name}  \u{2014}  {w}\u{D7}{h}, true colour", name = f.name, w = f.width, h = f.height);
        }
        crate::i18n::tf!("{name}  \u{2014}  {w}\u{D7}{h}, {n} colours", name = f.name, w = f.width, h = f.height, n = f.colours())
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        let f = self.format();
        let Some(f) = f else {
            ui.label(RichText::new(crate::i18n::tr("Choose a preset to see what it is.")).color(ui.visuals().weak_text_color()));
            return;
        };
        ui.label(RichText::new(if self.custom_choice { crate::i18n::tr("Custom").to_string() } else { f.name.to_string() }).strong());
        let (w, h, n) = (f.width, f.height, f.colours());
        ui.label(crate::i18n::tf!("Size: {w} \u{D7} {h}"));
        if f.kind == Kind::TrueColour {
            ui.label(crate::i18n::tr("Colours: true colour, with transparency"));
        } else {
            ui.label(crate::i18n::tf!("Colours: {n}"));
        }
        ui.label(crate::i18n::tf!("Pixel shape: {}", pixel_shape(f.aspect)));
        if !self.custom_choice {
            let (heading, text) = crate::paint::pixels::how_made(&f);
            ui.add_space(2.0);
            ui.label(RichText::new(heading).strong());
            ui.label(text);
            ui.add_space(2.0);
        }
        // The palette it starts with: the machine's own, or one loaded from a file where the machine lets colours
        // be chosen.
        let mut palette = crate::paint::editor::palette_for(&f);
        let choosable = !f.fixed && f.kind.uses_palette() && f.cells.is_none();
        if choosable {
            ui.horizontal(|ui| {
                super::paint_import_host::load_palette_button(ui, &mut self.palette_file);
                super::paint_palette_host::library_button(ui, &mut self.palette_file);
                if ui.small_button(crate::i18n::tr("Greyscale")).on_hover_text(crate::i18n::tr("Shades of grey from black to white, as many as the machine has colours: black and white for one bitplane")).clicked() {
                    let greys = super::paint_import::grey_ramp(&crate::paint::editor::palette_for(&f));
                    self.palette_file = Some((crate::i18n::tr("Greyscale").to_string(), greys));
                }
                if self.palette_file.is_some() && ui.small_button(crate::i18n::tr("Use the machine's own")).clicked() {
                    self.palette_file = None;
                }
            });
            if let Some((_, colours)) = &self.palette_file {
                super::paint_import::apply_palette(&mut palette, colours);
            }
        }
        let swatch = 11.0;
        let per_row = 16usize;
        let shown = palette.colours.len().min(64);
        let (rect, _) = ui.allocate_exact_size(vec2(per_row as f32 * swatch, shown.div_ceil(per_row) as f32 * swatch), egui::Sense::hover());
        for (i, c) in palette.colours.iter().take(shown).enumerate() {
            let r = egui::Rect::from_min_size(rect.min + vec2((i % per_row) as f32 * swatch, (i / per_row) as f32 * swatch), vec2(swatch - 1.0, swatch - 1.0));
            ui.painter().rect_filled(r, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
        }
        if let Some(rule) = f.cells {
            let (m, cw, ch) = (rule.max, rule.width, rule.height);
            ui.label(crate::i18n::tf!("Limit: {m} colours in each {cw} \u{D7} {ch} cell"));
            if let Some((n, size)) = rule.banks {
                ui.label(crate::i18n::tf!("{n} palettes of {size}: each cell takes its colours from one of them"));
            }
        }
        if f.fixed {
            ui.label(crate::i18n::tr("The machine fixes its colours."));
        }
        if f.size_fixed {
            ui.label(crate::i18n::tr("The machine fixes the size."));
        }
        if !usable(&f) && !self.custom_choice {
            ui.label(RichText::new(crate::i18n::tr("Its limits are kept in a later version, so it can't be chosen yet.")).color(ui.visuals().warn_fg_color));
        }
    }

    /// Draws the box's contents.
    pub(super) fn draw(&mut self, ui: &mut egui::Ui) -> Outcome {
        let mut out = Outcome::Open;
        let before = self.search.clone();
        let search = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(crate::i18n::tr("Search the presets\u{2026}")).desired_width(f32::INFINITY));
        if search.has_focus() {
            self.focus = false;
        } else if self.focus {
            search.request_focus();
        }
        if before != self.search {
            self.pick_first();
        }
        ui.add_space(4.0);
        let height = 300.0;
        // Kept to its own height, or the box stretches down the window.
        ui.scope(|ui| {
            ui.set_max_height(height + 20.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(150.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt("paint-machines").max_height(height).show(ui, |ui| {
                        for m in self.machines.clone() {
                            let on = self.search.is_empty() && self.machine == m;
                            if ui.selectable_label(on, self.name_of(m)).clicked() {
                                self.select_machine(m);
                            }
                        }
                    });
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2(380.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    if self.custom_choice {
                        ui.label(crate::i18n::tr("A picture of any size, with a palette of its own."));
                        egui::Grid::new("paint-custom").num_columns(2).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Width"));
                            ui.add(egui::TextEdit::singleline(&mut self.width).desired_width(70.0));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Height"));
                            ui.add(egui::TextEdit::singleline(&mut self.height).desired_width(70.0));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Colours"));
                            ui.add(egui::TextEdit::singleline(&mut self.colours).desired_width(70.0));
                            ui.end_row();
                        });
                    } else {
                        let from = self.convert.map(|c| c.from);
                        let rows: Vec<(&'static str, String, bool)> = self
                            .listed()
                            .into_iter()
                            .map(|f| {
                                let text = Self::describe(f);
                                (f.id, if from == Some(f.id) { crate::i18n::tf!("{text}  (this picture)") } else { text }, usable(f))
                            })
                            .collect();
                        egui::ScrollArea::vertical().id_salt("paint-presets").max_height(height).show(ui, |ui| {
                            if rows.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr("Nothing here yet.")).color(ui.visuals().weak_text_color()));
                            }
                            for (id, text, ok) in rows {
                                let r = ui.add_enabled(ok, egui::Button::selectable(self.chosen == Some(id), text));
                                if r.clicked() {
                                    self.choose(id);
                                }
                                if r.double_clicked()
                                    && let Some(f) = self.format()
                                {
                                    out = Outcome::Create(Box::new(f));
                                }
                            }
                        });
                        // A size that isn't fixed by the machine can be changed.
                        if let Some(f) = self.chosen.and_then(format::preset).filter(|f| !f.size_fixed) {
                            ui.horizontal(|ui| {
                                ui.label(crate::i18n::tr("Width"));
                                if self.width.is_empty() {
                                    self.width = f.width.to_string();
                                }
                                ui.add(egui::TextEdit::singleline(&mut self.width).desired_width(60.0));
                                ui.label(crate::i18n::tr("Height"));
                                ui.add(egui::TextEdit::singleline(&mut self.height).desired_width(60.0));
                            });
                        }
                        // The Amiga's modes have bitplanes, and in most of them how many can be chosen.
                        if let Some(f) = self.chosen.and_then(format::preset).filter(|f| f.group.starts_with("Amiga")) {
                            self.depth_row(ui, &f);
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_min_width(200.0);
                    self.preview(ui);
                });
            });
        });
        ui.add_space(6.0);
        if self.convert.is_none() {
            let clear = self.format().is_some_and(|f| f.starts_clear);
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Background"));
                let mut see = self.see_through || clear;
                ui.add_enabled_ui(!clear, |ui| {
                    ui.radio_value(&mut see, false, crate::i18n::tr("A colour of the palette"));
                    ui.radio_value(&mut see, true, crate::i18n::tr("See-through")).on_hover_text(crate::i18n::tr("The picture starts empty, shown as a grey checkerboard. Saving asks what to put in the empty places"));
                });
                self.see_through = see;
            });
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let format = self.format();
                let ok = format.as_ref().is_some_and(|f| usable(f) || self.custom_choice);
                if ui.add_enabled(ok, egui::Button::new(if self.convert.is_some() { crate::i18n::tr("Convert\u{2026}") } else { crate::i18n::tr("Create") })).clicked()
                    && let Some(f) = format
                {
                    out = Outcome::Create(Box::new(f));
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    out = Outcome::Cancel;
                }
            });
        });
        out
    }
}

impl Limoniter {
    pub(super) fn paint_new_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_new.take() else { return };
        let mut open = true;
        let mut outcome = Outcome::Open;
        crate::fit::Dialog::new(if b.convert.is_some() { crate::i18n::tr("Convert to") } else { crate::i18n::tr("New picture") }).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            outcome = b.draw(ui);
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        match outcome {
            Outcome::Create(mut f) => {
                f.starts_clear |= b.see_through && b.convert.is_none();
                let loaded = b.palette_file.take().filter(|_| !f.fixed && f.kind.uses_palette() && f.cells.is_none());
                match b.convert {
                    Some(c) => {
                        self.start_convert_to(c.doc, *f);
                        // The convert box starts with the palette chosen here.
                        if let (Some(loaded), Some(import)) = (loaded, self.paint_import.as_deref_mut()) {
                            import.options.loaded = Some(loaded);
                            import.options.colours = super::paint_import::Colours::Loaded;
                        }
                    }
                    None => self.open_paint_new_with(*f, loaded.as_ref().map(|(_, colours)| colours.as_slice())),
                }
            }
            Outcome::Cancel => {}
            Outcome::Open if open && !escape => self.paint_new = Some(b),
            Outcome::Open => {}
        }
    }
}

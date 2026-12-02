//! Paint's palette tools on screen: "Adjust these colours" (several colours turned together, with a live preview and
//! one undo step), and the library of palettes (the machines' own and the pixel artists'), which can be put into the
//! picture's palette or chosen for a New picture or Convert to. The sums are `paint::palette_tools` and
//! `paint::palette_library`.

use super::*;
use crate::i18n::{tf, tr};
use crate::paint::palette::{Palette, Rgb};
use crate::paint::palette_library::{self, Entry, Group};
use crate::paint::palette_tools::{self, Adjust};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, vec2};

/// The box that adjusts the colours chosen with Shift and Ctrl in the palette.
pub(super) struct AdjustBox {
    /// The Paint tab, by its document's number.
    doc: u64,
    chosen: Vec<u8>,
    /// The palette as it was when the box opened: Cancel puts it back.
    before: Palette,
    /// The palette the sliders work on: `before`, or after a Spread or Reverse.
    base: Palette,
    adjust: Adjust,
}

/// The window that lists the library.
pub(super) struct PalettesBox {
    search: String,
    group: Option<Group>,
    chosen: Option<String>,
    /// Pixels are changed to the nearest new colour, so the picture looks as it did (otherwise they keep their indexes).
    remap: bool,
    /// What the last Use said.
    said: Option<String>,
}

impl PalettesBox {
    pub(super) fn new() -> PalettesBox {
        PalettesBox { search: String::new(), group: None, chosen: None, remap: true, said: None }
    }
}

/// Little squares of colour, `per_row` to a line, as many as fit in `max` of them.
pub(super) fn swatches(ui: &mut egui::Ui, colours: &[Rgb], size: f32, per_row: usize, max: usize) {
    let shown = colours.len().min(max);
    let rows = shown.div_ceil(per_row.max(1));
    let (rect, _) = ui.allocate_exact_size(vec2(per_row.min(shown.max(1)) as f32 * size, rows.max(1) as f32 * size), Sense::hover());
    for (i, c) in colours.iter().take(shown).enumerate() {
        let r = Rect::from_min_size(rect.min + vec2((i % per_row) as f32 * size, (i / per_row) as f32 * size), vec2(size, size));
        ui.painter().rect_filled(r, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
    }
}

fn author_note(e: &Entry) -> String {
    let mut text = String::new();
    if let Some(a) = &e.author {
        text = tf!("By {a}, who released it for anyone to use");
    }
    if let Some(n) = &e.note {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(n);
    }
    text
}

/// The library's list: a search box, the groups, and a row for each palette with its swatches. Gives the one clicked.
pub(super) fn library_list(ui: &mut egui::Ui, search: &mut String, group: &mut Option<Group>, chosen: Option<&str>, height: f32) -> Option<&'static Entry> {
    let mut picked = None;
    ui.add(egui::TextEdit::singleline(search).hint_text(tr("Search by name or number of colours\u{2026}")).desired_width(f32::INFINITY));
    ui.horizontal(|ui| {
        ui.selectable_value(group, None, tr("All"));
        for g in Group::ALL {
            ui.selectable_value(group, Some(g), tr(g.name()));
        }
    });
    egui::ScrollArea::vertical().id_salt("paint-palette-library").max_height(height).show(ui, |ui| {
        let found = palette_library::search(search, *group);
        if found.is_empty() {
            ui.label(egui::RichText::new(tr("No palette has those words.")).color(ui.visuals().weak_text_color()));
        }
        let mut last = None;
        for e in found {
            if group.is_none() && last != Some(e.group) {
                ui.label(egui::RichText::new(tr(e.group.name())).strong());
                last = Some(e.group);
            }
            let n = e.colours.len();
            let r = ui.horizontal(|ui| {
                swatches(ui, &e.colours, 4.0, 16, 32);
                ui.selectable_label(chosen == Some(e.name.as_str()), tf!("{name} ({n})", name = e.name))
            });
            let response = r.inner.on_hover_text(author_note(e));
            if response.clicked() {
                picked = Some(e);
            }
        }
    });
    picked
}

/// A button that opens the library and gives the palette chosen from it (its name and colours), for New picture and
/// Convert to.
pub(super) fn library_button(ui: &mut egui::Ui, loaded: &mut Option<(String, Vec<Rgb>)>) {
    let id = ui.scope_id().with("paint-library-menu");
    crate::fit::menu_button_kept_open(ui, tr("Palettes\u{2026}"), |ui| {
        ui.set_min_width(300.0);
        let (mut search, mut group) = ui.data_mut(|d| d.get_temp::<(String, Option<Group>)>(id)).unwrap_or_default();
        let picked = library_list(ui, &mut search, &mut group, None, 260.0);
        ui.data_mut(|d| d.insert_temp(id, (search, group)));
        if let Some(e) = picked {
            *loaded = Some((e.name.clone(), e.colours.clone()));
            ui.close();
        }
    })
    .response
    .on_hover_text(tr("The machines' own palettes and freely published ones by pixel artists"));
}

impl Limoniter {
    /// Palette, Palettes\u{2026}: the library.
    pub(super) fn open_paint_palettes(&mut self) {
        if self.paint_palettes.is_none() {
            self.paint_palettes = Some(Box::new(PalettesBox::new()));
        }
    }

    pub(super) fn paint_palettes_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_palettes.take() else { return };
        let (mut open, mut done) = (true, false);
        let mut use_it: Option<&'static Entry> = None;
        let (can, chosen_places) = match self.paint_tab_ref() {
            Some(t) => (!t.editor.page.format.fixed && t.editor.page.format.cells.is_none(), t.palette_sel.len()),
            None => (false, 0),
        };
        crate::fit::Dialog::new(tr("Palettes")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_min_width(380.0);
            let name = b.chosen.clone();
            let (mut search, mut group) = (std::mem::take(&mut b.search), b.group);
            let picked = library_list(ui, &mut search, &mut group, name.as_deref(), 280.0);
            (b.search, b.group) = (search, group);
            if let Some(e) = picked {
                b.chosen = Some(e.name.clone());
                b.said = None;
            }
            ui.separator();
            let entry = b.chosen.as_deref().and_then(|n| palette_library::library().iter().find(|e| e.name == n));
            match entry {
                Some(e) => {
                    let n = e.colours.len();
                    ui.label(egui::RichText::new(tf!("{name}: {n} colours", name = e.name)).strong());
                    swatches(ui, &e.colours, 8.0, 32, 256);
                    let note = author_note(e);
                    if !note.is_empty() {
                        ui.label(egui::RichText::new(note).weak());
                    }
                }
                None => {
                    ui.label(egui::RichText::new(tr("Choose a palette to see its colours.")).color(ui.visuals().weak_text_color()));
                }
            }
            ui.add_space(4.0);
            if chosen_places > 0 {
                ui.label(tf!("It goes into the {chosen_places} colours chosen in the palette, in order."));
            } else {
                ui.label(tr("It goes into the picture's palette from the first place."));
            }
            ui.radio_value(&mut b.remap, true, tr("Remap the picture")).on_hover_text(tr("Each pixel takes the nearest of the new colours, so the picture looks as it did"));
            ui.radio_value(&mut b.remap, false, tr("Keep the indexes")).on_hover_text(tr("The pixels stay as they are, so the picture changes with the palette"));
            if !can {
                ui.label(egui::RichText::new(tr("The picture in front can't take a palette: the machine fixes its colours, or there is no Paint picture.")).color(ui.visuals().warn_fg_color));
            }
            if let Some(said) = &b.said {
                ui.label(said.clone());
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(can && entry.is_some(), egui::Button::new(tr("Use"))).on_hover_text(tr("Put these colours into the picture's palette as the machine keeps them")).clicked() {
                    use_it = entry;
                }
                if ui.button(tr("Close")).clicked() {
                    done = true;
                }
            });
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if let Some(e) = use_it
            && let Some(tab) = self.paint_tab()
        {
            let places = tab.palette_sel.clone();
            let n = tab.editor.use_library_palette(&e.colours, &places, b.remap);
            b.said = Some(if n == 0 { tr("Nothing changed: the picture's palette already has these colours.").to_string() } else { tf!("{n} colours were put into the palette.") });
        }
        if open && !done && !escape {
            self.paint_palettes = Some(b);
        }
    }

    /// A picture for a screenshot of the palette tools, the dither and the see-through background: "adjust", "palettes",
    /// "dither", "see" (the box that asks when saving) or "clear" (a New picture that starts clear).
    pub(super) fn paint_palette_demo(&mut self, what: &str) {
        use crate::paint::editor::{Button, Mods, Tool};
        use crate::paint::raster::Style;
        let mut f = crate::paint::format::preset("amiga-lores-pal").unwrap_or_else(|| crate::paint::format::Format::custom(320, 256, 32));
        f.starts_clear = what == "see" || what == "clear";
        self.open_paint_new(f);
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        let m = Mods::default();
        let (w, h) = (e.page.width as i32, e.page.height as i32);
        let shape = |e: &mut crate::paint::editor::Editor, tool: Tool, fg: u8, bg: u8, a: (i32, i32), b: (i32, i32)| {
            e.fg = fg;
            e.bg = bg;
            e.select_tool(tool);
            e.press(a, Button::Left, m);
            e.drag(b, m);
            e.release(b, m);
        };
        if what == "dither" {
            e.dither.on = true;
            e.dither.choice = crate::paint::dither::Choice::Bayer(4, 8);
            shape(e, Tool::Rectangle(Style::Filled), 17, 25, (10, 10), (w / 2, h - 10));
            e.dither.choice = crate::paint::dither::Choice::Diagonals;
            shape(e, Tool::Circle(Style::Filled), 8, 3, (w * 3 / 4, h / 2), (w * 3 / 4 + h / 4, h / 2));
            tab.dither_box = true;
        } else {
            shape(e, Tool::Circle(Style::Filled), 17, 0, (w / 3, h / 2), (w / 3 + h / 4, h / 2));
            shape(e, Tool::Rectangle(Style::Filled), 8, 0, (w / 2, h / 4), (w * 3 / 4, h * 3 / 4));
        }
        match what {
            "adjust" => {
                tab.palette_sel = (16..24).collect();
                self.open_paint_adjust();
                if let Some(b) = self.paint_adjust.as_mut() {
                    b.adjust.hue = 100.0;
                    b.adjust.saturation = 30.0;
                }
            }
            "palettes" => {
                self.open_paint_palettes();
                if let Some(b) = self.paint_palettes.as_mut() {
                    b.chosen = Some("DawnBringer 32".to_string());
                    b.group = Some(Group::PixelArtists);
                }
            }
            "see" => {
                self.paint_see_through_asked(self.active, std::path::Path::new("sprite.png"), true);
            }
            _ => {}
        }
    }

    /// Opens the box that adjusts the colours chosen in the palette (every colour, when fewer than two are).
    pub(super) fn open_paint_adjust(&mut self) {
        if let Some(b) = self.paint_adjust.take() {
            self.close_adjust(b, false);
        }
        let doc = self.docs[self.active].id;
        let Some(tab) = self.docs[self.active].paint.as_deref_mut() else { return };
        let page = &tab.editor.page;
        let chosen: Vec<u8> = if tab.palette_sel.len() >= 2 { tab.palette_sel.clone() } else { (0..page.palette.len().min(256)).map(|i| i as u8).collect() };
        let before = page.palette.clone();
        self.paint_adjust = Some(Box::new(AdjustBox { doc, chosen: palette_tools::chosen_in_order(&before, &chosen), base: before.clone(), before, adjust: Adjust::default() }));
    }

    /// Ends the box: Apply keeps the palette as one step, anything else puts it back as it was.
    fn close_adjust(&mut self, b: Box<AdjustBox>, apply: bool) {
        let Some(tab) = self.docs.iter_mut().find(|d| d.id == b.doc).and_then(|d| d.paint.as_deref_mut()) else { return };
        tab.editor.restore_palette(&b.before);
        if apply {
            let after = palette_tools::adjusted(&b.base, &b.chosen, &b.adjust);
            tab.editor.set_palette_step(tr("Adjust colours"), after);
        }
        tab.palette_sel.clear();
    }

    pub(super) fn paint_adjust_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_adjust.take() else { return };
        if !self.docs.iter().any(|d| d.id == b.doc && d.paint.is_some()) {
            return;
        }
        let mut open = true;
        let (mut apply, mut cancel) = (false, false);
        let locked = b.chosen.iter().filter(|&&i| b.before.is_locked(i)).count();
        crate::fit::Dialog::new(tr("Adjust these colours")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            let n = b.chosen.len();
            ui.label(tf!("{n} colours chosen. The picture shows the change as you make it; its pixels keep their colour numbers."));
            if locked > 0 {
                ui.label(egui::RichText::new(tf!("{locked} of them are fixed by the machine and stay as they are.")).color(ui.visuals().warn_fg_color));
            }
            let now = palette_tools::adjusted(&b.base, &b.chosen, &b.adjust);
            let colours: Vec<Rgb> = b.chosen.iter().map(|&i| now.get(i)).collect();
            swatches(ui, &colours, 10.0, 32, 256);
            ui.add_space(4.0);
            egui::Grid::new("paint-adjust-grid").num_columns(2).show(ui, |ui| {
                ui.label(tr("Hue"));
                ui.add(egui::Slider::new(&mut b.adjust.hue, -180.0..=180.0).suffix("\u{B0}"));
                ui.end_row();
                ui.label(tr("Saturation"));
                ui.add(egui::Slider::new(&mut b.adjust.saturation, -100.0..=100.0));
                ui.end_row();
                ui.label(tr("Brightness"));
                ui.add(egui::Slider::new(&mut b.adjust.brightness, -100.0..=100.0));
                ui.end_row();
                ui.label(tr("Contrast"));
                ui.add(egui::Slider::new(&mut b.adjust.contrast, -100.0..=100.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button(tr("Spread")).on_hover_text(tr("An even ramp from the first chosen colour to the last, across the ones between")).clicked() {
                    let mut p = palette_tools::adjusted(&b.base, &b.chosen, &b.adjust);
                    palette_tools::spread_chosen(&mut p, &b.chosen);
                    b.base = p;
                    b.adjust = Adjust::default();
                }
                if ui.button(tr("Reverse")).on_hover_text(tr("The chosen colours in the opposite order")).clicked() {
                    let mut p = palette_tools::adjusted(&b.base, &b.chosen, &b.adjust);
                    palette_tools::reverse_chosen(&mut p, &b.chosen);
                    b.base = p;
                    b.adjust = Adjust::default();
                }
                if ui.button(tr("Reset")).clicked() {
                    b.adjust = Adjust::default();
                    b.base = b.before.clone();
                }
            });
            ui.horizontal(|ui| {
                if ui.button(tr("Apply")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ui.ctx().egui_wants_keyboard_input() {
                    apply = true;
                }
                if ui.button(tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if apply {
            self.close_adjust(b, true);
        } else if cancel || escape || !open {
            self.close_adjust(b, false);
        } else {
            // Shown live: the palette the sliders make, until Apply keeps it or Cancel puts it back.
            let shown = palette_tools::adjusted(&b.base, &b.chosen, &b.adjust);
            if let Some(tab) = self.docs.iter_mut().find(|d| d.id == b.doc).and_then(|d| d.paint.as_deref_mut()) {
                tab.editor.restore_palette(&shown);
            }
            self.paint_adjust = Some(b);
        }
    }
}

#[cfg(test)]
impl AdjustBox {
    /// The box as it opens for the picture in front, for tests.
    pub(super) fn for_test(app: &mut Limoniter) -> AdjustBox {
        app.open_paint_adjust();
        *app.paint_adjust.take().unwrap()
    }

    pub(super) fn set_hue(&mut self, degrees: f32) {
        self.adjust.hue = degrees;
    }
}

#[cfg(test)]
impl Limoniter {
    pub(super) fn close_adjust_for_test(&mut self, b: Box<AdjustBox>, apply: bool) {
        self.close_adjust(b, apply);
    }
}

/// Shift and Ctrl on a palette swatch: Shift chooses the run from the last chosen to this one; Ctrl adds or removes it.
pub(super) fn choose_swatch(sel: &mut Vec<u8>, anchor: &mut Option<u8>, clicked: u8, shift: bool, ctrl: bool, fg: u8) {
    if shift {
        let from = anchor.unwrap_or(fg);
        let (lo, hi) = (from.min(clicked), from.max(clicked));
        if !ctrl {
            sel.clear();
        }
        for i in lo..=hi {
            if !sel.contains(&i) {
                sel.push(i);
            }
        }
    } else if ctrl {
        if sel.is_empty() && fg != clicked {
            sel.push(fg);
        }
        if let Some(at) = sel.iter().position(|&i| i == clicked) {
            sel.remove(at);
        } else {
            sel.push(clicked);
        }
        *anchor = Some(clicked);
    }
    sel.sort_unstable();
    if shift {
        // The run's far end stays where it was, so a second Shift-click reshapes the run.
        if anchor.is_none() {
            *anchor = Some(fg);
        }
    }
}

/// The ring round a chosen swatch.
pub(super) fn mark_chosen(painter: &egui::Painter, rect: Rect) {
    painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(1.5, Color32::from_rgb(255, 210, 0)), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_chooses_a_run_and_ctrl_adds_or_removes_one() {
        let (mut sel, mut anchor) = (Vec::new(), None);
        choose_swatch(&mut sel, &mut anchor, 5, true, false, 2);
        assert_eq!(sel, [2, 3, 4, 5], "from the foreground colour to the clicked one");
        choose_swatch(&mut sel, &mut anchor, 9, false, true, 2);
        assert_eq!(sel, [2, 3, 4, 5, 9]);
        choose_swatch(&mut sel, &mut anchor, 3, false, true, 2);
        assert_eq!(sel, [2, 4, 5, 9]);
        choose_swatch(&mut sel, &mut anchor, 6, true, false, 2);
        assert_eq!(sel, [3, 4, 5, 6], "Shift runs from the last Ctrl-click");
        let (mut one, mut a) = (Vec::new(), None);
        choose_swatch(&mut one, &mut a, 7, false, true, 1);
        assert_eq!(one, [1, 7], "Ctrl joins the foreground colour");
    }
}

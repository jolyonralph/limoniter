//! The Details under a picture preview and in File properties: the summary first, then each section of the report
//! (`image_meta::report`) as a collapsible part with its rows and tables. Tables can be sorted by a column, their
//! columns resized, and a search box filters every table and row at once. The AI badge is drawn here too.
//! What the window must do (open a map, save a file, open an embedded picture) comes back as `Act`s.

use crate::i18n::{tf, tr};
use crate::image_meta::{Ai, AiKind, Report, Table};
use crate::image_strip;
use crate::theme;
use eframe::egui::{self, vec2, Align, Align2, Color32, FontId, Rect, RichText, ScrollArea, Sense, Ui};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The pictures this is shown for, by file ending (for File properties, which reads the file itself).
pub fn is_picture_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    matches!(ext, "png" | "apng" | "jpg" | "jpeg" | "jpe" | "jfif" | "gif" | "webp" | "bmp" | "dib" | "ico" | "cur" | "tif" | "tiff" | "heic" | "heif" | "avif" | "psd" | "psb" | "tga" | "qoi" | "pbm" | "pgm" | "ppm" | "pnm" | "pam" | "pcx" | "iff" | "ilbm" | "lbm" | "ham" | "info")
}

/// The biggest file whose details are worked out.
pub const MOST_BYTES: usize = 64 << 20;

/// A file larger than this has its details worked out on another thread, so the window doesn't stop for them.
pub const BACKGROUND_ABOVE: usize = 2 << 20;

/// The most pixel data handed to the background thread for the colours counted (a picture of 8 megapixels).
const MOST_PIXEL_BYTES: usize = 32 << 20;

/// What the window has to do for the Details.
pub enum Act {
    /// Open a map at this place (latitude, longitude, altitude).
    Map(f64, f64, Option<f64>),
    /// Save this JSON to a file.
    SaveJson(String),
    /// Open an embedded picture in a tab of its own, under this name.
    Open(String, Vec<u8>),
}

/// Everything about a picture file, with the colours counted if its pixels are known.
fn make_report(name: &str, bytes: &[u8], rgba: Option<&[u8]>) -> Report {
    let mut report = crate::image_meta::report(name, bytes);
    if let Some(px) = rgba {
        report.summary.extend(crate::image_format::pixel_facts(px));
    }
    report
}

pub struct ImageDetails {
    pub report: Report,
    /// A line about what the last copy left out.
    pub status: Option<String>,
    search: String,
    sorts: HashMap<(usize, usize), (usize, bool)>,
    widths: HashMap<(usize, usize), Vec<f32>>,
    thumbs: Vec<Option<Option<egui::TextureHandle>>>,
    jump: Option<usize>,
    /// The report being made on another thread, until it arrives.
    loading: Option<Arc<Mutex<Option<Report>>>>,
}

impl ImageDetails {
    /// The details of a picture file. `rgba` is its decoded pixels, if known, for the colours counted.
    pub fn new(name: &str, bytes: &[u8], rgba: Option<&[u8]>) -> Self {
        Self::from_report(make_report(name, bytes, rgba))
    }

    /// The details of a picture file, made on another thread when the file is big, so that a 64 MB TIFF doesn't stop the
    /// window. Until they arrive `report` is empty and `poll` says when they have.
    pub fn new_for(name: &str, bytes: Vec<u8>, rgba: Option<&[u8]>) -> Self {
        if bytes.len() <= BACKGROUND_ABOVE {
            return Self::new(name, &bytes, rgba);
        }
        Self::start(name.to_string(), bytes, rgba.filter(|p| p.len() <= MOST_PIXEL_BYTES).map(<[u8]>::to_vec))
    }

    /// Starts making the details on another thread.
    pub fn start(name: String, bytes: Vec<u8>, rgba: Option<Vec<u8>>) -> Self {
        Self::start_with(move || make_report(&name, &bytes, rgba.as_deref()))
    }

    /// Starts making a report on another thread, whatever it's of.
    pub fn start_with(make: impl FnOnce() -> Report + Send + 'static) -> Self {
        let slot: Arc<Mutex<Option<Report>>> = Arc::new(Mutex::new(None));
        let handed = slot.clone();
        std::thread::spawn(move || {
            let report = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make)).unwrap_or_else(|_| Report {
                summary: vec![(tr("Problem").to_string(), tr("Something went wrong reading this picture's details").to_string())],
                ..Report::default()
            });
            if let Ok(mut held) = handed.lock() {
                *held = Some(report);
            }
        });
        let mut details = Self::from_report(Report::default());
        details.loading = Some(slot);
        details
    }

    /// Whether the details are still being made.
    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Takes the details in if they have arrived: true the one time that happens.
    pub fn poll(&mut self) -> bool {
        let Some(slot) = &self.loading else { return false };
        let Some(report) = slot.lock().ok().and_then(|mut held| held.take()) else { return false };
        self.thumbs = (0..report.embedded.len()).map(|_| None).collect();
        self.report = report;
        self.loading = None;
        true
    }

    /// Details made from a report already made (another kind of file's, from `file_kinds`).
    pub fn from_report(report: crate::image_meta::Report) -> Self {
        let thumbs = (0..report.embedded.len()).map(|_| None).collect();
        Self { report, status: None, search: String::new(), sorts: HashMap::new(), widths: HashMap::new(), thumbs, jump: None, loading: None }
    }

    pub fn set_search(&mut self, text: &str) {
        self.search = text.to_string();
    }

    /// The section that said the picture is AI's work: the first whose name fits the first piece of evidence.
    fn evidence_section(&self) -> usize {
        let Some(ai) = &self.report.ai else { return 0 };
        // The tag reader's own section with the verdict and every piece of evidence, if it made one.
        if let Some(i) = self.report.sections.iter().position(|s| s.title == tr("AI indicators")) {
            return i + 1;
        }
        for ev in &ai.evidence {
            let low = ev.to_lowercase();
            let keys: &[&str] = if low.contains("c2pa") || low.contains("content credentials") || low.contains("jumbf") {
                &["c2pa", "jumbf", "content credentials"]
            } else if low.contains("xmp") {
                &["xmp"]
            } else if low.contains("iptc") {
                &["iptc"]
            } else if low.contains("png text") || low.contains("text chunk") || low.contains("comment") {
                &["text chunks", "comments", "text"]
            } else if low.contains("exif") {
                &["exif", "ifd"]
            } else {
                &[]
            };
            for (i, s) in self.report.sections.iter().enumerate() {
                let title = s.title.to_lowercase();
                if keys.iter().any(|k| title.contains(k)) {
                    return i + 1;
                }
            }
        }
        0
    }

    /// The AI badge, if the metadata says so, for the line with "Edit in Limonite Paint". Clicking it takes the Details to
    /// what said so.
    pub fn badge(&mut self, ui: &mut Ui) {
        self.poll();
        let Some(ai) = self.report.ai.clone() else { return };
        let response = badge(ui, &ai);
        if response.clicked() {
            self.jump = Some(self.evidence_section());
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, salt: &str) -> Vec<Act> {
        let mut acts = Vec::new();
        self.poll();
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Details")).strong().size(14.0));
        if self.is_loading() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Reading the details\u{2026}")).color(theme::text_dim()).size(12.5));
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            return acts;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tr("Search all details")).desired_width(200.0));
            if ui.button(tr("Copy as text")).on_hover_text(tr("Copy every detail as plain text")).clicked() {
                ui.ctx().copy_text(image_strip::report_text(&self.report));
            }
            if ui.button(tr("Copy as JSON")).clicked() {
                ui.ctx().copy_text(image_strip::report_json(&self.report));
            }
            if ui.button(tr("Save as JSON\u{2026}")).clicked() {
                acts.push(Act::SaveJson(image_strip::report_json(&self.report)));
            }
            if let Some((lat, lon, alt)) = self.report.location
                && ui.button(tr("Show on a map")).on_hover_text(format!("{lat:.5}, {lon:.5}")).clicked()
            {
                acts.push(Act::Map(lat, lon, alt));
            }
        });
        if let Some(s) = &self.status {
            ui.label(RichText::new(s).color(theme::text_dim()).size(12.5));
        }
        let q = self.search.trim().to_lowercase();
        // The summary.
        let mut rows: Vec<(String, String)> = Vec::new();
        if let Some(ai) = &self.report.ai {
            rows.push((tr("Made with AI").to_string(), format!("{}: {}", tr(match ai.kind { AiKind::Generated => "AI Generated", AiKind::Edited => "AI Edited" }), ai.evidence.join("; "))));
        }
        rows.extend(self.report.summary.iter().cloned());
        if let Some(o) = self.report.orientation.filter(|o| *o > 1) {
            rows.push((tr("Orientation").to_string(), tf!("EXIF says it is {}; the picture is shown the right way up", image_strip::orientation_note(o))));
        }
        if let Some((lat, lon, alt)) = self.report.location {
            rows.push((tr("Location").to_string(), format!("{lat:.6}, {lon:.6}{}", alt.map_or(String::new(), |a| format!(", {a:.1} m")))));
        }
        let want_summary = self.jump == Some(0);
        let shown: Vec<&(String, String)> = rows.iter().filter(|(k, v)| q.is_empty() || k.to_lowercase().contains(&q) || v.to_lowercase().contains(&q)).collect();
        if !shown.is_empty() {
            let mut h = egui::CollapsingHeader::new(RichText::new(tr("Summary")).strong().size(12.5)).id_salt((salt, "summary")).default_open(true);
            if want_summary || !q.is_empty() {
                h = h.open(Some(true));
            }
            let r = h.show(ui, |ui| rows_grid(ui, &format!("{salt}-summary-rows"), &shown));
            if want_summary {
                r.header_response.scroll_to_me(Some(Align::Min));
                self.jump = None;
            }
        }
        for si in 0..self.report.sections.len() {
            let section = &self.report.sections[si];
            let in_title = !q.is_empty() && section.title.to_lowercase().contains(&q);
            let row_hits: Vec<&(String, String)> = section.rows.iter().filter(|(k, v)| q.is_empty() || in_title || k.to_lowercase().contains(&q) || v.to_lowercase().contains(&q)).collect();
            let table_hits: Vec<usize> = (0..section.tables.len()).filter(|&ti| q.is_empty() || in_title || table_matches(&section.tables[ti], &q)).collect();
            if !q.is_empty() && row_hits.is_empty() && table_hits.is_empty() {
                continue;
            }
            let wanted = self.jump == Some(si + 1);
            let mut h = egui::CollapsingHeader::new(RichText::new(&section.title).strong().size(12.5)).id_salt((salt, si, &section.title)).default_open(section.tables.is_empty());
            if wanted || !q.is_empty() {
                h = h.open(Some(true));
            }
            let mut copies: Vec<String> = Vec::new();
            let widths = &mut self.widths;
            let sorts = &mut self.sorts;
            let r = h.show(ui, |ui| {
                rows_grid(ui, &format!("{salt}-{si}-rows"), &row_hits);
                for &ti in &table_hits {
                    let table = &section.tables[ti];
                    if let Some(tsv) = draw_table(ui, &format!("{salt}-{si}-{ti}"), table, &q, in_title, widths.entry((si, ti)).or_default(), sorts.entry((si, ti)).or_insert((usize::MAX, true))) {
                        copies.push(tsv);
                    }
                }
            });
            if wanted {
                r.header_response.scroll_to_me(Some(Align::Min));
                self.jump = None;
            }
            for c in copies {
                ui.ctx().copy_text(c);
            }
        }
        if !self.report.embedded.is_empty() && q.is_empty() {
            egui::CollapsingHeader::new(RichText::new(tr("Pictures inside it")).strong().size(12.5)).id_salt((salt, "embedded")).default_open(true).show(ui, |ui| {
                for i in 0..self.report.embedded.len() {
                    if self.thumbs[i].is_none() {
                        let bytes = &self.report.embedded[i].1;
                        let tex = crate::pictures::detect("", bytes).and_then(|f| crate::pictures::decode(f, bytes).ok()).map(|p| ui.ctx().load_texture(format!("details-embedded-{i}"), egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba), egui::TextureOptions::LINEAR));
                        self.thumbs[i] = Some(tex);
                    }
                    ui.horizontal(|ui| {
                        if let Some(Some(tex)) = &self.thumbs[i] {
                            let s = tex.size_vec2();
                            let k = (96.0 / s.y).min(160.0 / s.x).min(1.0);
                            ui.add(egui::Image::new(tex).fit_to_exact_size(s * k));
                        }
                        ui.vertical(|ui| {
                            let (label, bytes) = &self.report.embedded[i];
                            ui.label(label);
                            ui.label(RichText::new(crate::image_format::size_text(bytes.len())).color(theme::text_dim()).size(12.0));
                            if ui.button(tr("Open")).on_hover_text(tr("Open this picture in a tab of its own")).clicked() {
                                acts.push(Act::Open(label.clone(), bytes.clone()));
                            }
                        });
                    });
                }
            });
        }
        acts
    }
}

/// The badge: white on red for AI Generated, white on orange for AI Edited.
pub fn badge(ui: &mut Ui, ai: &Ai) -> egui::Response {
    let (text, fill) = match ai.kind {
        AiKind::Generated => (tr("AI Generated"), Color32::from_rgb(0xC6, 0x28, 0x28)),
        AiKind::Edited => (tr("AI Edited"), Color32::from_rgb(0xC2, 0x41, 0x0C)),
    };
    let response = ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE).strong().size(12.0)).fill(fill).stroke(egui::Stroke::NONE).corner_radius(10));
    response.on_hover_ui(|ui| {
        ui.label(RichText::new(tr("The metadata says so:")).strong());
        for e in &ai.evidence {
            ui.label(format!("\u{2022} {e}"));
        }
        ui.label(RichText::new(tr("Click to see where in the Details")).color(theme::text_dim()).size(12.0));
    })
}

fn table_matches(t: &Table, q: &str) -> bool {
    t.title.to_lowercase().contains(q) || t.rows.iter().any(|r| r.iter().any(|c| c.to_lowercase().contains(q)))
}

fn rows_grid(ui: &mut Ui, key: &str, rows: &[&(String, String)]) {
    if rows.is_empty() {
        return;
    }
    let base = ui.scope_id().with(key);
    egui::Grid::new(base).num_columns(2).striped(true).spacing([12.0, 3.0]).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(k).color(theme::text_dim()).size(12.5));
            let shown: String = v.chars().take(4000).collect();
            if ui.add(egui::Label::new(RichText::new(&shown).size(12.5)).wrap().sense(Sense::click())).on_hover_text(tr("Click to copy")).clicked() {
                ui.ctx().copy_text(v.clone());
            }
            ui.end_row();
        }
    });
}

/// `#RRGGBB` as a colour.
fn swatch(cell: &str) -> Option<Color32> {
    let h = cell.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// A table with sortable, resizable columns. Returns its text (tab separated) when "Copy table" is pressed.
fn draw_table(ui: &mut Ui, key: &str, t: &Table, q: &str, whole: bool, widths: &mut Vec<f32>, sort: &mut (usize, bool)) -> Option<String> {
    let mut copy = None;
    let base = ui.scope_id().with(key);
    let mut idx: Vec<usize> = (0..t.rows.len()).filter(|&i| q.is_empty() || whole || t.title.to_lowercase().contains(q) || t.rows[i].iter().any(|c| c.to_lowercase().contains(q))).collect();
    if sort.0 < t.columns.len() {
        let c = sort.0;
        idx.sort_by(|&a, &b| {
            let (x, y) = (t.rows[a].get(c).map_or("", String::as_str), t.rows[b].get(c).map_or("", String::as_str));
            let ord = match (x.trim().parse::<f64>(), y.trim().parse::<f64>()) {
                (Ok(p), Ok(q)) => p.partial_cmp(&q).unwrap_or(std::cmp::Ordering::Equal),
                _ => x.to_lowercase().cmp(&y.to_lowercase()),
            };
            if sort.1 { ord } else { ord.reverse() }
        });
    }
    if widths.len() != t.columns.len() {
        *widths = (0..t.columns.len()).map(|c| (t.rows.iter().take(200).map(|r| r.get(c).map_or(0, |s| s.lines().next().unwrap_or("").chars().count())).max().unwrap_or(0).max(t.columns[c].chars().count()) as f32 * 6.8 + 22.0).clamp(46.0, 360.0)).collect();
    }
    let strip_colours = t.columns.iter().position(|c| c == tr("Colour")).filter(|&c| !t.rows.is_empty() && t.rows.iter().all(|r| r.get(c).and_then(|s| swatch(s)).is_some()));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(&t.title).strong().size(12.5));
        ui.label(RichText::new(if idx.len() == t.rows.len() { tf!("{} rows", t.rows.len()) } else { tf!("{} of {} rows", idx.len(), t.rows.len()) }).color(theme::text_dim()).size(12.0));
        if ui.small_button(tr("Copy table")).on_hover_text(tr("Copy these rows as tab-separated text")).clicked() {
            let shown = Table { title: t.title.clone(), columns: t.columns.clone(), rows: idx.iter().map(|&i| t.rows[i].clone()).collect() };
            copy = Some(image_strip::table_tsv(&shown));
        }
    });
    if let Some(c) = strip_colours {
        // The palette as a strip of swatches.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
            for r in t.rows.iter().take(256) {
                if let Some(col) = r.get(c).and_then(|s| swatch(s)) {
                    let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    ui.painter().rect_filled(rect, 1.0, col);
                    resp.on_hover_text(format!("{} {}", r.first().cloned().unwrap_or_default(), r[c]));
                }
            }
        });
    }
    let row_h = 18.0;
    let font = FontId::proportional(12.0);
    let total: f32 = widths.iter().sum();
    ScrollArea::horizontal().id_salt(base.with("h")).auto_shrink([false, true]).show(ui, |ui| {
        // Header.
        let (rect, _) = ui.allocate_exact_size(vec2(total, row_h + 2.0), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        let mut x = rect.left();
        for c in 0..t.columns.len() {
            let cell = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(widths[c], rect.height()));
            let arrow = if sort.0 == c { if sort.1 { " \u{25B2}" } else { " \u{25BC}" } } else { "" };
            let resp = ui.interact(cell.shrink2(vec2(3.0, 0.0)), base.with(("head", c)), Sense::click());
            ui.painter().with_clip_rect(cell).text(egui::pos2(x + 4.0, cell.center().y), Align2::LEFT_CENTER, format!("{}{arrow}", t.columns[c]), FontId::proportional(12.0), ui.visuals().strong_text_color());
            if resp.on_hover_text(tr("Click to sort by this column")).clicked() {
                *sort = if sort.0 == c { (c, !sort.1) } else { (c, true) };
            }
            let grip = Rect::from_min_size(egui::pos2(cell.right() - 4.0, cell.top()), vec2(8.0, cell.height()));
            let g = ui.interact(grip, base.with(("grip", c)), Sense::drag());
            if g.hovered() || g.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if g.dragged() {
                widths[c] = (widths[c] + g.drag_delta().x).clamp(30.0, 900.0);
            }
            ui.painter().line_segment([egui::pos2(cell.right(), cell.top() + 3.0), egui::pos2(cell.right(), cell.bottom() - 3.0)], egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
            x += widths[c];
        }
        ScrollArea::vertical().id_salt(base.with("v")).max_height(320.0).auto_shrink([false, true]).show_rows(ui, row_h, idx.len(), |ui, range| {
            for k in range {
                let r = &t.rows[idx[k]];
                let (rect, _) = ui.allocate_exact_size(vec2(total, row_h), Sense::hover());
                if k % 2 == 1 {
                    ui.painter().rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
                }
                let mut x = rect.left();
                for (c, &wc) in widths.iter().enumerate() {
                    let cell = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(wc, row_h));
                    let text = r.get(c).map_or("", String::as_str);
                    let shown = text.lines().collect::<Vec<_>>().join(" \u{23CE} ");
                    let mut tx = x + 4.0;
                    if let Some(col) = swatch(text) {
                        let sw = Rect::from_min_size(egui::pos2(x + 3.0, rect.top() + 3.0), vec2(12.0, 12.0));
                        ui.painter().rect_filled(sw, 2.0, col);
                        ui.painter().rect_stroke(sw, 2.0, egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
                        tx += 16.0;
                    }
                    ui.painter().with_clip_rect(cell).text(egui::pos2(tx, cell.center().y), Align2::LEFT_CENTER, &shown, font.clone(), ui.visuals().text_color());
                    if !text.is_empty() {
                        let resp = ui.interact(cell, base.with(("cell", k, c)), Sense::click());
                        if resp.on_hover_text(if text.chars().count() > 300 { text.chars().take(300).collect::<String>() + "\u{2026}" } else { text.to_string() }).clicked() {
                            ui.ctx().copy_text(text.to_string());
                        }
                    }
                    x += wc;
                }
            }
        });
    });
    ui.add_space(4.0);
    copy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swatches_are_hex_colours() {
        assert_eq!(swatch("#FF0080"), Some(Color32::from_rgb(255, 0, 128)));
        assert_eq!(swatch("#FF008"), None);
        assert_eq!(swatch("FF0080"), None);
    }

    #[test]
    fn picture_names() {
        assert!(is_picture_name("a/B.JPG"));
        assert!(!is_picture_name("a.txt"));
    }

    #[test]
    fn the_badge_jumps_to_the_section_that_said_so() {
        let mut d = ImageDetails::new("a.png", b"not a picture", None);
        d.report.sections = vec![crate::image_meta::Section { title: "IHDR".into(), ..Default::default() }, crate::image_meta::Section { title: "Text chunks".into(), ..Default::default() }];
        d.report.ai = Some(Ai { kind: AiKind::Generated, evidence: vec!["PNG text: parameters (Stable Diffusion)".into()] });
        assert_eq!(d.evidence_section(), 2);
    }
}

//! The window's side of screenplays: the pages shown beside the text (following the cursor's scene), the page count
//! and running time in the status bar, printing, saving as PDF, and Final Draft's files in and out.

use super::*;
use crate::screenplay_pages::{self as sp, Options, Pages, Paper};
use std::sync::{Arc, Mutex};

/// The pages of the script in front, kept until its text or the choices change: (tab, text version, A4, CONT'D).
pub(super) type ScriptCache = Mutex<Option<((u64, u64, bool, bool), Arc<Pages>)>>;

/// The most text a script's pages are made of (as large as the preview allows).
const MOST_SCRIPT_BYTES: usize = preview::MOST_PREVIEW_BYTES;

/// What the box that asks which pages is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Print,
    Pdf,
}

/// The box that asks which pages to print or save, while it's open.
struct Ask {
    purpose: Purpose,
    text: String,
    error: String,
    focus: bool,
}

static ASK: Mutex<Option<Ask>> = Mutex::new(None);

/// What is selected in the pages shown: the document and its text's version it is for, and the two ends.
type PageSelection = Option<(u64, u64, (sp::Spot, sp::Spot))>;

static SELECTION: Mutex<PageSelection> = Mutex::new(None);

/// The selection, if it's for this text as it is now (a change to the text takes the selection away).
fn script_selection(doc: u64, version: u64) -> Option<(sp::Spot, sp::Spot)> {
    let held = SELECTION.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    held.filter(|(d, v, _)| *d == doc && *v == version).map(|(_, _, ends)| ends)
}

fn set_script_selection(doc: u64, version: u64, ends: Option<(sp::Spot, sp::Spot)>) {
    *SELECTION.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = ends.map(|e| (doc, version, e));
}

impl Limoniter {
    /// Whether a tab holds a screenplay in Fountain.
    pub(super) fn is_screenplay(doc: &Document) -> bool {
        if doc.hex_mode || doc.placeholder {
            return false;
        }
        let name = doc.path_or_name();
        let ending = name.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
        matches!(ending.as_deref(), Some("fountain" | "spmd" | "ftn")) || doc.language_name() == "Fountain"
    }

    pub(super) fn script_options(&self) -> Options {
        Options { paper: if self.prefs.script_a4 { Paper::A4 } else { Paper::Letter }, contd: self.prefs.script_contd }
    }

    /// The script's text as Fountain.
    fn script_source(doc: &Document) -> Option<String> {
        if doc.text.is_disk_backed() {
            return None;
        }
        let lines = doc.text.all_lines();
        if lines.iter().map(|line| line.len() + 1).sum::<usize>() > MOST_SCRIPT_BYTES {
            return None;
        }
        Some(lines.iter().map(|line| doc.text.format.readable_text(line)).collect::<Vec<_>>().join("\n"))
    }

    /// The script's pages, laid out again only when something has changed.
    pub(super) fn script_pages(&self, doc: &Document) -> Option<Arc<Pages>> {
        if !Self::is_screenplay(doc) {
            return None;
        }
        let options = self.script_options();
        let key = (doc.id, doc.text.version(), options.paper == Paper::A4, options.contd);
        let mut cache = self.script_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((have, pages)) = cache.as_ref()
            && *have == key
        {
            return Some(pages.clone());
        }
        let source = Self::script_source(doc)?;
        let pages = Arc::new(sp::layout(&crate::screenplay::parse(&source), &options));
        *cache = Some((key, pages.clone()));
        Some(pages)
    }

    /// The page count and running time for the status bar.
    pub(super) fn script_status(&self, doc: &Document) -> Option<String> {
        let pages = self.script_pages(doc)?;
        let (count, minutes) = (pages.script_pages(), pages.minutes());
        Some(if count == 1 { crate::i18n::tf!("1 page, about {minutes} min") } else { crate::i18n::tf!("{count} pages, about {minutes} min") })
    }

    /// Draws the pages: each as a sheet of paper, scrolled to the page the cursor is on whenever that changes. A drag
    /// over the pages selects text (a double click a word), which Copy, Ctrl+C or the right-click menu copies as plain
    /// text. Pages with a revision are on that revision's colour of paper.
    pub(super) fn draw_script_preview(&mut self, ui: &mut Ui) {
        let doc = &self.docs[self.active];
        let Some(pages) = self.script_pages(doc) else {
            ui.label(RichText::new(crate::i18n::tr("The pages are too large to show.")).color(theme::text_faint()));
            return;
        };
        let (id, version, caret) = (doc.id, doc.text.version(), doc.text.caret_line);
        let current = pages.page_at_line(caret);
        let mut selection = script_selection(id, version);
        let mut copy_now = false;
        ui.horizontal(|ui| {
            let mut a4 = self.prefs.script_a4;
            ui.selectable_value(&mut a4, false, crate::i18n::tr("Letter"));
            ui.selectable_value(&mut a4, true, crate::i18n::tr("A4"));
            if a4 != self.prefs.script_a4 {
                self.prefs.script_a4 = a4;
                self.save_settings_if_changed();
            }
            if ui.button(crate::i18n::tr("Save as PDF\u{2026}")).clicked() {
                self.pending_command = Some(Command::SaveScriptPdf);
            }
            ui.add_enabled_ui(selection.is_some(), |ui| {
                if ui.button(crate::i18n::tr("Copy")).on_hover_text(crate::i18n::tr("Copy the selected text of the pages")).clicked() {
                    copy_now = true;
                }
            });
            if let Some(words) = self.script_status(&self.docs[self.active]) {
                ui.label(RichText::new(words).color(theme::text_faint()));
            }
        });
        let (page_w, page_h) = pages.paper.size();
        let scale = ((ui.available_width() - 24.0) / page_w).clamp(0.3, 1.3);
        let (sheet_w, sheet_h, gap) = (page_w * scale, page_h * scale, 14.0);
        let mut area = egui::ScrollArea::vertical().id_salt("script-pages").auto_shrink([false, false]);
        if let Some(page) = current.filter(|page| self.script_followed != Some((id, *page))) {
            area = area.vertical_scroll_offset((page as f32 * (sheet_h + gap)).max(0.0));
            self.script_followed = Some((id, page));
        }
        let focus_id = egui::Id::unique("script-pages-focus").with(id);
        let dragging = egui::Id::unique("script-pages-dragging").with(id);
        let focused = ui.memory(|m| m.has_focus(focus_id));
        if focused && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            copy_now = true;
        }
        let mut changed = selection;
        area.show(ui, |ui| {
            for (number, page) in pages.pages.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(sheet_w), sheet_h + gap), egui::Sense::click_and_drag());
                let sheet = egui::Rect::from_min_size(egui::pos2(rect.center().x - sheet_w / 2.0, rect.min.y), egui::vec2(sheet_w, sheet_h));
                let painter = ui.painter_at(rect);
                let paper = page.revision.as_ref().map_or(egui::Color32::WHITE, |r| {
                    let (red, green, blue) = crate::screenplay_revise::page_colour(&r.name);
                    egui::Color32::from_rgb(red, green, blue)
                });
                painter.rect_filled(sheet, 0.0, paper);
                painter.rect_stroke(sheet, 0.0, egui::Stroke::new(1.0, egui::Color32::from_gray(150)), egui::StrokeKind::Outside);
                let (cell_w, row_h) = (sp::CELL_W * scale, sp::ROW_H * scale);
                // Where the pointer is on the paper, in characters and rows.
                let spot = |pos: egui::Pos2| -> sp::Spot { (number, (((pos.y - sheet.min.y) / row_h).floor().max(0.0)) as usize, (((pos.x - sheet.min.x) / cell_w).floor().max(0.0)) as usize) };
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    ui.memory_mut(|m| m.request_focus(focus_id));
                    changed = Some((spot(pos), spot(pos)));
                    ui.data_mut(|d| d.insert_temp(dragging, true));
                } else if response.double_clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    ui.memory_mut(|m| m.request_focus(focus_id));
                    let at = spot(pos);
                    changed = pages.word_at(at).map(|(from, to)| ((at.0, at.1, from), (at.0, at.1, to)));
                } else if response.clicked_by(egui::PointerButton::Primary) {
                    ui.memory_mut(|m| m.request_focus(focus_id));
                    changed = None;
                }
                // A drag goes on over the sheets below and above the one it began on: whichever the pointer is on says
                // where the selection now ends.
                if ui.data(|d| d.get_temp::<bool>(dragging)).unwrap_or(false) {
                    if ui.input(|i| i.pointer.primary_down()) {
                        if let (Some(pos), Some((anchor, _))) = (ui.input(|i| i.pointer.latest_pos()), changed)
                            && sheet.contains(pos)
                        {
                            changed = Some((anchor, spot(pos)));
                        }
                    } else {
                        ui.data_mut(|d| d.insert_temp(dragging, false));
                    }
                }
                if let Some((a, b)) = changed {
                    let (from, to) = if a <= b { (a, b) } else { (b, a) };
                    if (from.0..=to.0).contains(&number) {
                        let text = page.script_rows(pages.paper.rows(), 90);
                        for row in (if number == from.0 { from.1 } else { 0 })..=(if number == to.0 { to.1 } else { text.len().saturating_sub(1) }) {
                            let length = text.get(row).map_or(0, |t| t.chars().count());
                            let start = if number == from.0 && row == from.1 { from.2 } else { 0 };
                            let end = if number == to.0 && row == to.1 { to.2 + 1 } else { length.max(start) };
                            if end > start {
                                let band = egui::Rect::from_min_max(egui::pos2(sheet.min.x + start as f32 * cell_w, sheet.min.y + row as f32 * row_h), egui::pos2(sheet.min.x + end as f32 * cell_w, sheet.min.y + (row + 1) as f32 * row_h));
                                painter.rect_filled(band, 0.0, egui::Color32::from_rgba_unmultiplied(70, 130, 220, 90));
                            }
                        }
                    }
                }
                // The glyphs of the monospaced font are about 0.6 of their size wide, so 12 points of Courier is this.
                let size = 12.0 * scale;
                for line in &page.lines {
                    let mut x = sheet.min.x + line.col as f32 * sp::CELL_W * scale;
                    let y = sheet.min.y + line.row as f32 * sp::ROW_H * scale;
                    for run in &line.runs {
                        let format = egui::TextFormat {
                            color: egui::Color32::BLACK,
                            font_id: egui::FontId::monospace(size),
                            italics: run.style.italic,
                            underline: if run.style.underline { egui::Stroke::new(1.0, egui::Color32::BLACK) } else { egui::Stroke::NONE },
                            ..Default::default()
                        };
                        let mut job = egui::text::LayoutJob::default();
                        job.append(&run.text, 0.0, format);
                        let galley = painter.layout_job(job);
                        painter.galley(egui::pos2(x, y), galley.clone(), egui::Color32::BLACK);
                        if run.style.bold {
                            painter.galley(egui::pos2(x + 0.6 * scale, y), galley, egui::Color32::BLACK);
                        }
                        x += run.text.chars().count() as f32 * sp::CELL_W * scale;
                    }
                }
                crate::fit::context_menu(&response, |ui| {
                    if ui.add_enabled(changed.is_some(), egui::Button::new(crate::i18n::tr("Copy"))).clicked() {
                        copy_now = true;
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Select all")).clicked() {
                        let last = pages.pages.len().saturating_sub(1);
                        changed = Some(((0, 0, 0), (last, pages.paper.rows(), 89)));
                        ui.close();
                    }
                });
            }
        });
        if changed != selection {
            selection = changed;
            set_script_selection(id, version, selection);
        }
        if copy_now
            && let Some((a, b)) = selection
        {
            let text = pages.text_between(a, b);
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
    }

    /// The script in front, read from its text.
    fn current_script(&self) -> Option<crate::screenplay::Script> {
        Self::script_source(&self.docs[self.active]).map(|text| crate::screenplay::parse(&text))
    }

    /// The script's pages, cut down to a range if there is one: none of them is an error.
    fn script_pages_in(&self, spans: Option<&crate::page_range::Spans>) -> Result<Pages, String> {
        let Some(script) = self.current_script() else {
            return Err(crate::i18n::tr("This script is too large to lay out as pages.").to_string());
        };
        let pages = sp::layout(&script, &self.script_options());
        let Some(spans) = spans else { return Ok(pages) };
        let chosen = pages.select(|page| Pages::in_range(page, spans));
        if chosen.pages.is_empty() { Err(crate::i18n::tr("The script has no pages in that range.").to_string()) } else { Ok(chosen) }
    }

    /// Print: a screenplay goes to the printer as pages, in Courier at ten characters to the inch. Windows asks which
    /// pages in its own box; elsewhere Limoniter asks first.
    pub(super) fn print_script(&mut self) {
        if cfg!(windows) {
            return self.print_script_pages(None);
        }
        if self.current_script().is_none() {
            return self.message("Print", crate::i18n::tr("This script is too large to print as pages.").into());
        }
        *ASK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Ask { purpose: Purpose::Print, text: String::new(), error: String::new(), focus: true });
    }

    fn print_script_pages(&mut self, spans: Option<crate::page_range::Spans>) {
        let pages = match self.script_pages_in(spans.as_ref()) {
            Ok(pages) => pages,
            Err(problem) => return self.message("Print", problem),
        };
        let doc = &self.docs[self.active];
        let title = doc.path.as_ref().map_or_else(|| doc.name(), |path| path.display().to_string());
        let rows = crate::screenplay_out::to_rows(&pages);
        let script = print::ScriptPrint { pdf: crate::screenplay_out::to_pdf(&pages, &title), drawn: crate::screenplay_out::to_drawn(&pages), page_rows: self.script_options().paper.rows(), pages: pages.pages.len() };
        let job = print::Job { title, rows: print::Rows::Ready(rows), selection: None, header: false, line_numbers: false, script: Some(script) };
        match print::ask_and_print(job) {
            Ok(Some(outcome)) => {
                self.print_job = Some(outcome);
                self.print_status = "Printing...".to_string();
            }
            Ok(None) => {}
            Err(problem) => self.message("Print", problem),
        }
    }

    /// File, Save the script as PDF: asks which pages, then the pages, with a bookmark for each scene.
    pub(super) fn save_script_pdf(&mut self) {
        if self.current_script().is_none() {
            return self.message("Save as PDF", crate::i18n::tr("This script is too large to lay out as pages.").into());
        }
        *ASK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Ask { purpose: Purpose::Pdf, text: String::new(), error: String::new(), focus: true });
    }

    fn save_script_pdf_pages(&mut self, spans: Option<crate::page_range::Spans>) {
        let pages = match self.script_pages_in(spans.as_ref()) {
            Ok(pages) => pages,
            Err(problem) => return self.message("Save as PDF", problem),
        };
        let doc = &self.docs[self.active];
        let name = doc.path_or_name().file_stem().map_or_else(|| "script".to_string(), |n| n.to_string_lossy().into_owned());
        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the script as PDF")).set_file_name(format!("{name}.pdf")).add_filter(crate::i18n::tr("PDF document"), &["pdf"]);
        if let Some(folder) = doc.path.as_deref().and_then(Path::parent) {
            picker = picker.set_directory(folder);
        }
        let Some(target) = picker.save_file() else { return };
        let bytes = crate::screenplay_out::to_pdf(&pages, &name);
        if let Err(e) = codec::write_file(&target, &bytes) {
            self.message("Save as PDF", crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display()));
        }
    }

    /// The box that asks which pages to print or save, while it's open.
    pub(super) fn script_pages_window(&mut self, ctx: &egui::Context) {
        let mut held = ASK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(ask) = held.as_mut() else { return };
        let summary = self.script_pages(&self.docs[self.active]).map(|pages| {
            let count = pages.script_pages();
            let labels: Vec<&str> = pages.pages.iter().filter_map(|p| p.label.as_deref()).filter(|l| l.ends_with(|c: char| c.is_ascii_alphabetic())).collect();
            if count == 1 { crate::i18n::tr("The script has 1 page.").to_string() } else if labels.is_empty() { crate::i18n::tf!("The script has {count} pages.") } else { crate::i18n::tf!("The script has {count} pages, with the lettered pages of a locked script ({}).", labels.join(", ")) }
        });
        let (mut open, mut go, mut cancel) = (true, false, false);
        let title = if ask.purpose == Purpose::Print { crate::i18n::tr("Print the script") } else { crate::i18n::tr("Save the script as PDF") };
        crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            if let Some(summary) = &summary {
                ui.label(summary);
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Pages:"));
                let edit = ui.add(egui::TextEdit::singleline(&mut ask.text).hint_text(crate::i18n::tr("all of them")).desired_width(220.0));
                if ask.focus {
                    edit.request_focus();
                    ask.focus = false;
                }
                if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = true;
                }
            });
            ui.label(RichText::new(crate::i18n::tr("Write the pages like 3-7, 12, or leave it empty for all of them. The title page goes with page 1.")).color(theme::text_faint()).size(12.0));
            if !ask.error.is_empty() {
                ui.label(RichText::new(ask.error.as_str()).color(theme::rainbow_mistake()));
            }
            ui.horizontal(|ui| {
                if ui.button(if ask.purpose == Purpose::Print { crate::i18n::tr("Print") } else { crate::i18n::tr("Save\u{2026}") }).clicked() {
                    go = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        if !open || cancel {
            *held = None;
            return;
        }
        if go {
            match crate::page_range::Spans::parse(&ask.text) {
                Ok(spans) => {
                    let purpose = ask.purpose;
                    *held = None;
                    drop(held);
                    match purpose {
                        Purpose::Print => self.print_script_pages(spans),
                        Purpose::Pdf => self.save_script_pdf_pages(spans),
                    }
                }
                Err(problem) => ask.error = problem,
            }
        }
    }

    /// File, Save the script as Final Draft: keeps the title page, scene numbers, dual dialogue and emphasis.
    pub(super) fn save_script_fdx(&mut self) {
        let doc = &self.docs[self.active];
        let Some(script) = self.current_script() else {
            return self.message("Save as Final Draft", crate::i18n::tr("This script is too large to convert.").into());
        };
        let name = doc.path_or_name().file_stem().map_or_else(|| "script".to_string(), |n| n.to_string_lossy().into_owned());
        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the script as Final Draft")).set_file_name(format!("{name}.fdx")).add_filter(crate::i18n::tr("Final Draft script"), &["fdx"]);
        if let Some(folder) = doc.path.as_deref().and_then(Path::parent) {
            picker = picker.set_directory(folder);
        }
        let Some(target) = picker.save_file() else { return };
        if let Err(e) = codec::write_file(&target, crate::fdx::write(&script).as_bytes()) {
            self.message("Save as Final Draft", crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display()));
        }
    }

    /// Opens a Final Draft file as Fountain text in a tab of its own, named for the file, so that saving it keeps
    /// the Fountain and Save as Final Draft puts it back. False if it can't be read, so it opens as the XML it is.
    pub(super) fn open_final_draft(&mut self, path: &Path) -> bool {
        let Ok(bytes) = std::fs::read(path) else { return false };
        if !crate::fdx::looks_like(&bytes) {
            return false;
        }
        let read = match crate::fdx::read(&bytes) {
            Ok(read) => read,
            Err(problem) => {
                warn(&problem);
                return false;
            }
        };
        let stem = path.file_stem().map_or_else(|| "script".to_string(), |s| s.to_string_lossy().into_owned());
        self.note_recent_file(path);
        self.open_bytes_as_new(&format!("{stem}.fountain"), crate::fdx::to_fountain(&read.script).into_bytes());
        if !read.lost.is_empty() {
            self.message("Final Draft", crate::i18n::tf!("Opened as Fountain text. Final Draft has some things Limoniter doesn't keep:\n\n{}", read.lost.join("\n")));
        }
        true
    }
}

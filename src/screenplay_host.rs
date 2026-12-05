//! The window's side of screenplays: the pages shown beside the text (following the cursor's scene), the page count
//! and running time in the status bar, printing, saving as PDF, and Final Draft's files in and out.

use super::*;
use crate::screenplay_pages::{self as sp, Options, Pages, Paper};
use std::sync::{Arc, Mutex};

/// The pages of the script in front, kept until its text or the choices change: (tab, text version, A4, CONT'D).
pub(super) type ScriptCache = Mutex<Option<((u64, u64, bool, bool), Arc<Pages>)>>;

/// The most text a script's pages are made of (as large as the preview allows).
const MOST_SCRIPT_BYTES: usize = preview::MOST_PREVIEW_BYTES;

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

    /// Draws the pages: each as a sheet of paper, scrolled to the page the cursor is on whenever that changes.
    pub(super) fn draw_script_preview(&mut self, ui: &mut Ui) {
        let doc = &self.docs[self.active];
        let Some(pages) = self.script_pages(doc) else {
            ui.label(RichText::new(crate::i18n::tr("The pages are too large to show.")).color(theme::text_faint()));
            return;
        };
        let (id, caret) = (doc.id, doc.text.caret_line);
        let current = pages.page_at_line(caret);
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
        area.show(ui, |ui| {
            for page in &pages.pages {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(sheet_w), sheet_h + gap), egui::Sense::hover());
                let sheet = egui::Rect::from_min_size(egui::pos2(rect.center().x - sheet_w / 2.0, rect.min.y), egui::vec2(sheet_w, sheet_h));
                let painter = ui.painter_at(rect);
                painter.rect_filled(sheet, 0.0, egui::Color32::WHITE);
                painter.rect_stroke(sheet, 0.0, egui::Stroke::new(1.0, egui::Color32::from_gray(150)), egui::StrokeKind::Outside);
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
            }
        });
    }

    /// The script in front, read from its text.
    fn current_script(&self) -> Option<crate::screenplay::Script> {
        Self::script_source(&self.docs[self.active]).map(|text| crate::screenplay::parse(&text))
    }

    /// Print: a screenplay goes to the printer as pages, in Courier at ten characters to the inch.
    pub(super) fn print_script(&mut self) {
        let doc = &self.docs[self.active];
        let Some(script) = self.current_script() else {
            return self.message("Print", crate::i18n::tr("This script is too large to print as pages.").into());
        };
        let options = self.script_options();
        let pages = sp::layout(&script, &options);
        let title = doc.path.as_ref().map_or_else(|| doc.name(), |path| path.display().to_string());
        let rows = crate::screenplay_out::to_rows(&pages);
        let script = print::ScriptPrint { pdf: crate::screenplay_out::to_pdf(&pages, &title), page_rows: options.paper.rows(), pages: pages.pages.len() };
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

    /// File, Save the script as PDF: the pages, with a bookmark for each scene.
    pub(super) fn save_script_pdf(&mut self) {
        let doc = &self.docs[self.active];
        let Some(script) = self.current_script() else {
            return self.message("Save as PDF", crate::i18n::tr("This script is too large to lay out as pages.").into());
        };
        let name = doc.path_or_name().file_stem().map_or_else(|| "script".to_string(), |n| n.to_string_lossy().into_owned());
        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the script as PDF")).set_file_name(format!("{name}.pdf")).add_filter(crate::i18n::tr("PDF document"), &["pdf"]);
        if let Some(folder) = doc.path.as_deref().and_then(Path::parent) {
            picker = picker.set_directory(folder);
        }
        let Some(target) = picker.save_file() else { return };
        let bytes = crate::screenplay_out::to_pdf(&sp::layout(&script, &self.script_options()), &name);
        if let Err(e) = codec::write_file(&target, &bytes) {
            self.message("Save as PDF", crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display()));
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

//! The window's side of old documents shown as pages: the bar above the page, the line offering a conversion when a
//! reader isn't sure, the Read as box, converting many documents into RTF at once, and the screenshot steps. The page
//! itself, and its link to the bytes, are `legacy_page`.

use super::*;
use crate::legacy_docs::{self, Kind, Probe};
use crate::legacy_page::LegacyPage;

/// What the person asked of the bar.
enum PageAct {
    SaveRtf,
    EditRtf,
    ReadAs,
    Raw,
    GoTo(usize),
}

/// The Read as box: every reader, one chosen.
pub(super) struct ReadAsBox {
    chosen: usize,
    error: String,
}

/// The report of a batch, shown in a box of its own as it can be long.
pub(super) struct BatchReport {
    text: String,
}

impl Limoniter {
    /// The name of the file in front, without the place in an image it came from.
    pub(super) fn legacy_file_name(&self) -> String {
        let whole = self.docs[self.active].path_or_name().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        whole.rsplit('\u{203A}').next().unwrap_or(&whole).trim().to_string()
    }

    /// The file in front converted: by the reader the page was made with or the person chose, else the one that
    /// recognises it.
    pub(super) fn legacy_converted(&self) -> Result<legacy_docs::Doc, String> {
        let name = self.legacy_file_name();
        let bytes = self.document_bytes();
        legacy_docs::batch::convert_file(&name, &bytes, self.docs[self.active].legacy).map(|(_, doc)| doc)
    }

    /// Shows the file in front as a page, read by this reader (or the one the probe found), and says if it can't.
    pub(super) fn show_converted(&mut self, kind: Option<Kind>) {
        let name = self.legacy_file_name();
        let bytes = self.document_bytes();
        let probe = legacy_docs::probe(&name, &bytes);
        let Some(kind) = kind.or_else(|| probe.as_ref().map(|p| p.kind)) else {
            return self.message("Show converted", crate::i18n::tr("This isn't a document Limoniter can convert.").into());
        };
        let chosen = probe.as_ref().is_none_or(|p| p.kind != kind);
        match LegacyPage::build(&name, &bytes, kind, probe.filter(|p| p.kind == kind), chosen) {
            Ok(page) => {
                let doc = self.doc();
                doc.legacy = Some(kind);
                doc.legacy_hint = None;
                doc.legacy_page = Some(Box::new(page));
                self.pending_focus = true;
            }
            Err(why) => self.message("Read as", crate::i18n::tf!("{} couldn't read this file as a document.\n\n{}", kind.name(), why)),
        }
    }

    /// The line above the bytes of a file a reader isn't sure of: what it may be, and the way to see it converted.
    pub(super) fn legacy_hint_strip(&mut self, ui: &mut Ui, index: usize) {
        let doc = &self.docs[index];
        let Some(probe) = doc.legacy_hint.clone().filter(|_| doc.legacy_page.is_none()) else { return };
        let (mut show, mut read_as) = (false, false);
        egui::Frame::new().fill(theme::editor_back()).inner_margin(egui::Margin { left: 8, right: 8, top: 2, bottom: 2 }).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tf!("This may be a {} document ({}).", probe.kind.name(), probe.evidence)).color(theme::text_dim()).size(12.5));
                show = ui.button(crate::i18n::tr("Show converted")).on_hover_text(crate::i18n::tr("Show the file as the page this reader makes of it, leaving the file as it is")).clicked();
                read_as = ui.button(crate::i18n::tr("Read as\u{2026}")).on_hover_text(crate::i18n::tr("Choose which reader to use, from all of them")).clicked();
            });
        });
        if show {
            self.active = index;
            self.show_converted(Some(probe.kind));
        } else if read_as {
            self.open_read_as(Some(probe.kind));
        }
    }

    /// Opens the Read as box, with the reader that was guessed already chosen.
    pub(super) fn open_read_as(&mut self, guess: Option<Kind>) {
        let chosen = guess.and_then(|g| legacy_docs::ALL_KINDS.iter().position(|k| *k == g)).unwrap_or(0);
        self.dialog = Dialog::ReadAs(Box::new(ReadAsBox { chosen, error: String::new() }));
    }

    /// The Read as box. True while it's up.
    pub(super) fn read_as_dialog(&mut self, ctx: &egui::Context) -> bool {
        let Dialog::ReadAs(state) = &mut self.dialog else { return false };
        let (mut go, mut cancel) = (false, ctx.input(|i| i.key_pressed(egui::Key::Escape)));
        let mut picked = state.chosen;
        let error = state.error.clone();
        crate::fit::Dialog::new(crate::i18n::tr("Read as\u{2026}")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.label(crate::i18n::tr("Read this file as a document from one of these programs. The file itself is left as it is."));
                ui.add_space(4.0);
                for (i, kind) in legacy_docs::ALL_KINDS.iter().enumerate() {
                    if ui.add(Button::selectable(picked == i, kind.name())).clicked() {
                        picked = i;
                    }
                }
                if !error.is_empty() {
                    ui.label(RichText::new(&error).color(theme::rainbow_mistake()));
                }
            }
            crate::fit::Part::Buttons => {
                ui.horizontal(|ui| {
                    go = ui.button(crate::i18n::tr("Read")).clicked();
                    cancel |= ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            }
        });
        if let Dialog::ReadAs(state) = &mut self.dialog {
            state.chosen = picked;
        }
        if go {
            let kind = legacy_docs::ALL_KINDS[picked];
            let name = self.legacy_file_name();
            let bytes = self.document_bytes();
            let probe = legacy_docs::probe(&name, &bytes);
            match LegacyPage::build(&name, &bytes, kind, probe.filter(|p| p.kind == kind), true) {
                Ok(page) => {
                    self.close_dialog();
                    let doc = self.doc();
                    doc.legacy = Some(kind);
                    doc.legacy_hint = None;
                    doc.legacy_page = Some(Box::new(page));
                }
                Err(why) => {
                    if let Dialog::ReadAs(state) = &mut self.dialog {
                        state.error = crate::i18n::tf!("{} couldn't read this file: {}", kind.name(), why);
                    }
                }
            }
        } else if cancel {
            self.close_dialog();
        }
        true
    }

    /// Draws a document as a page: the bar, the notes if they're open, the page and, beside it, the bytes.
    pub(super) fn legacy_page_view(&mut self, ui: &mut Ui, index: usize, view: ViewOptions, input_on: bool) {
        let Some(mut page) = self.docs[index].legacy_page.take() else { return };
        let mut act = None;
        egui::Frame::new().fill(theme::editor_back()).inner_margin(egui::Margin { left: 8, right: 8, top: 3, bottom: 3 }).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(page.title()).strong().size(13.0));
                let basis = page.basis();
                if !basis.is_empty() {
                    ui.label(RichText::new(basis).color(theme::text_dim()).size(12.0));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(crate::i18n::tr("Save as RTF\u{2026}")).on_hover_text(crate::i18n::tr("Write the converted document to a new RTF file. The old file isn't changed")).clicked() {
                    act = Some(PageAct::SaveRtf);
                }
                if ui.button(crate::i18n::tr("Edit as RTF")).on_hover_text(crate::i18n::tr("Open the converted document in a new tab, to edit it as a page")).clicked() {
                    act = Some(PageAct::EditRtf);
                }
                let on = page.show_bytes;
                if ui.selectable_label(on, crate::i18n::tr("Bytes")).on_hover_text(crate::i18n::tr("Show the file's own bytes beside the page; selecting text shows its bytes, and the other way round")).clicked() {
                    page.show_bytes = !on;
                }
                let notes = page.doc.notes.len();
                let label = crate::i18n::tf!("Notes ({})", notes);
                if ui.add_enabled(notes > 0, Button::selectable(page.show_notes && notes > 0, label)).on_hover_text(crate::i18n::tr("What the reader skipped or stopped at, and where")).clicked() {
                    page.show_notes = !page.show_notes;
                }
                if ui.button(crate::i18n::tr("Read as\u{2026}")).on_hover_text(crate::i18n::tr("Choose which reader to use, from all of them")).clicked() {
                    act = Some(PageAct::ReadAs);
                }
                if ui.button(crate::i18n::tr("Raw file")).on_hover_text(crate::i18n::tr("Leave the page and show the file as bytes or text, as any other file")).clicked() {
                    act = Some(PageAct::Raw);
                }
            });
            if page.show_notes && !page.doc.notes.is_empty() {
                let marked: Vec<String> = page.doc.problems.iter().map(|p| crate::i18n::tf!("At byte 0x{:X}: {}", p.at, p.text)).collect();
                egui::ScrollArea::vertical().max_height(110.0).id_salt("legacy-notes").show(ui, |ui| {
                    for note in page.doc.notes.iter().filter(|n| !marked.contains(n)) {
                        ui.label(RichText::new(note).color(theme::text_dim()).size(12.0));
                    }
                    for (n, p) in page.doc.problems.iter().enumerate() {
                        let line = crate::i18n::tf!("Note {}: at byte 0x{:X}: {}", n + 1, p.at, p.text);
                        if ui.link(RichText::new(line).size(12.0)).on_hover_text(crate::i18n::tr("Show this byte in the bytes beside the page")).clicked() {
                            act = Some(PageAct::GoTo(p.at));
                        }
                    }
                });
            }
        });
        let rest = ui.available_rect_before_wrap();
        ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| {
            if page.show_bytes {
                let (page_part, bytes_part) = {
                    let half = (rest.width() / 2.0).floor();
                    (egui::Rect::from_min_size(rest.min, egui::vec2(half - 2.0, rest.height())), egui::Rect::from_min_max(egui::pos2(rest.min.x + half + 2.0, rest.min.y), rest.max))
                };
                ui.scope_builder(egui::UiBuilder::new().max_rect(page_part), |ui| {
                    ui.set_clip_rect(page_part);
                    crate::visual_rtf_view::show(ui, &mut page.buffer, &mut page.state, input_on);
                });
                ui.scope_builder(egui::UiBuilder::new().max_rect(bytes_part), |ui| {
                    ui.set_clip_rect(bytes_part);
                    let format = self.docs[index].text.format.clone();
                    let page = &mut *page;
                    views::hex_view(ui, &mut page.hex, &mut page.hex_state, &format, view, input_on, None);
                });
            } else {
                crate::visual_rtf_view::show(ui, &mut page.buffer, &mut page.state, input_on);
            }
        });
        page.follow_selections();
        self.docs[index].legacy_page = Some(page);
        match act {
            Some(PageAct::SaveRtf) => self.save_document_as(legacy_docs::Target::Rtf),
            Some(PageAct::EditRtf) => self.open_as_document(),
            Some(PageAct::ReadAs) => {
                let kind = self.docs[index].legacy;
                self.open_read_as(kind);
            }
            Some(PageAct::Raw) => self.docs[index].legacy_page = None,
            Some(PageAct::GoTo(at)) => {
                if let Some(page) = self.docs[index].legacy_page.as_mut() {
                    page.show_byte(at);
                }
            }
            None => {}
        }
    }

    /// Converts documents into RTF, in a folder the person picks, and reports what came of each. The files come as
    /// names and bytes, or why the bytes couldn't be had.
    pub(super) fn convert_documents_to_rtf(&mut self, files: Vec<(String, Result<Vec<u8>, String>)>, start_in: Option<PathBuf>) {
        if files.is_empty() {
            return self.message("Convert to RTF", crate::i18n::tr("There are no documents to convert here.").into());
        }
        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose the folder for the RTF files"));
        if let Some(folder) = start_in {
            picker = picker.set_directory(folder);
        }
        let Some(folder) = picker.pick_folder() else { return };
        self.finish_batch(files, &folder);
    }

    /// The conversion itself, into a folder already chosen.
    pub(super) fn finish_batch(&mut self, files: Vec<(String, Result<Vec<u8>, String>)>, folder: &Path) {
        let reports = legacy_docs::batch::convert_all(files, folder);
        let text = legacy_docs::batch::summary(&reports, folder);
        self.dialog = Dialog::DocBatch(Box::new(BatchReport { text }));
    }

    /// The batch report box. True while it's up.
    pub(super) fn doc_batch_dialog(&mut self, ctx: &egui::Context) -> bool {
        let Dialog::DocBatch(report) = &self.dialog else { return false };
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        crate::fit::Dialog::new(crate::i18n::tr("Convert to RTF")).collapsible(false).resizable(true).default_width(560.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add(egui::Label::new(report.text.as_str()).wrap());
                });
            }
            crate::fit::Part::Buttons => close |= ui.button(crate::i18n::tr("OK")).clicked(),
        });
        if close {
            self.close_dialog();
        }
        true
    }

    /// Project panel: the files, or the documents in a folder, converted to RTF.
    pub(super) fn convert_paths_to_rtf(&mut self, path: &Path) {
        let mut paths: Vec<PathBuf> = if path.is_dir() { std::fs::read_dir(path).map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file()).collect()).unwrap_or_default() } else { vec![path.to_path_buf()] };
        paths.sort();
        let mut files = Vec::new();
        for p in paths {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let bytes = match std::fs::metadata(&p) {
                Ok(m) if m.len() > legacy_docs::MOST_OPENED_BYTES as u64 => Err(crate::i18n::tr("The file is too large to be a document.").to_string()),
                Ok(_) => std::fs::read(&p).map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            // In a folder, only what a reader recognises is a document; a file named by itself is tried whatever it is.
            if path.is_dir() && !bytes.as_ref().is_ok_and(|b| legacy_docs::detect(&name, b).is_some()) {
                continue;
            }
            files.push((name, bytes));
        }
        let folder = path.parent().filter(|_| !path.is_dir()).or(Some(path)).map(Path::to_path_buf);
        self.convert_documents_to_rtf(files, folder);
    }

    /// Screenshot step: `legacy:bytes`, `legacy:notes`, `legacy:select=3-8` (characters of the page's text), `legacy:select-text=bold` (the first place those words are),
    /// `legacy:readas`, `legacy:show` (the converted page for a file a reader wasn't sure of).
    pub(super) fn legacy_screenshot_step(&mut self, value: &str) {
        let index = self.active;
        match value.split_once('=').unwrap_or((value, "")) {
            ("bytes", _) => {
                if let Some(page) = self.docs[index].legacy_page.as_mut() {
                    page.show_bytes = true;
                }
            }
            ("notes", _) => {
                if let Some(page) = self.docs[index].legacy_page.as_mut() {
                    page.show_notes = true;
                }
            }
            ("select", range) => {
                if let Some(page) = self.docs[index].legacy_page.as_mut() {
                    let (a, b) = range.split_once('-').map_or((0, 0), |(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)));
                    page.state.ensure(&page.buffer);
                    page.show_bytes = true;
                    page.select_plain(a, b);
                }
            }
            ("select-text", words) => {
                if let Some(page) = self.docs[index].legacy_page.as_mut() {
                    page.state.ensure(&page.buffer);
                    let text = page.state.doc.as_ref().map(|d| d.plain_text(0, d.chars.len())).unwrap_or_default();
                    if let Some(at) = text.find(words) {
                        let from = text[..at].chars().count();
                        page.show_bytes = true;
                        page.select_plain(from, from + words.chars().count());
                    }
                }
            }
            ("readas", _) => {
                let kind = self.docs[index].legacy_hint.as_ref().map(|p: &Probe| p.kind);
                self.open_read_as(kind);
            }
            ("show", _) => self.show_converted(None),
            ("batch", folder) => {
                // The documents of a folder converted into a folder of its own, for the report's picture.
                let from = PathBuf::from(folder);
                let into = from.join("rtf-out");
                let _ = std::fs::create_dir_all(&into);
                let mut files = Vec::new();
                if let Ok(read) = std::fs::read_dir(&from) {
                    let mut names: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file()).collect();
                    names.sort();
                    for p in names {
                        files.push((p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), std::fs::read(&p).map_err(|e| e.to_string())));
                    }
                }
                self.finish_batch(files, &into);
            }
            _ => {}
        }
    }
}

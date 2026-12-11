//! The window's side of compiling a manuscript: the Compile box (what goes in, the details for the title page and
//! header, the format and the file type), reading the chapters from their tabs or files, and saving the result.
//! The last choices are kept in the book's order file, so they're there next time.

use super::*;
use crate::manuscript;
use crate::manuscript_compile::{self as compile, Compiled, Face, Format, Options, Output, Paper, Source};

/// The Compile box.
pub(super) struct CompileBox {
    options: Options,
    /// Each chapter of the book in order: its path in the book, its name, and its words.
    chapters: Vec<(String, String, usize)>,
    problem: String,
}

impl CompileBox {
    /// What's chosen in the box now.
    #[cfg(test)]
    pub(super) fn chosen(&self) -> &Options {
        &self.options
    }

    /// For a screenshot: "format;output", for example "book;epub".
    pub(super) fn show_for_screenshot(&mut self, value: &str) {
        let (format, output) = value.split_once(';').unwrap_or((value, ""));
        if format == "book" {
            self.options.format = Format::Book;
        }
        self.options.output = match output {
            "epub" => Output::Epub,
            "pdf" => Output::Pdf,
            _ => self.options.output,
        };
        if self.options.author.is_empty() {
            self.options.author = "Jane Q. Smith".to_string();
            self.options.contact = "Jane Q. Smith\n1 High Street\nTownsville AB1 2CD".to_string();
        }
    }
}

impl Limoniter {
    pub(super) fn open_compile_box(&mut self) {
        let Some(book) = &self.manuscript.book else {
            return;
        };
        let options = Options::from_json(book.ms.compile_settings(), &book.ms.title);
        let chapters = book.chapters.iter().map(|c| (c.rel.clone(), c.title(), c.parsed.words)).collect();
        self.dialog = Dialog::CompileManuscript(Box::new(CompileBox { options, chapters, problem: String::new() }));
    }

    pub(super) fn compile_manuscript_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::CompileManuscript(state) = &mut self.dialog else {
            return false;
        };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut go = false;
        let words: usize = state.chapters.iter().filter(|(rel, ..)| !state.options.left_out.contains(rel)).map(|c| c.2).sum();
        crate::fit::Dialog::new(crate::i18n::tr("Compile manuscript")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(560.0);
                ui.strong(crate::i18n::tr("What goes in"));
                ui.checkbox(&mut state.options.title_page, crate::i18n::tr("A title page, from the details below"));
                egui::ScrollArea::vertical().id_salt("compile-chapters").max_height(150.0).show(ui, |ui| {
                    for (rel, title, count) in &state.chapters {
                        let mut put_in = !state.options.left_out.contains(rel);
                        if ui.checkbox(&mut put_in, crate::i18n::tf!("{} ({} words)", title, manuscript::thousands(*count as i64))).changed() {
                            state.options.left_out.retain(|r| r != rel);
                            if !put_in {
                                state.options.left_out.push(rel.clone());
                            }
                        }
                    }
                });
                let chosen = state.chapters.iter().filter(|(rel, ..)| !state.options.left_out.contains(rel)).count();
                let about = crate::i18n::tf!("about {} words", manuscript::thousands(compile::rounded_words(words) as i64));
                ui.label(egui::RichText::new(crate::i18n::tf!("{} chapters, in the order of the outline, {}", chosen, about)).color(theme::text_faint()));
                ui.add_space(6.0);
                ui.strong(crate::i18n::tr("The details"));
                egui::Grid::new("compile-details").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Title"));
                    ui.text_edit_singleline(&mut state.options.title);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Author"));
                    ui.text_edit_singleline(&mut state.options.author).on_hover_text(crate::i18n::tr("The name under the title; its last word is the surname in the header"));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Short title"));
                    ui.text_edit_singleline(&mut state.options.short_title).on_hover_text(crate::i18n::tr("For the header; if empty, the first three words of the title"));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Contact"));
                    ui.add(egui::TextEdit::multiline(&mut state.options.contact).desired_rows(3).desired_width(330.0).hint_text(crate::i18n::tr("Name, address, email: one to a line, for the top of the title page")));
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.strong(crate::i18n::tr("The format"));
                ui.radio_value(&mut state.options.format, Format::Standard, crate::i18n::tr("Standard manuscript: double-spaced, a header with surname, title and page number, chapters a third of the way down a new page"));
                ui.radio_value(&mut state.options.format, Format::Book, crate::i18n::tr("Book: a serif face, single-spaced, indented paragraphs, for reading"));
                ui.horizontal_wrapped(|ui| {
                    if state.options.format == Format::Standard {
                        ui.label(crate::i18n::tr("Face"));
                        ui.radio_value(&mut state.options.face, Face::Courier, "Courier");
                        ui.radio_value(&mut state.options.face, Face::Times, "Times");
                        ui.add_space(10.0);
                    }
                    ui.label(crate::i18n::tr("Paper"));
                    ui.radio_value(&mut state.options.paper, Paper::A4, "A4");
                    ui.radio_value(&mut state.options.paper, Paper::Letter, "Letter");
                });
                ui.checkbox(&mut state.options.the_end, crate::i18n::tr("End with \"THE END\""));
                ui.add_space(6.0);
                ui.strong(crate::i18n::tr("Save as"));
                ui.horizontal(|ui| {
                    for output in Output::ALL {
                        ui.radio_value(&mut state.options.output, output, output.label());
                    }
                });
            }
            crate::fit::Part::Buttons => {
                if !state.problem.is_empty() {
                    ui.colored_label(theme::change_unsaved(), &state.problem);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    go = ui.add_enabled(words > 0, egui::Button::new(crate::i18n::tr("Compile\u{2026}"))).clicked();
                    close |= ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            }
        });
        if go {
            let options = state.options.clone();
            self.remember_compile_choices(&options);
            match self.compile_manuscript(&options) {
                Ok(Some(path)) => {
                    self.dialog = Dialog::None;
                    self.message("Compile manuscript", crate::i18n::tf!("Saved {}.", path.display()));
                }
                Ok(None) => {}
                Err(problem) => {
                    if let Dialog::CompileManuscript(state) = &mut self.dialog {
                        state.problem = problem;
                    }
                }
            }
        } else if close {
            if let Dialog::CompileManuscript(state) = &self.dialog {
                let options = state.options.clone();
                self.remember_compile_choices(&options);
            }
            self.dialog = Dialog::None;
            self.pending_focus = true;
        }
        true
    }

    /// Keeps the choices in the book's order file.
    pub(super) fn remember_compile_choices(&mut self, options: &Options) {
        if let Some(book) = &mut self.manuscript.book {
            book.ms.set_compile_settings(options.to_json());
            if let Err(problem) = book.ms.save() {
                self.message("Manuscript", problem);
            }
        }
    }

    /// A chapter's lines for compiling: from its tab if it's open (so unsaved words go in), else from its file.
    fn chapter_source(&self, index: usize) -> Result<Source, String> {
        let book = self.manuscript.book.as_ref().ok_or_else(|| crate::i18n::tr("There's no manuscript open.").to_string())?;
        let chapter = &book.chapters[index];
        let lines: Vec<String> = match self.doc_for_path(&chapter.path) {
            Some(doc) if !self.docs[doc].hex_mode && !self.docs[doc].text.is_disk_backed() => self.docs[doc].text.all_lines().iter().map(|l| l.to_string()).collect(),
            _ => match std::fs::read(&chapter.path).map(String::from_utf8) {
                Ok(Ok(text)) => manuscript::split_lines(&text).0,
                Ok(Err(_)) => return Err(crate::i18n::tf!("{} isn't UTF-8 text.", chapter.path.display())),
                Err(e) => return Err(crate::i18n::tf!("Couldn't read {}.\n\n{e}", chapter.path.display())),
            },
        };
        Ok(Source { rel: chapter.rel.clone(), fallback_title: chapter.title(), lines })
    }

    /// Reads the chapters and puts them together as the options say.
    pub(super) fn compiled_manuscript(&self, options: &Options) -> Result<Compiled, String> {
        let book = self.manuscript.book.as_ref().ok_or_else(|| crate::i18n::tr("There's no manuscript open.").to_string())?;
        let mut sources = Vec::new();
        for (index, chapter) in book.chapters.iter().enumerate() {
            if !options.left_out.contains(&chapter.rel) {
                sources.push(self.chapter_source(index)?);
            }
        }
        let mut compiled = Compiled::build(options, &sources);
        if options.output == Output::Epub {
            compiled.cover = compile::find_cover(book.root());
        }
        Ok(compiled)
    }

    /// Asks where to save, then writes the file. Ok(None) if the person chose nothing.
    fn compile_manuscript(&mut self, options: &Options) -> Result<Option<PathBuf>, String> {
        let compiled = self.compiled_manuscript(options)?;
        let bytes = compiled.write()?;
        let root = self.manuscript.book.as_ref().map(|b| b.root().to_path_buf()).unwrap_or_default();
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the compiled manuscript")).set_directory(&root).set_file_name(compile::file_name(&options.title, options.output)).add_filter(options.output.label(), &[options.output.extension()]).save_file() else {
            return Ok(None);
        };
        crate::codec::write_file(&path, &bytes).map_err(|e| crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()))?;
        Ok(Some(path))
    }

    /// For a picture and for tests: compiles straight to a file, with no box.
    #[cfg(test)]
    pub(super) fn compile_manuscript_to(&mut self, options: &Options, path: &Path) -> Result<(), String> {
        let bytes = self.compiled_manuscript(options)?.write()?;
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }

    pub(super) fn compile_screenshot_step(&mut self, value: &str) {
        self.open_compile_box();
        if let Dialog::CompileManuscript(state) = &mut self.dialog {
            state.show_for_screenshot(value);
        }
    }
}

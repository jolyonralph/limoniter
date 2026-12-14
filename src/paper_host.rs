//! The window's side of the Paper tab (Load from paper): opening a PDF in it, giving it the assistant the person has
//! chosen, and what only the window can do for it: opening the program read from paper as a listing in a tab (ready
//! for F9), saving it as a tape, and opening a fetched tape. What the tab looks like is `paper_screen`; its state
//! and work are `paper_tab`.

use super::*;
use crate::paper_ai;
use crate::paper_read::Machine as PaperMachine;
use crate::paper_screen;
use crate::paper_tab::{Act, AiSetup, PaperTab};

impl Limoniter {
    /// Opens a PDF in the Paper tab, at a page (counted from 0). A PDF already open (as hex, say) gets the tab put
    /// back on it. This is the one function other parts of the window call to show a magazine's page: the catalogue
    /// panel's entry pages (`open_issue_pdf`) go through it.
    pub(super) fn open_paper_at(&mut self, path: &Path, page: usize) -> bool {
        self.open_paper(path, page, true)
    }

    /// Opens a PDF in the Paper tab; with `report`, a PDF that can't be read is said so (otherwise it's left to
    /// open as the file it is).
    pub(super) fn open_paper(&mut self, path: &Path, page: usize, report: bool) -> bool {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let existing = self.docs.iter().position(|d| d.path.as_deref().is_some_and(|p| same_path(p, &full)));
        // The tab first, so that nothing opens when the PDF can't be read.
        let made = if existing.is_some_and(|i| self.docs[i].paper.is_some()) {
            None
        } else {
            match PaperTab::open(&full, crate::settings::data_folder().as_deref()) {
                Ok(tab) => Some(tab),
                Err(why) => {
                    if report {
                        self.message("Load from paper", why);
                    }
                    return false;
                }
            }
        };
        let index = match existing {
            Some(i) => i,
            None => match Document::open(&full, self.encoding_prefs.get(&full)) {
                Ok(doc) => {
                    self.add_opened(doc, &full);
                    self.active
                }
                Err(e) => {
                    warn(&crate::i18n::tf!("Couldn't open {}.\n\n{e}", full.display()));
                    return false;
                }
            },
        };
        if let Some(mut tab) = made {
            tab.goto(page);
            self.docs[index].paper = Some(Box::new(tab));
        } else if let Some(tab) = &mut self.docs[index].paper {
            tab.goto(page);
        }
        self.active = index;
        self.pending_focus = true;
        true
    }

    /// Retro, Load from paper: asks for a magazine's PDF, or pictures of its pages (chosen together, in the order
    /// their names sort).
    pub(super) fn load_from_paper(&mut self) {
        let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("A magazine's PDF, or pictures of its pages")).add_filter(crate::i18n::tr("PDF and pictures"), &["pdf", "png", "jpg", "jpeg", "webp", "gif", "bmp"]);
        if let Some(folder) = self.docs.get(self.active).and_then(|d| d.path.as_deref()).and_then(Path::parent) {
            picker = picker.set_directory(folder);
        }
        if let Some(files) = picker.pick_files() {
            self.load_paper_files(files);
        }
    }

    /// Opens what was chosen: one PDF as it is, pictures made into a PDF of pages first.
    pub(super) fn load_paper_files(&mut self, mut files: Vec<PathBuf>) {
        if let [only] = files.as_slice()
            && !crate::paper_pictures::is_picture_name(&only.to_string_lossy())
        {
            self.open_paper_at(only, 0);
            return;
        }
        files.retain(|f| crate::paper_pictures::is_picture_name(&f.to_string_lossy()));
        files.sort();
        let Some(data) = crate::settings::data_folder() else {
            return self.message("Load from paper", crate::i18n::tr("There's nowhere to keep the pages.").to_string());
        };
        match crate::paper_pictures::make_set(&files, &data) {
            Ok(pdf) => {
                self.open_paper_at(&pdf, 0);
            }
            Err(why) => self.message("Load from paper", why),
        }
    }

    /// The Paper tab in front: drawn, with the assistant the person chose, and what it asks for done.
    pub(super) fn paper_view(&mut self, ui: &mut Ui, input_on: bool) {
        let index = self.active;
        let Some(mut tab) = self.docs[index].paper.take() else {
            return;
        };
        let doc_id = self.docs[index].id;
        let line = self.assistant.command().trim().to_string();
        let program = line.split_whitespace().next().unwrap_or("").to_string();
        tab.ai = AiSetup {
            tool: Some(match self.assistant.tool {
                assistant::Tool::Claude => paper_ai::Tool::Claude,
                assistant::Tool::Codex => paper_ai::Tool::Codex,
            }),
            installed: !program.is_empty() && assistant::installed(&program),
            line,
        };
        if tab.machine() == PaperMachine::C64 && tab.chargen.is_none() {
            tab.chargen = c64_converter_host::find_chargen().map(|(_, rom)| Arc::new(rom));
        }
        let acts = paper_screen::show(ui, &mut tab, input_on);
        let text = (!acts.is_empty()).then(|| (tab.program_text(), tab.machine(), tab.name.clone(), tab.doubts().len()));
        if let Some(doc) = self.docs.iter_mut().find(|d| d.id == doc_id) {
            doc.paper = Some(tab);
        }
        for act in acts {
            match act {
                Act::MakeProgram => {
                    if let Some((text, machine, name, doubts)) = text.clone() {
                        self.paper_make_program(&text, machine, &name, doubts);
                    }
                }
                Act::SaveTape => {
                    if let Some((text, machine, name, _)) = text.clone() {
                        self.paper_save_tape(&text, machine, &name);
                    }
                }
                Act::Open(path) => {
                    // The tape opens in front, with the page it's printed on beside it.
                    if self.open_path(&path) {
                        self.show_beside(doc_id, true);
                    }
                }
            }
        }
    }

    /// Opens the program as a listing in a tab of its own: what File, Open as a BASIC listing would show, so F9 runs
    /// it in the built-in Spectrum and Save sends it back as a tape.
    pub(super) fn paper_make_program(&mut self, text: &str, machine: PaperMachine, pdf_name: &str, doubts: usize) {
        if text.trim().is_empty() {
            return self.message("Make the program", crate::i18n::tr("There's nothing to make a program of yet: read some boxes first.").to_string());
        }
        let stem = Path::new(pdf_name).file_stem().map_or_else(|| "paper".to_string(), |s| s.to_string_lossy().into_owned());
        highlight::load_now();
        let (basic_machine, grammar) = match machine {
            PaperMachine::Spectrum => (basic::Machine::Spectrum, highlight::BASIC_SINCLAIR),
            PaperMachine::C64 => (basic::Machine::Commodore(basic::CbmMachine::C64), highlight::BASIC_COMMODORE),
        };
        let mut listed = Document::untitled(crate::i18n::tf!("{stem} from paper"), &PRESETS[0]);
        listed.text.set_content(text.lines().map(str::to_string).collect());
        listed.listing_of = Some((basic_machine, stem));
        if let Some((_, syntax)) = highlight::engine().and_then(|engine| engine.names().iter().find(|(name, _)| name == grammar)) {
            listed.set_language(Language::Named(*syntax));
        }
        listed.update_syntax();
        if self.no_file() {
            self.docs.clear();
        }
        self.docs.push(listed);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
        self.print_status = if doubts == 0 { crate::i18n::tr("The program is ready: F9 runs it.").to_string() } else { crate::i18n::tf!("The program is open, with {doubts} doubt(s) still unchecked in the review.") };
    }

    /// Saves the program as a tape (a program file for the C64).
    pub(super) fn paper_save_tape(&mut self, text: &str, machine: PaperMachine, pdf_name: &str) {
        let lines: Vec<&str> = text.lines().collect();
        let stem = Path::new(pdf_name).file_stem().map_or_else(|| "paper".to_string(), |s| s.to_string_lossy().into_owned());
        let made = match machine {
            PaperMachine::Spectrum => basic::tokenise_spectrum(&lines, basic::ZxDialect::Spectrum).map(|program| (basic::spectrum_tape(&program, &stem, None), "tap")),
            PaperMachine::C64 => basic::tokenise_commodore(&lines, basic::CbmMachine::C64).map(|program| (program, "prg")),
        };
        match made {
            Ok((bytes, ending)) => {
                let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the program")).set_file_name(format!("{stem}.{ending}")).add_filter(ending, &[ending]);
                if let Some(folder) = self.docs.get(self.active).and_then(|d| d.path.as_deref()).and_then(Path::parent) {
                    picker = picker.set_directory(folder);
                }
                if let Some(target) = picker.save_file()
                    && let Err(e) = codec::write_file(&target, &bytes)
                {
                    self.message("Save the program", crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display()));
                }
            }
            Err(why) => self.message("Save the program", crate::i18n::tf!("The program can't be made into a tape yet: {why}")),
        }
    }

    /// The window's own screenshot steps for the Paper tab.
    pub(super) fn paper_screenshot_step(&mut self, step: &str, value: &str) {
        let (name, rest) = value.split_once('@').map_or((value, ""), |(a, b)| (a, b));
        match step {
            "paper-open" => {
                let page = rest.parse::<usize>().unwrap_or(1).saturating_sub(1);
                self.open_paper_at(Path::new(name), page);
            }
            "paper-view" => {
                if let Some(tab) = self.docs[self.active].paper.as_mut() {
                    tab.view = match name {
                        "review" => crate::paper_tab::View::Review,
                        "contents" => crate::paper_tab::View::Contents,
                        _ => crate::paper_tab::View::Page,
                    };
                }
            }
            "paper-page" => {
                if let Some(tab) = self.docs[self.active].paper.as_mut() {
                    tab.goto(name.parse::<usize>().unwrap_or(1).saturating_sub(1));
                }
            }
            "paper-box" => {
                // "x0/y0/x1/y1" as fractions of the page, on the page in front.
                if let Some(tab) = self.docs[self.active].paper.as_mut() {
                    let numbers: Vec<f32> = name.split('/').filter_map(|n| n.parse().ok()).collect();
                    if numbers.len() == 4 {
                        let page = tab.page;
                        let at = tab.add_box(page, [numbers[0], numbers[1], numbers[2], numbers[3]]);
                        tab.selected = Some(at);
                    }
                }
            }
            "paper-read" => {
                if let Some(tab) = self.docs[self.active].paper.as_mut() {
                    tab.read_all_requested = true;
                }
            }
            "paper-accept" => {
                if let Some(tab) = self.docs[self.active].paper.as_mut() {
                    for b in &mut tab.saved.boxes {
                        for row in &mut b.rows {
                            row.accept();
                        }
                    }
                    tab.changed();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "paper_host_tests.rs"]
mod tests;

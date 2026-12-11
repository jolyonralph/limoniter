//! The window's side of a manuscript: noticing that the project is one, keeping its words counted from the tabs and
//! files, the Manuscript panel's and the corkboard's requests carried out (changing a chapter through its tab where
//! it's open, else in its file), the New manuscript box, and the goals in the status bar.

use super::*;
use crate::manuscript::{self, Goals, Manuscript, Status};
use crate::manuscript_board::{BoardAct, BoardState, Mode};
use crate::manuscript_book::{Book, OpenTabs};
use crate::manuscript_panel::{Act, PanelState};

/// How often the words are counted again, in seconds, while something's being typed.
const COUNT_EVERY: f64 = 0.25;
/// How often the folders are looked at again for notes and chapters the order doesn't have, and the days saved.
const SCAN_EVERY: f64 = 3.0;
const SAVE_EVERY: f64 = 10.0;

#[derive(Default)]
pub(super) struct Host {
    pub book: Option<Book>,
    pub panel: PanelState,
    pub board: BoardState,
    /// The folder the book was read from, or None if the project isn't a manuscript.
    root: Option<PathBuf>,
    counted_at: f64,
    scanned_at: f64,
    saved_at: f64,
}

/// The New manuscript box.
pub(super) struct NewBox {
    title: String,
    folder: Option<PathBuf>,
    problem: String,
}

impl NewBox {
    /// For a screenshot: "title;folder".
    pub(super) fn show_for_screenshot(&mut self, value: &str) {
        let (title, folder) = value.split_once(';').unwrap_or((value, ""));
        self.title = title.to_string();
        if !folder.is_empty() {
            self.folder = Some(PathBuf::from(folder));
        }
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

impl Limoniter {
    pub(super) fn open_new_manuscript_box(&mut self) {
        let folder = self.project.as_ref().map(|p| p.folder()).and_then(|f| f.parent().map(Path::to_path_buf)).or_else(|| self.docs.get(self.active).and_then(|d| d.path.as_ref()).and_then(|p| p.parent().map(Path::to_path_buf)));
        self.dialog = Dialog::NewManuscript(Box::new(NewBox { title: crate::i18n::tr("My novel").to_string(), folder, problem: String::new() }));
    }

    pub(super) fn new_manuscript_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::NewManuscript(state) = &mut self.dialog else {
            return false;
        };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut make = false;
        crate::fit::Dialog::new(crate::i18n::tr("New manuscript")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(520.0);
                ui.label(crate::i18n::tr("A folder for a novel: its chapters are Markdown files, listed in order in manuscript.json, with a note for each character in Characters and each place in Places. Any other editor can open them. Limoniter's Manuscript panel shows the chapters and scenes, the corkboard and outline, and your word-count goals."));
                ui.add_space(6.0);
                egui::Grid::new("new-manuscript").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Title"));
                    ui.text_edit_singleline(&mut state.title);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Make it in"));
                    ui.horizontal(|ui| {
                        let shown = state.folder.as_ref().map_or_else(|| crate::i18n::tr("(choose a folder)").to_string(), |f| f.join(manuscript::file_stem(&state.title)).display().to_string());
                        ui.label(shown);
                        if ui.button(crate::i18n::tr("Choose\u{2026}")).clicked()
                            && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("The folder to make the manuscript in")).pick_folder()
                        {
                            state.folder = Some(folder);
                        }
                    });
                    ui.end_row();
                });
            }
            crate::fit::Part::Buttons => {
                if !state.problem.is_empty() {
                    ui.colored_label(theme::change_unsaved(), &state.problem);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    make = ui.add_enabled(state.folder.is_some() && !manuscript::file_stem(&state.title).is_empty(), egui::Button::new(crate::i18n::tr("Make the manuscript"))).clicked();
                    close |= ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            }
        });
        if make {
            let root = state.folder.clone().unwrap_or_default().join(manuscript::file_stem(&state.title));
            let title = state.title.trim().to_string();
            match Manuscript::create(&root, &title) {
                Ok(made) => {
                    self.dialog = Dialog::None;
                    let first = made.chapter_path(&made.chapters[0]);
                    self.open_folder(&root);
                    self.panels.manuscript = true;
                    self.open_path(&first);
                    self.script_print(crate::i18n::tf!("Made the manuscript {} in {}.", title, root.display()), true);
                }
                Err(problem) => {
                    if let Dialog::NewManuscript(state) = &mut self.dialog {
                        state.problem = problem;
                    }
                }
            }
        } else if close {
            self.dialog = Dialog::None;
            self.pending_focus = true;
        }
        true
    }

    /// Where the project's manuscript is, if it is one.
    fn manuscript_root(&self) -> Option<PathBuf> {
        let project = self.project.as_ref()?;
        project.root.clone().or_else(|| project.path.parent().map(Path::to_path_buf)).filter(|root| Manuscript::is_manuscript(root))
    }

    /// Each frame: reads the manuscript when the project becomes one, counts the words again as they change, saves
    /// the days now and then, and shows the corkboard if it's open.
    pub(super) fn manuscript_frame(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let root = self.manuscript_root();
        if root != self.manuscript.root {
            self.manuscript = Host { root: root.clone(), ..Host::default() };
            if let Some(root) = root {
                match Book::open(&root) {
                    Ok(book) => {
                        self.manuscript.book = Some(book);
                        self.panels.manuscript = true;
                        self.manuscript_count(now, true);
                    }
                    Err(problem) => self.message("Manuscript", problem),
                }
            }
        }
        if self.manuscript.book.is_some() {
            if now - self.manuscript.counted_at >= COUNT_EVERY {
                self.manuscript_count(now, false);
            }
            if now - self.manuscript.scanned_at >= SCAN_EVERY {
                self.manuscript.scanned_at = now;
                if let Some(book) = &mut self.manuscript.book {
                    book.rescan();
                }
            }
            if let Some(book) = &mut self.manuscript.book
                && book.dirty
                && now - self.manuscript.saved_at >= SAVE_EVERY
            {
                self.manuscript.saved_at = now;
                book.dirty = false;
                if let Err(problem) = book.ms.save() {
                    self.message("Manuscript", problem);
                }
            }
            // A chapter being typed in counts as it goes.
            if self.docs.iter().any(|d| d.is_modified()) {
                ctx.request_repaint_after(Duration::from_millis(300));
            }
        }
        let acts = crate::manuscript_board::show(ctx, &mut self.manuscript.board, self.manuscript.book.as_ref());
        for act in acts {
            self.manuscript_board_act(act);
        }
    }

    /// Counts the words again from the tabs and the files.
    fn manuscript_count(&mut self, now: f64, first: bool) {
        self.manuscript.counted_at = now;
        let docs = &self.docs;
        let find = |path: &Path| docs.iter().find(|d| d.path.as_deref().is_some_and(|p| same_path(p, path)) && !d.hex_mode && !d.text.is_disk_backed());
        let stamp = |path: &Path| find(path).map(|d| (d.id, d.text.version()));
        let lines = |path: &Path| find(path).map(|d| d.text.all_lines().iter().map(|l| l.to_string()).collect()).unwrap_or_default();
        if let Some(book) = &mut self.manuscript.book {
            let changed = book.refresh(&OpenTabs { stamp: &stamp, lines: &lines }, &today());
            if first && book.dirty {
                self.manuscript.saved_at = f64::NEG_INFINITY;
            }
            let _ = changed;
        }
    }

    /// The goals for the status bar, when the file in front belongs to the manuscript.
    pub(super) fn manuscript_status(&self, path: Option<&Path>) -> Option<String> {
        let book = self.manuscript.book.as_ref()?;
        let path = path?;
        path.starts_with(book.root()).then(|| book.status_text())
    }

    fn save_manuscript(&mut self) {
        if let Some(book) = &mut self.manuscript.book {
            book.dirty = false;
            if let Err(problem) = book.ms.save() {
                self.message("Manuscript", problem);
            }
        }
        self.manuscript_count(0.0, false);
        if let Some(book) = &mut self.manuscript.book {
            book.rescan();
        }
    }

    // ----- A chapter's lines, from its tab or its file -----

    fn chapter_path(&self, chapter: usize) -> Option<PathBuf> {
        self.manuscript.book.as_ref()?.chapters.get(chapter).map(|c| c.path.clone())
    }

    /// A chapter's lines, and its line ending, as they are in its tab or else its file. None, with a word said, if
    /// it can't be changed.
    fn chapter_lines(&mut self, chapter: usize) -> Option<(Vec<String>, &'static str)> {
        let path = self.chapter_path(chapter)?;
        if let Some(index) = self.doc_for_path(&path) {
            let doc = &self.docs[index];
            if doc.hex_mode || doc.text.is_disk_backed() || doc.text.read_only || doc.is_busy() {
                self.message("Manuscript", crate::i18n::tf!("{} is open in a way that can't be changed from here: hex, read-only, busy or too large.", path.display()));
                return None;
            }
            let lines: Vec<String> = doc.text.all_lines().iter().map(|l| l.to_string()).collect();
            return Some((lines, "\n"));
        }
        match std::fs::read(&path).map(String::from_utf8) {
            Ok(Ok(text)) => Some(manuscript::split_lines(&text)),
            Ok(Err(_)) => {
                self.message("Manuscript", crate::i18n::tf!("{} isn't UTF-8 text, so Limoniter leaves it as it is.", path.display()));
                None
            }
            Err(e) => {
                self.message("Manuscript", crate::i18n::tf!("Couldn't read {}.\n\n{e}", path.display()));
                None
            }
        }
    }

    /// Puts a chapter's lines in its tab, as one change that Undo takes back, or in its file.
    fn set_chapter_lines(&mut self, chapter: usize, lines: Vec<String>, eol: &str) -> bool {
        let Some(path) = self.chapter_path(chapter) else {
            return false;
        };
        let mut lines = lines;
        if lines.is_empty() {
            lines.push(String::new());
        }
        if let Some(index) = self.doc_for_path(&path) {
            let text = &mut self.docs[index].text;
            let (line, col) = (text.caret_line, text.caret_col);
            let last = text.line_count().saturating_sub(1);
            let count = lines.len();
            text.replace_lines(0, last, lines);
            text.move_caret(line.min(count - 1), col, false);
            return true;
        }
        match crate::codec::write_file(&path, manuscript::join_lines(&lines, eol).as_bytes()) {
            Ok(()) => true,
            Err(e) => {
                self.message("Manuscript", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        }
    }

    fn edit_chapter(&mut self, chapter: usize, change: impl FnOnce(&mut Vec<String>) -> bool) -> bool {
        let Some((mut lines, eol)) = self.chapter_lines(chapter) else {
            return false;
        };
        if !change(&mut lines) {
            return false;
        }
        let done = self.set_chapter_lines(chapter, lines, eol);
        self.manuscript_count(0.0, false);
        done
    }

    // ----- The panel's requests -----

    pub(super) fn manuscript_panel_act(&mut self, act: Act) {
        match act {
            Act::OpenChapter(index) => {
                if let Some(path) = self.chapter_path(index) {
                    self.open_path(&path);
                }
            }
            Act::GoToScene(chapter, scene) => self.manuscript_go_to(chapter, scene),
            Act::AddChapter(title) => {
                let title = if title.trim().is_empty() { crate::i18n::tf!("Chapter {}", self.manuscript.book.as_ref().map_or(1, |b| b.ms.chapters.len() + 1)) } else { title };
                let made = self.manuscript.book.as_mut().map(|b| b.ms.add_chapter(&title));
                match made {
                    Some(Ok(rel)) => {
                        self.save_manuscript();
                        if let Some(path) = self.manuscript.book.as_ref().map(|b| b.ms.chapter_path(&rel)) {
                            self.open_path(&path);
                        }
                    }
                    Some(Err(problem)) => self.message("Manuscript", problem),
                    None => {}
                }
            }
            Act::RenameChapter(index, title) => self.rename_chapter(index, title.trim()),
            Act::RemoveChapter(index) => self.remove_chapter(index),
            Act::MoveChapter(from, slot) => {
                if self.manuscript.book.as_mut().is_some_and(|b| b.ms.move_chapter(from, slot)) {
                    self.save_manuscript();
                }
            }
            Act::Adopt(rel) => {
                if let Some(book) = &mut self.manuscript.book {
                    book.ms.adopt(&rel);
                }
                self.save_manuscript();
            }
            Act::AdoptAll => {
                if let Some(book) = &mut self.manuscript.book {
                    for rel in book.unlisted.clone() {
                        book.ms.adopt(&rel);
                    }
                }
                self.save_manuscript();
            }
            Act::OpenNote(path) => {
                self.open_path(&path);
            }
            Act::NewNote(kind, name) => {
                let made = self.manuscript.book.as_ref().map(|b| b.ms.new_note(kind, &name));
                match made {
                    Some(Ok(path)) => {
                        if let Some(book) = &mut self.manuscript.book {
                            book.rescan();
                        }
                        self.open_path(&path);
                    }
                    Some(Err(problem)) => self.message("Manuscript", problem),
                    None => {}
                }
            }
            Act::SetGoals(goals) => {
                if let Some(book) = &mut self.manuscript.book {
                    book.ms.goals = goals;
                }
                self.save_manuscript();
            }
            Act::Board(mode) => {
                let active = self.docs.get(self.active).and_then(|d| d.path.as_deref()).and_then(|p| self.manuscript.book.as_ref()?.ms.chapter_index(p));
                self.manuscript.board.show_mode(mode, active);
            }
            Act::NewManuscript => self.open_new_manuscript_box(),
            Act::Compile => self.open_compile_box(),
        }
    }

    fn manuscript_go_to(&mut self, chapter: usize, scene: usize) {
        let Some(book) = &self.manuscript.book else {
            return;
        };
        let Some(info) = book.chapters.get(chapter) else {
            return;
        };
        let line = info.parsed.scenes.get(scene).map_or(0, |s| s.start);
        let path = info.path.to_string_lossy().into_owned();
        self.go_to_place(&path, line + 1);
    }

    /// A chapter's new title: in its heading, and in its file's name, which keeps any number at its front.
    fn rename_chapter(&mut self, index: usize, title: &str) {
        if title.is_empty() {
            return;
        }
        let title = title.to_string();
        if !self.edit_chapter(index, |lines| {
            manuscript::set_title(lines, &title);
            true
        }) {
            return;
        }
        let Some(book) = &self.manuscript.book else {
            return;
        };
        let Some(old) = book.ms.chapters.get(index).cloned() else {
            return;
        };
        let new = manuscript::renamed_rel(&old, &title);
        if new == old || book.ms.chapters.contains(&new) || book.ms.chapter_path(&new).exists() {
            return;
        }
        let (from, to) = (book.ms.chapter_path(&old), book.ms.chapter_path(&new));
        match std::fs::rename(&from, &to) {
            Ok(()) => {
                for doc in &mut self.docs {
                    if doc.path.as_deref().is_some_and(|p| same_path(p, &from)) {
                        doc.path = Some(to.clone());
                    }
                }
                if let Some(book) = &mut self.manuscript.book {
                    book.ms.chapters[index] = new;
                }
                self.save_manuscript();
            }
            Err(e) => self.message("Rename", crate::i18n::tf!("Couldn't rename {}.\n\n{e}", from.display())),
        }
    }

    /// A chapter taken out: its file goes to the bin, as Limoniter takes away files elsewhere, and its tab closes.
    fn remove_chapter(&mut self, index: usize) {
        let Some(book) = &self.manuscript.book else {
            return;
        };
        let Some(info) = book.chapters.get(index) else {
            return;
        };
        let (path, name, missing) = (info.path.clone(), info.title(), info.missing);
        let title = crate::i18n::tf!("Move to {}", crate::trash::BIN);
        let open = self.doc_for_path(&path);
        let unsaved = if open.is_some_and(|i| self.docs[i].is_modified()) { "\n\nIts changes that haven't been saved will be lost." } else { "" };
        if !ask_yes_no(&title, &crate::i18n::tf!("Move the chapter {name} to {}, and take it out of the manuscript?{unsaved}", crate::trash::BIN)) {
            return;
        }
        if !missing && let Err(problem) = crate::trash::move_to_bin(&path) {
            return self.message(&title, problem);
        }
        if let Some(i) = self.doc_for_path(&path) {
            self.remove_tab(i);
        }
        if let Some(book) = &mut self.manuscript.book {
            book.ms.chapters.remove(index);
        }
        self.save_manuscript();
    }

    // ----- The corkboard's and the outline's -----

    fn manuscript_board_act(&mut self, act: BoardAct) {
        match act {
            BoardAct::GoTo(chapter, scene) => self.manuscript_go_to(chapter, scene),
            BoardAct::SetSynopsis(chapter, scene, text) => {
                self.edit_chapter(chapter, |lines| manuscript::set_field(lines, scene, "synopsis", &text));
            }
            BoardAct::SetStatus(chapter, scene, status) => {
                let value = if status == Status::ToDo { "" } else { status.name() };
                self.edit_chapter(chapter, |lines| manuscript::set_field(lines, scene, "status", value));
            }
            BoardAct::SetLabel(chapter, scene, label) => {
                self.edit_chapter(chapter, |lines| manuscript::set_field(lines, scene, "label", &label));
            }
            BoardAct::MoveScene { from, to } => self.move_scene(from, to),
        }
    }

    /// A scene's text moved to another place, in its chapter or another: each chapter that changes changes through
    /// its tab, as one change, if it's open.
    fn move_scene(&mut self, from: (usize, usize), to: (usize, usize)) {
        let Some((source, source_eol)) = self.chapter_lines(from.0) else {
            return;
        };
        let (chapters, eols, target) = if to.0 == from.0 {
            (vec![source], vec![source_eol], (0, to.1))
        } else {
            let Some((dest, dest_eol)) = self.chapter_lines(to.0) else {
                return;
            };
            (vec![source, dest], vec![source_eol, dest_eol], (1, to.1))
        };
        let Some(changed) = manuscript::move_scene(&chapters, (0, from.1), target) else {
            return;
        };
        for (which, lines) in changed {
            let chapter = if which == 0 { from.0 } else { to.0 };
            if !self.set_chapter_lines(chapter, lines, eols[which]) {
                break;
            }
        }
        self.manuscript_count(0.0, false);
    }

    /// For a picture: the first chapter's scenes open in the panel, and today's goals set.
    pub(super) fn manuscript_screenshot_step(&mut self, name: &str, value: &str) {
        match name {
            "manuscript" => {
                self.open_folder(Path::new(value));
                self.manuscript_frame_now();
                self.panels.manuscript = true;
                if let Some(rel) = self.manuscript.book.as_ref().and_then(|b| b.ms.chapters.first().cloned()) {
                    self.manuscript.panel.expand(&rel);
                }
                if let Some(path) = self.manuscript.book.as_ref().and_then(|b| b.chapters.first().map(|c| c.path.clone())) {
                    self.open_path(&path);
                }
            }
            "manuscript-goals" => {
                if let Some(book) = &mut self.manuscript.book {
                    book.ms.goals = Goals { draft: Some(90_000), deadline: Some("2027-03-01".into()), daily: Some(2000) };
                }
                self.manuscript.panel.show_goals();
            }
            // A scene dragged on the corkboard ("0.2>1.0": chapter 0's scene 2 before chapter 1's scene 0), or a synopsis
            // edited in the outline ("0.1=Words"), as the box would ask for them.
            "manuscript-move" => {
                let parse = |text: &str| text.split_once('.').and_then(|(c, s)| Some((c.parse::<usize>().ok()?, s.parse::<usize>().ok()?)));
                if let Some((from, to)) = value.split_once('>').and_then(|(a, b)| Some((parse(a)?, parse(b)?))) {
                    self.manuscript_board_act(BoardAct::MoveScene { from, to });
                }
            }
            "manuscript-synopsis" => {
                if let Some((place, text)) = value.split_once('=')
                    && let Some((c, s)) = place.split_once('.')
                    && let (Ok(c), Ok(s)) = (c.parse::<usize>(), s.parse::<usize>())
                {
                    self.manuscript_board_act(BoardAct::SetSynopsis(c, s, text.to_string()));
                }
            }
            "corkboard" => self.manuscript.board.show_mode(Mode::Corkboard, None),
            "outline" => self.manuscript.board.show_mode(Mode::Outline, None),
            "new-manuscript" => {
                self.open_new_manuscript_box();
                if let Dialog::NewManuscript(state) = &mut self.dialog {
                    state.show_for_screenshot(value);
                }
            }
            _ => {}
        }
    }

    fn manuscript_frame_now(&mut self) {
        let root = self.manuscript_root();
        if root != self.manuscript.root {
            self.manuscript = Host { root: root.clone(), ..Host::default() };
            if let Some(root) = root {
                self.manuscript.book = Book::open(&root).ok();
                self.manuscript_count(0.0, true);
            }
        }
    }
}

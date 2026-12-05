//! Changelists in the window: the lists in the Source control panel, moving a file or a change between them, and
//! committing, putting aside and bringing back a list. The lists and what's done with them are in `changelists.rs`.

use super::*;
use crate::changelists::{self, ChangeLists, FileState};
use crate::git::{self, Change, Hunk};
use super::git_host::{PanelAct, explain, selected_lines};
use crate::app::compare_host::git_diff_host::GitDiffKind;
use std::time::Instant;

/// A stretch of a file as the panel shows it.
pub(super) struct StretchView {
    pub hunk: Hunk,
}

/// A file as one list holds it: the whole of it (its changes outside the stretches kept in other lists), and the
/// stretches the list has.
pub(super) struct FileView {
    pub path: String,
    pub letter: &'static str,
    pub whole: bool,
    /// Other lists hold some of the file's stretches: this is the rest.
    pub partial: bool,
    pub stretches: Vec<StretchView>,
}

/// The lists kept for the repository in front, what's in each as last read, and what's being typed.
#[derive(Default)]
pub(super) struct ListsState {
    pub root: Option<PathBuf>,
    pub lists: ChangeLists,
    /// For each list, its files.
    pub view: Vec<Vec<FileView>>,
    pub new_name: String,
    pub rename: Option<(usize, String)>,
    /// A list's commit under way: its place and the message it had, put back if the commit fails.
    committing: Option<(String, String)>,
}

/// What the panel asks for.
pub(super) enum ListAct {
    New,
    Rename(usize, String),
    Delete(usize),
    Activate(usize),
    MoveFile(String, usize),
    MoveStretch(String, Hunk, usize),
    Commit(usize),
    Aside(usize),
    BringBack(usize),
    ThrowAway(usize),
    OpenAt(String, usize),
    /// A message was typed: keep it.
    Save,
}

/// The changes the editor's "move to another list" box is moving.
pub(super) struct MoveBox {
    pub relative: String,
    pub hunks: Vec<Hunk>,
}

impl ListsState {
    /// Lists made some other way than reading them (the screenshot's).
    pub(super) fn new(root: PathBuf, lists: ChangeLists) -> ListsState {
        ListsState { root: Some(root), lists, ..ListsState::default() }
    }
}

fn letter(entry: &git::Entry) -> &'static str {
    match entry.unstaged.or(entry.staged) {
        Some(Change::Added) => "A",
        Some(Change::Deleted) => "D",
        Some(Change::Renamed) => "R",
        Some(Change::Untracked) => "U",
        _ => "M",
    }
}

impl Limoniter {
    /// Keeps the lists in step with the status just read: the repository's lists are read in when it changes,
    /// new changed files are put in a list, committed ones let go, and each list's files and stretches are worked out
    /// for the panel.
    pub(super) fn lists_after_status(&mut self) {
        let (Some(root), Some(status)) = (self.git.repo.clone(), self.git.status.clone()) else { return };
        if self.git.lists.root.as_ref() != Some(&root) {
            self.git.lists = ListsState { root: Some(root.clone()), lists: ChangeLists::load(&root), ..ListsState::default() };
        }
        let state = &mut self.git.lists;
        let before = state.lists.clone();
        let entries: Vec<&git::Entry> = status.entries.iter().filter(|e| (e.staged.is_some() || e.unstaged.is_some()) && e.unstaged != Some(Change::Conflicted)).collect();
        let changed: Vec<String> = entries.iter().map(|e| e.path.clone()).collect();
        state.lists.settle(&changed, &|path| changelists::claimed_list(&root, path));
        let mut view: Vec<Vec<FileView>> = state.lists.lists.iter().map(|_| Vec::new()).collect();
        for entry in &entries {
            let path = &entry.path;
            let parts = if state.lists.has_stretches(path) { FileState::read(&root, path).parts() } else { None };
            if let Some((_, _, hunks)) = parts {
                let owners = state.lists.owners(path, &hunks);
                let whole_in = state.lists.file_owner(path);
                for (index, files) in view.iter_mut().enumerate() {
                    let mine: Vec<StretchView> = hunks.iter().zip(&owners).filter(|(_, o)| **o == index).map(|(h, _)| StretchView { hunk: h.clone() }).collect();
                    let partial = owners.iter().any(|o| *o != index);
                    // The list that holds the file shows it, unless every stretch of it is in other lists.
                    let holds = whole_in == Some(index) && (hunks.is_empty() || !mine.is_empty());
                    if holds {
                        files.push(FileView { path: path.clone(), letter: letter(entry), whole: true, partial, stretches: if partial { mine } else { Vec::new() } });
                    } else if !mine.is_empty() {
                        files.push(FileView { path: path.clone(), letter: letter(entry), whole: false, partial: true, stretches: mine });
                    }
                }
            } else if let Some(index) = state.lists.file_owner(path) {
                view[index].push(FileView { path: path.clone(), letter: letter(entry), whole: true, partial: false, stretches: Vec::new() });
            }
        }
        state.view = view;
        if state.lists != before {
            let _ = state.lists.save(&root);
        }
    }

    /// Called when a Git job ends: a list's commit that failed has its message back.
    pub(super) fn lists_job_done(&mut self, failed: bool) {
        if let Some((name, message)) = self.git.lists.committing.take()
            && failed
            && let Some(index) = self.git.lists.lists.position(&name)
        {
            self.git.lists.lists.lists[index].message = message;
        }
    }

    fn save_lists(&mut self) {
        if let Some(root) = self.git.lists.root.clone() {
            let _ = self.git.lists.lists.save(&root);
        }
    }

    fn lists_said(&mut self, text: String, problem: bool) {
        self.git.said = Some((text, problem, Instant::now()));
    }

    fn unsaved_in(&self, root: &Path) -> bool {
        self.docs.iter().any(|doc| doc.is_modified() && doc.path.as_deref().is_some_and(|p| p.starts_with(root)))
    }

    /// The changed files a list's work needs read: the ones it holds, and the ones with stretches in any list.
    fn files_for(&self, root: &Path, list: usize) -> Vec<FileState> {
        let Some(status) = &self.git.status else { return Vec::new() };
        let lists = &self.git.lists.lists;
        status.entries.iter().filter(|e| (e.staged.is_some() || e.unstaged.is_some()) && e.unstaged != Some(Change::Conflicted)).filter(|e| lists.file_owner(&e.path) == Some(list) || lists.has_stretches(&e.path)).map(|e| FileState::read(root, &e.path)).collect()
    }

    pub(super) fn list_act(&mut self, action: ListAct) {
        let Some(root) = self.git.repo.clone() else { return };
        let born = self.git.status.as_ref().is_none_or(|s| s.born);
        match action {
            ListAct::New => {
                let name = std::mem::take(&mut self.git.lists.new_name);
                match self.git.lists.lists.add(&name) {
                    Ok(_) => self.save_lists(),
                    Err(problem) => {
                        self.git.lists.new_name = name;
                        self.lists_said(problem, true);
                    }
                }
            }
            ListAct::Rename(index, name) => match self.git.lists.lists.rename(index, &name) {
                Ok(()) => self.save_lists(),
                Err(problem) => self.lists_said(problem, true),
            },
            ListAct::Delete(index) => match self.git.lists.lists.delete(index) {
                Ok(()) => {
                    self.save_lists();
                    self.lists_after_status();
                }
                Err(problem) => self.lists_said(problem, true),
            },
            ListAct::Activate(index) => {
                if self.git.lists.lists.lists.get(index).is_some_and(|l| l.aside.is_none()) {
                    self.git.lists.lists.active = index;
                    self.save_lists();
                }
            }
            ListAct::MoveFile(path, to) => {
                self.git.lists.lists.move_file(&path, to);
                self.save_lists();
                self.lists_after_status();
            }
            ListAct::MoveStretch(path, hunk, to) => {
                self.git.lists.lists.move_stretch(&path, &hunk, to);
                self.save_lists();
                self.lists_after_status();
            }
            ListAct::Save => self.save_lists(),
            ListAct::OpenAt(path, line) => {
                if self.open_path(&root.join(&path)) {
                    let text = &mut self.doc().text;
                    text.move_caret(line.min(text.line_count().saturating_sub(1)), 0, false);
                    text.reveal = true;
                    self.pending_focus = true;
                }
            }
            ListAct::Commit(index) => self.commit_list(&root, index, born),
            ListAct::Aside(index) => self.put_list_aside(&root, index, born),
            ListAct::BringBack(index) => self.bring_list_back(&root, index),
            ListAct::ThrowAway(index) => {
                let Some(id) = self.git.lists.lists.lists.get(index).and_then(|l| l.aside.clone()) else { return };
                if ask_yes_no("Throw away", crate::i18n::tr("Throw away the changes in this list that were put aside?\n\nThis can't be undone.")) {
                    if let Some(folder) = changelists::aside_folder(&root, &id) {
                        let _ = std::fs::remove_dir_all(folder);
                    }
                    let list = &mut self.git.lists.lists.lists[index];
                    list.aside = None;
                    list.changes.clear();
                    self.save_lists();
                }
            }
        }
    }

    /// Commits one list's changes and nothing else, with its own message.
    fn commit_list(&mut self, root: &Path, index: usize, born: bool) {
        if self.git.job.is_some() || self.git.status.as_ref().is_some_and(|s| s.underway.is_some() || s.conflicted().next().is_some()) {
            return self.lists_said(crate::i18n::tr("Settle what's partway through first, or wait for the last job to end.").into(), true);
        }
        if self.unsaved_in(root) {
            return self.lists_said(crate::i18n::tr("Save your open files first: unsaved edits aren't in a commit.").into(), true);
        }
        let Some(list) = self.git.lists.lists.lists.get(index) else { return };
        let message = list.message.trim().to_string();
        if message.is_empty() {
            return self.lists_said(crate::i18n::tr("Write what this list's changes do first.").into(), true);
        }
        let name = list.name.clone();
        let files = self.files_for(root, index);
        let staging = changelists::staging_for(&mut self.git.lists.lists, index, &files);
        self.save_lists();
        if staging.is_empty() {
            return self.lists_said(crate::i18n::tr("This list has no changes to commit.").into(), true);
        }
        let kept = std::mem::take(&mut self.git.lists.lists.lists[index].message);
        self.git.lists.committing = Some((name, kept));
        let root = root.to_path_buf();
        self.git_job("Commit", move || changelists::commit_staging(&root, born, &staging, &message));
    }

    /// Takes one list's changes out of the files, keeping them as a patch to bring back.
    fn put_list_aside(&mut self, root: &Path, index: usize, born: bool) {
        if self.unsaved_in(root) {
            return self.lists_said(crate::i18n::tr("Save your open files first: their changes are what's put aside.").into(), true);
        }
        if self.git.lists.lists.lists.get(index).is_none_or(|l| l.aside.is_some()) {
            return;
        }
        let files = self.files_for(root, index);
        let lists = &mut self.git.lists.lists;
        let aside = changelists::aside_for(lists, index, &files);
        if aside.is_empty() {
            return self.lists_said(crate::i18n::tr("This list has no changes to put aside.").into(), true);
        }
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let id = format!("{stamp}-{index}");
        let Some(folder) = changelists::aside_folder(root, &id) else { return };
        match changelists::put_aside(root, &folder, &aside, born) {
            Ok(()) => {
                lists.lists[index].aside = Some(id);
                if lists.active == index {
                    lists.active = 0;
                }
                let count = aside.len();
                self.lists_said(crate::i18n::tf!("Put the list aside: {count} file(s) are as the last commit has them now."), false);
            }
            Err(problem) => self.lists_said(explain(&problem), true),
        }
        self.save_lists();
        self.after_restore();
        self.git.refresh();
    }

    /// Puts an aside list's changes back in the files.
    fn bring_list_back(&mut self, root: &Path, index: usize) {
        if self.unsaved_in(root) {
            return self.lists_said(crate::i18n::tr("Save your open files first: bringing the list back changes them.").into(), true);
        }
        let Some(id) = self.git.lists.lists.lists.get(index).and_then(|l| l.aside.clone()) else { return };
        let Some(folder) = changelists::aside_folder(root, &id) else { return };
        match changelists::bring_back(root, &folder) {
            Ok(files) => {
                let _ = std::fs::remove_dir_all(&folder);
                let lists = &mut self.git.lists.lists;
                lists.lists[index].aside = None;
                lists.tidy();
                let count = files.len();
                self.lists_said(crate::i18n::tf!("Brought the list back: {count} file(s)."), false);
            }
            Err(problem) => self.lists_said(problem, true),
        }
        self.save_lists();
        self.after_restore();
        self.git.refresh();
    }

    // ---------- From the editor ----------

    /// The changes on the selected lines (or the one at the cursor) of the open file, against the last commit.
    fn changes_to_move(&mut self) -> Option<(String, Vec<Hunk>)> {
        let (root, relative) = self.git_file()?;
        let doc = &self.docs[self.active];
        if doc.is_modified() {
            self.message("Move to another list", crate::i18n::tr("Save the file first: lists are kept for what's saved.").into());
            return None;
        }
        let old = self.version_lines(&root, "HEAD", &relative);
        let now = doc.text.all_lines();
        let hunks = git::hunks(&old.text, &now);
        let (from, to) = if doc.text.has_selection() { selected_lines(&doc.text) } else { (doc.text.caret_line, doc.text.caret_line) };
        let chosen: Vec<Hunk> = hunks.into_iter().filter(|h| h.new_start <= to && from < h.new_start + h.new_lines.len().max(1)).collect();
        if chosen.is_empty() {
            self.message("Move to another list", crate::i18n::tr("There's no change here that's since the last commit.").into());
            return None;
        }
        Some((relative, chosen))
    }

    /// Asks which list the change at the cursor, or on the selected lines, should go to.
    pub(super) fn move_to_list(&mut self) {
        if self.git.lists.lists.lists.len() < 2 {
            return self.message("Move to another list", crate::i18n::tr("There's only one list: make another in Source control first.").into());
        }
        if let Some((relative, hunks)) = self.changes_to_move() {
            self.dialog = Dialog::MoveToList(Box::new(MoveBox { relative, hunks }));
        }
    }

    pub(super) fn move_to_list_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::MoveToList(state) = &self.dialog else { return false };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut chosen: Option<usize> = None;
        let lists = &self.git.lists.lists;
        crate::fit::Dialog::new(crate::i18n::tr("Move to another list")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            let count = state.hunks.len();
            ui.label(crate::i18n::tf!("Move {count} change(s) in {} to:", state.relative));
            for (index, list) in lists.lists.iter().enumerate().filter(|(_, l)| l.aside.is_none()) {
                let label = if index == lists.active { crate::i18n::tf!("{} (active)", list.name) } else { list.name.clone() };
                if ui.button(label).clicked() {
                    chosen = Some(index);
                }
            }
            ui.separator();
            close |= ui.button(crate::i18n::tr("Close")).clicked();
        });
        if let Some(to) = chosen {
            let Dialog::MoveToList(state) = std::mem::replace(&mut self.dialog, Dialog::None) else { return true };
            for hunk in &state.hunks {
                self.git.lists.lists.move_stretch(&state.relative, hunk, to);
            }
            self.save_lists();
            self.lists_after_status();
            let name = self.git.lists.lists.lists[to].name.clone();
            self.lists_said(crate::i18n::tf!("Moved to {name}"), false);
            return true;
        }
        if close {
            self.close_dialog();
        }
        true
    }

    // ---------- The panel ----------

    /// The lists, in Source control: each with its files and stretches, folding open.
    pub(super) fn changelists_section(&mut self, ui: &mut Ui, act: &mut Vec<PanelAct>) {
        let faint = |text: &str| RichText::new(text.to_string()).color(theme::text_dim());
        let view = std::mem::take(&mut self.git.lists.view);
        let count = self.git.lists.lists.lists.len();
        egui::CollapsingHeader::new(crate::i18n::tf!("Changelists ({count})")).id_salt("git-changelists").default_open(true).show(ui, |ui| {
            ui.add(egui::Label::new(faint("Sort your changes into lists, then commit one list on its own: the small fix found halfway through another job. New edits go in the active list.").size(12.0)).wrap());
            for index in 0..count {
                self.changelist_ui(ui, index, view.get(index).map_or(&[][..], Vec::as_slice), act);
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.git.lists.new_name).hint_text(crate::i18n::tr("A new list")).desired_width(150.0));
                if ui.add_enabled(!self.git.lists.new_name.trim().is_empty(), Button::new(crate::i18n::tr("New list"))).clicked() {
                    act.push(PanelAct::Lists(ListAct::New));
                }
            });
        });
        self.git.lists.view = view;
    }

    fn changelist_ui(&mut self, ui: &mut Ui, index: usize, files: &[FileView], act: &mut Vec<PanelAct>) {
        let lists = &self.git.lists.lists;
        let list = &lists.lists[index];
        let (active, aside, name) = (index == lists.active, list.aside.is_some(), list.name.clone());
        let others: Vec<(usize, String)> = lists.lists.iter().enumerate().filter(|(i, l)| *i != index && l.aside.is_none()).map(|(i, l)| (i, l.name.clone())).collect();
        let colour = if aside { theme::text_faint() } else if active { theme::git_added() } else { theme::git_changed() };
        let title = if aside {
            crate::i18n::tf!("{name} (put aside)")
        } else if active {
            crate::i18n::tf!("{name} ({}) \u{2013} active", files.len())
        } else {
            crate::i18n::tf!("{name} ({})", files.len())
        };
        let busy = self.git.job.is_some();
        egui::Frame::new().fill(colour.gamma_multiply(0.12)).stroke(egui::Stroke::new(1.0, colour.gamma_multiply(0.6))).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt(("git-list", index)).default_open(true).show(ui, |ui| {
                if aside {
                    ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Its changes are out of the files, kept beside the project.")).color(theme::text_dim()).size(12.0)).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(!busy, Button::new(crate::i18n::tr("Bring it back"))).clicked() {
                            act.push(PanelAct::Lists(ListAct::BringBack(index)));
                        }
                        if ui.button(crate::i18n::tr("Throw away")).clicked() {
                            act.push(PanelAct::Lists(ListAct::ThrowAway(index)));
                        }
                    });
                    return;
                }
                let message = &mut self.git.lists.lists.lists[index].message;
                if ui.add(egui::TextEdit::multiline(message).hint_text(crate::i18n::tr("What this list's commit does")).desired_rows(1).desired_width(f32::INFINITY)).changed() {
                    act.push(PanelAct::Lists(ListAct::Save));
                }
                ui.horizontal_wrapped(|ui| {
                    let ready = !busy && !files.is_empty();
                    if ui.add_enabled(ready, Button::new(crate::i18n::tr("Commit this list")).small()).on_hover_text(crate::i18n::tr("Commits just this list's changes, with its message. Everything else stays as it was, what's staged now too")).clicked() {
                        act.push(PanelAct::Lists(ListAct::Commit(index)));
                    }
                    if ui.add_enabled(ready, Button::new(crate::i18n::tr("Put this list aside")).small()).on_hover_text(crate::i18n::tr("Takes this list's changes out of the files, keeping them to bring back later. The other lists' changes stay")).clicked() {
                        act.push(PanelAct::Lists(ListAct::Aside(index)));
                    }
                    if !active && ui.small_button(crate::i18n::tr("Make active")).on_hover_text(crate::i18n::tr("New edits go in this list")).clicked() {
                        act.push(PanelAct::Lists(ListAct::Activate(index)));
                    }
                });
                // Renaming and deleting.
                if let Some((at, text)) = &mut self.git.lists.rename
                    && *at == index
                {
                    let mut done = false;
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(text).desired_width(130.0));
                        if ui.small_button(crate::i18n::tr("Rename")).clicked() {
                            act.push(PanelAct::Lists(ListAct::Rename(index, text.clone())));
                            done = true;
                        }
                        done |= ui.small_button(crate::i18n::tr("Cancel")).clicked();
                    });
                    if done {
                        self.git.lists.rename = None;
                    }
                } else {
                    ui.horizontal(|ui| {
                        if ui.small_button(crate::i18n::tr("Rename\u{2026}")).clicked() {
                            self.git.lists.rename = Some((index, name.clone()));
                        }
                        if index != 0 && ui.small_button(crate::i18n::tr("Delete")).on_hover_text(crate::i18n::tr("Its changes go to the first list")).clicked() {
                            act.push(PanelAct::Lists(ListAct::Delete(index)));
                        }
                    });
                }
                if files.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("No changes in this list.")).color(theme::text_dim()).size(12.0));
                }
                for file in files {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(file.letter).monospace().color(theme::text_dim()));
                        let short = file.path.rsplit('/').next().unwrap_or(&file.path);
                        let label = if file.whole && file.partial { crate::i18n::tf!("{short} (the rest)") } else { short.to_string() };
                        if crate::access::clickable(ui.add(egui::Label::new(label).sense(egui::Sense::click()).truncate())).on_hover_text(&file.path).clicked() {
                            act.push(PanelAct::Diff(file.path.clone(), GitDiffKind::Changes));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !others.is_empty() && file.whole {
                                crate::fit::menu_button(ui, crate::i18n::tr("Move to\u{2026}"), |ui| {
                                    for (to, other) in &others {
                                        if ui.button(other).on_hover_text(crate::i18n::tr("The whole file, stretches and all")).clicked() {
                                            act.push(PanelAct::Lists(ListAct::MoveFile(file.path.clone(), *to)));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                        });
                    });
                    for stretch in &file.stretches {
                        let h = &stretch.hunk;
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            let first = h.new_start + 1;
                            let (added, removed) = (h.new_lines.len(), h.old_lines.len());
                            let text = if added == 0 { crate::i18n::tf!("Lines taken out at {first}  \u{2212}{removed}") } else { crate::i18n::tf!("Lines {first} to {}  +{added} \u{2212}{removed}", h.new_start + added) };
                            if crate::access::clickable(ui.add(egui::Label::new(RichText::new(text).size(12.0)).sense(egui::Sense::click()).truncate())).on_hover_text(crate::i18n::tr("Click to go to it")).clicked() {
                                act.push(PanelAct::Lists(ListAct::OpenAt(file.path.clone(), h.new_start)));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if !others.is_empty() {
                                    crate::fit::menu_button(ui, crate::i18n::tr("Move to\u{2026}"), |ui| {
                                        for (to, other) in &others {
                                            if ui.button(other).clicked() {
                                                act.push(PanelAct::Lists(ListAct::MoveStretch(file.path.clone(), h.clone(), *to)));
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                            });
                        });
                    }
                }
            });
        });
        ui.add_space(3.0);
    }
}

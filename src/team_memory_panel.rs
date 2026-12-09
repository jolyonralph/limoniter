//! The Memory panel (Tools › Team › Shared memory, or View › Panels): the team's shared memory, one fact a file in
//! `.limoniter/memory/` (see `team_memory.rs`), to read, write, change and take away, each with who wrote it and
//! when. A fact saved here goes to the others at once. A version that arrived while the person had their own edits
//! waits at the top, to choose between.

use super::*;
use crate::team::Action;
use crate::team_memory::{Entry, Kept};
use std::time::Instant;

/// How often the list is read again while the panel is open, for files changed outside Limoniter.
const READ_EVERY: Duration = Duration::from_secs(5);

/// A fact being written or changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Editing {
    /// The file it's in, or None for a new one.
    pub file: Option<String>,
    pub name: String,
    pub description: String,
    pub text: String,
    pub problem: Option<String>,
}

/// What the panel shows and what's being typed in it.
#[derive(Default)]
pub(super) struct MemoryPanel {
    /// Something was written, so the list is read again.
    pub stale: bool,
    root: Option<PathBuf>,
    pub entries: Vec<Entry>,
    pub kept: Vec<Kept>,
    read_at: Option<Instant>,
    pub selected: Option<String>,
    pub editing: Option<Editing>,
    /// A fact waiting for "Remove" to be pressed again.
    pub removing: Option<String>,
}

impl MemoryPanel {
    /// Starts a new fact.
    pub(super) fn start_new(&mut self) {
        self.editing = Some(Editing::default());
        self.removing = None;
    }

    /// Reads the list again if it's due.
    fn refresh(&mut self, root: Option<&Path>) {
        let moved = self.root.as_deref() != root;
        if !(moved || self.stale || self.read_at.is_none_or(|at| at.elapsed() >= READ_EVERY)) {
            return;
        }
        self.root = root.map(Path::to_path_buf);
        self.entries = root.map(crate::team_memory::list).unwrap_or_default();
        self.kept = root.map(crate::team_memory::kept_apart).unwrap_or_default();
        self.read_at = Some(Instant::now());
        self.stale = false;
    }
}

/// What the panel asks of the window.
pub(super) enum MemoryAct {
    Save(Editing),
    Remove(String),
    UseTheirs(Kept),
    KeepMine(Kept),
    Import,
    Open(PathBuf),
    ClearNotes,
}

/// Draws the panel's contents.
fn draw(ui: &mut Ui, panel: &mut MemoryPanel, root: Option<&Path>, imported: (bool, bool), notes: &[String]) -> Vec<MemoryAct> {
    let mut acts = Vec::new();
    let faint = |text: String| RichText::new(text).color(theme::text_faint()).size(12.0);
    let Some(root) = root else {
        ui.add(egui::Label::new(faint(crate::i18n::tr("Open a folder kept with Git to see its shared memory: facts about the project that the team keeps in .limoniter/memory/, read by everyone's Claude Code and Codex.").to_string())).wrap());
        return acts;
    };
    ui.horizontal_wrapped(|ui| {
        if ui.button(crate::i18n::tr("New\u{2026}")).on_hover_text(crate::i18n::tr("A fact worth every member (and their agents) knowing about this project")).clicked() {
            panel.start_new();
        }
        if imported != (true, true) && ui.small_button(crate::i18n::tr("Let Claude Code and Codex read it")).on_hover_text(crate::i18n::tr("A line in CLAUDE.md and a block in AGENTS.md, kept in step")).clicked() {
            acts.push(MemoryAct::Import);
        }
    });
    for note in notes {
        ui.add(egui::Label::new(RichText::new(note).color(theme::accent()).size(12.0)).wrap());
    }
    if !notes.is_empty() && ui.small_button(crate::i18n::tr("OK")).clicked() {
        acts.push(MemoryAct::ClearNotes);
    }
    // Versions kept apart come first: they're waiting for the person.
    for kept in &panel.kept {
        egui::Frame::new().fill(theme::selected()).corner_radius(3.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(crate::i18n::tf!("{}'s version of {} arrived while you had edits of your own there.", kept.by, kept.file)).strong()).wrap());
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(crate::i18n::tr("Compare")).clicked() {
                    acts.push(MemoryAct::Open(kept.path.clone()));
                }
                if ui.small_button(crate::i18n::tr("Use theirs")).clicked() {
                    acts.push(MemoryAct::UseTheirs(kept.clone()));
                }
                if ui.small_button(crate::i18n::tr("Keep mine")).clicked() {
                    acts.push(MemoryAct::KeepMine(kept.clone()));
                }
            });
        });
    }
    if let Some(editing) = &mut panel.editing {
        ui.separator();
        ui.label(RichText::new(if editing.file.is_some() { crate::i18n::tr("Change the fact") } else { crate::i18n::tr("A new fact") }).strong());
        ui.add(egui::TextEdit::singleline(&mut editing.name).hint_text(crate::i18n::tr("A short name: Build needs NASM 2.16")).desired_width(f32::INFINITY));
        ui.add(egui::TextEdit::singleline(&mut editing.description).hint_text(crate::i18n::tr("What it's about, in a line")).desired_width(f32::INFINITY));
        ui.add(egui::TextEdit::multiline(&mut editing.text).hint_text(crate::i18n::tr("The fact itself, as plainly as you can")).desired_rows(6).desired_width(f32::INFINITY));
        if let Some(problem) = &editing.problem {
            ui.label(RichText::new(problem).color(theme::rainbow_mistake()));
        }
        let mut done = false;
        ui.horizontal(|ui| {
            let ready = !editing.name.trim().is_empty() && !editing.text.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Save and send"))).on_hover_text(crate::i18n::tr("Written in .limoniter/memory/ and sent to the team at once; commit it with the rest")).clicked() {
                acts.push(MemoryAct::Save(editing.clone()));
            }
            done = ui.button(crate::i18n::tr("Cancel")).clicked();
        });
        if done {
            panel.editing = None;
        }
        ui.separator();
    }
    if panel.entries.is_empty() && panel.editing.is_none() {
        ui.add(egui::Label::new(faint(crate::i18n::tf!("Nothing remembered yet. Facts are kept one a file in {}, and the agents' remember tool adds them too.", root.join(crate::team_memory::FOLDER).display()))).wrap());
    }
    egui::ScrollArea::vertical().id_salt("team-memory-list").auto_shrink([false, false]).show(ui, |ui| {
        let entries = panel.entries.clone();
        for entry in &entries {
            let selected = panel.selected.as_deref() == Some(entry.file.as_str());
            let response = ui.selectable_label(selected, RichText::new(&entry.name).strong());
            let who = match (entry.by.trim(), entry.date.trim()) {
                ("", "") => String::new(),
                (by, "") => by.to_string(),
                ("", date) => date.to_string(),
                (by, date) => crate::i18n::tf!("{by}, {date}"),
            };
            if !entry.description.is_empty() {
                ui.add(egui::Label::new(RichText::new(&entry.description).color(theme::text_dim()).size(12.0)).wrap());
            }
            if !who.is_empty() {
                ui.label(faint(who));
            }
            if response.clicked() {
                panel.selected = if selected { None } else { Some(entry.file.clone()) };
                panel.removing = None;
            }
            if selected {
                egui::Frame::new().fill(theme::field()).corner_radius(3.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(&entry.text).size(12.5)).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(crate::i18n::tr("Edit")).clicked() {
                            panel.editing = Some(Editing { file: Some(entry.file.clone()), name: entry.name.clone(), description: entry.description.clone(), text: entry.text.clone(), problem: None });
                        }
                        if ui.small_button(crate::i18n::tr("Open the file")).clicked() {
                            acts.push(MemoryAct::Open(root.join(crate::team_memory::FOLDER).join(&entry.file)));
                        }
                        if panel.removing.as_deref() == Some(entry.file.as_str()) {
                            ui.label(RichText::new(crate::i18n::tr("Take it away for everyone, once committed?")).color(theme::rainbow_mistake()).size(12.0));
                            if ui.small_button(crate::i18n::tr("Remove")).clicked() {
                                acts.push(MemoryAct::Remove(entry.file.clone()));
                            }
                            if ui.small_button(crate::i18n::tr("Keep it")).clicked() {
                                panel.removing = None;
                            }
                        } else if ui.small_button(crate::i18n::tr("Remove\u{2026}")).clicked() {
                            panel.removing = Some(entry.file.clone());
                        }
                    });
                });
            }
            ui.add_space(3.0);
        }
    });
    acts
}

impl Limoniter {
    /// The repository whose memory the panel shows: the team's, or else the one that's open.
    fn memory_root(&mut self) -> Option<PathBuf> {
        self.teams.repo.clone().filter(|_| self.team.is_some()).or_else(|| self.git.repo.clone())
    }

    /// My name, as a fact written here says who wrote it.
    fn memory_my_name(&self) -> String {
        self.team.as_ref().and_then(|t| t.state.member(&t.state.me)).map(|m| m.name.clone()).unwrap_or_else(|| crate::git::identity(self.teams.repo.as_deref()).0.unwrap_or_default())
    }

    pub(super) fn memory_panel(&mut self, ui: &mut Ui) {
        if !self.panels.memory {
            return;
        }
        let root = self.memory_root();
        self.teams.memory.refresh(root.as_deref());
        let imported = root.as_deref().map_or((false, false), crate::team_memory::imported);
        let notes = self.teams.memory_notes.clone();
        let mut shown = true;
        let mut acts = Vec::new();
        let panel = &mut self.teams.memory;
        panels::dock(ui, true, "team-memory-panel", "Shared memory", 300.0, &mut shown, |ui| acts = draw(ui, panel, root.as_deref(), imported, &notes));
        self.panels.memory = shown;
        for act in acts {
            self.memory_act(act, root.as_deref());
        }
    }

    pub(super) fn memory_act(&mut self, act: MemoryAct, root: Option<&Path>) {
        let Some(root) = root else { return };
        match act {
            MemoryAct::Save(editing) => {
                let file = editing.file.clone().unwrap_or_else(|| crate::team_memory::file_for(root, &editing.name));
                let entry = Entry { file: file.clone(), name: editing.name.trim().to_string(), description: editing.description.trim().to_string(), by: self.memory_my_name(), date: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), text: editing.text.trim().to_string() };
                match crate::team_memory::save(root, &entry) {
                    Ok(text) => {
                        self.team_act(Action::Memory { file: file.clone(), text });
                        self.teams.memory.editing = None;
                        self.teams.memory.selected = Some(file);
                    }
                    Err(problem) => {
                        if let Some(editing) = &mut self.teams.memory.editing {
                            editing.problem = Some(problem);
                        }
                    }
                }
            }
            MemoryAct::Remove(file) => {
                match crate::team_memory::remove(root, &file) {
                    // The others take it away too (empty text is a removal), rather than waiting for the commit.
                    Ok(()) => self.team_act(crate::team::Action::Memory { file: file.clone(), text: String::new() }),
                    Err(problem) => self.message("Shared memory", problem),
                }
                self.teams.memory.removing = None;
                self.teams.memory.selected = None;
            }
            MemoryAct::UseTheirs(kept) => match crate::team_memory::use_theirs(root, &kept) {
                Ok(_) => self.teams.memory.selected = Some(kept.file),
                Err(problem) => self.message("Shared memory", problem),
            },
            MemoryAct::KeepMine(kept) => {
                if let Err(problem) = crate::team_memory::keep_mine(&kept) {
                    self.message("Shared memory", problem);
                }
            }
            MemoryAct::Import => self.team_run(super::team_host::TeamAct::ImportMemory),
            MemoryAct::Open(path) => {
                // A copy kept apart is compared with mine; a fact is simply opened.
                let mine = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.split_once("--")).map(|(_, file)| crate::team_memory::folder(root).join(file));
                match mine.filter(|m| m.is_file()) {
                    Some(mine) => self.open_file_compare(&path, &mine),
                    None => {
                        self.open_path(&path);
                    }
                }
            }
            MemoryAct::ClearNotes => self.teams.memory_notes.clear(),
        }
        self.teams.memory.stale = true;
    }
}

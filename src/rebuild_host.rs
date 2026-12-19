//! The window's side of rebuilding a program (`rebuild.rs`): the box that makes the project and starts the agent in
//! it, and the Rebuild window, where the person sees the rounds so far, the bytes and screens matching in each,
//! the pictures, and can run the checks themselves.

use super::*;
use crate::agent_limits::Budget;
use crate::agent_rules::Rules;
use crate::agent_session::Tool;
use crate::rebuild::{self, Machine};
use std::collections::HashMap;
use std::sync::mpsc::Receiver;

/// The limits a rebuild starts with: it is a long job, but not an endless one.
const DEFAULT_ROUNDS: u32 = 150;
const DEFAULT_MINUTES: u32 = 90;
const DEFAULT_SPEND: f64 = 10.0;

/// The names of a program's files, for the box.
fn rebuild_acorn_names(machine: Machine, program: &Path, bytes: &[u8]) -> Result<(Vec<String>, Vec<String>), String> {
    crate::rebuild_acorn::names_in(machine, &program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), bytes)
}

/// The box that makes a rebuild project.
pub(super) struct NewBox {
    program: Option<PathBuf>,
    machine: Machine,
    /// For a disc or tape: the file on it to rebuild (empty for the one a disc starts).
    file: String,
    /// The files in the program chosen, for the machine chosen: what was asked, and what it said.
    listed: Option<(PathBuf, Machine, String)>,
    name: String,
    folder: Option<PathBuf>,
    tool: Tool,
    rules: Rules,
    budget: Budget,
    problem: String,
}

impl NewBox {
    /// For a screenshot: "program" or "program;folder".
    pub(super) fn show_for_screenshot(&mut self, value: &str) {
        let (program, folder) = value.split_once(';').unwrap_or((value, ""));
        if !program.is_empty() {
            self.choose(PathBuf::from(program));
        }
        if !folder.is_empty() {
            self.folder = Some(PathBuf::from(folder));
        }
    }

    fn choose(&mut self, program: PathBuf) {
        let stem = program.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.name = format!("{}-rebuild", stem.to_lowercase().replace(' ', "-"));
        let ending = program.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        // The machine chosen stays if it takes such a file (a disc is the Electron's as much as the BBC Micro's).
        if !self.machine.endings().contains(&ending.as_str())
            && let Some(machine) = Machine::for_ending(&ending)
        {
            self.machine = machine;
        }
        self.file.clear();
        self.program = Some(program);
    }

    /// What the program chosen holds, for the machine chosen, read once for each choice.
    fn files_said(&mut self) -> Option<String> {
        let program = self.program.clone().filter(|_| self.machine.is_acorn())?;
        if self.listed.as_ref().is_none_or(|(p, m, _)| *p != program || *m != self.machine) {
            let said = match std::fs::read(&program).map_err(|e| e.to_string()).and_then(|bytes| rebuild_acorn_names(self.machine, &program, &bytes)) {
                Ok((names, notes)) => std::iter::once(crate::i18n::tf!("Files: {}.", names.join(", "))).chain(notes).collect::<Vec<_>>().join("\n"),
                Err(why) => why,
            };
            self.listed = Some((program, self.machine, said));
        }
        self.listed.as_ref().map(|(_, _, said)| said.clone())
    }

    fn name_problem(&self) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
            Some(crate::i18n::tr("Give the project a name that can be a folder's: no slashes or colons.").to_string())
        } else {
            None
        }
    }
}

/// The window's own state.
#[derive(Default)]
pub(super) struct RebuildUi {
    pub open: bool,
    /// A project to show when no agent session is in one (the one just made, or a screenshot's).
    pub shown: Option<(PathBuf, PathBuf)>,
    /// Frames the screen comparison runs for, as the person set them.
    frames: Option<usize>,
    textures: HashMap<String, egui::TextureHandle>,
    /// A check the person started, running on a thread of its own, and what it said when it finished.
    running: Option<Receiver<Result<String, String>>>,
    said: Option<(bool, String)>,
    /// Round numbers the person has clicked a picture open for.
    big: Option<String>,
}

/// The text of a picture file as a texture.
fn picture_texture(ctx: &Context, path: &Path) -> Option<egui::TextureHandle> {
    let bytes = std::fs::read(path).ok()?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(frame.buffer_size());
    if frame.color_type != png::ColorType::Rgba {
        return None;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([frame.width as usize, frame.height as usize], &rgba);
    Some(ctx.load_texture(path.display().to_string(), image, egui::TextureOptions::NEAREST))
}

/// What the first message to the agent says.
fn first_prompt(name: &str, machine: Machine, file: &str) -> String {
    crate::i18n::tf!(
        "You are rebuilding a program with Limoniter: {name}, for the {machine}. The aim is source in src/main.asm that is readable, with names and comments, and builds exactly the same program as original/{file}. Read REBUILD.md first: it says how the rounds go.\n\nThe source starts as Limoniter's own disassembly, which already assembles to the same bytes. Work in rounds. Study: read the disassembly and record what you find, guess and can't tell as notes (record_note, list_notes, settle_note). Build: name labels, split routines, write comments, turn data into tables, changing only the files in src/. Check: call check_rebuild, which compares every byte with the original, and compare_screens, which runs both in Limoniter's built-in machine and compares the pictures; it saves pictures you can look at. Then go round again.\n\nKeep the bytes the same after every change. Never change anything in original/: Limoniter holds its SHA-1 and refuses the checks if it differs. When a choice is the person's to make, ask with ask_the_person. Stop when check_rebuild says the same, every byte, and the source reads well, and say in a few lines what you did.",
        name = name,
        machine = machine.name(),
        file = file
    )
}

impl Limoniter {
    pub(super) fn open_rebuild_box(&mut self) {
        let folder = self.project.as_ref().map(|p| p.folder()).and_then(|f| f.parent().map(Path::to_path_buf)).or_else(|| self.docs.get(self.active).and_then(|d| d.path.as_ref()).and_then(|p| p.parent().map(Path::to_path_buf)));
        let tool = if self.agent_installed(Tool::Claude) || !self.agent_installed(Tool::Codex) { Tool::Claude } else { Tool::Codex };
        let rules = Rules { on: true, text: String::new() };
        let budget = Budget { rounds: Some(DEFAULT_ROUNDS), minutes: Some(DEFAULT_MINUTES), spend: Some(DEFAULT_SPEND) };
        self.dialog = Dialog::Rebuild(Box::new(NewBox { program: None, machine: Machine::Spectrum, file: String::new(), listed: None, name: String::new(), folder, tool, rules, budget, problem: String::new() }));
    }

    pub(super) fn rebuild_dialog(&mut self, ctx: &Context) -> bool {
        let installed = [self.agent_installed(Tool::Claude), self.agent_installed(Tool::Codex)];
        let Dialog::Rebuild(state) = &mut self.dialog else {
            return false;
        };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut make = false;
        crate::fit::Dialog::new(crate::i18n::tr("Rebuild a program")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(520.0);
                ui.label(crate::i18n::tr("Makes a project with a program you have as a file, Limoniter's disassembly of it as source, and an AI agent that works in rounds to turn that into source people can read, which builds the same program. Limoniter checks every round: the bytes against the original, and what both draw on the screen."));
                ui.add_space(6.0);
                egui::Grid::new("rebuild-new").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Program"));
                    ui.horizontal(|ui| {
                        ui.label(state.program.as_ref().map_or_else(|| crate::i18n::tr("(choose a file)").to_string(), |p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                        if ui.button(crate::i18n::tr("Choose\u{2026}")).clicked()
                            && let Some(file) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("The program to rebuild")).add_filter(if state.machine.is_acorn() { crate::i18n::tr("Disc, tape or Atom program") } else { crate::i18n::tr("Spectrum tape or snapshot") }, state.machine.endings()).pick_file()
                        {
                            state.choose(file);
                        }
                    });
                    ui.end_row();
                    ui.label(crate::i18n::tr("Computer"));
                    ui.vertical(|ui| {
                        for machine in Machine::ALL {
                            ui.radio_value(&mut state.machine, machine, machine.name());
                        }
                        let hint = match state.machine {
                            Machine::Spectrum => crate::i18n::tr("A tape (.tap) with machine code on it, or a 48K snapshot (.sna)."),
                            Machine::Bbc | Machine::Electron => crate::i18n::tr("A file on a disc (.ssd, .dsd, .adf, .adl) or a UEF tape. Running both versions on the screen needs your own ROMs."),
                            Machine::Atom => crate::i18n::tr("An Atom program (.atm) or a UEF tape. Running both versions on the screen needs your own ROMs."),
                        };
                        ui.label(RichText::new(hint).color(theme::text_dim()).size(11.5));
                    });
                    ui.end_row();
                    if state.machine.is_acorn() {
                        ui.label(crate::i18n::tr("File on it"));
                        ui.vertical(|ui| {
                            ui.text_edit_singleline(&mut state.file).on_hover_text(crate::i18n::tr("Leave it empty for the file the disc starts (its !BOOT is followed), or a tape's first."));
                            if let Some(said) = state.files_said() {
                                ui.label(RichText::new(said).color(theme::text_dim()).size(11.5));
                            }
                        });
                        ui.end_row();
                    }
                    ui.label(crate::i18n::tr("Agent"));
                    ui.horizontal(|ui| {
                        for (n, tool) in [Tool::Claude, Tool::Codex].into_iter().enumerate() {
                            ui.add_enabled_ui(installed[n], |ui| ui.radio_value(&mut state.tool, tool, tool.name())).response.on_disabled_hover_text(crate::i18n::tf!("{} isn't installed here, or isn't on the PATH.", tool.name()));
                        }
                    });
                    ui.end_row();
                    ui.label(crate::i18n::tr("Project's name"));
                    ui.text_edit_singleline(&mut state.name);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Make it in"));
                    ui.horizontal(|ui| {
                        let shown = state.folder.as_ref().map_or_else(|| crate::i18n::tr("(choose a folder)").to_string(), |f| f.join(state.name.trim()).display().to_string());
                        ui.label(shown);
                        if ui.button(crate::i18n::tr("Choose\u{2026}")).clicked()
                            && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("The folder to make the project in")).pick_folder()
                        {
                            state.folder = Some(folder);
                        }
                    });
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(RichText::new(crate::i18n::tr("The agent works in a copy of its own and is let edit it without asking. These limits stop it after the step it is on:")).color(theme::text_dim()).size(11.5));
                crate::agent_rules_ui::rows(ui, state.tool, &mut state.rules, &mut state.budget, None);
            }
            crate::fit::Part::Buttons => {
                if let Some(problem) = state.name_problem().filter(|_| !state.name.is_empty()) {
                    ui.colored_label(theme::change_unsaved(), problem);
                } else if !state.problem.is_empty() {
                    ui.colored_label(theme::change_unsaved(), &state.problem);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let ready = state.program.is_some() && state.folder.is_some() && state.name_problem().is_none() && installed[usize::from(state.tool == Tool::Codex)];
                    make = ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Make the project and start the agent"))).clicked();
                    close |= ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            }
        });
        if make {
            self.rebuild_make(ctx);
        } else if close {
            self.dialog = Dialog::None;
            self.pending_focus = true;
        }
        true
    }

    /// Makes the project from the box, opens it, and starts the agent in a copy of it.
    fn rebuild_make(&mut self, ctx: &Context) {
        let Dialog::Rebuild(state) = &mut self.dialog else { return };
        let (Some(program), Some(folder)) = (state.program.clone(), state.folder.clone()) else { return };
        let root = folder.join(state.name.trim());
        let (machine, tool, rules, budget, file) = (state.machine, state.tool, state.rules.clone(), state.budget, state.file.clone());
        let settings = match rebuild::make_choosing(&root, &program, machine, tool.name(), &file) {
            Ok(settings) => settings,
            Err(problem) => {
                state.problem = problem;
                return;
            }
        };
        self.dialog = Dialog::None;
        let mut notes = Vec::new();
        // The agent's copy is a Git worktree, so the project is a repository with the made files committed.
        if let Err(problem) = rebuild_commit(&root) {
            notes.push(crate::i18n::tf!("The project couldn't be put in Git ({problem}), so the agent works in it directly instead of in a copy of its own.", problem = problem));
        }
        self.open_folder(&root);
        let mut choice = super::agent_host::Choice { tool, rules, budget, separate: notes.is_empty(), carry: crate::agent_worktree::Carry::LastCommit, task: "rebuild".into(), profile: self.agents.profiles.chosen(tool).to_string(), ..Default::default() };
        let places = self.agent_places(tool);
        choice.place = crate::agent_wsl::choose(&places, None).and_then(|p| p.distribution.clone());
        let name = Path::new(&settings.program).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        match self.agent_start(ctx, &root, &choice, None) {
            Ok(()) => {
                if let Some(tab) = self.agents.tabs.last_mut() {
                    let key = tab.session.key.clone();
                    let project = tab.worktree.as_ref().map_or_else(|| root.clone(), |w| w.project.clone());
                    rebuild::bind(&key, &project);
                    self.agents.rebuild.shown = Some((project, tab.session.folder.clone()));
                    tab.session.say(&first_prompt(&name, machine, &settings.program));
                }
            }
            Err(why) => notes.push(why),
        }
        if !(self.claude_ide.server.is_some() && self.prefs.claude_ide) {
            notes.push(crate::i18n::tr("Limoniter's tools for agents are turned off in Settings, so the agent can't use check_rebuild or compare_screens. Turn them on and start a session in the project.").to_string());
        }
        self.agents.rebuild.open = true;
        self.script_print(crate::i18n::tf!("Made the rebuild project in {}.", root.display()), true);
        for note in notes {
            self.script_print(note, false);
        }
    }

    /// The project and the folder the agent works in, for the window: the session in front's when it's rebuilding,
    /// otherwise the project open, otherwise the one last made.
    fn rebuild_folders(&self) -> Option<(PathBuf, PathBuf)> {
        if let Some(tab) = self.agents.tabs.get(self.agents.active) {
            let work = tab.session.folder.clone();
            if rebuild::is_project(&work) {
                let project = tab.worktree.as_ref().map_or_else(|| work.clone(), |w| w.project.clone());
                return Some((project, work));
            }
        }
        if let Some(folder) = self.project.as_ref().map(|p| p.folder()).filter(|f| rebuild::is_project(f)) {
            return Some((folder.clone(), folder));
        }
        self.agents.rebuild.shown.clone().filter(|(_, work)| rebuild::is_project(work))
    }

    pub(super) fn open_rebuild_window(&mut self) {
        self.agents.rebuild.open = true;
    }

    /// The window of rounds.
    pub(super) fn rebuild_window(&mut self, ctx: &Context) {
        if !self.agents.rebuild.open {
            return;
        }
        let folders = self.rebuild_folders();
        let ui_state = &mut self.agents.rebuild;
        if let Some(wait) = &ui_state.running {
            match wait.try_recv() {
                Ok(result) => {
                    ui_state.said = Some(match result {
                        Ok(text) => (true, text),
                        Err(text) => (false, text),
                    });
                    ui_state.running = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(_) => ui_state.running = None,
            }
        }
        // The rounds are written by the agent's tools too, so the file is read again now and then.
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        let mut open = true;
        let mut start: Option<(&'static str, serde_json::Value)> = None;
        crate::fit::Dialog::new(crate::i18n::tr("Rebuild")).open(&mut open).default_width(560.0).default_height(420.0).resizable(true).show(ctx, |ui| {
            let Some((project, work)) = &folders else {
                ui.label(RichText::new(crate::i18n::tr("No rebuild project is open. Project, Rebuild a program\u{2026} makes one: it takes a program apart, and an agent works to make it source people can read, while Limoniter checks each round.")).color(theme::text_dim()));
                return;
            };
            let settings = rebuild::Settings::read(project);
            let rounds = rebuild::rounds(work);
            if let Some(settings) = &settings {
                ui.label(RichText::new(settings.program.as_str()).strong());
                ui.label(RichText::new(crate::i18n::tf!("{} · {} rounds so far", settings.machine.name(), rounds.len())).color(theme::text_dim()).size(12.0));
            }
            ui.add_space(4.0);
            let busy = ui_state.running.is_some();
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Check the bytes"))).on_hover_text(crate::i18n::tr("Assembles the source as F9 does and compares it with the original, byte by byte.")).clicked() {
                    start = Some(("check_rebuild", serde_json::json!({})));
                }
                if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Compare the screens"))).on_hover_text(crate::i18n::tr("Runs the original and the rebuild in the built-in machine and compares what they draw.")).clicked() {
                    start = Some(("compare_screens", serde_json::json!({ "frames": ui_state.frames.unwrap_or(rebuild::DEFAULT_FRAMES) })));
                }
                let mut frames = ui_state.frames.unwrap_or(rebuild::DEFAULT_FRAMES);
                ui.label(crate::i18n::tr("for"));
                ui.add(egui::DragValue::new(&mut frames).range(1..=6000).speed(5.0).suffix(crate::i18n::tr(" frames")));
                ui_state.frames = Some(frames);
                if busy {
                    ui.label(RichText::new(crate::i18n::tr("Running\u{2026}")).color(theme::text_dim()));
                }
            });
            if let Some((good, said)) = &ui_state.said {
                ui.label(RichText::new(said.as_str()).color(if *good { theme::text_dim() } else { theme::change_unsaved() }).size(12.0));
            }
            ui.separator();
            if rounds.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("No rounds yet. Each time the agent (or you, with the buttons) runs a check, it is a round, and it is listed here and in REBUILD.md.")).color(theme::text_dim()));
            }
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("rebuild-rounds").num_columns(5).spacing([14.0, 6.0]).striped(true).show(ui, |ui| {
                    for head in ["Round", "Check", "Bytes matching", "Screens matching", "Picture"] {
                        ui.label(RichText::new(crate::i18n::tr(head)).strong());
                    }
                    ui.end_row();
                    for round in rounds.iter().rev() {
                        ui.vertical(|ui| {
                            ui.label(round.number.to_string());
                            ui.label(RichText::new(&round.when).color(theme::text_faint()).size(10.5));
                        });
                        ui.label(crate::i18n::tr(if round.check == "check_rebuild" { "Bytes" } else { "Screens" }));
                        match round.bytes {
                            Some((a, b)) => {
                                let colour = if a == b { theme::change_saved() } else { theme::text() };
                                ui.label(RichText::new(crate::i18n::tf!("{} of {}", a, b)).color(colour));
                            }
                            None => {
                                ui.label("");
                            }
                        }
                        match round.screens {
                            Some((a, b)) => {
                                let colour = if a == b { theme::change_saved() } else { theme::text() };
                                ui.label(RichText::new(format!("{:.1}%", if b == 0 { 100.0 } else { a as f64 * 100.0 / b as f64 })).color(colour));
                            }
                            None => {
                                ui.label("");
                            }
                        }
                        // The picture of the differences, as a small one; clicking it shows the three at full size.
                        match round.pictures.get(2) {
                            Some(relative) => {
                                let key = relative.clone();
                                if !ui_state.textures.contains_key(&key)
                                    && let Some(texture) = picture_texture(ctx, &work.join(relative))
                                {
                                    ui_state.textures.insert(key.clone(), texture);
                                }
                                match ui_state.textures.get(&key) {
                                    Some(texture) => {
                                        let response = ui.add(egui::Image::new(texture).fit_to_exact_size(egui::vec2(120.0, 90.0)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if response.clicked() {
                                            ui_state.big = if ui_state.big.as_deref() == Some(key.as_str()) { None } else { Some(key) };
                                        }
                                    }
                                    None => {
                                        ui.label(RichText::new(relative.as_str()).color(theme::text_faint()).size(11.0));
                                    }
                                }
                            }
                            None => {
                                ui.label("");
                            }
                        }
                        ui.end_row();
                    }
                });
                // The round's pictures, large: the original, the rebuild, and where they differ.
                if let Some(key) = ui_state.big.clone()
                    && let Some(round) = rounds.iter().find(|r| r.pictures.get(2) == Some(&key))
                {
                    ui.separator();
                    ui.label(RichText::new(crate::i18n::tf!("Round {}: the original, the rebuild, and where they differ (red)", round.number)).size(12.0));
                    ui.horizontal_wrapped(|ui| {
                        for relative in &round.pictures {
                            if !ui_state.textures.contains_key(relative)
                                && let Some(texture) = picture_texture(ctx, &work.join(relative))
                            {
                                ui_state.textures.insert(relative.clone(), texture);
                            }
                            if let Some(texture) = ui_state.textures.get(relative) {
                                ui.add(egui::Image::new(texture).fit_to_exact_size(egui::vec2(256.0, 192.0)));
                            }
                        }
                    });
                }
            });
        });
        if !open {
            self.agents.rebuild.open = false;
        }
        if let (Some((tool, args)), Some((project, work))) = (start, folders) {
            let (tx, rx) = std::sync::mpsc::channel();
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(rebuild::call_in(&project, &work, tool, &args));
                wake.request_repaint();
            });
            self.agents.rebuild.running = Some(rx);
            self.agents.rebuild.said = None;
        }
    }

    /// A step before a screenshot: "new" is the box (with a program and folder, "new:tape;folder"), "window" a
    /// project made in a folder of its own with two rounds in it, as the checks write them.
    pub(super) fn rebuild_screenshot_step(&mut self, value: &str) {
        if let Some(rest) = value.strip_prefix("new") {
            self.open_rebuild_box();
            if let Dialog::Rebuild(state) = &mut self.dialog {
                state.show_for_screenshot(rest.trim_start_matches(':'));
            }
            return;
        }
        let dir = std::env::temp_dir().join(format!("limoniter-rebuild-shot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let source = "        ORG 32768\nstart:  ld hl,$4000\n        ld de,$4001\n        ld bc,$17FF\n        ld (hl),$AA\n        ldir\n        ld a,2\n        out ($FE),a\nforever: jr forever\n";
        let assembly = rebuild::assemble(Path::new("paint.asm"), source);
        let Ok(tape) = crate::asm::output::spectrum_tape(&assembly, "paint") else { return };
        let tap = dir.join("paint.tap");
        let _ = std::fs::write(&tap, tape);
        let project = dir.join("paint-rebuild");
        if rebuild::make(&project, &tap, Machine::Spectrum, "Claude Code").is_err() {
            return;
        }
        // Round 1: the pattern is wrong in the source, so the screens differ and one byte of the code does.
        let file = project.join(rebuild::SOURCE);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let changed = text.replacen("$AA", "$55", 1).replacen("170", "85", 1).replacen("LD A,2", "LD A,6", 1).replacen("ld a,2", "ld a,6", 1);
        let _ = std::fs::write(&file, changed);
        let _ = rebuild::call_in(&project, &project, "check_rebuild", &serde_json::json!({}));
        let _ = rebuild::call_in(&project, &project, "compare_screens", &serde_json::json!({ "frames": 120 }));
        // Round 3 and 4: put right.
        let _ = std::fs::write(&file, text);
        let _ = rebuild::call_in(&project, &project, "check_rebuild", &serde_json::json!({}));
        let _ = rebuild::call_in(&project, &project, "compare_screens", &serde_json::json!({ "frames": 120 }));
        self.agents.rebuild.shown = Some((project.clone(), project));
        self.agents.rebuild.open = true;
    }
}

/// Puts the new project in a Git repository, with its files committed, which an agent's copy needs.
fn rebuild_commit(root: &Path) -> Result<(), String> {
    crate::git::init(root)?;
    crate::git::run(root, &["add", "-A"])?;
    // A computer whose Git has never been told who the person is would refuse the commit.
    let (name, email) = crate::git::identity(Some(root));
    let mut args = Vec::new();
    if name.is_none() || email.is_none() {
        args.extend(["-c", "user.name=Limoniter", "-c", "user.email=limoniter@localhost"]);
    }
    args.extend(["commit", "--quiet", "-m", "The program as it was taken apart"]);
    crate::git::run(root, &args).map(|_| ())
}

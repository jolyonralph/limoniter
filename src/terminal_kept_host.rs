//! The window's side of terminals a project keeps: the menu on a terminal's tab and panel, the Terminal settings
//! box, keeping and no longer keeping a terminal, asking before a kept one is closed, and opening a project's
//! terminals again when it opens. What a kept terminal is, and how it's written, is `crate::terminal_kept`.

use super::*;
use crate::terminal::{Shell, Terminal};
use crate::terminal_kept::{self, Extras, Kept};

/// What the menu on a terminal needs to know, found before the terminal is borrowed to draw.
#[derive(Clone, Debug, Default)]
pub(super) struct MenuInfo {
    pub has_project: bool,
    pub kept: bool,
    /// Why it can't be kept, when it can't.
    pub cannot: Option<String>,
    /// The terminals are in a window of their own already.
    pub popped: bool,
}

/// What a choice in the menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Keep(u32),
    StopKeeping(u32),
    Settings(u32),
    Rename(u32),
    /// Move all the terminals into a window of their own, or back.
    OwnWindow,
    Close(u32),
}

/// The menu: the tick, and the settings box.
pub(super) fn menu(ui: &mut Ui, number: u32, info: &MenuInfo) -> Option<Choice> {
    let mut chosen = None;
    if ui.button(crate::i18n::tr("Rename\u{2026}")).on_hover_text(crate::i18n::tr("Give this terminal a name of your own, on its tab")).clicked() {
        chosen = Some(Choice::Rename(number));
        ui.close();
    }
    let mut on = info.kept;
    let tick = ui.add_enabled(info.has_project && (info.kept || info.cannot.is_none()), egui::Checkbox::new(&mut on, crate::i18n::tr("Keep with this project")));
    let tick = match (&info.cannot, info.has_project) {
        (_, false) => tick.on_disabled_hover_text(crate::i18n::tr("Open a project first. A project keeps its terminals and opens them again with it.")),
        (Some(why), true) if !info.kept => tick.on_disabled_hover_text(why.as_str()),
        _ => tick.on_hover_text(crate::i18n::tr("The project remembers this terminal (its shell, folder, name and start command) and opens it again when the project is opened")),
    };
    if tick.clicked() {
        chosen = Some(if info.kept { Choice::StopKeeping(number) } else { Choice::Keep(number) });
        ui.close();
    }
    if ui.button(crate::i18n::tr("Terminal settings\u{2026}")).clicked() {
        chosen = Some(Choice::Settings(number));
        ui.close();
    }
    ui.separator();
    let (label, tip) = if info.popped {
        (crate::i18n::tr("Put back in the main window"), crate::i18n::tr("The terminals go back to the bottom of the main window"))
    } else {
        (crate::i18n::tr("Move to its own window"), crate::i18n::tr("Puts the terminals in a window of their own, which you can drag to any monitor. Closing that window puts them back"))
    };
    if ui.button(label).on_hover_text(tip).clicked() {
        chosen = Some(Choice::OwnWindow);
        ui.close();
    }
    ui.separator();
    if ui.button(crate::i18n::tr("Close")).on_hover_text(crate::i18n::tr("Close this terminal, ending its shell")).clicked() {
        chosen = Some(Choice::Close(number));
        ui.close();
    }
    chosen
}

/// The Terminal settings box as it's being filled in.
pub(super) struct SettingsBox {
    pub number: u32,
    pub name: String,
    pub start: String,
    pub run: bool,
    /// Environment, a line to each `NAME=value`.
    pub env: String,
    /// A session on a server has no environment of its own to give.
    pub on_server: bool,
    pub kept: bool,
    /// The project's list is written into its folder's `.limoniter/project.json`, which Git takes along.
    pub in_file: bool,
}

/// A terminal's name being edited on its tab.
#[derive(Clone, Debug)]
pub(super) struct Renaming {
    pub number: u32,
    pub text: String,
    /// Not yet drawn: the box takes the keyboard and selects its text the first time.
    pub first: bool,
}

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Answer {
    Open,
    Cancel,
    Ok,
}

pub(super) fn settings_window(ctx: &Context, state: &mut SettingsBox) -> Answer {
    let mut answer = if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { Answer::Cancel } else { Answer::Open };
    crate::fit::Dialog::new(crate::i18n::tr("Terminal settings")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
        crate::fit::Part::Body => {
            ui.label(crate::i18n::tr("Name:"));
            ui.add(egui::TextEdit::singleline(&mut state.name).hint_text(crate::i18n::tr("The folder's name")).desired_width(360.0));
            ui.add_space(4.0);
            ui.label(crate::i18n::tr("Start command:"));
            ui.add(egui::TextEdit::singleline(&mut state.start).hint_text("npm run dev").font(egui::TextStyle::Monospace).desired_width(360.0));
            ui.checkbox(&mut state.run, crate::i18n::tr("Run it when the project opens"));
            ui.label(RichText::new(crate::i18n::tr("Ticked, the command runs by itself when the project opens this terminal. Not ticked, it is typed at the prompt but not run, so press Enter to run it.")).color(theme::text_faint()).size(12.5));
            if !state.on_server {
                ui.add_space(4.0);
                ui.label(crate::i18n::tr("Environment added (one NAME=value to a line):"));
                ui.add(egui::TextEdit::multiline(&mut state.env).desired_rows(3).desired_width(360.0).font(egui::TextStyle::Monospace));
            }
            if state.in_file && !state.on_server {
                ui.label(RichText::new(crate::i18n::tr("The environment is kept in the project's file, which goes into Git with it, so passwords and tokens don't belong here.")).color(theme::text_faint()).size(12.5));
            }
            ui.add_space(6.0);
            let note = if state.kept { "A kept terminal opens again with the project, with this name, shell and folder. What is on its screen isn't kept." } else { "These are used when the terminal is kept with the project (right-click its tab). What is on its screen is never kept." };
            ui.label(RichText::new(crate::i18n::tr(note)).color(theme::text_faint()).size(12.5));
        }
        crate::fit::Part::Buttons => {
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("OK")).clicked() {
                    answer = Answer::Ok;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    answer = Answer::Cancel;
                }
            });
        }
    });
    answer
}

/// What the person chose when asked about closing a kept terminal.
#[derive(PartialEq, Eq, Debug)]
pub(super) enum Closing {
    Waiting,
    Cancel,
    Keep,
    Stop,
}

pub(super) fn stop_keeping_window(ctx: &Context, name: &str) -> Closing {
    let mut answer = if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { Closing::Cancel } else { Closing::Waiting };
    crate::fit::Dialog::new(crate::i18n::tr("Close a kept terminal")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.label(crate::i18n::tf!("Stop keeping \"{name}\" with the project?"));
        ui.label(RichText::new(crate::i18n::tr("Closing it for now doesn't forget it: kept, it opens again with the project.")).color(theme::text_faint()).size(12.5));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Keep it")).clicked() {
                answer = Closing::Keep;
            }
            if ui.button(crate::i18n::tr("Stop keeping it")).clicked() {
                answer = Closing::Stop;
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                answer = Closing::Cancel;
            }
        });
    });
    answer
}

/// How a shell is named when it can't be used here.
fn shell_words(id: &str) -> String {
    match id {
        "cmd" => crate::i18n::tr("Command Prompt").to_string(),
        "gitbash" => "Git Bash".into(),
        other => other.strip_prefix("wsl:").map_or_else(|| other.to_string(), |name| crate::i18n::tf!("WSL: {name}")),
    }
}

/// The shell a kept terminal asks for, or the usual one when this computer hasn't it (and what was asked for).
pub(super) fn shell_here(id: &str) -> (Shell, Option<String>) {
    let shell = Shell::from_id(id);
    if id.is_empty() || (shell.id() == id && crate::terminal::shells().iter().any(|s| s.id() == id)) {
        (shell, None)
    } else {
        (Shell::Usual, Some(shell_words(id)))
    }
}

impl Limoniter {
    pub(super) fn terminal_menu_info(&self, number: u32) -> MenuInfo {
        let has_project = self.project.is_some();
        let Some(terminal) = self.terminal_numbered(number) else { return MenuInfo::default() };
        let cannot = terminal.ssh.as_ref().and_then(|(site, _)| (!self.remote_sites.iter().any(|s| s.site.key() == site.key())).then(|| crate::i18n::tr("Save this server first (File, Open remote, A terminal on a server) so the project can name it").to_string()));
        MenuInfo { popped: self.popouts.holds(crate::popout::Held::Terminals), has_project, kept: terminal.extras.kept.is_some() && self.project.as_ref().is_some_and(|p| p.terminals.iter().any(|k| Some(k.uid) == terminal.extras.kept)), cannot }
    }

    pub(super) fn terminal_numbered(&self, number: u32) -> Option<&Terminal> {
        if number == self.terminal_number { self.terminal.as_deref() } else { self.terminals_behind.iter().find(|(n, _)| *n == number).map(|(_, t)| &**t) }
    }

    pub(super) fn terminal_numbered_mut(&mut self, number: u32) -> Option<&mut Terminal> {
        if number == self.terminal_number { self.terminal.as_deref_mut() } else { self.terminals_behind.iter_mut().find(|(n, _)| *n == number).map(|(_, t)| &mut **t) }
    }

    pub(super) fn terminal_choice(&mut self, choice: Choice) {
        match choice {
            Choice::Keep(number) => self.keep_terminal(number),
            Choice::StopKeeping(number) => self.stop_keeping_terminal(number),
            Choice::Settings(number) => self.open_terminal_settings(number),
            Choice::Rename(number) => self.start_renaming_terminal(number),
            Choice::Close(number) => self.request_close_terminal_numbered(number),
            Choice::OwnWindow => {
                let held = crate::popout::Held::Terminals;
                if self.popouts.holds(held) {
                    self.put_back_panel(held);
                } else {
                    self.pop_out_panel(held);
                }
            }
        }
    }

    /// Puts a terminal's name into an edit box on its tab.
    pub(super) fn start_renaming_terminal(&mut self, number: u32) {
        let Some(terminal) = self.terminal_numbered(number) else { return };
        self.terminal_renaming = Some(Renaming { number, text: terminal.title(), first: true });
    }

    /// Gives a terminal the name typed on its tab; empty goes back to the usual one. In a project the terminal is
    /// kept with it, or its entry takes the name if it's kept already. With no project the name lasts as long as
    /// the terminal does.
    pub(super) fn rename_terminal(&mut self, number: u32, typed: &str) {
        let Some(terminal) = self.terminal_numbered_mut(number) else { return };
        let name = Some(typed.trim().to_string()).filter(|n| !n.is_empty());
        // Left as it was shown: no name given, so none is made up.
        if name.as_deref() == Some(terminal.title().as_str()) && terminal.extras.name.is_none() {
            return;
        }
        terminal.extras.name = name.clone();
        let uid = terminal.extras.kept;
        let entry = uid.filter(|uid| self.project.as_ref().is_some_and(|p| p.terminals.iter().any(|k| k.uid == *uid)));
        if let Some(uid) = entry {
            if let Some(kept) = self.project.as_mut().and_then(|p| p.terminals.iter_mut().find(|k| k.uid == uid)) {
                kept.name = name.unwrap_or_default();
            }
            self.save_project();
        } else if name.is_some() && self.project.is_some() && self.terminal_menu_info(number).cannot.is_none() {
            self.keep_terminal(number);
        }
    }

    /// A running terminal written down as an entry, with its folder relative to `root`; None for a session on a
    /// server that isn't saved on this computer.
    fn written_down(&self, terminal: &Terminal, root: &Path) -> Option<Kept> {
        let mut kept = Kept::new();
        kept.name = terminal.extras.name.clone().unwrap_or_default();
        kept.env = terminal.extras.env.clone();
        kept.start = terminal.extras.start.clone();
        kept.run = terminal.extras.run;
        match &terminal.ssh {
            Some((site, folder)) => {
                let saved = self.remote_sites.iter().find(|s| s.site.key() == site.key())?;
                kept.ssh = Some(saved.name.clone());
                kept.folder = folder.clone().unwrap_or_default();
            }
            None => {
                kept.shell = terminal.shell.id();
                kept.folder = terminal_kept::folder_written(root, &terminal.folder);
            }
        }
        Some(kept)
    }

    /// The terminals of `numbers` that a project doesn't keep, written down to be opened again with it: in the
    /// order they were opened, and without their start commands, which aren't run again unless the terminal is kept.
    pub(super) fn terminals_left_open(&self, numbers: &[u32], root: &Path) -> Vec<Kept> {
        let mut numbers = numbers.to_vec();
        numbers.sort_unstable();
        numbers
            .iter()
            .filter_map(|&n| self.terminal_numbered(n))
            .filter(|t| t.extras.kept.is_none())
            .filter_map(|t| self.written_down(t, root))
            .map(|kept| Kept { start: String::new(), run: false, ..kept })
            .collect()
    }

    /// Writes a terminal into the open project's list, so it opens again with it.
    pub(super) fn keep_terminal(&mut self, number: u32) {
        let Some(root) = self.project.as_ref().map(Project::folder) else { return };
        let Some(terminal) = self.terminal_numbered(number) else { return };
        let Some(kept) = self.written_down(terminal, &root) else { return };
        let uid = kept.uid;
        if let Some(project) = &mut self.project {
            project.terminals.push(kept);
        }
        if let Some(terminal) = self.terminal_numbered_mut(number) {
            terminal.extras.kept = Some(uid);
        }
        self.save_project();
    }

    /// Takes a terminal out of the project's list. It keeps running.
    pub(super) fn stop_keeping_terminal(&mut self, number: u32) {
        let uid = self.terminal_numbered(number).and_then(|t| t.extras.kept);
        if let Some(uid) = uid {
            self.forget_kept(uid);
        }
    }

    /// Takes an entry out of the project's list, and its running terminal's tick with it.
    pub(super) fn forget_kept(&mut self, uid: u64) {
        if let Some(project) = &mut self.project {
            project.terminals.retain(|k| k.uid != uid);
        }
        for terminal in self.terminal.iter_mut().chain(self.terminals_behind.iter_mut().map(|(_, t)| t)) {
            if terminal.extras.kept == Some(uid) {
                terminal.extras.kept = None;
            }
        }
        self.save_project();
    }

    /// The project's list was changed in its settings: a running terminal whose entry went is no longer kept, and
    /// one whose entry was renamed takes the name.
    pub(super) fn terminals_changed_in_settings(&mut self) {
        let list: Vec<(u64, String)> = self.project.iter().flat_map(|p| p.terminals.iter().map(|k| (k.uid, k.name.clone()))).collect();
        for terminal in self.terminal.iter_mut().chain(self.terminals_behind.iter_mut().map(|(_, t)| t)) {
            let Some(uid) = terminal.extras.kept else { continue };
            match list.iter().find(|(u, _)| *u == uid) {
                Some((_, name)) => terminal.extras.name = Some(name.trim().to_string()).filter(|n| !n.is_empty()),
                None => terminal.extras.kept = None,
            }
        }
    }

    /// Opens the box for a terminal's name, start command and environment.
    pub(super) fn open_terminal_settings(&mut self, number: u32) {
        let Some(terminal) = self.terminal_numbered(number) else { return };
        let extras = &terminal.extras;
        self.dialog = Dialog::TerminalSettings(Box::new(SettingsBox { number, name: extras.name.clone().unwrap_or_default(), start: extras.start.clone(), run: extras.run, env: terminal_kept::env_text(&extras.env), on_server: terminal.ssh.is_some(), kept: self.terminal_menu_info(number).kept, in_file: self.terminal_menu_info(number).kept && self.project.as_ref().is_some_and(|p| p.root.is_some()) }));
    }

    /// Keeps what was typed in the box: on the terminal, and in the project's list if it's kept there.
    pub(super) fn apply_terminal_settings(&mut self, state: SettingsBox) {
        let name = Some(state.name.trim().to_string()).filter(|n| !n.is_empty());
        let env = if state.on_server { Vec::new() } else { terminal_kept::env_from_text(&state.env) };
        let start = state.start.trim().to_string();
        let Some(terminal) = self.terminal_numbered_mut(state.number) else { return };
        // Environment is given to a shell as it starts, so a change is for the next time it's started.
        terminal.extras = Extras { name: name.clone(), env: env.clone(), start: start.clone(), run: state.run, kept: terminal.extras.kept };
        let uid = terminal.extras.kept;
        if let (Some(uid), Some(project)) = (uid, &mut self.project)
            && let Some(entry) = project.terminals.iter_mut().find(|k| k.uid == uid)
        {
            entry.name = name.unwrap_or_default();
            entry.env = env;
            entry.start = start;
            entry.run = state.run;
            self.save_project();
        }
    }

    /// Closing the terminal in front: a kept one asks first whether it's to stay kept.
    pub(super) fn request_close_terminal(&mut self) {
        self.request_close_terminal_numbered(self.terminal_number);
    }

    /// Closes the terminal of `number`, in front or behind (its tab's Close), asking first if the project keeps it.
    pub(super) fn request_close_terminal_numbered(&mut self, number: u32) {
        if self.terminal_numbered(number).is_none() {
            return;
        }
        if self.terminal_menu_info(number).kept {
            self.dialog = Dialog::StopKeeping(number);
        } else {
            self.drop_terminal(number);
        }
    }

    /// The answer to that: the terminal in `number` is closed, and forgotten by the project if that's said.
    pub(super) fn answered_closing_kept(&mut self, number: u32, stop: bool) {
        if stop {
            self.stop_keeping_terminal(number);
        }
        self.drop_terminal(number);
    }

    /// Ends a terminal by its number, whichever it is.
    pub(super) fn drop_terminal(&mut self, number: u32) {
        if number == self.terminal_number {
            self.close_terminal();
        } else {
            self.terminals_behind.retain(|(n, _)| *n != number);
        }
    }

    /// A kept terminal started as its entry says, or what went wrong and was changed on the way, in `notes`.
    fn start_kept(&mut self, kept: &Kept, root: &Path, notes: &mut Vec<String>) -> Option<Terminal> {
        let name = if kept.name.is_empty() { crate::i18n::tr("a terminal").to_string() } else { kept.name.clone() };
        let extras = kept.extras();
        if let Some(saved) = &kept.ssh {
            let Some(site) = self.remote_sites.iter().find(|s| &s.name == saved && s.site.scheme.is_ssh()).map(|s| s.site.clone()) else {
                notes.push(crate::i18n::tf!("The server \"{saved}\" isn't saved on this computer, so {name} wasn't opened."));
                return None;
            };
            let folder = Some(kept.folder.clone()).filter(|f| !f.is_empty());
            return Some(self.ssh_terminal_with(&site, folder, &extras));
        }
        let (shell, missing) = shell_here(&kept.shell);
        if let Some(wanted) = missing {
            notes.push(crate::i18n::tf!("{wanted} isn't on this computer, so {name} opened with the usual shell."));
        }
        let mut folder = terminal_kept::folder_read(root, &kept.folder);
        if !folder.is_dir() {
            notes.push(crate::i18n::tf!("The folder {} isn't there, so {name} opened in the project's folder.", folder.display()));
            folder = root.to_path_buf();
        }
        match Terminal::start_shell_with(&shell, &folder, 12, 80, &kept.env) {
            Ok(mut terminal) => {
                terminal.extras = extras;
                if let Some(bytes) = terminal_kept::start_bytes(&kept.start, kept.run) {
                    terminal.send(&bytes);
                }
                Some(terminal)
            }
            Err(problem) => {
                notes.push(crate::i18n::tf!("{name}: {problem}"));
                None
            }
        }
    }

    /// Opens the open project's kept terminals, each in its place, and then those that were left open in it when it
    /// was closed; a terminal already running as one of them is taken over rather than opened twice.
    pub(super) fn reopen_kept_terminals(&mut self) {
        let Some(project) = &self.project else { return };
        let (root, list, left) = (project.folder(), project.terminals.clone(), project.open_terminals.clone());
        let mut notes = Vec::new();
        for kept in &list {
            let already = self.terminal.iter().map(|t| &**t).chain(self.terminals_behind.iter().map(|(_, t)| &**t)).any(|t| t.extras.kept == Some(kept.uid));
            if already {
                continue;
            }
            let want_folder = terminal_kept::folder_read(&root, &kept.folder);
            let running = self.terminal.iter().map(|t| (self.terminal_number, &**t)).chain(self.terminals_behind.iter().map(|(n, t)| (*n, &**t))).find(|(_, t)| {
                t.extras.kept.is_none() && match (&kept.ssh, &t.ssh) {
                    (Some(name), Some((site, _))) => self.remote_sites.iter().any(|s| &s.name == name && s.site.key() == site.key()),
                    (None, None) => t.shell.id() == kept.shell && t.folder == want_folder,
                    _ => false,
                }
            });
            if let Some((number, _)) = running {
                let extras = kept.extras();
                if let Some(terminal) = self.terminal_numbered_mut(number) {
                    terminal.extras = extras;
                }
                continue;
            }
            if let Some(terminal) = self.start_kept(kept, &root, &mut notes) {
                self.show_reopened_terminal(terminal);
            }
        }
        // Then those left open, after the kept ones so none of these is taken over as a kept one. One still running
        // (the project was closed with its terminals left open) stands for one of them, each only once, so two
        // shells left in the same folder come back as two.
        let mut free: Vec<u32> = self.terminal.iter().map(|_| self.terminal_number).chain(self.terminals_behind.iter().map(|(n, _)| *n)).filter(|&n| self.terminal_numbered(n).is_some_and(|t| t.extras.kept.is_none())).collect();
        for kept in &left {
            let want_folder = terminal_kept::folder_read(&root, &kept.folder);
            let same = |t: &Terminal| match (&kept.ssh, &t.ssh) {
                (Some(name), Some((site, _))) => self.remote_sites.iter().any(|s| &s.name == name && s.site.key() == site.key()),
                (None, None) => t.shell.id() == kept.shell && t.folder == want_folder,
                _ => false,
            };
            if let Some(at) = free.iter().position(|&n| self.terminal_numbered(n).is_some_and(same)) {
                free.remove(at);
                continue;
            }
            if let Some(mut terminal) = self.start_kept(kept, &root, &mut notes) {
                // Opened again, but still not one the project keeps.
                terminal.extras.kept = None;
                self.show_reopened_terminal(terminal);
            }
        }
        if !notes.is_empty() {
            self.message("Terminals", notes.join("\n"));
        }
    }

    /// A terminal opened again with its project, in front of the others.
    fn show_reopened_terminal(&mut self, terminal: Terminal) {
        if let Shell::Wsl(distribution) = &terminal.shell {
            let distribution = distribution.clone();
            self.show_terminal_plain(terminal);
            self.wsl_terminal_started(&distribution);
        } else {
            self.show_terminal_plain(terminal);
        }
    }
}

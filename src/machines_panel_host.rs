//! The window's side of the Machines panel (Window, Machines; Retro, Machines): every machine Limoniter can run in one
//! list, those running now first, then the saved machines and the built-in ones, each with its buttons; files dragged
//! onto one of them (from the Explorer, a tab, a disk image's list of files, or the desktop) are run, put in a drive or
//! copied onto its hard disk, as `machines_panel` decides; and one machine at a time is run in the panel itself, with
//! the same screen and controls its panel beside a file has, so it can be docked anywhere.
//!
//! The panel floats, or docks at a side as the other tool windows do (`docking`). Whether it's open and where it's
//! docked are kept in a file of their own beside the settings, so an older Limoniter can't lose them.

use super::*;
use crate::machine_store::{Saved, Store};
use crate::machines_panel::{self as mp, Carried, Choice, HardDisk, Spot};
use crate::running::{Machine, Runnable};
use run_host::{Session, SessionKind, Target};
use std::sync::Arc;
use std::time::Instant;

const ID: &str = "machines-panel";
const TITLE: &str = "Machines";

/// A machine in the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    /// A session running, by its target and when it started (which stays the same while it runs).
    Running(String, Instant),
    /// A saved machine, by name.
    Saved(String),
    /// One built into Limoniter, by its place in `built_ins`.
    BuiltIn(usize),
}

/// What's known about the thing being dragged, worked out once while it's carried.
struct Facts {
    carried: Carried,
    run: Result<Runnable, String>,
    size: u64,
    is_file: bool,
    bytes: Option<Arc<Vec<u8>>>,
}

/// A file dropped on a machine where there's more than one thing it could do: the choices, offered in a small box.
struct Asking {
    row: Row,
    carried: Carried,
    spot: Spot,
    choices: Vec<Choice>,
}

/// How a built-in machine starts with nothing given to it.
#[derive(Clone, Copy)]
enum Fresh {
    /// With an empty BASIC program, at its BASIC.
    Listing(crate::basic::Machine),
    /// The Macintosh, in a tab of its own.
    MacTab,
    /// The PC, with the DOS disk chosen on its panel, or a floppy that says what to do.
    Pc,
    /// The Amiga, with a blank floppy in its drive, at the Kickstart's screen.
    Amiga,
    /// It needs a program (a cartridge machine).
    Nothing,
}

/// A built-in machine the panel lists.
struct BuiltIn {
    target: Target,
    fresh: Fresh,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) open: bool,
    /// "left", "right", or empty while it floats.
    dock: String,
    loaded: bool,
    /// The document whose running machine is shown in the panel.
    shown: Option<u64>,
    saved: Vec<Saved>,
    saved_read: Option<Instant>,
    /// Each machine's place in the last frame, for files dropped from the desktop, which egui doesn't give to a widget.
    rows: Vec<(egui::Rect, Row)>,
    facts: Option<Facts>,
    asking: Option<Asking>,
    note: Option<String>,
    /// The folder being typed for a saved machine's copies.
    folder_edit: Option<(String, String)>,
}

/// The file the panel's place and state are kept in, beside the settings and never among them.
fn side_file() -> Option<PathBuf> {
    settings::data_folder().map(|dir| dir.join("machines-panel.txt"))
}

/// The built-in machines, in the order they're listed.
fn built_ins() -> Vec<BuiltIn> {
    use crate::basic::Machine as B;
    let mut all = vec![
        BuiltIn { target: Target::Pc, fresh: Fresh::Pc },
        BuiltIn { target: Target::Mac, fresh: Fresh::MacTab },
        BuiltIn { target: Target::Amiga, fresh: Fresh::Amiga },
        BuiltIn { target: Target::Archimedes, fresh: Fresh::Listing(B::Archimedes) },
        BuiltIn { target: Target::Acorn(super::acorn_host::Model::BbcB), fresh: Fresh::Listing(B::Bbc) },
        BuiltIn { target: Target::Acorn(super::acorn_host::Model::Master), fresh: Fresh::Listing(B::Bbc) },
        BuiltIn { target: Target::Acorn(super::acorn_host::Model::Electron), fresh: Fresh::Listing(B::Electron) },
        BuiltIn { target: Target::Acorn(super::acorn_host::Model::Atom), fresh: Fresh::Listing(B::Atom) },
        BuiltIn { target: Target::BuiltIn, fresh: Fresh::Listing(B::Spectrum) },
        BuiltIn { target: Target::Zx80, fresh: Fresh::Listing(B::Zx80) },
        BuiltIn { target: Target::Zx81, fresh: Fresh::Listing(B::Zx81) },
        BuiltIn { target: Target::Ace, fresh: Fresh::Listing(B::JupiterAce) },
        BuiltIn { target: Target::Vz, fresh: Fresh::Listing(B::Vz) },
        BuiltIn { target: Target::Aquarius, fresh: Fresh::Listing(B::Aquarius) },
        BuiltIn { target: Target::BuiltIn2600, fresh: Fresh::Nothing },
        BuiltIn { target: Target::BuiltInVectrex, fresh: Fresh::Nothing },
    ];
    // The Amiga, and the C64, in the helper's window, when a core runs them.
    if crate::retro::core_for(Machine::Amiga).is_some() {
        all.push(BuiltIn { target: Target::Retro(Machine::Amiga), fresh: Fresh::Amiga });
    }
    if crate::retro::core_for(Machine::C64).is_some() {
        all.push(BuiltIn { target: Target::Retro(Machine::C64), fresh: Fresh::Listing(B::Commodore(crate::basic::CbmMachine::C64)) });
    }
    all
}

/// A floppy for a fresh PC with no DOS disk chosen: a .COM that says how to give it something to run, and waits.
fn pc_hello() -> Runnable {
    let words = b"Drop a .COM program or a floppy image on this PC in the Machines panel.\r\n$";
    // mov ah,9; mov dx,msg; int 21h; jmp $
    let mut bytes = vec![0xB4, 0x09, 0xBA, 0x09, 0x01, 0xCD, 0x21, 0xEB, 0xFE];
    bytes.extend_from_slice(words);
    Runnable { machine: Machine::Pc, format: crate::running::Format::Com, name: "MACHINES.COM".into(), bytes: Arc::new(bytes) }
}

/// The document a running session belongs to, if it's one drawn in Limoniter.
fn session_doc(session: &Session) -> Option<u64> {
    match &session.kind {
        SessionKind::BuiltIn { doc_id, .. }
        | SessionKind::Atari2600 { doc_id, .. }
        | SessionKind::Vectrex { doc_id, .. }
        | SessionKind::Micro { doc_id, .. }
        | SessionKind::Teaching { doc_id, .. }
        | SessionKind::Retro { doc_id, .. }
        | SessionKind::Acorn { doc_id, .. }
        | SessionKind::Archimedes { doc_id, .. }
        | SessionKind::Mac { doc_id, .. }
        | SessionKind::Pc { doc_id, .. }
        | SessionKind::Amiga { doc_id, .. } => Some(*doc_id),
        SessionKind::App { .. } => None,
    }
}

impl Limoniter {
    /// Reads where the panel was and whether it was open, once.
    fn machines_panel_load(&mut self) {
        if self.machines_panel.loaded {
            return;
        }
        self.machines_panel.loaded = true;
        self.machines_panel.dock = "right".into();
        if self.screenshot.is_some() && !cfg!(test) {
            return;
        }
        let Some(text) = side_file().and_then(|p| std::fs::read_to_string(p).ok()) else { return };
        for line in text.lines() {
            match line.split_once('=') {
                Some(("open", v)) => self.machines_panel.open = v == "1",
                Some(("dock", v)) => self.machines_panel.dock = if v == "float" { String::new() } else { v.to_string() },
                _ => {}
            }
        }
    }

    fn machines_panel_save(&self) {
        if cfg!(test) || self.screenshot.is_some() {
            return;
        }
        if let Some(path) = side_file() {
            let dock = if self.machines_panel.dock.is_empty() { "float" } else { self.machines_panel.dock.as_str() };
            let _ = std::fs::write(path, format!("open={}\ndock={dock}\n", if self.machines_panel.open { "1" } else { "0" }));
        }
    }

    /// Whether the panel is open and docked, for the menu's tick.
    pub(super) fn machines_panel_on(&self) -> bool {
        self.machines_panel.open
    }

    /// Window, Machines: shows or hides the panel.
    pub(super) fn toggle_machines_panel(&mut self) {
        self.machines_panel_load();
        self.machines_panel.open = !self.machines_panel.open;
        self.machines_panel_save();
    }

    /// For a screenshot: the panel docked at a side or floating, or a built-in machine started in it by name.
    pub(super) fn machines_panel_screenshot_step(&mut self, value: &str) {
        self.machines_panel_load();
        self.machines_panel.open = true;
        if let Some(name) = value.strip_prefix("start=") {
            if let Some(n) = built_ins().iter().position(|b| self.target_name(b.target) == name)
                && let Err(problem) = self.machines_start_built_in(n)
            {
                self.machines_panel.note = Some(problem);
            }
        } else {
            self.machines_panel.dock = if value == "float" { String::new() } else { value.to_string() };
        }
    }

    /// Whether the machine of the document in front is being shown in the panel, so the main window leaves it out.
    pub(super) fn machines_panel_has_front(&self) -> bool {
        let state = &self.machines_panel;
        state.open && self.docs.get(self.active).is_some_and(|doc| state.shown == Some(doc.id) && self.machine_docs().contains(&doc.id) && !self.popouts.holds_machine(doc.id))
    }

    /// The panel, while it floats.
    pub(super) fn machines_window(&mut self, ctx: &Context) {
        self.machines_panel_load();
        crate::machines_panel::set_open(ctx, self.machines_panel.open);
        if self.machines_panel.open && self.machines_panel.dock.is_empty() {
            self.machines_frame(ctx, None);
        }
        self.machines_asking(ctx);
        self.machines_carried_label(ctx);
    }

    /// The panel docked at a side.
    pub(super) fn machines_side_panel(&mut self, ui: &mut Ui) {
        self.machines_panel_load();
        if self.machines_panel.open && !self.machines_panel.dock.is_empty() {
            let ctx = ui.ctx().clone();
            self.machines_frame(&ctx, Some(ui));
        }
    }

    fn machines_frame(&mut self, ctx: &Context, panel: Option<&mut Ui>) {
        let mut open = true;
        let mut dock = self.machines_panel.dock.clone();
        let dialog = crate::fit::Dialog::new(crate::i18n::tr(TITLE)).resizable(true).default_width(460.0).default_height(560.0);
        crate::docking::show(ctx, panel, dialog, ID, crate::i18n::tr(TITLE), 440.0, &mut dock, &mut open, |ui| self.machines_body(ui));
        if dock != self.machines_panel.dock || !open {
            self.machines_panel.dock = dock;
            self.machines_panel.open = open;
            self.machines_panel_save();
        }
    }

    /// The saved machines, read again every few seconds (they're folders, changed by the Machines box too).
    fn machines_saved(&mut self) -> Vec<Saved> {
        let state = &mut self.machines_panel;
        if state.saved_read.is_none_or(|at| at.elapsed() > Duration::from_secs(3)) {
            state.saved = Store::standard().map(|s| s.list()).unwrap_or_default();
            state.saved_read = Some(Instant::now());
        }
        state.saved.clone()
    }

    fn machines_body(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let carried = self.machines_carried(&ctx);
        let released = ctx.input(|i| i.pointer.any_released());
        let mut rows: Vec<(egui::Rect, Row)> = Vec::new();
        let mut act: Option<(Row, &'static str)> = None;
        let mut dropped: Option<(Row, Carried)> = None;
        let mut folder_set: Option<(String, String)> = None;
        let saved = self.machines_saved();
        let built = built_ins();
        let list_height = if self.machines_shown_index().is_some() { (ui.available_height() * 0.4).max(120.0) } else { ui.available_height() };
        egui::ScrollArea::vertical().id_salt("machines-panel-list").max_height(list_height).auto_shrink([false, true]).show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Drag a file onto a machine to run it, put it in a drive, or copy it onto its hard disk.")).color(theme::text_faint()).size(12.0));
            // Running now.
            let running: Vec<(String, Instant, String, Option<u64>, bool)> = self.running.sessions.iter().map(|s| (s.target.clone(), s.started, s.file.clone(), session_doc(s), matches!(s.kind, SessionKind::App { .. }))).collect();
            if !running.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(crate::i18n::tr("Running now")).strong());
                for (target, started, file, doc, app) in running {
                    let row = Row::Running(target.clone(), started);
                    let shown = doc.is_some() && self.machines_panel.shown == doc;
                    let state = crate::machines_panel::running_for(started.elapsed().as_secs());
                    let hover = carried.as_ref().map(|c| self.machines_hover(&row, c));
                    let r = machine_row(ui, &target, &format!("{file} \u{B7} {state}"), shown, hover.as_ref(), |ui| {
                        let mut asked = None;
                        if ui.small_button(crate::i18n::tr("Stop")).on_hover_text(crate::i18n::tr("Switch it off")).clicked() {
                            asked = Some("stop");
                        }
                        if !app && ui.add_enabled(!shown, egui::Button::new(crate::i18n::tr("Show here")).small()).on_hover_text(crate::i18n::tr("Run its screen and controls in this panel")).clicked() {
                            asked = Some("show");
                        }
                        asked
                    });
                    if let Some(what) = r.1 {
                        act = Some((row.clone(), what));
                    }
                    rows.push((r.0, row));
                }
            }
            // Saved machines.
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::tr("Saved machines")).strong());
            if saved.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("None yet: Retro, Machines, New machine makes one with its own hard disk.")).color(theme::text_faint()).size(12.0));
            }
            for machine in &saved {
                let row = Row::Saved(machine.name.clone());
                let busy = crate::machine_store::lock_is_held(&machine.folder);
                let disks = machine.disk_paths().len();
                let folder = machine.setting("drop-folder").unwrap_or(crate::hd_copy::DEFAULT_FOLDER).to_string();
                let mut about = crate::machine_store::kind_name(&machine.kind);
                if disks > 0 {
                    about.push_str(" \u{B7} ");
                    about.push_str(&if folder.is_empty() { crate::i18n::tr("copies go to the top of its hard disk").to_string() } else { crate::i18n::tf!("copies go into {folder}") });
                }
                if busy {
                    about.push_str(" \u{B7} ");
                    about.push_str(crate::i18n::tr("running"));
                }
                let hover = carried.as_ref().map(|c| self.machines_hover(&row, c));
                let r = machine_row(ui, &machine.name, &about, false, hover.as_ref(), |ui| {
                    let mut asked = None;
                    if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Start")).small()).on_hover_text(crate::i18n::tr("Start it, with its first floppy if it has one")).clicked() {
                        asked = Some("start");
                    }
                    if ui.small_button(crate::i18n::tr("Settings\u{2026}")).on_hover_text(crate::i18n::tr("Its settings and disks, in the Machines box")).clicked() {
                        asked = Some("settings");
                    }
                    if disks > 0 && ui.small_button(crate::i18n::tr("Folder\u{2026}")).on_hover_text(crate::i18n::tr("The folder on its hard disk that files dropped on it are copied into")).clicked() {
                        asked = Some("folder");
                    }
                    asked
                });
                if let Some(what) = r.1 {
                    act = Some((row.clone(), what));
                }
                rows.push((r.0, row.clone()));
                if let Some((name, text)) = self.machines_panel.folder_edit.as_mut().filter(|(n, _)| *n == machine.name) {
                    let mut done = false;
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Copies go into"));
                        let edit = ui.add(egui::TextEdit::singleline(text).desired_width(140.0).hint_text(crate::i18n::tr("the top")));
                        done = edit.lost_focus() || ui.small_button(crate::i18n::tr("OK")).clicked();
                    });
                    if done {
                        folder_set = Some((name.clone(), text.trim().to_string()));
                    }
                }
            }
            // Built in.
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::tr("Built into Limoniter")).strong());
            for (n, b) in built.iter().enumerate() {
                let row = Row::BuiltIn(n);
                let name = self.target_name(b.target);
                let about = match b.fresh {
                    Fresh::Nothing => crate::i18n::tr("drop a cartridge on it to start it").to_string(),
                    Fresh::Listing(_) => crate::i18n::tr("starts at its BASIC").to_string(),
                    Fresh::MacTab => crate::i18n::tr("starts in a tab of its own").to_string(),
                    Fresh::Pc => crate::i18n::tr("starts with the DOS disk chosen on its panel").to_string(),
                    Fresh::Amiga if matches!(b.target, Target::Amiga) => crate::i18n::tr("starts with an empty floppy").to_string(),
                    Fresh::Amiga => crate::i18n::tr("in the helper's core, with an empty drive").to_string(),
                };
                let hover = carried.as_ref().map(|c| self.machines_hover(&row, c));
                let fresh = !matches!(b.fresh, Fresh::Nothing);
                let r = machine_row(ui, &name, &about, false, hover.as_ref(), |ui| {
                    let mut asked = None;
                    if ui.add_enabled(fresh, egui::Button::new(crate::i18n::tr("Start")).small()).on_hover_text(crate::i18n::tr("Start a fresh one, which keeps nothing")).clicked() {
                        asked = Some("start");
                    }
                    if ui.small_button(crate::i18n::tr("Settings\u{2026}")).on_hover_text(crate::i18n::tr("Where its programs run, and its emulators and devices")).clicked() {
                        asked = Some("settings");
                    }
                    asked
                });
                if let Some(what) = r.1 {
                    act = Some((row.clone(), what));
                }
                rows.push((r.0, row));
            }
            if let Some(note) = &self.machines_panel.note {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(note).color(theme::text_dim()).size(12.0)).wrap());
            }
        });
        // A file let go over a machine, from the Explorer, a tab or a disk image's list.
        if released && let Some(at) = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos())) {
            let over = rows.iter().find(|(rect, _)| rect.contains(at)).map(|(_, row)| row.clone());
            if let Some(row) = over {
                let carried = egui::DragAndDrop::take_payload::<Carried>(&ctx).map(|c| (*c).clone()).or_else(|| egui::DragAndDrop::take_payload::<PathBuf>(&ctx).map(|p| Carried::file((*p).clone())));
                if let Some(carried) = carried {
                    dropped = Some((row, carried));
                }
            }
        }
        self.machines_panel.rows = rows;
        if let Some((row, carried)) = dropped {
            self.machines_drop(row, carried);
        }
        if let Some((row, what)) = act {
            self.machines_act(row, what);
        }
        if let Some((name, folder)) = folder_set {
            self.machines_panel.folder_edit = None;
            self.machines_set_folder(&name, &folder);
        }
        // The machine chosen, running in the panel.
        self.machines_show_inside(ui);
        if !self.running.sessions.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    /// The session shown in the panel, if it's still running.
    fn machines_shown_index(&self) -> Option<usize> {
        let shown = self.machines_panel.shown?;
        if self.popouts.holds_machine(shown) {
            return None;
        }
        self.running.sessions.iter().position(|s| session_doc(s) == Some(shown))
    }

    /// The chosen machine's own panel, drawn in this one: its document stands in as the one in front while it's drawn,
    /// as it does in a pop-out.
    fn machines_show_inside(&mut self, ui: &mut Ui) {
        let Some(index) = self.machines_shown_index() else { return };
        let Some(doc_id) = session_doc(&self.running.sessions[index]) else { return };
        let Some(at) = self.docs.iter().position(|d| d.id == doc_id) else { return };
        // A Macintosh in its own tab, in front, is drawn there.
        if self.docs[at].mac_tab && at == self.active {
            ui.label(RichText::new(crate::i18n::tr("The Macintosh is in its tab in front.")).color(theme::text_faint()));
            return;
        }
        ui.separator();
        let main_front = self.active;
        self.active = at;
        if self.machine_full_screen(doc_id) {
            self.full_screen_elsewhere(ui);
        } else {
            self.machine_panels(ui, true);
        }
        self.active = main_front.min(self.docs.len().saturating_sub(1));
    }

    /// What's being dragged now, if it's something a machine could take: a file from the Explorer, a tab or a disk
    /// image's list (egui's payload), or files from another program (the desktop).
    fn machines_carried(&mut self, ctx: &Context) -> Option<Carried> {
        let carried = egui::DragAndDrop::payload::<Carried>(ctx).map(|c| (*c).clone()).or_else(|| egui::DragAndDrop::payload::<PathBuf>(ctx).map(|p| Carried::file((*p).clone()))).or_else(|| ctx.input(|i| i.raw.hovered_files.first().and_then(|f| f.path.clone())).map(Carried::file));
        let Some(carried) = carried else {
            self.machines_panel.facts = None;
            return None;
        };
        if !self.machines_panel.facts.as_ref().is_some_and(|f| f.carried.same(&carried)) {
            let facts = self.machines_facts(&carried);
            self.machines_panel.facts = Some(facts);
        }
        Some(carried)
    }

    /// Works out what a carried file is: read once, its program found as F9 would find it.
    fn machines_facts(&mut self, carried: &Carried) -> Facts {
        let none = |why: String| Facts { carried: carried.clone(), run: Err(why), size: 0, is_file: true, bytes: None };
        // A tab: its document, made into a program as F9 makes it (assembled, tokenised...).
        if let Some(index) = carried.doc.and_then(|id| self.docs.iter().position(|d| d.id == id)) {
            let size = self.docs[index].path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
            if size >= mp::LARGEST || self.docs[index].text.is_disk_backed() {
                return Facts { size: size.max(mp::LARGEST), ..none(String::new()) };
            }
            let was = self.active;
            self.active = index;
            let run = match self.runnable_quietly() {
                Ok(Some(run)) => Ok(run),
                Ok(None) => Err(crate::i18n::tr("It isn't a program Limoniter knows how to run.").to_string()),
                Err(problem) => Err(problem),
            };
            self.active = was;
            let bytes = self.docs[index].path.as_ref().filter(|p| p.is_file()).and_then(|p| std::fs::read(p).ok()).map(Arc::new);
            return Facts { carried: carried.clone(), run, size, is_file: true, bytes };
        }
        // A file out of a disk image.
        if let Some(bytes) = &carried.bytes {
            let run = Runnable::from_file(&carried.name, bytes.to_vec()).ok_or_else(|| crate::i18n::tf!("{} isn't a program or disk Limoniter knows how to run.", carried.name));
            return Facts { carried: carried.clone(), run, size: bytes.len() as u64, is_file: true, bytes: Some(bytes.clone()) };
        }
        let Some(path) = &carried.path else { return none(String::new()) };
        let Ok(meta) = std::fs::metadata(path) else { return none(crate::i18n::tf!("{} can't be read.", carried.name)) };
        if !meta.is_file() {
            return Facts { is_file: false, ..none(String::new()) };
        }
        if meta.len() >= mp::LARGEST {
            return Facts { size: meta.len(), ..none(String::new()) };
        }
        let Ok(bytes) = std::fs::read(path) else { return none(crate::i18n::tf!("{} can't be read.", carried.name)) };
        let run = Runnable::from_file(&carried.name, bytes.clone())
            // A list of disks or a ZIP of them runs as the set, from its first disk.
            .or_else(|| crate::disk_sets::first_disk(path))
            .ok_or_else(|| crate::i18n::tf!("{} isn't a program or disk Limoniter knows how to run.", carried.name));
        Facts { carried: carried.clone(), run, size: meta.len(), is_file: true, bytes: Some(Arc::new(bytes)) }
    }

    /// A machine as the carried file sees it.
    fn machines_spot(&self, row: &Row) -> Option<Spot> {
        let facts = self.machines_panel.facts.as_ref()?;
        let suits = |target: Option<Target>, machine: &str| match (&facts.run, target) {
            (Ok(run), Some(target)) => self.suits(target, run),
            (Ok(_), None) => Err(crate::i18n::tf!("{machine} can't run programs from here.")),
            (Err(why), _) => Err(why.clone()),
        };
        let disk = facts.run.as_ref().is_ok_and(|run| run.format.medium() == Some("disk"));
        Some(match row {
            Row::Running(target, started) => {
                let session = self.running.sessions.iter().find(|s| &s.target == target && s.started == *started)?;
                let mut spot = Spot { machine: target.clone(), runs: suits(self.target_named(target), target), disk, running: true, drives: Vec::new(), hard_disk: HardDisk::None, folder: String::new() };
                match &session.kind {
                    SessionKind::Retro { machine, .. } => {
                        if let Some(disks) = &machine.disks {
                            spot.drives = (0..disks.drives.len()).map(|d| mp::Drive { label: crate::disk_sets::drive_label(&disks.kind, d), holds: disks.drives[d].and_then(|n| disks.disks.get(n)).map(|disk| disk.name.clone()) }).collect();
                        } else if machine.saved.is_some() {
                            spot.drives = vec![mp::Drive { label: crate::i18n::tr("drive A").into(), holds: None }];
                        }
                        if let Some(active) = &machine.saved {
                            spot.hard_disk = HardDisk::Busy;
                            spot.machine = active.name.clone();
                        }
                    }
                    SessionKind::Pc { machine, .. } => {
                        spot.drives = machine.floppy_labels().into_iter().map(|(label, holds)| mp::Drive { label, holds }).collect();
                        if machine.is_saved() {
                            spot.hard_disk = HardDisk::Busy;
                        }
                    }
                    SessionKind::Amiga { machine, .. } => {
                        spot.drives = machine.floppy_labels().into_iter().map(|(label, holds)| mp::Drive { label, holds }).collect();
                        if machine.is_saved() {
                            spot.hard_disk = HardDisk::Busy;
                        }
                    }
                    SessionKind::Mac { saved, .. } => {
                        spot.drives = vec![mp::Drive { label: crate::i18n::tr("an empty drive").into(), holds: None }];
                        if let Some(saved) = saved {
                            spot.machine = saved.name.clone();
                            spot.hard_disk = HardDisk::Busy;
                        }
                    }
                    _ => {}
                }
                spot
            }
            Row::Saved(name) => {
                let saved = self.machines_panel.saved.iter().find(|s| &s.name == name)?;
                let target = match saved.kind.as_str() {
                    "pc" => Some(Target::Pc),
                    "amiga" if crate::machine_settings::is_built_in(saved) => Some(Target::Amiga),
                    "amiga" => Some(Target::Retro(Machine::Amiga)),
                    "mac" => Some(Target::Mac),
                    _ => None,
                };
                let busy = crate::machine_store::lock_is_held(&saved.folder);
                let hard_disk = if saved.disk_paths().is_empty() {
                    HardDisk::None
                } else if busy {
                    HardDisk::Busy
                } else {
                    HardDisk::Free
                };
                let runs = if busy { Err(crate::i18n::tf!("{name} is running already: drop it on it under Running now.")) } else { suits(target, name) };
                Spot { machine: name.clone(), runs, disk, running: busy, drives: Vec::new(), hard_disk, folder: saved.setting("drop-folder").unwrap_or(crate::hd_copy::DEFAULT_FOLDER).to_string() }
            }
            Row::BuiltIn(n) => {
                let b = built_ins().into_iter().nth(*n)?;
                let name = self.target_name(b.target);
                Spot { runs: suits(Some(b.target), &name), machine: name, disk, running: false, drives: Vec::new(), hard_disk: HardDisk::None, folder: String::new() }
            }
        })
    }

    /// What a machine says while the carried file is over the panel: whether it takes it, and the words.
    fn machines_hover(&self, row: &Row, carried: &Carried) -> (bool, String) {
        let (Some(spot), Some(facts)) = (self.machines_spot(row), self.machines_panel.facts.as_ref()) else {
            return (false, String::new());
        };
        let decided = mp::decide(&spot, facts.is_file, facts.size);
        (decided.is_ok(), mp::hover_words(&decided, &spot, &carried.name))
    }

    /// Files from another program let go over the window: those over a machine in the panel go to it. True if they did.
    pub(super) fn drop_on_machines_panel(&mut self, ctx: &Context, dropped: &[PathBuf]) -> bool {
        if dropped.is_empty() || !self.machines_panel.open {
            return false;
        }
        let Some(at) = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos())) else { return false };
        let Some(row) = self.machines_panel.rows.iter().find(|(rect, _)| rect.contains(at)).map(|(_, row)| row.clone()) else { return false };
        for path in dropped {
            self.machines_drop(row.clone(), Carried::file(path.clone()));
        }
        true
    }

    /// A file let go over a machine: done at once if there's one thing to do, a choice asked if there are several, or
    /// why not said.
    pub(super) fn machines_drop(&mut self, row: Row, carried: Carried) {
        if !self.machines_panel.facts.as_ref().is_some_and(|f| f.carried.same(&carried)) {
            let facts = self.machines_facts(&carried);
            self.machines_panel.facts = Some(facts);
        }
        let Some(spot) = self.machines_spot(&row) else { return };
        let Some(facts) = self.machines_panel.facts.as_ref() else { return };
        match mp::decide(&spot, facts.is_file, facts.size) {
            Ok(choices) if choices.len() == 1 => self.machines_do(&row, &carried, &spot, choices[0]),
            Ok(choices) => self.machines_panel.asking = Some(Asking { row, carried, spot, choices }),
            Err(why) => self.machines_panel.note = Some(why),
        }
    }

    /// The box offering a dropped file's choices.
    fn machines_asking(&mut self, ctx: &Context) {
        let Some(asking) = self.machines_panel.asking.take() else { return };
        let mut picked = None;
        let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        crate::fit::Dialog::new(crate::i18n::tf!("{} on {}", asking.carried.name, asking.spot.machine)).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(420.0);
                ui.label(crate::i18n::tr("What should be done with it?"));
                ui.add_space(4.0);
                for choice in &asking.choices {
                    if ui.button(mp::words(*choice, &asking.spot, &asking.carried.name)).clicked() {
                        picked = Some(*choice);
                    }
                }
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                cancel |= ui.button(crate::i18n::tr("Cancel")).clicked();
            }
        });
        match picked {
            Some(choice) => self.machines_do(&asking.row, &asking.carried, &asking.spot, choice),
            None if !cancel => self.machines_panel.asking = Some(asking),
            None => {}
        }
    }

    /// The carried file's name beside the pointer, so it's plain what's being dragged.
    fn machines_carried_label(&mut self, ctx: &Context) {
        if !self.machines_panel.open {
            return;
        }
        let Some(name) = egui::DragAndDrop::payload::<Carried>(ctx).map(|c| c.name.clone()) else { return };
        let Some(at) = ctx.input(|i| i.pointer.latest_pos()) else { return };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("machines-carried")));
        let galley = painter.layout_no_wrap(format!("\u{1F5CE} {name}"), egui::FontId::proportional(13.0), theme::text());
        let rect = egui::Rect::from_min_size(at + egui::vec2(14.0, 10.0), galley.size() + egui::vec2(10.0, 6.0));
        painter.rect_filled(rect, 4.0, theme::field());
        painter.galley(rect.min + egui::vec2(5.0, 3.0), galley, theme::text());
    }

    /// Makes the document a run belongs to the one in front: the tab dragged, or the file opened; a file from a disk
    /// image's list runs from the image in front, as it does with F9.
    fn machines_front_for(&mut self, carried: &Carried) -> bool {
        if let Some(index) = carried.doc.and_then(|id| self.docs.iter().position(|d| d.id == id)) {
            self.active = index;
            return true;
        }
        match &carried.path {
            Some(path) => self.open_path(path),
            None => !self.no_file(),
        }
    }

    /// The carried file as a file on disk, for what takes a path: itself, or its bytes written to a scratch file.
    fn machines_file_of(&self, carried: &Carried) -> Result<PathBuf, String> {
        if let Some(path) = carried.path.as_ref().filter(|p| p.is_file()) {
            return Ok(path.clone());
        }
        let bytes = self.machines_panel.facts.as_ref().and_then(|f| f.bytes.clone()).ok_or_else(|| crate::i18n::tr("The file couldn't be read.").to_string())?;
        let dir = std::env::temp_dir().join(format!("limoniter-dropped-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(mp::disk_name(&carried.name));
        std::fs::write(&path, bytes.as_slice()).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Does what was chosen for a dropped file.
    fn machines_do(&mut self, row: &Row, carried: &Carried, spot: &Spot, choice: Choice) {
        let outcome = self.machines_do_inner(row, carried, choice);
        self.machines_panel.note = Some(match outcome {
            Ok(said) => said.unwrap_or_else(|| mp::words(choice, spot, &carried.name)),
            Err(problem) => problem,
        });
    }

    fn machines_do_inner(&mut self, row: &Row, carried: &Carried, choice: Choice) -> Result<Option<String>, String> {
        let run = self.machines_panel.facts.as_ref().map(|f| f.run.clone());
        match choice {
            Choice::Copy => {
                let Row::Saved(name) = row else { return Err(crate::i18n::tr("Only a saved machine has a hard disk to copy onto.").into()) };
                let saved = Store::standard().ok_or_else(|| crate::i18n::tr("There's nowhere machines are kept.").to_string())?.get(name)?;
                if crate::machine_store::lock_is_held(&saved.folder) {
                    return Err(crate::i18n::tf!("{name} is running with its hard disk open: stop it first, then drop the file to copy it on."));
                }
                let disk = saved.disk_paths().into_iter().next().ok_or_else(|| crate::i18n::tf!("{name} has no hard disk."))?;
                let bytes = self.machines_panel.facts.as_ref().and_then(|f| f.bytes.clone()).ok_or_else(|| crate::i18n::tr("The file couldn't be read.").to_string())?;
                let folder = saved.setting("drop-folder").unwrap_or(crate::hd_copy::DEFAULT_FOLDER).to_string();
                let at = crate::hd_copy::copy_onto(&disk, &folder, &mp::disk_name(&carried.name), &bytes)?;
                Ok(Some(crate::i18n::tf!("Copied {} onto {name}'s hard disk as {at}.", carried.name)))
            }
            Choice::Drive(drive) => {
                let Row::Running(target, started) = row else { return Err(String::new()) };
                let index = self.running.sessions.iter().position(|s| &s.target == target && s.started == *started).ok_or_else(|| crate::i18n::tf!("{target} has stopped."))?;
                let path = self.machines_file_of(carried)?;
                let doc = session_doc(&self.running.sessions[index]);
                let (mac, drive_a) = match &mut self.running.sessions[index].kind {
                    SessionKind::Retro { machine, .. } if machine.disks.is_some() => {
                        machine.dropped = Some((drive, path.clone()));
                        (false, false)
                    }
                    SessionKind::Retro { .. } => (false, true),
                    SessionKind::Pc { machine, .. } => {
                        machine.insert(drive, &carried.name, std::fs::read(&path).map_err(|e| e.to_string())?)?;
                        (false, false)
                    }
                    SessionKind::Amiga { machine, .. } => {
                        machine.insert(drive, &carried.name, std::fs::read(&path).map_err(|e| e.to_string())?)?;
                        (false, false)
                    }
                    SessionKind::Mac { .. } => (true, false),
                    _ => return Err(crate::i18n::tr("Its drives can't be changed from here.").into()),
                };
                if mac {
                    self.mac_take_files(index, &[path]);
                } else if drive_a {
                    self.drive_a_change(index, &path);
                }
                self.machines_panel.shown = doc.or(self.machines_panel.shown);
                Ok(None)
            }
            Choice::Run | Choice::StartWith => {
                let run = run.ok_or_else(String::new)??;
                match row {
                    Row::Running(target, started) => {
                        let target = self.target_named(target).ok_or_else(|| crate::i18n::tf!("{target} can't be found."))?;
                        // In place of what it's running: it's switched off first.
                        let name = self.target_name(target);
                        if let Some(index) = self.running.sessions.iter().position(|s| s.target == name && s.started == *started)
                            && !self.machines_stop(index)
                        {
                            return Ok(Some(String::new()));
                        }
                        if !self.machines_front_for(carried) {
                            return Err(crate::i18n::tf!("{} couldn't be opened.", carried.name));
                        }
                        self.run_on(target, run);
                    }
                    Row::Saved(name) => {
                        let saved = Store::standard().ok_or_else(String::new)?.get(name)?;
                        if !self.machines_front_for(carried) {
                            return Err(crate::i18n::tf!("{} couldn't be opened.", carried.name));
                        }
                        match saved.kind.as_str() {
                            "pc" => self.run_pc_with(run, Some(saved))?,
                            "mac" => self.run_mac_with(run, Some(saved))?,
                            _ => self.run_in_window_with(Machine::Amiga, run, Some(saved))?,
                        }
                    }
                    Row::BuiltIn(n) => {
                        let target = built_ins().into_iter().nth(*n).ok_or_else(String::new)?.target;
                        if !self.machines_front_for(carried) {
                            return Err(crate::i18n::tf!("{} couldn't be opened.", carried.name));
                        }
                        self.machines_run_fresh(target, run)?;
                    }
                }
                self.machines_show_front();
                Ok(None)
            }
        }
    }

    /// The machine just started for the document in front is shown in the panel.
    fn machines_show_front(&mut self) {
        let id = self.docs.get(self.active).map(|d| d.id);
        if id.is_some_and(|id| self.machine_docs().contains(&id)) {
            self.machines_panel.shown = id;
        }
    }

    /// Switches a session off, asking first for a Mac with unsaved disks. False if it stays on.
    fn machines_stop(&mut self, index: usize) -> bool {
        let Some(key) = self.running.sessions.get(index).map(run_host_key) else { return false };
        if !self.macs_can_go(|s| run_host_key(s) == key) {
            return false;
        }
        let mut session = self.running.sessions.remove(index);
        if let SessionKind::App { child: Some(child), .. } = &mut session.kind {
            let _ = child.kill();
            let _ = child.wait();
        }
        true
    }

    /// A button pressed on a machine's row.
    fn machines_act(&mut self, row: Row, what: &str) {
        match (row, what) {
            (Row::Running(target, started), "stop") => {
                if let Some(index) = self.running.sessions.iter().position(|s| s.target == target && s.started == started) {
                    self.machines_stop(index);
                }
            }
            (Row::Running(target, started), "show") => {
                self.machines_panel.shown = self.running.sessions.iter().find(|s| s.target == target && s.started == started).and_then(session_doc);
            }
            (Row::Saved(name), "settings") => self.machines_screenshot_step(&name),
            (Row::Saved(name), "folder") => {
                let now = self.machines_panel.saved.iter().find(|s| s.name == name).and_then(|s| s.setting("drop-folder").map(str::to_string)).unwrap_or_else(|| crate::hd_copy::DEFAULT_FOLDER.to_string());
                self.machines_panel.folder_edit = Some((name, now));
            }
            (Row::Saved(name), "start") => {
                if let Err(problem) = self.machines_start_saved(&name) {
                    self.machines_panel.note = Some(problem);
                }
            }
            (Row::BuiltIn(n), "settings") => {
                if built_ins().get(n).is_some_and(|b| b.target == Target::Retro(Machine::Amiga)) {
                    self.open_amiga_setup();
                } else {
                    self.open_devices_box();
                }
            }
            (Row::BuiltIn(n), "start") => {
                if let Err(problem) = self.machines_start_built_in(n) {
                    self.machines_panel.note = Some(problem);
                }
            }
            _ => {}
        }
    }

    /// Keeps the folder a saved machine's dropped files are copied into ("" for the top of its disk).
    fn machines_set_folder(&mut self, name: &str, folder: &str) {
        let result = Store::standard().ok_or_else(String::new).and_then(|store| store.get(name)).and_then(|mut saved| {
            saved.set_setting("drop-folder", folder);
            saved.save()
        });
        if let Err(problem) = result {
            self.machines_panel.note = Some(problem);
        }
        self.machines_panel.saved_read = None;
    }

    /// A tab for a machine started with nothing, named after it, for its session to belong to.
    fn machines_tab(&mut self, name: &str) {
        if self.no_file() || self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        let mut doc = Document::new(name.to_string());
        doc.text.read_only = true;
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
    }

    /// Start, on a built-in machine: a fresh one, at its BASIC or as it starts with nothing in it.
    fn machines_start_built_in(&mut self, n: usize) -> Result<(), String> {
        let b = built_ins().into_iter().nth(n).ok_or_else(String::new)?;
        let name = self.target_name(b.target);
        let run = match b.fresh {
            Fresh::MacTab => {
                self.open_mac_tab();
                self.machines_show_front();
                return Ok(());
            }
            Fresh::Nothing => return Err(crate::i18n::tf!("{name} needs a cartridge: drop one on it.")),
            Fresh::Listing(basic) => Runnable::from_listing::<&str>(&[], basic, "machine")?,
            Fresh::Pc => match crate::pc_roms::chosen().dos_disk.and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) {
                Some((path, bytes)) => Runnable { machine: Machine::Pc, format: crate::running::Format::Img, name: path.file_name().map_or_else(|| "DOS.IMG".into(), |n| n.to_string_lossy().into_owned()), bytes: Arc::new(bytes) },
                None => pc_hello(),
            },
            Fresh::Amiga => Runnable { machine: Machine::Amiga, format: crate::running::Format::Adf, name: "Empty.adf".into(), bytes: Arc::new(crate::media::write::Blank::AmigaDd.make("Empty")) },
        };
        self.machines_tab(&name);
        self.machines_run_fresh(b.target, run)?;
        self.machines_show_front();
        Ok(())
    }

    /// Runs on a built-in machine's row: the PC and the Amiga as fresh systems (the saved ones have rows of their own,
    /// so F9's question isn't asked), anything else as Run on runs it.
    fn machines_run_fresh(&mut self, target: Target, run: Runnable) -> Result<(), String> {
        match target {
            Target::Pc => self.run_pc_with(run, None),
            Target::Mac => self.run_mac_with(run, None),
            Target::Retro(machine) => self.run_in_window_with(machine, run, None),
            _ => {
                self.run_on(target, run);
                Ok(())
            }
        }
    }

    /// Start, on a saved machine: with its first floppy, or as a fresh one of its kind starts, with its hard disks.
    fn machines_start_saved(&mut self, name: &str) -> Result<(), String> {
        let saved = Store::standard().ok_or_else(String::new)?.get(name)?;
        if saved.kind == "mac" {
            self.open_saved_mac(saved)?;
            self.machines_show_front();
            return Ok(());
        }
        let floppy = saved.floppy_paths().into_iter().find(|p| p.is_file());
        let run = match &floppy {
            Some(path) => {
                let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", path.display()))?;
                Runnable::from_file(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), bytes).ok_or_else(|| crate::i18n::tf!("{} isn't a floppy Limoniter knows.", path.display()))?
            }
            None if saved.kind == "pc" => match crate::pc_roms::chosen().dos_disk.and_then(|p| std::fs::read(&p).ok()) {
                Some(bytes) => Runnable { machine: Machine::Pc, format: crate::running::Format::Img, name: "DOS.IMG".into(), bytes: Arc::new(bytes) },
                None => pc_hello(),
            },
            // A built-in one starts from its hard disk or the Workbench in its ROM, with nothing in its drive.
            None if crate::machine_settings::is_built_in(&saved) => Runnable { machine: Machine::Amiga, format: crate::running::Format::Adf, name: name.into(), bytes: Arc::default() },
            None => Runnable { machine: Machine::Amiga, format: crate::running::Format::Adf, name: "Empty.adf".into(), bytes: Arc::new(crate::media::write::Blank::AmigaDd.make("Empty")) },
        };
        self.machines_tab(name);
        match saved.kind.as_str() {
            "pc" => self.run_pc_with(run, Some(saved))?,
            _ => self.run_in_window_with(Machine::Amiga, run, Some(saved))?,
        }
        self.machines_show_front();
        Ok(())
    }
}

/// A session's lasting identity: its target and when it started.
fn run_host_key(session: &Session) -> (String, Instant) {
    (session.target.clone(), session.started)
}

/// A machine's row: its name, a line about it, its buttons, and while a file is held over it, a light and words saying
/// what letting go will do (or why it can't). Gives the row's place and the button pressed.
fn machine_row(ui: &mut Ui, name: &str, about: &str, chosen: bool, hover: Option<&(bool, String)>, buttons: impl FnOnce(&mut Ui) -> Option<&'static str>) -> (egui::Rect, Option<&'static str>) {
    let mut asked = None;
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 4)).corner_radius(4.0).fill(if chosen { theme::selected() } else { egui::Color32::TRANSPARENT });
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| asked = buttons(ui));
        });
        ui.add(egui::Label::new(RichText::new(about).color(theme::text_dim()).size(12.0)).wrap());
    });
    let rect = shown.response.rect;
    // Lit while a file is over it: green-ish if it takes it, dim if not, with the words.
    if let Some((takes, words)) = hover
        && ui.ctx().input(|i| i.pointer.latest_pos()).is_some_and(|at| rect.contains(at))
    {
        let colour = if *takes { theme::accent() } else { theme::text_faint() };
        ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(2.0, colour), egui::StrokeKind::Inside);
        ui.add(egui::Label::new(RichText::new(words).color(colour).size(12.0)).wrap());
    }
    (rect, asked)
}

#[cfg(test)]
#[path = "machines_panel_host_tests.rs"]
mod tests;

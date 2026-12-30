//! The window's side of saved machines (see `machine_store`): Retro, Machines (make, open, copy, put back, rename and
//! delete them, add hard disks), the box F9 asks in when a machine with a saved one could be run, and a machine's lock
//! while it runs. The Drive A button is in the machine's panel (`retro_host`), which asks this module for its list.

use super::{Limoniter, theme};
use crate::hard_disk::{self, PcDisk};
use crate::machine_choice::{self, Choice};
use crate::machine_settings::MachineSettings;
use crate::machine_store::{self, Lock, Saved, Store};
use crate::running::{Machine, Runnable};
use eframe::egui::{self, Button, Context, Key, RichText};
use std::path::{Path, PathBuf};

/// A saved machine a window is running: its lock, held until the machine is switched off, and what's been done to it.
pub(super) struct Active {
    /// The machine's name, for what's said about it.
    #[allow(dead_code)]
    pub name: String,
    pub lock: Lock,
    /// How many floppies have been put in drive A since it started, for naming their copies.
    pub swaps: u32,
}

/// The sizes of the drives Apple sold, which a new one is one of.
const MAC_SIZES: [u32; 3] = [20, 40, 80];

/// What the person is making: a hard disk for a machine.
#[derive(Clone)]
struct DiskForm {
    kind: &'static str,
    size: usize,
    pc: PcDisk,
    rdb: bool,
    /// An Amiga disk's partition comes formatted, with this name.
    formatted: bool,
    volume: String,
    label: String,
    /// One the person has already, to be copied in, rather than a new one; and whether to ask for it now.
    have: bool,
    from: Option<PathBuf>,
    choose: bool,
}

impl DiskForm {
    fn new(kind: &'static str) -> DiskForm {
        DiskForm { kind, size: 3, pc: PcDisk::Dos331, rdb: true, formatted: true, volume: String::new(), label: String::new(), have: false, from: None, choose: false }
    }

    fn sizes(&self) -> &'static [u32] {
        match self.kind {
            "pc" => &hard_disk::PC_SIZES,
            "mac" => &MAC_SIZES,
            _ => &hard_disk::AMIGA_SIZES,
        }
    }

    fn megabytes(&self) -> u32 {
        self.sizes()[self.size.min(self.sizes().len() - 1)]
    }

    /// A kind of disk that suits the size: the one chosen, or the nearest that takes it.
    fn settle(&mut self) {
        if self.kind == "pc" && !self.pc.takes(self.megabytes()) {
            self.pc = PcDisk::ALL.iter().copied().rev().find(|k| k.takes(self.megabytes())).unwrap_or(PcDisk::Blank);
        }
    }

    fn make(&self, path: &Path) -> Result<(), String> {
        if self.kind == "pc" {
            hard_disk::make_pc(path, self.megabytes(), self.pc, &self.label)
        } else if self.kind == "mac" {
            let blocks = crate::mac_machine::hard_disk::SIZES[self.size.min(MAC_SIZES.len() - 1)];
            if self.formatted {
                crate::mac_drive::make(path, blocks, if self.volume.trim().is_empty() { "Hard Disk" } else { &self.volume })
            } else {
                hard_disk::make_blank(path, u64::from(blocks) * 512)
            }
        } else if self.rdb && self.formatted && self.megabytes() <= hard_disk::MOST_FORMATTED_AMIGA {
            hard_disk::make_formatted_hdf(path, self.megabytes(), &self.label, if self.volume.trim().is_empty() { "Work" } else { &self.volume })
        } else {
            hard_disk::make_hdf(path, self.megabytes(), self.rdb, &self.label)
        }
    }

    /// The box's controls for it.
    fn show(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.have, false, crate::i18n::tr("A new one"));
            if ui.radio_value(&mut self.have, true, crate::i18n::tr("One I have")).on_hover_text(crate::i18n::tr("A hard disk image from an emulator or a real disk")).clicked() && self.from.is_none() {
                self.choose = true;
            }
        });
        if self.have {
            ui.horizontal(|ui| {
                let name = self.from.as_ref().and_then(|p| p.file_name()).map_or_else(|| crate::i18n::tr("none").to_string(), |n| n.to_string_lossy().into_owned());
                ui.label(name);
                self.choose |= ui.button(crate::i18n::tr("Choose\u{2026}")).clicked();
            });
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr("It's copied into the machine's own folder, and the machine writes to the copy. Yours stays as it is.")).color(theme::text_faint()).size(12.0)).wrap());
            return;
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Size"));
            let shown = if self.megabytes() >= 1024 { crate::i18n::tf!("{} GB", self.megabytes() / 1024) } else { crate::i18n::tf!("{} MB", self.megabytes()) };
            egui::ComboBox::from_id_salt(("machine-disk-size", self.kind)).selected_text(shown).show_ui(ui, |ui| {
                for (i, mb) in self.sizes().iter().enumerate() {
                    let words = if *mb >= 1024 { crate::i18n::tf!("{} GB", mb / 1024) } else { crate::i18n::tf!("{mb} MB") };
                    ui.selectable_value(&mut self.size, i, words);
                }
            });
        });
        self.settle();
        if self.kind == "pc" {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Comes"));
                egui::ComboBox::from_id_salt("machine-disk-kind").selected_text(self.pc.name()).width(380.0).show_ui(ui, |ui| {
                    for kind in PcDisk::ALL {
                        if kind.takes(self.megabytes()) {
                            ui.selectable_value(&mut self.pc, kind, kind.name());
                        }
                    }
                });
            });
            ui.add(egui::Label::new(RichText::new(hard_disk::dos_words(self.megabytes())).color(theme::text_faint()).size(12.0)).wrap());
            if self.pc != PcDisk::Blank {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Volume label"));
                    ui.add(egui::TextEdit::singleline(&mut self.label).desired_width(120.0).char_limit(11));
                });
            }
        } else if self.kind == "mac" {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.formatted, crate::i18n::tr("Already formatted")).on_hover_text(crate::i18n::tr("It has Limoniter's own driver and an empty HFS volume, so it's on the Mac's desktop from the start. Without it the disk is blank, for Apple HD SC Setup to initialize."));
                if self.formatted {
                    ui.label(crate::i18n::tr("Volume name"));
                    ui.add(egui::TextEdit::singleline(&mut self.volume).desired_width(120.0).hint_text("Hard Disk").char_limit(27));
                }
            });
            let words = if self.formatted { crate::i18n::tr("Start the Mac from your own System disk, and install the System on the hard disk or drag a System Folder to it: from then on it starts by itself.") } else { crate::i18n::tr("It comes blank. Start the Mac from a System disk with Apple HD SC Setup on it, initialize the hard disk with that, then copy a System Folder to it: from then on it starts by itself.") };
            ui.add(egui::Label::new(RichText::new(words).color(theme::text_faint()).size(12.0)).wrap());
        } else {
            ui.checkbox(&mut self.rdb, crate::i18n::tr("With a partition table (RDB)")).on_hover_text(crate::i18n::tr("The Amiga's own partition table, with one partition for it to format. Without it the file is plain and empty, for HDToolBox or the emulator to set up."));
            if self.rdb {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Drive name"));
                    ui.add(egui::TextEdit::singleline(&mut self.label).desired_width(120.0).hint_text("DH0").char_limit(30));
                });
                if self.megabytes() <= hard_disk::MOST_FORMATTED_AMIGA {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.formatted, crate::i18n::tr("Already formatted")).on_hover_text(crate::i18n::tr("Its partition is formatted with the Fast File System, for Kickstart 2.0 and later. Without it the Amiga's own Format does it, which a Kickstart 1.3 machine needs."));
                        if self.formatted {
                            ui.label(crate::i18n::tr("Volume name"));
                            ui.add(egui::TextEdit::singleline(&mut self.volume).desired_width(120.0).hint_text("Work").char_limit(30));
                        }
                    });
                }
            }
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Workbench is installed on it from your own disks.")).color(theme::text_faint()).size(12.0)).wrap());
        }
    }
}

/// What the box is doing besides listing.
enum Form {
    None,
    New { name: String, kind: usize, description: String, settings: MachineSettings, disk: bool, disk_form: DiskForm },
    Disk(DiskForm),
    Settings(MachineSettings),
    Rename(String),
    Copy(String),
    Delete,
}

pub(super) struct Manager {
    machines: Vec<Saved>,
    selected: Option<String>,
    form: Form,
    note: String,
    /// A person's own disk to be copied in, just asked for.
    take: Option<DiskTaking>,
}

/// A hard disk being copied into a machine's folder. The machine's lock is held, so it isn't started or changed.
struct DiskTaking {
    machine: String,
    file: String,
    copy: crate::disk_take::Taking,
    lock: Lock,
}

impl Manager {
    fn reload(&mut self, store: &Store) {
        self.machines = store.list();
        if self.selected.as_ref().is_none_or(|s| !self.machines.iter().any(|m| &m.name == s)) {
            self.selected = self.machines.first().map(|m| m.name.clone());
        }
    }
}

/// F9's question: which machine to run a program on.
pub(super) struct Asking {
    machine: Machine,
    run: Runnable,
    kind: &'static str,
    project: PathBuf,
    rows: Vec<Choice>,
    picked: usize,
    always: bool,
    /// For the PC built into Limoniter, not the one in a core.
    built_in_pc: bool,
}

#[derive(Default)]
pub(super) struct State {
    manager: Option<Box<Manager>>,
    asking: Option<Box<Asking>>,
    taking: Vec<DiskTaking>,
}

/// What a run on a machine that could be saved is to do.
pub(super) enum Decision {
    Fresh,
    Saved(Box<Saved>),
    /// The box is asking: the run waits for the answer.
    Asking,
}

impl Limoniter {
    /// The folder of the file in front, which stands for the project when F9's "Always use this" is kept.
    fn project_of_active(&self) -> PathBuf {
        self.docs.get(self.active).and_then(|d| d.path.as_ref()).and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default()
    }

    /// What F9 does for a machine's program: a fresh system, a saved machine, or asking first.
    pub(super) fn machine_decision(&mut self, machine: Machine, run: &Runnable) -> Decision {
        let (Some(kind), Some(store)) = (machine_store::kind_of(machine), Store::standard()) else {
            return Decision::Fresh;
        };
        // Only what a machine's disks can hold is a program for a saved machine.
        let mac_floppy = machine == Machine::Mac && crate::mac_machine::Floppy::new(&run.bytes).is_some();
        if !mac_floppy && !matches!(run.format, crate::running::Format::Com | crate::running::Format::Img | crate::running::Format::Adf | crate::running::Format::Hunk) {
            return Decision::Fresh;
        }
        let saved = store.of_kind(kind);
        let project = self.project_of_active();
        match machine_choice::decide(&saved, store.always(&project, kind)) {
            Choice::Fresh => Decision::Fresh,
            Choice::Saved(name) => store.get(&name).map_or(Decision::Fresh, |m| Decision::Saved(Box::new(m))),
            Choice::Ask => {
                let (rows, picked) = machine_choice::rows(&saved);
                self.running.machines.asking = Some(Box::new(Asking { machine, run: run.clone(), kind, project, rows, picked, always: false, built_in_pc: false }));
                Decision::Asking
            }
        }
    }

    /// The question being asked is for the PC built into Limoniter.
    pub(super) fn machine_question_for_built_in_pc(&mut self) {
        if let Some(ask) = self.running.machines.asking.as_mut() {
            ask.built_in_pc = true;
        }
    }

    /// Retro, Machines, New: the box with the form for a new machine open.
    pub(super) fn open_new_machine(&mut self) {
        self.open_machines();
        if let Some(m) = self.running.machines.manager.as_mut() {
            m.form = Form::New { name: String::new(), kind: 0, description: String::new(), settings: MachineSettings::fresh("pc"), disk: true, disk_form: DiskForm::new("pc") };
        }
    }

    /// For a screenshot: the box, with `new` for the form that makes a machine, `amiga N` for the N-th model of Amiga, `have KIND FILE` for one with
    /// a disk the person has (`-` for a new one), or the name of a machine to show.
    pub(super) fn machines_screenshot_step(&mut self, value: &str) {
        if value == "tests" {
            return self.open_pc_tests();
        }
        self.open_machines();
        if value == "new" {
            self.open_new_machine();
        } else if let Some((kind, path)) = value.strip_prefix("have ").and_then(|rest| rest.split_once(' ')) {
            self.open_new_machine();
            if let Some(Manager { form: Form::New { kind: at, settings, disk_form, .. }, .. }) = self.running.machines.manager.as_deref_mut() {
                let kind = machine_store::known_kind(kind);
                let from = (path != "-").then(|| PathBuf::from(path));
                *at = machine_store::KINDS.iter().position(|(k, _)| *k == kind).unwrap_or(0);
                (*settings, *disk_form) = (MachineSettings::fresh(kind), DiskForm { have: from.is_some(), from, ..DiskForm::new(kind) });
            }
        } else if let Some(n) = value.strip_prefix("amiga ").and_then(|n| n.parse().ok()) {
            self.open_new_machine();
            if let Some(Manager { form: Form::New { kind, settings, disk_form, .. }, .. }) = self.running.machines.manager.as_deref_mut() {
                (*kind, *settings, *disk_form) = (1, MachineSettings::Amiga { model: n, accelerator: None }, DiskForm::new("amiga"));
            }
        } else if let Some(m) = self.running.machines.manager.as_mut() {
            m.selected = Some(value.to_string()).filter(|v| m.machines.iter().any(|x| &x.name == v));
        }
    }

    /// Retro, Machines: the box that lists them.
    pub(super) fn open_machines(&mut self) {
        let Some(store) = Store::standard() else {
            return self.message("Machines", crate::i18n::tr("There's nowhere to keep machines: Limoniter's settings folder couldn't be found.").into());
        };
        let mut manager = Manager { machines: Vec::new(), selected: None, form: Form::None, note: String::new(), take: None };
        manager.reload(&store);
        self.running.machines.manager = Some(Box::new(manager));
    }

    /// Keeps the locks of the machines running, and draws the boxes.
    pub(super) fn machine_dialogs(&mut self, ctx: &Context) {
        for session in &mut self.running.sessions {
            match &mut session.kind {
                super::run_host::SessionKind::Retro { machine, .. } => machine.keep_lock(),
                super::run_host::SessionKind::Amiga { machine, .. } => machine.keep_lock(),
                super::run_host::SessionKind::Mac { machine, .. } => machine.keep_lock(),
                _ => {}
            }
        }
        self.finish_taking_disks(ctx);
        self.machine_question(ctx);
        self.hard_disk_question(ctx);
        self.machine_manager(ctx);
    }

    fn machine_question(&mut self, ctx: &Context) {
        let Some(mut ask) = self.running.machines.asking.take() else { return };
        let (mut run, mut cancel) = (false, ctx.input(|i| i.key_pressed(Key::Escape)));
        crate::fit::Dialog::new(crate::i18n::tf!("Run on {}", ask.machine.name())).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(460.0);
                ui.add(egui::Label::new(crate::i18n::tf!("Which {} is {} to run on?", machine_store::kind_name(ask.kind), ask.run.name)).wrap());
                ui.add_space(4.0);
                for (i, choice) in ask.rows.clone().iter().enumerate() {
                    let words = match choice {
                        Choice::Saved(name) => name.clone(),
                        _ => crate::i18n::tr("A fresh system, with no hard disk, that keeps nothing").to_string(),
                    };
                    let words = if ask.machine == Machine::Mac && matches!(choice, Choice::Fresh) { crate::i18n::tr("The Macintosh that isn't saved, as it was last set up").to_string() } else { words };
                    ui.radio_value(&mut ask.picked, i, words);
                }
                ui.add_space(4.0);
                ui.checkbox(&mut ask.always, crate::i18n::tr("Always use this for programs in this folder")).on_hover_text(crate::i18n::tr("F9 won't ask again here. Retro, Machines lets you change your mind by choosing another machine."));
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                ui.horizontal(|ui| {
                    run = ui.add(Button::new(crate::i18n::tr("Run"))).clicked() || ctx.input(|i| i.key_pressed(Key::Enter));
                    cancel |= ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            }
        });
        if run {
            let choice = ask.rows.get(ask.picked).cloned().unwrap_or(Choice::Fresh);
            let store = Store::standard();
            if ask.always
                && let Some(store) = &store
            {
                let name = if let Choice::Saved(n) = &choice { Some(n.as_str()) } else { None };
                if let Err(problem) = store.set_always(&ask.project, ask.kind, Some(name)) {
                    self.message("Run on machine", problem);
                }
            }
            let saved = match (&choice, &store) {
                (Choice::Saved(name), Some(store)) => store.get(name).ok().map(Box::new),
                _ => None,
            };
            let name = ask.run.name.clone();
            let started = if ask.machine == Machine::Mac { self.run_mac_with(ask.run, saved.map(|b| *b)) } else if ask.built_in_pc { self.run_pc_with(ask.run, saved.map(|b| *b)) } else { self.run_in_window_with(ask.machine, ask.run, saved.map(|b| *b)) };
            match started {
                Ok(()) => self.running.note = Some((crate::i18n::tf!("Running {name} on {}", ask.machine.name()), std::time::Instant::now())),
                Err(problem) => self.message("Run on machine", problem),
            }
        } else if !cancel {
            self.running.machines.asking = Some(ask);
        }
    }

    /// Lists the disks that have been copied in on their machines, whether or not the box is still open.
    fn finish_taking_disks(&mut self, ctx: &Context) {
        if self.running.machines.taking.is_empty() {
            return;
        }
        let Some(store) = Store::standard() else { return };
        let mut said = None;
        self.running.machines.taking.retain_mut(|taking| {
            taking.lock.keep();
            let Some(outcome) = taking.copy.poll() else { return true };
            let listed = outcome.and_then(|()| {
                let mut saved = store.get(&taking.machine)?;
                saved.disks.push(taking.file.clone());
                saved.save()
            });
            said = Some(listed.err().unwrap_or_else(|| crate::i18n::tf!("{} has the hard disk now.", taking.machine)));
            false
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        if let Some(words) = said {
            match self.running.machines.manager.as_mut() {
                Some(m) => {
                    m.note = words;
                    m.reload(&store);
                }
                None => self.running.note = Some((words, std::time::Instant::now())),
            }
        }
    }

    fn machine_manager(&mut self, ctx: &Context) {
        let Some(mut m) = self.running.machines.manager.take() else { return };
        let Some(store) = Store::standard() else { return };
        let taking: Vec<(String, String)> = self.running.machines.taking.iter().map(|taking| {
            let (so_far, all) = taking.copy.progress();
            (taking.machine.clone(), crate::i18n::tf!("Copying its hard disk: {} of {} MB", so_far >> 20, all >> 20))
        }).collect();
        let being_copied = |name: &str| taking.iter().find(|(machine, _)| machine == name).map(|(_, words)| words.as_str());
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape)) && matches!(m.form, Form::None);
        let mut open_disk: Option<PathBuf> = None;
        let mut action: Option<Act> = None;
        crate::fit::Dialog::new(crate::i18n::tr("Machines")).collapsible(false).resizable(true).default_width(620.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(680.0);
                ui.add(egui::Label::new(RichText::new(crate::i18n::tr("A saved machine keeps its settings and its disks in a folder of its own. F9 offers a fresh system or one of these.")).color(theme::text_faint()).size(12.0)).wrap());
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_min_width(190.0);
                        ui.set_max_width(190.0);
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            if m.machines.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr("None saved yet.")).color(theme::text_faint()));
                            }
                            for machine in &m.machines {
                                let running = machine_store::lock_is_held(&machine.folder);
                                let label = if running && being_copied(&machine.name).is_none() { crate::i18n::tf!("{} (running)", machine.name) } else { machine.name.clone() };
                                if ui.selectable_label(m.selected.as_deref() == Some(machine.name.as_str()), label).clicked() {
                                    m.selected = Some(machine.name.clone());
                                    m.form = Form::None;
                                }
                            }
                        });
                        if ui.button(crate::i18n::tr("New machine\u{2026}")).clicked() {
                            m.form = Form::New { name: String::new(), kind: 0, description: String::new(), settings: MachineSettings::fresh("pc"), disk: true, disk_form: DiskForm::new("pc") };
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let selected = m.selected.clone().and_then(|s| m.machines.iter().find(|x| x.name == s).cloned());
                        let copying = matches!(m.form, Form::Copy(_));
                        match &mut m.form {
                            Form::New { name, kind, description, settings, disk, disk_form } => {
                                ui.label(RichText::new(crate::i18n::tr("A new machine")).strong());
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("Name"));
                                    ui.add(egui::TextEdit::singleline(name).desired_width(220.0).char_limit(60));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("Kind"));
                                    egui::ComboBox::from_id_salt("machine-kind").selected_text(machine_store::kind_name(machine_store::KINDS[*kind].0)).show_ui(ui, |ui| {
                                        for (i, (k, _)) in machine_store::KINDS.iter().enumerate() {
                                            if ui.selectable_value(kind, i, machine_store::kind_name(k)).clicked() {
                                                *disk_form = DiskForm::new(k);
                                                *settings = MachineSettings::fresh(k);
                                            }
                                        }
                                    });
                                });
                                settings.show(ui);
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("Note"));
                                    ui.add(egui::TextEdit::singleline(description).desired_width(300.0).hint_text(crate::i18n::tr("What it's for (optional)")));
                                });
                                let can = settings.has_hard_disks();
                                if can {
                                    ui.checkbox(disk, crate::i18n::tr("With a hard disk"));
                                }
                                if can && *disk {
                                    ui.indent("new-disk", |ui| disk_form.show(ui));
                                }
                                ui.horizontal(|ui| {
                                    let ready = !can || !*disk || !disk_form.have || disk_form.from.is_some();
                                    if ui.add_enabled(ready, Button::new(crate::i18n::tr("Make it"))).clicked() {
                                        action = Some(Act::Make);
                                    }
                                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                        action = Some(Act::Cancel);
                                    }
                                });
                            }
                            Form::Disk(form) => {
                                ui.label(RichText::new(crate::i18n::tr("Another hard disk")).strong());
                                form.show(ui);
                                ui.horizontal(|ui| {
                                    let ready = !form.have || form.from.is_some();
                                    if ui.add_enabled(ready, Button::new(if form.have { crate::i18n::tr("Copy it in") } else { crate::i18n::tr("Make it") })).clicked() {
                                        action = Some(Act::MakeDisk);
                                    }
                                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                        action = Some(Act::Cancel);
                                    }
                                });
                            }
                            Form::Settings(settings) => {
                                ui.label(RichText::new(crate::i18n::tr("Its settings")).strong());
                                settings.show(ui);
                                ui.add(egui::Label::new(RichText::new(crate::i18n::tr("What's on its disks stays as it is.")).color(theme::text_faint()).size(12.0)).wrap());
                                ui.horizontal(|ui| {
                                    if ui.button(crate::i18n::tr("Save")).clicked() {
                                        action = Some(Act::Settings);
                                    }
                                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                        action = Some(Act::Cancel);
                                    }
                                });
                            }
                            Form::Rename(text) | Form::Copy(text) => {
                                ui.label(if copying { crate::i18n::tr("The copy's name") } else { crate::i18n::tr("The new name") });
                                ui.add(egui::TextEdit::singleline(text).desired_width(240.0).char_limit(60));
                                ui.horizontal(|ui| {
                                    if ui.button(if copying { crate::i18n::tr("Copy") } else { crate::i18n::tr("Rename") }).clicked() {
                                        action = Some(if copying { Act::Copy } else { Act::Rename });
                                    }
                                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                        action = Some(Act::Cancel);
                                    }
                                });
                            }
                            Form::Delete => {
                                let name = selected.as_ref().map(|s| s.name.clone()).unwrap_or_default();
                                ui.add(egui::Label::new(crate::i18n::tf!("Delete {name} and all its disks? This can't be undone.")).wrap());
                                ui.horizontal(|ui| {
                                    if ui.button(crate::i18n::tr("Delete")).clicked() {
                                        action = Some(Act::Delete);
                                    }
                                    if ui.button(crate::i18n::tr("Keep it")).clicked() {
                                        action = Some(Act::Cancel);
                                    }
                                });
                            }
                            Form::None => match &selected {
                                None => {
                                    ui.label(RichText::new(crate::i18n::tr("Choose a machine, or make a new one.")).color(theme::text_faint()));
                                }
                                Some(saved) => {
                                    let running = machine_store::lock_is_held(&saved.folder);
                                    ui.label(RichText::new(saved.name.as_str()).strong());
                                    ui.label(RichText::new(machine_store::kind_name(&saved.kind)).color(theme::text_dim()));
                                    if !saved.description.is_empty() {
                                        ui.label(saved.description.as_str());
                                    }
                                    for (key, value) in &saved.settings {
                                        ui.label(RichText::new(format!("{key}: {value}")).color(theme::text_dim()).size(12.0));
                                    }
                                    if let Some(words) = being_copied(&saved.name) {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label(words);
                                        });
                                    } else if running {
                                        ui.label(RichText::new(crate::i18n::tr("It's running in a window: switch it off to change it.")).color(theme::text()).size(12.5));
                                    }
                                    ui.add_space(4.0);
                                    ui.label(crate::i18n::tr("Hard disks"));
                                    for (i, disk) in saved.disks.iter().enumerate() {
                                        let path = saved.folder.join(disk);
                                        let size = std::fs::metadata(&path).map_or_else(|_| crate::i18n::tr("missing").to_string(), |md| crate::i18n::tf!("{} MB", md.len() / (1024 * 1024)));
                                        ui.horizontal(|ui| {
                                            ui.label(format!("{}: {disk} ({size})", match saved.kind.as_str() {
                                                "pc" => ["C:", "D:"][i.min(1)].to_string(),
                                                "mac" => format!("SCSI {i}"),
                                                _ => format!("DH{i}"),
                                            }));
                                            if ui.add_enabled(!running && path.is_file(), Button::new(crate::i18n::tr("Open")).small()).on_hover_text(crate::i18n::tr("Opens the disk as any image, to copy files in and out while the machine is off")).clicked() {
                                                open_disk = Some(path.clone());
                                            }
                                        });
                                    }
                                    if saved.disks.is_empty() {
                                        ui.label(RichText::new(crate::i18n::tr("None: it runs from floppies only.")).color(theme::text_faint()));
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.add_enabled(!running, Button::new(crate::i18n::tr("Settings\u{2026}"))).on_hover_text(crate::i18n::tr("Its model, and its memory, display and sound cards where it has them")).clicked() {
                                            action = Some(Act::AskSettings);
                                        }
                                        if ui.add_enabled(!running && saved.disks.len() < machine_store::MOST_DISKS && MachineSettings::of(saved).has_hard_disks(), Button::new(crate::i18n::tr("Add a hard disk\u{2026}"))).clicked() {
                                            action = Some(Act::AddDisk);
                                        }
                                        if ui.add_enabled(!running, Button::new(crate::i18n::tr("Copy\u{2026}"))).on_hover_text(crate::i18n::tr("Makes another machine with the same disks, which also keeps this one as it is now")).clicked() {
                                            action = Some(Act::AskCopy);
                                        }
                                        let back = saved.copied_to.clone();
                                        if ui.add_enabled(!running && back.is_some(), Button::new(crate::i18n::tr("Put back as last copied"))).on_hover_text(match &back {
                                            Some(copy) => crate::i18n::tf!("Replaces this machine's settings and disks with those of {copy}, which it was last copied to"),
                                            None => crate::i18n::tr("Copy it first: that's what it's put back to").into(),
                                        }).clicked() {
                                            action = Some(Act::PutBack);
                                        }
                                        if ui.add_enabled(!running, Button::new(crate::i18n::tr("Rename\u{2026}"))).clicked() {
                                            action = Some(Act::AskRename);
                                        }
                                        if ui.add_enabled(!running, Button::new(crate::i18n::tr("Delete\u{2026}"))).clicked() {
                                            action = Some(Act::AskDelete);
                                        }
                                    });
                                }
                            },
                        }
                    });
                });
                if !m.note.is_empty() {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(m.note.as_str()).color(theme::text_dim())).wrap());
                }
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(crate::i18n::tf!("Kept in {}", store.root().display())).color(theme::text_faint()).size(11.5)).wrap());
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                close |= ui.button(crate::i18n::tr("Close")).clicked();
            }
        });
        if let Form::New { disk_form: form, .. } | Form::Disk(form) = &mut m.form
            && std::mem::take(&mut form.choose)
        {
            let picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("A hard disk image"));
            let picker = match form.kind {
                "pc" => picker.add_filter(crate::i18n::tr("PC hard disk"), &["img", "ima", "hdd", "raw", "bin", "vhd"]),
                "mac" => picker.add_filter(crate::i18n::tr("Macintosh hard disk"), &["img", "hda", "dsk", "image", "raw"]),
                _ => picker.add_filter(crate::i18n::tr("Amiga hard disk"), &["hdf", "img", "raw"]),
            };
            if let Some(path) = picker.add_filter(crate::i18n::tr("All files"), &["*"]).pick_file() {
                match crate::disk_take::suits(form.kind, &path) {
                    Ok(()) => {
                        form.from = Some(path);
                        m.note.clear();
                    }
                    Err(why) => m.note = why,
                }
            }
        }
        if let Some(act) = action {
            m.note = apply(&store, &mut m, act).err().unwrap_or_default();
            m.reload(&store);
            self.running.machines.taking.extend(m.take.take());
        }
        if !close {
            self.running.machines.manager = Some(m);
        }
        if let Some(path) = open_disk {
            self.open_path(&path);
        }
    }
}

/// The floppies that can go in drive A (DF0): those among the files open, and in the machine's own folder, its
/// `floppies` folder and the folder of the file in front, each with the words to show for it.
pub(super) fn drive_a_list(saved: &Saved, open_files: &[PathBuf], beside: Option<&Path>) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let mut add = |path: PathBuf, from: String| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let length = std::fs::metadata(&path).map_or(0, |m| m.len());
        if crate::machine_launch::is_floppy_for(&saved.kind, &name, length) && !found.iter().any(|(_, p)| *p == path) {
            found.push((format!("{name}  ({from})"), path));
        }
    };
    for path in open_files {
        add(path.clone(), crate::i18n::tr("open").to_string());
    }
    let mut folders = vec![(saved.folder.clone(), crate::i18n::tr("this machine's folder").to_string()), (saved.folder.join("floppies"), crate::i18n::tr("this machine's floppies").to_string())];
    if let Some(beside) = beside {
        folders.push((beside.to_path_buf(), crate::i18n::tr("beside the file in front").to_string()));
    }
    for (folder, from) in folders {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).take(400).collect();
        files.sort();
        for path in files {
            add(path, from.clone());
        }
    }
    found
}

impl Limoniter {
    /// The paths of the files open, for Drive A's list.
    pub(super) fn open_file_paths(&self) -> Vec<PathBuf> {
        self.docs.iter().filter_map(|d| d.path.clone()).collect()
    }

    /// The folder of the file in front.
    pub(super) fn folder_in_front(&self) -> Option<PathBuf> {
        self.docs.get(self.active).and_then(|d| d.path.as_ref()).and_then(|p| p.parent()).map(Path::to_path_buf)
    }

    /// A floppy chosen for drive A of the machine in session `index`: a copy goes in the run's folder and the helper is
    /// asked to change disks, which it answers (or says it can't) through the panel's replies.
    pub(super) fn drive_a_change(&mut self, index: usize, image: &Path) {
        let Some(super::run_host::Session { kind: super::run_host::SessionKind::Retro { machine, .. }, .. }) = self.running.sessions.get_mut(index) else { return };
        if let Err(problem) = machine.change_floppy(image) {
            self.message("Drive A", problem);
        }
    }

    /// When the helper can't change disks while it runs, the floppy becomes the program and the machine starts again
    /// (its hard disk keeps what was on it). Whether it was done.
    pub(super) fn drive_a_as_program(&mut self, index: usize, image: &Path) -> bool {
        let Some(super::run_host::Session { kind: super::run_host::SessionKind::Retro { machine, run, .. }, .. }) = self.running.sessions.get_mut(index) else { return false };
        let Ok(bytes) = std::fs::read(image) else { return false };
        let format = if machine.machine == Machine::Amiga { crate::running::Format::Adf } else { crate::running::Format::Img };
        let name = image.file_name().map_or_else(|| "floppy".to_string(), |n| n.to_string_lossy().into_owned());
        **run = Runnable { machine: machine.machine, format, name, bytes: std::sync::Arc::new(bytes) };
        true
    }
}

enum Act {
    Make,
    MakeDisk,
    AddDisk,
    AskSettings,
    Settings,
    AskCopy,
    Copy,
    PutBack,
    AskRename,
    Rename,
    AskDelete,
    Delete,
    Cancel,
}

/// Does what a button asked, for the box. A problem is the words to show.
fn apply(store: &Store, m: &mut Manager, act: Act) -> Result<(), String> {
    let selected = m.selected.clone();
    let need = || selected.clone().ok_or_else(|| crate::i18n::tr("Choose a machine first.").to_string());
    match act {
        Act::Cancel => m.form = Form::None,
        Act::Make => {
            let Form::New { name, kind, description, settings, disk, disk_form } = std::mem::replace(&mut m.form, Form::None) else { return Ok(()) };
            let disk = disk && settings.has_hard_disks();
            let kind_key = machine_store::KINDS[kind].0;
            let mut saved = match store.create(&name, kind_key, Vec::new()) {
                Ok(saved) => saved,
                Err(problem) => {
                    m.form = Form::New { name, kind, description, settings, disk, disk_form };
                    return Err(problem);
                }
            };
            saved.description = description;
            settings.write(&mut saved);
            let added = match disk_form.from.as_ref().filter(|_| disk && disk_form.have) {
                Some(from) => saved.save().and_then(|()| take_disk(&saved, from)).map(|taking| m.take = Some(taking)),
                None if disk => add_disk(&mut saved, &disk_form),
                None => Ok(()),
            };
            if let Err(problem) = added {
                let _ = store.delete(&saved.name);
                m.form = Form::New { name, kind, description: saved.description.clone(), settings, disk, disk_form };
                return Err(problem);
            }
            saved.save()?;
            m.selected = Some(saved.name);
        }
        Act::AddDisk => {
            let saved = store.get(&need()?)?;
            m.form = Form::Disk(DiskForm::new(machine_store::known_kind(&saved.kind)));
        }
        Act::MakeDisk => {
            let Form::Disk(form) = std::mem::replace(&mut m.form, Form::None) else { return Ok(()) };
            let mut saved = store.get(&need()?)?;
            if machine_store::lock_is_held(&saved.folder) {
                return Err(crate::i18n::tf!("{} is running in a window: switch it off first.", saved.name));
            }
            if let Some(from) = form.from.as_ref().filter(|_| form.have) {
                match take_disk(&saved, from) {
                    Ok(taking) => m.take = Some(taking),
                    Err(problem) => {
                        m.form = Form::Disk(form);
                        return Err(problem);
                    }
                }
                return Ok(());
            }
            if let Err(problem) = add_disk(&mut saved, &form) {
                m.form = Form::Disk(form);
                return Err(problem);
            }
            saved.save()?;
        }
        Act::AskSettings => m.form = Form::Settings(MachineSettings::of(&store.get(&need()?)?)),
        Act::Settings => {
            let Form::Settings(settings) = &m.form else { return Ok(()) };
            let mut saved = store.get(&need()?)?;
            if machine_store::lock_is_held(&saved.folder) {
                return Err(crate::i18n::tf!("{} is running in a window: switch it off first.", saved.name));
            }
            settings.write(&mut saved);
            saved.save()?;
            m.form = Form::None;
        }
        Act::AskCopy => m.form = Form::Copy(crate::i18n::tf!("{} copy", need()?)),
        Act::Copy => {
            let Form::Copy(to) = &m.form else { return Ok(()) };
            let copy = store.copy(&need()?, to)?;
            m.selected = Some(copy.name);
            m.form = Form::None;
        }
        Act::PutBack => {
            let name = need()?;
            let back = store.put_back(&name)?;
            return Err(crate::i18n::tf!("{} is back as it was when it was copied to {}.", back.name, back.copied_to.unwrap_or_default()));
        }
        Act::AskRename => m.form = Form::Rename(need()?),
        Act::Rename => {
            let Form::Rename(to) = &m.form else { return Ok(()) };
            let renamed = store.rename(&need()?, to)?;
            m.selected = Some(renamed.name);
            m.form = Form::None;
        }
        Act::AskDelete => m.form = Form::Delete,
        Act::Delete => {
            store.delete(&need()?)?;
            m.selected = None;
            m.form = Form::None;
        }
    }
    Ok(())
}

/// Makes a hard disk in a machine's folder and puts it in its description (which the caller saves).
fn add_disk(saved: &mut Saved, form: &DiskForm) -> Result<(), String> {
    let file = free_disk_name(saved)?;
    form.make(&saved.folder.join(&file))?;
    saved.disks.push(file);
    Ok(())
}

/// Starts copying a person's own disk into a machine's folder. It's put in its description once it's all there.
fn take_disk(saved: &Saved, from: &Path) -> Result<DiskTaking, String> {
    let kind = machine_store::known_kind(&saved.kind);
    crate::disk_take::suits(kind, from)?;
    let before = crate::disk_take::before(kind, from)?;
    let file = free_disk_name(saved)?;
    let lock = Lock::acquire(saved)?;
    let copy = crate::disk_take::Taking::start_after(before, from.to_path_buf(), saved.folder.join(&file));
    Ok(DiskTaking { machine: saved.name.clone(), file, copy, lock })
}

/// The name a machine's next hard disk has in its folder, which is made if it isn't there.
fn free_disk_name(saved: &Saved) -> Result<String, String> {
    if saved.disks.len() >= machine_store::MOST_DISKS {
        return Err(crate::i18n::tf!("A machine has at most {} hard disks.", machine_store::MOST_DISKS));
    }
    std::fs::create_dir_all(&saved.folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", saved.folder.display()))?;
    let (stem, ending) = if saved.kind == "amiga" { ("dh", "hdf") } else { ("hd", "img") };
    (0..machine_store::MOST_DISKS).map(|n| format!("{stem}{n}.{ending}")).find(|f| !saved.disks.contains(f) && !saved.folder.join(f).exists()).ok_or_else(|| crate::i18n::tr("A disk's file name is taken already.").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_machine_with_a_disk_is_made_listed_copied_and_deleted_through_the_boxes_actions() {
        let dir = std::env::temp_dir().join(format!("limoniter-mhost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::at(dir.join("machines"));
        let mut m = Manager { machines: Vec::new(), selected: None, form: Form::None, note: String::new(), take: None };
        let mut disk = DiskForm::new("pc");
        disk.size = 1;
        disk.settle();
        m.form = Form::New { name: "Dos box".into(), kind: 0, description: "for DOS 3".into(), settings: MachineSettings::fresh("pc"), disk: true, disk_form: disk };
        apply(&store, &mut m, Act::Make).unwrap();
        m.reload(&store);
        let made = store.get("Dos box").unwrap();
        assert_eq!(made.disks, ["hd0.img"]);
        assert!(made.folder.join("hd0.img").is_file());
        assert_eq!(made.description, "for DOS 3");
        assert_eq!(m.selected.as_deref(), Some("Dos box"));
        // Its settings changed, its disk kept.
        apply(&store, &mut m, Act::AskSettings).unwrap();
        let Form::Settings(MachineSettings::Pc { model, .. }) = &mut m.form else { panic!("the settings are asked for") };
        *model = crate::pc::machine::Model::Pc1640;
        apply(&store, &mut m, Act::Settings).unwrap();
        let changed = store.get("Dos box").unwrap();
        assert_eq!((changed.setting("model"), changed.disks.len()), (Some("pc1640"), 1));
        // A second disk, then no more.
        apply(&store, &mut m, Act::AddDisk).unwrap();
        apply(&store, &mut m, Act::MakeDisk).unwrap();
        assert_eq!(store.get("Dos box").unwrap().disks, ["hd0.img", "hd1.img"]);
        // A name that's taken is refused and the form stays for another try.
        m.form = Form::New { name: "dos box".into(), kind: 0, description: String::new(), settings: MachineSettings::fresh("pc"), disk: false, disk_form: DiskForm::new("pc") };
        assert!(apply(&store, &mut m, Act::Make).is_err());
        assert!(matches!(m.form, Form::New { .. }));
        m.form = Form::None;
        // Copy, rename, delete, as the buttons do.
        apply(&store, &mut m, Act::AskCopy).unwrap();
        apply(&store, &mut m, Act::Copy).unwrap();
        assert!(store.get("Dos box copy").is_ok());
        apply(&store, &mut m, Act::AskRename).unwrap();
        if let Form::Rename(text) = &mut m.form {
            *text = "Copy of it".into();
        }
        apply(&store, &mut m, Act::Rename).unwrap();
        assert!(store.get("Copy of it").is_ok());
        apply(&store, &mut m, Act::AskDelete).unwrap();
        apply(&store, &mut m, Act::Delete).unwrap();
        assert!(store.get("Copy of it").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drive_a_lists_the_floppies_that_fit_the_machine() {
        let dir = std::env::temp_dir().join(format!("limoniter-mhost3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("XT");
        std::fs::create_dir_all(folder.join("floppies")).unwrap();
        std::fs::write(folder.join("floppies").join("dos.img"), vec![0u8; 1_474_560]).unwrap();
        std::fs::write(folder.join("hd0.img"), vec![0u8; 10_000_000]).unwrap();
        std::fs::write(dir.join("elsewhere.img"), vec![0u8; 368_640]).unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        let saved = Saved { name: "XT".into(), kind: "pc".into(), folder, ..Saved::default() };
        let list = drive_a_list(&saved, &[dir.join("elsewhere.img"), dir.join("notes.txt")], Some(&dir));
        let names: Vec<&str> = list.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(names.len(), 2, "{names:?}: the hard disk and the text aren't floppies, and nothing is listed twice");
        assert!(names[0].starts_with("elsewhere.img") && names[1].starts_with("dos.img"), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_amiga_machine_gets_its_model_and_an_hdf() {
        let dir = std::env::temp_dir().join(format!("limoniter-mhost2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::at(dir.join("machines"));
        let mut m = Manager { machines: Vec::new(), selected: None, form: Form::None, note: String::new(), take: None };
        let mut disk = DiskForm::new("amiga");
        disk.size = 0;
        m.form = Form::New { name: "A1200".into(), kind: 1, description: String::new(), settings: MachineSettings::fresh("amiga"), disk: true, disk_form: disk };
        apply(&store, &mut m, Act::Make).unwrap();
        let made = store.get("A1200").unwrap();
        assert_eq!(made.setting("model"), Some("A1200"));
        assert_eq!(made.disks, ["dh0.hdf"]);
        assert_eq!(&std::fs::read(made.folder.join("dh0.hdf")).unwrap()[..4], b"RDSK");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disk_the_person_has_is_copied_in_and_theirs_left_alone() {
        let dir = std::env::temp_dir().join(format!("limoniter-mhost4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (amiga, pc) = (dir.join("Mine.hdf"), dir.join("Dos.img"));
        hard_disk::make_hdf(&amiga, 1, true, "DH0").unwrap();
        hard_disk::make_pc(&pc, 5, PcDisk::Dos2, "").unwrap();
        let store = Store::at(dir.join("machines"));
        let mut m = Manager { machines: Vec::new(), selected: None, form: Form::None, note: String::new(), take: None };
        let mac = dir.join("Mac.hda");
        let mut image = vec![0; 1 << 20];
        image[..2].copy_from_slice(b"ER");
        image[512..514].copy_from_slice(b"PM");
        std::fs::write(&mac, image).unwrap();
        for (n, (kind, mine, other, name)) in [("pc", &pc, &amiga, "hd0.img"), ("amiga", &amiga, &pc, "dh0.hdf"), ("mac", &mac, &pc, "hd0.img")].into_iter().enumerate() {
            let form = |from: &PathBuf| Form::New { name: kind.into(), kind: n, description: String::new(), settings: MachineSettings::fresh(kind), disk: true, disk_form: DiskForm { have: true, from: Some(from.clone()), ..DiskForm::new(machine_store::known_kind(kind)) } };
            m.form = form(other);
            assert!(apply(&store, &mut m, Act::Make).is_err(), "it's the other machine's");
            assert!(store.get(kind).is_err() && matches!(m.form, Form::New { .. }));
            m.form = form(mine);
            apply(&store, &mut m, Act::Make).unwrap();
            let taking = m.take.take().unwrap();
            assert!(machine_store::lock_is_held(&store.get(kind).unwrap().folder), "it can't be started yet");
            let outcome = loop {
                if let Some(outcome) = taking.copy.poll() {
                    break outcome;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            };
            outcome.unwrap();
            assert_eq!(taking.file, name);
            assert!(std::fs::read(store.get(kind).unwrap().folder.join(name)).unwrap() == std::fs::read(mine).unwrap());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

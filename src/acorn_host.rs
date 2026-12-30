//! The window's side of the built-in Acorn machines (the BBC Micro Models A and B, the BBC Master 128, the
//! Electron and the Atom): a panel beside the file a program came from, as the built-in Spectrum and ZX81 have,
//! with the screen (which takes the keyboard when clicked: the PC's keys where the machine's are, F12 its BREAK),
//! restart, BREAK, pause and switch off, the tape's speed, and the debugger for machine code assembled from the
//! file. A machine whose ROMs haven't been chosen asks for them there, a file at a time or a folder at once.
//! Under its title, what programs have saved is saved as files (Save tape, Save disc), the Atom's tape is put in
//! and played by hand, and the BBC's joysticks are given keys (Controls).

use super::run_host::{Session, SessionKind};
use super::*;
use crate::acorn_common::Acorn;
use crate::acorn_roms::{Part, Set};
use crate::running::{Format, Machine, Runnable};
use std::time::{Duration, Instant};

/// Which built-in Acorn machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Model {
    BbcA,
    BbcB,
    Master,
    Electron,
    Atom,
}

impl Model {
    pub(super) const ALL: [Model; 5] = [Model::BbcB, Model::BbcA, Model::Master, Model::Electron, Model::Atom];

    /// The name it goes by as a place to run things.
    pub(super) fn target_name(self) -> &'static str {
        match self {
            Model::BbcB => "Built-in BBC Micro Model B",
            Model::BbcA => "Built-in BBC Micro Model A",
            Model::Master => "Built-in BBC Master",
            Model::Electron => "Built-in Acorn Electron",
            Model::Atom => "Built-in Acorn Atom",
        }
    }

    /// What it's called in the panel's list of machines to switch to.
    pub(super) fn short_name(self) -> &'static str {
        match self {
            Model::BbcB => "BBC Model B",
            Model::BbcA => "BBC Model A",
            Model::Master => "BBC Master 128",
            Model::Electron => "Electron",
            Model::Atom => "Atom",
        }
    }

    /// The models a program can be switched between: every one that takes it, in the usual order.
    pub(super) fn choices_for(run: &Runnable) -> Vec<Model> {
        Model::ALL.into_iter().filter(|m| takes(*m, run).is_ok()).collect()
    }

    /// The model a Run on choice's name is for, the name it had before it said Model B included (in 0.23's previews,
    /// as a machine's usual choice might have been kept).
    pub(super) fn named(name: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.target_name() == name).or_else(|| (name == "Built-in BBC Micro").then_some(Model::BbcB))
    }

    fn set(self) -> Set {
        match self {
            Model::BbcA | Model::BbcB => Set::Bbc,
            Model::Master => Set::Master,
            Model::Electron => Set::Electron,
            Model::Atom => Set::Atom,
        }
    }

    /// The kinds of machine whose programs it runs: the BBCs each other's; the Electron its own and the BBC's
    /// BASIC (from a disc, read by Limoniter, or a tape); the Atom its own.
    pub(super) fn runs(self, machine: Machine) -> bool {
        match self {
            Model::BbcA | Model::BbcB | Model::Master => machine == Machine::Bbc,
            Model::Electron => matches!(machine, Machine::Electron | Machine::Bbc),
            Model::Atom => machine == Machine::Atom,
        }
    }

    /// The joysticks it has, for the control hints: the Model B's and the Master's analogue port (the Model A came
    /// without the converter that reads it, the Electron and the Atom without a port at all).
    pub(super) fn pad(self) -> Option<crate::control_hints::Pad> {
        matches!(self, Model::BbcB | Model::Master).then_some(crate::control_hints::Pad::Bbc)
    }

    /// Whether it has the Tube connector a second processor plugs in to.
    pub(super) fn has_tube_socket(self) -> bool {
        matches!(self, Model::BbcB | Model::Master)
    }

    fn bbc_model(self) -> crate::bbc_machine::Model {
        match self {
            Model::BbcA => crate::bbc_machine::Model::A,
            Model::Master => crate::bbc_machine::Model::Master,
            _ => crate::bbc_machine::Model::B,
        }
    }
}

/// Whether a built-in Acorn machine takes this; if not, why not.
pub(super) fn takes(model: Model, run: &Runnable) -> Result<(), String> {
    let name = model.target_name().trim_start_matches("Built-in ");
    if !model.runs(run.machine) {
        return Err(crate::i18n::tf!("The built-in {name} doesn't run {} programs.", run.machine.name()));
    }
    let formats: &[Format] = match model {
        Model::Atom => &[Format::Atm, Format::Uef],
        // ADFS discs need the Master's ADFS and its 1770 in double density.
        Model::Master => &[Format::Ssd, Format::Dsd, Format::Uef, Format::Adf, Format::Adl, Format::Rom],
        _ => &[Format::Ssd, Format::Dsd, Format::Uef, Format::Rom],
    };
    if !formats.contains(&run.format) {
        return Err(crate::i18n::tf!("The built-in {name} doesn't take .{} files.", run.format.ending()));
    }
    Ok(())
}

/// A machine in the panel: running, or waiting for its ROMs.
pub(super) enum AcornRun {
    Running(Box<dyn Acorn>),
    NeedsRoms,
}

/// A ROM the machine needs, read; the caller has checked none is missing.
fn rom(part: Part) -> Option<Vec<u8>> {
    crate::acorn_roms::rom(part).and_then(Result::ok)
}

/// Whether a disc is one F9 made for the 6502 second processor, from source marked `; machine: bbc tube`.
fn is_tube_program(run: &Runnable) -> bool {
    run.machine == Machine::Bbc && run.format == Format::Ssd && crate::running::is_bbc_tube_disc(&run.bytes)
}

/// Whether the 6502 second processor is to be plugged in for this: the machine takes one (the Model B and the
/// Master), and it's switched on in the panel or the program is made for it.
fn wants_tube(model: Model, run: &Runnable) -> bool {
    model.has_tube_socket() && (crate::acorn_roms::tube_wanted() || is_tube_program(run))
}

/// The second processor's registers and memory, in a section of the debugger's stopped panel: the page of memory shown
/// is chosen by number, kept while the panel is open.
fn second_processor_view(ui: &mut Ui, cpu: &crate::m6502_cpu::Cpu, memory: &[u8]) {
    egui::CollapsingHeader::new(crate::i18n::tr("6502 second processor")).id_salt("acorn-second-processor").default_open(true).show(ui, |ui| {
        let flags: String = [(cpu.n, 'N'), (cpu.v, 'V'), (cpu.d, 'D'), (cpu.i, 'I'), (cpu.z, 'Z'), (cpu.c, 'C')].iter().map(|(on, name)| if *on { *name } else { '-' }).collect();
        ui.label(RichText::new(format!("PC {:04X}  A {:02X}  X {:02X}  Y {:02X}  S {:02X}  {flags}", cpu.pc, cpu.a, cpu.x, cpu.y, cpu.s)).monospace());
        let id = ui.scope_id().with("second-page");
        let mut page: u8 = ui.data_mut(|d| d.get_temp(id)).unwrap_or((cpu.pc >> 8) as u8);
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Page"));
            ui.add(egui::DragValue::new(&mut page).hexadecimal(2, false, true).range(0..=255));
        });
        ui.data_mut(|d| d.insert_temp(id, page));
        ui.label(RichText::new(second_memory_text(memory, page)).monospace().size(11.5));
    });
}

/// A page of the second processor's memory, sixteen bytes to a line, with their addresses.
fn second_memory_text(memory: &[u8], page: u8) -> String {
    let base = usize::from(page) << 8;
    (0..16).map(|row| {
        let at = base + row * 16;
        let bytes: Vec<String> = memory[at..at + 16].iter().map(|b| format!("{b:02X}")).collect();
        format!("{at:04X}  {}", bytes.join(" "))
    }).collect::<Vec<_>>().join("\n")
}

/// What a disc or tape runs on a BBC Micro or Master: with a 1770 DFS, the disc is in the drive and booted (or
/// its program CHAINed or *RUN); without one, Limoniter reads the disc's catalogue and puts the program in
/// memory itself. A tape's first program is CHAINed or *RUN from the tape.
fn load_bbc(bbc: &mut crate::bbc_machine::Bbc, run: &Runnable) -> Result<(), String> {
    use crate::bbc_machine::Load;
    // With a second processor, the program and BASIC run there: only the MOS's own loading puts them in its memory.
    let tube = bbc.has_tube();
    match run.format {
        Format::Ssd | Format::Dsd => {
            let image = crate::bbc_disc::Image::new(run.bytes.to_vec(), run.format == Format::Dsd);
            let file = crate::bbc_disc::what_to_run(&image)?;
            if bbc.has_disc_drive() {
                let option = crate::bbc_disc::catalogue(&image).map_or(0, |(option, _)| option);
                bbc.insert_disc(image);
                if option != 0 {
                    bbc.boot_disc();
                } else {
                    bbc.load = Load::Type(if file.is_basic() { format!("CHAIN \"{}\"\r", file.name) } else { format!("*RUN {}\r", file.name) });
                }
            } else if tube {
                return Err(crate::i18n::tr("With the 6502 second processor on, a disc is loaded by the DFS, which isn't chosen: choose a DFS ROM, or switch the second processor off.").into());
            } else if file.is_basic() {
                bbc.load = Load::Basic(file.bytes);
            } else {
                bbc.load = Load::Code { bytes: file.bytes, load: file.load as u16, exec: file.exec as u16 };
            }
        }
        Format::Uef => {
            let pieces = crate::bbc_tape::read_uef(&run.bytes)?;
            let basic = crate::bbc_tape::first_file(&pieces).is_none_or(|(_, _, exec)| matches!(exec & 0xFFFF, 0x8023 | 0x802B));
            bbc.insert_tape(crate::bbc_tape::Tape::new(pieces));
            let tape = if bbc.has_disc_drive() { "*TAPE\r" } else { "" };
            bbc.load = Load::Type(format!("{tape}{}", if basic { "CHAIN \"\"\r" } else { "*RUN\r" }));
        }
        // An ADFS disc, in the Master's drive: ADFS chosen, then its !BOOT or first program run.
        Format::Adf | Format::Adl => {
            if !bbc.bank_title(13).is_some_and(|t| t.contains("ADFS")) {
                return Err(crate::i18n::tr("The built-in Master needs its ADFS ROM for ADFS discs: MAME's 128K ROM has it, or choose ADFS 1.50 beside the Master's other ROMs.").into());
            }
            let command = crate::bbc_disc::adfs_command(&run.bytes)?;
            bbc.insert_disc(crate::bbc_disc::Image::adfs(run.bytes.to_vec(), run.format == Format::Adl));
            bbc.load = Load::Type(format!("*ADFS\r{command}\r"));
        }
        // A sideways ROM goes in a free slot before the MOS looks for them; *HELP then lists it.
        Format::Rom => {
            bbc.add_sideways_rom(crate::sideways_rom::image(&run.bytes)?)?;
            bbc.load = Load::Type("*HELP\r".into());
        }
        _ => {}
    }
    Ok(())
}

impl AcornRun {
    /// Starts the machine with the program, if its ROMs have been chosen; else it waits for them.
    fn start(model: Model, run: &Runnable, speaker: Option<crate::speaker::Speaker>) -> Result<AcornRun, String> {
        takes(model, run)?;
        if !crate::acorn_roms::missing(model.set()).is_empty() || (wants_tube(model, run) && rom(Part::TubeClient).is_none()) {
            return Ok(AcornRun::NeedsRoms);
        }
        let machine: Box<dyn Acorn> = match model {
            Model::BbcA | Model::BbcB | Model::Master => {
                let roms = if model == Model::Master {
                    crate::bbc_machine::Roms::master(rom(Part::MasterMos).unwrap_or_default(), rom(Part::MasterBasic), rom(Part::MasterTerminal), rom(Part::MasterDfs), rom(Part::MasterAdfs), rom(Part::MasterView))
                } else {
                    // The Model A came without the disc interface, so its discs are read by Limoniter.
                    let dfs = if model == Model::BbcA { None } else { rom(Part::BbcDfs) };
                    crate::bbc_machine::Roms::bbc(rom(Part::BbcMos).unwrap_or_default(), rom(Part::Basic).unwrap_or_default(), dfs)
                };
                let mut bbc = crate::bbc_machine::Bbc::new(model.bbc_model(), &roms, speaker);
                if wants_tube(model, run)
                    && let Some(tube_rom) = rom(Part::TubeClient)
                {
                    bbc.add_tube(&tube_rom)?;
                }
                load_bbc(&mut bbc, run)?;
                Box::new(bbc)
            }
            Model::Electron => {
                let os = rom(Part::ElectronMos).unwrap_or_default();
                let basic = if os.len() == 32768 { None } else { rom(Part::Basic) };
                let mut electron = crate::electron_machine::Electron::new(os, basic, speaker);
                electron.load_run(run)?;
                Box::new(electron)
            }
            Model::Atom => {
                let mut atom = crate::atom_machine::Atom::new(rom(Part::AtomBasic).unwrap_or_default(), rom(Part::AtomKernel), rom(Part::AtomFloat), speaker);
                atom.load_run(run)?;
                Box::new(atom)
            }
        };
        Ok(AcornRun::Running(machine))
    }

    fn running(&mut self) -> Option<&mut Box<dyn Acorn>> {
        match self {
            AcornRun::Running(machine) => Some(machine),
            AcornRun::NeedsRoms => None,
        }
    }

    pub(super) fn heard(&self) -> bool {
        matches!(self, AcornRun::Running(machine) if machine.heard())
    }

    pub(super) fn hush(&self, on: bool) {
        if let AcornRun::Running(machine) = self {
            machine.hush(on);
        }
    }

    /// For the trainer: RAM from 0 to &7FFF, and writing to it.
    pub(super) fn trainer_ram(&self) -> Option<Vec<u8>> {
        match self {
            AcornRun::Running(machine) => Some(machine.memory()[..0x8000].to_vec()),
            AcornRun::NeedsRoms => None,
        }
    }

    pub(super) fn trainer_poke(&mut self, address: u16, bytes: &[u8]) {
        if let Some(machine) = self.running() {
            machine.poke(address, bytes);
        }
    }

    pub(super) fn trainer_block(&mut self, addresses: Vec<u16>) {
        if let Some(machine) = self.running() {
            machine.set_blocked(addresses);
        }
    }

    pub(super) fn console(&mut self) -> Option<(&'static str, Vec<String>)> {
        let machine = self.running()?;
        Some((machine.name(), machine.take_console()))
    }
}

/// What the debugger's buttons ask for.
enum Asked {
    CarryOn,
    Step,
    StepOver,
}

impl Limoniter {
    /// Starts a built-in Acorn machine on this, in place of anything it was running for the same file.
    pub(super) fn run_acorn(&mut self, model: Model, run: Runnable) -> Result<(), String> {
        let machine = AcornRun::start(model, &run, self.speaker())?;
        let doc_id = self.docs[self.active].id;
        self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Acorn { doc_id: d, .. } if d == doc_id));
        self.running.sessions.push(Session { target: model.target_name().into(), machine: run.machine, file: run.name.clone(), kind: SessionKind::Acorn { machine: Box::new(machine), model, doc_id, run: Box::new(run), texture: None, error: None, shown: u64::MAX }, started: Instant::now() });
        Ok(())
    }

    /// The panel for a built-in Acorn machine running a program from the file in front.
    pub(super) fn acorn_panel(&mut self, ui: &mut Ui) {
        let Some(doc_id) = self.docs.get(self.active).map(|doc| doc.id) else {
            return;
        };
        let Some(index) = self.running.sessions.iter().position(|s| matches!(&s.kind, SessionKind::Acorn { doc_id: d, .. } if *d == doc_id)) else {
            return;
        };
        let focus_id = egui::Id::unique("built-in-acorn-screen");
        let (mut stop, mut restart, mut chose_roms, mut break_key, mut get_bios) = (false, false, false, false, false);
        let mut tube_switch: Option<bool> = None;
        let mut switch_to: Option<Model> = None;
        let assembly = self.running.assembled.as_ref().filter(|c| c.doc_id == doc_id).map(|c| c.assembly.clone());
        let doc_index = self.docs.iter().position(|d| d.id == doc_id);
        let mut code = doc_index.and_then(|i| self.docs[i].text.code.take());
        let breakpoints: Vec<u16> = match (&assembly, &code) {
            (Some(assembly), Some(code)) => code.breakpoints.iter().filter_map(|line| assembly.address_of(0, *line)).map(|a| a as u16).collect(),
            _ => Vec::new(),
        };
        let line_texts: std::collections::BTreeMap<usize, String> = match (doc_index, &code) {
            (Some(i), Some(code)) => code.breakpoints.iter().filter(|l| **l < self.docs[i].text.line_count()).map(|l| (*l, self.docs[i].text.line(*l).to_string())).collect(),
            _ => Default::default(),
        };
        let mut asked: Option<Asked> = None;
        let ctx = ui.ctx().clone();
        let choosing = self.choosing_a_control_key();
        let control_keys = self.control_keys.clone();
        let disc_source = self.acorn_disc_source(index);
        let (mut save_tape, mut save_disc, mut insert_tape, mut open_controls) = (false, None::<bool>, false, false);
        let (pad_events, pad_state) = match &self.running.sessions[index].kind {
            SessionKind::Acorn { model, .. } => match model.pad() {
                Some(pad) => (self.pad_events(pad), Some(self.pads.state.clone())),
                None => (Vec::new(), None),
            },
            _ => (Vec::new(), None),
        };
        let session = &mut self.running.sessions[index];
        let title = format!("{}: {}", session.target.trim_start_matches("Built-in "), session.file);
        let SessionKind::Acorn { machine: run_state, texture, error, shown, model, run: program, .. } = &mut session.kind else {
            return;
        };
        let mut model = *model;
        let pad = model.pad();
        let tube_asked = wants_tube(model, program);
        let hint = pad.map(|pad| control_keys.hint(pad));
        // The other machines the program runs on, to switch to from the panel.
        let choices = Model::choices_for(program);
        if let AcornRun::Running(machine) = run_state.as_mut() {
            let debug = machine.debug();
            debug.set_breakpoints(breakpoints);
            if let (Some(assembly), Some(code)) = (&assembly, &mut code) {
                debug.set_conditions(crate::debug_panel::conditions_by_address(code, assembly), Some(std::sync::Arc::new(assembly.symbols.clone())));
                debug.set_hit_rules(crate::debug_panel::hit_rules_by_address(code, assembly));
                let watch = crate::debug_panel::watchpoints_for(code, Some(&assembly.symbols));
                machine.set_watchpoints(watch);
                crate::debug_panel::show_hit_counts(code, assembly, &|a| machine.debug_ref().hit_count(a));
            }
            if error.is_none()
                && let Err(problem) = machine.catch_up()
            {
                *error = Some(problem);
            }
            // The picture, sent again only when there's a new one.
            if *shown != machine.debug_ref().frames || texture.is_none() {
                *shown = machine.debug_ref().frames;
                let (width, height, pixels) = machine.picture();
                if width > 0 && pixels.len() == width * height * 4 {
                    let options = egui::TextureOptions { magnification: egui::TextureFilter::Linear, minification: egui::TextureFilter::Linear, ..egui::TextureOptions::default() };
                    let image = egui::ColorImage::from_rgba_unmultiplied([width, height], pixels);
                    match texture {
                        Some(texture) => texture.set(image, options),
                        None => *texture = Some(ctx.load_texture("built-in-acorn", image, options)),
                    }
                }
            }
        }
        let focused = ctx.memory(|m| m.has_focus(focus_id));
        Panel::right("acorn-panel").default_size(560.0).size_range(240.0..=1400.0).resizable(true).frame(egui::Frame::new().fill(theme::field()).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).color(theme::text_dim()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    stop = crate::access::called(ui.add(Button::new(RichText::new(crate::i18n::tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Switch it off").on_hover_text(crate::i18n::tr("Switch it off")).clicked();
                    crate::full_screen::button(ui);
                    if choices.len() > 1 {
                        let shown = egui::ComboBox::from_id_salt("acorn-model").selected_text(crate::i18n::tr(model.short_name())).show_ui(ui, |ui| {
                            for choice in &choices {
                                if ui.selectable_label(*choice == model, crate::i18n::tr(choice.short_name())).clicked() && *choice != model {
                                    switch_to = Some(*choice);
                                }
                            }
                        });
                        crate::access::named(&shown.response, egui::Role::ComboBox, &crate::i18n::tf!("Machine: {}", crate::i18n::tr(model.short_name())));
                        shown.response.on_hover_text(crate::i18n::tr("The machine it runs on: choosing another switches to it and runs the program again"));
                    }
                    if let AcornRun::Running(machine) = run_state.as_mut() {
                        restart = ui.small_button(crate::i18n::tr("Restart")).on_hover_text(crate::i18n::tr("Switches it off and on, and runs the program again")).clicked();
                        break_key = ui.small_button(crate::i18n::tr("BREAK")).on_hover_text(crate::i18n::tr("Presses its BREAK key (F12 does too while it has the keyboard)")).clicked();
                        let paused = machine.debug_ref().paused;
                        if ui.small_button(crate::i18n::tr(if paused { "Carry on" } else { "Pause" })).clicked() {
                            if paused {
                                asked = Some(Asked::CarryOn);
                            } else {
                                machine.debug().paused = true;
                            }
                        }
                        if machine.has_speaker() {
                            let muted = machine.muted();
                            if ui.small_button(crate::i18n::tr(if muted { "Sound on" } else { "Mute" })).clicked() {
                                machine.set_muted(!muted);
                            }
                        }
                        if machine.has_tape() && machine.tape_can_be_fast() {
                            let fast = machine.tape_fast();
                            if ui.small_button(crate::i18n::tr(if fast { "Tape at its speed" } else { "Tape fast" })).on_hover_text(crate::i18n::tr("Plays the tape at its own speed, as a cassette would, or as fast as the machine takes it")).clicked() {
                                machine.set_tape_fast(!fast);
                            }
                        }
                    }
                });
            });
            ui.separator();
            let AcornRun::Running(machine) = run_state.as_mut() else {
                let set = model.set();
                ui.add(egui::Label::new(RichText::new(set.where_to_get()).color(theme::text_dim())).wrap());
                if let Some(problem) = error.as_ref() {
                    ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::rainbow_mistake())).wrap());
                }
                ui.add_space(6.0);
                if ui.button(crate::i18n::tr("Choose a folder they're in\u{2026}")).on_hover_text(crate::i18n::tr("Looks through the folder, and the folders in it, ZIP archives too, for every ROM Limoniter knows")).clicked()
                    && let Some(folder) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("A folder of Acorn ROMs")).pick_folder()
                {
                    let found = crate::acorn_roms::choose_folder(&folder);
                    if crate::acorn_roms::missing(set).is_empty() {
                        chose_roms = true;
                    } else if found.is_empty() {
                        *error = Some(crate::i18n::tf!("No ROM Limoniter knows is in {}.", folder.display()));
                    }
                }
                if ui.button(crate::i18n::tr("Download them from RetroBIOS\u{2026}")).on_hover_text(crate::i18n::tr("Get BIOS files: downloads the ROMs from RetroBIOS, a collection other people keep, and chooses them")).clicked() {
                    get_bios = true;
                }
                if tube_asked && rom(Part::TubeClient).is_none() {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(crate::i18n::tr("The 6502 second processor is on, but its Tube ROM hasn't been chosen, so the machine can't start with it. Choose the Tube ROM below (the 2K ROM a second processor's reset starts from), or switch the second processor off.")).color(theme::rainbow_mistake())).wrap());
                    if crate::acorn_roms::tube_wanted() && ui.button(crate::i18n::tr("Switch the second processor off")).clicked() {
                        tube_switch = Some(false);
                    }
                }
                let chosen = crate::acorn_roms::chosen();
                for part in set.parts() {
                    let needed = set.needs(*part, &chosen) || (*part == Part::TubeClient && tube_asked);
                    let state = crate::acorn_roms::rom(*part);
                    ui.horizontal_wrapped(|ui| {
                        let (mark, colour) = match (&state, needed) {
                            (Some(Ok(_)), _) => ("\u{2713}", theme::text_dim()),
                            (_, true) => ("\u{2022}", theme::rainbow_mistake()),
                            (_, false) => ("\u{25E6}", theme::text_faint()),
                        };
                        ui.label(RichText::new(mark).color(colour));
                        let optional = if needed { "" } else { crate::i18n::tr(" (if it's to hand)") };
                        ui.label(RichText::new(format!("{}{optional}", part.name())).color(theme::text_dim()));
                        if ui.small_button(crate::i18n::tr("Choose\u{2026}")).clicked()
                            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(part.name()).add_filter(crate::i18n::tr("ROM"), &["rom", "bin", "ic20", "ic21", "ic24", "ic2"]).pick_file()
                        {
                            match crate::acorn_roms::choose_file(*part, &path) {
                                Ok(_) => chose_roms = crate::acorn_roms::missing(set).is_empty(),
                                Err(problem) => *error = Some(problem),
                            }
                        }
                    });
                    if let Some(Err(problem)) = state {
                        ui.add(egui::Label::new(RichText::new(problem).color(theme::rainbow_mistake()).size(12.0)).wrap());
                    }
                }
                return;
            };
            // The 6502 second processor, on the Model B and the Master: switched on or off by starting the machine over.
            if model.has_tube_socket() {
                let mut on = machine.second_cpu().is_some();
                let shown = ui.checkbox(&mut on, crate::i18n::tr("6502 second processor")).on_hover_text(crate::i18n::tr("Plugs a 3 MHz 6502 with 64K into the Tube, as a BBC Micro's second processor: BBC BASIC and programs made for it run there, and the machine starts over. It needs its Tube ROM, which is yours to choose."));
                if shown.changed() {
                    tube_switch = Some(on);
                }
            }
            // The tape and the disc: putting a tape in (the Atom's, by hand), playing it, and saving what programs
            // have written to them; and the joysticks' keys.
            let playing = machine.tape_playing();
            if model == Model::Atom || machine.tape_written() || machine.disc_changed() || pad.is_some() {
                ui.horizontal_wrapped(|ui| {
                    if model == Model::Atom {
                        insert_tape = ui.small_button(crate::i18n::tr("Tape\u{2026}")).on_hover_text(crate::i18n::tr("Puts a tape in its cassette player: a recording of one (a WAV), a UEF or an .atm, played as the Atom's own 300 baud tones")).clicked();
                    }
                    if let Some(playing) = playing
                        && ui.small_button(crate::i18n::tr(if playing { "Stop the tape" } else { "Play the tape" })).on_hover_text(crate::i18n::tr("The Atom has no motor control: play the tape once it's been told to LOAD, as on a real cassette player")).clicked()
                    {
                        machine.play_tape(!playing);
                    }
                    if machine.tape_written() {
                        save_tape = ui.small_button(crate::i18n::tr("Save tape\u{2026}")).on_hover_text(crate::i18n::tr("Saves what programs have saved to its tape as a file")).clicked();
                    }
                    if machine.disc_changed() {
                        match &disc_source {
                            Some(path) => {
                                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                crate::fit::menu_button(ui, crate::i18n::tr("Save disc\u{2026}"), |ui| {
                                    if ui.button(crate::i18n::tf!("Over {name}\u{2026}")).on_hover_text(crate::i18n::tr("Writes the disc as programs have left it over the file it came from, after asking")).clicked() {
                                        save_disc = Some(true);
                                        ui.close();
                                    }
                                    if ui.button(crate::i18n::tr("As a new file\u{2026}")).clicked() {
                                        save_disc = Some(false);
                                        ui.close();
                                    }
                                });
                            }
                            None => {
                                if ui.small_button(crate::i18n::tr("Save disc\u{2026}")).on_hover_text(crate::i18n::tr("Saves the disc as programs have left it, as a new file")).clicked() {
                                    save_disc = Some(false);
                                }
                            }
                        }
                    }
                    if pad.is_some() {
                        open_controls = ui.small_button(crate::i18n::tr("Controls\u{2026}")).on_hover_text(crate::i18n::tr("Which keys are its joysticks, and changing them")).clicked();
                    }
                });
            }
            let room = (ui.available_height() - 60.0).max(120.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let ratio = 1.0 / machine.aspect();
                let width = ui.available_width().min(room / ratio);
                let size = egui::vec2(width, width * ratio);
                let (rect, _) = ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
                    ui.allocate_exact_size(size, egui::Sense::hover())
                }).inner;
                let name = machine.name();
                crate::full_screen::Screen::new(focus_id).show(ui, rect, |ui, rect, _| {
                    let response = ui.interact(rect, focus_id, egui::Sense::click());
                    crate::access::named(&response, egui::Role::Canvas, &crate::i18n::tf!("The {name}'s screen: typing goes to it while it has the keyboard"));
                    ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
                    if let Some(texture) = texture {
                        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    if response.clicked() {
                        response.request_focus();
                    }
                    if let Some(hint) = &hint {
                        control_hints_host::screen_hints(ui, &response, focused, hint);
                    }
                    if focused {
                        crate::full_screen::ring(ui, rect);
                        ui.memory_mut(|m| m.set_focus_lock_filter(focus_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
                    }
                });
                let words = match error.as_ref() {
                    Some(problem) => problem.clone(),
                    None if machine.typing() => crate::i18n::tr("Typing the program in\u{2026}").into(),
                    None if focused && hint.is_some() => crate::i18n::tf!("{} Click the text to type there again.", hint.as_deref().unwrap_or_default()),
                    None if focused => crate::i18n::tf!("The keys are where they are on its keyboard; F12 is BREAK, End is COPY. Click the text to type there again."),
                    None => crate::i18n::tf!("Click the screen to type on the {name}."),
                };
                ui.add(egui::Label::new(RichText::new(words).color(theme::text_faint()).size(12.0)).wrap());
                if let Some(status) = machine.status() {
                    ui.add(egui::Label::new(RichText::new(status).color(theme::text_faint()).size(12.0)).wrap());
                }
                // Stopped at a breakpoint or a step: the registers, memory and buttons, as for the other machines.
                let debug = machine.debug_ref();
                if debug.paused && debug.stopped.is_some() && error.is_none() {
                    let stop = debug.stop_words(machine.cpu(), Vec::new());
                    let memory = machine.memory();
                    let before = debug.memory_before.clone();
                    let action = match code.as_mut() {
                        Some(code) => crate::debug_panel::stopped(ui, &stop, Some(&memory), before.as_deref().map(|m| m.as_slice()), assembly.as_deref(), code),
                        None => crate::debug_panel::stopped(ui, &stop, Some(&memory), None, None, &mut crate::text_buffer::CodeMarks::default()),
                    };
                    if let (Some(second), Some(memory)) = (machine.second_cpu(), machine.second_memory()) {
                        second_processor_view(ui, second, &memory);
                    }
                    match action {
                        Some(crate::debug_panel::Action::CarryOn) => asked = Some(Asked::CarryOn),
                        Some(crate::debug_panel::Action::Step) => asked = Some(Asked::Step),
                        Some(crate::debug_panel::Action::StepOver) => asked = Some(Asked::StepOver),
                        None => {}
                    }
                }
                if let (Some(code), true) = (code.as_mut(), assembly.is_some()) {
                    crate::debug_panel::breakpoints(ui, code, &|line| line_texts.get(&line).cloned().unwrap_or_default(), &crate::debug_panel::Support::writes_only(crate::debug_panel::reads_unseen("6502")));
                }
            });
        });
        let mut stopped_line = None;
        if let AcornRun::Running(machine) = run_state.as_mut() {
            if focused && !choosing {
                let (mut events, modifiers) = ctx.input(|i| (i.events.clone(), i.modifiers));
                events.extend(pad_events);
                // A pad's stick on a joystick's axes moves it as far as the stick's pushed, as a real one would.
                if let (Some(pad), Some(state)) = (pad, &pad_state) {
                    for (stick, second) in [(0, ""), (1, "2")] {
                        for (axis, (less, more)) in [("left", "right"), ("up", "down")].into_iter().enumerate() {
                            let at = control_keys.analogue(state, pad, &format!("{less}{second}"), &format!("{more}{second}")).filter(|at| *at != 0.0);
                            machine.analogue(stick, axis, at);
                        }
                    }
                }
                for event in events {
                    if let egui::Event::Key { key, physical_key, pressed, repeat: false, .. } = event {
                        // A key given to a joystick (see `control_hints`) moves it rather than typing.
                        let key = physical_key.unwrap_or(key);
                        if let Some(control) = pad.and_then(|pad| control_keys.control_for(pad, key)) {
                            machine.joystick(control, pressed);
                            continue;
                        }
                        machine.pc_key(key, pressed);
                    }
                }
                machine.modifiers(modifiers.shift, modifiers.ctrl);
            } else {
                machine.release_all();
            }
            if break_key {
                machine.break_key();
            }
            if let Some(asked) = asked {
                let memory = machine.memory();
                machine.debug().memory_before = Some(std::sync::Arc::new(memory));
                let done = match asked {
                    Asked::CarryOn => {
                        machine.debug().carry_on();
                        Ok(())
                    }
                    Asked::Step => machine.step(),
                    Asked::StepOver => machine.step_over(),
                };
                if let Err(problem) = done {
                    *error = Some(problem);
                }
            }
            let debug = machine.debug_ref();
            stopped_line = match (debug.paused && debug.stopped.is_some(), &assembly) {
                (true, Some(a)) => a.line_at(i64::from(machine.cpu().pc)).filter(|(file, _)| *file == 0).map(|(_, line)| line),
                _ => None,
            };
            if !debug.paused && error.is_none() {
                ctx.request_repaint_after(Duration::from_millis(15));
            }
        }
        if let (Some(i), Some(code)) = (doc_index, code.take()) {
            self.docs[i].text.code = Some(code);
        }
        if let Some(doc) = self.docs.iter_mut().find(|d| d.id == doc_id)
            && let Some(code) = &mut doc.text.code
            && code.stopped != stopped_line
        {
            code.stopped = stopped_line;
            if let Some(line) = stopped_line {
                doc.text.move_caret(line, 0, false);
            }
        }
        if let Some(on) = tube_switch {
            crate::acorn_roms::set_tube_wanted(on);
            restart = true;
        }
        if let Some(new) = switch_to {
            let session = &mut self.running.sessions[index];
            session.target = new.target_name().into();
            if let SessionKind::Acorn { model: kept, .. } = &mut session.kind {
                *kept = new;
            }
            model = new;
            restart = true;
        }
        if restart || chose_roms {
            let SessionKind::Acorn { run, .. } = &self.running.sessions[index].kind else {
                return;
            };
            let run = (**run).clone();
            match AcornRun::start(model, &run, self.speaker()) {
                Ok(fresh) => {
                    if let SessionKind::Acorn { machine, error, shown, .. } = &mut self.running.sessions[index].kind {
                        **machine = fresh;
                        *error = None;
                        *shown = u64::MAX;
                    }
                }
                Err(problem) => self.message("Restart", problem),
            }
        }
        if save_tape {
            self.acorn_save_tape(index);
        }
        if let Some(over) = save_disc {
            self.acorn_save_disc(index, over);
        }
        if insert_tape {
            self.acorn_insert_tape(index);
        }
        if let (true, Some(pad)) = (open_controls, pad) {
            self.control_editor = Some(crate::control_hints::Editor::new(pad));
        }
        if stop {
            self.running.sessions.remove(index);
            self.pending_focus = true;
        }
        if get_bios {
            self.open_bios_get(Some(super::bios_get_host::Focus::Acorn));
        }
    }

    /// The file a built-in Acorn machine's disc came from whole, if it's the one open beside it: where Save disc
    /// can write it back.
    fn acorn_disc_source(&self, index: usize) -> Option<std::path::PathBuf> {
        let SessionKind::Acorn { doc_id, run, .. } = &self.running.sessions.get(index)?.kind else { return None };
        if !matches!(run.format, Format::Ssd | Format::Dsd) {
            return None;
        }
        let path = self.docs.iter().find(|d| d.id == *doc_id)?.path.clone()?;
        (path.file_name()?.to_string_lossy() == run.name).then_some(path)
    }

    fn acorn_machine(&mut self, index: usize) -> Option<&mut Box<dyn Acorn>> {
        match &mut self.running.sessions.get_mut(index)?.kind {
            SessionKind::Acorn { machine, .. } => machine.running(),
            _ => None,
        }
    }

    /// Save tape: what programs saved to the machine's tape, as a UEF (or for the Atom, .atm files too).
    fn acorn_save_tape(&mut self, index: usize) {
        let Some(tape) = self.acorn_machine(index).and_then(|m| m.written_tape()) else {
            self.message("Save tape", crate::i18n::tr("Nothing that reads as a program's file has been saved to the tape yet.").into());
            return;
        };
        let stem = tape_stem(&tape);
        let mut dialog = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the tape"));
        dialog = if tape.files.is_empty() {
            dialog.set_file_name(format!("{stem}.uef")).add_filter(crate::i18n::tr("UEF tape"), &["uef"])
        } else {
            dialog.set_file_name(format!("{stem}.atm")).add_filter(crate::i18n::tr("Atom program"), &["atm"]).add_filter(crate::i18n::tr("UEF tape"), &["uef"])
        };
        let Some(path) = dialog.save_file() else { return };
        match save_tape(&path, &tape) {
            Ok(saved) => {
                let names: Vec<String> = saved.iter().map(|p| p.display().to_string()).collect();
                self.message("Save tape", crate::i18n::tf!("Saved as {}.", names.join(", ")));
            }
            Err(problem) => self.message("Save tape", problem),
        }
    }

    /// Save disc: the disc as programs have left it, over the file it came from (after asking) or as a new file.
    fn acorn_save_disc(&mut self, index: usize, over: bool) {
        let source = self.acorn_disc_source(index);
        let Some(SessionKind::Acorn { run, .. }) = self.running.sessions.get(index).map(|s| &s.kind) else { return };
        let (ending, stem) = (run.format.ending(), crate::running::file_stem(&run.name));
        let Some(bytes) = self.acorn_machine(index).and_then(|m| m.disc_bytes()) else { return };
        let path = match (over, source) {
            (true, Some(path)) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if !ask_yes_no("Save disc", &crate::i18n::tf!("Write the disc as programs have left it over {name}?\n\nWhat was in the file is replaced.")) {
                    return;
                }
                path
            }
            _ => {
                let picked = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the disc")).set_file_name(format!("{stem}-saved.{ending}")).add_filter(crate::i18n::tr("Disc image"), &[ending]).save_file();
                let Some(path) = picked else { return };
                path
            }
        };
        if let Err(problem) = crate::codec::write_file(&path, &bytes) {
            self.message("Save disc", crate::i18n::tf!("The disc couldn't be saved: {problem}"));
            return;
        }
        if let Some(machine) = self.acorn_machine(index) {
            machine.disc_saved();
        }
        // A disc image open in Limoniter's browser is shown again as it is now.
        for doc in self.docs.iter_mut().filter(|d| d.path.as_deref() == Some(path.as_path())) {
            if let Some(browser) = doc.browser.as_mut() {
                let _ = browser.reopen(bytes.clone());
            }
        }
    }

    /// Tape…: a tape put in the Atom's cassette player from a file.
    fn acorn_insert_tape(&mut self, index: usize) {
        let picked = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("A tape for the Atom")).add_filter(crate::i18n::tr("Tape or recording"), &["wav", "uef", "atm", "flac", "ogg", "mp3"]).pick_file();
        let Some(path) = picked else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let result = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| self.acorn_machine(index).map_or(Ok(()), |m| m.insert_tape_file(&name, &bytes)));
        if let Err(problem) = result {
            self.message("Tape", problem);
        }
    }

    /// After ROMs were chosen somewhere else (Get BIOS files): each built-in Acorn machine still waiting for its ROMs
    /// is started, if it has them all now.
    pub(super) fn acorn_roms_changed(&mut self) {
        for i in 0..self.running.sessions.len() {
            let SessionKind::Acorn { machine, model, run, .. } = &self.running.sessions[i].kind else { continue };
            if !matches!(**machine, AcornRun::NeedsRoms) || !crate::acorn_roms::missing(model.set()).is_empty() {
                continue;
            }
            let (model, run) = (*model, (**run).clone());
            if let Ok(fresh) = AcornRun::start(model, &run, self.speaker())
                && let SessionKind::Acorn { machine, error, shown, .. } = &mut self.running.sessions[i].kind
            {
                **machine = fresh;
                *error = None;
                *shown = u64::MAX;
            }
        }
    }

    /// For a screenshot: the built-in Acorn machines run on for a number of frames.
    pub(super) fn run_acorn_frames_for_screenshot(&mut self, frames: usize) {
        for session in &mut self.running.sessions {
            if let SessionKind::Acorn { machine, error, .. } = &mut session.kind
                && let AcornRun::Running(machine) = machine.as_mut()
            {
                for _ in 0..frames {
                    if let Err(problem) = machine.frame() {
                        *error = Some(problem);
                        break;
                    }
                }
            }
        }
    }

    /// For a screenshot: text typed on the built-in Acorn machine running, and time for it to be typed.
    pub(super) fn type_on_acorn_for_screenshot(&mut self, text: &str) {
        for session in &mut self.running.sessions {
            if let SessionKind::Acorn { machine, .. } = &mut session.kind
                && let AcornRun::Running(machine) = machine.as_mut()
            {
                machine.type_text(text);
                for _ in 0..(text.len() * 6 + 50) {
                    let _ = machine.frame();
                }
            }
        }
    }
}

/// The name a saved tape is offered under: its first file's (the Atom's, or the BBC's from its first block), else
/// "tape".
fn tape_stem(tape: &crate::acorn_common::WrittenTape) -> String {
    let first = tape.files.first().map(|(name, _)| name.clone()).or_else(|| crate::bbc_tape::read_uef(&tape.uef).ok().and_then(|p| crate::bbc_tape::first_file(&p)).map(|(name, ..)| name));
    first.map(|n| n.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect::<String>()).filter(|n| !n.is_empty()).unwrap_or_else(|| "tape".into())
}

/// Saves what a program wrote to tape: a UEF as it is; or, to a name ending .atm, each Atom file on it as an .atm,
/// the first under the name chosen and any more beside it under their own names (never over a file already
/// there). Where each went.
pub(super) fn save_tape(path: &std::path::Path, tape: &crate::acorn_common::WrittenTape) -> Result<Vec<std::path::PathBuf>, String> {
    let atm = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("atm"));
    let write = |path: &std::path::Path, bytes: &[u8]| crate::codec::write_file(path, bytes).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", path.display()));
    if !atm {
        write(path, &tape.uef)?;
        return Ok(vec![path.to_path_buf()]);
    }
    let Some(((_, first), rest)) = tape.files.split_first() else {
        return Err(crate::i18n::tr("No whole Atom file could be read from what was saved, so there's no .atm to make: save it as a UEF instead.").into());
    };
    write(path, first)?;
    let mut saved = vec![path.to_path_buf()];
    let folder = path.parent().unwrap_or(std::path::Path::new("."));
    for (name, bytes) in rest {
        let stem = if name.is_empty() { "file".to_string() } else { name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect() };
        let mut place = folder.join(format!("{stem}.atm"));
        let mut number = 2;
        while place.exists() || saved.contains(&place) {
            place = folder.join(format!("{stem}-{number}.atm"));
            number += 1;
        }
        write(&place, bytes)?;
        saved.push(place);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;

    /// A BBC BASIC listing and F9: the built-in BBC Micro is offered first, and it starts (or asks for its ROMs,
    /// which it lists).
    #[test]
    fn a_bbc_listing_runs_on_the_built_in_bbc_micro() {
        let (mut app, ctx) = app_with("");
        app.new_document();
        app.doc().text.set_content(vec!["10 PRINT \"HELLO\"".into()]);
        app.doc().listing_of = Some((basic::Machine::Bbc, "hello".into()));
        app.run_on_machine();
        let Dialog::Run(boxed) = &app.dialog else { panic!("it asks where") };
        let run_host::RunBox::Where { runnable, .. } = boxed.as_ref() else { panic!("it asks where") };
        assert_eq!((runnable.machine, runnable.format), (Machine::Bbc, Format::Ssd));
        let targets = app.targets_for(runnable);
        assert_eq!(targets[0].1, Model::BbcB.target_name(), "the built-in BBC Micro is offered first");
        assert!(targets[0].2.is_ok());
        assert!(targets.iter().any(|t| t.1 == Model::Master.target_name() && t.2.is_ok()), "and the Master");
        assert!(targets.iter().any(|t| t.1 == Model::Electron.target_name() && t.2.is_ok()), "and the Electron, for BBC BASIC");
        assert!(targets.iter().all(|t| t.1 != Model::Atom.target_name()), "but not the Atom");
        app.close_dialog();
        app.run_on_target(run_host::Target::Acorn(Model::BbcB));
        let id = app.docs[app.active].id;
        assert!(app.running.sessions.iter().any(|s| s.target == Model::BbcB.target_name() && matches!(s.kind, SessionKind::Acorn { doc_id, .. } if doc_id == id)));
        for _ in 0..3 {
            ctx.run_ui(Default::default(), |ui| app.acorn_panel(ui)).textures_delta.clear();
        }
        app.stop_all_sessions();
        assert!(app.running.sessions.is_empty());
    }

    /// The panel's list of machines: a BBC program can be switched to the Model A, the Master and the Electron from it,
    /// which runs it again there; an Atom program has nothing to switch to.
    #[test]
    fn the_panel_switches_a_bbc_program_to_another_model() {
        use crate::access::tests::{find, listing, nodes};
        use egui::accesskit::Role;
        let disc = Runnable { machine: Machine::Bbc, format: Format::Ssd, name: "a.ssd".into(), bytes: std::sync::Arc::new(vec![0; 512]) };
        assert_eq!(Model::choices_for(&disc), [Model::BbcB, Model::BbcA, Model::Master, Model::Electron]);
        let atom = Runnable { machine: Machine::Atom, format: Format::Atm, name: "a.atm".into(), bytes: std::sync::Arc::new(vec![0; 30]) };
        assert_eq!(Model::choices_for(&atom), [Model::Atom]);

        let (mut app, ctx) = app_with("");
        ctx.enable_accesskit();
        app.new_document();
        app.doc().text.set_content(vec!["10 PRINT \"HELLO\"".into()]);
        app.doc().listing_of = Some((basic::Machine::Bbc, "hello".into()));
        app.run_on_target(run_host::Target::Acorn(Model::BbcB));
        let input = |events: Vec<egui::Event>| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, ..Default::default() };
        let frame = |app: &mut Limoniter, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(input(events), |ui| app.acorn_panel(ui));
            output.textures_delta.clear();
            output
        };
        let click_at = |node: &egui::accesskit::Node| {
            let b = node.bounds().unwrap();
            let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
            let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            (vec![egui::Event::PointerMoved(at), press(true)], vec![press(false)])
        };
        frame(&mut app, Vec::new());
        let output = frame(&mut app, Vec::new());
        let found = nodes(&output);
        let list = find(&found, Role::ComboBox, "Machine: BBC Model B").unwrap_or_else(|| panic!("{}", listing(&found)));
        let (down, up) = click_at(list);
        frame(&mut app, down);
        frame(&mut app, up);
        let output = frame(&mut app, Vec::new());
        let found = nodes(&output);
        let master = found.iter().map(|(_, n)| n).find(|n| n.label().or(n.value()).is_some_and(|l| l == "BBC Master 128")).unwrap_or_else(|| panic!("{}", listing(&found)));
        let (down, up) = click_at(master);
        frame(&mut app, down);
        frame(&mut app, up);
        let session = app.running.sessions.iter().find(|s| matches!(s.kind, SessionKind::Acorn { .. })).expect("still running");
        assert_eq!(session.target, Model::Master.target_name());
        assert!(matches!(session.kind, SessionKind::Acorn { model: Model::Master, .. }));
        let output = frame(&mut app, Vec::new());
        assert!(find(&nodes(&output), Role::ComboBox, "Machine: BBC Master 128").is_some());
        app.stop_all_sessions();
    }

    #[test]
    fn a_saved_tape_is_a_uef_or_the_atoms_files() {
        let dir = std::env::temp_dir().join(format!("limoniter-test-data-acornkit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = crate::atom_machine::atm("GAME", 0x2900, 0xC2B2, &[1, 2, 3]);
        let second = crate::atom_machine::atm("HI SCORES", 0x3000, 0x3000, &[4]);
        let tape = crate::acorn_common::WrittenTape { uef: b"UEF File!\0\x0A\x00".to_vec(), files: vec![("GAME".into(), first.clone()), ("HI SCORES".into(), second.clone())] };
        assert_eq!(tape_stem(&tape), "GAME", "offered under its first file's name");
        assert_eq!(save_tape(&dir.join("t.uef"), &tape).unwrap(), vec![dir.join("t.uef")]);
        assert_eq!(std::fs::read(dir.join("t.uef")).unwrap(), tape.uef);
        // As .atm: the first under the name chosen, the next beside it under its own, never over another file.
        std::fs::write(dir.join("HI_SCORES.atm"), b"kept").unwrap();
        let saved = save_tape(&dir.join("mine.atm"), &tape).unwrap();
        assert_eq!(saved, vec![dir.join("mine.atm"), dir.join("HI_SCORES-2.atm")]);
        assert_eq!(std::fs::read(&saved[0]).unwrap(), first);
        assert_eq!(std::fs::read(&saved[1]).unwrap(), second);
        assert_eq!(std::fs::read(dir.join("HI_SCORES.atm")).unwrap(), b"kept");
        let bbc = crate::acorn_common::WrittenTape { uef: tape.uef.clone(), files: Vec::new() };
        assert_eq!(tape_stem(&bbc), "tape");
        assert!(save_tape(&dir.join("x.atm"), &bbc).is_err(), "no Atom files to make .atms of");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A disc opened as a file and run: Save disc can write it back there, and an ADFS disc goes only to the Master.
    #[test]
    fn a_disc_run_from_its_file_can_be_saved_back_there() {
        let dir = std::env::temp_dir().join(format!("limoniter-test-data-acornkit-disc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("games.ssd");
        std::fs::write(&path, crate::running::bbc_disc("hello", &crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap())).unwrap();
        let (mut app, _ctx) = app_with("");
        assert!(app.open_path(&path));
        // The whole disc, as F9 runs it when no file on it is chosen in the browser.
        let run = Runnable::from_file("games.ssd", std::fs::read(&path).unwrap()).expect("the disc runs");
        app.run_acorn(Model::BbcB, run).unwrap();
        let index = app.running.sessions.iter().position(|s| matches!(s.kind, SessionKind::Acorn { .. })).expect("running");
        assert_eq!(app.acorn_disc_source(index), Some(path.clone()));
        app.stop_all_sessions();
        // A listing's disc is made by F9: there's no file to save back to.
        app.new_document();
        app.doc().text.set_content(vec!["10 PRINT \"HELLO\"".into()]);
        app.doc().listing_of = Some((basic::Machine::Bbc, "hello".into()));
        app.run_on_target(run_host::Target::Acorn(Model::BbcB));
        let index = app.running.sessions.iter().position(|s| matches!(s.kind, SessionKind::Acorn { .. })).expect("running");
        assert_eq!(app.acorn_disc_source(index), None);
        app.stop_all_sessions();
        let _ = std::fs::remove_dir_all(&dir);
        let adfs = Runnable { machine: Machine::Bbc, format: Format::Adl, name: "a.adl".into(), bytes: std::sync::Arc::new(vec![0; 512]) };
        assert_eq!(Model::choices_for(&adfs), [Model::Master]);
    }

    #[test]
    fn each_machine_takes_its_own_files() {
        let disc = Runnable { machine: Machine::Bbc, format: Format::Ssd, name: "a.ssd".into(), bytes: std::sync::Arc::new(vec![0; 512]) };
        assert!(takes(Model::Master, &disc).is_ok());
        assert!(takes(Model::Atom, &disc).is_err());
        let atom = Runnable { machine: Machine::Atom, format: Format::Atm, name: "a.atm".into(), bytes: std::sync::Arc::new(vec![0; 30]) };
        assert!(takes(Model::Atom, &atom).is_ok());
        assert!(takes(Model::BbcB, &atom).unwrap_err().contains("doesn't run"));
        let atom_tape = Runnable { machine: Machine::Atom, format: Format::Uef, name: "a.uef".into(), bytes: std::sync::Arc::new(vec![0; 30]) };
        assert!(takes(Model::Atom, &atom_tape).is_ok(), "the Atom plays a tape of its own as its tones");
        assert_eq!(Model::BbcB.pad(), Some(crate::control_hints::Pad::Bbc));
        assert_eq!(Model::BbcA.pad(), None, "the Model A has no analogue port");
    }

    #[test]
    fn sideways_roms_run_on_the_bbcs_and_the_electron_but_not_the_atom() {
        let rom = Runnable { machine: Machine::Bbc, format: Format::Rom, name: "a.rom".into(), bytes: std::sync::Arc::new(vec![0; 64]) };
        for model in [Model::BbcA, Model::BbcB, Model::Master, Model::Electron] {
            assert!(takes(model, &rom).is_ok(), "{model:?}");
        }
        assert!(takes(Model::Atom, &rom).is_err());
        assert_eq!(Model::choices_for(&rom), [Model::BbcB, Model::BbcA, Model::Master, Model::Electron]);
    }

    #[test]
    fn only_a_disc_made_for_the_second_processor_asks_for_it() {
        let code = [0xEA, 0x60];
        let disc = |bytes: Vec<u8>| Runnable { machine: Machine::Bbc, format: Format::Ssd, name: "a.ssd".into(), bytes: std::sync::Arc::new(bytes) };
        assert!(is_tube_program(&disc(crate::running::bbc_tube_disc("demo", &code, 0x2000, 0x2000))));
        assert!(!is_tube_program(&disc(crate::running::bbc_code_disc("demo", &code, 0x2000, 0x2000))));
        assert!(!is_tube_program(&disc(vec![0; 512])));
        // A game saved on a BBC Micro with no Tube has nothing in its addresses' top bytes either, and is for the host.
        let game = crate::running::DiscFile { name: "GAME".into(), bytes: code.to_vec(), load: 0x1900, exec: 0x1900 };
        assert!(!is_tube_program(&disc(crate::running::bbc_files_disc("GAMES", &[game], Some("*RUN GAME")).unwrap())));
        // Only the Model B and the Master have the Tube's connector.
        assert!(Model::BbcB.has_tube_socket() && Model::Master.has_tube_socket());
        assert!(!Model::BbcA.has_tube_socket() && !Model::Electron.has_tube_socket() && !Model::Atom.has_tube_socket());
        assert!(wants_tube(Model::BbcB, &disc(crate::running::bbc_tube_disc("demo", &code, 0x2000, 0x2000))));
        assert!(!wants_tube(Model::BbcA, &disc(crate::running::bbc_tube_disc("demo", &code, 0x2000, 0x2000))));
        assert!(!wants_tube(Model::BbcB, &disc(crate::running::bbc_code_disc("demo", &code, 0x2000, 0x2000))));
    }

    #[test]
    fn a_page_of_the_second_processors_memory_is_shown_sixteen_bytes_a_line() {
        let mut memory = vec![0u8; 65536];
        memory[0x0812] = 0xAB;
        let text = second_memory_text(&memory, 8);
        assert_eq!(text.lines().count(), 16);
        assert_eq!(text.lines().next(), Some("0800  00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00"));
        assert_eq!(text.lines().nth(1), Some("0810  00 00 AB 00 00 00 00 00 00 00 00 00 00 00 00 00"));
    }

    #[test]
    fn the_second_processor_is_off_to_begin_with_and_a_tube_program_without_its_rom_waits_for_it() {
        assert!(!crate::acorn_roms::tube_wanted());
        let code = [0xEA, 0x60];
        let run = Runnable { machine: Machine::Bbc, format: Format::Ssd, name: "a.ssd".into(), bytes: std::sync::Arc::new(crate::running::bbc_tube_disc("demo", &code, 0x2000, 0x2000)) };
        // No ROMs are chosen in tests, so the machine waits for them; a program for the Tube names the Tube's too.
        assert!(matches!(AcornRun::start(Model::BbcB, &run, None), Ok(AcornRun::NeedsRoms)));
    }
}

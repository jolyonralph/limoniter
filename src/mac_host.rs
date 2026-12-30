//! The window's side of the built-in Macintosh: a panel beside the disk it was run from, as the built-in Archimedes has, with
//! its screen, which takes the keyboard when clicked and whose pointer goes where the PC's is over it. The panel has which Mac it is,
//! its ROM and memory, its two floppy drives and its hard disk, and the debugger: the registers, stepping and breakpoints.
//! With no ROM chosen yet, it asks for one.
//!
//! Retro, Apple switches one on with no disk in front, in a tab of its own that the panel fills. That one has the floppies last
//! put in it, and starts from its hard disk if there's a System on that. A saved machine of that kind (Retro, Machines) has a
//! tab of its own too, with its own model, memory, hard disks and settings, none of which the other shares.

use super::run_host::{Session, SessionKind};
use super::*;
use crate::i18n::{tf, tr};
use crate::mac_roms::Chosen;
use crate::machine_store::{Lock, Saved};
use crate::mac_machine::v8::Monitor;
use crate::mac_machine::{Floppy, HardDisk, Mac, Model, hard_disk, keys};
use crate::running::{Machine, Runnable};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const TARGET_NAME: &str = "Built-in Macintosh";

/// Whether the built-in Mac takes this; if not, why not.
pub(super) fn takes(run: &Runnable) -> Result<(), String> {
    if run.machine != Machine::Mac {
        return Err(tf!("The built-in Macintosh doesn't run {} programs.", run.machine.name()));
    }
    if crate::classic_mac::is_hard_disk(&run.bytes) {
        return Ok(());
    }
    if let Some(floppy) = Floppy::new(&run.bytes) {
        if floppy.mfm().is_none() || crate::mac_roms::chosen().models().iter().any(|m| m.takes(&floppy)) {
            return Ok(());
        }
        return Err(tr("This is a 1.4 MB floppy, which of the built-in Macs only the LCs, the Classic II and the Color Classic have the drive for, and none of their ROMs has been chosen. Mini vMac runs those.").into());
    }
    if crate::classic_mac::is_volume(&run.bytes) {
        return Err(tr("The built-in Macintosh can't start this disk: it's a hard disk's volume by itself, without the driver and partitions a real one starts from. Mini vMac runs those.").into());
    }
    Err(tr("This isn't a Mac's floppy or hard disk that the built-in Macintosh can read.").into())
}

/// What's said beside a disk that's running in Mini vMac because the built-in Mac can't start it.
pub(super) fn why_elsewhere(run: &Runnable) -> Option<String> {
    let why = takes(run).err().filter(|_| run.machine == Machine::Mac)?;
    Some(format!("{why} {}", tr("It has a copy of the disk, so what the Mac writes to it goes when it's switched off.")))
}

/// Whether a floppy has a System to start from: the marker its first block begins with, and on a newer disk the folder the System
/// is in.
fn starts(sectors: &[u8]) -> bool {
    let hfs = sectors.get(1024..1026) == Some(b"BD".as_slice());
    sectors.starts_with(b"LK") && (!hfs || sectors.get(1116..1120).is_some_and(|folder| folder != [0; 4]))
}

/// Whether a hard disk has a System to start from: a volume with one, among the partitions its second block on lists.
fn hard_disk_starts(disk: &mut HardDisk) -> bool {
    let mut partitions = 1;
    let mut at = 1;
    while at <= partitions && at < 64 {
        let Some(entry) = disk.read(at, 1).filter(|e| e.starts_with(b"PM")) else { return false };
        let word = |n: usize| u32::from_be_bytes([entry[n], entry[n + 1], entry[n + 2], entry[n + 3]]);
        partitions = word(4);
        if entry[48..].starts_with(b"Apple_HFS\0") && disk.read(word(8), 3).is_some_and(|volume| starts(&volume)) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether the Mac's screen has the keyboard, so that Command with a letter is the Mac's own. The keys it hasn't got still do
/// what they do in Limoniter: the function keys, and Ctrl+Tab to leave by.
pub(super) fn has_keys(ctx: &Context) -> bool {
    use egui::{Event, Key};
    let not_its = |event: &Event| matches!(event, Event::Key { key, modifiers, .. } if (Key::F1..=Key::F35).contains(key) || *key == Key::Tab && modifiers.ctrl);
    ctx.memory(|m| m.has_focus(focus_id())) && !ctx.input(|i| i.events.iter().any(not_its))
}

fn focus_id() -> egui::Id {
    egui::Id::unique("built-in-mac-screen")
}

/// A question with Yes and No; in a test, the answer it has ready.
fn ask(title: &str, question: &str) -> bool {
    #[cfg(test)]
    return tests::answer(title, question);
    #[cfg(not(test))]
    ask_yes_no(title, question)
}

/// A floppy that's come from somewhere, in a drive or put out of it.
struct Labelled {
    name: String,
    /// The file it came from, which Save disk can write it back over.
    path: Option<PathBuf>,
}

/// One that's switched on.
pub(super) struct Running {
    machine: Box<Mac>,
    labels: [Option<Labelled>; 2],
    /// The mouse is the Mac's alone, until Esc lets it go.
    held: bool,
    had_keys: bool,
    /// Its screen is to have the keyboard once it's been drawn: a click in a menu would take it away again before that.
    wants_keys: bool,
    /// What its battery keeps, as last written down, and when that was looked at.
    kept_changes: u64,
    kept: Instant,
    /// Something to know about how it was started.
    note: Option<String>,
    /// A hard disk that was run from the file in front, kept apart from it until it's saved.
    hard_disk_run: bool,
    break_at: String,
    /// Where its screen was last drawn, for a disk let go over it.
    screen: egui::Rect,
    /// It's the one with a tab of its own, whose floppies are remembered.
    own_tab: bool,
    /// The saved machine it is, and its lock. The last here, so that the lock goes once its disks are closed.
    saved: Option<(Saved, Lock)>,
}

impl Running {
    fn new(machine: Box<Mac>) -> Running {
        Running { machine, labels: [None, None], held: false, had_keys: false, wants_keys: false, kept_changes: 0, kept: Instant::now(), note: None, hard_disk_run: false, break_at: String::new(), screen: egui::Rect::NOTHING, own_tab: false, saved: None }
    }

    /// What its control panel has set is written down, every so often while it runs and as it goes.
    fn keep_battery(&mut self) {
        let clock = &self.machine.board.clock;
        if clock.changes != self.kept_changes {
            self.kept_changes = clock.changes;
            crate::mac_roms::keep_battery(self.machine.board.model, self.saved.as_ref().map(|(saved, _)| saved.folder.as_path()), &clock.kept);
        }
        self.kept = Instant::now();
    }

    fn its(&self) -> Option<&Saved> {
        self.saved.as_ref().map(|(saved, _)| saved)
    }

    /// The floppy of a drive, in it or put out.
    fn floppy(&mut self, drive: usize) -> Option<&mut Floppy> {
        let drive = &mut self.machine.board.iwm.drives[drive];
        drive.disk.as_mut().or(drive.out.as_mut())
    }

    /// Whether what's been written to a floppy or a hard disk would be lost with the machine.
    fn unsaved(&mut self) -> bool {
        (0..2).any(|n| self.floppy(n).is_some_and(|d| d.changed)) || self.hard_disk_changed()
    }

    fn hard_disk_changed(&self) -> bool {
        self.hard_disk_run && self.machine.board.scsi.drives[0].as_ref().is_some_and(|d| d.writes > 0)
    }

    fn insert(&mut self, drive: usize, floppy: Floppy, name: String, path: Option<PathBuf>) {
        let place = &mut self.machine.board.iwm.drives[drive];
        place.out = None;
        place.insert(floppy);
        self.labels[drive] = Some(Labelled { name, path });
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.keep_battery();
    }
}

/// What a saved machine has, or with none, what's been chosen for the one that isn't saved. The ROMs are the same for all.
fn setup(saved: Option<&Saved>) -> Chosen {
    let mut chosen = crate::mac_roms::chosen();
    let Some(saved) = saved else { return chosen };
    let file = |name: &str| saved.setting(name).filter(|f| !f.is_empty()).map(PathBuf::from);
    chosen.model = Some(crate::machine_settings::mac_model(saved).unwrap_or(Model::Plus));
    chosen.kilobytes = saved.setting("memory").and_then(|m| m.parse().ok());
    chosen.screen = Monitor::ALL.into_iter().find(|m| saved.setting("screen") == Some(m.id()));
    if let Some(rom) = saved.setting("rom").and_then(|r| u32::from_str_radix(r, 16).ok()) {
        chosen.using = Some(rom);
    }
    chosen.hard_disk = None;
    chosen.floppies = [file("floppy"), file("second-floppy")];
    chosen
}

/// Changes that, and writes it down where it belongs.
fn change(saved: Option<&Saved>, with: impl FnOnce(&mut Chosen)) {
    let Some(saved) = saved else { return crate::mac_roms::change(with) };
    let mut saved = saved.now();
    let before = setup(Some(&saved));
    let mut after = before.clone();
    with(&mut after);
    if let Some(model) = after.model.filter(|_| after.model != before.model) {
        saved.set_setting("model", model.id());
    }
    if let Some(kilobytes) = after.kilobytes.filter(|_| after.kilobytes != before.kilobytes) {
        saved.set_setting("memory", &kilobytes.to_string());
    }
    if let Some(screen) = after.screen.filter(|_| after.screen != before.screen) {
        saved.set_setting("screen", screen.id());
    }
    if let Some(rom) = after.using.filter(|_| after.using != before.using) {
        saved.set_setting("rom", &format!("{rom:08X}"));
    }
    for (n, name) in ["floppy", "second-floppy"].into_iter().enumerate() {
        if after.floppies[n] != before.floppies[n] {
            saved.set_setting(name, &after.floppies[n].as_ref().map(|f| f.display().to_string()).unwrap_or_default());
        }
    }
    let _ = saved.save();
}

/// Puts its hard disks on its SCSI bus: whether one of them has a System to start from, and what's wrong.
fn attach(machine: &mut Mac, saved: Option<&Saved>, chosen: &Chosen) -> (bool, Vec<String>) {
    let paths = saved.map_or_else(|| chosen.hard_disk.iter().cloned().collect(), Saved::disk_paths);
    let model = machine.board.model;
    if !model.has_scsi() {
        let words = tf!("A {} can't have a hard disk, so this machine's isn't in it. Its files are as they were.", model.name());
        return (false, if saved.is_some() && !paths.is_empty() { vec![words] } else { Vec::new() });
    }
    let (mut starts_it, mut notes) = (false, Vec::new());
    for (n, path) in paths.iter().enumerate() {
        match open_hard_disk(path) {
            Ok(mut disk) => {
                starts_it |= hard_disk_starts(&mut disk);
                machine.board.scsi.drives[n] = Some(disk);
            }
            Err(why) => notes.push(why),
        }
    }
    (starts_it, notes)
}

/// The machine in the panel: switched on, or waiting for a ROM to be chosen.
pub(super) enum MacRun {
    Running(Box<Running>),
    NeedsRom,
}

impl MacRun {
    /// Lets go of the mouse and keys before it's drawn in another window.
    pub(super) fn leave_window(&mut self, ctx: &Context) {
        if let MacRun::Running(on) = self {
            on.let_go(ctx);
        }
    }

    pub(super) fn holds_mouse(&self) -> bool {
        matches!(self, MacRun::Running(on) if on.held)
    }

    /// Switches it on with the disk in, if there's a ROM; or with no disk in front, as it was last set up.
    fn start(run: Option<&Runnable>, path: Option<PathBuf>, saved: Option<&Saved>, speaker: Option<crate::speaker::Speaker>) -> Result<MacRun, String> {
        let lock = saved.map(Lock::acquire).transpose()?;
        if let Some(model) = saved.map(|s| crate::machine_settings::mac_model(s).unwrap_or(Model::Plus))
            && crate::mac_roms::chosen().rom_for(model).is_none()
        {
            return Err(tf!("This machine is a {}, and its ROM hasn't been chosen.", model.name()));
        }
        let mut machine = match run {
            Some(run) => MacRun::start_with(run, path, saved, speaker),
            None => MacRun::start_alone(saved, speaker),
        }?;
        if let MacRun::Running(on) = &mut machine {
            on.saved = saved.cloned().zip(lock);
        }
        Ok(machine)
    }

    /// Says a saved machine's window is still there.
    pub(super) fn keep_lock(&mut self) {
        if let MacRun::Running(on) = self
            && let Some((_, lock)) = &mut on.saved
        {
            lock.keep();
        }
    }

    fn start_alone(saved: Option<&Saved>, speaker: Option<crate::speaker::Speaker>) -> Result<MacRun, String> {
        let chosen = setup(saved);
        let Some((model, rom)) = chosen.model().and_then(|m| Some((m, chosen.rom_for(m)?))) else { return Ok(MacRun::NeedsRom) };
        let rom = crate::mac_roms::read(rom)?;
        let mut on = Running::new(Box::new(Mac::new(model, &rom, chosen.memory(model), crate::mac_roms::battery(model, saved.map(|s| s.folder.as_path())), now(), speaker)));
        on.machine.board.plug_in(chosen.screen.unwrap_or_default());
        on.own_tab = true;
        let (hard_disk_starts_it, mut notes) = attach(&mut on.machine, saved, &chosen);
        let mut can_start = hard_disk_starts_it;
        for (drive, path) in chosen.floppies.iter().enumerate() {
            let Some(path) = path else { continue };
            let (name, floppy) = read_floppy(path, model);
            match floppy {
                Ok(mut floppy) => {
                    let has_system = starts(floppy.sectors());
                    can_start |= has_system;
                    on.insert(drive, floppy, name, Some(path.clone()));
                    // A Mac starts from a floppy before its hard disk, so one that would be started from waits to be put in.
                    if has_system && hard_disk_starts_it {
                        let place = &mut on.machine.board.iwm.drives[drive];
                        place.out = place.disk.take();
                    }
                }
                Err(why) => notes.push(why),
            }
        }
        if !can_start {
            notes.push(match model {
                _ if on.machine.board.scsi.drives[0].is_some() && saved.is_some() => tr("Its hard disk has no System to start from yet. Put a System disk in with Disks, or drop one on its screen, and install the System on the hard disk or drag a System Folder to it. After that it starts by itself. A blank hard disk has to be initialized first, with Apple HD SC Setup."),
                Model::Classic => tr("There's no disk in it to start from. A Classic has a System of its own in its ROM: press Start from its ROM, or hold Command, Option, X and O as it starts. Or put a System disk in with Disks, or drop one on its screen."),
                _ => tr("There's no disk in it to start from, so it waits for one: put a System disk in with Disks, or drop one on its screen."),
            }.into());
        }
        on.note = (!notes.is_empty()).then(|| notes.join("\n"));
        Ok(MacRun::Running(Box::new(on)))
    }

    fn start_with(run: &Runnable, path: Option<PathBuf>, saved: Option<&Saved>, speaker: Option<crate::speaker::Speaker>) -> Result<MacRun, String> {
        takes(run)?;
        let chosen = setup(saved);
        let floppy = Floppy::new(&run.bytes);
        let Some(mut model) = chosen.model() else { return Ok(MacRun::NeedsRom) };
        // A disk with two sides, or a hard disk, needs a Mac that has the drives for it.
        let needs = |m: Model| floppy.as_ref().map_or(m.has_scsi(), |f| m.takes(f));
        if !needs(model) && saved.is_some() {
            return Err(match &floppy {
                Some(floppy) if floppy.mfm().is_some() => tf!("{} is a 1.4 MB disk, and this machine is a {}, whose drives can't read those.", run.name, model.name()),
                _ => tf!("{} is an 800K disk, and this machine is a {}, whose drives take 400K ones.", run.name, model.name()),
            });
        }
        if !needs(model) {
            model = chosen.models().into_iter().find(|m| needs(*m)).ok_or_else(|| tf!("A {} can't use this disk: it needs a Macintosh Plus or a later one, and none of their ROMs has been chosen.", model.name()))?;
        }
        let Some(rom) = chosen.rom_for(model) else { return Ok(MacRun::NeedsRom) };
        let rom = crate::mac_roms::read(rom)?;
        let mut machine = Box::new(Mac::new(model, &rom, chosen.memory(model), crate::mac_roms::battery(model, saved.map(|s| s.folder.as_path())), now(), speaker));
        machine.board.plug_in(chosen.screen.unwrap_or_default());
        let mut on;
        if let Some(floppy) = floppy {
            let first = if starts(crate::mac_machine::disk::bare(&run.bytes)) { 0 } else { 1 };
            let (_, notes) = attach(&mut machine, saved, &chosen);
            let mut note = (!notes.is_empty()).then(|| notes.join("\n"));
            on = Running::new(machine);
            on.insert(first, floppy, run.name.clone(), path);
            if first == 1 && note.is_none() && on.machine.board.scsi.drives[0].is_none() {
                note = Some(tr("This disk has no System on it to start from, so it's in the second drive. Put a System disk in the first with Disks.").into());
            }
            on.note = note;
        } else {
            machine.board.scsi.drives[0] = Some(HardDisk::in_memory(run.bytes.to_vec()));
            on = Running::new(machine);
            on.hard_disk_run = true;
        }
        Ok(MacRun::Running(Box::new(on)))
    }

    pub(super) fn heard(&self) -> bool {
        matches!(self, MacRun::Running(on) if on.machine.heard())
    }

    pub(super) fn hush(&self, on: bool) {
        if let MacRun::Running(running) = self {
            running.machine.hush(on);
        }
    }
}

/// The time here, as the Mac counts it: seconds since 1904 by the clock on the wall.
fn now() -> u32 {
    (chrono::Local::now().naive_local().and_utc().timestamp() + crate::mac_machine::FROM_1904 as i64) as u32
}

fn open_hard_disk(path: &Path) -> Result<HardDisk, String> {
    let name = path.display();
    let file = open_alone(path, false).map_err(|e| tf!("The hard disk {name} can't be opened: {e}"))?;
    let file = file.ok_or_else(|| tf!("The hard disk {name} is in another Mac that's on, and two can't write to one disk."))?;
    HardDisk::open(file).map_err(|e| tf!("The hard disk {name} can't be opened: {e}"))
}

/// Opens a hard disk's file, which no other Mac can then have until it's closed, in this window or another Limoniter's. None if
/// another has it already. Anything may still read it, such as a backup.
fn open_alone(path: &Path, make: bool) -> std::io::Result<Option<std::fs::File>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(make).truncate(false);
    // A lock on Windows would keep everyone from reading it too, so it's only said there that nobody else may write.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        match options.share_mode(FILE_SHARE_READ).open(path) {
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
            opened => opened.map(Some),
        }
    }
    #[cfg(not(windows))]
    {
        let file = options.open(path)?;
        Ok((!matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))).then_some(file))
    }
}

/// A floppy's name, and the floppy, or why this model can't have it.
fn read_floppy(path: &Path, model: Model) -> (String, Result<Floppy, String>) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let floppy = match std::fs::read(path).map(|bytes| Floppy::new(&bytes)) {
        Ok(Some(floppy)) if floppy.mfm().is_some() && !model.takes(&floppy) => {
            Err(if floppy.high() { tf!("{name} is a 1.4 MB disk, and this Mac's drives take 400K and 800K ones. A Macintosh SE/30, IIci, LC, LC II, LC III, Classic II or Color Classic has the drive for it.") } else { tf!("{name} is a PC's 720K disk, and this Mac's drives take 400K and 800K ones. A Macintosh SE/30, IIci, LC, LC II, LC III, Classic II or Color Classic has the drive for it.") })
        }
        Ok(Some(floppy)) if !model.takes(&floppy) => Err(tf!("{name} is an 800K disk, and this Mac's drives take 400K ones.")),
        Ok(Some(floppy)) => Ok(floppy),
        Ok(None) => Err(tf!("{name} isn't a 400K, 800K or 1.4 MB Mac floppy's image.")),
        Err(e) => Err(tf!("{name} can't be read: {e}")),
    };
    (name, floppy)
}

/// The Mac's key where a PC's is.
fn mac_key(key: egui::Key) -> Option<u8> {
    use egui::Key;
    Some(match key {
        Key::Backspace | Key::Delete => keys::BACKSPACE,
        Key::Tab => keys::TAB,
        Key::Enter => keys::RETURN,
        Key::Space => keys::SPACE,
        Key::Escape => keys::CLEAR,
        Key::ArrowUp => keys::UP,
        Key::ArrowDown => keys::DOWN,
        Key::ArrowLeft => keys::LEFT,
        Key::ArrowRight => keys::RIGHT,
        Key::Quote => return keys::key_for('\'').map(|(key, _)| key),
        Key::Minus => return keys::key_for('-').map(|(key, _)| key),
        // The rest say what they type, with no Shift.
        _ => {
            let typed = key.symbol_or_name();
            let mut letters = typed.chars();
            let (Some(c), None) = (letters.next(), letters.next()) else { return None };
            return keys::key_for(c.to_ascii_lowercase()).filter(|(_, shift)| !shift).map(|(key, _)| key);
        }
    })
}

/// The Mac's picture in colours. On the older ones a bit that's on is black.
fn picture(machine: &Mac) -> egui::ColorImage {
    let (width, height) = machine.board.size();
    if let Some(v8) = &machine.board.v8 {
        let mut dots = Vec::with_capacity(width * height);
        v8.picture(&mut dots);
        return egui::ColorImage::new([width, height], dots.into_iter().map(|[r, g, b]| egui::Color32::from_rgb(r, g, b)).collect());
    }
    let pixels = machine.board.picture.rows.iter().flat_map(|byte| (0..8).map(move |n| if byte << n & 0x80 != 0 { egui::Color32::BLACK } else { egui::Color32::WHITE })).collect();
    egui::ColorImage::new([width, height], pixels)
}

/// The size its screen is drawn at: its dots made a whole number of the display's, if there's room for them at all.
fn screen_size((width, height): (usize, usize), room: egui::Vec2, pixels_per_point: f32) -> egui::Vec2 {
    let dots = egui::vec2(width as f32, height as f32);
    let most = (room.x / dots.x).min(room.y / dots.y);
    let whole = (most * pixels_per_point).floor() / pixels_per_point;
    dots * if whole > 0.0 { whole } else { most.max(0.1) }
}

/// What the debugger's part of the panel shows while the machine is stopped, and what it asked for.
fn debugger(ui: &mut Ui, on: &mut Running) {
    let machine = &mut on.machine;
    ui.separator();
    if machine.stops.paused {
        let pc = machine.cpu.address();
        let why = machine.stops.reason.clone().unwrap_or_else(|| tf!("Stopped at ${pc:X}"));
        ui.add(egui::Label::new(RichText::new(why).color(theme::text_dim()).size(12.0)).wrap());
        ui.horizontal(|ui| {
            if ui.small_button(tr("Carry on")).clicked() {
                machine.carry_on();
            }
            if ui.small_button(tr("Step")).on_hover_text(tr("Runs one instruction")).clicked() {
                machine.step();
            }
            if ui.small_button(tr("Step over")).on_hover_text(tr("Runs one instruction, or the whole of what a JSR, a BSR or a call of the Toolbox runs")).clicked() {
                machine.step_over();
            }
        });
        ui.add(egui::Label::new(RichText::new(stopped_text(machine)).monospace().size(12.0).color(theme::text())).wrap_mode(egui::TextWrapMode::Extend));
    }
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(RichText::new(tr("An address: $")).color(theme::text_dim()).size(12.0));
        let field = ui.add(egui::TextEdit::singleline(&mut on.break_at).desired_width(70.0)).labelled_by(label.id);
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let address = u32::from_str_radix(on.break_at.trim().trim_start_matches('$'), 16).ok().filter(|a| *a < 1 << 24);
        if (ui.add_enabled(address.is_some(), Button::new(tr("Add a breakpoint")).small()).clicked() || entered)
            && let Some(address) = address
        {
            on.machine.stops.breakpoints.insert(address & !1);
            on.break_at.clear();
        }
        let mut watched = on.machine.watched().to_vec();
        if ui.add_enabled(address.is_some(), Button::new(tr("Stop when it's written to")).small()).clicked()
            && let Some(address) = address
        {
            watched.push((address, address));
            on.machine.set_watched(watched.clone());
            on.break_at.clear();
        }
        let before = watched.len();
        watched.retain(|(address, _)| !ui.small_button(tf!("Writing to ${address:X} \u{D7}")).on_hover_text(tr("Stops watching it")).clicked());
        if watched.len() != before {
            on.machine.set_watched(watched);
        }
        let mut gone = None;
        for address in &on.machine.stops.breakpoints {
            if ui.small_button(format!("${address:X} \u{D7}")).on_hover_text(tr("Takes this breakpoint away")).clicked() {
                gone = Some(*address);
            }
        }
        if let Some(gone) = gone {
            on.machine.stops.breakpoints.remove(&gone);
        }
    });
}

/// The registers, and the program from where it is.
fn stopped_text(machine: &Mac) -> String {
    let (address, status) = (machine.cpu.address(), machine.cpu.status());
    let mut text = String::new();
    for (n, value) in machine.cpu.registers().iter().enumerate() {
        text += &format!("{}{} {value:08X}{}", if n < 8 { 'D' } else { 'A' }, n % 8, if n % 4 == 3 { "\n" } else { "  " });
    }
    let flag = |bit: u16, name: char| if status & bit != 0 { name } else { '-' };
    use crate::m68000_cpu::{C, N, S, T, V, X, Z};
    let flags: String = [(T, 'T'), (S, 'S'), (X, 'X'), (N, 'N'), (Z, 'Z'), (V, 'V'), (C, 'C')].into_iter().map(|(bit, name)| flag(bit, name)).collect();
    text += &format!("PC {:08X}  SR {:04X}  {flags}  I{}  USP {:08X}\n\n", address, status, status >> 8 & 7, machine.cpu.user_sp());
    let mut at = address;
    let cpu = match machine.board.model {
        Model::Lc => crate::m68k_disasm::Processor::M68020,
        model if model.has_later_processor() => crate::m68k_disasm::Processor::M68030,
        _ => crate::m68k_disasm::Processor::M68000,
    };
    for n in 0..12 {
        let mark = if n == 0 { '>' } else { ' ' };
        let word = machine.peek_word(at);
        let (words, length) = crate::m68k_disasm::line_for(&|a| Some(machine.peek_word(a)), at, cpu).unwrap_or_else(|| (format!("dc.w    ${word:X}"), 2));
        text += &format!("{mark}{at:06X} {word:04X}  {words}\n");
        at = at.wrapping_add(length);
    }
    text.truncate(text.trim_end().len());
    text
}

/// Something chosen in the panel, to be done once it's been drawn.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Stop,
    Restart,
    ChooseRoms { folder: bool },
    /// A disk from a file put in a drive, a blank one, or what's been put out put back.
    Insert(usize),
    ForgetFloppies,
    /// With whether it's a high density one.
    Blank(usize, bool),
    PutBack(usize),
    Save { drive: usize, over: bool },
    SaveHardDisk { over: bool },
    MakeHardDisk(u32),
    OwnHardDisk,
    ChooseHardDisk,
    NoHardDisk,
}

impl Limoniter {
    /// F9 and Run on: a floppy with machines saved for it asks which it's to run on.
    pub(super) fn run_mac(&mut self, run: Runnable) -> Result<(), String> {
        use super::machine_host::Decision;
        takes(&run)?;
        if Floppy::new(&run.bytes).is_none() {
            return self.run_mac_with(run, None);
        }
        match self.machine_decision(Machine::Mac, &run) {
            Decision::Fresh => self.run_mac_with(run, None),
            Decision::Saved(saved) => self.run_mac_with(run, Some(*saved)),
            Decision::Asking => Ok(()),
        }
    }

    /// Switches the built-in Mac on with this, in place of anything it was running for the same file: a saved machine, or the
    /// one that isn't.
    pub(super) fn run_mac_with(&mut self, run: Runnable, saved: Option<Saved>) -> Result<(), String> {
        takes(&run)?;
        if saved.is_some() && Floppy::new(&run.bytes).is_none() {
            return Err(tf!("{} is a hard disk. A saved machine is given one in Retro, Machines, with Add a hard disk.", run.name));
        }
        let doc_id = self.docs[self.active].id;
        let old = self.running.sessions.iter().position(|s| matches!(s.kind, SessionKind::Mac { doc_id: d, .. } if d == doc_id));
        if let Some(old) = old {
            if !self.mac_can_go(old) {
                return Ok(());
            }
            self.running.sessions.remove(old);
        }
        if let Some(saved) = &saved {
            // One that's running already is said, not shown as a machine that can't start.
            drop(Lock::acquire(saved)?);
            saved.touch();
        }
        let path = self.mac_source(doc_id, &run);
        // What's wrong with a ROM is said where another can be chosen.
        let (machine, error) = match MacRun::start(Some(&run), path, saved.as_ref(), self.speaker()) {
            Ok(machine) => (machine, None),
            Err(problem) => (MacRun::NeedsRom, Some(problem)),
        };
        self.running.sessions.push(Session { target: TARGET_NAME.into(), machine: run.machine, file: run.name.clone(), kind: SessionKind::Mac { machine: Box::new(machine), doc_id, run: Some(Box::new(run)), saved: saved.map(Box::new), texture: None, error, shown: u64::MAX }, started: Instant::now() });
        Ok(())
    }

    /// Retro, Apple, Macintosh: one with no disk in front, in a tab of its own. If it's on already, that's shown.
    pub(super) fn open_mac_tab(&mut self) {
        self.open_a_mac_tab(None);
    }

    /// Start, on a saved machine: the same in a tab of its own.
    pub(super) fn open_saved_mac(&mut self, saved: Saved) -> Result<(), String> {
        let its = self.docs.iter().position(|d| d.mac_saved.as_ref().is_some_and(|m| m.folder == saved.folder));
        if !its.is_some_and(|n| self.mac_of(self.docs[n].id).is_some()) {
            drop(Lock::acquire(&saved)?);
            saved.touch();
        }
        self.open_a_mac_tab(Some((saved, its)));
        Ok(())
    }

    /// Shows the tab of the Mac that isn't saved, or of a saved one with where it is already, or makes it.
    fn open_a_mac_tab(&mut self, saved: Option<(Saved, Option<usize>)>) {
        let there = match &saved {
            Some((_, there)) => *there,
            None => self.docs.iter().position(|d| d.mac_tab && d.mac_saved.is_none()),
        };
        if let Some(there) = there {
            self.active = there;
        } else {
            if self.no_file() || self.docs.len() == 1 && self.docs[0].is_blank() {
                self.docs.clear();
            }
            let saved = saved.map(|(saved, _)| saved);
            let mut doc = Document::new(saved.as_ref().map_or_else(|| tr("Macintosh").to_string(), |s| s.name.clone()));
            doc.text.read_only = true;
            doc.mac_tab = true;
            doc.mac_saved = saved.map(Box::new);
            self.docs.push(doc);
            self.active = self.docs.len() - 1;
        }
        self.pending_focus = true;
        self.switch_mac_tab_on();
    }

    pub(super) fn mac_of(&self, doc_id: u64) -> Option<usize> {
        self.running.sessions.iter().position(|s| matches!(&s.kind, SessionKind::Mac { doc_id: d, .. } if *d == doc_id))
    }

    fn switch_mac_tab_on(&mut self) {
        let doc_id = self.docs[self.active].id;
        if self.mac_of(doc_id).is_some() {
            return;
        }
        let saved = self.docs[self.active].mac_saved.as_ref().map(|s| Box::new(s.now()));
        let file = saved.as_ref().map_or_else(|| tr("Macintosh").to_string(), |s| s.name.clone());
        let (machine, error) = match MacRun::start(None, None, saved.as_deref(), self.speaker()) {
            Ok(machine) => (machine, None),
            Err(problem) => (MacRun::NeedsRom, Some(problem)),
        };
        self.running.sessions.push(Session { target: TARGET_NAME.into(), machine: Machine::Mac, file, kind: SessionKind::Mac { machine: Box::new(machine), doc_id, run: None, saved, texture: None, error, shown: u64::MAX }, started: Instant::now() });
    }

    /// Its own tab: the panel filling it, or a way to switch it on again.
    pub(super) fn mac_tab_view(&mut self, ui: &mut Ui) {
        if self.machine_full_screen(self.docs[self.active].id) {
            self.full_screen_elsewhere(ui);
            return;
        }
        let words = if self.front_machine_popped() {
            tr("The Macintosh is in a window of its own.")
        } else if self.mac_of(self.docs[self.active].id).is_some() {
            self.mac_panel(ui, true);
            self.full_screen_asked(ui.ctx());
            return;
        } else {
            tr("The Macintosh is switched off.")
        };
        let popped = self.front_machine_popped();
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 3.0);
            ui.label(RichText::new(words).color(theme::text_dim()));
            if !popped && ui.button(tr("Switch it on")).clicked() {
                self.switch_mac_tab_on();
            }
        });
    }

    /// A file read again has another number, and the Mac running from it goes with it.
    pub(super) fn mac_follows(&mut self, old: u64, new: u64) {
        for session in &mut self.running.sessions {
            if let SessionKind::Mac { doc_id, .. } = &mut session.kind
                && *doc_id == old
            {
                *doc_id = new;
            }
        }
    }

    /// Files let go over the screen of the Mac in front: each floppy goes in a drive that's empty, and a hard disk's image is
    /// offered as the hard disk. Anything else is opened, as it is anywhere.
    pub(super) fn drop_on_mac(&mut self, ctx: &Context, dropped: &[PathBuf]) -> bool {
        let Some(index) = self.docs.get(self.active).and_then(|d| self.mac_of(d.id)).filter(|_| !dropped.is_empty()) else { return false };
        // In a window of its own there's nothing else to drop it on, and the pointer isn't always told of there.
        let alone = ctx.viewport_id() != egui::ViewportId::ROOT;
        if !alone && self.front_machine_popped() {
            return false;
        }
        let at = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos()));
        let Some(on) = self.mac_on(index) else { return false };
        if !alone && !at.is_some_and(|at| on.screen.contains(at)) {
            return false;
        }
        let its = |path: &PathBuf| std::fs::metadata(path).is_ok_and(|m| m.is_file()) && (is_floppy(path) || is_a_hard_disk(path));
        if !dropped.iter().all(its) {
            return false;
        }
        self.mac_take_files(index, dropped);
        true
    }

    /// Floppies go in empty drives, and a hard disk's image is offered as the hard disk: for files dropped on its screen,
    /// or on it in the Machines panel.
    pub(super) fn mac_take_files(&mut self, index: usize, dropped: &[PathBuf]) {
        for path in dropped {
            if !is_floppy(path) {
                self.mac_choose_hard_disk(index, path);
                continue;
            }
            // One that's empty; better, one with nothing waiting to be saved or put back in.
            let Some(on) = self.mac_on(index) else { break };
            let drives = &on.machine.board.iwm.drives;
            let empty = |n: &usize| drives[*n].there && drives[*n].disk.is_none();
            let Some(drive) = (0..2).filter(empty).min_by_key(|n| drives[*n].out.is_some()) else {
                self.message("Macintosh", tr("Its drives have disks in them. The Mac puts one out itself, by dragging it to the Trash or with Command and E; then drop this one again.").into());
                break;
            };
            self.mac_insert_file(index, drive, path);
        }
    }

    /// The file a disk was run from whole, if it's the one open beside it: where Save disk can write it back.
    fn mac_source(&self, doc_id: u64, run: &Runnable) -> Option<PathBuf> {
        let path = self.docs.iter().find(|d| d.id == doc_id)?.path.clone()?;
        (path.file_name()?.to_string_lossy() == run.name).then_some(path)
    }

    fn mac_on(&mut self, index: usize) -> Option<&mut Running> {
        match &mut self.running.sessions.get_mut(index)?.kind {
            SessionKind::Mac { machine, .. } => match machine.as_mut() {
                MacRun::Running(on) => Some(on),
                MacRun::NeedsRom => None,
            },
            _ => None,
        }
    }

    /// Asks before a machine goes with disks it has written to that haven't been saved.
    fn mac_can_go(&mut self, index: usize) -> bool {
        !self.mac_on(index).is_some_and(Running::unsaved) || ask("Macintosh", tr("The Mac has written to a disk, and it hasn't been saved. Switch it off anyway?"))
    }

    /// The same for every Mac among some of the sessions.
    pub(super) fn macs_can_go(&mut self, which: impl Fn(&Session) -> bool) -> bool {
        let some: Vec<usize> = (0..self.running.sessions.len()).filter(|n| which(&self.running.sessions[*n])).collect();
        some.into_iter().all(|index| self.mac_can_go(index))
    }

    /// A Mac goes with the tab it was run from, as its disks couldn't be saved without it.
    pub(super) fn mac_tab_can_close(&mut self, tab: usize) -> bool {
        let id = self.docs[tab].id;
        let of_it = |session: &Session| matches!(&session.kind, SessionKind::Mac { doc_id, .. } if *doc_id == id);
        if !self.macs_can_go(of_it) {
            return false;
        }
        self.running.sessions.retain(|session| !of_it(session));
        true
    }

    /// The panel for the built-in Mac running the disk in front: beside it, or filling the place it's given, which its own tab and
    /// its own window are.
    pub(super) fn mac_panel(&mut self, ui: &mut Ui, fill: bool) {
        let Some((doc_id, own_tab)) = self.docs.get(self.active).map(|doc| (doc.id, doc.mac_tab)) else { return };
        let Some(index) = self.mac_of(doc_id).filter(|_| fill || !own_tab) else { return };
        let focus_id = focus_id();
        let ctx = ui.ctx().clone();
        // Dropped on a window of its own, which the main window isn't told of.
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
            self.drop_on_mac(&ctx, &dropped);
        }
        let mut asked: Option<Asked> = None;
        let session = &mut self.running.sessions[index];
        let file = session.file.clone();
        let SessionKind::Mac { machine: state, texture, error, shown, run, saved, .. } = &mut session.kind else { return };
        let titled = |what: &str| if run.is_some() { format!("{what}: {file}") } else { what.to_string() };
        let mut title = titled(TARGET_NAME.trim_start_matches("Built-in "));
        if let MacRun::Running(on) = state.as_mut() {
            title = match saved {
                Some(saved) => titled(&format!("{} ({})", saved.name, on.machine.board.model.name())),
                None => titled(on.machine.board.model.name()),
            };
            on.machine.catch_up();
            if on.kept.elapsed() > Duration::from_secs(2) {
                on.keep_battery();
                if let Some(problem) = on.machine.board.scsi.drives.iter_mut().flatten().find_map(|d| d.error.take()) {
                    *error = Some(tf!("The hard disk couldn't be written to: {problem}"));
                }
            }
            if *shown != on.machine.board.frames || texture.is_none() {
                *shown = on.machine.board.frames;
                let image = picture(&on.machine);
                match texture {
                    Some(texture) => texture.set(image, egui::TextureOptions::NEAREST),
                    None => *texture = Some(ctx.load_texture("built-in-mac", image, egui::TextureOptions::NEAREST)),
                }
            }
        }
        let focused = ctx.memory(|m| m.has_focus(focus_id));
        let mut screen: Option<(egui::Rect, bool)> = None;
        let frame = egui::Frame::new().fill(theme::field()).inner_margin(egui::Margin::symmetric(8, 4));
        let contents = |ui: &mut Ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).color(theme::text_dim()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::access::called(ui.add(Button::new(RichText::new(tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Switch it off").on_hover_text(tr("Switch it off")).clicked() {
                        asked = Some(Asked::Stop);
                    }
                    crate::full_screen::button(ui);
                    let MacRun::Running(on) = state.as_mut() else { return };
                    if on.held {
                        ui.disable();
                    }
                    if ui.small_button(tr("Restart")).on_hover_text(tr("Switches it off and on with the disk as it was when it was run")).clicked() {
                        asked = Some(Asked::Restart);
                    }
                    let paused = on.machine.stops.paused;
                    if ui.small_button(tr(if paused { "Carry on" } else { "Pause" })).clicked() {
                        if paused {
                            on.machine.carry_on();
                        } else {
                            on.machine.stops.paused = true;
                        }
                    }
                    if on.machine.has_speaker() {
                        let muted = on.machine.muted();
                        if ui.small_button(tr(if muted { "Sound on" } else { "Mute" })).clicked() {
                            on.machine.set_muted(!muted);
                        }
                    }
                });
            });
            ui.separator();
            let MacRun::Running(on) = state.as_mut() else {
                ask_for_roms(ui, error.as_deref(), &mut asked);
                return;
            };
            ui.horizontal_wrapped(|ui| controls(ui, on, &mut asked));
            if let Some(problem) = error.as_ref() {
                ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::rainbow_mistake())).wrap());
            }
            if let Some(note) = on.note.as_ref() {
                ui.add(egui::Label::new(RichText::new(note.as_str()).color(theme::text_dim()).size(12.0)).wrap());
            }
            // Stopped, its registers and program want room under the screen.
            let under = if on.machine.stops.paused { 380.0 } else { 100.0 };
            let room = egui::vec2(ui.available_width(), (ui.available_height() - under).max(220.0));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let size = screen_size(on.machine.board.size(), egui::vec2(ui.available_width().min(room.x), room.y), ctx.pixels_per_point());
                let whole = crate::full_screen::room(ui).map(|room| screen_size(on.machine.board.size(), room, ctx.pixels_per_point()));
                let rect = ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - size.x).max(0.0) / 2.0);
                    ui.allocate_exact_size(size, egui::Sense::hover()).0
                }).inner;
                crate::full_screen::Screen::new(focus_id).sized(whole).show(ui, rect, |ui, rect, _| {
                    let response = ui.interact(rect, focus_id, egui::Sense::click_and_drag());
                    crate::access::named(&response, egui::Role::Canvas, tr("The Mac's screen: typing goes to it while it has the keyboard"));
                    if let Some(texture) = texture {
                        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    if response.contains_pointer() && ui.input(|i| i.pointer.any_pressed()) {
                        response.request_focus();
                    }
                    if focused {
                        crate::full_screen::ring(ui, rect);
                        ui.memory_mut(|m| m.set_focus_lock_filter(focus_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
                    }
                    screen = Some((rect, response.contains_pointer()));
                });
                let words = if on.held {
                    tr("The Mac has the mouse: press Esc to let it go.")
                } else if on.machine.typing() {
                    tr("Typing it in\u{2026}")
                } else if focused {
                    tr("The keys are where they are on its keyboard: Ctrl (or a Mac's own Command) is Command, and Alt is Option. Click the text to type there again.")
                } else {
                    tr("Click the screen to type on the Mac. Its pointer goes where yours does.")
                };
                ui.add(egui::Label::new(RichText::new(words).color(theme::text_faint()).size(12.0)).wrap());
                for (drive, text) in [tr("The first drive is turning"), tr("The second drive is turning")].into_iter().enumerate() {
                    if on.machine.board.iwm.busy(drive) {
                        ui.add(egui::Label::new(RichText::new(text).color(theme::text_faint()).size(12.0)));
                    }
                }
                debugger(ui, on);
            });
        };
        if fill {
            egui::CentralPanel::default().frame(frame).show(ui, contents);
        } else {
            Panel::right("mac-panel").default_size(660.0).size_range(260.0..=1600.0).resizable(true).frame(frame).show(ui, contents);
        }
        if let MacRun::Running(on) = state.as_mut() {
            if let Some((rect, over)) = screen {
                on.screen = rect;
                // The mouse is held where the screen is, so that no click of its is another thing's.
                if on.held && on.wants_keys {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(rect.center()));
                    super::arc_host::hold_mouse(&ctx, true);
                }
                // Held, the pointer can be anywhere as it clicks, and a click elsewhere takes the keyboard away.
                if std::mem::take(&mut on.wants_keys) || on.held {
                    ctx.memory_mut(|m| m.request_focus(focus_id));
                }
                let focused = ctx.memory(|m| m.has_focus(focus_id));
                on.input(&ctx, rect, over, focused);
            }
            if asked.is_some() {
                on.let_go(&ctx);
            }
            if !on.machine.stops.paused {
                ctx.request_repaint_after(Duration::from_millis(15));
            }
        }
        if let Some(asked) = asked {
            self.mac_do(index, asked);
        }
    }

    fn mac_do(&mut self, index: usize, asked: Asked) {
        match asked {
            Asked::Stop => {
                if self.mac_can_go(index) {
                    self.running.sessions.remove(index);
                    self.pending_focus = true;
                }
            }
            Asked::Restart => self.restart_mac(index),
            Asked::ChooseRoms { folder } => {
                let dialog = crate::sys_dialogs::file_dialog().set_title(tr("Macintosh ROMs"));
                let picked = if folder { dialog.pick_folder().map(|f| vec![f]) } else { dialog.add_filter(tr("ROM"), &["rom", "bin", "zip", "*"]).pick_files() };
                if let Some(picked) = picked {
                    match crate::mac_roms::choose(&picked) {
                        Ok(()) => {
                            if self.mac_on(index).is_none() {
                                self.restart_mac(index);
                            }
                        }
                        Err(problem) => self.message("Macintosh ROMs", problem),
                    }
                }
            }
            Asked::Insert(drive) => self.mac_insert(index, drive),
            Asked::Blank(drive, high) => {
                let sides = if self.mac_on(index).is_some_and(|on| on.machine.board.model.takes_800k()) { 2 } else { 1 };
                let blank = if high { Floppy::blank_high() } else { Floppy::blank(sides) };
                if self.mac_drive_free(index, drive)
                    && let Some(on) = self.mac_on(index)
                {
                    on.insert(drive, blank, tr("a blank disk").to_string(), None);
                    self.mac_remember_floppy(index, drive, None);
                }
            }
            Asked::ForgetFloppies => {
                if let Some(on) = self.mac_on(index) {
                    change(on.its(), |c| c.floppies = [None, None]);
                }
            }
            Asked::PutBack(drive) => {
                if let Some(on) = self.mac_on(index) {
                    let place = &mut on.machine.board.iwm.drives[drive];
                    if let Some(disk) = place.out.take() {
                        place.insert(disk);
                    }
                }
            }
            Asked::Save { drive, over } => self.mac_save_disk(index, drive, over),
            Asked::SaveHardDisk { over } => self.mac_save_hard_disk(index, over),
            Asked::MakeHardDisk(blocks) => self.mac_make_hard_disk(index, blocks),
            Asked::OwnHardDisk => self.mac_set_hard_disk(index, crate::mac_roms::own_hard_disk()),
            Asked::NoHardDisk => self.mac_set_hard_disk(index, None),
            Asked::ChooseHardDisk => {
                let picked = crate::sys_dialogs::file_dialog().set_title(tr("A hard disk's image")).add_filter(tr("Disk image"), &["img", "dsk", "hda", "image", "*"]).pick_file();
                let Some(path) = picked else { return };
                self.mac_choose_hard_disk(index, &path);
            }
        }
    }

    /// An image of the person's own as the hard disk, once they've said it can be written to.
    fn mac_choose_hard_disk(&mut self, index: usize, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if self.mac_on(index).is_some_and(|on| on.saved.is_some()) {
            self.message("Hard disk", tf!("{name} is a hard disk. A saved machine is given one in Retro, Machines, with Add a hard disk."));
        } else if !self.mac_on(index).is_some_and(|on| on.machine.board.model.has_scsi()) {
            self.message("Hard disk", tf!("{name} is a hard disk's image, and only a Macintosh Plus, SE or Classic can have one."));
        } else if hard_disk_file(path).is_err() {
            if is_a_volume(path) {
                return self.message("Hard disk", tf!("{name} is a hard disk's volume by itself, without the driver and partitions this Mac starts one from. Mini vMac runs those: open the file and press F9."));
            }
            self.message("Hard disk", tf!("{name} isn't the image of a whole Mac hard disk, with its driver and partitions. Limoniter can't start one that's a volume alone."));
        } else if ask("Hard disk", &tf!("The Mac will write to {name} itself as it goes, as it would to a real hard disk. Use it?")) {
            self.mac_set_hard_disk(index, Some(path.to_path_buf()));
        }
    }

    /// The Mac with a tab of its own has the same floppies in the next time it's switched on.
    fn mac_remember_floppy(&mut self, index: usize, drive: usize, path: Option<PathBuf>) {
        if let Some(on) = self.mac_on(index).filter(|on| on.own_tab) {
            change(on.its(), |c| c.floppies[drive] = path);
        }
    }

    fn restart_mac(&mut self, index: usize) {
        if self.mac_can_go(index) {
            self.mac_off_and_on(index);
        }
    }

    fn mac_off_and_on(&mut self, index: usize) {
        let Some(SessionKind::Mac { machine, run, saved, doc_id, .. }) = self.running.sessions.get_mut(index).map(|s| &mut s.kind) else { return };
        let (run, saved, doc_id) = (run.as_deref().cloned(), saved.as_ref().map(|s| s.now()), *doc_id);
        // The old one goes first, so that what its battery kept is written down for the new one to read, and its hard disk closed.
        **machine = MacRun::NeedsRom;
        let fresh = MacRun::start(run.as_ref(), run.as_ref().and_then(|run| self.mac_source(doc_id, run)), saved.as_ref(), self.speaker());
        if let SessionKind::Mac { machine, error, shown, .. } = &mut self.running.sessions[index].kind {
            *shown = u64::MAX;
            *error = match fresh {
                Ok(fresh) => {
                    **machine = fresh;
                    None
                }
                Err(problem) => Some(problem),
            };
        }
    }

    /// Whether a drive can have another disk put in it: one that's been written to and not saved is asked about.
    fn mac_drive_free(&mut self, index: usize, drive: usize) -> bool {
        let Some(on) = self.mac_on(index) else { return false };
        let name = on.labels[drive].as_ref().map(|l| l.name.clone()).unwrap_or_default();
        !on.floppy(drive).is_some_and(|d| d.changed) || ask("Macintosh", &tf!("The Mac has written to {name}, and it hasn't been saved. Put another disk in its place?"))
    }

    fn mac_insert(&mut self, index: usize, drive: usize) {
        let picked = crate::sys_dialogs::file_dialog().set_title(tr("A disk for the Mac")).add_filter(tr("Disk image"), &["dsk", "img", "image", "dc42", "*"]).pick_file();
        let Some(path) = picked else { return };
        self.mac_insert_file(index, drive, &path);
    }

    fn mac_insert_file(&mut self, index: usize, drive: usize, path: &Path) {
        let Some(on) = self.mac_on(index) else { return };
        let (name, floppy) = read_floppy(path, on.machine.board.model);
        match floppy {
            Ok(floppy) => {
                if self.mac_drive_free(index, drive)
                    && let Some(on) = self.mac_on(index)
                {
                    on.insert(drive, floppy, name, Some(path.to_path_buf()));
                    on.note = None;
                    self.mac_remember_floppy(index, drive, Some(path.to_path_buf()));
                }
            }
            Err(problem) => self.message("Macintosh", problem),
        }
    }

    /// Save disk: a floppy as the Mac has left it, over the file it came from (after asking) or as a new file.
    fn mac_save_disk(&mut self, index: usize, drive: usize, over: bool) {
        let Some(on) = self.mac_on(index) else { return };
        let label = on.labels[drive].as_ref();
        let (name, source) = (label.map(|l| l.name.clone()).unwrap_or_default(), label.and_then(|l| l.path.clone()).filter(|_| over));
        let Some(bytes) = on.floppy(drive).map(Floppy::image) else { return };
        let ending = name.rsplit_once('.').map_or("dsk", |(_, ending)| ending).to_string();
        if let Some(path) = self.mac_save(&bytes, source, &crate::running::file_stem(&name), &ending)
            && let Some(on) = self.mac_on(index)
        {
            if let Some(floppy) = on.floppy(drive) {
                floppy.changed = false;
            }
            on.labels[drive] = Some(Labelled { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: Some(path.clone()) });
            self.mac_remember_floppy(index, drive, Some(path));
        }
    }

    /// The same for a hard disk that was run from the file in front.
    fn mac_save_hard_disk(&mut self, index: usize, over: bool) {
        let Some(SessionKind::Mac { doc_id, run: Some(run), .. }) = self.running.sessions.get(index).map(|s| &s.kind) else { return };
        let (source, name) = (self.mac_source(*doc_id, run).filter(|_| over), run.name.clone());
        let Some(bytes) = self.mac_on(index).and_then(|on| on.machine.board.scsi.drives[0].as_ref()?.image().map(<[u8]>::to_vec)) else { return };
        if self.mac_save(&bytes, source, &crate::running::file_stem(&name), "img").is_some()
            && let Some(disk) = self.mac_on(index).and_then(|on| on.machine.board.scsi.drives[0].as_mut())
        {
            disk.writes = 0;
        }
    }

    /// Writes a disk over its file, after asking, or to one that's asked for; where it went.
    fn mac_save(&mut self, bytes: &[u8], source: Option<PathBuf>, stem: &str, ending: &str) -> Option<PathBuf> {
        let path = match source {
            Some(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if !ask("Save disk", &tf!("Write the disk as the Mac has left it over {name}?\n\nWhat was in the file is replaced.")) {
                    return None;
                }
                path
            }
            None => crate::sys_dialogs::file_dialog().set_title(tr("Save the disk")).set_file_name(format!("{stem}-saved.{ending}")).add_filter(tr("Disk image"), &[ending]).save_file()?,
        };
        if let Err(problem) = crate::codec::write_file(&path, bytes) {
            self.message("Save disk", tf!("The disk couldn't be saved: {problem}"));
            return None;
        }
        // A disk image open in Limoniter's browser is shown again as it is now.
        for doc in self.docs.iter_mut().filter(|d| d.path.as_deref() == Some(path.as_path())) {
            if let Some(browser) = doc.browser.as_mut() {
                let _ = browser.reopen(bytes.to_vec());
            }
        }
        Some(path)
    }

    /// Makes Limoniter's own hard disk for it, blank, and puts it in.
    fn mac_make_hard_disk(&mut self, index: usize, blocks: u32) {
        let Some(path) = crate::mac_roms::own_hard_disk() else { return };
        if path.exists() && !ask("Hard disk", tr("The Mac's hard disk is replaced by a blank one, and everything on it is lost. Go on?")) {
            return;
        }
        if !self.mac_can_go(index) {
            return;
        }
        // The machine lets go of the old one first: Windows won't replace a file that's open.
        if let Some(on) = self.mac_on(index) {
            on.machine.board.scsi.drives[0] = None;
        }
        let made = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| open_alone(&path, true)).and_then(|file| {
            let file = file.ok_or_else(|| std::io::Error::other(tr("it's in another Mac that's on")))?;
            file.set_len(0)?;
            file.set_len(u64::from(blocks) * hard_disk::BLOCK as u64)
        });
        match made {
            Ok(()) => {
                crate::mac_roms::change(|c| c.hard_disk = Some(path));
                self.mac_off_and_on(index);
            }
            Err(e) => self.message("Hard disk", tf!("The hard disk couldn't be made: {e}")),
        }
    }

    /// Chooses the hard disk, which a Mac only looks for as it starts, so it's switched off and on.
    fn mac_set_hard_disk(&mut self, index: usize, path: Option<PathBuf>) {
        if self.mac_can_go(index) {
            crate::mac_roms::change(|c| c.hard_disk = path);
            self.mac_off_and_on(index);
        }
    }

    /// For a screenshot: the built-in Mac runs on for a number of frames.
    pub(super) fn run_mac_frames_for_screenshot(&mut self, frames: usize) {
        for session in &mut self.running.sessions {
            if let SessionKind::Mac { machine, .. } = &mut session.kind
                && let MacRun::Running(on) = machine.as_mut()
            {
                (0..frames).for_each(|_| on.machine.frame());
            }
        }
    }

    /// For a screenshot: its mouse clicked at a place on its screen ("x/y", twice for "x/y/2"), or the machine stopped where it is, for
    /// the debugger ("stop").
    pub(super) fn click_on_mac_for_screenshot(&mut self, what: &str) {
        for session in &mut self.running.sessions {
            if let SessionKind::Mac { machine, .. } = &mut session.kind
                && let MacRun::Running(on) = machine.as_mut()
            {
                let numbers: Vec<i32> = what.split('/').filter_map(|n| n.parse().ok()).collect();
                let [x, y, times @ ..] = numbers.as_slice() else {
                    on.machine.step();
                    continue;
                };
                on.machine.point_at(Some((*x, *y)));
                for _ in 0..times.first().copied().unwrap_or(1) {
                    on.machine.mouse_button(true);
                    on.machine.mouse_button(false);
                }
                (0..400).for_each(|_| on.machine.frame());
            }
        }
    }
}

fn is_floppy(path: &Path) -> bool {
    // A floppy's image with its tags and DiskCopy's header on it is no bigger than this.
    std::fs::metadata(path).is_ok_and(|m| m.len() <= 2 << 20) && std::fs::read(path).is_ok_and(|bytes| Floppy::new(&bytes).is_some())
}

fn is_a_hard_disk(path: &Path) -> bool {
    start_of(path).is_some_and(|head| crate::classic_mac::is_hard_disk(&head))
}

fn is_a_volume(path: &Path) -> bool {
    start_of(path).is_some_and(|head| crate::classic_mac::is_volume(&head))
}

fn start_of(path: &Path) -> Option<[u8; 1536]> {
    use std::io::Read;
    let mut head = [0; 1536];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).ok().map(|()| head)
}

/// Whether a file is a whole hard disk's image, or a blank.
fn hard_disk_file(path: &Path) -> Result<(), ()> {
    use std::io::Read;
    let mut head = vec![0; 2048];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).map_err(|_| ())?;
    if head.iter().all(|b| *b == 0) || crate::classic_mac::is_hard_disk(&head) { Ok(()) } else { Err(()) }
}

fn ask_for_roms(ui: &mut Ui, problem: Option<&str>, asked: &mut Option<Asked>) {
    ui.add(egui::Label::new(RichText::new(tr("The Mac needs its ROM, which Limoniter can't include: it's under Apple's copyright. Choose the ROM of your own Macintosh 128K, 512K, Plus, SE or Classic, as one file, loose or in a ZIP archive. Limoniter knows each by its own checksum.")).color(theme::text_dim())).wrap());
    if let Some(problem) = problem {
        ui.add(egui::Label::new(RichText::new(problem).color(theme::rainbow_mistake())).wrap());
    }
    ui.add_space(6.0);
    if ui.button(tr("Choose the ROM files\u{2026}")).clicked() {
        *asked = Some(Asked::ChooseRoms { folder: false });
    }
    if ui.button(tr("Choose a folder they're in\u{2026}")).on_hover_text(tr("Looks through the folder, and the folders in it, ZIP archives too")).clicked() {
        *asked = Some(Asked::ChooseRoms { folder: true });
    }
}

/// The row of what it's made of and what's in it.
fn controls(ui: &mut Ui, on: &mut Running, asked: &mut Option<Asked>) {
    if on.held {
        ui.disable();
    }
    let chosen = setup(on.its());
    let model = on.machine.board.model;
    let list = egui::ComboBox::from_id_salt("mac-model").selected_text(model.name()).show_ui(ui, |ui| {
        for choice in chosen.models() {
            if ui.selectable_label(choice == model, choice.name()).clicked() && choice != model {
                change(on.its(), |c| c.model = Some(choice));
                *asked = Some(Asked::Restart);
            }
        }
        ui.separator();
        for rom in chosen.there().into_iter().filter(|r| r.models.contains(&model)) {
            if ui.selectable_label(chosen.rom_for(model) == Some(rom), tf!("ROM: {}", rom.name)).clicked() && chosen.rom_for(model) != Some(rom) {
                change(on.its(), |c| c.using = Some(rom.sum));
                *asked = Some(Asked::Restart);
            }
        }
        if ui.selectable_label(false, tr("Another ROM\u{2026}")).clicked() {
            *asked = Some(Asked::ChooseRoms { folder: false });
        }
    });
    crate::access::named(&list.response, egui::Role::ComboBox, &tf!("The Mac: {}", model.name()));
    list.response.on_hover_text(tr("Which Mac it is, and its ROM: choosing another switches it off and on"));
    if model.memory().len() > 1 {
        let size = crate::machine_settings::mac_memory;
        let memory = chosen.memory(model);
        let list = egui::ComboBox::from_id_salt("mac-memory").width(60.0).selected_text(size(memory)).show_ui(ui, |ui| {
            for choice in model.memory() {
                if ui.selectable_label(*choice == memory, size(*choice)).clicked() && *choice != memory {
                    change(on.its(), |c| c.kilobytes = Some(*choice));
                    *asked = Some(Asked::Restart);
                }
            }
        });
        crate::access::named(&list.response, egui::Role::ComboBox, &tf!("Memory: {}", size(memory)));
        list.response.on_hover_text(tr("Its memory. With more, it takes longer over testing it as it starts, as the real one did"));
    }
    if let Some(screen) = on.machine.board.v8.as_ref().map(|v8| v8.monitor).filter(|_| model.screens().len() > 1) {
        let list = egui::ComboBox::from_id_salt("mac-screen").selected_text(screen.name()).show_ui(ui, |ui| {
            for choice in model.screens().iter().copied() {
                if ui.selectable_label(choice == screen, choice.name()).clicked() && choice != screen {
                    change(on.its(), |c| c.screen = Some(choice));
                    *asked = Some(Asked::Restart);
                }
            }
        });
        crate::access::named(&list.response, egui::Role::ComboBox, &tf!("The screen: {}", screen.name()));
        list.response.on_hover_text(tr("The screen that's plugged in: choosing another switches the Mac off and on"));
    }
    crate::fit::menu_button(ui, tr("Press\u{2026}"), |ui| {
        if ui.button(tr("Caps Lock")).clicked() {
            let down = on.machine.board.keys_down() >> keys::CAPS_LOCK & 1 != 0;
            on.machine.key(keys::CAPS_LOCK, !down);
            ui.close();
        }
        if ui.button(tr("Enter, on the number pad")).clicked() {
            on.machine.press(keys::ENTER);
            ui.close();
        }
        if ui.button(tr("Type what's on the clipboard")).clicked() {
            on.wants_keys = true;
            if let Some(text) = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()) {
                on.machine.type_text(&text.replace("\r\n", "\n"));
            }
            ui.close();
        }
        if ui.button(tr("Hold the mouse")).on_hover_text(tr("Gives it the mouse until Esc is pressed, for a game that moves by it")).clicked() {
            on.held = true;
            on.wants_keys = true;
            ui.close();
        }
        ui.separator();
        if ui.button(tr("The reset button")).on_hover_text(tr("Half of the programmer's switch on its side: the Mac starts again, with the disks left in")).clicked() {
            on.machine.reset();
            ui.close();
        }
        if ui.button(tr("The interrupt button")).on_hover_text(tr("The other half, which stops the program for a debugger such as MacsBug, if the Mac has one in. Without one it's an error, and the Mac has to start again")).clicked() {
            on.machine.interrupt();
            ui.close();
        }
    });
    if model == Model::Classic && ui.small_button(tr("Start from its ROM")).on_hover_text(tr("A Classic has a System disk in its ROM. This starts it again with Command, Option, X and O held, which starts it from that")).clicked() {
        on.machine.start_from_rom();
        on.note = None;
    }
    crate::fit::menu_button(ui, tr("Disks\u{2026}"), |ui| {
        for (drive, words, blank, blank_high) in [
            (0, tr("Put a disk in the first drive\u{2026}"), tr("A blank disk in the first drive"), tr("A blank 1.4 MB disk in the first drive")),
            (1, tr("Put a disk in the second drive\u{2026}"), tr("A blank disk in the second drive"), tr("A blank 1.4 MB disk in the second drive")),
        ] {
            let empty = on.machine.board.iwm.drives[drive].disk.is_none();
            let why = tr("The drive has a disk in it: the Mac puts it out itself, by dragging it to the Trash or with Command and E");
            if ui.add_enabled(empty, Button::new(words)).on_disabled_hover_text(why).clicked() {
                *asked = Some(Asked::Insert(drive));
                ui.close();
            }
            if ui.add_enabled(empty, Button::new(blank)).on_hover_text(tr("The Mac asks whether to initialize it")).on_disabled_hover_text(why).clicked() {
                *asked = Some(Asked::Blank(drive, false));
                ui.close();
            }
            if model.takes_high() && ui.add_enabled(empty, Button::new(blank_high)).on_hover_text(tr("The Mac asks whether to initialize it")).on_disabled_hover_text(why).clicked() {
                *asked = Some(Asked::Blank(drive, true));
                ui.close();
            }
        }
        if on.own_tab && chosen.floppies.iter().any(Option::is_some) && ui.button(tr("Forget these disks")).on_hover_text(tr("The disks that are in stay in, but the next time the Mac is switched on its drives are empty. The files aren't touched")).clicked() {
            *asked = Some(Asked::ForgetFloppies);
            ui.close();
        }
    });
    if model.has_scsi() && !on.hard_disk_run && on.saved.is_none() {
        hard_disk_menu(ui, chosen.hard_disk.as_deref(), asked);
    }
    for drive in 0..2 {
        let Some(label) = &on.labels[drive] else { continue };
        let place = &on.machine.board.iwm.drives[drive];
        if place.disk.is_none()
            && place.out.is_some()
            && ui.small_button(tf!("Put {} back in", label.name)).on_hover_text(tr("The Mac has put this disk out")).clicked()
        {
            *asked = Some(Asked::PutBack(drive));
        }
        if place.disk.as_ref().or(place.out.as_ref()).is_some_and(|d| d.changed) {
            let file = label.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            save_button(ui, &tf!("Save {}", label.name), file, |over| *asked = Some(Asked::Save { drive, over }));
        }
    }
    if on.hard_disk_changed() {
        save_button(ui, tr("Save the hard disk"), Some(tr("the file it was run from").to_string()), |over| *asked = Some(Asked::SaveHardDisk { over }));
    }
}

/// A button that saves a disk as a new file, or with a file it came from, a menu with both ways.
fn save_button(ui: &mut Ui, words: &str, file: Option<String>, mut save: impl FnMut(bool)) {
    let Some(name) = file else {
        if ui.small_button(format!("{words}\u{2026}")).on_hover_text(tr("Saves the disk as the Mac has left it, as a new file")).clicked() {
            save(false);
        }
        return;
    };
    crate::fit::menu_button(ui, format!("{words}\u{2026}"), |ui| {
        if ui.button(tf!("Over {name}\u{2026}")).on_hover_text(tr("Writes the disk as the Mac has left it over the file it came from, after asking")).clicked() {
            save(true);
            ui.close();
        }
        if ui.button(tr("As a new file\u{2026}")).clicked() {
            save(false);
            ui.close();
        }
    });
}

fn hard_disk_menu(ui: &mut Ui, chosen: Option<&Path>, asked: &mut Option<Asked>) {
    crate::fit::menu_button(ui, tr("Hard disk\u{2026}"), |ui| {
        let own = crate::mac_roms::own_hard_disk();
        let name = chosen.map(|p| if own.as_deref() == Some(p) { tr("its own").to_string() } else { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() });
        if let Some(name) = &name {
            ui.label(RichText::new(tf!("In it: {name}")).color(theme::text_dim()).size(12.0));
        }
        if own.as_ref().is_some_and(|p| p.exists()) && chosen != own.as_deref() && ui.button(tr("Use its own")).clicked() {
            *asked = Some(Asked::OwnHardDisk);
            ui.close();
        }
        for (blocks, words) in hard_disk::SIZES.into_iter().zip([tr("Make a blank one: 20 MB"), tr("Make a blank one: 40 MB"), tr("Make a blank one: 80 MB")]) {
            if ui.button(words).on_hover_text(tr("The size of one Apple sold. Start the Mac from a disk with Apple HD SC Setup on it, and initialize the hard disk with that; then copy a System Folder to it, and it starts from there")).clicked() {
                *asked = Some(Asked::MakeHardDisk(blocks));
                ui.close();
            }
        }
        if ui.button(tr("Use an image of your own\u{2026}")).clicked() {
            *asked = Some(Asked::ChooseHardDisk);
            ui.close();
        }
        if chosen.is_some() && ui.button(tr("Take it out")).on_hover_text(tr("What's on it is kept")).clicked() {
            *asked = Some(Asked::NoHardDisk);
            ui.close();
        }
    });
}

impl Running {
    /// The PC's mouse goes back to being its own, and every key held is let go.
    fn let_go(&mut self, ctx: &Context) {
        if self.held {
            super::arc_host::hold_mouse(ctx, false);
            self.held = false;
        }
        self.machine.point_at(None);
        let caps = self.machine.board.keys_down() >> keys::CAPS_LOCK & 1 != 0;
        self.machine.release_all();
        // Caps Lock stays down by itself.
        if caps {
            self.machine.key(keys::CAPS_LOCK, true);
        }
        self.had_keys = false;
    }

    /// This frame's typing and mouse, for a screen at `rect` with the PC's pointer over it or not.
    fn input(&mut self, ctx: &Context, rect: egui::Rect, over: bool, focused: bool) {
        let (events, modifiers, at, window_focused) = ctx.input(|i| (i.events.clone(), i.modifiers, i.pointer.hover_pos(), i.focused));
        if !(focused && window_focused) && (self.had_keys || self.held) {
            self.let_go(ctx);
        }
        let held = self.held;
        // The Mac's own pointer stands for the PC's while it's over the screen.
        if (held || over) && !self.machine.stops.paused {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        let (width, height) = self.machine.board.size();
        let on_screen = |at: egui::Pos2| {
            let part = (at - rect.min) / rect.size();
            ((part.x * width as f32) as i32, (part.y * height as f32) as i32)
        };
        self.machine.point_at(at.filter(|_| over && !held).map(on_screen));
        for event in events {
            match event {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } => {
                    // One let go of anywhere is let go of, or it would stay down.
                    if pressed && !held && !(over && rect.contains(pos)) {
                        continue;
                    }
                    self.had_keys = true;
                    if held {
                        self.machine.hold_button(pressed);
                    } else {
                        self.machine.mouse_button(pressed);
                    }
                }
                egui::Event::MouseMoved(by) if held => self.machine.move_mouse(by.x.round() as i32, by.y.round() as i32),
                egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } if held => {
                    self.let_go(ctx);
                    return;
                }
                egui::Event::Key { key, physical_key, pressed, repeat: false, .. } if focused => {
                    if let Some(key) = mac_key(physical_key.unwrap_or(key)) {
                        self.machine.key(key, pressed);
                        self.had_keys = true;
                    }
                }
                // Ctrl with C, X and V come as these, and are the Mac's own Copy, Cut and Paste.
                egui::Event::Copy if focused => self.with_command('c'),
                egui::Event::Cut if focused => self.with_command('x'),
                egui::Event::Paste(_) if focused => self.with_command('v'),
                _ => {}
            }
        }
        // What's being typed in has Shift for itself.
        if focused && window_focused && !self.machine.typing() {
            for (key, down) in [(keys::SHIFT, modifiers.shift), (keys::COMMAND, modifiers.command), (keys::OPTION, modifiers.alt)] {
                if down || self.had_keys {
                    self.machine.key(key, down);
                    self.had_keys |= down;
                }
            }
        }
    }

    fn with_command(&mut self, c: char) {
        self.machine.key(keys::COMMAND, true);
        self.machine.press(keys::key_for(c).map_or(0, |k| k.0));
        self.had_keys = true;
    }
}

#[cfg(test)]
#[path = "mac_host_tests.rs"]
mod tests;

//! The window's side of the built-in PC: a panel beside the disk or program it was run from, with its screen (which
//! takes the keyboard when clicked), the model and its ROMs, the two floppy drives, the hard disk of a saved machine,
//! and the debugger: the registers, stepping, breakpoints, memory and the I/O ports' log.
//!
//! F9 runs a PC floppy image as it is; a .COM goes on a floppy with the DOS disk the person has chosen (with an
//! AUTOEXEC.BAT that runs it), or without one on a floppy that Limoniter's own loader starts.

use super::run_host::{Session, SessionKind};
use super::*;
use crate::i18n::{tf, tr};
use crate::floppy_drives::{Act, Drive, Drives, Floppy};
use crate::pc::fdc::{DriveKind, Geometry};
use crate::pc::machine::{Config, Display, Model, Pc, Snapshot};
use crate::running::{Format, Machine, Runnable};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

pub(super) const TARGET_NAME: &str = "Built-in PC";

/// Whether the built-in PC takes this; if not, why not.
pub(super) fn takes(run: &Runnable) -> Result<(), String> {
    if run.machine != Machine::Pc {
        return Err(tf!("The built-in PC doesn't run {} programs.", run.machine.name()));
    }
    match run.format {
        Format::Img | Format::Com => Ok(()),
        _ => Err(tr("The built-in PC runs floppy images and .COM programs.").into()),
    }
}

/// Whether the PC's screen has the keyboard: then every key is the PC's, the function keys too, except Ctrl+Tab.
pub(super) fn has_keys(ctx: &Context) -> bool {
    use egui::{Event, Key};
    let not_its = |event: &Event| matches!(event, Event::Key { key, modifiers, .. } if *key == Key::Tab && modifiers.ctrl);
    ctx.memory(|m| m.has_focus(focus_id())) && !ctx.input(|i| i.events.iter().any(not_its))
}

fn focus_id() -> egui::Id {
    egui::Id::unique("built-in-pc-screen")
}

/// Its drives, and the kinds they may be: the first is whichever the disk put in needs.
const DRIVES: [&str; 2] = ["A", "B"];

fn kinds() -> [&'static str; 5] {
    [tr("Any"), "5.25\" DSDD", "5.25\" HD", "3.5\" DSDD", "3.5\" HD"]
}

/// Whether a drive of this kind takes a disk of this shape.
fn suits(kind: usize, geometry: Geometry) -> bool {
    let needs = DriveKind::for_geometry(geometry);
    match kind {
        1 => needs == DriveKind::Dd525,
        2 => needs == DriveKind::Hd525,
        3 => needs == DriveKind::Dd35,
        4 => matches!(needs, DriveKind::Hd35 | DriveKind::Dd35),
        _ => true,
    }
}

/// One that's switched on.
pub(super) struct PcRun {
    pub pc: Box<Pc>,
    /// Its floppy drives and what's in them.
    drives: Drives,
    /// The floppy it was started with, for Restart.
    first_floppy: Vec<u8>,
    note: Option<String>,
    speaker: Option<crate::speaker::Speaker>,
    muted: AtomicBool,
    snapshot: Option<Box<Snapshot>>,
    /// The saved machine it is, with its lock and its hard disks' files (and their lengths) to write back to.
    saved: Option<(crate::machine_store::Saved, crate::machine_store::Lock)>,
    disk_files: Vec<(usize, PathBuf, usize)>,
    /// The hard disk image it was started with, if it isn't a saved machine.
    own_disk: Option<PathBuf>,
    /// No other machine here has its disks. Let go of after they've been written.
    _claims: Vec<crate::disk_take::Claim>,
    kept: Instant,
    /// The modifiers held, as last given to the PC.
    shift: bool,
    ctrl: bool,
    alt: bool,
    held: Vec<u8>,
    /// The mouse is the PC's alone, until F12 lets it go, and its buttons.
    mouse_held: bool,
    buttons: [bool; 2],
    break_at: String,
    memory_at: String,
    log_shown: bool,
    debugger: bool,
}

impl PcRun {
    /// Lets go of the mouse and keys before it's drawn in another window.
    pub(super) fn leave_window(&mut self, ctx: &Context) {
        self.let_go(ctx);
    }

    pub(super) fn holds_mouse(&self) -> bool {
        self.mouse_held
    }

    /// The PC alone, for tests.
    #[cfg(test)]
    pub(super) fn take_pc(&mut self) -> Box<Pc> {
        std::mem::replace(&mut self.pc, Box::new(Pc::new(Config::new(Model::Ibm5150))))
    }

    /// A PC for a program: which model and memory from the saved machine or the person's choice, the floppy made,
    /// and the saved machine's hard disks on it, or one of the person's own, which it starts from with no floppy.
    pub(super) fn start(run: &Runnable, saved: Option<crate::machine_store::Saved>, own_disk: Option<PathBuf>, speaker: Option<crate::speaker::Speaker>) -> Result<PcRun, String> {
        if own_disk.is_none() {
            takes(run)?;
        }
        let lock = saved.as_ref().map(crate::machine_store::Lock::acquire).transpose()?;
        let chosen = crate::pc_roms::chosen();
        let setting = |key: &str| saved.as_ref().and_then(|s| s.setting(key).map(str::to_string));
        let model = setting("model").and_then(|m| Model::from_id(&m)).or(chosen.model).unwrap_or(Model::Ibm5160);
        // The PCjr has nowhere for a hard disk.
        let instead = own_disk.is_some() && model == Model::Pcjr;
        let model = if instead { Model::Ibm5160 } else { model };
        let mut config = Config::new(model);
        config.roms = if setting("roms").as_deref() == Some("own") { crate::pc::machine::Roms::Own } else { chosen.roms_for(model) };
        config.composite = match setting("composite").as_deref() {
            Some("old") => Some(crate::pc::cga::Output::CompositeOld),
            Some("new") => Some(crate::pc::cga::Output::CompositeNew),
            _ => None,
        };
        if let Some(memory) = setting("memory").and_then(|m| m.parse().ok()) {
            config.memory_kb = memory;
        }
        if let Some(display) = setting("display").and_then(|d| Display::from_id(&d)).or(chosen.display.filter(|_| saved.is_none())) {
            config.display = display;
        }
        if let Some(speaker) = &speaker {
            config.sample_rate = speaker.rate;
        }
        let cards: Vec<String> = match setting("cards") {
            Some(c) => c.split_whitespace().map(str::to_string).collect(),
            None if saved.is_none() => chosen.cards.clone(),
            None => Vec::new(),
        };
        let rate = config.sample_rate;
        let blaster = crate::pc::blaster::Settings::default();
        let environment = cards.iter().any(|c| c == "blaster").then(|| blaster.blaster());
        let (floppy, note) = if own_disk.is_some() {
            (Vec::new(), instead.then(|| tr("The PCjr has nowhere for a hard disk, so this is an IBM XT.").to_string()))
        } else {
            floppy_for(run, chosen.dos_disk.as_deref(), environment.as_deref())?
        };
        let mut pc = Box::new(Pc::new(config));
        for card in &cards {
            match card.as_str() {
                "adlib" => pc.plug(Box::new(crate::pc::adlib::AdLib::new(rate))),
                "blaster" => pc.plug(Box::new(crate::pc::blaster::Blaster::new(blaster, rate))),
                "mpu401" => pc.plug(Box::new(crate::pc::mpu401::Mpu401::new(rate))),
                _ => {}
            }
        }
        let kept = if chosen.drives.is_empty() { vec![Some(0); 2] } else { chosen.drives.clone() };
        let mut drives = Drives { all: kept.into_iter().chain([None, None]).take(2).map(|kind| kind.map(|kind| Drive { kind, ..Drive::default() })).collect(), added: false };
        let first = drives.all[0].get_or_insert_default();
        // A drive that doesn't take the disk it's started with gives way to one that does.
        if Geometry::from_size(floppy.len()).is_some_and(|shape| !suits(first.kind, shape)) {
            first.kind = 0;
        }
        if !floppy.is_empty() {
            drives.put(0, Floppy::loose(run.name.clone(), std::sync::Arc::new(floppy.clone())));
        }
        pc.set_floppies(drives.there().len() as u8);
        if !floppy.is_empty() && !pc.insert_floppy(0, floppy.clone(), false) {
            return Err(tr("The built-in PC's drives don't take a floppy of that size.").into());
        }
        let (mut disk_files, mut claims) = (Vec::new(), Vec::new());
        let disks = saved.as_ref().map(|saved| saved.disk_paths()).or_else(|| own_disk.clone().map(|disk| vec![disk])).unwrap_or_default();
        for (unit, path) in disks.into_iter().take(2).enumerate() {
            claims.push(crate::disk_take::Claim::on(&path)?);
            let bytes = std::fs::read(&path).map_err(|e| tf!("{} couldn't be read: {e}", path.display()))?;
            let length = bytes.len();
            let geometry = crate::pc::hdc::HdGeometry::of_image(&bytes);
            let disk = crate::pc::hdc::HardDisk::from_image(bytes, geometry).ok_or_else(|| tf!("{} isn't a hard disk the PC can use.", path.display()))?;
            pc.attach_hard_disk(unit, disk);
            disk_files.push((unit, path, length));
        }
        Ok(PcRun {
            pc,
            drives,
            first_floppy: floppy,
            note,
            speaker,
            muted: AtomicBool::new(false),
            snapshot: None,
            saved: saved.zip(lock),
            disk_files,
            own_disk,
            _claims: claims,
            kept: Instant::now(),
            shift: false,
            ctrl: false,
            alt: false,
            held: Vec::new(),
            mouse_held: false,
            buttons: [false; 2],
            break_at: String::new(),
            memory_at: String::new(),
            log_shown: false,
            debugger: false,
        })
    }

    /// Its drives' names and the floppies in them, for the Machines panel.
    pub(super) fn floppy_labels(&self) -> Vec<(String, Option<String>)> {
        self.drives.there().into_iter().map(|(n, disk)| (format!("{}:", DRIVES[n]), disk)).collect()
    }

    /// Puts a disk in a drive, or says why it can't be.
    fn put(&mut self, n: usize, disk: Floppy) -> Result<(), String> {
        let shape = Geometry::from_size(disk.bytes.len()).ok_or_else(|| tr("The built-in PC's drives don't take a floppy of that size."))?;
        let kind = self.drives.kinds()[n].ok_or_else(|| tr("There's no such drive."))?;
        if !suits(kind, shape) {
            return Err(tf!("{} is a {}K disk, which a {} drive doesn't take: change {}:'s kind under DISKS.", disk.name, shape.bytes() / 1024, kinds()[kind], DRIVES[n]));
        }
        self.pc.insert_floppy(n, disk.bytes.to_vec(), false);
        self.drives.put(n, disk);
        Ok(())
    }

    /// Takes a disk out, with what the PC has written to it: that's on the disk that goes back in, not in its file.
    fn eject(&mut self, n: usize) {
        if let Some(out) = self.pc.eject_floppy(n)
            && out.dirty
            && let Some(Some(Drive { disk: Some(disk), .. })) = self.drives.all.get_mut(n)
        {
            *disk = Floppy::loose(std::mem::take(&mut disk.name), std::sync::Arc::new(out.data));
        }
        self.drives.take_out(n);
    }

    /// What the box of drives asked for, but for choosing a disk.
    fn drive_act(&mut self, n: usize, act: Act) -> Result<(), String> {
        match act {
            Act::Add => {
                self.drives.all[n] = Some(Drive::default());
                self.drives.added = true;
            }
            Act::Disconnect => {
                self.eject(n);
                self.drives.all[n] = None;
            }
            Act::Kind(kind) => {
                let shape = self.pc.floppy(n).map(|disk| disk.geometry);
                if shape.is_some_and(|shape| !suits(kind, shape)) {
                    self.eject(n);
                }
                if let Some(Some(drive)) = self.drives.all.get_mut(n) {
                    drive.kind = kind;
                }
            }
            Act::Reinsert => {
                self.eject(n);
                if let Some(disk) = self.drives.all[n].as_ref().and_then(|drive| drive.last.as_ref()).map(Floppy::again) {
                    self.put(n, disk)?;
                }
            }
            Act::Eject => self.eject(n),
            Act::Reset => {
                self.drives.added = false;
                self.pc.ctrl_alt_del();
            }
            Act::Insert | Act::New(_) | Act::CdInsert | Act::CdReinsert | Act::CdEject | Act::CdHost(_) => {}
        }
        self.pc.set_floppies(self.drives.there().len() as u8);
        Ok(())
    }

    /// Whether it's a saved machine, whose hard disks it has open.
    pub(super) fn is_saved(&self) -> bool {
        self.saved.is_some()
    }

    /// Puts a floppy dropped on it in the Machines panel in a drive, counting those that are there.
    pub(super) fn insert(&mut self, drive: usize, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let (n, _) = self.drives.there().into_iter().nth(drive).ok_or_else(|| tr("There's no such drive."))?;
        self.put(n, Floppy::loose(name, std::sync::Arc::new(bytes)))
    }

    pub(super) fn heard(&self) -> bool {
        self.speaker.is_some() && !self.muted.load(Relaxed)
    }

    pub(super) fn hush(&self, on: bool) {
        self.muted.store(on, Relaxed);
    }

    /// The hard disks written back to their files, if they've been written to.
    fn keep_disks(&mut self) -> Result<(), String> {
        for (unit, path, length) in &self.disk_files {
            let Some(hdc) = self.pc.board_mut().hdc.as_mut() else { continue };
            let Some(disk) = hdc.disks[*unit].as_mut().filter(|d| !d.changed.is_empty()) else { continue };
            std::fs::OpenOptions::new().write(true).open(path).and_then(|mut file| disk.keep(&mut file, *length)).map_err(|e| tf!("{} couldn't be written: {e}", path.display()))?;
        }
        Ok(())
    }

    /// Every few seconds: the saved machine's lock kept, and its disks written.
    fn keep(&mut self) -> Option<String> {
        if self.kept.elapsed() < Duration::from_secs(3) {
            return None;
        }
        self.kept = Instant::now();
        if let Some((_, lock)) = self.saved.as_mut() {
            lock.keep();
        }
        self.keep_disks().err()
    }

    fn play(&mut self) {
        let sound = self.pc.take_sound();
        if let Some(speaker) = &self.speaker
            && !self.muted.load(Relaxed)
        {
            for [l, r] in sound {
                speaker.push(l, r);
            }
        }
    }

    /// Every key held let go.
    fn let_go(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.mouse_held) {
            super::arc_host::hold_mouse(ctx, false);
            self.buttons = [false; 2];
            self.pc.mouse(0, 0, self.buttons);
        }
        for code in std::mem::take(&mut self.held) {
            self.pc.key(code, false);
        }
        use crate::pc::keyboard::{ALT, CTRL, LEFT_SHIFT};
        for (code, held) in [(LEFT_SHIFT, &mut self.shift), (CTRL, &mut self.ctrl), (ALT, &mut self.alt)] {
            if *held {
                self.pc.key(code, false);
                *held = false;
            }
        }
    }

    /// This frame's typing, for a screen that has the keyboard or not.
    fn input(&mut self, ctx: &Context, focused: bool) {
        let (events, modifiers, window_focused) = ctx.input(|i| (i.events.clone(), i.modifiers, i.focused));
        if !(focused && window_focused) {
            if !self.held.is_empty() || self.shift || self.ctrl || self.alt || self.mouse_held {
                self.let_go(ctx);
            }
            return;
        }
        use crate::pc::keyboard::{ALT, CTRL, LEFT_SHIFT, set1_code};
        for (code, now, held) in [(LEFT_SHIFT, modifiers.shift, &mut self.shift), (CTRL, modifiers.ctrl, &mut self.ctrl), (ALT, modifiers.alt, &mut self.alt)] {
            if now != *held {
                self.pc.key(code, now);
                *held = now;
            }
        }
        for event in events {
            match event {
                egui::Event::MouseMoved(by) if self.mouse_held => {
                    self.pc.mouse(by.x.round() as i32, by.y.round() as i32, self.buttons);
                    continue;
                }
                egui::Event::PointerButton { button, pressed, .. } if self.mouse_held => {
                    match button {
                        egui::PointerButton::Primary => self.buttons[0] = pressed,
                        egui::PointerButton::Secondary => self.buttons[1] = pressed,
                        _ => {}
                    }
                    self.pc.mouse(0, 0, self.buttons);
                    continue;
                }
                // The PC's keyboard has no F12, so it's free to let the mouse go.
                egui::Event::Key { key: egui::Key::F12, pressed: true, .. } if self.mouse_held => {
                    self.let_go(ctx);
                    return;
                }
                _ => {}
            }
            if let egui::Event::Key { key, physical_key, pressed, repeat, .. } = event
                && let Some(code) = set1_code(physical_key.unwrap_or(key))
            {
                // The PC's keyboard repeats a held key itself, as the host's does.
                if pressed {
                    self.pc.key(code, true);
                    if !repeat && !self.held.contains(&code) {
                        self.held.push(code);
                    }
                } else {
                    self.pc.key(code, false);
                    self.held.retain(|c| *c != code);
                }
            }
        }
    }
}

impl Drop for PcRun {
    fn drop(&mut self) {
        let _ = self.keep_disks();
    }
}

/// The floppy a program goes in on, and something to say about it.
fn floppy_for(run: &Runnable, dos: Option<&std::path::Path>, blaster: Option<&str>) -> Result<(Vec<u8>, Option<String>), String> {
    if run.format == Format::Img {
        return Ok((run.bytes.to_vec(), None));
    }
    let name = crate::machine_launch::dos_name(&run.name);
    if let Some(dos) = dos {
        let image = std::fs::read(dos).map_err(|e| tf!("The DOS disk {} couldn't be read: {e}", dos.display()))?;
        return Ok((with_dos(image, &name, &run.bytes, blaster)?, None));
    }
    let disk = crate::pc::loader::com_floppy(&name, &run.bytes)?;
    Ok((disk, Some(tr("It's started by Limoniter's own loader, which answers only a few of DOS's calls. Choose a DOS disk for more.").into())))
}

/// A fresh copy of a DOS disk with a program on it, and an AUTOEXEC.BAT that runs it.
fn with_dos(dos: Vec<u8>, name: &str, program: &[u8], blaster: Option<&str>) -> Result<Vec<u8>, String> {
    use crate::media::write::{Addition, writer};
    let there = crate::media::open(std::sync::Arc::new(dos.clone()), "dos.img").and_then(|v| v.list(None)).map_err(|e| tf!("The DOS disk couldn't be read: {e}"))?;
    let mut volume = writer("dos.img", dos)?;
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    volume.add(None, &Addition { name: name.to_string(), bytes: program.to_vec(), ..Default::default() })?;
    // A Sound Blaster is told of as programs look for it.
    let batch = match blaster {
        Some(b) => format!("SET BLASTER={b}\r\n{stem}\r\n"),
        None => format!("{stem}\r\n"),
    };
    // A DOS disk may have its own AUTOEXEC.BAT: ours replaces it on the copy.
    for old in there.iter().filter(|e| e.name.eq_ignore_ascii_case("AUTOEXEC.BAT") || e.name.eq_ignore_ascii_case(name)) {
        volume.delete(None, old)?;
    }
    volume.add(None, &Addition { name: "AUTOEXEC.BAT".into(), bytes: batch.into_bytes(), ..Default::default() })?;
    Ok(volume.bytes().to_vec())
}

impl Limoniter {
    pub(super) fn run_pc(&mut self, run: Runnable) -> Result<(), String> {
        takes(&run)?;
        match self.machine_decision(Machine::Pc, &run) {
            super::machine_host::Decision::Fresh => self.run_pc_with(run, None),
            super::machine_host::Decision::Saved(saved) => self.run_pc_with(run, Some(*saved)),
            super::machine_host::Decision::Asking => {
                self.machine_question_for_built_in_pc();
                Ok(())
            }
        }
    }

    pub(super) fn run_pc_with(&mut self, run: Runnable, saved: Option<crate::machine_store::Saved>) -> Result<(), String> {
        self.start_built_in_pc(run, saved, None)
    }

    /// F9 or Run on with a PC's hard disk image in front: a PC starts from it, with nothing in its drives. The first
    /// time it's asked whether the PC may write to it. False if it isn't one, or a program on it has been chosen.
    pub(super) fn run_pc_hard_disk(&mut self) -> bool {
        let Some(path) = self.pc_hard_disk_in_front() else { return false };
        if self.docs[self.active].is_modified() {
            self.message("Run on machine", tr("Save the hard disk's changes first: the PC reads it from its file.").into());
        } else if let Err(why) = crate::disk_take::pc_starts(&path) {
            self.message("Run on machine", why);
        } else {
            self.start_or_ask_about(path, true);
        }
        true
    }

    /// The PC hard disk image in front, unless a program on it was chosen, which runs by itself. One of DOS's own files
    /// isn't a program.
    pub(super) fn pc_hard_disk_in_front(&self) -> Option<PathBuf> {
        let doc = self.docs.get(self.active)?;
        let path = doc.path.clone().filter(|path| crate::disk_take::is_pc_disk(path))?;
        let program = doc.browser.as_ref().filter(|browser| browser.file_picked()).and_then(|browser| browser.selected_file()).and_then(Result::ok);
        (!program.is_some_and(|(name, bytes)| !super::run_host::is_dos_system_file(&name) && Runnable::from_file(&name, bytes).is_some())).then_some(path)
    }

    pub(super) fn start_pc_hard_disk(&mut self, path: &std::path::Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let run = Runnable { machine: Machine::Pc, format: Format::Img, name: name.clone(), bytes: std::sync::Arc::default() };
        match self.start_built_in_pc(run, None, Some(path.to_path_buf())) {
            Ok(()) => self.running.note = Some((tf!("Running {name} on {}", tr(TARGET_NAME)), Instant::now())),
            Err(why) => self.message("Run on machine", why),
        }
    }

    pub(super) fn start_built_in_pc(&mut self, run: Runnable, saved: Option<crate::machine_store::Saved>, own_disk: Option<PathBuf>) -> Result<(), String> {
        let doc_id = self.docs[self.active].id;
        // The old one goes first, so its lock and disks are let go before they're taken again.
        self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Pc { doc_id: d, .. } if d == doc_id));
        let name = saved.as_ref().map(|s| s.name.clone());
        let machine = PcRun::start(&run, saved, own_disk, self.speaker())?;
        if let (Some(name), Some(store)) = (name, crate::machine_store::Store::standard()) {
            store.touch(&name);
        }
        self.running.sessions.push(Session { target: TARGET_NAME.into(), machine: Machine::Pc, file: run.name.clone(), kind: SessionKind::Pc { machine: Box::new(machine), doc_id, run: Box::new(run), texture: None, error: None, shown: u64::MAX }, started: Instant::now() });
        Ok(())
    }

    pub(super) fn pc_of(&self, doc_id: u64) -> Option<usize> {
        self.running.sessions.iter().position(|s| matches!(&s.kind, SessionKind::Pc { doc_id: d, .. } if *d == doc_id))
    }

    /// The panel for the built-in PC running the file in front.
    pub(super) fn pc_panel(&mut self, ui: &mut Ui) {
        let Some(doc_id) = self.docs.get(self.active).map(|doc| doc.id) else { return };
        let Some(index) = self.pc_of(doc_id) else { return };
        let ctx = ui.ctx().clone();
        let focus_id = focus_id();
        let session = &mut self.running.sessions[index];
        let file = session.file.clone();
        let SessionKind::Pc { machine: on, texture, error, shown, .. } = &mut session.kind else { return };
        on.pc.catch_up();
        on.play();
        if let Some(problem) = on.keep() {
            *error = Some(problem);
        }
        let picture = on.pc.picture().clone();
        let frame_now = on.pc.clock() / on.pc.frame_clocks().max(1);
        if *shown != frame_now || texture.is_none() {
            *shown = frame_now;
            let image = egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba);
            match texture {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => *texture = Some(ctx.load_texture("built-in-pc", image, egui::TextureOptions::LINEAR)),
            }
        }
        let mut stop = false;
        let mut restart = false;
        let mut disks = None;
        let mut hold = false;
        let (mut pick_roms, mut pick_dos, mut restart_as) = (false, false, false);
        let focused = ctx.memory(|m| m.has_focus(focus_id));
        let frame = egui::Frame::new().fill(theme::field()).inner_margin(egui::Margin::symmetric(8, 4));
        Panel::right("pc-panel").default_size(700.0).size_range(260.0..=1600.0).resizable(true).frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}: {file}", on.pc.model().name())).color(theme::text_dim()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::access::called(ui.add(Button::new(RichText::new(tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Switch it off").on_hover_text(tr("Switch it off")).clicked() {
                        stop = true;
                    }
                    crate::full_screen::button(ui);
                    if ui.small_button(tr("Restart")).on_hover_text(tr("Switches it off and on with the floppy it was started with")).clicked() {
                        restart = true;
                    }
                    if ui.small_button(tr("Ctrl+Alt+Del")).clicked() {
                        on.pc.ctrl_alt_del();
                    }
                    let paused = on.pc.paused;
                    if ui.small_button(tr(if paused { "Carry on" } else { "Pause" })).clicked() {
                        if paused { on.pc.go() } else { on.pc.pause() }
                    }
                    let muted = on.muted.load(Relaxed);
                    if on.speaker.is_some() && ui.small_button(tr(if muted { "Sound on" } else { "Mute" })).clicked() {
                        on.muted.store(!muted, Relaxed);
                    }
                });
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                disks = crate::floppy_drives::button(ui, &DRIVES, &kinds(), &on.drives, &[], None);
                for (name, disk) in on.floppy_labels() {
                    ui.label(RichText::new(format!("{name} {}", disk.unwrap_or_else(|| tr("empty").into()))).size(12.0).color(theme::text_dim()));
                }
                if ui.small_button(tr("Save state")).on_hover_text(tr("Keeps the machine as it is now, to go back to")).clicked() {
                    on.snapshot = Some(Box::new(on.pc.snapshot()));
                }
                if on.snapshot.is_some() && ui.small_button(tr("Load state")).clicked()
                    && let Some(s) = on.snapshot.as_deref()
                {
                    on.pc.restore(s);
                }
                if on.pc.model().is_amstrad() && ui.small_button(tr("Hold the mouse")).on_hover_text(tr("Gives it the mouse until F12 is pressed: the Amstrad's own, which its MOUSE.COM or GEM needs")).clicked() {
                    on.mouse_held = true;
                    hold = true;
                }
                if on.pc.board().cga.is_some() && !on.pc.model().is_amstrad() {
                    use crate::pc::cga::Output;
                    let shown = [(None, tr("Colour monitor")), (Some(Output::CompositeOld), tr("Composite, early CGA")), (Some(Output::CompositeNew), tr("Composite, later CGA"))];
                    let now = &mut on.pc.board_mut().composite;
                    egui::ComboBox::from_id_salt("pc-output").selected_text(shown.iter().find(|(o, _)| o == now).map_or("", |(_, w)| *w)).show_ui(ui, |ui| {
                        for (output, words) in shown {
                            ui.selectable_value(now, output, words);
                        }
                    }).response.on_hover_text(tr("What the CGA is plugged into: some programs draw for the colours a composite television makes"));
                }
                ui.checkbox(&mut on.debugger, tr("Debugger"));
            });
            ui.horizontal_wrapped(|ui| {
                if on.saved.is_none() {
                    let mut model = on.pc.model();
                    egui::ComboBox::from_id_salt("pc-model").selected_text(model.name()).show_ui(ui, |ui| {
                        for m in Model::ALL {
                            ui.selectable_value(&mut model, m, m.name());
                        }
                    });
                    if !model.has_own_display() {
                        let mut display = on.pc.config.display;
                        egui::ComboBox::from_id_salt("pc-display").selected_text(display.name()).show_ui(ui, |ui| {
                            for d in Display::ALL {
                                ui.selectable_value(&mut display, d, d.name());
                            }
                        });
                        if display != on.pc.config.display {
                            crate::pc_roms::change(|c| c.display = Some(display));
                            restart_as = true;
                        }
                    }
                    if model != on.pc.model() {
                        crate::pc_roms::change(|c| c.model = Some(model));
                        restart_as = true;
                    }
                }
                if ui.small_button(tr("ROMs\u{2026}")).on_hover_text(tr("Your own ROMs from an IBM PC or XT, IBM's cassette BASIC, a Compaq Portable or an Amstrad PC1512, from files, folders or ZIP archives")).clicked() {
                    pick_roms = true;
                }
                let dos = crate::pc_roms::chosen().dos_disk;
                let words = dos.as_ref().and_then(|d| d.file_name()).map_or_else(|| tr("DOS disk\u{2026}").to_string(), |n| tf!("DOS disk: {}", n.to_string_lossy()));
                if ui.small_button(words).on_hover_text(tr("The DOS floppy F9 copies to put a .COM program on, with an AUTOEXEC.BAT that runs it")).clicked() {
                    pick_dos = true;
                }
                if dos.is_some() && ui.small_button(tr("No DOS disk")).clicked() {
                    crate::pc_roms::change(|c| c.dos_disk = None);
                }
                if on.saved.is_none() {
                    let now = crate::pc_roms::chosen().cards;
                    for (id, name) in crate::machine_settings::SOUND_CARDS {
                        let mut on_card = now.iter().any(|c| c == id);
                        if ui.checkbox(&mut on_card, name).on_hover_text(tr("A card in one of its slots; it starts again with it")).changed() {
                            crate::pc_roms::change(|c| {
                                c.cards.retain(|x| x != id);
                                if on_card {
                                    c.cards.push(id.to_string());
                                }
                            });
                            restart_as = true;
                        }
                    }
                }
                let found: Vec<&str> = crate::pc_roms::chosen().there().iter().map(|k| k.name()).collect();
                if !found.is_empty() {
                    ui.label(RichText::new(tf!("Your ROMs: {}", found.join(", "))).size(11.5).color(theme::text_faint()));
                }
            });
            let own_only = crate::pc_roms::Kind::bios_for(on.pc.model()).is_none();
            if matches!(on.pc.config.roms, crate::pc::machine::Roms::Own) && own_only {
                ui.add(egui::Label::new(RichText::new(tr("Limoniter's own BIOS, the only one this model runs with.")).size(11.5).color(theme::text_faint())).wrap());
            } else if matches!(on.pc.config.roms, crate::pc::machine::Roms::Own) {
                ui.add(egui::Label::new(RichText::new(tr("Limoniter's own BIOS. BASICA needs IBM's ROMs: ROMs... above chooses yours.")).size(11.5).color(theme::text_faint())).wrap());
            }
            if let Some(saved) = &on.saved {
                ui.label(RichText::new(tf!("Saved machine: {}", saved.0.name)).size(11.5).color(theme::text_faint()));
            }
            if let Some(problem) = error.as_ref() {
                ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::rainbow_mistake())).wrap());
            }
            if let Some(note) = on.note.as_ref() {
                ui.add(egui::Label::new(RichText::new(note.as_str()).color(theme::text_dim()).size(12.0)).wrap());
            }
            let under = if on.debugger { 360.0 } else { 60.0 };
            let room = egui::vec2(ui.available_width(), (ui.available_height() - under).max(200.0));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let aspect = picture.aspect.max(0.5);
                let width = room.x.min(room.y * aspect);
                let size = egui::vec2(width, width / aspect);
                let rect = ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - size.x).max(0.0) / 2.0);
                    ui.allocate_exact_size(size, egui::Sense::hover()).0
                }).inner;
                crate::full_screen::Screen::new(focus_id).show(ui, rect, |ui, rect, _| {
                    let response = ui.interact(rect, focus_id, egui::Sense::click());
                    crate::access::named(&response, egui::Role::Canvas, tr("The PC's screen: typing goes to it while it has the keyboard"));
                    if let Some(texture) = texture {
                        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    let hold_now = std::mem::take(&mut hold);
                    if response.clicked() || hold_now {
                        response.request_focus();
                    }
                    if on.mouse_held {
                        // Held, the pointer can be anywhere as it clicks, and a click elsewhere takes the keyboard away.
                        if hold_now {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CursorPosition(rect.center()));
                            super::arc_host::hold_mouse(ui.ctx(), true);
                        }
                        response.request_focus();
                        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                    }
                    if focused {
                        crate::full_screen::ring(ui, rect);
                        ui.memory_mut(|m| m.set_focus_lock_filter(focus_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
                    }
                });
                let words = if on.mouse_held { tr("The PC has the mouse and every key: press F12 to let the mouse go.") } else if focused { tr("Every key is the PC's while its screen has the keyboard; click elsewhere to give it back.") } else { tr("Click the screen to type on the PC.") };
                ui.add(egui::Label::new(RichText::new(words).color(theme::text_faint()).size(12.0)).wrap());
                if on.debugger {
                    debugger(ui, on);
                }
            });
        });
        // The frame the mouse is given to it, its screen hasn't the keyboard yet.
        on.input(&ctx, focused || on.mouse_held);
        if !on.pc.paused {
            ctx.request_repaint_after(Duration::from_millis(15));
        }
        match disks {
            Some((n, Act::Insert)) => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A floppy for the PC")).add_filter(tr("PC floppy"), &["img", "ima", "dsk", "vfd"]).pick_file() {
                    *error = Floppy::read(path).and_then(|disk| on.put(n, disk)).err();
                }
            }
            Some((n, act)) => {
                *error = on.drive_act(n, act).err();
                crate::pc_roms::change(|c| c.drives = on.drives.kinds());
            }
            None => {}
        }
        if pick_roms
            && let Some(picked) = crate::sys_dialogs::file_dialog().set_title(tr("Your PC's ROMs")).pick_files()
        {
            match crate::pc_roms::choose(&picked) {
                Ok(_) => restart_as = true,
                Err(problem) => *error = Some(problem),
            }
        }
        if pick_dos
            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A DOS floppy")).add_filter(tr("PC floppy"), &["img", "ima", "dsk", "vfd"]).pick_file()
        {
            crate::pc_roms::change(|c| c.dos_disk = Some(path));
        }
        if restart {
            let floppy = on.first_floppy.clone();
            on.eject(0);
            if !floppy.is_empty() {
                let first = Floppy::loose(file.clone(), std::sync::Arc::new(floppy));
                *error = on.put(0, first).err();
            }
            on.drives.added = false;
            on.pc.reset();
        }
        if stop {
            self.running.sessions.remove(index);
            return;
        }
        if restart_as {
            // Another model, or other ROMs: a new machine on the same program.
            let (run, saved, own_disk) = match &self.running.sessions[index].kind {
                SessionKind::Pc { run, machine, .. } => ((**run).clone(), machine.saved.as_ref().map(|s| s.0.clone()), machine.own_disk.clone()),
                _ => return,
            };
            self.running.sessions.remove(index);
            if let Err(problem) = self.start_built_in_pc(run, saved, own_disk) {
                self.message("Built-in PC", problem);
            }
        }
    }
}

/// The debugger: the registers and the program where it stopped, stepping, breakpoints, memory and the I/O log.
fn debugger(ui: &mut Ui, on: &mut PcRun) {
    let pc = &mut on.pc;
    ui.separator();
    ui.horizontal(|ui| {
        if pc.paused {
            if ui.small_button(tr("Carry on")).clicked() {
                pc.go();
            }
            if ui.small_button(tr("Step")).on_hover_text(tr("Runs one instruction")).clicked() {
                pc.step();
            }
            if ui.small_button(tr("Step over")).on_hover_text(tr("Runs one instruction, or the whole of a CALL, an INT, a LOOP or a REP")).clicked() {
                pc.step_over();
            }
        } else if ui.small_button(tr("Stop")).clicked() {
            pc.pause();
        }
        let logging = pc.board().io_log.is_some();
        let mut log = logging;
        ui.checkbox(&mut log, tr("Log the I/O ports"));
        if log != logging {
            pc.board_mut().io_log = log.then(Default::default);
        }
        on.log_shown = log;
    });
    let r = pc.cpu.registers();
    let mut text = r.text();
    text.push('\n');
    for line in pc.disassembly(r.cs, r.ip, 8) {
        text.push_str(&line.listing());
        text.push('\n');
    }
    ui.add(egui::Label::new(RichText::new(text).monospace().size(12.0).color(theme::text())).wrap_mode(egui::TextWrapMode::Extend));
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(RichText::new(tr("Address (segment:offset or linear, hex):")).color(theme::text_dim()).size(12.0));
        ui.add(egui::TextEdit::singleline(&mut on.break_at).desired_width(90.0)).labelled_by(label.id);
        let address = parse_address(&on.break_at);
        if ui.add_enabled(address.is_some(), Button::new(tr("Add a breakpoint")).small()).clicked()
            && let Some(a) = address
        {
            on.pc.board_mut().breakpoints.insert(a);
            on.break_at.clear();
        }
        let mut gone = None;
        for a in &on.pc.board().breakpoints {
            if ui.small_button(format!("{a:05X} \u{D7}")).on_hover_text(tr("Takes this breakpoint away")).clicked() {
                gone = Some(*a);
            }
        }
        if let Some(a) = gone {
            on.pc.board_mut().breakpoints.remove(&a);
        }
    });
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(tr("Memory at:")).color(theme::text_dim()).size(12.0));
        ui.add(egui::TextEdit::singleline(&mut on.memory_at).desired_width(90.0)).labelled_by(label.id);
    });
    let at = parse_address(&on.memory_at).unwrap_or_else(|| (u32::from(r.ds) << 4).wrapping_add(u32::from(r.si)));
    let mut dump = String::new();
    for row in 0..8u32 {
        let base = (at & !15).wrapping_add(row * 16) & 0xF_FFFF;
        let bytes: Vec<u8> = (0..16).map(|i| on.pc.board().peek(base + i)).collect();
        let hex: String = bytes.iter().map(|b| format!("{b:02X} ")).collect();
        let chars: String = bytes.iter().map(|b| if (0x20..0x7F).contains(b) { *b as char } else { '.' }).collect();
        dump.push_str(&format!("{base:05X}  {hex} {chars}\n"));
    }
    ui.add(egui::Label::new(RichText::new(dump).monospace().size(12.0).color(theme::text())).wrap_mode(egui::TextWrapMode::Extend));
    if let Some(log) = on.pc.board().io_log.as_ref() {
        let lines: String = log.iter().rev().take(24).map(|e| format!("{:>12}  {:05X}  {} {:04X} {:02X}\n", e.clock, e.at, if e.write { "OUT" } else { "IN " }, e.port, e.value)).collect();
        ui.add(egui::Label::new(RichText::new(lines).monospace().size(11.5).color(theme::text_dim())).wrap_mode(egui::TextWrapMode::Extend));
    }
}

/// An address as typed: SSSS:OOOO, or a linear address in hex.
fn parse_address(text: &str) -> Option<u32> {
    let text = text.trim().trim_start_matches('$');
    if let Some((s, o)) = text.split_once(':') {
        let s = u32::from_str_radix(s.trim(), 16).ok().filter(|s| *s <= 0xFFFF)?;
        let o = u32::from_str_radix(o.trim(), 16).ok().filter(|o| *o <= 0xFFFF)?;
        return Some(((s << 4) + o) & 0xF_FFFF);
    }
    u32::from_str_radix(text, 16).ok().filter(|a| *a <= 0xF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_both_ways() {
        assert_eq!(parse_address("F000:FFF0"), Some(0xFFFF0));
        assert_eq!(parse_address("7c00"), Some(0x7C00));
        assert_eq!(parse_address("zz"), None);
    }

    #[test]
    fn its_drives_take_the_disks_of_their_kind_and_give_back_what_was_written() {
        let run = Runnable { machine: Machine::Pc, format: Format::Com, name: "HI.COM".into(), bytes: std::sync::Arc::new(vec![0xC3]) };
        let mut on = PcRun::start(&run, None, None, None).unwrap();
        assert_eq!(on.floppy_labels().len(), 2);
        let disk = |name: &str, length: usize| Floppy::loose(name, std::sync::Arc::new(vec![0; length]));
        on.drive_act(1, Act::Kind(3)).unwrap();
        assert!(on.put(1, disk("BIG.IMG", 1_474_560)).unwrap_err().contains("1440K"));
        on.put(1, disk("SMALL.IMG", 737_280)).unwrap();
        on.drive_act(1, Act::Kind(4)).unwrap();
        assert!(on.pc.floppy(1).is_some(), "a high-density drive takes both");
        // What the PC wrote is on the disk when it goes back in.
        let there = on.pc.board_mut().fdc.drives[1].disk.as_mut().unwrap();
        there.data[5] = 9;
        there.dirty = true;
        on.drive_act(1, Act::Reinsert).unwrap();
        assert_eq!(on.pc.floppy(1).unwrap().data[5], 9);
        on.drive_act(1, Act::Kind(1)).unwrap();
        assert!(on.pc.floppy(1).is_none(), "a 5.25-inch drive can't keep it");
        on.drive_act(1, Act::Disconnect).unwrap();
        assert_eq!(on.floppy_labels().len(), 1);
    }

    #[test]
    fn a_com_with_no_dos_goes_on_the_loaders_floppy() {
        let run = Runnable { machine: Machine::Pc, format: Format::Com, name: "hello.com".into(), bytes: std::sync::Arc::new(vec![0xCD, 0x20]) };
        let (disk, note) = floppy_for(&run, None, None).unwrap();
        assert_eq!(disk.len(), 368_640);
        assert!(note.is_some());
    }

    #[test]
    fn f9_on_a_hard_disk_asks_once_then_starts_a_pc_from_it_and_keeps_what_it_writes() {
        let dir = std::env::temp_dir().join(format!("limoniter-f9-pc-hd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("work.img");
        crate::hard_disk::make_pc(&path, 10, crate::hard_disk::PcDisk::Dos331, "WORK").unwrap();
        // Its boot sector says a word and writes the sector after the partition table.
        let code = "
        bits 16
        cpu 8086
        org 7C00h
        xor ax,ax
        mov ds,ax
        mov es,ax
        mov bx,7C00h
        mov ax,0301h
        mov cx,0002h
        mov dx,0080h
        int 13h
        mov al,'K'
        jnc say
        mov al,'N'
say:    mov ah,0Eh
        mov bx,7
        int 10h
stop:   jmp stop
";
        let made = crate::hard_disk::assemble(code, 0x7C00, 448).unwrap();
        let mut image = std::fs::read(&path).unwrap();
        let boot = 63 * 512;
        image[boot..boot + made.len()].copy_from_slice(&made);
        std::fs::write(&path, &image).unwrap();
        // The same with nothing marked to start from, and a floppy, which isn't a hard disk.
        let (quiet, floppy) = (dir.join("quiet.img"), dir.join("floppy.img"));
        let mut unmarked = image.clone();
        unmarked[446] = 0;
        std::fs::write(&quiet, unmarked).unwrap();
        std::fs::write(&floppy, &image[..360 * 1024]).unwrap();
        assert!(crate::disk_take::is_pc_disk(&path) && crate::disk_take::is_pc_disk(&quiet) && !crate::disk_take::is_pc_disk(&floppy) && !crate::disk_take::is_amiga_disk(&path));

        let (mut app, ctx) = super::super::tests::app_with("");
        assert!(app.open_path(&path));
        app.run_on_machine();
        assert!(app.running.asked_disk.is_some() && app.running.sessions.is_empty(), "it asks first");
        app.running.asked_disk = None;
        crate::disk_take::allow(&path);
        app.run_on_machine();
        let SessionKind::Pc { machine: on, .. } = &mut app.running.sessions.last_mut().expect("a PC").kind else { panic!("a PC") };
        assert!(on.floppy_labels().iter().all(|(_, disk)| disk.is_none()));
        for _ in 0..3000 {
            on.pc.frame();
            if on.pc.hard_disk(0).is_some_and(|disk| !disk.changed.is_empty()) {
                break;
            }
        }
        // While it runs, no other machine takes the disk.
        assert!(crate::disk_take::Claim::on(&path).is_err());
        app.running.sessions.clear();
        assert!(crate::disk_take::Claim::on(&path).is_ok());
        let after = std::fs::read(&path).unwrap();
        assert_eq!(&after[512..512 + made.len()], &made[..]);
        assert!(after.len() == image.len() && after[..512] == image[..512] && after[1024..] == image[1024..]);

        assert!(app.open_path(&quiet));
        app.run_on_machine();
        assert!(app.running.asked_disk.is_none() && matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("no partition marked")));
        drop(ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

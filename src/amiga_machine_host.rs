//! The window's side of the built-in Amiga: a panel beside the disk or program it was run from, with its screen
//! (which takes the keyboard and mouse when clicked), which Amiga it is, and its floppy drives. The machine
//! itself is on a thread of its own (see `amiga_machine`).

use super::run_host::{Session, SessionKind};
use super::*;
use crate::amiga_machine::{self as amiga, ALT, Amiga, Ask, CTRL, Chosen, Model, SHIFT};
use crate::cd_drive::{Bay, From as CdFrom};
use crate::floppy_drives::{Act, CdRow, Drive, Drives, Floppy};
use crate::i18n::{tf, tr};
use crate::machine_store::{Lock, Saved};
use crate::running::{Format, Machine, Runnable};
use crate::video_play::Opening;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

pub(super) const TARGET_NAME: &str = "Built-in Amiga";

/// Whether the built-in Amiga takes this; if not, why not.
pub(super) fn takes(run: &Runnable) -> Result<(), String> {
    if run.machine != Machine::Amiga {
        return Err(tf!("The built-in Amiga doesn't run {} programs.", run.machine.name()));
    }
    match run.format {
        // One of a PC's goes in a drive, but nothing starts from it.
        Format::Adf if matches!(run.bytes.len(), 737_280 | 1_474_560) => Err(tr("This is a PC's floppy. The built-in Amiga can read it, but can't start from it: put it in a drive with DISKS.").into()),
        Format::Adf => amiga::takes_floppy(&run.bytes),
        Format::Hunk => Ok(()),
        _ => Err(tr("The built-in Amiga runs floppy images and Amiga programs.").into()),
    }
}

/// Whether the Amiga's screen has the keyboard: then every key is the Amiga's, except Ctrl+Tab.
pub(super) fn has_keys(ctx: &Context) -> bool {
    use egui::{Event, Key};
    let not_its = |event: &Event| matches!(event, Event::Key { key, modifiers, .. } if *key == Key::Tab && modifiers.ctrl);
    ctx.memory(|m| m.has_focus(focus_id())) && !ctx.input(|i| i.events.iter().any(not_its))
}

fn focus_id() -> egui::Id {
    egui::Id::unique("built-in-amiga-screen")
}

/// Its drives, and the kinds they may be: the second takes high-density disks too.
const DRIVES: [&str; 4] = ["DF0", "DF1", "DF2", "DF3"];
const KINDS: [&str; 2] = ["3.5\" DSDD", "3.5\" HD"];

/// The new disks it can be given.
fn blanks() -> [(&'static str, bool, crate::media::write::Blank); 4] {
    use crate::media::write::Blank;
    [
        (tr("Amiga, 880K"), false, Blank::AmigaDdFfs),
        (tr("Amiga, 1.76 MB"), true, Blank::AmigaHd),
        (tr("PC, 720K"), false, Blank::PcFloppy720),
        (tr("PC, 1.44 MB"), true, Blank::PcFloppy1440),
    ]
}

/// What's only this run's, when it was started from a hard disk image: the image, and the model, which must be one that
/// takes a hard disk. Neither changes what's been set for the built-in Amiga.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Own {
    model: Model,
    disk: String,
}

/// F9's question about a hard disk that no machine here has had before.
pub(super) struct DiskQuestion {
    path: PathBuf,
    /// It's a PC's, and not an Amiga's.
    pc: bool,
    /// The copy of it being made, to run that instead.
    copying: Option<crate::disk_take::Taking>,
    problem: String,
}

/// One that's in the panel.
pub(super) struct AmigaRun {
    /// None while it waits for a Kickstart.
    pub(super) amiga: Option<Amiga>,
    model: Model,
    kickstart: String,
    /// Its floppy drives and what's in them.
    pub(super) drives: Drives,
    /// The AAA one's CD-ROM drive, which the others haven't.
    cd: Bay,
    speaker: Option<crate::speaker::Speaker>,
    held: Vec<u8>,
    /// Shift, Ctrl and Alt, as last told.
    modifiers: [bool; 3],
    stick: [bool; 4],
    fire: bool,
    mouse_held: bool,
    buttons: [bool; 2],
    /// The video its genlock has, by name.
    video: Option<(String, Opening)>,
    /// What went wrong as it started, though it did.
    trouble: Option<String>,
    /// The Workbench disk in its ROM, by name.
    workbench: Option<String>,
    /// A number for what's in its ROMs, and whether it has the hard disk that's chosen.
    roms: u32,
    has_disk: bool,
    /// The state to go back to that's asking first, as this hard disk has been written to since.
    asking: Option<(PathBuf, String)>,
    /// The saved machine it is, with its lock: then it has its own settings and hard disk.
    saved: Option<(Saved, Lock)>,
    own: Option<Own>,
    /// Its debugger, for a program assembled here from the start and for anything else once it's asked for.
    pub(super) debug: Option<Box<super::run_host::Debugging>>,
}

/// What's asked of the State menu.
enum StateAct {
    Save,
    SaveAs,
    Choose,
    Load(PathBuf),
    /// Even though the hard disk's been written to since.
    Agreed(PathBuf),
    Stay,
    Show,
}

/// A saved machine's settings: an A1200's or an AAA Amiga's, with its own hard disk.
fn settings_of(saved: &Saved) -> Chosen {
    let text: String = saved.settings.iter().map(|(key, value)| format!("{key}={value}\n")).collect();
    let hard_disk = saved.disk_paths().first().map(|path| path.display().to_string()).unwrap_or_default();
    let model = crate::machine_settings::built_in(saved).unwrap_or(Model::A1200);
    Chosen { model: Some(model), hard_disk, ..Chosen::from_text(&text) }
}

/// What's set for a saved machine, for a run with a hard disk of its own, or for every built-in Amiga.
fn settings(saved: Option<&Saved>, own: Option<&Own>) -> Chosen {
    match (saved, own) {
        (Some(saved), _) => settings_of(saved),
        (None, Some(own)) => Chosen { model: Some(own.model), hard_disk: own.disk.clone(), ..amiga::chosen() },
        (None, None) => amiga::chosen(),
    }
}

/// The Amiga to start a hard disk on: the one last chosen if it takes one, then whichever there's a Kickstart for.
fn model_for_disk(folder: Option<&std::path::Path>) -> Model {
    let chosen = amiga::chosen();
    // The AAA one has its hard disk from Kickstart 3.3.
    let takes = |model: &Model| model.has_hard_disk() && !(model.is_aaa() && chosen.plain_kickstart);
    let ready = |model: &Model| folder.is_some_and(|folder| amiga::kickstart(*model, folder, &chosen).is_some());
    chosen.model.filter(takes).or_else(|| Model::ALL.into_iter().filter(takes).find(ready)).unwrap_or(Model::A1200)
}

impl AmigaRun {
    /// Lets go of the mouse and keys before it's drawn in another window.
    pub(super) fn leave_window(&mut self, ctx: &Context) {
        self.let_go(ctx);
    }

    pub(super) fn holds_mouse(&self) -> bool {
        self.mouse_held
    }

    /// One with a program or a floppy in it, or with nothing if the run holds nothing.
    fn start(run: &Runnable, saved: Option<Saved>, own: Option<Own>, folder: Option<&std::path::Path>, speaker: Option<crate::speaker::Speaker>, hold: bool) -> Result<AmigaRun, String> {
        if !run.bytes.is_empty() {
            takes(run)?;
        }
        let lock = saved.as_ref().map(Lock::acquire).transpose()?;
        let (name, floppy) = match run.format {
            Format::Hunk => {
                let name = crate::amiga_run::amiga_name(&run.name);
                let floppy = amiga::floppy_with(&name, &run.bytes)?;
                (name, floppy)
            }
            _ => (run.name.clone(), run.bytes.to_vec()),
        };
        let chosen = settings(saved.as_ref(), own.as_ref());
        let model = match chosen.model {
            Some(model) if saved.is_some() || own.is_some() => model,
            _ => folder.map_or(Model::A500, amiga::model_to_start),
        };
        let system = folder.and_then(|folder| amiga::kickstart(model, folder, &chosen));
        let floppy = std::sync::Arc::new(floppy);
        let inside = (!floppy.is_empty()).then(|| floppy.clone());
        let inside = inside.as_ref().map(|floppy| floppy.as_slice());
        let mut drives = Drives { all: chosen.drives.iter().map(|drive| drive.map(|high| Drive { kind: usize::from(high), ..Drive::default() })).collect(), added: false };
        // The first is always there, and is what the disk it's started with needs.
        drives.all[0].get_or_insert_default().kind |= usize::from(amiga::high_density(&floppy));
        // An AAA machine's are all high-density ones.
        drives.all.iter_mut().flatten().for_each(|drive| drive.kind |= usize::from(model.is_aaa()));
        // So is the A4000's own.
        drives.all[0].get_or_insert_default().kind |= usize::from(matches!(model, Model::A4000 | Model::A4000For40));
        if inside.is_some() {
            drives.put(0, Floppy::loose(name, floppy.clone()));
        }
        let mut on = AmigaRun { amiga: None, model, kickstart: String::new(), drives, cd: Bay::default(), speaker, held: Vec::new(), modifiers: [false; 3], stick: [false; 4], fire: false, mouse_held: false, buttons: [false; 2], video: None, trouble: None, workbench: None, roms: 0, has_disk: false, asking: None, saved: saved.zip(lock), own, debug: None };
        if let Some(system) = system {
            let rate = on.speaker.as_ref().map_or(44_100, |speaker| speaker.rate);
            on.kickstart = system.name;
            on.trouble = system.trouble;
            on.workbench = system.workbench;
            let setup = |disk: &str| model.setup(system.rom.clone(), system.extension.clone(), chosen.ntsc, chosen.memory(model)).with_accelerator(chosen.accelerator).with_hard_disk(disk);
            on.roms = setup("").roms();
            on.has_disk = model.has_hard_disk() && !chosen.hard_disk.is_empty();
            let started = match Amiga::start(&setup(&chosen.hard_disk), inside, rate, hold) {
                // Without its hard disk, it's still an Amiga.
                Err(why) if model.has_hard_disk() && !chosen.hard_disk.is_empty() => {
                    on.trouble = Some(why);
                    on.has_disk = false;
                    Amiga::start(&setup(""), inside, rate, hold)?
                }
                started => started?,
            };
            started.ask(Ask::FastDisks(chosen.fast_disks));
            started.ask(Ask::FastCd(chosen.fast_cd));
            if let Some(speaker) = &on.speaker {
                started.ask(Ask::Speaker(speaker.feed()));
            }
            for (n, kind) in on.drives.kinds().into_iter().enumerate() {
                started.ask(Ask::Drive(n, kind.map(|kind| kind == 1)));
            }
            on.amiga = Some(started);
            if model.is_aaa() && !chosen.cd_drive.is_empty() && !cfg!(test) {
                let _ = on.put_cd(CdFrom::Host(chosen.cd_drive));
            }
        }
        Ok(on)
    }

    /// What's been set for it: its own if it's a saved machine, and what every built-in Amiga has if not.
    fn settings(&self) -> Chosen {
        settings(self.saved.as_ref().map(|(saved, _)| saved), self.own.as_ref())
    }

    fn set(&mut self, mut chosen: Chosen) -> Result<(), String> {
        let Some((saved, _)) = &mut self.saved else {
            if let Some(own) = &mut self.own {
                own.model = chosen.model.unwrap_or(own.model);
                own.disk = std::mem::take(&mut chosen.hard_disk);
                let usual = amiga::chosen();
                (chosen.model, chosen.hard_disk) = (usual.model, usual.hard_disk);
            }
            amiga::choose(chosen);
            return Ok(());
        };
        // Its model and its hard disk are the machine's own business.
        for (key, value) in chosen.to_text().lines().filter_map(|line| line.split_once('=')).filter(|(key, _)| !matches!(*key, "model" | "hard-disk")) {
            saved.set_setting(key, value);
        }
        saved.save()
    }

    /// Puts a debugger on it, for a program or for whatever it runs.
    fn debug_with(&mut self, doc_id: u64, program: crate::amiga_debug::Program, executable: &[u8], wake: Option<Context>) {
        let Some(amiga) = &self.amiga else { return };
        let executable = if program.hunks.is_empty() { &[] } else { executable };
        let remote = amiga.debug(program, executable, move || {
            if let Some(ctx) = &wake {
                ctx.request_repaint();
            }
        });
        self.debug = Some(Box::new(super::run_host::Debugging { doc_id, remote, breakpoints: Vec::new(), watches: Vec::new(), watching: Default::default(), memory_before: None, memory_now: None, z80: false }));
    }

    /// The debugger for a run: its program's, if that's known, with what was set in the last one's kept.
    fn debug_again(&mut self, doc_id: u64, assembly: Option<Arc<crate::asm::Assembly>>, kept: Option<Box<crate::amiga_debug::Shown>>, executable: &[u8], wake: Option<Context>) {
        if assembly.is_none() && kept.is_none() {
            return;
        }
        self.debug_with(doc_id, assembly.as_deref().map(crate::amiga_debug::Program::of).unwrap_or_default(), executable, wake);
        if let Some(shown) = self.debug.as_mut().and_then(|debug| debug.remote.amiga.as_mut()) {
            shown.assembly = assembly;
            if let Some(kept) = kept {
                (shown.places, shown.no_crashes, shown.open) = (kept.places, kept.no_crashes, kept.open);
            }
        }
    }

    /// Whether it's a saved machine, whose hard disk it has open.
    pub(super) fn is_saved(&self) -> bool {
        self.saved.is_some()
    }

    /// Says its saved machine is still in use.
    pub(super) fn keep_lock(&mut self) {
        if let Some((_, lock)) = &mut self.saved {
            lock.keep();
        }
    }

    fn ask(&self, ask: Ask) {
        if let Some(amiga) = &self.amiga {
            amiga.ask(ask);
        }
    }

    /// Its drives' names and the floppies in them, for the Machines panel.
    pub(super) fn floppy_labels(&self) -> Vec<(String, Option<String>)> {
        self.drives.there().into_iter().map(|(n, disk)| (format!("{}:", DRIVES[n]), disk)).collect()
    }

    /// Puts a floppy in a drive, counting those that are there, or says why it can't be.
    pub(super) fn insert(&mut self, drive: usize, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let (n, _) = self.drives.there().into_iter().nth(drive).ok_or_else(|| tr("There's no such drive."))?;
        self.put(n, Floppy::loose(name, std::sync::Arc::new(bytes)))
    }

    fn put(&mut self, n: usize, disk: Floppy) -> Result<(), String> {
        amiga::takes_floppy(&disk.bytes)?;
        if amiga::high_density(&disk.bytes) && self.drives.kinds()[n] != Some(1) {
            return Err(tf!("{} is a high-density disk: make {} a 3.5\" HD drive, under DISKS, to use it.", disk.name, DRIVES[n]));
        }
        self.ask(Ask::Insert(n, disk.bytes.to_vec(), disk.path.clone().filter(|_| disk.ours)));
        self.drives.put(n, disk);
        Ok(())
    }

    fn eject(&mut self, n: usize) {
        self.ask(Ask::Eject(n));
        self.drives.take_out(n);
    }

    /// What's been written on its floppies put in their files.
    fn settle(&self) {
        if self.drives.all.iter().flatten().any(|drive| drive.disk.as_ref().is_some_and(|disk| disk.ours))
            && let Some(amiga) = &self.amiga
        {
            amiga.settle();
        }
    }

    /// A new disk's file made, and the disk put in a drive.
    fn new_disk(&mut self, n: usize, which: usize, path: PathBuf) -> Result<(), String> {
        let (.., blank) = blanks()[which];
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        crate::codec::write_file(&path, &blank.make(&name)).map_err(|e| tf!("Couldn't save {}.\n\n{e}", path.display()))?;
        crate::own_disks::add(&path);
        self.put(n, Floppy::read(path)?)
    }

    /// A disc put in the CD-ROM drive, or one of this computer's drives joined to it.
    fn put_cd(&mut self, from: CdFrom) -> Result<(), String> {
        let Some(amiga) = &self.amiga else { return Ok(()) };
        let watch = match &from {
            CdFrom::Image(path) => {
                let disc = crate::cd_drive::image(path)?;
                // Whatever's watched has to be let go first, or its next disc would push this one out.
                self.cd.watch = None;
                amiga.ask(Ask::Cd(None));
                amiga.ask(Ask::Cd(Some(disc)));
                None
            }
            CdFrom::Host(drive) => {
                self.cd.watch = None;
                amiga.ask(Ask::Cd(None));
                Some(amiga.watch_cd(drive)?)
            }
        };
        self.cd = Bay { holds: Some(from), last: None, watch };
        Ok(())
    }

    fn eject_cd(&mut self) {
        self.cd.watch = None;
        self.ask(Ask::Cd(None));
        if let Some(CdFrom::Image(path)) = self.cd.holds.take() {
            self.cd.last = Some(CdFrom::Image(path));
        }
    }

    /// The CD-ROM drive's row in the box of drives, if it has one.
    fn cd_row(&self) -> Option<CdRow> {
        let whole = |from: &CdFrom| match from {
            CdFrom::Image(path) => path.display().to_string(),
            CdFrom::Host(drive) => tf!("This computer's {drive}"),
        };
        let again = self.cd.holds.as_ref().or(self.cd.last.as_ref()).filter(|from| matches!(from, CdFrom::Image(_))).map(whole);
        self.model.is_aaa().then(|| CdRow {
            name: "CD0",
            holds: self.cd.name().zip(self.cd.holds.as_ref().map(whole)),
            again,
            hosts: self.hosts().into_iter().map(|drive| (drive.clone(), self.cd.is_host(&drive))).collect(),
        })
    }

    /// This computer's drives, with the one that's joined even if it's been unplugged since.
    fn hosts(&self) -> Vec<String> {
        let mut hosts = crate::cd_drive::host_drives();
        if let Some(CdFrom::Host(drive)) = &self.cd.holds
            && !hosts.contains(drive)
        {
            hosts.push(drive.clone());
        }
        hosts
    }

    /// What the box of drives asked for, but for choosing a disk.
    fn drive_act(&mut self, n: usize, act: Act) -> Result<(), String> {
        match act {
            Act::Add => {
                let high = self.model.is_aaa();
                self.drives.all[n] = Some(Drive { kind: usize::from(high), ..Drive::default() });
                self.drives.added = true;
                self.ask(Ask::Drive(n, Some(high)));
            }
            Act::Disconnect => {
                self.ask(Ask::Eject(n));
                self.drives.all[n] = None;
                self.ask(Ask::Drive(n, None));
            }
            Act::Kind(kind) => {
                if let Some(Some(drive)) = self.drives.all.get_mut(n) {
                    drive.kind = kind;
                    // An ordinary drive can't keep a high-density disk.
                    if kind == 0 && drive.disk.as_ref().is_some_and(|disk| amiga::high_density(&disk.bytes)) {
                        self.eject(n);
                    }
                }
                self.ask(Ask::Drive(n, Some(kind == 1)));
            }
            Act::Reinsert => {
                self.settle();
                let disk = self.drives.all[n].as_ref().and_then(|drive| drive.disk.as_ref().or(drive.last.as_ref())).map(Floppy::again);
                if let Some(disk) = disk {
                    self.eject(n);
                    self.put(n, disk)?;
                }
            }
            Act::Eject => self.eject(n),
            Act::Reset => {
                self.drives.added = false;
                self.ask(Ask::Reset);
            }
            Act::CdReinsert => {
                if let Some(from) = self.cd.holds.clone().or_else(|| self.cd.last.clone()) {
                    self.put_cd(from)?;
                }
            }
            Act::CdEject => self.eject_cd(),
            Act::CdHost(n) => {
                let Some(drive) = self.hosts().get(n).cloned() else { return Ok(()) };
                if self.cd.is_host(&drive) { self.eject_cd() } else { self.put_cd(CdFrom::Host(drive))? }
            }
            Act::Insert | Act::New(_) | Act::CdInsert => {}
        }
        Ok(())
    }

    fn state_act(&mut self, act: StateAct, running: &str) -> Result<(), String> {
        let kind = || (tr("Amiga saved state"), [states::ENDING]);
        let (path, agreed) = match act {
            StateAct::Save => return self.keep_state_here(running).map(|_| ()),
            StateAct::SaveAs => {
                let (words, endings) = kind();
                let path = crate::sys_dialogs::file_dialog().set_title(tr("Save the Amiga's state")).set_file_name(format!("{running}.{}", states::ENDING)).add_filter(words, &endings).save_file();
                return path.map_or(Ok(()), |path| self.keep_state(&path));
            }
            StateAct::Choose => {
                let (words, endings) = kind();
                match crate::sys_dialogs::file_dialog().set_title(tr("Load an Amiga's state")).add_filter(words, &endings).pick_file() {
                    Some(path) => (path, false),
                    None => return Ok(()),
                }
            }
            StateAct::Load(path) => (path, false),
            StateAct::Agreed(path) => (path, true),
            StateAct::Stay => return Ok(()),
            StateAct::Show => return states::show_folder(),
        };
        if let states::Went::DiskWritten(disk) = self.back_to_state(&path, agreed)? {
            self.asking = Some((path, disk));
        }
        Ok(())
    }

    /// The disks another had in its drives past the first put in the same ones of this, and what it last had in each.
    fn take_disks(&mut self, from: Drives) {
        for (n, drive) in from.all.into_iter().enumerate().skip(1) {
            let Some(drive) = drive else { continue };
            if let Some(disk) = drive.disk {
                // One that can be written to is as its file is now.
                let _ = self.put(n, if disk.ours { disk.again() } else { disk });
            } else if let Some(Some(mine)) = self.drives.all.get_mut(n) {
                mine.last = drive.last;
            }
        }
    }

    /// The disc another had in its CD-ROM drive, if this has one.
    fn take_cd(&mut self, from: Bay) {
        if !self.model.is_aaa() || self.cd.holds.is_some() {
            return;
        }
        match from.holds {
            Some(holds) => self.trouble = self.put_cd(holds).err().or_else(|| self.trouble.take()),
            None => self.cd.last = from.last,
        }
    }

    /// This computer's drive that's joined to its CD-ROM drive, or nothing.
    fn cd_host(&self) -> String {
        if let Some(CdFrom::Host(drive)) = &self.cd.holds { drive.clone() } else { String::new() }
    }

    /// Its drives, for the next time.
    fn keep_drives(&self, chosen: &mut Chosen) {
        if self.model.is_aaa() {
            chosen.cd_drive = self.cd_host();
        }
        for (kept, kind) in chosen.drives.iter_mut().zip(self.drives.kinds()) {
            // What an AAA machine's are isn't what the others' are to be.
            *kept = kind.map(|kind| if self.model.is_aaa() { *kept == Some(true) } else { kind == 1 });
        }
    }

    pub(super) fn heard(&self) -> bool {
        self.speaker.is_some() && self.amiga.as_ref().is_some_and(|amiga| !amiga.hushed())
    }

    pub(super) fn hush(&self, on: bool) {
        if let Some(amiga) = &self.amiga {
            amiga.hush(on);
        }
    }

    /// The genlock with a video, or taken off.
    fn genlock(&mut self, video: Option<(String, Opening)>) {
        self.ask(Ask::Genlock(video.is_some()));
        self.video = video;
    }

    /// The genlock's video, where the Amiga's picture is to go over it: as large as fits, with black round it.
    fn paint_video(&mut self, ui: &Ui, rect: egui::Rect, chosen: &amiga::Chosen, silent: bool) {
        let running = self.amiga.as_ref().is_some_and(|amiga| !amiga.paused);
        // Muting the Amiga mutes what comes through it.
        let hushed = chosen.video_hushed || self.amiga.as_ref().is_some_and(Amiga::hushed);
        let Some((_, opening)) = &mut self.video else { return };
        ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
        opening.poll(0.0);
        let Some(player) = opening.player() else { return };
        (player.looping, player.silent) = (!chosen.video_once, silent);
        player.set_gain(if hushed { 0.0 } else { 1.0 });
        if running && !player.playing && !player.finished {
            player.play(ui.ctx());
        } else if !running && player.playing {
            player.pause();
        } else if player.finished && player.looping {
            player.play(ui.ctx());
        }
        if let Some(picture) = &player.video.info.picture {
            let (w, h) = picture.shown_size();
            let scale = (rect.width() / w as f32).min(rect.height() / h as f32);
            player.paint(ui, egui::Rect::from_center_size(rect.center(), egui::vec2(w as f32, h as f32) * scale));
        }
    }

    /// Everything held let go.
    fn let_go(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.mouse_held) {
            super::arc_host::hold_mouse(ctx, false);
        }
        for code in std::mem::take(&mut self.held) {
            self.ask(Ask::Key(code, false));
        }
        for (code, held) in [SHIFT, CTRL, ALT].into_iter().zip(std::mem::take(&mut self.modifiers)) {
            if held {
                self.ask(Ask::Key(code, false));
            }
        }
        (self.stick, self.fire, self.buttons) = ([false; 4], false, [false; 2]);
        self.ask(Ask::Stick(self.stick));
        self.ask(Ask::Buttons(0, false, false));
        self.ask(Ask::Buttons(1, false, false));
    }

    /// This frame's typing and mouse, for a screen that has them or not.
    fn input(&mut self, ctx: &Context, focused: bool) {
        let (events, modifiers, window_focused) = ctx.input(|i| (i.events.clone(), i.modifiers, i.focused));
        if !(focused && window_focused) {
            let anything = !self.held.is_empty() || self.modifiers != [false; 3] || self.mouse_held || self.fire || self.stick != [false; 4];
            if anything {
                self.let_go(ctx);
            }
            return;
        }
        let as_stick = amiga::chosen().stick;
        let now = [modifiers.shift, modifiers.ctrl && !as_stick, modifiers.alt];
        for (n, code) in [SHIFT, CTRL, ALT].into_iter().enumerate() {
            if now[n] != self.modifiers[n] {
                self.ask(Ask::Key(code, now[n]));
            }
        }
        self.modifiers = now;
        let fire = as_stick && modifiers.ctrl;
        if fire != self.fire {
            self.fire = fire;
            self.ask(Ask::Buttons(1, fire, false));
        }
        for event in events {
            match event {
                egui::Event::MouseMoved(by) if self.mouse_held => self.ask(Ask::Mouse(by.x.round() as i32, by.y.round() as i32)),
                egui::Event::PointerButton { button, pressed, .. } if self.mouse_held => {
                    match button {
                        egui::PointerButton::Primary => self.buttons[0] = pressed,
                        egui::PointerButton::Secondary => self.buttons[1] = pressed,
                        _ => {}
                    }
                    self.ask(Ask::Buttons(0, self.buttons[0], self.buttons[1]));
                }
                egui::Event::Key { key: egui::Key::F12, pressed: true, .. } => {
                    self.let_go(ctx);
                    return;
                }
                egui::Event::Key { key, physical_key, pressed, repeat: false, .. } => self.key(physical_key.unwrap_or(key), pressed, as_stick),
                _ => {}
            }
        }
    }

    fn key(&mut self, key: egui::Key, pressed: bool, as_stick: bool) {
        use egui::Key;
        let way = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].iter().position(|k| *k == key);
        if let Some(way) = way.filter(|_| as_stick) {
            self.stick[way] = pressed;
            self.ask(Ask::Stick(self.stick));
        } else if let Some(code) = amiga::key_code(key) {
            // The Amiga repeats a held key itself.
            let held = self.held.contains(&code);
            if pressed && !held {
                self.held.push(code);
            } else if !pressed {
                self.held.retain(|c| *c != code);
            }
            if pressed != held {
                self.ask(Ask::Key(code, pressed));
            }
        }
    }
}

impl Limoniter {
    pub(super) fn run_built_in_amiga(&mut self, run: Runnable) -> Result<(), String> {
        self.run_built_in_amiga_with(run, None)
    }

    /// F9 or Run on with an Amiga's hard disk image in front: an Amiga starts with it as its hard disk. The first time
    /// it's asked whether the Amiga may write to it. False if it isn't one, or a program on it has been chosen.
    pub(super) fn run_amiga_hard_disk(&mut self) -> bool {
        let Some(path) = self.amiga_hard_disk_in_front() else { return false };
        if self.docs[self.active].is_modified() {
            self.message("Run on machine", tr("Save the hard disk's changes first: the Amiga reads it from its file.").into());
        } else if let Err(why) = amiga::takes_hard_disk(&path) {
            self.message("Run on machine", why);
        } else {
            self.start_or_ask_about(path, false);
        }
        true
    }

    /// Starts a machine with a hard disk, or asks first if it hasn't been asked about.
    pub(super) fn start_or_ask_about(&mut self, path: PathBuf, pc: bool) {
        if crate::disk_take::is_allowed(&path) {
            self.start_hard_disk(&path, pc);
        } else {
            self.running.asked_disk = Some(Box::new(DiskQuestion { path, pc, copying: None, problem: String::new() }));
        }
    }

    fn start_hard_disk(&mut self, path: &std::path::Path, pc: bool) {
        if pc { self.start_pc_hard_disk(path) } else { self.start_amiga_hard_disk(path) }
    }

    /// The Amiga hard disk image in front, unless a program on it was chosen, which runs by itself.
    pub(super) fn amiga_hard_disk_in_front(&self) -> Option<PathBuf> {
        let doc = self.docs.get(self.active)?;
        let path = doc.path.clone().filter(|path| crate::disk_take::is_amiga_disk(path))?;
        let program = doc.browser.as_ref().filter(|browser| browser.file_picked()).and_then(|browser| browser.selected_file()).and_then(Result::ok);
        (!program.is_some_and(|(name, bytes)| Runnable::from_file(&name, bytes).is_some())).then_some(path)
    }

    fn start_amiga_hard_disk(&mut self, path: &std::path::Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let folder = crate::retro::system_folder();
        let own = Own { model: model_for_disk(folder.as_deref()), disk: path.display().to_string() };
        let run = Runnable { machine: Machine::Amiga, format: Format::Adf, name: name.clone(), bytes: std::sync::Arc::default() };
        match self.start_built_in_amiga(run, None, Some(own), folder.as_deref()) {
            Ok(()) => self.running.note = Some((tf!("Running {name} on {}", tr(TARGET_NAME)), Instant::now())),
            Err(why) => self.message("Run on machine", why),
        }
    }

    /// F9 or Run on with a CD's image in front: an AAA Amiga, which has the CD-ROM drive, starts with it in CD0:. False if
    /// it isn't one, or a program on it has been chosen.
    pub(super) fn run_amiga_cd(&mut self) -> bool {
        let Some(path) = self.amiga_cd_in_front() else { return false };
        self.start_amiga_cd(path);
        true
    }

    /// The CD image in front, unless a program on it was chosen, which runs by itself.
    pub(super) fn amiga_cd_in_front(&self) -> Option<PathBuf> {
        let doc = self.docs.get(self.active)?;
        let path = doc.path.clone().filter(|path| crate::cd_drive::is_image(path))?;
        let program = doc.browser.as_ref().filter(|browser| browser.file_picked()).and_then(|browser| browser.selected_file()).and_then(Result::ok);
        (!program.is_some_and(|(name, bytes)| Runnable::from_file(&name, bytes).is_some())).then_some(path)
    }

    fn start_amiga_cd(&mut self, path: PathBuf) {
        let chosen = amiga::chosen();
        if chosen.plain_kickstart {
            return self.message("Run on machine", tr("The AAA Amiga's CD-ROM drive needs Kickstart 3.3, which is switched off in its panel. Tick Kickstart 3.3 there to run a CD.").into());
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // It starts from the CD, so no hard disk is to be there before it.
        let own = Own { model: chosen.model.filter(|model| model.is_aaa()).unwrap_or(Model::Aaa), disk: String::new() };
        let run = Runnable { machine: Machine::Amiga, format: Format::Adf, name: name.clone(), bytes: std::sync::Arc::default() };
        let folder = crate::retro::system_folder();
        let started = self.start_built_in_amiga(run, None, Some(own), folder.as_deref()).and_then(|()| match self.running.sessions.last_mut().map(|session| &mut session.kind) {
            Some(SessionKind::Amiga { machine, .. }) => machine.put_cd(CdFrom::Image(path)),
            _ => Ok(()),
        });
        match started {
            Ok(()) => self.running.note = Some((tf!("Running {name} on {}", tr(TARGET_NAME)), Instant::now())),
            Err(why) => self.message("Run on machine", why),
        }
    }

    /// The question about a hard disk, and the copy it can make.
    pub(super) fn hard_disk_question(&mut self, ctx: &Context) {
        let Some(mut question) = self.running.asked_disk.take() else { return };
        if let Some(copying) = &question.copying {
            match copying.poll() {
                None => ctx.request_repaint_after(Duration::from_millis(200)),
                Some(Ok(())) => {
                    let to = copying.to.clone();
                    crate::disk_take::allow(&to);
                    if self.open_path(&to) {
                        self.start_hard_disk(&to, question.pc);
                    }
                    return;
                }
                Some(Err(why)) => (question.copying, question.problem) = (None, why),
            }
        }
        let name = question.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (mut close, mut write, mut copy) = (question.copying.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)), false, false);
        crate::fit::Dialog::new(tr("Run on machine")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(460.0);
            let words = if question.pc { tf!("The PC writes to its hard disk as it runs, so {name} itself will change. Run it, or a copy of it?") } else { tf!("The Amiga writes to its hard disk as it runs, so {name} itself will change. Run it, or a copy of it?") };
            ui.add(egui::Label::new(words).wrap());
            ui.add_space(6.0);
            if let Some(copying) = &question.copying {
                let (so_far, all) = copying.progress();
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tf!("Copying: {} of {} MB", so_far >> 20, all >> 20));
                });
                return;
            }
            if !question.problem.is_empty() {
                ui.add(egui::Label::new(RichText::new(question.problem.as_str()).color(theme::rainbow_mistake())).wrap());
            }
            ui.horizontal(|ui| {
                write = ui.button(tr("Run it")).on_hover_text(tr("What the machine saves is kept on it. It isn't asked again for this one.")).clicked();
                copy = ui.button(tr("Run a copy")).on_hover_text(tr("Makes a copy in the same folder, opens it and runs that. This one stays as it is.")).clicked();
                close |= ui.button(tr("Cancel")).clicked();
            });
        });
        if write {
            crate::disk_take::allow(&question.path);
            return self.start_hard_disk(&question.path, question.pc);
        }
        if copy {
            question.problem.clear();
            question.copying = Some(crate::disk_take::Taking::start(question.path.clone(), crate::disk_take::free_copy_name(&question.path)));
        }
        if !close {
            self.running.asked_disk = Some(question);
        }
    }

    /// The same on a saved machine, which is an AAA one.
    pub(super) fn run_built_in_amiga_with(&mut self, run: Runnable, saved: Option<Saved>) -> Result<(), String> {
        let doc_id = self.docs[self.active].id;
        // Its old run goes first, so its lock is let go before it's taken again.
        if saved.is_some() {
            self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Amiga { doc_id: d, .. } if d == doc_id));
        }
        self.start_built_in_amiga(run, saved, None, crate::retro::system_folder().as_deref())
    }

    /// The same with the Kickstarts of a folder.
    pub(super) fn start_built_in_amiga(&mut self, run: Runnable, saved: Option<Saved>, own: Option<Own>, folder: Option<&std::path::Path>) -> Result<(), String> {
        let doc_id = self.docs[self.active].id;
        let hold = cfg!(test) || self.screenshot.is_some();
        let name = saved.as_ref().map(|saved| saved.name.clone());
        // One with a hard disk goes first, so it lets go of that before it's opened again.
        if !settings(saved.as_ref(), own.as_ref()).hard_disk.is_empty() {
            self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Amiga { doc_id: d, .. } if d == doc_id));
        }
        for session in &self.running.sessions {
            if let SessionKind::Amiga { machine, doc_id: d, .. } = &session.kind
                && *d == doc_id
            {
                machine.settle();
            }
        }
        let mut machine = AmigaRun::start(&run, saved, own, folder, self.speaker(), hold)?;
        if let (Some(name), Some(store)) = (name, crate::machine_store::Store::standard()) {
            store.touch(&name);
        }
        // F9 on a floppy that was made here, as its file has it, can write to it.
        if let Some(path) = self.docs[self.active].path.as_ref().filter(|path| crate::own_disks::is_image(path) && crate::own_disks::is_ours(path))
            && let Ok(disk) = Floppy::read(path.clone())
            && disk.bytes == run.bytes
        {
            let _ = machine.put(0, disk);
        }
        // What was set in the debugger of the last run is kept.
        let kept = super::run_host::debugging_of(&mut self.running.sessions, doc_id).and_then(|(_, debug)| debug.remote.amiga.take());
        let assembly = self.running.assembled.as_ref().filter(|made| made.doc_id == doc_id && run.format == Format::Hunk && made.runnable.as_ref().is_ok_and(|made| made.bytes == run.bytes)).map(|made| made.assembly.clone());
        machine.debug_again(doc_id, assembly, kept, &run.bytes, self.waker.clone());
        let error = machine.trouble.take();
        self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Amiga { doc_id: d, .. } if d == doc_id));
        let kind = SessionKind::Amiga { machine: Box::new(machine), doc_id, run: Box::new(run.clone()), texture: None, error, shown: u64::MAX };
        self.running.sessions.push(Session { target: TARGET_NAME.into(), machine: Machine::Amiga, file: run.name.clone(), kind, started: Instant::now() });
        Ok(())
    }

    pub(super) fn built_in_amiga_of(&self, doc_id: u64) -> Option<usize> {
        self.running.sessions.iter().position(|s| matches!(&s.kind, SessionKind::Amiga { doc_id: d, .. } if *d == doc_id))
    }

    /// For a screenshot: it runs on for a number of frames.
    pub(in crate::app) fn run_amiga_frames_for_screenshot(&mut self, frames: usize) {
        for session in &self.running.sessions {
            if let SessionKind::Amiga { machine, .. } = &session.kind
                && let Some(amiga) = &machine.amiga
            {
                amiga.run(frames);
            }
        }
    }

    /// For a screenshot: the file in front on the built-in Amiga for a number of frames, with a video
    /// on its genlock: "FRAMES" or "FRAMES|VIDEO". "ask" is F9 on a hard disk.
    pub(in crate::app) fn amiga_screenshot_step(&mut self, value: &str) {
        if value == "ask" {
            let _ = self.run_amiga_hard_disk() || self.run_pc_hard_disk();
            return;
        }
        let (frames, video) = value.split_once('|').map_or((value, None), |(frames, video)| (frames, Some(video)));
        if let Some(disk) = self.amiga_hard_disk_in_front() {
            self.start_amiga_hard_disk(&disk);
        } else if self.run_amiga_cd() {
            // It's in the drive.
        } else if let Ok(Some(run)) = self.runnable() {
            self.run_on(super::run_host::Target::Amiga, run);
        }
        if let (Some(video), Some(tools)) = (video, crate::ffmpeg::find()) {
            self.amiga_genlock(self.running.sessions.len().saturating_sub(1), tools, std::path::Path::new(video), &Context::default());
        }
        self.run_frames_for_screenshot(frames.parse().unwrap_or(1000));
    }

    /// For a picture: drives added to the Amiga that's running, by number.
    pub(super) fn amiga_add_drives_for_screenshot(&mut self, which: &str) {
        if let Some(SessionKind::Amiga { machine, .. }) = self.running.sessions.last_mut().map(|s| &mut s.kind) {
            if let Some(path) = which.strip_prefix("cd ") {
                let from = path.strip_prefix("host ").map_or_else(|| CdFrom::Image(path.into()), |drive| CdFrom::Host(drive.into()));
                if let Err(why) = machine.put_cd(from) {
                    eprintln!("{why}");
                }
                self.run_frames_for_screenshot(600);
                return;
            }
            // "in N FILE" puts a disk in a drive instead, as its button would, and gives the Amiga time to see it.
            if let Some((n, path)) = which.strip_prefix("in ").and_then(|rest| rest.split_once(' ')) {
                if let (Ok(n), Ok(disk)) = (n.parse(), Floppy::read(path.into())) {
                    let _ = machine.put(n, disk);
                }
                self.run_frames_for_screenshot(600);
                return;
            }
            for n in which.split_whitespace().filter_map(|n| n.parse().ok()).filter(|n| *n < DRIVES.len()) {
                let _ = machine.drive_act(n, Act::Add);
            }
        }
    }

    /// Whether a genlock's video is still to come, for a picture of the window.
    pub(super) fn amiga_video_busy(&self) -> bool {
        self.running.sessions.iter().any(|session| matches!(&session.kind, SessionKind::Amiga { machine, .. } if machine.video.as_ref().is_some_and(|(_, opening)| opening.busy())))
    }

    /// Gives the genlock of one that's running a video.
    fn amiga_genlock(&mut self, session: usize, tools: crate::ffmpeg::Tools, path: &std::path::Path, ctx: &Context) {
        if let Some(SessionKind::Amiga { machine, .. }) = self.running.sessions.get_mut(session).map(|s| &mut s.kind) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            machine.genlock(Some((name, Opening::start(tools, path, ctx))));
        }
    }

    /// The panel for the built-in Amiga running the file in front.
    pub(super) fn built_in_amiga_panel(&mut self, ui: &mut Ui) {
        // A file that's part of the program it's running has it beside it too.
        let Some(doc_id) = self.debugged_with(self.active).or_else(|| self.docs.get(self.active).map(|doc| doc.id)) else { return };
        let Some(index) = self.built_in_amiga_of(doc_id) else { return };
        let silent = cfg!(test) || self.screenshot.is_some();
        let ctx = ui.ctx().clone();
        let focus_id = focus_id();
        let session = &mut self.running.sessions[index];
        let file = session.file.clone();
        let SessionKind::Amiga { machine: on, texture, error, shown, .. } = &mut session.kind else { return };
        let (mut power, mut drive, mut speed, mut aspect, mut megahertz) = (false, false, 1.0, 1.26, 0.0);
        if let Some(amiga) = &on.amiga {
            let mut now = amiga.shown.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(trouble) = now.trouble.take() {
                *error = Some(trouble);
            }
            (power, drive, speed, aspect, megahertz) = (now.power, now.drive, now.speed, now.aspect, now.megahertz);
            if (*shown != now.frames || texture.is_none()) && now.height > 0 {
                *shown = now.frames;
                let image = egui::ColorImage::from_rgba_unmultiplied([now.width, now.height], &now.picture);
                match texture {
                    Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                    None => *texture = Some(ctx.load_texture("built-in-amiga", image, egui::TextureOptions::LINEAR)),
                }
            }
        }
        let (mut stop, mut restart, mut set_up, mut hold, mut debug) = (false, false, false, false, false);
        let (mut choose_video, mut no_video, mut bench, mut choose_workbench, mut choose_disk) = (false, false, false, false, false);
        let mut demo = false;
        let mut disks = None;
        let mut state = None;
        let mut chosen = on.settings();
        let before = chosen.clone();
        let focused = ctx.memory(|m| m.has_focus(focus_id));
        let frame = egui::Frame::new().fill(theme::field()).inner_margin(egui::Margin::symmetric(8, 4));
        Panel::right("built-in-amiga-panel").default_size(740.0).size_range(260.0..=1600.0).resizable(true).frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}: {file}", on.model.name())).color(theme::text_dim()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::access::called(ui.add(Button::new(RichText::new(tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Switch it off").on_hover_text(tr("Switch it off")).clicked() {
                        stop = true;
                    }
                    crate::full_screen::button(ui);
                    if ui.small_button(tr("Restart")).on_hover_text(tr("Switches it off and on with the floppy it was started with")).clicked() {
                        restart = true;
                    }
                    let Some(amiga) = on.amiga.as_mut() else { return };
                    if ui.small_button(tr("Reset")).on_hover_text(tr("What Ctrl and both Amiga keys do: it starts again with the floppies that are in it")).clicked() {
                        amiga.ask(Ask::Reset);
                        on.drives.added = false;
                    }
                    // As small as the buttons beside it.
                    let padding = std::mem::replace(&mut ui.spacing_mut().button_padding.y, 0.0);
                    crate::fit::menu_button(ui, eframe::egui::RichText::new(tr("State")).small(), |ui| {
                        ui.spacing_mut().button_padding.y = padding;
                        let all = states::all();
                        // Only the states' names need much room.
                        ui.set_max_width(if all.is_empty() { 220.0 } else { 440.0 });
                        if ui.button(tr("Save its state")).on_hover_text(tr("Keeps everything in the Amiga as it is now, floppies and all, to go back to later")).clicked() {
                            state = Some(StateAct::Save);
                            ui.close();
                        }
                        if ui.button(tr("Save its state as\u{2026}")).clicked() {
                            state = Some(StateAct::SaveAs);
                            ui.close();
                        }
                        if ui.button(tr("Load a state\u{2026}")).clicked() {
                            state = Some(StateAct::Choose);
                            ui.close();
                        }
                        if all.is_empty() {
                            return;
                        }
                        ui.separator();
                        for (name, path) in all.into_iter().take(12) {
                            if ui.button(name).on_hover_text(tr("Goes back to this state. What the Amiga is doing now is lost, unless you save it first.")).clicked() {
                                state = Some(StateAct::Load(path));
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button(tr("Show the saved states")).on_hover_text(tr("Opens their folder, to rename them or delete them")).clicked() {
                            state = Some(StateAct::Show);
                            ui.close();
                        }
                    }).response.on_hover_text(tr("Saves the Amiga just as it is, and goes back to when it was saved"));
                    ui.spacing_mut().button_padding.y = padding;
                    if ui.small_button(tr("Debug")).on_hover_text(tr("Shows or puts away the debugger, which stops what the Amiga is running, a line or an instruction at a time, and shows its registers and memory")).clicked() {
                        debug = true;
                    }
                    let paused = amiga.paused;
                    if ui.small_button(tr(if paused { "Carry on" } else { "Pause" })).clicked() {
                        amiga.pause(!paused);
                    }
                    if on.speaker.is_some() && ui.small_button(tr(if amiga.hushed() { "Sound on" } else { "Mute" })).clicked() {
                        amiga.hush(!amiga.hushed());
                    }
                });
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                // An AAA machine's drives are of one kind.
                let kinds = if on.model.is_aaa() { &[][..] } else { &KINDS[..] };
                disks = crate::floppy_drives::button(ui, &DRIVES, kinds, &on.drives, &blanks().map(|(words, high, _)| (words, high)), on.cd_row().as_ref());
                for (name, disk) in on.floppy_labels() {
                    ui.label(RichText::new(format!("{name} {}", disk.unwrap_or_else(|| tr("empty").into()))).size(12.0).color(theme::text_dim()));
                }
                if on.model.is_aaa() {
                    ui.label(RichText::new(format!("CD0: {}", on.cd.name().unwrap_or_else(|| tr("empty").into()))).size(12.0).color(theme::text_dim()));
                }
                let speeds = [(false, tr("Drives: actual speed")), (true, tr("Drives: as fast as possible"))];
                egui::ComboBox::from_id_salt("built-in-amiga-drives").selected_text(speeds[usize::from(chosen.fast_disks)].1).show_ui(ui, |ui| {
                    for (fast, words) in speeds {
                        ui.selectable_value(&mut chosen.fast_disks, fast, words);
                    }
                }).response.on_hover_text(tr("As fast as possible reads a track at once and leaves the rest of the Amiga at its own speed. A few games and demos with their own loaders need the actual speed."));
                if on.model.is_aaa() {
                    let speeds = [(false, tr("CD: double speed")), (true, tr("CD: as fast as possible"))];
                    egui::ComboBox::from_id_salt("built-in-amiga-cd").selected_text(speeds[usize::from(chosen.fast_cd)].1).show_ui(ui, |ui| {
                        for (fast, words) in speeds {
                            ui.selectable_value(&mut chosen.fast_cd, fast, words);
                        }
                    }).response.on_hover_text(tr("Double speed is 300 KB a second, as a CD-ROM drive of the time read. Music CDs play the same either way."));
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mut model = on.model;
                if let Some((saved, _)) = &on.saved {
                    ui.label(RichText::new(saved.name.as_str()).strong()).on_hover_text(tr("A saved machine, with settings and a hard disk of its own"));
                } else {
                    egui::ComboBox::from_id_salt("built-in-amiga-model").selected_text(model.name()).show_ui(ui, |ui| {
                        for m in Model::ALL {
                            ui.selectable_value(&mut model, m, m.name());
                        }
                    });
                }
                if model != on.model {
                    chosen.model = Some(model);
                }
                ui.checkbox(&mut chosen.ntsc, "NTSC").on_hover_text(tr("An American Amiga: 60 frames a second and fewer lines"));
                ui.checkbox(&mut chosen.stick, tr("Arrow keys are the joystick")).on_hover_text(tr("The arrow keys and Ctrl are a joystick in the second port, instead of keys"));
                if amiga::accelerator_box(ui, "built-in-amiga-accelerator", &mut chosen.accelerator) && chosen.accelerator.is_some() && chosen.memory(on.model).fast == 0 {
                    // It's little use with nothing but the chips' memory.
                    let memory = amiga::Memory { fast: 8, ..chosen.memory(on.model) };
                    chosen.set_memory(on.model, memory);
                }
                let mut memory = chosen.memory(on.model);
                amiga::memory_boxes(ui, "built-in-amiga-memory", on.model, &mut memory);
                chosen.set_memory(on.model, memory);
                if on.model.is_aaa() {
                    let mut newer = !chosen.plain_kickstart;
                    ui.checkbox(&mut newer, tr("Kickstart 3.3")).on_hover_text(tr("Limoniter's own addition to your Kickstart 3.1, which gives the system AAA's screens and chunky pixels. Without it, it's as an older Amiga."));
                    chosen.plain_kickstart = !newer;
                }
                if on.model == Model::A500 {
                    ui.checkbox(&mut chosen.limstart, tr("LimStart 1.3 (test)")).on_hover_text(tr("Limoniter's own system in place of Commodore's Kickstart 1.3, which needs no ROM of yours. It's still being tested, so not everything runs on it."));
                }
                if ui.small_button(tr("Kickstarts\u{2026}")).on_hover_text(tr("Set up the Amiga, which finds the Kickstarts on this computer")).clicked() {
                    set_up = true;
                }
                if on.amiga.is_some() {
                    ui.label(RichText::new(on.kickstart.as_str()).size(11.5).color(theme::text_faint()));
                    let light = |on: bool, colour| RichText::new("\u{25A0}").color(if on { colour } else { theme::text_faint() });
                    ui.label(light(power, egui::Color32::from_rgb(230, 60, 50))).on_hover_text(tr("The power light"));
                    ui.label(light(drive, egui::Color32::from_rgb(90, 200, 90))).on_hover_text(tr("A drive's motor is on"));
                    if chosen.accelerator.is_some_and(amiga::Accelerator::is_unlimited) {
                        ui.label(RichText::new(tf!("now {} MHz", megahertz.round() as u32)).size(11.5).color(theme::text_faint())).on_hover_text(tr("How fast its processor is going. It changes with what else this computer is doing."));
                    }
                    if speed < 0.95 {
                        ui.label(RichText::new(tf!("{}% of its speed", (speed * 100.0) as u32)).size(11.5).color(theme::text_faint()));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let what = on.video.as_ref().map_or_else(|| tr("none").into(), |(name, _)| name.clone());
                ui.label(RichText::new(tf!("Genlock: {what}")).size(12.0).color(theme::text_dim())).on_hover_text(tr("A genlock puts the Amiga's picture over a video: the video shows wherever the Amiga's background would"));
                if ui.small_button(tr("Video\u{2026}")).on_hover_text(tr("Gives the genlock an MP4 or another video, as if a player were plugged into it")).clicked() {
                    choose_video = true;
                }
                if let Some((_, opening)) = &on.video {
                    let mut again = !chosen.video_once;
                    ui.checkbox(&mut again, tr("Loop")).on_hover_text(tr("From its end the video goes on from its start"));
                    let mut heard = !chosen.video_hushed;
                    ui.checkbox(&mut heard, tr("Its sound"));
                    (chosen.video_once, chosen.video_hushed) = (!again, !heard);
                    no_video = ui.small_button(tr("Take off")).clicked();
                    match opening {
                        Opening::Asking(..) => drop(ui.label(RichText::new(opening.waiting()).size(12.0).color(theme::text_faint()))),
                        Opening::Failed(why) => drop(ui.colored_label(theme::rainbow_mistake(), why.as_str())),
                        Opening::Ready(player) => {
                            if let Some(why) = &player.trouble {
                                ui.colored_label(theme::rainbow_mistake(), why.as_str());
                            }
                        }
                    }
                }
                if ui.small_button(tr("Benchmark")).on_hover_text(tr("Starts this Amiga with OS Bench, which times lines, fills, text and the rest on any of its screens. It needs Kickstart 3.0 or later.")).clicked() {
                    bench = true;
                }
                if has_demo_disk(on.model, chosen.plain_kickstart) && ui.small_button(tr("AAA demo disk")).on_hover_text(tr("Starts this Amiga with a disk of demos for its chips in DF0:, the boing ball and OS Bench among them")).clicked() {
                    demo = true;
                }
            });
            // The AAA one's hard disk is 3.3's doing, and the others' their own Kickstart's.
            let newer = on.model.is_aaa() && !chosen.plain_kickstart;
            if newer || on.model.has_hard_disk() && !on.model.is_aaa() {
                ui.horizontal_wrapped(|ui| {
                    if newer {
                    let what = on.workbench.clone().unwrap_or_else(|| tr("none").into());
                    ui.label(RichText::new(tf!("Workbench in ROM: {what}")).size(12.0).color(theme::text_dim())).on_hover_text(tr("With your Workbench 3.1 disk in its ROM, the Amiga comes up with its Workbench when there's no floppy to start from. A floppy that starts by itself still does. Limoniter looks for the disk where Kickstarts are looked for, and keeps a copy beside them."));
                    if ui.small_button(tr("Disk\u{2026}")).on_hover_text(tr("Chooses the Workbench disk, an ADF file. It's packed into the ROM each time, and isn't changed.")).clicked() {
                        choose_workbench = true;
                    }
                    if on.workbench.is_some() {
                        if ui.small_button(tr("Start it")).on_hover_text(tr("Ejects the floppies and resets the Amiga, which then comes up with this Workbench")).clicked() {
                            (0..DRIVES.len()).for_each(|n| on.eject(n));
                            on.drives.added = false;
                            on.ask(Ask::Reset);
                        }
                        if ui.small_button(tr("Take out")).clicked() {
                            chosen.workbench.clear();
                            chosen.no_workbench = true;
                        }
                    }
                    }
                    let what = std::path::Path::new(&chosen.hard_disk).file_name().map_or_else(|| tr("none").into(), |name| name.to_string_lossy().into_owned());
                    ui.add_space(8.0);
                    ui.label(RichText::new(tf!("Hard disk: {what}")).size(12.0).color(theme::text_dim())).on_hover_text(tr("An AmigaDOS hard disk image (HDF), whose first partition is DH0:. The Amiga starts from it when there's no floppy to start from, and writes to it."));
                    // A saved machine's is its own, made and changed in Retro, Machines.
                    if on.saved.is_none() && ui.small_button(tr("Choose\u{2026}")).clicked() {
                        choose_disk = true;
                    }
                    if on.saved.is_none() && !chosen.hard_disk.is_empty() && ui.small_button(tr("Take off")).clicked() {
                        chosen.hard_disk.clear();
                    }
                });
            }
            if let Some(problem) = error.as_ref() {
                ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::rainbow_mistake())).wrap());
            }
            if let Some((path, disk)) = &on.asking {
                ui.add(egui::Label::new(RichText::new(tf!("The hard disk {disk} has been written to since that state was saved, and it isn't part of the state. If the Amiga goes back, it won't know of the changes, and may spoil what's on the disk when it next writes to it.")).color(theme::rainbow_mistake())).wrap());
                ui.horizontal(|ui| {
                    if ui.button(tr("Go back anyway")).clicked() {
                        state = Some(StateAct::Agreed(path.clone()));
                    }
                    if ui.button(tr("Stay here")).clicked() {
                        state = Some(StateAct::Stay);
                    }
                });
            }
            if on.amiga.is_none() {
                ui.add_space(12.0);
                let words = tf!("The {} needs its Kickstart, the system in its ROM, which is still sold and can't come with Limoniter. Kickstarts... above finds the ones you have; then press Restart. Or choose another Amiga.", on.model.name());
                ui.add(egui::Label::new(RichText::new(words).color(theme::text())).wrap());
                return;
            }
            let room = egui::vec2(ui.available_width(), (ui.available_height() - 40.0).max(200.0));
            let width = room.x.min(room.y * aspect);
            let size = egui::vec2(width, width / aspect);
            let rect = ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - size.x).max(0.0) / 2.0);
                ui.allocate_exact_size(size, egui::Sense::hover()).0
            }).inner;
            crate::full_screen::Screen::new(focus_id).show(ui, rect, |ui, rect, fresh| {
                let response = ui.interact(rect, focus_id, egui::Sense::click());
                crate::access::named(&response, egui::Role::Canvas, tr("The Amiga's screen: click it to type and use its mouse"));
                on.paint_video(ui, rect, &chosen, silent);
                if let Some(texture) = texture {
                    ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
                if (response.clicked() || fresh) && !on.mouse_held {
                    hold = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::CursorPosition(rect.center()));
                    super::arc_host::hold_mouse(ui.ctx(), true);
                }
                if on.mouse_held || hold {
                    // Held, the pointer can be anywhere as it clicks, and a click elsewhere takes the keyboard away.
                    response.request_focus();
                    ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                }
                if focused {
                    crate::full_screen::ring(ui, rect);
                    ui.memory_mut(|m| m.set_focus_lock_filter(focus_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
                }
            });
            let words = if on.mouse_held {
                tr("The Amiga has the mouse and every key: F12 lets them go. Page Up and Page Down are the Amiga keys, and Insert is Help.")
            } else {
                tr("Click the screen to type on the Amiga and use its mouse.")
            };
            ui.add(egui::Label::new(RichText::new(words).color(theme::text_faint()).size(12.0)).wrap());
        });
        on.input(&ctx, focused || on.mouse_held);
        // The click that gives it the mouse isn't the Amiga's.
        on.mouse_held |= hold;
        if on.amiga.as_ref().is_some_and(|amiga| !amiga.paused) {
            ctx.request_repaint_after(Duration::from_millis(10));
        }
        if let Some(act) = state {
            on.let_go(&ctx);
            on.asking = None;
            *error = on.state_act(act, &file).err().or_else(|| on.trouble.take());
        }
        match disks {
            Some((n, Act::Insert)) => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A floppy for the Amiga")).add_filter(tr("Amiga or PC floppy"), &["adf", "img", "ima"]).pick_file() {
                    *error = Floppy::read(path).and_then(|disk| on.put(n, disk)).err();
                }
            }
            Some((n, Act::New(which))) => {
                let (words, _, blank) = blanks()[which];
                let name = format!("{}.{}", tr("New disk"), blank.ending());
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the new disk")).set_file_name(&name).add_filter(words, &[blank.ending()]).save_file() {
                    *error = on.new_disk(n, which, path).err();
                }
            }
            Some((_, Act::CdInsert)) => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A CD for the Amiga")).add_filter(tr("CD image"), &["iso", "bin", "cue", "zip"]).pick_file() {
                    *error = on.put_cd(CdFrom::Image(path)).err();
                    chosen.cd_drive = on.cd_host();
                }
            }
            Some((n, act)) => {
                *error = on.drive_act(n, act).err();
                on.keep_drives(&mut chosen);
            }
            None => {}
        }
        if choose_workbench && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A Workbench disk for the ROM")).add_filter(tr("Amiga floppy"), &["adf"]).pick_file() {
            // One that will do is kept, as the one that was found would be.
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let kept = std::fs::read(&path).map_err(|e| tf!("{} couldn't be read: {e}", path.display())).and_then(|disk| crate::kickstart33::rom_with_disk(&name, &disk).map(|_| disk));
            match kept {
                Ok(disk) => {
                    let to = crate::retro::system_folder().map(|folder| folder.join(crate::kickstart33::KEPT)).filter(|to| *to != path);
                    let copied = to.is_some_and(|to| std::fs::write(to, disk).is_ok());
                    chosen.workbench = if copied { String::new() } else { path.display().to_string() };
                    chosen.no_workbench = false;
                    restart = true;
                }
                Err(why) => *error = Some(why),
            }
        }
        if choose_disk && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A hard disk for the Amiga")).add_filter(tr("Amiga hard disk"), &["hdf"]).pick_file() {
            chosen.hard_disk = path.display().to_string();
        }
        if chosen != before {
            // A joystick can be plugged in while it's on; most else is another machine.
            restart |= chosen.model != before.model || chosen.ntsc != before.ntsc || chosen.plain_kickstart != before.plain_kickstart || chosen.workbench != before.workbench || chosen.no_workbench != before.no_workbench || chosen.limstart != before.limstart || chosen.hard_disk != before.hard_disk || chosen.accelerator != before.accelerator || chosen.memory(on.model) != before.memory(on.model);
            on.let_go(&ctx);
            on.ask(Ask::FastDisks(chosen.fast_disks));
            on.ask(Ask::FastCd(chosen.fast_cd));
            if let Err(why) = on.set(chosen) {
                *error = Some(why);
            }
        }
        if no_video {
            on.genlock(None);
        }
        if choose_video {
            match crate::ffmpeg::find() {
                None => self.message(TARGET_NAME, tr("FFmpeg plays the genlock's video, and it isn't on this computer. Open a video in Limoniter to see how to get it.").to_string()),
                Some(tools) => {
                    if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A video for the genlock")).add_filter(tr("Videos"), &crate::ffmpeg::ENDINGS).add_filter(tr("All files"), &["*"]).pick_file() {
                        self.amiga_genlock(index, tools, &path, &ctx);
                    }
                }
            }
        }
        if debug {
            let waker = self.waker.clone();
            if let SessionKind::Amiga { machine, .. } = &mut self.running.sessions[index].kind {
                let new = machine.debug.is_none();
                if new {
                    machine.debug_with(doc_id, Default::default(), &[], waker);
                }
                if let Some(debug) = &mut machine.debug
                    && let Some(shown) = &mut debug.remote.amiga
                {
                    let marked = shown.marks.as_ref().is_some_and(|marks| !marks.points.is_empty() || !marks.watches.is_empty());
                    shown.open = Some(new || !shown.open.unwrap_or(marked));
                    if shown.open == Some(false) {
                        debug.remote.ask(crate::remote_debug::Ask::CarryOn);
                    }
                }
            }
        }
        if stop || restart || bench || demo {
            let SessionKind::Amiga { machine, run, .. } = &mut self.running.sessions[index].kind else { return };
            machine.let_go(&ctx);
            machine.settle();
            let video = machine.video.take();
            let drives = std::mem::take(&mut machine.drives);
            let cd = std::mem::take(&mut machine.cd);
            let saved = machine.saved.take().map(|(saved, _)| saved);
            let own = machine.own.take();
            let kept = machine.debug.as_mut().and_then(|debug| debug.remote.amiga.take()).filter(|_| !bench && !demo);
            let mut run = (**run).clone();
            if bench {
                match crate::cli_assemble::assemble(std::path::Path::new("Bench.s"), crate::amiga_starters::BENCH) {
                    Ok(program) => run = Runnable { machine: Machine::Amiga, format: Format::Hunk, name: "Bench".into(), bytes: std::sync::Arc::new(program) },
                    Err(problems) => return self.message(TARGET_NAME, problems.join("\n")),
                }
            }
            if demo {
                run = demo_disk();
            }
            self.running.sessions.remove(index);
            if stop {
                return;
            }
            // It's started for the file in front, which may be only a part of the program.
            let front = self.active;
            self.active = self.docs.iter().position(|doc| doc.id == doc_id).unwrap_or(front);
            let bytes = run.bytes.clone();
            let waker = self.waker.clone();
            let started = self.start_built_in_amiga(run, saved, own, crate::retro::system_folder().as_deref());
            self.active = front;
            if let Err(problem) = started {
                self.message(TARGET_NAME, problem);
            } else if let Some(SessionKind::Amiga { machine, .. }) = self.running.sessions.last_mut().map(|s| &mut s.kind) {
                if let Some(kept) = kept {
                    machine.debug_again(doc_id, kept.assembly.clone(), Some(kept), &bytes, waker);
                }
                machine.take_disks(drives);
                machine.take_cd(cd);
                if video.is_some() {
                    machine.genlock(video);
                }
            }
        }
        if set_up {
            self.open_amiga_setup();
        }
    }
}

/// Whether a model shows the AAA demo disk's button: its programs need Kickstart 3.3.
fn has_demo_disk(model: Model, plain_kickstart: bool) -> bool {
    model.is_aaa() && !plain_kickstart
}

fn demo_disk() -> Runnable {
    Runnable { machine: Machine::Amiga, format: Format::Adf, name: "AAA-Demo-Disk.adf".into(), bytes: std::sync::Arc::new(crate::amiga_starters::AAA_DEMO_DISK.to_vec()) }
}

#[path = "amiga_state_host.rs"]
mod states;

#[cfg(test)]
#[path = "amiga_machine_host_tests.rs"]
mod tests;

//! The window's side of emulators in Limoniter's window (see `retro`): the panel beside the file a program came
//! from, showing the core's pictures, with the keyboard (a computer's keys, or a console's joypad) and the mouse
//! sent while the screen has the keyboard; Pause, Reset, Save state and Load state; the core's options; and the
//! machine's memory. And the part of Get an emulator that downloads the cores and the helper.

use super::*;
use crate::retro::{self, Helper};
use crate::running::Machine;
use crate::retro_mouse::{self, Cal, Calibration, Stage, Tracker};
use run_host::{Session, SessionKind};
use std::time::Instant;

/// How often the memory shown is read again while the machine runs.
const MEMORY_EVERY: Duration = Duration::from_millis(150);
/// The memory view's window on memory, as `debug_panel::memory_section` shows it.
const MEMORY_WINDOW: usize = 128;
/// The most of a core's memory the trainer reads at once (the helper's own limit is the same).
const TRAINER_MOST: usize = 1 << 20;

/// A machine running in a core, and what the panel keeps about it.
pub(super) struct RetroRun {
    helper: Option<Helper>,
    pub core: &'static retro::Core,
    pub machine: Machine,
    /// The newest frame shown, and its size.
    frame: u64,
    size: [usize; 2],
    pub paused: bool,
    pub muted: bool,
    /// Libretro key codes held down, and the joypad's buttons.
    keys: Vec<u32>,
    joypad: u16,
    modifiers: egui::Modifiers,
    mouse_buttons: u8,
    /// The PC's mouse is the machine's, kept in the window and hidden, until F12 or the middle button (as WinUAE).
    mouse_held: bool,
    /// The mouse's calibration and where its pointer is (see `retro_mouse`).
    mouse: MouseState,
    /// The memory view: whether it's open, the address typed, the bytes read and where they start, those
    /// read before them, the read waiting for its reply, and when memory was last read.
    show_memory: bool,
    show_options: bool,
    typed: String,
    memory: Option<(usize, Vec<u8>)>,
    memory_before: Option<(usize, Vec<u8>)>,
    reading: Option<u64>,
    read_at: Option<Instant>,
    /// Commands whose replies are waited for, and what to say when each comes.
    waiting: Vec<(u64, String)>,
    pub note: Option<String>,
    /// The folder this run's program and frames are in, tidied away when it stops.
    folder: PathBuf,
    /// Where Save state keeps this program's state.
    state_file: PathBuf,
    /// The trainer's reads and writes of the machine's memory, which go through the helper like the memory view's.
    trainer: Trainer,
    /// The saved machine this is running, with its lock, if it isn't a fresh system (see `machine_host`).
    pub(super) saved: Option<super::machine_host::Active>,
    /// The saved machine's description, for what a floppy swap or a restart needs.
    saved_machine: Option<crate::machine_store::Saved>,
    /// A floppy the helper couldn't change while running (it's older than this Limoniter): the machine starts again
    /// with it in drive A.
    swap_failed: Option<PathBuf>,
    /// The disks of a program on several disks, which is in, and a change waiting for the helper (see `disk_sets`).
    pub(super) disks: Option<crate::disk_sets::Disks>,
    /// How the set was started, to start it the same way again.
    set_start: Option<crate::disk_sets::SetStart>,
    /// The disks to put in the drives when the machine starts again, because the helper can't change them while it runs.
    restart_drives: Option<Vec<Option<usize>>>,
    /// A disk dropped on it in the Machines panel, for a drive, put in when its panel is next drawn (see `machines_panel_host`).
    pub(super) dropped: Option<(usize, PathBuf)>,
}

/// A name cut to `most` characters, with an ellipsis, for a button.
fn shorten(name: &str, most: usize) -> String {
    if name.chars().count() <= most { name.to_string() } else { format!("{}\u{2026}", name.chars().take(most - 1).collect::<String>()) }
}

/// What's kept of lining the machine's pointer up with the PC's.
struct MouseState {
    tracker: Tracker,
    /// The picture's size the tracker's calibration is for.
    picture: [usize; 2],
    /// Whether the calibration is one made (by hand or by itself), not a guess.
    calibrated: bool,
    /// A calibration under way.
    calib: Option<Calibration>,
    /// What the last calibration said.
    said: Option<String>,
    /// Whether the PC's pointer was over the screen at the last look.
    over: bool,
    /// Whether the PC's pointer is hidden over the screen.
    hide: bool,
}

impl Default for MouseState {
    fn default() -> MouseState {
        MouseState { tracker: Tracker::new(Cal::guess(0, 0)), picture: [0, 0], calibrated: false, calib: None, said: None, over: false, hide: false }
    }
}

impl MouseState {
    /// The picture has this size: its calibration is the one kept for the core at it, or a guess.
    fn picture_is(&mut self, core: &str, size: [usize; 2]) {
        if self.picture == size {
            return;
        }
        self.picture = size;
        let prefs = retro::Prefs::load();
        let kept = prefs.mouse_for(core, size[0], size[1]);
        self.calibrated = kept.is_some();
        self.hide = prefs.hide_pointer;
        self.tracker.set(kept.unwrap_or_else(|| Cal::guess(size[0], size[1])));
    }

    /// A place over the screen, in the picture's pixels.
    fn picture_place(at: egui::Pos2, rect: egui::Rect, picture: [usize; 2]) -> (f32, f32) {
        ((at.x - rect.min.x) / rect.width().max(1.0) * picture[0] as f32, (at.y - rect.min.y) / rect.height().max(1.0) * picture[1] as f32)
    }

    /// A new picture has come while calibrating: the next move to send, and whether it's finished.
    fn calibrate(&mut self, core: &str, machine: &str, frame: retro_mouse::Picture) -> Option<(i32, i32)> {
        let calib = self.calib.as_mut()?;
        let by_hand_before = calib.why_manual.is_some();
        let step = calib.frame(&frame);
        if !by_hand_before && calib.why_manual.is_some() {
            self.said = Some(crate::i18n::tr("The pointer couldn't be found in the pictures by itself, so point it out.").to_string());
        }
        match calib.result().cloned() {
            None => {}
            Some(Ok(outcome)) => {
                let mut prefs = retro::Prefs::load();
                prefs.set_mouse(core, frame.w, frame.h, outcome.cal);
                prefs.save();
                self.tracker.set(outcome.cal);
                self.calibrated = true;
                let (sx, sy) = (format!("{:.2}", outcome.cal.sx), format!("{:.2}", outcome.cal.sy));
                let mut words = crate::i18n::tf!("The mouse is calibrated: a count moves the {machine} pointer {sx} screen pixels across and {sy} down.");
                if outcome.accelerated {
                    words.push(' ');
                    words.push_str(crate::i18n::tr("But the pointer speeds up when it's moved further, which spoils lining up. Turn off its acceleration (on the Amiga, Accelerate in Workbench's Input preferences) and calibrate again."));
                }
                self.said = Some(words);
                self.calib = None;
            }
            Some(Err(_)) => {
                self.said = Some(crate::i18n::tr("Calibrating didn't work: the picture changed or the clicks didn't show the pointer moving down and right. Try again.").to_string());
                self.calib = None;
            }
        }
        Some(step)
    }

    /// The words for what a calibration's doing.
    fn stage_words(&self, machine: &str) -> Option<String> {
        let calib = self.calib.as_ref()?;
        Some(match calib.stage() {
            Stage::Pinning => crate::i18n::tr("Calibrating the mouse: moving the pointer to the corner\u{2026}").to_string(),
            Stage::Across => crate::i18n::tr("Calibrating the mouse: measuring across\u{2026}").to_string(),
            Stage::Down => crate::i18n::tr("Calibrating the mouse: measuring down\u{2026}").to_string(),
            Stage::Moving => crate::i18n::tr("Calibrating the mouse: moving the pointer along\u{2026}").to_string(),
            Stage::ClickCorner => crate::i18n::tf!("Click the tip of the {machine}'s pointer, in the corner."),
            Stage::ClickMoved => crate::i18n::tf!("Click the tip of the {machine}'s pointer, where it is now."),
            Stage::Done => String::new(),
        })
    }
}

/// What the trainer has of a core's memory: the last whole read, the read waiting for its reply, and the writes
/// whose replies are still to be thrown away.
#[derive(Default)]
struct Trainer {
    ram: Option<Vec<u8>>,
    reading: Option<u64>,
    writes: Vec<u64>,
}

impl Drop for RetroRun {
    fn drop(&mut self) {
        // The helper first, so its frames file is let go before the folder goes.
        self.helper = None;
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl RetroRun {
    /// Lets go of the mouse and keys before it's drawn in another window.
    pub(super) fn leave_window(&mut self, ctx: &Context) {
        self.hold_mouse(ctx, false);
        self.release_all();
    }

    pub(super) fn holds_mouse(&self) -> bool {
        self.mouse_held
    }

    /// Starts a machine on a program: a fresh system, or a saved machine, whose lock it takes (a second window can't
    /// run the same one) and whose hard disks the core is given, with the program on a floppy.
    pub(super) fn start_with(machine: Machine, run: &crate::running::Runnable, saved: Option<crate::machine_store::Saved>, set: Option<crate::disk_sets::SetStart>) -> Result<RetroRun, String> {
        let lock = saved.as_ref().map(crate::machine_store::Lock::acquire).transpose()?;
        let core = retro::takes(machine, run)?;
        let helper = retro::find_helper().ok_or(crate::i18n::tr("The helper, limoniter-retro, isn't here: Get an emulator gets it, or choose it by hand."))?;
        let core_file = retro::installed_core(core.core).ok_or_else(|| crate::i18n::tf!("The {} core isn't downloaded: Get an emulator gets it.", core.name))?;
        let (Some(saves), Some(system)) = (retro::saves_folder(), retro::system_folder()) else {
            return Err(crate::i18n::tr("There's nowhere to keep it: Limoniter's settings folder couldn't be found.").into());
        };
        static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let folder = saves.join(format!("run-{}-{}", std::process::id(), RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = std::fs::create_dir_all(&system);
        // A program on several disks: the whole set, with a drive for each disk (up to four on an Amiga) and the memory
        // it may use.
        let found = set.as_ref().zip(crate::disk_sets::kind(machine)).and_then(|(start, kind)| crate::disk_sets::find(kind, &start.source, start.inside.as_deref(), &folder.join("unpacked")).map(|(mut disks, _)| {
            // Files chosen while it ran come after the set's own disks, as they did in the panel's list.
            disks.extend(start.extra.iter().cloned());
            (kind, disks, start.order.clone())
        }));
        let mut disks = None;
        let (program, run_options) = match &saved {
            _ if found.is_some() => {
                let (kind, set_disks, drives) = found.unwrap_or_default();
                let model = retro::Prefs::load().options_for(core.core).into_iter().find(|(k, _)| k == "puae_model").map(|(_, v)| v);
                let laid = crate::machine_launch::prepare_set(kind, saved.as_ref(), model.as_deref(), &set_disks, &drives, &folder)?;
                disks = Some(crate::disk_sets::Disks::from_launch(kind, &set_disks, &laid.copies, &laid.order, &laid.drives));
                (laid.launch.game, laid.launch.options)
            }
            Some(saved) => {
                let launch = crate::machine_launch::prepare(saved, run, &folder)?;
                (launch.game, launch.options)
            }
            None => retro::write_game(run, &folder)?,
        };
        let frames = folder.join("frames");
        let options = retro::with_options(retro::Prefs::load().options_for(core.core), run_options);
        let start = retro::Start { helper: &helper, core: &core_file, frames: &frames, system: &system, saves: &saves, game: Some(&program), options: &options, silent: false };
        let helper = Helper::start(&start)?;
        let stem = Path::new(&run.name).file_stem().map_or_else(|| run.name.clone(), |s| s.to_string_lossy().into_owned());
        let state_file = saves.join("states").join(format!("{stem}.{}.state", core.core));
        Ok(RetroRun {
            helper: Some(helper),
            core,
            machine,
            frame: 0,
            size: [0, 0],
            paused: false,
            muted: false,
            keys: Vec::new(),
            joypad: 0,
            modifiers: egui::Modifiers::default(),
            mouse_buttons: 0,
            mouse_held: false,
            mouse: MouseState::default(),
            show_memory: false,
            show_options: false,
            typed: String::new(),
            memory: None,
            memory_before: None,
            reading: None,
            read_at: None,
            waiting: Vec::new(),
            note: super::mac_host::why_elsewhere(run),
            folder,
            state_file,
            trainer: Trainer::default(),
            saved: lock.zip(saved.as_ref()).map(|(lock, s)| super::machine_host::Active { name: s.name.clone(), lock, swaps: 0 }),
            saved_machine: saved,
            swap_failed: None,
            disks,
            set_start: set,
            restart_drives: None,
            dropped: None,
        })
    }

    /// Puts a floppy in drive A: a copy of it goes in the run's folder, and the helper is asked to change disks.
    pub(super) fn change_floppy(&mut self, image: &Path) -> Result<(), String> {
        let (Some(saved), Some(active)) = (self.saved_machine.clone(), self.saved.as_mut()) else {
            return Err(crate::i18n::tr("Only a saved machine has a drive to change.").into());
        };
        active.swaps += 1;
        let swaps = active.swaps;
        // A helper from before disks could be changed, or a core that can't: the machine starts again with the floppy in.
        if !self.swaps_disks() {
            self.swap_failed = Some(image.to_path_buf());
            return Ok(());
        }
        // The floppy and the rest of its set are added to the core's list, as copies, and the floppy put in.
        let (set, at) = crate::machine_launch::disk_set(image);
        let mut disks = crate::disk_sets::Disks { kind: crate::disk_sets::kind(self.machine).unwrap_or_default().to_string(), drives: vec![Some(at)], ..crate::disk_sets::Disks::default() };
        for (n, original) in set.iter().enumerate() {
            let copy = if n == at {
                crate::machine_launch::with_floppy(&saved, &self.folder, original, swaps)?.floppy.ok_or_else(String::new)?
            } else {
                let ending = original.extension().map_or_else(|| "img".to_string(), |e| e.to_string_lossy().to_lowercase());
                let copy = self.folder.join(format!("drive-a-{swaps}-{}.{ending}", n + 1));
                std::fs::copy(original, &copy).map_err(|e| crate::i18n::tf!("{} couldn't be copied: {e}", original.display()))?;
                copy
            };
            disks.disks.push(crate::disk_sets::Disk { name: crate::disk_sets::name_of(original), path: copy.clone(), index: None });
            let path = copy.display().to_string();
            if let Some(id) = self.send(serde_json::json!({"cmd": "add_disk", "path": path, "insert": n == at})) {
                disks.adding.push((id, n));
            }
        }
        self.disks = Some(disks);
        self.note = Some(crate::i18n::tf!("Drive A: {}", image.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())));
        Ok(())
    }

    /// Whether the helper and the core can change a disk while the machine runs.
    fn swaps_disks(&self) -> bool {
        self.helper.as_ref().and_then(|h| h.ready.as_ref()).is_some_and(retro::Ready::swaps_disks)
    }

    /// Puts `target` in drive `drive`: the helper's asked to when it's the first drive and the helper can. Otherwise
    /// the disks that go in each drive after starting again are given, for the caller to restart with.
    pub(super) fn pick_drive(&mut self, drive: usize, target: crate::disk_sets::Target) -> Option<Vec<Option<usize>>> {
        let can = self.swaps_disks();
        let change = self.disks.as_ref()?.change(drive, target, can);
        let (command, disk) = match change {
            crate::disk_sets::Change::Swap(index) => (serde_json::json!({"cmd": "insert_disk", "index": index}), match target {
                crate::disk_sets::Target::Disk(n) => Some(n),
                crate::disk_sets::Target::Empty => None,
            }),
            crate::disk_sets::Change::Eject => (serde_json::json!({"cmd": "eject", "on": true}), None),
            crate::disk_sets::Change::Restart(layout) => return Some(layout),
            crate::disk_sets::Change::Nothing => return None,
        };
        let id = self.send(command)?;
        if let Some(disks) = self.disks.as_mut() {
            disks.pending = Some((id, disk));
        }
        None
    }

    /// Puts a file the person chose in drive `drive`, as a new disk of the set. In the first drive the helper takes it
    /// into the core's list and puts it in; otherwise the restart's layout is given, as `pick_drive` does.
    pub(super) fn pick_file(&mut self, drive: usize, file: &Path) -> Option<Vec<Option<usize>>> {
        let can = self.swaps_disks();
        let n = self.disks.as_ref()?.disks.len();
        let Some(start) = self.set_start.as_mut() else {
            self.note = Some(crate::i18n::tr("Only a set that was started from its disks can take another file in a drive.").into());
            return None;
        };
        start.extra.push(file.to_path_buf());
        let mut path = file.to_path_buf();
        if drive == 0 && can {
            // The core reads a copy, so the machine never writes to the original.
            let ending = file.extension().map_or_else(|| "img".to_string(), |e| e.to_string_lossy().to_lowercase());
            let copy = self.folder.join(format!("extra-{}.{ending}", n + 1));
            if let Err(problem) = std::fs::copy(file, &copy) {
                self.note = Some(crate::i18n::tf!("{} couldn't be copied: {problem}", file.display()));
                if let Some(start) = self.set_start.as_mut() {
                    start.extra.pop();
                }
                return None;
            }
            path = copy;
        }
        let disks = self.disks.as_mut()?;
        disks.disks.push(crate::disk_sets::Disk { name: crate::disk_sets::name_of(file), path: path.clone(), index: None });
        if drive == 0 && can {
            let command = serde_json::json!({"cmd": "add_disk", "path": path.display().to_string(), "insert": true});
            if let Some(id) = self.send(command)
                && let Some(disks) = self.disks.as_mut()
            {
                disks.adding.push((id, n));
            }
            return None;
        }
        match disks.change(drive, crate::disk_sets::Target::Disk(n), can) {
            crate::disk_sets::Change::Restart(layout) => Some(layout),
            _ => None,
        }
    }

    /// Says the saved machine's window is still there, so its lock isn't taken for a crashed window's.
    pub(super) fn keep_lock(&mut self) {
        if let Some(active) = self.saved.as_mut() {
            active.lock.keep();
        }
    }

    fn send(&mut self, command: serde_json::Value) -> Option<u64> {
        self.helper.as_mut().map(|helper| helper.send(command))
    }

    /// Lets go of every key, button and mouse button held, as when the screen loses the keyboard.
    fn release_all(&mut self) {
        for code in std::mem::take(&mut self.keys) {
            self.send(serde_json::json!({"cmd": "key", "code": code, "down": false}));
        }
        if self.joypad != 0 {
            self.joypad = 0;
            self.send(serde_json::json!({"cmd": "joypad", "port": 0, "buttons": 0}));
        }
        if self.mouse_buttons != 0 {
            self.mouse_buttons = 0;
            self.send(serde_json::json!({"cmd": "mouse", "dx": 0, "dy": 0, "buttons": 0}));
        }
        self.modifiers = egui::Modifiers::default();
    }

    /// Gives the PC's mouse to the machine, or back.
    fn hold_mouse(&mut self, ctx: &Context, on: bool) {
        if self.mouse_held != on {
            self.mouse_held = on;
            self.mouse.over = false;
            if !on {
                self.mouse.tracker.entered();
            }
            super::arc_host::hold_mouse(ctx, on);
        }
    }

    /// The buttons that line the machine's pointer up with the PC's: Calibrate mouse (or Cancel while it goes) and
    /// Line up. `in_options` makes them full size.
    fn mouse_controls(&mut self, ui: &mut Ui, ctx: &Context, in_options: bool) {
        if !self.core.mouse {
            return;
        }
        let small = |text: String| if in_options { Button::new(text) } else { Button::new(text).small() };
        if self.mouse.calib.is_some() {
            if ui.add(small(crate::i18n::tr("Cancel calibrating").to_string())).clicked() {
                self.mouse.calib = None;
                self.mouse.said = Some(crate::i18n::tr("Calibrating was cancelled.").to_string());
            }
            return;
        }
        let hover = crate::i18n::tf!("Finds how far the {} pointer moves for each step of the mouse, so that it stays under the PC's pointer over the screen. It takes a few seconds, and needs no other program using the pointer.", self.machine.name());
        let calibrate = ui.add_enabled(!self.paused, small(crate::i18n::tr("Calibrate mouse").to_string())).on_hover_text(hover).on_disabled_hover_text(crate::i18n::tr("Carry on first: calibrating needs the machine running"));
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(if in_options { "retro-calibrate-options" } else { "retro-calibrate-bar" }), calibrate.rect));
        if calibrate.clicked() {
            self.hold_mouse(ctx, false);
            self.mouse.calib = Some(Calibration::new(false));
            self.mouse.said = None;
        }
        if ui.add(small(crate::i18n::tr("Line up").to_string())).on_hover_text(crate::i18n::tr("Puts the machine's pointer in the corner and walks it under the PC's pointer, if they have drifted apart")).clicked() {
            self.mouse.tracker.line_up();
        }
    }

    /// While the mouse is held: how far it moved, its left and right buttons, and whether F12 or the middle button
    /// asked for it back.
    fn held_mouse(events: &[egui::Event], primary: bool, secondary: bool) -> (f32, f32, u8, bool) {
        let (mut dx, mut dy, mut back) = (0.0, 0.0, false);
        for event in events {
            match event {
                egui::Event::MouseMoved(by) => {
                    dx += by.x;
                    dy += by.y;
                }
                egui::Event::PointerButton { button: egui::PointerButton::Middle, pressed: true, .. } | egui::Event::Key { key: egui::Key::F12, pressed: true, .. } => back = true,
                _ => {}
            }
        }
        (dx, dy, u8::from(primary) | u8::from(secondary) << 1, back)
    }

    fn key(&mut self, code: u32, down: bool) {
        let held = self.keys.contains(&code);
        if held == down {
            return;
        }
        if down {
            self.keys.push(code);
        } else {
            self.keys.retain(|k| *k != code);
        }
        // The character, for cores that want it: the letter or digit itself.
        let character = if (32..127).contains(&code) { code } else { 0 };
        let modifiers = u32::from(self.modifiers.shift) | u32::from(self.modifiers.ctrl) << 1 | u32::from(self.modifiers.alt) << 2;
        self.send(serde_json::json!({"cmd": "key", "code": code, "down": down, "character": if down { character } else { 0 }, "modifiers": modifiers}));
    }

    /// The machine's joystick keys, for the cores of machines that have them chosen (see `control_hints`).
    fn pad(&self) -> Option<crate::control_hints::Pad> {
        use crate::control_hints::Pad;
        match self.machine {
            Machine::Amiga => Some(Pad::Amiga),
            Machine::AtariSt => Some(Pad::AtariSt),
            Machine::C64 => Some(Pad::C64),
            // The consoles: their RetroPad's buttons are on keys and pads that can be chosen.
            _ if !self.core.keyboard => Some(Pad::Console),
            _ => None,
        }
    }

    /// The keys pressed while the screen has the keyboard: a computer's keys, or a console's joypad. The
    /// `joystick` keys (a computer's while it's switched on, and the stand-ins for a pad's always) are its joystick,
    /// each with its RetroPad button, rather than typing; `switch` switches it, and gives back true when pressed.
    fn keys_from(&mut self, events: &[egui::Event], modifiers: egui::Modifiers, joystick: &[(egui::Key, u16)], switch: Option<egui::Key>) -> bool {
        let mut switched = false;
        let joypad_before = self.joypad;
        if self.core.keyboard {
            // egui tells of Shift, Ctrl and Alt as modifiers, not keys: they're pressed and let go here as keys.
            for (now, before, code) in [(modifiers.shift, self.modifiers.shift, retro::KEY_LEFT_SHIFT), (modifiers.ctrl, self.modifiers.ctrl, retro::KEY_LEFT_CTRL), (modifiers.alt, self.modifiers.alt, retro::KEY_LEFT_ALT)] {
                if now != before {
                    self.key(code, now);
                }
            }
        } else if modifiers.shift != self.modifiers.shift {
            self.joypad = if modifiers.shift { self.joypad | 1 << retro::JOYPAD_SELECT } else { self.joypad & !(1 << retro::JOYPAD_SELECT) };
        }
        self.modifiers = modifiers;
        for event in events {
            let egui::Event::Key { key, pressed, repeat: false, .. } = event else {
                continue;
            };
            // F12 lets go of a held mouse, so the machine doesn't have it then.
            if self.mouse_held && *key == egui::Key::F12 {
                continue;
            }
            if self.core.keyboard && Some(*key) == switch {
                switched |= *pressed;
                continue;
            }
            if let Some(&(_, bit)) = joystick.iter().find(|(k, _)| k == key) {
                self.joypad = if *pressed { self.joypad | 1 << bit } else { self.joypad & !(1 << bit) };
                continue;
            }
            if self.core.keyboard
                && let Some(code) = retro::retro_key(*key)
            {
                self.key(code, *pressed);
            }
        }
        if self.joypad != joypad_before {
            let buttons = self.joypad;
            self.send(serde_json::json!({"cmd": "joypad", "port": 0, "buttons": buttons}));
        }
        switched
    }

    /// The core's newest picture, if there's a new one.
    fn new_frame(&mut self) -> Option<retro::Frame> {
        let frame = self.helper.as_mut()?.frame(self.frame)?;
        self.frame = frame.number;
        self.size = [frame.width, frame.height];
        Some(frame)
    }

    /// Takes in replies that have come: memory read, and states saved or loaded.
    fn replies(&mut self) {
        let Some(helper) = self.helper.as_mut() else { return };
        helper.pump();
        if let Some(id) = self.reading
            && let Some(reply) = helper.take_reply(id)
        {
            self.reading = None;
            match reply {
                Ok(value) => {
                    let start = value["offset"].as_u64().unwrap_or(0) as usize;
                    if let Some(bytes) = value["data"].as_str().and_then(retro::unhex) {
                        let before = self.memory.replace((start, bytes));
                        if before.as_ref().is_some_and(|(s, _)| *s == start) {
                            self.memory_before = before;
                        }
                    }
                }
                Err(problem) => self.note = Some(problem),
            }
        }
        if let Some(disks) = self.disks.as_mut() {
            if let Some((id, _)) = disks.pending
                && let Some(reply) = helper.take_reply(id)
                && let Some(said) = disks.answered(id, reply)
            {
                self.note = Some(said.unwrap_or_else(|problem| problem));
            }
            for (id, _) in disks.adding.clone() {
                if let Some(reply) = helper.take_reply(id) {
                    disks.added(id, &reply);
                    if let Err(problem) = reply {
                        self.note = Some(problem);
                    }
                }
            }
        }
        let mut done = Vec::new();
        for (id, said) in &self.waiting {
            if let Some(reply) = helper.take_reply(*id) {
                done.push(*id);
                self.note = Some(match reply {
                    Ok(_) => said.clone(),
                    Err(problem) => problem,
                });
            }
        }
        self.waiting.retain(|(id, _)| !done.contains(id));
    }

    /// Asks for the memory shown, when it's time.
    fn read_memory(&mut self, start: usize) {
        let Some((region, size)) = self.helper.as_ref().and_then(|h| h.ready.as_ref()).and_then(retro::Ready::memory) else {
            return;
        };
        if self.reading.is_some() {
            return;
        }
        let stale = self.memory.as_ref().is_none_or(|(s, _)| *s != start);
        let due = self.read_at.is_none_or(|at| at.elapsed() >= MEMORY_EVERY) && !self.paused;
        if stale || due {
            self.read_at = Some(Instant::now());
            self.reading = self.send(serde_json::json!({"cmd": "read_memory", "region": region, "offset": start.min(size), "length": MEMORY_WINDOW}));
        }
    }

    /// The core's memory as the trainer last read it, asking for it again when none is on its way (so it's a
    /// moment old, as the memory view's is). Nothing if the core shows no memory.
    pub(super) fn trainer_ram(&mut self) -> Option<&[u8]> {
        let (region, size) = self.helper.as_ref().and_then(|h| h.ready.as_ref()).and_then(retro::Ready::memory)?;
        let helper = self.helper.as_mut()?;
        if let Some(id) = self.trainer.reading
            && let Some(reply) = helper.take_reply(id)
        {
            self.trainer.reading = None;
            if let Ok(value) = reply
                && let Some(bytes) = value["data"].as_str().and_then(retro::unhex)
            {
                self.trainer.ram = Some(bytes);
            }
        }
        if self.trainer.reading.is_none() {
            let length = size.min(TRAINER_MOST);
            self.trainer.reading = Some(helper.send(serde_json::json!({"cmd": "read_memory", "region": region, "offset": 0, "length": length})));
        }
        self.trainer.ram.as_deref()
    }

    /// Writes bytes into the core's memory (the helper's write_memory), whose reply is let go of when it comes.
    pub(super) fn trainer_poke(&mut self, address: u32, bytes: &[u8]) {
        let Some((region, _)) = self.helper.as_ref().and_then(|h| h.ready.as_ref()).and_then(retro::Ready::memory) else { return };
        let Some(helper) = self.helper.as_mut() else { return };
        let writes = std::mem::take(&mut self.trainer.writes);
        self.trainer.writes = writes.into_iter().filter(|id| helper.take_reply(*id).is_none()).collect();
        // A few thousand frames' writes unanswered means the helper isn't answering: don't pile them up.
        if self.trainer.writes.len() < 64 {
            let id = helper.send(serde_json::json!({"cmd": "write_memory", "region": region, "offset": address, "data": retro::hex(bytes)}));
            self.trainer.writes.push(id);
        }
    }

    fn peek(memory: &Option<(usize, Vec<u8>)>, at: u32) -> Option<u8> {
        let (start, bytes) = memory.as_ref()?;
        bytes.get((at as usize).checked_sub(*start)?).copied()
    }
}

/// An address typed in the memory view: hex, with or without $ or 0x before it.
fn address(typed: &str, size: usize) -> Result<i64, String> {
    let text = typed.trim().trim_start_matches('$').trim_start_matches("0x").trim_start_matches("0X");
    if text.is_empty() {
        return Ok(0);
    }
    let value = i64::from_str_radix(text, 16).map_err(|_| crate::i18n::tr("Type an address in hex, such as 4000 or $C000.").to_string())?;
    if value as usize >= size {
        return Err(crate::i18n::tf!("The machine's memory is only {size:X} (hex) bytes long."));
    }
    Ok(value)
}

/// The picture's size on the screen: whole multiples of the machine's pixels where they fit, kept to the
/// machine's shape (`aspect` is its width over its height, as it's meant to be seen).
pub(super) fn screen_size(picture: [usize; 2], aspect: f32, room: egui::Vec2) -> egui::Vec2 {
    let height = picture[1].max(1) as f32;
    let aspect = if aspect > 0.1 { aspect } else { picture[0].max(1) as f32 / height };
    let natural = egui::vec2(height * aspect, height);
    let fits = (room.x / natural.x).min(room.y / natural.y);
    let scale = if fits >= 1.0 { fits.floor() } else { fits.max(0.1) };
    natural * scale
}

impl Limoniter {
    /// Starts a machine in Limoniter's window on a program, in place of anything it was running for the same file.
    pub(super) fn run_in_window(&mut self, machine: Machine, run: crate::running::Runnable) -> Result<(), String> {
        // A PC or an Amiga with machines saved: a fresh system, one of them, or a question first (see `machine_host`).
        // A saved Macintosh runs on the built-in one, not in Mini vMac.
        let decision = if machine == Machine::Mac { super::machine_host::Decision::Fresh } else { self.machine_decision(machine, &run) };
        match decision {
            super::machine_host::Decision::Fresh => self.run_in_window_with(machine, run, None),
            super::machine_host::Decision::Saved(saved) => self.run_in_window_with(machine, run, Some(*saved)),
            super::machine_host::Decision::Asking => Ok(()),
        }
    }

    /// Starts a machine in Limoniter's window: fresh, or as a saved machine.
    pub(super) fn run_in_window_with(&mut self, machine: Machine, run: crate::running::Runnable, saved: Option<crate::machine_store::Saved>) -> Result<(), String> {
        if saved.as_ref().is_some_and(crate::machine_settings::is_built_in) {
            return self.run_built_in_amiga_with(run, saved);
        }
        let name = saved.as_ref().map(|s| s.name.clone());
        let doc_id = self.docs[self.active].id;
        // A saved machine's old run goes first, so its lock is let go before it's taken again.
        if saved.is_some() {
            self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Retro { doc_id: d, .. } if d == doc_id));
        }
        let started = RetroRun::start_with(machine, &run, saved, self.set_start_for(machine, &run))?;
        if let (Some(name), Some(store)) = (name, crate::machine_store::Store::standard()) {
            store.touch(&name);
        }
        self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Retro { doc_id: d, .. } if d == doc_id));
        self.running.sessions.push(Session { target: retro::target_name(machine), machine: run.machine, file: run.name.clone(), kind: SessionKind::Retro { machine: Box::new(started), doc_id, run: Box::new(run), texture: None }, started: Instant::now() });
        Ok(())
    }

    /// Where a disk set would come from, when the file in front is a disk (or a list or ZIP of them) for a machine
    /// that takes sets: its path, and the disk picked in it if it's a ZIP. Whether it is a set is seen when the
    /// machine starts. A program picked off a disk isn't a disk, and runs on its own as before.
    fn set_start_for(&self, machine: Machine, run: &crate::running::Runnable) -> Option<crate::disk_sets::SetStart> {
        let kind = crate::disk_sets::kind(machine)?;
        let doc = self.docs.get(self.active)?;
        let source = doc.path.clone()?;
        let ending = |name: &str| Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if !crate::disk_sets::endings(kind).contains(&ending(&run.name).as_str()) {
            return None;
        }
        let inside = doc.browser.as_ref().filter(|_| ending(&source.to_string_lossy()) == "zip").and_then(|b| b.selected_file()).and_then(Result::ok).map(|(name, _)| name);
        Some(crate::disk_sets::SetStart { source, inside, order: Vec::new(), extra: Vec::new() })
    }

    /// Whether a machine with a keyboard (the Amiga, the C64, the Spectrum and the others in a core) has the keys:
    /// its screen has been clicked. Then every key is the machine's, its function keys too, and none is one of
    /// Limoniter's shortcuts, until something else is clicked.
    pub(super) fn retro_has_keys(&self, ctx: &Context) -> bool {
        let keyboard = self.docs.get(self.active).is_some_and(|doc| self.running.sessions.iter().any(|s| matches!(&s.kind, SessionKind::Retro { doc_id, machine, .. } if *doc_id == doc.id && machine.core.keyboard)));
        machine_has_keys(ctx, keyboard)
    }

    /// The panel of a machine in Limoniter's window, beside the file it's running.
    pub(super) fn retro_panel(&mut self, ui: &mut Ui) {
        let Some(doc_id) = self.docs.get(self.active).map(|doc| doc.id) else {
            return;
        };
        let Some(index) = self.running.sessions.iter().position(|s| matches!(&s.kind, SessionKind::Retro { doc_id: d, .. } if *d == doc_id)) else {
            return;
        };
        let focus_id = screen_id();
        let ctx = ui.ctx().clone();
        let (mut stop, mut restart) = (false, false);
        let mut drive_a: Option<PathBuf> = None;
        let mut drive_pick: Option<(usize, crate::disk_sets::Target)> = None;
        let mut drive_file: Option<(usize, PathBuf)> = None;
        let open_files = self.open_file_paths();
        let beside = self.folder_in_front();
        let mut set_option: Option<(String, String)> = None;
        let mut get_bios: Option<&'static str> = None;
        let mut keys_changed = false;
        let choosing = self.choosing_a_control_key();
        let pad_events = match &self.running.sessions[index].kind {
            SessionKind::Retro { machine, .. } => match machine.pad() {
                Some(pad) => self.pad_events(pad),
                None => Vec::new(),
            },
            _ => Vec::new(),
        };
        // A machine of Limoniter's own that takes this program too (the built-in PC for a DOS disk), offered as a
        // switch: F9 then runs this machine's programs there.
        let built_in = match &self.running.sessions[index].kind {
            SessionKind::Retro { run: program, .. } => self.targets_for(program).into_iter().find(|(target, _, suits)| suits.is_ok() && !matches!(target, super::run_host::Target::Retro(_) | super::run_host::Target::Device(_))).map(|(target, name, _)| (target, name)),
            _ => None,
        };
        let mut switch_to = false;
        let session = &mut self.running.sessions[index];
        let file = session.file.clone();
        let SessionKind::Retro { machine: run, texture, .. } = &mut session.kind else {
            return;
        };
        run.replies();
        let failed_swap = run.swap_failed.take();
        let (ready, gone, log) = match run.helper.as_mut() {
            Some(helper) => {
                let running = helper.running();
                let gone = helper.gone.clone().or_else(|| (!running).then(|| crate::i18n::tr("The helper stopped.").to_string()));
                (helper.ready.clone(), gone, helper.log_path.clone())
            }
            None => (None, Some(crate::i18n::tr("The helper stopped.").to_string()), PathBuf::new()),
        };
        let fresh = run.new_frame();
        let fresh_picture = fresh.is_some();
        if let Some(frame) = fresh {
            if run.core.mouse {
                run.mouse.picture_is(run.core.core, [frame.width, frame.height]);
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([frame.width, frame.height], &frame.pixels);
            let options = egui::TextureOptions { magnification: egui::TextureFilter::Nearest, minification: egui::TextureFilter::Linear, ..egui::TextureOptions::default() };
            match texture {
                Some(texture) => texture.set(image, options),
                None => *texture = Some(ctx.load_texture("retro-machine", image, options)),
            }
            if run.mouse.calib.is_some() {
                let machine = run.machine.name().to_string();
                let picture = retro_mouse::Picture { w: frame.width, h: frame.height, rgba: frame.pixels };
                if let Some((dx, dy)) = run.mouse.calibrate(run.core.core, &machine, picture)
                    && (dx != 0 || dy != 0)
                {
                    run.send(serde_json::json!({"cmd": "mouse", "dx": dx, "dy": dy, "buttons": 0}));
                }
            }
        }
        let title = match &ready {
            Some(ready) => crate::i18n::tf!("{}: {file} ({} {})", run.machine.name(), ready.core, ready.version),
            None => crate::i18n::tf!("{}: {file} ({})", run.machine.name(), run.core.name),
        };
        let focused = ctx.memory(|m| m.has_focus(focus_id));
        Panel::right("retro-machine-panel").default_size(520.0).size_range(240.0..=1400.0).resizable(true).frame(egui::Frame::new().fill(theme::field()).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).color(theme::text_dim()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    stop = crate::access::called(ui.add(Button::new(RichText::new(crate::i18n::tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Switch it off").on_hover_text(crate::i18n::tr("Switch it off")).clicked();
                    crate::full_screen::button(ui);
                    restart = ui.small_button(crate::i18n::tr("Restart")).on_hover_text(crate::i18n::tr("Starts the machine again, with the program loaded afresh")).clicked();
                    if let Some((_, name)) = &built_in {
                        switch_to = ui.small_button(crate::i18n::tf!("Run on {name}")).on_hover_text(crate::i18n::tf!("Switches this off and runs the program on {name}. F9 runs these programs there from now on; Retro, Run on, Where F9 runs these changes it back")).clicked();
                    }
                    // Which machine the core is, from its own option for it: choosing another restarts the program on it.
                    if let Some(option) = ready.as_ref().and_then(|r| retro::model_option(&r.options)) {
                        let mut picked: Option<String> = None;
                        let shown = egui::ComboBox::from_id_salt(("retro-model", option.key.as_str())).selected_text(option.value.as_str()).show_ui(ui, |ui| {
                            for value in &option.values {
                                if ui.selectable_label(*value == option.value, value.as_str()).clicked() && *value != option.value {
                                    picked = Some(value.clone());
                                }
                            }
                        });
                        crate::access::named(&shown.response, egui::Role::ComboBox, &crate::i18n::tf!("Machine: {}", option.value));
                        shown.response.on_hover_text(crate::i18n::tf!("{}: choosing another switches to it and runs the program again", option.description));
                        if let Some(value) = picked {
                            set_option = Some((option.key.clone(), value));
                            restart = true;
                        }
                    }
                });
            });
            if let Some(words) = ready.as_ref().and_then(|ready| retro::too_old(run.core, ready)) {
                ui.label(RichText::new(words).color(theme::text()).size(12.5));
            }
            ui.horizontal_wrapped(|ui| {
                let usable = ready.is_some() && gone.is_none();
                ui.add_enabled_ui(usable, |ui| {
                    let pause = if run.paused { crate::i18n::tr("Carry on") } else { crate::i18n::tr("Pause") };
                    if ui.small_button(pause).clicked() {
                        run.paused = !run.paused;
                        let command = if run.paused { "pause" } else { "resume" };
                        run.send(serde_json::json!({"cmd": command}));
                    }
                    if ui.small_button(crate::i18n::tr("Reset")).on_hover_text(crate::i18n::tr("The machine's reset, as its own button would")).clicked() {
                        run.send(serde_json::json!({"cmd": "reset"}));
                    }
                    if let Some(saved) = run.saved_machine.as_ref().filter(|_| run.saved.is_some()) {
                        let button = ui.small_button(crate::i18n::tr("Drive A")).on_hover_text(crate::i18n::tr("Puts another floppy in the first drive: any image that's open or in a folder"));
                        crate::fit::popup_menu(&button, |ui| {
                            let list = super::machine_host::drive_a_list(saved, &open_files, beside.as_deref());
                            if list.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr("No floppy images are open or beside it.")).color(theme::text_faint()));
                            }
                            for (label, path) in list {
                                if ui.button(label).clicked() {
                                    drive_a = Some(path);
                                }
                            }
                            ui.separator();
                            if ui.button(crate::i18n::tr("Choose a file\u{2026}")).clicked()
                                && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose a floppy image")).pick_file()
                            {
                                drive_a = Some(path);
                            }
                        });
                    }
                    // A program on several disks: a control for each drive, saying which disk is in it.
                    let swaps = run.swaps_disks();
                    if let Some(disks) = run.disks.as_ref().filter(|d| d.disks.len() > 1) {
                        let waiting = disks.pending.is_some();
                        for drive in 0..disks.drives.len() {
                            let label = disks.label(drive);
                            let held = disks.drives[drive];
                            let name = held.map_or_else(|| crate::i18n::tr("empty").to_string(), |n| shorten(&disks.disks[n].name, 22));
                            let hover = if disks.live(drive, swaps) {
                                crate::i18n::tf!("{label} changes while the machine runs")
                            } else {
                                crate::i18n::tf!("{label} can only be changed by starting the machine again")
                            };
                            let button = ui.add_enabled(!waiting, Button::new(format!("{label} {name}")).small()).on_hover_text(hover);
                            crate::fit::popup_menu(&button, |ui| {
                                for (i, disk) in disks.disks.iter().enumerate() {
                                    let elsewhere = disks.drive_of(i).filter(|d| *d != drive);
                                    let text = match elsewhere {
                                        Some(other) => crate::i18n::tf!("{}. {} (in {})", i + 1, disk.name, disks.label(other).trim_end_matches(':')),
                                        None => format!("{}. {}", i + 1, disk.name),
                                    };
                                    if ui.selectable_label(held == Some(i), text).on_hover_text(if elsewhere.is_some() { crate::i18n::tr("Swaps it with the disk in this drive") } else { "" }).clicked() {
                                        drive_pick = Some((drive, crate::disk_sets::Target::Disk(i)));
                                    }
                                }
                                ui.separator();
                                if ui.selectable_label(held.is_none(), crate::i18n::tr("Empty")).clicked() {
                                    drive_pick = Some((drive, crate::disk_sets::Target::Empty));
                                }
                                if ui.button(crate::i18n::tr("Choose a file\u{2026}")).clicked()
                                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose a disk image")).pick_file()
                                {
                                    drive_file = Some((drive, path));
                                }
                            });
                        }
                    }
                    let sound = if run.muted { crate::i18n::tr("Sound on") } else { crate::i18n::tr("Mute") };
                    if ui.small_button(sound).clicked() {
                        run.muted = !run.muted;
                        let on = run.muted;
                        run.send(serde_json::json!({"cmd": "mute", "on": on}));
                    }
                    if ui.small_button(crate::i18n::tr("Save state")).on_hover_text(crate::i18n::tf!("Keeps the machine as it is now, in {}", run.state_file.display())).clicked() {
                        if let Some(folder) = run.state_file.parent() {
                            let _ = std::fs::create_dir_all(folder);
                        }
                        let path = run.state_file.display().to_string();
                        if let Some(id) = run.send(serde_json::json!({"cmd": "save_state", "path": path})) {
                            run.waiting.push((id, crate::i18n::tr("State saved.").to_string()));
                        }
                    }
                    let saved = run.state_file.is_file();
                    if ui.add_enabled(saved, Button::new(crate::i18n::tr("Load state")).small()).on_hover_text(crate::i18n::tr("Puts the machine back as Save state kept it")).on_disabled_hover_text(crate::i18n::tr("Save state keeps a state to come back to")).clicked() {
                        let path = run.state_file.display().to_string();
                        if let Some(id) = run.send(serde_json::json!({"cmd": "load_state", "path": path})) {
                            run.waiting.push((id, crate::i18n::tr("State loaded.").to_string()));
                        }
                    }
                    let has_memory = ready.as_ref().and_then(retro::Ready::memory).is_some();
                    if ui.add_enabled(has_memory, egui::Button::selectable(run.show_memory, crate::i18n::tr("Memory")).small()).on_hover_text(crate::i18n::tr("The machine's memory, as it runs")).on_disabled_hover_text(crate::i18n::tr("This core doesn't let its memory be seen")).clicked() {
                        run.show_memory = !run.show_memory;
                    }
                    if let Some(pad) = run.pad() {
                        if ui.small_button(crate::i18n::tr("Controls\u{2026}")).on_hover_text(crate::i18n::tr("Which keys are its joystick, and changing them")).clicked() {
                            self.control_editor = Some(crate::control_hints::Editor::new(pad));
                        }
                        let on = self.control_keys.is_on(pad);
                        let switch = self.control_keys.key(pad, "on").map(crate::control_hints::key_name).unwrap_or_default();
                        if pad.switched()
                            && ui.add(egui::Button::selectable(on, crate::i18n::tr("Joystick")).small()).on_hover_text(self.control_keys.hint(pad)).on_hover_text(crate::i18n::tf!("Switched on and off here or with {switch}")).clicked() {
                            self.control_keys.set_on(pad, !on);
                            run.release_all();
                            keys_changed = true;
                            ui.memory_mut(|m| m.request_focus(focus_id));
                        }
                    }
                    if run.core.mouse && ui.add_enabled(!run.mouse_held, Button::new(crate::i18n::tr("Hold the mouse")).small()).on_hover_text(crate::i18n::tr("Keeps the mouse in the window as the machine's own, as WinUAE does, until F12 or the middle button")).clicked() {
                        run.hold_mouse(&ctx, true);
                        ui.memory_mut(|m| m.request_focus(focus_id));
                    }
                    run.mouse_controls(ui, &ctx, false);
                    let has_options = ready.as_ref().is_some_and(|r| !r.options.is_empty());
                    if ui.add_enabled(has_options, egui::Button::selectable(run.show_options, crate::i18n::tr("Options")).small()).on_hover_text(crate::i18n::tr("The core's own options, kept for next time")).clicked() {
                        run.show_options = !run.show_options;
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let room = screen_room(ui.available_size(), run.show_memory || run.show_options);
                let aspect = ready.as_ref().map_or(4.0 / 3.0, |r| r.aspect);
                let picture = if run.size[0] > 0 { run.size } else { ready.as_ref().map_or([320, 240], |r| [r.width as usize, r.height as usize]) };
                let screen = screen_size(picture, aspect, room);
                let (rect, _) = ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - screen.x).max(0.0) / 2.0);
                    ui.allocate_exact_size(screen, egui::Sense::hover())
                }).inner;
                let (rect, response) = crate::full_screen::Screen::new(focus_id).own_f11().show(ui, rect, |ui, rect, _| {
                    let response = ui.interact(rect, focus_id, egui::Sense::click());
                    crate::access::named(&response, egui::Role::Canvas, "The machine's screen: the keys go to it while it has the keyboard");
                    ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
                    if let Some(texture) = texture {
                        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    if response.clicked() {
                        response.request_focus();
                    }
                    if focused {
                        crate::full_screen::ring(ui, rect);
                        ui.memory_mut(|m| m.set_focus_lock_filter(focus_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
                    }
                    (rect, response)
                });
                // The mouse, for machines that have one: its movement over the screen, in counts of the machine's own.
                let picture_size = run.mouse.picture;
                if let Some(calib) = run.mouse.calib.as_mut() {
                    // Calibrating: a click on the screen shows where the pointer's tip is, and nothing else goes to the machine.
                    if calib.asking()
                        && response.clicked()
                        && let Some(at) = response.interact_pointer_pos()
                    {
                        let (x, y) = MouseState::picture_place(at, rect, picture_size);
                        calib.click(x, y);
                    }
                } else if run.core.mouse && focused && run.mouse_held {
                    let (events, primary, secondary) = ctx.input(|i| (i.events.clone(), i.pointer.primary_down(), i.pointer.secondary_down()));
                    let (dx, dy, buttons, back) = RetroRun::held_mouse(&events, primary, secondary);
                    if back {
                        run.hold_mouse(&ctx, false);
                    }
                    let buttons = if back { 0 } else { buttons };
                    let (dx, dy) = run.mouse.tracker.moved_raw((dx, dy));
                    if dx != 0 || dy != 0 || buttons != run.mouse_buttons {
                        run.mouse_buttons = buttons;
                        run.send(serde_json::json!({"cmd": "mouse", "dx": dx, "dy": dy, "buttons": buttons}));
                    }
                } else if run.core.mouse && focused {
                    let (delta, primary, secondary, middle, hover) = ctx.input(|i| (i.pointer.delta(), i.pointer.primary_down(), i.pointer.secondary_down(), i.pointer.middle_down(), i.pointer.hover_pos().filter(|p| rect.contains(*p))));
                    let over = hover.is_some();
                    if over && !run.mouse.over {
                        run.mouse.tracker.entered();
                    }
                    run.mouse.over = over;
                    if over && run.mouse.hide && run.mouse.calibrated {
                        ctx.set_cursor_icon(egui::CursorIcon::None);
                    }
                    if let (Some(at), true) = (hover, run.mouse.tracker.walking()) {
                        // Bringing the machine's pointer under the PC's, a small step for each new picture.
                        if fresh_picture {
                            let (dx, dy) = run.mouse.tracker.step(MouseState::picture_place(at, rect, picture_size));
                            if dx != 0 || dy != 0 || run.mouse_buttons != 0 {
                                run.mouse_buttons = 0;
                                run.send(serde_json::json!({"cmd": "mouse", "dx": dx, "dy": dy, "buttons": 0}));
                            }
                        }
                    } else {
                        let buttons = if over { u8::from(primary) | u8::from(secondary) << 1 | u8::from(middle) << 2 } else { 0 };
                        let (dx, dy) = if over { run.mouse.tracker.moved((delta.x * picture_size[0] as f32 / rect.width().max(1.0), delta.y * picture_size[1] as f32 / rect.height().max(1.0))) } else { (0, 0) };
                        if dx != 0 || dy != 0 || buttons != run.mouse_buttons {
                            run.mouse_buttons = buttons;
                            run.send(serde_json::json!({"cmd": "mouse", "dx": dx, "dy": dy, "buttons": buttons}));
                        }
                    }
                }
                let calibrating = run.mouse.stage_words(run.machine.name());
                let words = match (&gone, &ready) {
                    (Some(problem), _) => problem.clone(),
                    _ if calibrating.is_some() => calibrating.clone().unwrap_or_default(),
                    (None, None) => crate::i18n::tf!("Starting {}\u{2026}", run.core.name),
                    (None, Some(ready)) if ready.error.is_some() => ready.error.clone().unwrap_or_default(),
                    (None, Some(_)) if focused && run.core.keyboard => crate::i18n::tr("The keys go to the machine. Click the text to type there again.").into(),
                    (None, Some(_)) if focused => crate::i18n::tr("The arrow keys are the joypad, Z and X its B and A, A and S its Y and X, Enter Start and Shift Select. Click the text to type there again.").into(),
                    (None, Some(_)) => crate::i18n::tr("Click the screen to give the machine the keyboard.").into(),
                };
                ui.add(egui::Label::new(RichText::new(words).color(theme::text_faint()).size(12.0)).wrap());
                if let Some(calib) = &run.mouse.calib {
                    ui.add(egui::ProgressBar::new(calib.progress()).desired_width(220.0));
                }
                if let Some(said) = &run.mouse.said {
                    ui.label(RichText::new(said.as_str()).color(theme::text_dim()).size(12.0));
                }
                if gone.is_some() && log.is_file() {
                    ui.label(RichText::new(crate::i18n::tf!("The helper's log is in {}", log.display())).color(theme::text_faint()).size(11.5));
                }
                if let Some(needs) = run.core.needs {
                    let system = retro::system_folder().map(|f| f.display().to_string()).unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(crate::i18n::tf!("{} needs {needs}, in {system}.", run.core.name)).color(theme::text_faint()).size(11.5));
                        if ui.small_button(crate::i18n::tr("Get BIOS files\u{2026}")).on_hover_text(crate::i18n::tf!("Downloads the files {} reads from RetroBIOS, a collection other people keep", run.core.name)).clicked() {
                            get_bios = Some(run.core.core);
                        }
                    });
                }
                if let Some(note) = &run.note {
                    ui.label(RichText::new(note.as_str()).color(theme::text_dim()).size(12.0));
                }
                if run.show_options && run.core.mouse {
                    egui::CollapsingHeader::new(crate::i18n::tr("Mouse")).id_salt("retro-mouse").default_open(true).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| run.mouse_controls(ui, &ctx, true));
                        let cal = run.mouse.tracker.cal;
                        let (sx, sy) = (format!("{:.2}", cal.sx), format!("{:.2}", cal.sy));
                        let kind = if run.mouse.calibrated { crate::i18n::tr("calibrated") } else { crate::i18n::tr("a guess, not calibrated") };
                        ui.label(RichText::new(crate::i18n::tf!("A count moves the pointer {sx} screen pixels across and {sy} down ({kind}). Calibrating is kept for next time, for each picture size.")).color(theme::text_faint()).size(11.5));
                        let mut hide = run.mouse.hide;
                        if ui.checkbox(&mut hide, crate::i18n::tr("Hide the PC's pointer over the screen once the mouse is calibrated")).changed() {
                            run.mouse.hide = hide;
                            let mut prefs = retro::Prefs::load();
                            prefs.hide_pointer = hide;
                            prefs.save();
                        }
                    });
                }
                if run.show_options
                    && let Some(ready) = &ready
                {
                    egui::CollapsingHeader::new(crate::i18n::tr("Options")).id_salt("retro-options").default_open(true).show(ui, |ui| {
                        ui.label(RichText::new(crate::i18n::tr("Some take effect only when the machine is restarted.")).color(theme::text_faint()).size(11.5));
                        egui::Grid::new("retro-options-grid").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                            for option in &ready.options {
                                ui.label(option.description.as_str()).on_hover_text(option.key.as_str());
                                egui::ComboBox::from_id_salt(("retro-option", option.key.as_str())).selected_text(option.value.as_str()).show_ui(ui, |ui| {
                                    for value in &option.values {
                                        if ui.selectable_label(*value == option.value, value.as_str()).clicked() {
                                            set_option = Some((option.key.clone(), value.clone()));
                                        }
                                    }
                                });
                                ui.end_row();
                            }
                        });
                    });
                }
                if run.show_memory
                    && let Some((region, size)) = ready.as_ref().and_then(retro::Ready::memory)
                {
                    let start = address(&run.typed, size).unwrap_or(0) as usize & !0xF;
                    run.read_memory(start);
                    let hint = crate::i18n::tr("hex, from 0");
                    let digits = if size > 0x10000 { 6 } else { 4 };
                    let (memory, before) = (&run.memory, &run.memory_before);
                    crate::debug_panel::memory_section(ui, &mut run.typed, hint, &|typed| address(typed, size), digits, &|at| RetroRun::peek(memory, at).filter(|_| (at as usize) < size), &|at| RetroRun::peek(before, at));
                    let words = if region == "memory_map" {
                        crate::i18n::tr("The machine's memory, by its own addresses, as the core maps it. Addresses with nothing there read as 00.").to_string()
                    } else {
                        crate::i18n::tf!("The core's system RAM: {size} bytes, numbered from 0 as the core keeps it, which may not be the machine's own addresses.")
                    };
                    ui.label(RichText::new(words).color(theme::text_faint()).size(11.5));
                }
            });
        });
        if focused && !choosing {
            let (mut events, modifiers) = ctx.input(|i| (i.events.clone(), i.modifiers));
            events.extend(pad_events);
            let pad = run.pad();
            let joystick = pad.map(|p| self.control_keys.joystick(p, !p.switched() || self.control_keys.is_on(p))).unwrap_or_default();
            let switch = pad.and_then(|p| self.control_keys.key(p, "on"));
            if run.keys_from(&events, modifiers, &joystick, switch)
                && let Some(pad) = pad
            {
                self.control_keys.set_on(pad, !self.control_keys.is_on(pad));
                run.release_all();
                keys_changed = true;
            }
        } else {
            run.hold_mouse(&ctx, false);
            run.release_all();
        }
        if !ctx.input(|i| i.focused) || stop || restart {
            run.hold_mouse(&ctx, false);
        }
        if let Some((key, value)) = set_option {
            run.send(serde_json::json!({"cmd": "option", "key": key, "value": value}));
            if let Some(helper) = run.helper.as_mut()
                && let Some(ready) = helper.ready.as_mut()
                && let Some(option) = ready.options.iter_mut().find(|o| o.key == key)
            {
                option.value = value.clone();
            }
            let mut prefs = retro::Prefs::load();
            prefs.set_option(run.core.core, &key, &value);
            prefs.save();
        }
        if gone.is_none() {
            ctx.request_repaint_after(Duration::from_millis(if run.paused { 100 } else { 15 }));
        }
        if let Some(image) = drive_a {
            self.drive_a_change(index, &image);
        }
        if let SessionKind::Retro { machine, .. } = &mut self.running.sessions[index].kind {
            // A disk dropped on it in the Machines panel goes in as one chosen with its drive's button would.
            let drive_file = drive_file.or_else(|| machine.dropped.take());
            let layout = match (drive_pick, drive_file) {
                (Some((drive, target)), _) => machine.pick_drive(drive, target),
                (None, Some((drive, file))) => machine.pick_file(drive, &file),
                (None, None) => None,
            };
            if let Some(layout) = layout {
                machine.restart_drives = Some(layout);
                restart = true;
            }
        }
        if let Some(image) = failed_swap
            && self.drive_a_as_program(index, &image)
        {
            restart = true;
        }
        if restart {
            let SessionKind::Retro { run: program, machine, .. } = &self.running.sessions[index].kind else {
                return;
            };
            let (program, which) = ((**program).clone(), machine.machine);
            // The old helper goes first, so two don't play at once; and a saved machine's lock, so it can be taken again.
            let (mut saved, mut set) = (None, None);
            if let SessionKind::Retro { machine, .. } = &mut self.running.sessions[index].kind {
                machine.helper = None;
                if machine.saved.take().is_some() {
                    saved = machine.saved_machine.take();
                }
                // A set starts again with its own order of disks, or the drives' layout asked for when one couldn't be changed.
                set = machine.set_start.take().map(|start| crate::disk_sets::SetStart { order: machine.restart_drives.take().unwrap_or_default(), ..start });
            }
            match RetroRun::start_with(which, &program, saved, set) {
                Ok(fresh) => {
                    if let SessionKind::Retro { machine, texture, .. } = &mut self.running.sessions[index].kind {
                        **machine = fresh;
                        *texture = None;
                    }
                }
                Err(problem) => self.message("Restart", problem),
            }
        }
        if stop {
            self.running.sessions.remove(index);
            self.pending_focus = true;
        }
        if switch_to && !stop
            && let Some((target, name)) = built_in
            && let SessionKind::Retro { run: program, .. } = &self.running.sessions[index].kind
        {
            let program = (**program).clone();
            self.running.sessions.remove(index);
            self.running.set_default(program.machine, &name);
            self.save_settings_if_changed();
            self.run_on(target, program);
            self.pending_focus = true;
            return;
        }
        if let Some(core) = get_bios {
            self.open_bios_get(Some(super::bios_get_host::Focus::Core(core)));
        }
        if keys_changed {
            self.save_settings_if_changed();
        }
    }

    /// Choose helper: the helper program picked by hand, and kept.
    pub(super) fn choose_retro_helper(&mut self) -> Option<String> {
        let program = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose the helper, limoniter-retro")).pick_file()?;
        let mut prefs = retro::Prefs::load();
        prefs.helper = Some(program.clone());
        prefs.save();
        Some(crate::i18n::tf!("The helper is {}.", program.display()))
    }
}

/// For a screenshot: the memory view of the machine just started, opened if asked for.
pub(super) fn open_memory_for_screenshot(app: &mut Limoniter, memory: bool) {
    if let Some(SessionKind::Retro { machine, .. }) = app.running.sessions.last_mut().map(|s| &mut s.kind) {
        machine.show_memory = memory;
    }
}

/// Get an emulator's part for the cores: a download going on, and what's said about the last one.
#[derive(Default)]
pub(super) struct Getting {
    download: Option<(String, std::sync::mpsc::Receiver<Result<PathBuf, String>>)>,
    pub note: String,
}

/// Installing what's missing from Run on machine's box, off the UI thread, and what's said about it.
#[derive(Default)]
pub(super) struct Install {
    going: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    pub note: String,
}

/// Downloads the helper if it's missing, then the core if that is, stopping at the first thing that goes wrong.
/// The two downloads are given in, so that a test can stand in for them.
pub(super) fn install_job(missing: retro::Missing, helper: impl FnOnce() -> Result<PathBuf, String>, core: impl FnOnce(&str) -> Result<PathBuf, String>) -> Result<(), String> {
    if missing.helper {
        helper()?;
    }
    if let Some(wanted) = missing.core {
        core(wanted.core)?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn install_job_for_tests(missing: retro::Missing, helper: impl FnOnce() -> Result<PathBuf, String>, core: impl FnOnce(&str) -> Result<PathBuf, String>) -> Result<(), String> {
    install_job(missing, helper, core)
}

impl Install {
    #[cfg(test)]
    pub fn start_for_tests(&mut self, job: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.start_with(job);
    }

    pub fn busy(&self) -> bool {
        self.going.is_some()
    }

    /// Starts downloading what's missing, using the same downloads as Get an emulator.
    pub fn start(&mut self, missing: retro::Missing) {
        self.start_with(move || install_job(missing, retro::download_helper, retro::download_core));
    }

    fn start_with(&mut self, job: impl FnOnce() -> Result<(), String> + Send + 'static) {
        if self.busy() {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(job());
        });
        self.going = Some(receive);
        self.note.clear();
    }

    /// Takes in a download that has finished, if one has. Whether one is still going.
    pub fn poll(&mut self) -> bool {
        if let Some(result) = self.going.as_ref().and_then(|r| r.try_recv().ok()) {
            self.going = None;
            self.note = match result {
                Ok(()) => crate::i18n::tr("It's installed. Its choice can be used now.").to_string(),
                Err(problem) => problem,
            };
        }
        self.busy()
    }
}

/// What the person asked for in Get an emulator's cores.
pub(super) enum GetAsk {
    ChooseHelper,
    SetUpAmiga,
    GetBios,
}

/// The helper and the cores, in Get an emulator: each with whether it's here, and a button to download it.
pub(super) fn getting_section(ui: &mut Ui, state: &mut Getting) -> Option<GetAsk> {
    let mut ask = None;
    if let Some((what, result)) = state.download.as_ref().and_then(|(w, r)| r.try_recv().ok().map(|result| (w.clone(), result))) {
        state.download = None;
        state.note = match result {
            Ok(path) => crate::i18n::tf!("{what} is downloaded, to {}.", path.display()),
            Err(problem) => problem,
        };
    }
    if state.download.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    ui.separator();
    ui.label(RichText::new(crate::i18n::tr("In Limoniter's window")).strong());
    ui.label(RichText::new(crate::i18n::tr("Machines run in a panel beside the file, by libretro cores, which the helper limoniter-retro runs. F9's Run on offers each machine whose core is here.")).color(theme::text_faint()).size(12.0));
    let busy = state.download.is_some();
    let mut wanted: Option<(String, Box<dyn FnOnce() -> Result<PathBuf, String> + Send>)> = None;
    egui::Grid::new("get-retro").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("The helper (limoniter-retro)")).on_hover_text(crate::i18n::tf!("From github.com/{}", retro::HELPER_REPOSITORY));
        match retro::find_helper() {
            Some(path) => {
                ui.label(RichText::new(crate::i18n::tr("Installed")).color(theme::text_dim())).on_hover_text(path.display().to_string());
            }
            None => {
                ui.label(RichText::new(crate::i18n::tr("Not installed")).color(theme::text_faint()));
            }
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, Button::new(crate::i18n::tr("Download"))).on_hover_text(crate::i18n::tf!("Its latest release, from github.com/{}", retro::HELPER_REPOSITORY)).clicked() {
                wanted = Some((crate::i18n::tr("The helper").into(), Box::new(retro::download_helper)));
            }
            if ui.button(crate::i18n::tr("Choose helper\u{2026}")).on_hover_text(crate::i18n::tr("A helper you've built or downloaded yourself")).clicked() {
                ask = Some(GetAsk::ChooseHelper);
            }
        });
        ui.end_row();
        for core in retro::CORES {
            let machines: Vec<&str> = core.machines.iter().map(|m| m.name()).collect();
            let hover = match core.needs {
                Some(needs) => crate::i18n::tf!("{}. It needs {needs}, in the system folder: {}", machines.join(", "), retro::system_folder().map(|f| f.display().to_string()).unwrap_or_default()),
                None => machines.join(", "),
            };
            ui.label(crate::i18n::tf!("{} core", core.name)).on_hover_text(hover);
            match retro::installed_core(core.core) {
                Some(path) => {
                    ui.label(RichText::new(crate::i18n::tr("Installed")).color(theme::text_dim())).on_hover_text(path.display().to_string());
                    ui.label("");
                }
                None => {
                    ui.label(RichText::new(crate::i18n::tr("Not installed")).color(theme::text_faint()));
                    let address = retro::core_address(core.core, std::env::consts::OS, std::env::consts::ARCH);
                    let button = ui.add_enabled(!busy && address.is_some(), Button::new(crate::i18n::tr("Download")));
                    let button = match &address {
                        Some(address) => button.on_hover_text(crate::i18n::tf!("Its latest nightly build, from {address}")),
                        None => button.on_disabled_hover_text(crate::i18n::tr("The libretro buildbot has no cores for this kind of computer.")),
                    };
                    if button.clicked() {
                        let name = core.core;
                        wanted = Some((crate::i18n::tf!("The {} core", core.name), Box::new(move || retro::download_core(name))));
                    }
                }
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        if ui.button(crate::i18n::tr("Set up the Amiga\u{2026}")).on_hover_text(crate::i18n::tr("Installs what F9 needs to run Amiga programs in Limoniter's window, Kickstart included, in one go")).clicked() {
            ask = Some(GetAsk::SetUpAmiga);
        }
        if ui.button(crate::i18n::tr("Get BIOS files\u{2026}")).on_hover_text(crate::i18n::tr("Downloads the BIOS and ROM files the cores and the built-in Acorn machines read, from RetroBIOS, a collection other people keep")).clicked() {
            ask = Some(GetAsk::GetBios);
        }
    });
    if let Some((what, download)) = wanted {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(download());
        });
        state.download = Some((what, receive));
        state.note.clear();
    }
    if let Some((what, _)) = &state.download {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::i18n::tf!("Downloading {what}\u{2026}"));
        });
    }
    if !state.note.is_empty() {
        ui.label(RichText::new(&state.note).color(theme::text_dim()));
    }
    ask
}

/// The machine's screen, which has the keyboard once it's clicked.
fn screen_id() -> egui::Id {
    egui::Id::unique("retro-machine-screen")
}

/// The room the machine's screen may have in the panel. The memory view and the options go under it, and while either
/// is open the screen leaves them room enough to be seen (at least 200 points, or nearly half the panel).
fn screen_room(available: egui::Vec2, under_it: bool) -> egui::Vec2 {
    let under = if under_it { (available.y * 0.45).max(200.0) } else { 60.0 };
    egui::vec2(available.x, (available.y - under).max(120.0))
}

fn machine_has_keys(ctx: &Context, keyboard: bool) -> bool {
    keyboard && ctx.memory(|m| m.has_focus(screen_id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_mouse_moves_by_the_raw_moves_and_f12_or_the_middle_button_lets_go() {
        let moved = |x, y| egui::Event::MouseMoved(egui::vec2(x, y));
        assert_eq!(RetroRun::held_mouse(&[moved(3.0, -2.0), moved(1.5, 0.0)], true, false), (4.5, -2.0, 1, false));
        assert_eq!(RetroRun::held_mouse(&[], false, true), (0.0, 0.0, 2, false));
        let middle = egui::Event::PointerButton { pos: egui::Pos2::ZERO, button: egui::PointerButton::Middle, pressed: true, modifiers: egui::Modifiers::default() };
        assert!(RetroRun::held_mouse(&[middle], false, false).3);
        let f12 = egui::Event::Key { key: egui::Key::F12, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::default() };
        assert!(RetroRun::held_mouse(&[f12], false, false).3);
    }

    #[test]
    fn a_computers_joystick_keys_are_its_joystick_and_not_typing_and_its_switch_switches() {
        let mut run = RetroRun {
            helper: None,
            core: retro::core_for(Machine::Amiga).unwrap(),
            machine: Machine::Amiga,
            frame: 0,
            size: [0, 0],
            paused: false,
            muted: false,
            keys: Vec::new(),
            joypad: 0,
            modifiers: egui::Modifiers::default(),
            mouse_buttons: 0,
            mouse_held: false,
            mouse: MouseState::default(),
            show_memory: false,
            show_options: false,
            typed: String::new(),
            memory: None,
            memory_before: None,
            reading: None,
            read_at: None,
            waiting: Vec::new(),
            note: None,
            folder: PathBuf::new(),
            state_file: PathBuf::new(),
            trainer: Trainer::default(),
            saved: None,
            saved_machine: None,
            swap_failed: None,
            disks: None,
            set_start: None,
            restart_drives: None,
            dropped: None,
        };
        assert_eq!(run.pad(), Some(crate::control_hints::Pad::Amiga));
        let key = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::default() };
        let joystick = [(egui::Key::ArrowLeft, 6), (egui::Key::Space, 0)];
        let none = egui::Modifiers::default();
        assert!(!run.keys_from(&[key(egui::Key::ArrowLeft, true), key(egui::Key::Space, true), key(egui::Key::A, true)], none, &joystick, Some(egui::Key::F11)));
        assert_eq!(run.joypad, 1 << 6 | 1);
        assert_eq!(run.keys, vec![retro::retro_key(egui::Key::A).unwrap()], "only A types");
        assert!(!run.keys_from(&[key(egui::Key::Space, false)], none, &joystick, Some(egui::Key::F11)));
        assert_eq!(run.joypad, 1 << 6);
        // Switched off, the arrows type again; F11 is the switch and never typed.
        assert!(run.keys_from(&[key(egui::Key::F11, true)], none, &[], Some(egui::Key::F11)));
        run.release_all();
        assert!(!run.keys_from(&[key(egui::Key::ArrowLeft, true), key(egui::Key::F11, false)], none, &[], Some(egui::Key::F11)));
        assert_eq!((run.joypad, run.keys.clone()), (0, vec![retro::retro_key(egui::Key::ArrowLeft).unwrap()]));
    }

    #[test]
    fn the_memory_view_and_options_have_room_under_the_screen() {
        let panel = egui::vec2(520.0, 800.0);
        assert_eq!(screen_room(panel, false).y, 740.0);
        let shrunk = screen_room(panel, true);
        assert!(panel.y - shrunk.y >= 360.0 && shrunk.x == 520.0, "{shrunk:?}");
        // A short panel still leaves them 200 points.
        assert_eq!(screen_room(egui::vec2(400.0, 340.0), true).y, 140.0);
    }

    #[test]
    fn a_machine_with_a_keyboard_has_the_keys_once_its_screen_is_clicked() {
        let ctx = Context::default();
        let frame = |focus: bool| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let response = ui.interact(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 256.0)), screen_id(), egui::Sense::click());
                if focus {
                    response.request_focus();
                }
            })
            .textures_delta
            .clear();
        };
        frame(false);
        assert!(!machine_has_keys(&ctx, true));
        frame(true);
        frame(false);
        assert!(machine_has_keys(&ctx, true), "the screen, clicked, keeps the keyboard");
        assert!(!machine_has_keys(&ctx, false), "a core with only a joypad leaves Limoniter its keys");
    }

    #[test]
    fn the_picture_is_scaled_by_whole_numbers_where_it_fits() {
        // A Spectrum's 320 × 240 at 4:3 in room for three and a bit times it: three times.
        assert_eq!(screen_size([320, 240], 4.0 / 3.0, egui::vec2(1000.0, 800.0)), egui::vec2(960.0, 720.0));
        // Too little room for even once: as big as fits, still its shape.
        let small = screen_size([320, 240], 4.0 / 3.0, egui::vec2(160.0, 800.0));
        assert!((small.x - 160.0).abs() < 0.01 && (small.y - 120.0).abs() < 0.01);
        // A 2600's 160 × 210 is shown 4:3, its pixels wider than tall.
        let wide = screen_size([160, 210], 4.0 / 3.0, egui::vec2(600.0, 500.0));
        assert!((wide.x / wide.y - 4.0 / 3.0).abs() < 0.01);
        assert_eq!(wide.y, 420.0);
    }

    #[test]
    fn addresses_are_read_as_hex() {
        assert_eq!(address("", 0x10000), Ok(0));
        assert_eq!(address("$C000", 0x10000), Ok(0xC000));
        assert_eq!(address("0x10", 0x10000), Ok(16));
        assert!(address("10000", 0x10000).is_err());
        assert!(address("zz", 0x10000).is_err());
    }

    #[test]
    fn memory_is_peeked_from_what_was_read() {
        let memory = Some((0x100, vec![1, 2, 3]));
        assert_eq!(RetroRun::peek(&memory, 0x101), Some(2));
        assert_eq!(RetroRun::peek(&memory, 0xFF), None);
        assert_eq!(RetroRun::peek(&memory, 0x103), None);
        assert_eq!(RetroRun::peek(&None, 0), None);
    }

    /// The whole way, as it's used: an Amiga in the window beside its file, its screen clicked, then F1, F3 and F9
    /// (Limoniter's Command palette, Find next and Run) go to the machine and not to Limoniter, and its buttons can
    /// be pressed. The helper is a stand-in that writes down what it's sent, and its ready line comes after the
    /// core's printing with no line end between, as it can on Windows.
    #[cfg(unix)]
    #[test]
    fn a_clicked_amiga_screen_has_limoniters_function_keys_and_its_buttons_work() {
        let dir = std::env::temp_dir().join(format!("limoniter-retro-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("helper");
        let sent = dir.join("sent.txt");
        std::fs::write(&script, format!("#!/bin/sh\nprintf 'retro_vfs_file_open_impl kick 1  '\necho '{{\"event\":\"ready\",\"core\":\"PUAE\",\"version\":\"5\",\"loaded\":true,\"protocol\":1,\"width\":360,\"height\":287,\"aspect\":1.25}}'\ncat > '{}'\n", sent.display())).unwrap();
        crate::emulator_get::make_runnable(&script, 0o755);
        let frames = dir.join("frames");
        let start = retro::Start { helper: &script, core: &dir, frames: &frames, system: &dir, saves: &dir, game: None, options: &[], silent: true };
        let mut helper = Helper::start(&start).unwrap();
        helper.wait_ready(std::time::Duration::from_secs(5)).unwrap();
        let run = RetroRun {
            helper: Some(helper),
            core: retro::core_for(Machine::Amiga).unwrap(),
            machine: Machine::Amiga,
            frame: 0,
            size: [0, 0],
            paused: false,
            muted: false,
            keys: Vec::new(),
            joypad: 0,
            modifiers: egui::Modifiers::default(),
            mouse_buttons: 0,
            mouse_held: false,
            mouse: MouseState::default(),
            show_memory: false,
            show_options: false,
            typed: String::new(),
            memory: None,
            memory_before: None,
            reading: None,
            read_at: None,
            waiting: Vec::new(),
            note: None,
            folder: dir.clone(),
            state_file: dir.join("state"),
            trainer: Trainer::default(),
            saved: None,
            saved_machine: None,
            swap_failed: None,
            disks: None,
            set_start: None,
            restart_drives: None,
            dropped: None,
        };
        let (mut app, ctx) = super::super::tests::app_with("");
        let doc_id = app.docs[app.active].id;
        let program = crate::running::Runnable { machine: Machine::Amiga, format: crate::running::Format::Adf, name: "game".into(), bytes: std::sync::Arc::new(vec![0; 16]) };
        app.running.sessions.push(Session { target: retro::target_name(Machine::Amiga), machine: Machine::Amiga, file: "game.adf".into(), kind: SessionKind::Retro { machine: Box::new(run), doc_id, run: Box::new(program), texture: None }, started: Instant::now() });
        let draw = |app: &mut Limoniter, events: Vec<egui::Event>| super::super::tests::draw(app, &ctx, events);
        draw(&mut app, Vec::new());
        draw(&mut app, Vec::new());
        let screen = ctx.read_response(screen_id()).expect("the screen is drawn").rect;
        let at = screen.center();
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::default() };
        draw(&mut app, vec![egui::Event::PointerMoved(at), button(true)]);
        draw(&mut app, vec![button(false)]);
        draw(&mut app, Vec::new());
        assert!(app.retro_has_keys(&ctx), "the clicked screen has the keys");
        let key = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::default() };
        for k in [egui::Key::F1, egui::Key::F3, egui::Key::F9] {
            draw(&mut app, vec![key(k, true)]);
            draw(&mut app, vec![key(k, false)]);
        }
        assert!(matches!(app.dialog, Dialog::None), "Limoniter didn't take a key for itself");
        assert!(app.retro_has_keys(&ctx), "the screen still has the keys");
        // Pause, as a button, is there to be pressed.
        let SessionKind::Retro { machine, .. } = &app.running.sessions[0].kind else { unreachable!() };
        assert!(machine.helper.as_ref().is_some_and(|h| h.ready.is_some() && h.gone.is_none()), "the buttons are usable");
        let mut got = String::new();
        for _ in 0..100 {
            got = std::fs::read_to_string(&sent).unwrap_or_default();
            if got.matches("\"code\":290").count() >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for code in [282, 284, 290] {
            assert!(got.contains(&format!("\"code\":{code},\"down\":true")) || got.contains(&format!("\"code\":{code}")), "key {code} was sent: {got}");
        }
        app.running.sessions.clear();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Writes a frames file as the helper does: two buffers of the same blank picture, this frame number.
    #[cfg(unix)]
    fn write_blank_frame(path: &Path, width: u32, height: u32, number: u64) {
        let capacity = (width * height * 4) as usize;
        let mut bytes = vec![0u8; retro::FRAME_HEADER + capacity * 2];
        bytes[..8].copy_from_slice(b"LIMRETRO");
        bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(capacity as u32).to_le_bytes());
        bytes[16..24].copy_from_slice(&number.to_le_bytes());
        for i in 0..2 {
            bytes[24 + i * 8..28 + i * 8].copy_from_slice(&width.to_le_bytes());
            bytes[28 + i * 8..32 + i * 8].copy_from_slice(&height.to_le_bytes());
            for px in bytes[retro::FRAME_HEADER + capacity * i..][..capacity].chunks_mut(4) {
                px.copy_from_slice(&[10, 20, 30, 255]);
            }
        }
        let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(path).unwrap();
        std::io::Write::write_all(&mut file, &bytes).unwrap();
    }

    /// The Calibrate mouse button pins the machine's pointer in the corner with big moves, then (the pictures
    /// showing no pointer to find) asks for clicks on its tip and works the scale out from them.
    #[cfg(unix)]
    #[test]
    fn calibrate_mouse_pins_the_pointer_and_takes_clicks_when_it_cant_be_found() {
        let dir = std::env::temp_dir().join(format!("limoniter-retro-mouse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("helper");
        let sent = dir.join("sent.txt");
        std::fs::write(&script, format!("#!/bin/sh\necho '{{\"event\":\"ready\",\"core\":\"PUAE\",\"version\":\"5\",\"loaded\":true,\"protocol\":1,\"width\":64,\"height\":48,\"aspect\":1.3333}}'\ncat > '{}'\n", sent.display())).unwrap();
        crate::emulator_get::make_runnable(&script, 0o755);
        let frames = dir.join("frames");
        let mut number = 1;
        write_blank_frame(&frames, 64, 48, number);
        let start = retro::Start { helper: &script, core: &dir, frames: &frames, system: &dir, saves: &dir, game: None, options: &[], silent: true };
        let mut helper = Helper::start(&start).unwrap();
        helper.wait_ready(std::time::Duration::from_secs(5)).unwrap();
        let run = RetroRun {
            helper: Some(helper),
            core: retro::core_for(Machine::Amiga).unwrap(),
            machine: Machine::Amiga,
            frame: 0,
            size: [0, 0],
            paused: false,
            muted: false,
            keys: Vec::new(),
            joypad: 0,
            modifiers: egui::Modifiers::default(),
            mouse_buttons: 0,
            mouse_held: false,
            mouse: MouseState::default(),
            show_memory: false,
            show_options: false,
            typed: String::new(),
            memory: None,
            memory_before: None,
            reading: None,
            read_at: None,
            waiting: Vec::new(),
            note: None,
            folder: dir.clone(),
            state_file: dir.join("state"),
            trainer: Trainer::default(),
            saved: None,
            saved_machine: None,
            swap_failed: None,
            disks: None,
            set_start: None,
            restart_drives: None,
            dropped: None,
        };
        let core_name = run.core.core;
        let (mut app, ctx) = super::super::tests::app_with("");
        let doc_id = app.docs[app.active].id;
        let program = crate::running::Runnable { machine: Machine::Amiga, format: crate::running::Format::Adf, name: "game".into(), bytes: std::sync::Arc::new(vec![0; 16]) };
        app.running.sessions.push(Session { target: retro::target_name(Machine::Amiga), machine: Machine::Amiga, file: "game.adf".into(), kind: SessionKind::Retro { machine: Box::new(run), doc_id, run: Box::new(program), texture: None }, started: Instant::now() });
        // Each drawing has a new picture, as a running machine's would.
        let mut draw = |app: &mut Limoniter, events: Vec<egui::Event>| {
            number += 1;
            write_blank_frame(&frames, 64, 48, number);
            super::super::tests::draw(app, &ctx, events)
        };
        draw(&mut app, Vec::new());
        draw(&mut app, Vec::new());
        let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("retro-calibrate-bar"))).expect("the Calibrate mouse button is drawn").center();
        let click = |at: egui::Pos2, pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::default() };
        draw(&mut app, vec![egui::Event::PointerMoved(button), click(button, true)]);
        draw(&mut app, vec![click(button, false)]);
        let calibrating = |app: &Limoniter| match &app.running.sessions[0].kind {
            SessionKind::Retro { machine, .. } => (machine.mouse.calib.is_some(), machine.mouse.calib.as_ref().is_some_and(Calibration::asking)),
            _ => unreachable!(),
        };
        assert!(calibrating(&app).0, "the button started a calibration");
        // On to where it asks, a picture at a time.
        let mut frames_drawn = 0;
        while !calibrating(&app).1 && frames_drawn < 1000 {
            draw(&mut app, Vec::new());
            frames_drawn += 1;
        }
        assert!(calibrating(&app).1, "with nothing to find, it asks the person");
        let screen = ctx.read_response(screen_id()).expect("the screen is drawn").rect;
        let (a, b) = (screen.min + egui::vec2(screen.width() * 0.1, screen.height() * 0.1), screen.min + egui::vec2(screen.width() * 0.6, screen.height() * 0.5));
        draw(&mut app, vec![egui::Event::PointerMoved(a), click(a, true)]);
        draw(&mut app, vec![click(a, false)]);
        frames_drawn = 0;
        while !calibrating(&app).1 && calibrating(&app).0 && frames_drawn < 1000 {
            draw(&mut app, Vec::new());
            frames_drawn += 1;
        }
        draw(&mut app, vec![egui::Event::PointerMoved(b), click(b, true)]);
        draw(&mut app, vec![click(b, false)]);
        draw(&mut app, Vec::new());
        assert!(!calibrating(&app).0, "finished");
        let (pa, pb) = (MouseState::picture_place(a, screen, [64, 48]), MouseState::picture_place(b, screen, [64, 48]));
        let kept = retro::Prefs::load().mouse_for(core_name, 64, 48).expect("kept for next time");
        assert!((kept.sx - (pb.0 - pa.0) / 60.0).abs() < 0.01 && (kept.sy - (pb.1 - pa.1) / 60.0).abs() < 0.01, "{kept:?}");
        assert!((kept.ox - pa.0).abs() < 0.01 && (kept.oy - pa.1).abs() < 0.01);
        let mut got = String::new();
        for _ in 0..100 {
            got = std::fs::read_to_string(&sent).unwrap_or_default();
            if got.matches("\"dx\":1,\"dy\":1").count() >= 60 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(got.matches("\"dx\":-30,\"dy\":-30").count() >= 30, "pinned the pointer in the corner: {got}");
        assert!(got.matches("\"dx\":1,\"dy\":1").count() >= 60, "then moved it a count at a time");
        assert!(!got.contains("\"dx\":2"), "never more than a count or two at once outside the pinning");
        app.running.sessions.clear();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A run on a stand-in helper: a shell script that writes down its arguments and every command, and answers each
    /// with `ok` and the index it was sent (as limoniter-retro's disk commands answer with the disk in). `swaps` says
    /// whether its ready line says it can change disks, as 0.1.4 does, and that the core gave the interface.
    #[cfg(unix)]
    fn stand_in_run(dir: &Path, swaps: bool, game: &Path, options: &[(String, String)]) -> RetroRun {
        let script = dir.join("helper");
        let ready = if swaps { r#"{"event":"ready","core":"PUAE","version":"5","loaded":true,"protocol":1,"helper":"0.1.4","can_swap":true,"disk_control":true}"# } else { r#"{"event":"ready","core":"PUAE","version":"5","loaded":true,"protocol":1,"helper":"0.1.3"}"# };
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{args}'\necho '{ready}'\nwhile IFS= read -r line; do\n  printf '%s\\n' \"$line\" >> '{sent}'\n  id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p')\n  index=$(printf '%s' \"$line\" | sed -n 's/.*\"index\":\\([0-9]*\\).*/\\1/p')\n  echo \"{{\\\"id\\\":$id,\\\"ok\\\":true,\\\"index\\\":${{index:-0}},\\\"added\\\":7}}\"\ndone\n",
            args = dir.join("args").display(),
            sent = dir.join("sent").display(),
        );
        std::fs::write(&script, body).unwrap();
        crate::emulator_get::make_runnable(&script, 0o755);
        let frames = dir.join("frames");
        let start = retro::Start { helper: &script, core: dir, frames: &frames, system: dir, saves: dir, game: Some(game), options, silent: true };
        let mut helper = Helper::start(&start).unwrap();
        helper.wait_ready(std::time::Duration::from_secs(5)).unwrap();
        RetroRun {
            helper: Some(helper),
            core: retro::core_for(Machine::Amiga).unwrap(),
            machine: Machine::Amiga,
            frame: 0,
            size: [0, 0],
            paused: false,
            muted: false,
            keys: Vec::new(),
            joypad: 0,
            modifiers: egui::Modifiers::default(),
            mouse_buttons: 0,
            mouse_held: false,
            mouse: MouseState::default(),
            show_memory: false,
            show_options: false,
            typed: String::new(),
            memory: None,
            memory_before: None,
            reading: None,
            read_at: None,
            waiting: Vec::new(),
            note: None,
            folder: dir.to_path_buf(),
            state_file: dir.join("state"),
            trainer: Trainer::default(),
            saved: None,
            saved_machine: None,
            swap_failed: None,
            disks: None,
            set_start: None,
            restart_drives: None,
            dropped: None,
        }
    }

    /// Waits for the run's replies to settle what `done` looks for.
    #[cfg(unix)]
    fn settle(run: &mut RetroRun, done: impl Fn(&RetroRun) -> bool) {
        for _ in 0..250 {
            run.replies();
            if done(run) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the stand-in helper's replies didn't come");
    }

    /// The Amazing Tunes II case, with stand-ins for the disks and the helper: a ZIP of three disks runs as the set,
    /// all three in DF0 to DF2 with 1 MB of memory, and the panel's disks are changed by the helper without a restart.
    #[cfg(unix)]
    #[test]
    fn a_zip_of_three_disks_runs_in_three_drives_at_a_megabyte_and_swaps_through_the_helper() {
        let dir = std::env::temp_dir().join(format!("limoniter-retro-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let disk = |n: u8| {
            let mut bytes = vec![n; 901_120];
            bytes[..4].copy_from_slice(b"DOS\0");
            bytes
        };
        let zip = crate::limamp_skin::tests::stored_zip(&[("Amazing Tunes II (Disk 3 of 3).adf", disk(3)), ("Amazing Tunes II (Disk 1 of 3).adf", disk(1)), ("Amazing Tunes II (Disk 2 of 3).adf", disk(2))]);
        let source = dir.join("Amazing Tunes II.zip");
        std::fs::write(&source, zip).unwrap();
        let run_dir = dir.join("run");
        // F9 on disk 2 in the ZIP's list still starts the set from disk 1.
        let start = crate::disk_sets::SetStart { source, inside: Some("Amazing Tunes II (Disk 2 of 3).adf".into()), order: Vec::new(), extra: Vec::new() };
        let (set, at) = crate::disk_sets::find("amiga", &start.source, start.inside.as_deref(), &run_dir.join("unpacked")).unwrap();
        assert_eq!((set.len(), at), (3, 1));
        let laid = crate::machine_launch::prepare_set("amiga", None, Some("A500OG"), &set, &start.order, &run_dir).unwrap();
        let options = retro::with_options(Vec::new(), laid.launch.options.clone());
        let mut run = stand_in_run(&dir, true, &laid.launch.game, &options);
        run.disks = Some(crate::disk_sets::Disks::from_launch("amiga", &set, &laid.copies, &laid.order, &laid.drives));
        run.set_start = Some(start);
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(args.contains("puae_floppy_multidrive=enabled") && args.contains("puae_bogomem_size=2"), "three drives and 1 MB: {args}");
        let list = std::fs::read_to_string(&laid.launch.game).unwrap();
        let lines: Vec<&str> = list.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].ends_with("|Amazing Tunes II (Disk 1 of 3)") && lines[2].ends_with("|Amazing Tunes II (Disk 3 of 3)"), "{lines:?}");
        assert_eq!(std::fs::read(&laid.copies[1]).unwrap()[4], 2, "the copy in DF1 is disk 2");

        // The table says what's in every drive.
        assert_eq!(run.disks.as_ref().unwrap().drives, [Some(0), Some(1), Some(2)]);
        // DF0 emptied by the helper: no restart.
        assert_eq!(run.pick_drive(0, crate::disk_sets::Target::Empty), None, "ejected, not restarted");
        settle(&mut run, |r| r.disks.as_ref().is_some_and(|d| d.pending.is_none()));
        assert_eq!(run.disks.as_ref().unwrap().drives, [None, Some(1), Some(2)]);
        assert!(run.note.as_deref().is_some_and(|n| n.contains("DF0: is empty")), "{:?}", run.note);
        let sent = std::fs::read_to_string(dir.join("sent")).unwrap();
        assert!(sent.contains(r#""cmd":"eject""#), "{sent}");
        // Disk 3 is in DF2, so putting it in DF0 swaps the two drives' disks, which takes a restart.
        assert_eq!(run.pick_drive(0, crate::disk_sets::Target::Disk(2)), Some(vec![Some(2), Some(1), None]));
        // DF1 can't be changed live either: a restart, with the disk that was ejected from DF0 in DF1.
        let layout = run.pick_drive(1, crate::disk_sets::Target::Disk(0)).unwrap();
        assert_eq!(layout, [None, Some(0), Some(2)]);
        // That layout starts with DF1 and DF2 filled and nothing left to put in DF3; disk 2 has no drive.
        let again = crate::machine_launch::prepare_set("amiga", None, Some("A500OG"), &set, &layout, &dir.join("run2")).unwrap();
        assert_eq!(again.order, [0, 2]);
        assert_eq!(again.drives, [Some(0), Some(2), None]);
        assert_eq!(std::fs::read(&again.copies[1]).unwrap()[4], 3, "disk 3 in DF1");
        drop(run);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Five disks: the fifth is in the core's list and goes into DF0 live; DF1 changes and swapped drives restart.
    #[cfg(unix)]
    #[test]
    fn drives_are_changed_live_for_df0_and_by_restart_for_the_rest() {
        let dir = std::env::temp_dir().join(format!("limoniter-retro-drives-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let set: Vec<PathBuf> = (1..=5).map(|n| {
            let p = dir.join(format!("Tunes-{n}.adf"));
            std::fs::write(&p, vec![n as u8; 901_120]).unwrap();
            p
        }).collect();
        let laid = crate::machine_launch::prepare_set("amiga", None, None, &set, &[], &dir.join("run")).unwrap();
        let mut run = stand_in_run(&dir, true, &laid.launch.game, &[]);
        run.disks = Some(crate::disk_sets::Disks::from_launch("amiga", &set, &laid.copies, &laid.order, &laid.drives));
        assert_eq!(run.disks.as_ref().unwrap().drives, [Some(0), Some(1), Some(2), Some(3)], "four drives, a fifth disk waiting");
        assert_eq!(run.pick_drive(0, crate::disk_sets::Target::Disk(4)), None, "DF0: swapped, not restarted");
        settle(&mut run, |r| r.disks.as_ref().is_some_and(|d| d.pending.is_none()));
        assert_eq!(run.disks.as_ref().unwrap().drives, [Some(4), Some(1), Some(2), Some(3)]);
        assert!(std::fs::read_to_string(dir.join("sent")).unwrap().contains(r#""index":4"#));
        // DF1 can't be changed while it runs: a restart, with the new layout.
        assert_eq!(run.pick_drive(1, crate::disk_sets::Target::Disk(0)), Some(vec![Some(4), Some(0), Some(2), Some(3)]));
        // Swapping the disks of DF1 and DF2 is a restart too, and starts with them the other way round.
        let layout = run.pick_drive(1, crate::disk_sets::Target::Disk(2)).unwrap();
        assert_eq!(layout, [Some(4), Some(2), Some(1), Some(3)]);
        let again = crate::machine_launch::prepare_set("amiga", None, None, &set, &layout, &dir.join("run2")).unwrap();
        assert_eq!(again.order, [4, 2, 1, 3, 0]);
        assert_eq!(std::fs::read(&again.copies[1]).unwrap()[4], 3);
        let table = crate::disk_sets::Disks::from_launch("amiga", &set, &again.copies, &again.order, &again.drives);
        assert_eq!((table.drives.clone(), table.disks[0].index), (layout, Some(4)), "the table keeps the layout, and disk 1 waits in the list");
        // A machine with one drive (a C64) shows one, and a set of three changes in it by the helper.
        let c64: Vec<PathBuf> = (1..=3).map(|n| {
            let p = dir.join(format!("Game-{n}.d64"));
            std::fs::write(&p, vec![n as u8; 174_848]).unwrap();
            p
        }).collect();
        let laid = crate::machine_launch::prepare_set("c64", None, None, &c64, &[], &dir.join("run3")).unwrap();
        let table = crate::disk_sets::Disks::from_launch("c64", &c64, &laid.copies, &laid.order, &laid.drives);
        assert_eq!((table.drives.clone(), table.label(0).as_str()), (vec![Some(0)], "Drive 8"));
        assert_eq!(table.change(0, crate::disk_sets::Target::Disk(2), true), crate::disk_sets::Change::Swap(2));
        assert_eq!(table.change(0, crate::disk_sets::Target::Empty, true), crate::disk_sets::Change::Eject);
        drop(run);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An older helper (0.1.3, which can't change disks) gets a restart with the disk asked for first instead, and
    /// Drive A's floppy becomes the program, as before.
    #[cfg(unix)]
    #[test]
    fn an_older_helper_starts_the_set_again_with_the_drives_laid_out_anew() {
        let dir = std::env::temp_dir().join(format!("limoniter-retro-oldset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("m")).unwrap();
        let set: Vec<PathBuf> = (1..=3).map(|n| {
            let p = dir.join(format!("Tunes-{n}.adf"));
            std::fs::write(&p, vec![n as u8; 901_120]).unwrap();
            p
        }).collect();
        let laid = crate::machine_launch::prepare_set("amiga", None, None, &set, &[], &dir.join("run")).unwrap();
        let mut run = stand_in_run(&dir, false, &laid.launch.game, &[]);
        run.disks = Some(crate::disk_sets::Disks::from_launch("amiga", &set, &laid.copies, &laid.order, &laid.drives));
        let layout = run.pick_drive(0, crate::disk_sets::Target::Disk(2)).expect("a restart, as the helper can't");
        assert_eq!(layout, [Some(2), Some(1), Some(0)], "disks 1 and 3 change places");
        assert!(!std::fs::read_to_string(dir.join("sent")).unwrap_or_default().contains("insert_disk"), "nothing was asked of the old helper");
        let again = crate::machine_launch::prepare_set("amiga", None, None, &set, &layout, &dir.join("run2")).unwrap();
        let disks = crate::disk_sets::Disks::from_launch("amiga", &set, &again.copies, &again.order, &again.drives);
        assert_eq!((disks.at(), std::fs::read(&again.copies[0]).unwrap()[0]), (Some(2), 3), "disk 3 in DF0");
        // Drive A on an old helper: the floppy's kept to start again with.
        run.saved_machine = Some(crate::machine_store::Saved { name: "A500".into(), kind: "amiga".into(), folder: dir.join("m"), ..Default::default() });
        run.saved = Some(super::super::machine_host::Active { name: "A500".into(), lock: crate::machine_store::Lock::acquire(run.saved_machine.as_ref().unwrap()).unwrap(), swaps: 0 });
        run.change_floppy(&set[1]).unwrap();
        assert_eq!(run.swap_failed.as_deref(), Some(set[1].as_path()));
        drop(run);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Drive A on a helper that can change disks adds the floppy and the rest of its set to the core's list, and puts
    /// the floppy in.
    #[cfg(unix)]
    #[test]
    fn drive_a_adds_the_floppys_set_to_the_cores_list() {
        let dir = std::env::temp_dir().join(format!("limoniter-retro-drivea-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("m")).unwrap();
        let set: Vec<PathBuf> = (1..=2).map(|n| {
            let p = dir.join(format!("Work (Disk {n} of 2).adf"));
            std::fs::write(&p, vec![n as u8; 901_120]).unwrap();
            p
        }).collect();
        let mut run = stand_in_run(&dir, true, &set[0], &[]);
        run.saved_machine = Some(crate::machine_store::Saved { name: "A500".into(), kind: "amiga".into(), folder: dir.join("m"), ..Default::default() });
        run.saved = Some(super::super::machine_host::Active { name: "A500".into(), lock: crate::machine_store::Lock::acquire(run.saved_machine.as_ref().unwrap()).unwrap(), swaps: 0 });
        run.change_floppy(&set[1]).unwrap();
        assert!(run.swap_failed.is_none());
        settle(&mut run, |r| r.disks.as_ref().is_some_and(|d| d.adding.is_empty()));
        let disks = run.disks.as_ref().unwrap();
        assert_eq!((disks.disks.len(), disks.at()), (2, Some(1)));
        assert_eq!(disks.disks[1].index, Some(7), "where the helper said it went");
        let sent = std::fs::read_to_string(dir.join("sent")).unwrap();
        assert_eq!(sent.matches(r#""cmd":"add_disk""#).count(), 2, "{sent}");
        assert_eq!(sent.matches(r#""insert":true"#).count(), 1, "only the floppy picked goes in: {sent}");
        drop(run);
        std::fs::remove_dir_all(&dir).ok();
    }
}

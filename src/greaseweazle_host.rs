//! The Greaseweazle window: whether `gw` is installed (and a button to install or update it), the connection
//! tested, a disk read into an image (with a progress bar, track by track) or an image written to a disk, and the
//! drive's own jobs (its speed, cleaning the heads, erasing a disk). Everything is done by running `gw`.

use super::*;
use crate::greaseweazle::{self as gw, Action, Info, Job, Kind, Progress};
use crate::greaseweazle_identify::{self as identify, Guess};
use std::collections::VecDeque;
use std::sync::mpsc::Receiver;

const TITLE: &str = "Greaseweazle";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab {
    Setup,
    Read,
    Write,
    Tools,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Setup, Tab::Read, Tab::Write, Tab::Tools];

    fn label(self) -> &'static str {
        match self {
            Tab::Setup => "Set up",
            Tab::Read => "Read a disk",
            Tab::Write => "Write a disk",
            Tab::Tools => "Drive",
        }
    }
}

pub(super) struct GwWindow {
    tab: Tab,
    program: Option<PathBuf>,
    /// What `gw info` last said.
    info: Option<Info>,
    job: Option<Job>,
    /// What runs after the job, in turn.
    queue: VecDeque<Action>,
    /// Something being installed, and the version known to be out.
    install: Option<Receiver<Result<(PathBuf, String), String>>>,
    latest: Option<Receiver<Result<String, String>>>,
    latest_version: Option<String>,
    note: String,
    output: String,
    summary: Option<String>,
    /// A damaged Amiga floppy just read: the image, what a repaired copy would do, and whether that's being asked about.
    repair: Option<(PathBuf, String, bool, Option<bool>)>,
    /// Shows every format `gw` knows, with a filter.
    more: bool,
    filter: String,
    /// A disk's first look, being made sense of.
    looking: Option<Receiver<Result<Guess, String>>>,
    /// What the last one looked at is.
    guess: Option<String>,
    /// What the boot block of the disk Identify looked at is, for an Amiga disk.
    boot: Option<crate::amiga_bootblock_id::Identity>,
    /// The disk is to be read once it's known what it is.
    then_read: bool,
    /// What Identify found, for the Read that comes next: that one needn't look at the disk again. It's for one read
    /// only, so the next disk of a pile is looked at.
    identified: Option<gw::Prefs>,
    /// What the read that's waiting or going on was asked with, which isn't always what's chosen.
    reading: Option<gw::Prefs>,
    /// The disk Identify last looked at is an Amiga one with tracks of its own: its sectors are read as flux.
    extended: bool,
    /// The flux being read to be made into an extended ADF.
    to_extend: Option<PathBuf>,
    /// An image that's been read, while names for it are looked for on the disk.
    finding_names: Option<(PathBuf, Receiver<Vec<String>>)>,
    naming: Option<Naming>,
    write_from: String,
    /// The serial number and notes for the disk being read, kept beside its image (see `disk_notes`). They stay for
    /// the next disk until cleared, as disks often come in a batch.
    serial: String,
    notes: String,
    /// What's been asked that wants a yes first.
    confirm: Option<Action>,
}

/// An image that's been read and has only a name for now.
struct Naming {
    image: PathBuf,
    text: String,
    /// What it might be called, the likeliest first.
    names: Vec<String>,
    /// Not drawn yet: the name is to be chosen whole, for typing over.
    fresh: bool,
}

impl GwWindow {
    fn new(prefs: &gw::Prefs, tab: Tab) -> GwWindow {
        let program = gw::found_cached(prefs);
        let mut window = GwWindow { tab, program, info: None, job: None, queue: VecDeque::new(), install: None, latest: None, latest_version: None, note: String::new(), output: String::new(), summary: None, repair: None, more: false, filter: String::new(), looking: None, guess: None, boot: None, then_read: false, identified: None, reading: None, extended: false, to_extend: None, finding_names: None, naming: None, write_from: String::new(), serial: String::new(), notes: String::new(), confirm: None };
        // What's plugged in, and the tools' version, whenever there are tools to ask.
        if window.program.is_some() {
            window.queue.push_back(Action::Info);
        }
        window
    }

    /// Keeps the serial number and notes beside an image just read, if there are any.
    fn keep_notes(&self, image: &Path) {
        let text = crate::disk_notes::join(&self.serial, &self.notes);
        if !text.trim().is_empty() {
            let _ = crate::disk_notes::write(image, &text);
        }
    }

    /// Starts the next action waiting, if nothing's running.
    fn next(&mut self, prefs: &gw::Prefs) {
        if self.job.is_some() {
            return;
        }
        let Some(program) = self.program.clone() else {
            self.queue.clear();
            return;
        };
        if let Some(action) = self.queue.pop_front() {
            let prefs = match (&action, &self.reading) {
                (Action::Read(_), Some(asked)) => asked,
                _ => prefs,
            };
            match gw::check(prefs, &action) {
                Ok(()) => {
                    self.output.clear();
                    self.summary = None;
                    self.job = Some(Job::start(&program, prefs, action));
                }
                Err(problem) => {
                    self.queue.clear();
                    self.then_read = false;
                    self.summary = Some(problem);
                }
            }
        }
    }

    /// Takes in a finished job's answer, and gives back what was done, whether it worked, and what `gw` said.
    fn finished(&mut self) -> Option<(Action, bool, String)> {
        let job = self.job.as_ref()?;
        let done = job.done()?;
        let text = job.text();
        let action = job.action.clone();
        self.job = None;
        let ok = match done {
            Ok(exited) => !gw::failed(exited, &text),
            Err(problem) => {
                self.summary = Some(problem);
                self.queue.clear();
                self.then_read = false;
                return None;
            }
        };
        if action == Action::Info {
            self.info = Some(gw::parse_info(&text));
        }
        if !ok {
            self.queue.clear();
            self.then_read = false;
        }
        self.summary = Some(gw::summary(&action, ok, &text));
        // The words stay as they were said: Info's answer is a few lines, and a read's are what its bar followed.
        self.output = text.clone();
        // A good answer to Info is already shown, as the model and firmware, beside the button that asked, unless
        // Drive info itself asked.
        if action == Action::Info && ok && self.tab != Tab::Tools {
            self.output.clear();
            self.summary = None;
        }
        if action == Action::Update && ok {
            self.queue.push_back(Action::Info);
        }
        Some((action, ok, text))
    }

    fn running(&self) -> bool {
        self.job.is_some() || self.install.is_some() || self.looking.is_some() || self.finding_names.is_some()
    }

    /// Runs what's waiting to its end, there and then: for a screenshot, which can't wait for frames.
    pub(super) fn settle_now(&mut self, prefs: &gw::Prefs) {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            self.next(prefs);
            if self.job.is_none() {
                break;
            }
            while self.job.as_ref().is_some_and(|j| j.done().is_none()) && began.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.finished();
        }
    }
}

impl GwWindow {
    /// A disk that's been read and is to be named, for a picture.
    pub(super) fn name_for_picture(&mut self) {
        let names = vec!["Deluxe Paint II".to_string(), "Artwork".to_string()];
        self.guess = Some("Amiga, named \u{201C}Deluxe Paint II\u{201D}".into());
        self.summary = Some("Found 1760 sectors of 1760 (100%)".into());
        self.naming = Some(Naming { image: PathBuf::from("Floppy.adf"), text: names[0].clone(), names, fresh: true });
    }
}

/// What the window's buttons asked for.
enum Asked {
    Do(Action),
    /// Wants a yes first.
    Confirm(Action),
    Stop,
    Install,
    CheckLatest,
    /// Look for `gw` again, and ask it about the Greaseweazle.
    Test,
    ChooseProgram,
    ForgetProgram,
    ChooseFolder,
    /// The image that's been read has its name.
    Name,
    ChooseWriteFrom,
    UseFront,
    /// Shows or hides what a repaired copy of the disk just read would do.
    RepairAsk,
    /// Ticks or unticks installing a standard bootable boot block.
    RepairBoot,
    /// Saves the repaired copy and opens it.
    Repair,
}

impl Limoniter {
    pub(super) fn open_greaseweazle(&mut self, tab: Tab, action: Option<Action>) {
        match &mut self.gw {
            Some(window) => window.tab = tab,
            None => self.gw = Some(Box::new(GwWindow::new(&self.gw_prefs, tab))),
        }
        let front = self.front_image();
        if let Some(window) = &mut self.gw {
            window.confirm = None;
            if tab == Tab::Write && window.write_from.is_empty() {
                window.write_from = front.map(|p| p.display().to_string()).unwrap_or_default();
            }
            window.program = gw::found_cached(&self.gw_prefs);
            if let Some(action) = action {
                window.queue.retain(|a| *a != action);
                window.queue.push_back(action);
            }
        }
    }

    /// Opens with a question first, for the jobs that wear the drive or change a disk.
    pub(super) fn open_greaseweazle_asking(&mut self, action: Action) {
        self.open_greaseweazle(Tab::Tools, None);
        if let Some(window) = &mut self.gw {
            window.confirm = Some(action);
        }
    }

    /// The file in front, when it's a saved file that could be a disk image.
    fn front_image(&self) -> Option<PathBuf> {
        if self.no_file() {
            return None;
        }
        self.docs[self.active].path.clone().filter(|p| p.is_file())
    }

    /// The window, while it floats. Docked, it's drawn with the side panels (`greaseweazle_panel`).
    pub(super) fn greaseweazle_window(&mut self, ctx: &Context) {
        if self.gw_prefs.dock.is_empty() {
            self.greaseweazle_frame(ctx, None);
        }
    }

    /// The window docked as a panel at a side, if it's open and docked.
    pub(super) fn greaseweazle_panel(&mut self, ui: &mut Ui) {
        if self.gw.is_some() && !self.gw_prefs.dock.is_empty() {
            let ctx = ui.ctx().clone();
            self.greaseweazle_frame(&ctx, Some(ui));
        }
    }

    fn greaseweazle_frame(&mut self, ctx: &Context, panel: Option<&mut Ui>) {
        let Some(mut window) = self.gw.take() else { return };
        let before = self.gw_prefs.clone();
        // An install that's finished.
        if let Some(receiver) = &window.install
            && let Ok(result) = receiver.try_recv()
        {
            window.install = None;
            match result {
                Ok((program, version)) => {
                    window.note = crate::i18n::tf!("Greaseweazle {version} is installed: {}", program.display());
                    window.program = Some(program);
                    window.queue.push_back(Action::Info);
                }
                Err(problem) => window.note = problem,
            }
        }
        if let Some(receiver) = &window.latest
            && let Ok(result) = receiver.try_recv()
        {
            window.latest = None;
            match result {
                Ok(version) => window.latest_version = Some(version),
                Err(problem) => window.note = problem,
            }
        }
        match window.finished() {
            Some((Action::Identify(copy), ok, _)) => {
                if ok {
                    let (send, receive) = std::sync::mpsc::channel();
                    let repaint = ctx.clone();
                    std::thread::spawn(move || {
                        let guess = identify::identify(&copy);
                        let _ = std::fs::remove_file(&copy);
                        let _ = send.send(guess);
                        repaint.request_repaint();
                    });
                    window.looking = Some(receive);
                } else {
                    let _ = std::fs::remove_file(&copy);
                }
            }
            Some((Action::Read(path), true, text)) if path.is_file() => {
                let format = window.reading.as_ref().map(|p| p.format.clone()).unwrap_or_default();
                // An Amiga disk with tracks of its own was read as flux: it's made into the extended ADF here.
                let (path, made) = match window.to_extend.take().filter(|p| *p == path) {
                    Some(flux) => match gw::extend(&flux, window.reading.as_ref().filter(|p| p.curate).map(|p| curated_folder(p, false)).as_deref()) {
                        Ok((adf, said)) => (adf, Some(said)),
                        Err(problem) => (flux, Some(problem)),
                    },
                    None => (path, None),
                };
                let damaged = if made.is_some() { None } else { gw::after_read(&path, &text, &format) };
                window.keep_notes(&path);
                let (send, receive) = std::sync::mpsc::channel();
                let (repaint, image) = (ctx.clone(), path.clone());
                std::thread::spawn(move || {
                    let _ = send.send(identify::names_for(&image));
                    repaint.request_repaint();
                });
                window.summary = window.summary.take().map(|s| crate::i18n::tf!("{s} Saved as {}.", path.display()));
                if let Some(damaged) = damaged.or(made) {
                    window.summary = window.summary.take().map(|s| format!("{s} {damaged}"));
                }
                window.finding_names = Some((path, receive));
            }
            // What a read that was stopped leaves behind, if there's nothing in it.
            Some((Action::Read(path), false, _)) if std::fs::metadata(&path).is_ok_and(|m| m.len() == 0) => drop(std::fs::remove_file(&path)),
            _ => {}
        }
        if let Some(receiver) = &window.looking
            && let Some(looked) = answer(receiver, Err(String::new()))
        {
            window.looking = None;
            self.gw_identified(&mut window, looked);
        }
        if let Some((_, receiver)) = &window.finding_names
            && let Some(names) = answer(receiver, Vec::new())
            && let Some((image, _)) = window.finding_names.take()
        {
            let text = names.first().cloned().unwrap_or_else(|| image.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            window.naming = Some(Naming { image, text, names, fresh: true });
        }
        window.next(&self.gw_prefs);
        let front = self.front_image();
        let mut asked = None;
        let mut open = true;
        let prefs = &mut self.gw_prefs;
        let mut dock = prefs.dock.clone();
        let dialog = crate::fit::Dialog::new(crate::i18n::tr(TITLE)).resizable(true).default_width(640.0);
        crate::docking::show(ctx, panel, dialog, "greaseweazle-panel", crate::i18n::tr(TITLE), 440.0, &mut dock, &mut open, |ui| {
            asked = draw(ui, &mut window, prefs, front.as_deref());
        });
        prefs.dock = dock;
        if let Some(asked) = asked {
            self.gw_asked(&mut window, asked, front);
        }
        window.next(&self.gw_prefs);
        if window.running() || !window.queue.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if self.gw_prefs != before {
            self.save_settings_if_changed();
        }
        // It isn't closed on an image that's about to be given its name.
        if open || window.finding_names.is_some() {
            self.gw = Some(window);
        } else {
            if let Some(job) = &window.job {
                job.stop();
            }
            self.gw_name(&mut window);
        }
    }

    /// A disk has been looked at: what it is becomes the kind of disk chosen, and it's read if that's what was wanted.
    fn gw_identified(&mut self, window: &mut GwWindow, looked: Result<Guess, String>) {
        let then_read = std::mem::take(&mut window.then_read);
        window.summary = None;
        let guess = match looked {
            Ok(guess) => guess,
            Err(problem) => {
                window.guess = None;
                window.boot = None;
                window.summary = Some(crate::i18n::tf!("What was read couldn't be made sense of. {problem}"));
                return;
            }
        };
        window.guess = Some(guess.said);
        window.boot = guess.boot;
        window.extended = guess.extended;
        let mut prefs = self.gw_prefs.clone();
        if guess.format.is_empty() {
            prefs.kind = Kind::Scp;
        } else if prefs.format.is_empty() {
            prefs.kind = Kind::Sectors;
        }
        prefs.format = guess.format.to_string();
        if guess.double_step && prefs.tracks.trim().is_empty() {
            prefs.tracks = DOUBLE_STEP.to_string();
        } else if !guess.double_step && prefs.tracks.trim() == DOUBLE_STEP {
            prefs.tracks.clear();
        }
        if then_read {
            self.gw_read(window, prefs);
        } else if self.gw_prefs.work_out {
            window.identified = Some(prefs);
        } else {
            self.gw_prefs = prefs;
        }
    }

    /// Reads the disk into a file with a name for now, in the folder chosen.
    fn gw_read(&mut self, window: &mut GwWindow, prefs: gw::Prefs) {
        // A protected Amiga disk's sectors are read as flux, so the flux goes in the flux folder when curating.
        let extend = window.extended && prefs.kind == Kind::Sectors && prefs.format.starts_with("amiga.");
        let folder = curated_folder(&prefs, extend);
        if let Err(problem) = std::fs::create_dir_all(&folder) {
            window.summary = Some(crate::i18n::tf!("{} couldn't be made: {problem}", folder.display()));
            return;
        }
        let ending = if prefs.format.is_empty() { "scp" } else { prefs.kind.ending(&prefs.format) };
        // The sectors of an Amiga disk with tracks of its own are read as flux, to make the extended ADF from.
        let path = identify::free_path(&folder, &identify::for_now(), if extend { "scp" } else { ending });
        window.to_extend = extend.then(|| path.clone());
        window.extended = false;
        window.queue.push_back(Action::Read(path));
        window.reading = Some(prefs);
    }

    /// Gives the image that was read the name in the box, and opens it in the disk browser.
    fn gw_name(&mut self, window: &mut GwWindow) {
        let Some(naming) = window.naming.take() else { return };
        match identify::rename(&naming.image, &naming.text) {
            Ok(image) => {
                // Notes typed after the read are kept too; a cleared box never takes notes from the last disk away.
                window.keep_notes(&image);
                window.summary = Some(crate::i18n::tf!("Saved as {}.", image.display()));
                window.repair = crate::media::write::amiga_repair::plan(&image).map(|r| (image.clone(), r.preview(), false, r.boot_offer));
                self.open_path(&image);
            }
            Err(problem) => {
                window.summary = Some(problem);
                self.open_path(&naming.image);
            }
        }
    }

    fn gw_asked(&mut self, window: &mut GwWindow, asked: Asked, front: Option<PathBuf>) {
        match asked {
            Asked::Do(action) => {
                window.confirm = None;
                window.repair = None;
                // The last one read is given its name before anything else is begun.
                self.gw_name(window);
                let identified = window.identified.take().filter(|found| found.drive == self.gw_prefs.drive);
                if matches!(action, Action::Read(_)) && self.gw_prefs.work_out
                    && let Some(found) = identified
                {
                    return self.gw_read(window, found);
                }
                let action = match action {
                    Action::Read(_) if !self.gw_prefs.work_out => {
                        // A read that doesn't look first may be of another disk: what an earlier Identify said goes.
                        window.guess = None;
                        window.boot = None;
                        return self.gw_read(window, self.gw_prefs.clone());
                    }
                    Action::Read(_) | Action::Identify(_) => {
                        window.then_read = matches!(action, Action::Read(_));
                        window.guess = None;
                        window.boot = None;
                        // A file of its own each time, so no other look (another window's, or a test's) shares it.
                        static LOOKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                        let look = LOOKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        Action::Identify(std::env::temp_dir().join(format!("limoniter-disk-{}-{look}.scp", std::process::id())))
                    }
                    Action::Write(_) => Action::Write(PathBuf::from(window.write_from.trim())),
                    other => other,
                };
                window.queue.push_back(action);
            }
            Asked::Confirm(action) => {
                let action = match action {
                    Action::Write(_) => Action::Write(PathBuf::from(window.write_from.trim())),
                    other => other,
                };
                window.confirm = Some(action);
            }
            Asked::Stop => {
                if let Some(job) = &window.job {
                    job.stop();
                }
                window.queue.clear();
                window.then_read = false;
            }
            Asked::Install => {
                let (send, receive) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = send.send(gw::install());
                });
                window.install = Some(receive);
                window.note = crate::i18n::tr("Installing\u{2026} this can take a minute.").into();
            }
            Asked::CheckLatest => {
                let (send, receive) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = send.send(gw::latest_version());
                });
                window.latest = Some(receive);
            }
            Asked::Test => {
                window.program = gw::find(&self.gw_prefs);
                window.info = None;
                window.queue.push_back(Action::Info);
            }
            Asked::ChooseProgram => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose the gw program")).pick_file() {
                    self.gw_prefs.program = Some(path);
                    window.program = gw::find(&self.gw_prefs);
                    window.queue.push_back(Action::Info);
                }
            }
            Asked::ForgetProgram => {
                self.gw_prefs.program = None;
                window.program = gw::find(&self.gw_prefs);
                window.info = None;
            }
            Asked::ChooseFolder => {
                let chosen = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Where to save disk images")).set_directory(gw_folder(&self.gw_prefs)).pick_folder();
                if let Some(folder) = chosen {
                    self.gw_prefs.folder = folder.display().to_string();
                }
            }
            Asked::Name => self.gw_name(window),
            Asked::ChooseWriteFrom => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose the disk image to write")).pick_file() {
                    window.write_from = path.display().to_string();
                }
            }
            Asked::RepairAsk => {
                if let Some((_, _, asking, _)) = &mut window.repair {
                    *asking = !*asking;
                }
            }
            Asked::RepairBoot => {
                if let Some((_, _, _, Some(ticked))) = &mut window.repair {
                    *ticked = !*ticked;
                }
            }
            Asked::Repair => {
                if let Some((image, _, _, boot)) = window.repair.take() {
                    match crate::media::write::amiga_repair::save(&image, boot) {
                        Ok((copy, report, _)) => {
                            window.summary = Some(crate::i18n::tf!("Repaired copy saved as {}; the files to replace are listed in {}.", copy.display(), report.display()));
                            self.open_path(&copy);
                        }
                        Err(problem) => window.summary = Some(problem),
                    }
                }
            }
            Asked::UseFront => window.write_from = front.map(|p| p.display().to_string()).unwrap_or_default(),
        }
    }
}

/// What `gw` is told of a 40-track disk in an 80-track drive.
const DOUBLE_STEP: &str = "step=2";

/// What a thread has sent, or `lost` if it ended without sending anything.
fn answer<T>(receiver: &Receiver<T>, lost: T) -> Option<T> {
    match receiver.try_recv() {
        Ok(answer) => Some(answer),
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(lost),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
    }
}

/// Where images are saved.
fn gw_folder(prefs: &gw::Prefs) -> PathBuf {
    if prefs.folder.trim().is_empty() { identify::usual_folder() } else { PathBuf::from(prefs.folder.trim()) }
}

/// Where an image is written: the output folder, or with curating on, the machine's and type's folder in it.
/// `flux` is for a read that's kept as flux whatever the kind chosen.
fn curated_folder(prefs: &gw::Prefs, flux: bool) -> PathBuf {
    // The archive folder from Settings, if there is one, is where curated files go; otherwise Save in.
    let root = if prefs.curate && !prefs.archive.trim().is_empty() { PathBuf::from(prefs.archive.trim()) } else { gw_folder(prefs) };
    if prefs.curate { root.join(gw::curated_under(&prefs.format, prefs.kind, flux)) } else { root }
}

/// The kind of disk: the short list by name, and every format `gw` has under More. One that's to be read can be
/// worked out from the disk.
fn disk_choice(ui: &mut Ui, window: &mut GwWindow, prefs: &mut gw::Prefs, id: &str, reading: bool, width: f32) {
    let working_out = reading && prefs.work_out;
    let name = if working_out { crate::i18n::tr("Work it out for me").to_string() } else { gw::COMMON.iter().find(|d| d.format == prefs.format).map(|d| crate::i18n::tr(d.name).to_string()).unwrap_or_else(|| prefs.format.clone()) };
    let combo = egui::ComboBox::from_id_salt(id).selected_text(name).width(width).show_ui(ui, |ui| {
        if reading && ui.selectable_label(working_out, crate::i18n::tr("Work it out for me")).clicked() {
            prefs.work_out = true;
            window.more = false;
        }
        for disk in gw::COMMON {
            if ui.selectable_label(!working_out && prefs.format == disk.format, crate::i18n::tr(disk.name)).clicked() {
                prefs.work_out &= !reading;
                prefs.format = disk.format.to_string();
                prefs.kind = if disk.format.is_empty() { Kind::Scp } else { Kind::Sectors };
                window.more = false;
            }
        }
        ui.separator();
        if ui.selectable_label(window.more, crate::i18n::tr("More formats\u{2026}")).clicked() {
            window.more = true;
        }
    });
    note_field(ui, "kind", combo.response.rect);
    if window.more {
        ui.add(egui::TextEdit::singleline(&mut window.filter).hint_text(crate::i18n::tr("Type part of its name: amiga, ibm, 1541")).desired_width(width));
        let wanted = window.filter.trim().to_ascii_lowercase();
        egui::ScrollArea::vertical().id_salt(format!("{id}-more")).max_height(120.0).show(ui, |ui| {
            ui.set_min_width(width);
            for format in gw::all_formats().into_iter().filter(|f| wanted.is_empty() || f.contains(&wanted)) {
                if ui.selectable_label(!working_out && prefs.format == format, format).clicked() {
                    prefs.work_out &= !reading;
                    // From raw flux to a format: the sectors are the usual thing to save.
                    if prefs.format.is_empty() {
                        prefs.kind = Kind::Sectors;
                    }
                    prefs.format = format.to_string();
                }
            }
        });
    }
}

fn draw(ui: &mut Ui, window: &mut GwWindow, prefs: &mut gw::Prefs, front: Option<&Path>) -> Option<Asked> {
    let mut asked = None;
    ui.horizontal(|ui| {
        for tab in Tab::ALL {
            if ui.selectable_label(window.tab == tab, crate::i18n::tr(tab.label())).clicked() {
                window.tab = tab;
                window.confirm = None;
            }
        }
    });
    ui.separator();
    // No gw: what's needed is the setting up, whatever the tab.
    if window.program.is_none() && window.tab != Tab::Setup {
        ui.label(crate::i18n::tr("Greaseweazle's gw program isn't installed. Set up Greaseweazle installs it."));
        if ui.button(crate::i18n::tr("Set up Greaseweazle\u{2026}")).clicked() {
            window.tab = Tab::Setup;
        }
        return asked;
    }
    let running = window.running();
    match window.tab {
        Tab::Setup => asked = draw_setup(ui, window, prefs),
        Tab::Read => asked = draw_read(ui, window, prefs, running),
        Tab::Write => asked = draw_write(ui, window, prefs, front, running),
        Tab::Tools => asked = draw_tools(ui, window, running),
    }
    if let Some(confirm) = window.confirm.clone() {
        ui.add_space(6.0);
        ui.group(|ui| {
            let drive = prefs.drive.clone();
            let (warning, go) = match &confirm {
                Action::Write(_) => (crate::i18n::tf!("Everything on the disk in drive {drive} will be replaced by this image. It can't be undone."), crate::i18n::tr("Write the disk")),
                Action::Erase => (crate::i18n::tf!("Everything on the disk in drive {drive} will be erased. It can't be undone."), crate::i18n::tr("Erase the disk")),
                _ => (crate::i18n::tf!("Put a head-cleaning disk in drive {drive} first: the heads are moved across it a few times, and a disk with data on it would be scratched."), crate::i18n::tr("Clean the heads")),
            };
            ui.colored_label(theme::rainbow_mistake(), warning);
            ui.horizontal(|ui| {
                if ui.add_enabled(!running, egui::Button::new(go)).clicked() {
                    asked = Some(Asked::Do(confirm.clone()));
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    window.confirm = None;
                }
            });
        });
    }
    // The progress, what was said, and how it ended.
    let text = window.job.as_ref().map_or_else(|| window.output.clone(), Job::text);
    let progress: Progress = gw::progress(&text);
    if let Some(job) = &window.job {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spinner();
            if matches!(job.action, Action::Read(_) | Action::Identify(_) | Action::Write(_) | Action::Erase) {
                let shown = match progress.fraction() {
                    Some(f) => egui::ProgressBar::new(f).desired_width(300.0).text(crate::i18n::tf!("{} of {} tracks ({})", progress.done, progress.total, progress.current)),
                    None => egui::ProgressBar::new(0.0).desired_width(300.0).animate(true),
                };
                ui.add(shown);
            }
            if ui.button(crate::i18n::tr("Stop")).clicked() {
                asked = Some(Asked::Stop);
            }
        });
    }
    if progress.retries > 0 || !progress.bad.is_empty() {
        let (retries, bad) = (progress.retries, progress.bad.len());
        ui.label(RichText::new(crate::i18n::tf!("{retries} read(s) retried; {bad} track(s) with sectors missing")).color(if bad > 0 { theme::rainbow_mistake() } else { theme::text_dim() }));
        for line in &progress.bad {
            ui.label(RichText::new(line).monospace().color(theme::rainbow_mistake()));
        }
    }
    if let Some(summary) = &window.summary {
        ui.add_space(4.0);
        ui.label(RichText::new(summary).strong());
    }
    if let Some((_, preview, asking, boot)) = &window.repair {
        if ui.selectable_label(*asking, crate::i18n::tr("Repair a copy\u{2026}")).on_hover_text(crate::i18n::tr("Make a copy of the disk just read with the damaged files taken off and the bad blocks replaced by clean formatted ones, so the missing files can be put back from another source")).clicked() {
            asked = Some(Asked::RepairAsk);
        }
        if *asking {
            ui.label(preview);
            if let Some(ticked) = boot {
                let mut ticked = *ticked;
                if ui.checkbox(&mut ticked, crate::i18n::tr("Install a standard bootable boot block")).clicked() {
                    asked = Some(Asked::RepairBoot);
                }
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Save the repaired copy")).clicked() {
                    asked = Some(Asked::Repair);
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    asked = Some(Asked::RepairAsk);
                }
            });
        }
    }
    if !text.is_empty() {
        egui::ScrollArea::vertical().id_salt("gw-output").max_height(170.0).stick_to_bottom(true).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(gw::shown(&text)).monospace()).wrap());
        });
    }
    asked
}

fn drive_choice(ui: &mut Ui, prefs: &mut gw::Prefs) {
    egui::ComboBox::from_id_salt("gw-drive").selected_text(prefs.drive.clone()).width(60.0).show_ui(ui, |ui| {
        for drive in gw::DRIVES {
            ui.selectable_value(&mut prefs.drive, drive.to_string(), drive);
        }
    });
}

fn draw_setup(ui: &mut Ui, window: &mut GwWindow, prefs: &mut gw::Prefs) -> Option<Asked> {
    let mut asked = None;
    let installing = window.install.is_some();
    ui.label(crate::i18n::tr("Greaseweazle is a USB floppy disk controller (keirf's, on GitHub). Limoniter drives it through its own gw program."));
    ui.hyperlink_to(gw::HOME, gw::HOME);
    ui.add_space(4.0);
    let tool = window.info.as_ref().and_then(|i| i.tool.clone());
    match &window.program {
        Some(program) => {
            let version = tool.clone().map(|v| crate::i18n::tf!(" (version {v})")).unwrap_or_default();
            ui.label(crate::i18n::tf!("gw is found: {}{version}", program.display()));
        }
        None => {
            ui.label(RichText::new(crate::i18n::tr("gw isn't installed.")).strong());
            if cfg!(windows) {
                ui.label(crate::i18n::tr("Install downloads the latest release (a zip with gw.exe in it) from GitHub into Limoniter's own folder."));
            } else {
                ui.label(crate::i18n::tr("Install makes a Python environment of Limoniter's own and installs the tools into it from GitHub, as Greaseweazle's README says. It needs Python 3 and Git (and, to build one of its parts, a C compiler); if they're missing, it says so."));
            }
        }
    }
    if let (Some(latest), Some(tool)) = (&window.latest_version, &tool) {
        if gw::is_newer(latest, tool) {
            ui.label(crate::i18n::tf!("A newer version is out: {latest}."));
        } else {
            ui.label(crate::i18n::tf!("{latest} is the newest version, so this one is up to date."));
        }
    } else if let Some(latest) = &window.latest_version {
        ui.label(crate::i18n::tf!("The newest version is {latest}."));
    }
    let own = window.program.as_deref().is_some_and(gw::is_own);
    ui.horizontal_wrapped(|ui| {
        let label = if own { crate::i18n::tr("Update") } else { crate::i18n::tr("Install") };
        if (window.program.is_none() || own) && ui.add_enabled(!installing && !window.running(), egui::Button::new(label)).clicked() {
            asked = Some(Asked::Install);
        }
        if ui.add_enabled(window.latest.is_none(), egui::Button::new(crate::i18n::tr("Look for a newer version"))).clicked() {
            asked = Some(Asked::CheckLatest);
        }
        if ui.button(crate::i18n::tr("Choose gw\u{2026}")).clicked() {
            asked = Some(Asked::ChooseProgram);
        }
        if prefs.program.is_some() && ui.button(crate::i18n::tr("Forget the one chosen")).clicked() {
            asked = Some(Asked::ForgetProgram);
        }
        if installing {
            ui.spinner();
        }
    });
    if window.program.is_some() && !own && !installing {
        ui.label(RichText::new(crate::i18n::tr("This gw was installed outside Limoniter: update it the way it was installed.")).color(theme::text_faint()));
    }
    if !window.note.is_empty() {
        ui.add(egui::Label::new(window.note.clone()).wrap());
    }
    ui.separator();
    egui::Grid::new("gw-setup").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Drive"));
        drive_choice(ui, prefs);
        ui.end_row();
        ui.label(crate::i18n::tr("Port"));
        ui.add(egui::TextEdit::singleline(&mut prefs.port).hint_text(crate::i18n::tr("Empty: gw looks for it (COM3, /dev/ttyACM0)")).desired_width(260.0));
        ui.end_row();
    });
    ui.label(RichText::new(crate::i18n::tr("The drive is A or B for a PC cable, 0 to 3 for a Shugart one.")).color(theme::text_faint()));
    ui.horizontal(|ui| {
        if ui.add_enabled(window.program.is_some() && !window.running(), egui::Button::new(crate::i18n::tr("Test the connection"))).clicked() {
            asked = Some(Asked::Test);
        }
        if let Some(info) = &window.info {
            ui.label(info.describe());
        }
    });
    if let Some(newer) = window.info.as_ref().and_then(|i| i.newer_firmware.clone()) {
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tf!("Firmware {newer} is available."));
            if ui.add_enabled(!window.running(), egui::Button::new(crate::i18n::tr("Update the firmware"))).clicked() {
                asked = Some(Asked::Do(Action::Update));
            }
        });
        ui.label(RichText::new(crate::i18n::tr("Older Greaseweazles need their update jumper fitted first: gw's words below say.")).color(theme::text_faint()));
    }
    asked
}

/// The width of the fields in a form (Kind of disk, Tracks, Save in, all alike), and the room the field column has:
/// 300 points where there's room, less when the window is docked narrow, but never under 140.
fn field_width(ui: &Ui, labels: &[&str]) -> (f32, f32) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let label = labels.iter().map(|l| ui.fonts_mut(|f| f.layout_no_wrap(crate::i18n::tr(l).to_string(), font.clone(), egui::Color32::WHITE).size().x)).fold(0.0, f32::max);
    let room = ui.available_width() - label - 10.0 - ui.spacing().item_spacing.x;
    (room.clamp(140.0, 300.0), room)
}

/// How wide Choose... and Curate are side by side.
fn choose_and_curate_width(ui: &Ui) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(crate::i18n::tr(s).to_string(), font.clone(), egui::Color32::WHITE).size().x);
    let spacing = ui.spacing();
    text("Choose\u{2026}") + 2.0 * spacing.button_padding.x + spacing.item_spacing.x + spacing.icon_width + spacing.icon_spacing + text("Curate") + spacing.item_spacing.x
}

/// For the tests: how wide a field of the form was drawn.
fn note_field(ui: &Ui, name: &str, rect: egui::Rect) {
    if cfg!(test) {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(("gw-field", name)), rect));
    }
}

fn draw_read(ui: &mut Ui, window: &mut GwWindow, prefs: &mut gw::Prefs, running: bool) -> Option<Asked> {
    let mut asked = None;
    let (field, room) = field_width(ui, &["Drive", "Kind of disk", "Save as", "Tracks", "Revolutions", "Save in"]);
    egui::Grid::new("gw-read").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Drive"));
        drive_choice(ui, prefs);
        ui.end_row();
        ui.label(crate::i18n::tr("Kind of disk"));
        ui.vertical(|ui| disk_choice(ui, window, prefs, "gw-read-disk", true, field));
        ui.end_row();
        ui.label(crate::i18n::tr("Save as"));
        ui.vertical(|ui| {
            let raw = prefs.format.is_empty() && !prefs.work_out;
            if raw {
                prefs.kind = Kind::Scp;
            }
            for kind in Kind::ALL {
                ui.add_enabled_ui(!raw || kind == Kind::Scp, |ui| {
                    ui.radio_value(&mut prefs.kind, kind, crate::i18n::tr(kind.label()));
                });
            }
        });
        ui.end_row();
        ui.label(crate::i18n::tr("Tracks"));
        let tracks = ui.add(egui::TextEdit::singleline(&mut prefs.tracks).hint_text(crate::i18n::tr("All the disk has, such as c=0-79:h=0-1")).desired_width(field));
        note_field(ui, "tracks", tracks.rect);
        ui.end_row();
        ui.label(crate::i18n::tr("Revolutions"));
        ui.add(egui::TextEdit::singleline(&mut prefs.revs).hint_text(crate::i18n::tr("Empty: gw chooses (more for flux)")).desired_width(120.0));
        ui.end_row();
        ui.label(crate::i18n::tr("Save in"));
        // Choose and Curate sit beside the folder when there's room, and go onto the next line when docked narrow.
        let beside = room >= field + 10.0 + choose_and_curate_width(ui);
        let usual = identify::usual_folder().display().to_string();
        let mut buttons = |ui: &mut Ui| {
            if ui.button(crate::i18n::tr("Choose\u{2026}")).clicked() {
                asked = Some(Asked::ChooseFolder);
            }
            ui.checkbox(&mut prefs.curate, crate::i18n::tr("Curate")).on_hover_text(crate::i18n::tr("Sorts what's saved into folders inside this one (or inside the curated archive folder in Settings, Opening, if you've set one): by machine, then by kind of file, with the machine's folder first, such as amiga then adf, amiga then flux, or pc then img. Raw flux of a disk that isn't known goes in unknown, then flux. The folders are made as needed."));
        };
        let mut folder = std::mem::take(&mut prefs.folder);
        if beside {
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut folder).hint_text(usual.clone()).desired_width(field));
                note_field(ui, "folder", edit.rect);
                buttons(ui);
            });
        } else {
            ui.vertical(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut folder).hint_text(usual.clone()).desired_width(field));
                note_field(ui, "folder", edit.rect);
                ui.horizontal(|ui| buttons(ui));
            });
        }
        prefs.folder = folder;
        ui.end_row();
        if prefs.curate {
            ui.label("");
            let there = curated_folder(prefs, false).display().to_string();
            ui.label(if prefs.work_out { crate::i18n::tf!("Goes in {there}, or the folders for the disk found") } else { crate::i18n::tf!("Goes in {there}") });
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    draw_notes(ui, window);
    ui.horizontal(|ui| {
        if ui.add_enabled(!running, egui::Button::new(crate::i18n::tr("Read the disk"))).clicked() {
            asked = Some(Asked::Do(Action::Read(PathBuf::new())));
        }
        if ui.add_enabled(!running, egui::Button::new(crate::i18n::tr("Identify this disk"))).on_hover_text(crate::i18n::tr("Reads a few tracks, and says what kind of disk it is")).clicked() {
            asked = Some(Asked::Do(Action::Identify(PathBuf::new())));
        }
        if window.looking.is_some() || window.finding_names.is_some() {
            ui.spinner();
        }
    });
    if let Some(guess) = &window.guess {
        ui.add(egui::Label::new(RichText::new(crate::i18n::tf!("This disk: {guess}")).strong()).wrap());
        if let Some(boot) = &window.boot {
            let colour = if boot.is_virus() { theme::problem_mark() } else { theme::text_dim() };
            ui.add(egui::Label::new(RichText::new(boot.line()).color(colour)).wrap());
        }
    }
    if let Some(naming) = &mut window.naming {
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Name this disk")).strong());
            ui.horizontal(|ui| {
                let id = ui.make_persistent_id("gw-name");
                let edit = ui.add(egui::TextEdit::singleline(&mut naming.text).id(id).desired_width(300.0));
                if std::mem::take(&mut naming.fresh) {
                    edit.request_focus();
                    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(naming.text.chars().count()))));
                    state.store(ui.ctx(), id);
                }
                let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(crate::i18n::tr("Save")).clicked() || entered {
                    asked = Some(Asked::Name);
                }
            });
            if naming.names.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Also on the disk:")).color(theme::text_faint()));
                    for name in &naming.names {
                        if *name != naming.text && ui.small_button(name).clicked() {
                            naming.text.clone_from(name);
                        }
                    }
                });
            }
            ui.label(RichText::new(crate::i18n::tr("It's already saved. If another disk is read first, it keeps the name above.")).color(theme::text_faint()));
        });
    }
    asked
}

/// The serial number and notes for the disk, kept beside the image it's saved as and left in the boxes for the next
/// disk until cleared.
fn draw_notes(ui: &mut Ui, window: &mut GwWindow) {
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Serial number"));
        ui.add(egui::TextEdit::singleline(&mut window.serial).desired_width(160.0));
        if (!window.serial.is_empty() || !window.notes.is_empty()) && ui.link(crate::i18n::tr("Clear")).on_hover_text(crate::i18n::tr("Empties both boxes, for a disk that isn't like the last")).clicked() {
            window.serial.clear();
            window.notes.clear();
        }
    });
    ui.add(egui::TextEdit::multiline(&mut window.notes).id_salt("gw-notes").desired_rows(2).desired_width(f32::INFINITY).hint_text(crate::i18n::tr("Notes kept beside the image; they stay here for the next disk until cleared")));
    ui.add_space(2.0);
}

fn draw_write(ui: &mut Ui, window: &mut GwWindow, prefs: &mut gw::Prefs, front: Option<&Path>, running: bool) -> Option<Asked> {
    let mut asked = None;
    let (field, _) = field_width(ui, &["Drive", "Image to write", "Kind of disk", "Tracks", "Check it"]);
    egui::Grid::new("gw-write").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Drive"));
        drive_choice(ui, prefs);
        ui.end_row();
        ui.label(crate::i18n::tr("Image to write"));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut window.write_from).desired_width(field));
            if ui.button(crate::i18n::tr("Choose\u{2026}")).clicked() {
                asked = Some(Asked::ChooseWriteFrom);
            }
        });
        ui.end_row();
        ui.label("");
        match front {
            Some(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if ui.button(crate::i18n::tf!("Use the open file: {name}")).clicked() {
                    asked = Some(Asked::UseFront);
                }
            }
            None => {
                ui.label(RichText::new(crate::i18n::tr("The open image would be offered here.")).color(theme::text_faint()));
            }
        }
        ui.end_row();
        ui.label(crate::i18n::tr("Kind of disk"));
        ui.vertical(|ui| disk_choice(ui, window, prefs, "gw-write-disk", false, field));
        ui.end_row();
        ui.label(crate::i18n::tr("Tracks"));
        ui.add(egui::TextEdit::singleline(&mut prefs.tracks).hint_text(crate::i18n::tr("All the image has, such as c=0-79:h=0-1")).desired_width(field));
        ui.end_row();
        ui.label(crate::i18n::tr("Check it"));
        ui.checkbox(&mut prefs.verify, crate::i18n::tr("Read each track back after writing it")).on_hover_text(crate::i18n::tr("Takes a little longer; a track that fails is written again"));
        ui.end_row();
    });
    ui.colored_label(theme::rainbow_mistake(), crate::i18n::tr("Writing replaces everything on the disk."));
    let ready = !running && !window.write_from.trim().is_empty() && window.confirm.is_none();
    if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Write the disk\u{2026}"))).clicked() {
        asked = Some(Asked::Confirm(Action::Write(PathBuf::new())));
    }
    asked
}

fn draw_tools(ui: &mut Ui, window: &mut GwWindow, running: bool) -> Option<Asked> {
    let mut asked = None;
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!running, egui::Button::new(crate::i18n::tr("Drive info"))).clicked() {
            asked = Some(Asked::Do(Action::Info));
        }
        if ui.add_enabled(!running, egui::Button::new(crate::i18n::tr("Measure the drive's speed"))).on_hover_text(crate::i18n::tr("Needs a disk in the drive: a good drive turns at 300 rpm (360 for some)")).clicked() {
            asked = Some(Asked::Do(Action::Rpm));
        }
        if ui.add_enabled(!running, egui::Button::new(crate::i18n::tr("Clean the heads\u{2026}"))).clicked() {
            asked = Some(Asked::Confirm(Action::Clean));
        }
        if ui.add_enabled(!running, egui::Button::new(crate::i18n::tr("Erase a disk\u{2026}"))).clicked() {
            asked = Some(Asked::Confirm(Action::Erase));
        }
    });
    if let Some(info) = &window.info {
        ui.label(info.describe());
    }
    asked
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::tests::{app_with, draw};
    use super::*;

    #[test]
    fn the_read_forms_fields_are_one_width_and_choose_folds_under_when_narrow() {
        // Wide, as a floating window; then narrow, as when docked at a side.
        for (width, folded) in [(700.0, false), (330.0, true)] {
            let ctx = egui::Context::default();
            let mut prefs = gw::Prefs { curate: true, ..gw::Prefs::default() };
            let mut window = GwWindow::new(&prefs, Tab::Read);
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 900.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                draw_read(ui, &mut window, &mut prefs, false);
            });
            out.textures_delta.clear();
            let rect = |name: &str| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(("gw-field", name)))).unwrap_or_else(|| panic!("{name} drawn"));
            let (kind, tracks, folder) = (rect("kind"), rect("tracks"), rect("folder"));
            assert!((kind.width() - tracks.width()).abs() < 1.0 && (tracks.width() - folder.width()).abs() < 1.0, "at {width}: {} {} {}", kind.width(), tracks.width(), folder.width());
            assert!(folder.right() <= width, "the folder fits at {width}");
            assert_eq!(folded, width < 500.0);
        }
    }
    use crate::greaseweazle::tests::fake_gw;
    use crate::media::write::Blank;

    #[test]
    fn docked_it_is_drawn_as_a_panel_and_remembered() {
        let (mut app, ctx) = app_with("");
        app.gw_prefs.dock = "right".into();
        app.open_greaseweazle(Tab::Read, None);
        let mut prefs = gw::Prefs::default();
        for line in app.gw_prefs.to_settings().lines() {
            let (name, value) = line.split_once('=').unwrap();
            prefs.read_setting(name, value);
        }
        assert_eq!(prefs.dock, "right");
        let panel = |app: &mut Limoniter| {
            let mut rect = None;
            for _ in 0..3 {
                ctx.run_ui(super::super::tests::input(Vec::new()), |ui| {
                    app.draw_frame(ui);
                    rect = egui::containers::panel::PanelState::load(ui.ctx(), ui.scope_id().with_salt(egui::IdSalt::new("greaseweazle-panel"))).map(|s| s.outer_rect);
                })
                .textures_delta
                .clear();
            }
            rect
        };
        let rect = panel(&mut app).expect("docked as a panel");
        assert!(rect.max.x > 1000.0, "at the right: {rect:?}");
        assert!(app.gw.is_some(), "still open");
        // Floating again: a window, not a panel, and closing it ends it.
        app.gw_prefs.dock.clear();
        let fresh = egui::Context::default();
        let mut rect = None;
        fresh.run_ui(super::super::tests::input(Vec::new()), |ui| {
            app.draw_frame(ui);
            rect = egui::containers::panel::PanelState::load(ui.ctx(), ui.scope_id().with_salt(egui::IdSalt::new("greaseweazle-panel")));
        })
        .textures_delta
        .clear();
        assert!(rect.is_none() && app.gw.is_some());
    }

    #[test]
    fn the_other_tool_windows_dock_too_and_where_is_kept() {
        let (mut app, ctx) = app_with("");
        app.open_serial_terminal();
        app.open_eprom();
        let ids = ["serial-panel", "eprom-panel"];
        app.panels.docked.insert(ids[0].into(), "left".into());
        app.panels.docked.insert(ids[1].into(), "right".into());
        let mut found = Vec::new();
        for _ in 0..3 {
            ctx.run_ui(super::super::tests::input(Vec::new()), |ui| {
                app.draw_frame(ui);
                found = ids.iter().map(|id| egui::containers::panel::PanelState::load(ui.ctx(), ui.scope_id().with_salt(egui::IdSalt::new(id))).map(|s| s.outer_rect)).collect();
            })
            .textures_delta
            .clear();
        }
        let (left, right) = (found[0].expect("the serial monitor docked"), found[1].expect("the EPROM programmer docked"));
        assert!(left.max.x < right.min.x, "{left:?} {right:?}");
        assert!(app.serial.is_some() && app.eprom.is_some());
        let mut panels = crate::panels::Panels::default();
        panels.read_settings(&app.panels.to_settings());
        assert_eq!((panels.dock_of("serial-panel"), panels.dock_of("eprom-panel"), panels.dock_of("tape-reader-panel")), ("left".into(), "right".into(), String::new()));
        assert!(panels.set_dock("eprom-panel", String::new()) && !panels.set_dock("eprom-panel", String::new()));
    }

    fn settle(app: &mut Limoniter, ctx: &Context) {
        let began = std::time::Instant::now();
        loop {
            draw(app, ctx, Vec::new());
            let window = app.gw.as_ref().unwrap();
            if !window.running() && window.queue.is_empty() {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(30), "gw never finished");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-gw-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_read_runs_follows_gw_and_opens_the_image() {
        let dir = temp("read");
        let image = dir.join("blank.adf");
        std::fs::write(&image, Blank::AmigaDd.make("LETTERS")).unwrap();
        let gw = fake_gw(&dir.join("bin"), "badsector", Some(&image));
        let (mut app, ctx) = app_with("");
        app.gw_prefs.program = Some(gw.clone());
        app.gw_prefs.format = "amiga.amigados".into();
        app.open_greaseweazle(Tab::Read, None);
        settle(&mut app, &ctx);
        // On opening: gw asked who's there.
        assert_eq!(app.gw.as_ref().unwrap().info.as_ref().unwrap().model.as_deref(), Some("Greaseweazle F7 Lightning"));
        // Read, as the kind of disk that was chosen.
        app.gw_prefs.work_out = false;
        app.gw_prefs.folder = dir.join("read").display().to_string();
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        settle(&mut app, &ctx);
        let said = app.gw.as_ref().unwrap().summary.clone().unwrap();
        assert!(said.contains("Found 43 sectors of 44"), "{said}");
        assert!(said.contains("couldn't be read"), "{said}");
        // The map's one missing sector is kept beside the image, and said: on a blank disk it's in free space.
        assert!(said.contains("1 sector missing: no file is damaged."), "{said}");
        // It's there already, and the box has a name for it from the disk's label.
        let naming = app.gw.as_ref().unwrap().naming.as_ref().unwrap();
        let (adf, read_as) = (dir.join("read/My game.adf"), naming.image.clone());
        assert_eq!(naming.text, "LETTERS");
        assert_eq!(std::fs::read(&read_as).unwrap().len(), 901120);
        app.gw.as_mut().unwrap().naming.as_mut().unwrap().text = "My game".into();
        ask(&mut app, Asked::Name);
        assert!(adf.is_file() && !read_as.exists());
        // The list of missing sectors went with it: track 1 side 0 sector 3 is block 25.
        let side = std::fs::read_to_string(crate::media::damage::side_file(&adf)).unwrap();
        assert!(side.contains(&format!("track 1 side 0 sector 3: {}+512", 25 * 512)), "{side}");
        // It opened in the disk browser, saying so.
        let browser = app.docs[app.active].browser.as_ref().expect("the image should open in the disk browser");
        assert!(browser.view().sections[0].rows.iter().any(|(_, said)| said.starts_with("1 sector missing")), "{:?}", browser.view().sections);
        let log = std::fs::read_to_string(dir.join("bin/log")).unwrap();
        assert!(log.contains(&format!("read --drive A --format amiga.amigados {}", read_as.display())), "{log}");
        // A repaired copy is offered in the window too, and made.
        assert!(app.gw.as_ref().unwrap().repair.is_some());
        ask(&mut app, Asked::Repair);
        assert!(dir.join("read/My game (repaired).adf").is_file() && dir.join("read/My game (repaired).txt").is_file());
        assert!(app.gw.as_ref().unwrap().summary.as_deref().unwrap().contains("Repaired copy saved"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_serial_number_and_notes_are_kept_beside_each_image_read_until_cleared() {
        let dir = temp("notes");
        let image = dir.join("blank.adf");
        std::fs::write(&image, Blank::AmigaDd.make("LETTERS")).unwrap();
        let gw = fake_gw(&dir.join("bin"), "good", Some(&image));
        let (mut app, ctx) = app_with("");
        app.gw_prefs.program = Some(gw);
        app.gw_prefs.format = "amiga.amigados".into();
        app.gw_prefs.work_out = false;
        app.gw_prefs.folder = dir.join("read").display().to_string();
        app.open_greaseweazle(Tab::Read, None);
        settle(&mut app, &ctx);
        let window = app.gw.as_mut().unwrap();
        window.serial = "AB-1234".into();
        window.notes = "From the attic box.".into();
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        settle(&mut app, &ctx);
        // The notes are beside the image as soon as it's saved, serial first, and follow it when it's named.
        let first = app.gw.as_ref().unwrap().naming.as_ref().unwrap().image.clone();
        assert_eq!(std::fs::read_to_string(crate::disk_notes::side_file(&first)).unwrap(), "Serial: AB-1234\nFrom the attic box.\n");
        app.gw.as_mut().unwrap().naming.as_mut().unwrap().text = "Attic one".into();
        ask(&mut app, Asked::Name);
        let named = dir.join("read/Attic one.adf");
        assert!(named.is_file() && !crate::disk_notes::side_file(&first).exists());
        assert_eq!(crate::disk_notes::read(&named).unwrap(), "Serial: AB-1234\nFrom the attic box.");
        // They stay in the boxes for the next disk of the batch, which gets them too.
        assert_eq!(app.gw.as_ref().unwrap().serial, "AB-1234");
        app.gw.as_mut().unwrap().serial = "AB-1235".into();
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        settle(&mut app, &ctx);
        let second = app.gw.as_ref().unwrap().naming.as_ref().unwrap().image.clone();
        assert_eq!(crate::disk_notes::read(&second).unwrap(), "Serial: AB-1235\nFrom the attic box.");
        // With the boxes cleared, a disk has no notes file, and naming it doesn't take the last disk's notes away.
        let window = app.gw.as_mut().unwrap();
        window.serial.clear();
        window.notes.clear();
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        settle(&mut app, &ctx);
        let third = app.gw.as_ref().unwrap().naming.as_ref().unwrap().image.clone();
        assert!(!crate::disk_notes::side_file(&third).exists());
        assert!(crate::disk_notes::read(&named).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ask(app: &mut Limoniter, asked: Asked) {
        let mut window = app.gw.take().unwrap();
        app.gw_asked(&mut window, asked, None);
        app.gw = Some(window);
    }

    #[test]
    fn curating_sorts_images_into_machine_and_type_folders() {
        let dir = temp("curate");
        let image = dir.join("blank.adf");
        let adf = Blank::AmigaDd.make("LETTERS");
        std::fs::write(&image, &adf).unwrap();
        let gw = fake_gw(&dir.join("bin"), "good", Some(&image));
        let (mut app, ctx) = app_with("");
        let root = dir.join("read");
        app.gw_prefs = gw::Prefs { program: Some(gw), folder: root.display().to_string(), curate: true, work_out: false, format: "amiga.amigados".into(), ..gw::Prefs::default() };
        app.open_greaseweazle(Tab::Read, None);
        settle(&mut app, &ctx);
        // What an earlier Identify said of another disk is gone once a plain read begins.
        app.gw.as_mut().unwrap().guess = Some("Atari ST, named \u{201C}Old disk\u{201D}".into());
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        assert!(app.gw.as_ref().unwrap().guess.is_none() && app.gw.as_ref().unwrap().boot.is_none());
        settle(&mut app, &ctx);
        let made = app.gw.as_ref().unwrap().naming.as_ref().unwrap().image.clone();
        assert_eq!(made.parent().unwrap(), root.join("amiga").join("adf"));
        assert!(made.is_file());
        // Raw flux of a disk nobody knows goes under unknown.
        assert_eq!(curated_folder(&gw::Prefs { curate: true, format: String::new(), kind: Kind::Scp, folder: root.display().to_string(), ..gw::Prefs::default() }, false), root.join("unknown").join("flux"));
        // And the folder is the plain one with curating off.
        assert_eq!(curated_folder(&gw::Prefs { curate: false, folder: root.display().to_string(), ..gw::Prefs::default() }, false), root);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_protected_amiga_disk_is_read_as_flux_into_an_extended_adf() {
        let dir = temp("extended");
        let image = dir.join("game.adf");
        let adf = Blank::AmigaDd.make("GAME");
        std::fs::write(&image, &adf).unwrap();
        std::fs::write(dir.join("game.scp"), crate::media::flux::made::amiga_protected(&adf)).unwrap();
        let gw = fake_gw(&dir.join("bin"), "good", Some(&image));
        let (mut app, ctx) = app_with("");
        app.gw_prefs = gw::Prefs { program: Some(gw), folder: dir.join("read").display().to_string(), ..gw::Prefs::default() };
        app.open_greaseweazle(Tab::Read, None);
        settle(&mut app, &ctx);
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        settle(&mut app, &ctx);
        let window = app.gw.as_ref().unwrap();
        assert!(window.guess.as_deref().unwrap().contains("extended ADF"), "{:?}", window.guess);
        let said = window.summary.clone().unwrap();
        assert!(said.contains("made into an extended ADF"), "{said}");
        // It was read as flux, and the ADF made from it is the one kept, ready to be named.
        let log = std::fs::read_to_string(dir.join("bin/log")).unwrap();
        assert!(log.lines().last().unwrap().contains("--format amiga.amigados --raw"), "{log}");
        let made = window.naming.as_ref().unwrap().image.clone();
        assert_eq!(made.extension().unwrap(), "adf");
        assert!(std::fs::read(&made).unwrap().starts_with(b"UAE-1ADF"));
        assert!(!made.with_extension("scp").exists(), "the flux isn't needed without weak bits");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disks_are_told_apart_read_and_named_one_after_another() {
        let dir = temp("stack");
        let image = dir.join("disk.img");
        let adf = Blank::AmigaDd.make("LETTERS");
        std::fs::write(&image, &adf).unwrap();
        std::fs::write(dir.join("disk.scp"), crate::media::flux::made::amiga(&adf)).unwrap();
        let gw = fake_gw(&dir.join("bin"), "good", Some(&image));
        let (mut app, ctx) = app_with("");
        app.gw_prefs = gw::Prefs { program: Some(gw), folder: dir.join("read").display().to_string(), ..gw::Prefs::default() };
        assert!(app.gw_prefs.work_out, "unless told otherwise");
        app.open_greaseweazle(Tab::Read, None);
        settle(&mut app, &ctx);
        // Only looked at: said, and nothing's kept.
        ask(&mut app, Asked::Do(Action::Identify(PathBuf::new())));
        settle(&mut app, &ctx);
        let window = app.gw.as_ref().unwrap();
        assert!(window.guess.as_deref().unwrap().contains("Amiga") && window.naming.is_none() && !dir.join("read").exists());
        // Read, with nothing chosen and nothing typed.
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        settle(&mut app, &ctx);
        assert_eq!(app.gw.as_ref().unwrap().naming.as_ref().unwrap().text, "LETTERS");
        let looks = || std::fs::read_to_string(dir.join("bin/log")).unwrap().matches("--tracks c=0-2,39-40:h=0-1").count();
        assert_eq!(looks(), 1, "what Identify found is used by the Read after it");
        // The next disk's put in and read: the last has the name that was in the box.
        let names = || {
            let mut names: Vec<String> = std::fs::read_dir(dir.join("read")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        ask(&mut app, Asked::Do(Action::Read(PathBuf::new())));
        assert_eq!(names(), ["LETTERS.adf"]);
        settle(&mut app, &ctx);
        ask(&mut app, Asked::Name);
        assert_eq!(names(), ["LETTERS (2).adf", "LETTERS.adf"]);
        assert_eq!(looks(), 2, "the next disk is looked at");
        let log = std::fs::read_to_string(dir.join("bin/log")).unwrap();
        assert!(log.contains("--raw --revs 2 --tracks c=0-2,39-40:h=0-1") && log.contains("--format amiga.amigados"), "{log}");
        assert_eq!(app.gw_prefs.format, "ibm.1440", "what was chosen for writing is left alone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_write_waits_for_a_yes_and_then_runs() {
        let dir = temp("write");
        let image = dir.join("disk.adf");
        std::fs::write(&image, Blank::AmigaDd.make("FLOPPY")).unwrap();
        let gw = fake_gw(&dir.join("bin"), "good", None);
        let (mut app, ctx) = app_with("");
        app.gw_prefs.program = Some(gw);
        app.gw_prefs.format = "amiga.amigados".into();
        assert!(app.open_path(&image));
        app.open_greaseweazle(Tab::Write, None);
        settle(&mut app, &ctx);
        // The open image is offered and filled in.
        assert_eq!(app.gw.as_ref().unwrap().write_from, image.display().to_string());
        let mut window = app.gw.take().unwrap();
        app.gw_asked(&mut window, Asked::Confirm(Action::Write(PathBuf::new())), None);
        assert!(matches!(window.confirm, Some(Action::Write(_))));
        assert!(window.queue.is_empty() && window.job.is_none(), "nothing runs before the yes");
        app.gw_asked(&mut window, Asked::Do(Action::Write(PathBuf::new())), None);
        app.gw = Some(window);
        settle(&mut app, &ctx);
        let window = app.gw.as_ref().unwrap();
        assert!(window.confirm.is_none());
        assert!(window.summary.as_deref().unwrap().contains("verified"), "{:?}", window.summary);
        let log = std::fs::read_to_string(dir.join("bin/log")).unwrap();
        assert!(log.contains(&format!("write --drive A --format amiga.amigados {}", image.display())), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_drive_jobs_and_failures_are_told() {
        let dir = temp("tools");
        let (mut app, ctx) = app_with("");
        app.gw_prefs.program = Some(fake_gw(&dir.join("good"), "good", None));
        app.open_greaseweazle(Tab::Tools, Some(Action::Rpm));
        settle(&mut app, &ctx);
        assert!(app.gw.as_ref().unwrap().summary.as_deref().unwrap().contains("rpm"));
        // The firmware offered, and the old and new said.
        let window = app.gw.as_ref().unwrap();
        assert_eq!(window.info.as_ref().unwrap().newer_firmware.as_deref(), Some("1.7"));
        // Clean and erase ask first.
        app.open_greaseweazle_asking(Action::Erase);
        assert_eq!(app.gw.as_ref().unwrap().confirm, Some(Action::Erase));
        // No Greaseweazle plugged in: the words say so.
        app.gw_prefs.program = Some(fake_gw(&dir.join("none"), "nodevice", None));
        app.gw = None;
        app.open_greaseweazle(Tab::Tools, Some(Action::Rpm));
        settle(&mut app, &ctx);
        assert!(app.gw.as_ref().unwrap().summary.as_deref().unwrap().contains("plugged in"));
        // Without gw at all the window says to install it, and runs nothing.
        app.gw_prefs.program = None;
        app.gw = None;
        let mut window = GwWindow::new(&app.gw_prefs, Tab::Read);
        window.program = None;
        window.queue.push_back(Action::Info);
        window.next(&app.gw_prefs);
        assert!(window.job.is_none() && window.queue.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_menus_grey_gw_out_until_it_is_installed() {
        let dir = temp("menus");
        let (mut app, _ctx) = app_with("");
        // A chosen program that isn't there doesn't count.
        app.gw_prefs.program = Some(dir.join("no-such-gw"));
        let found = crate::greaseweazle::find(&app.gw_prefs).is_some();
        assert_eq!(app.can(Command::GwRead), found);
        assert!(app.can(Command::GwSetup), "setting up is always possible");
        app.gw_prefs.program = Some(fake_gw(&dir.join("bin"), "good", None));
        for command in [Command::GwRead, Command::GwWrite, Command::GwInfo, Command::GwClean, Command::GwRpm, Command::GwErase] {
            assert!(app.can(command));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Floating, it's dragged by its title bar to the left of the window, a long way and down as well as across, as a
    /// person drags it: let go there, it's docked at the left.
    #[test]
    fn dragged_by_its_title_to_a_side_it_docks() {
        let (mut app, ctx) = app_with("");
        app.open_greaseweazle(Tab::Read, None);
        assert!(app.gw_prefs.dock.is_empty());
        let frame = |app: &mut Limoniter, events: Vec<egui::Event>| {
            ctx.run_ui(super::super::tests::input(events), |ui| app.draw_frame(ui)).textures_delta.clear();
        };
        for _ in 0..3 {
            frame(&mut app, Vec::new());
        }
        // The window: the biggest area in the middle layer.
        let window = ctx.memory(|m| m.layer_ids().filter(|l| l.order == egui::Order::Middle).filter_map(|l| m.area_rect(l.id)).max_by(|a, b| a.area().total_cmp(&b.area()))).expect("the window is shown");
        let grab = egui::pos2(window.center().x, window.min.y + 10.0);
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::default() };
        frame(&mut app, vec![egui::Event::PointerMoved(grab)]);
        frame(&mut app, vec![button(grab, true)]);
        let end = egui::pos2(1.0, grab.y + 120.0);
        for step in 1..=10 {
            let t = step as f32 / 10.0;
            frame(&mut app, vec![egui::Event::PointerMoved(grab + (end - grab) * t)]);
        }
        frame(&mut app, vec![button(end, false)]);
        frame(&mut app, Vec::new());
        let moved = ctx.memory(|m| m.layer_ids().filter(|l| l.order == egui::Order::Middle).filter_map(|l| m.area_rect(l.id)).max_by(|a, b| a.area().total_cmp(&b.area())));
        assert_eq!(app.gw_prefs.dock, "left", "the window was at {window:?}, grabbed at {grab:?}, and is now at {moved:?}; the screen is {:?}", ctx.content_rect());
    }
}

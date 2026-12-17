//! The window's side of Get BIOS files (Retro, Set up): the first time, a box asking the person to confirm they
//! understand that the files are third-party and not necessarily free to use; then, for each machine, the files its
//! core reads, from RetroBIOS's list, ticked or not, which of them it starts with where several can be kept side by
//! side (the Amiga's Kickstarts), and a button that downloads the ticked ones. The logic is in `bios_get`.

use super::{Limoniter, theme};
use crate::bios_get::{self, AcornFile, BiosFile, CoreFiles, DataFolder, MicroFile};
use crate::retro;
use eframe::egui::{self, Button, Context, Key, RichText};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

/// Which machine the box opens at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Focus {
    /// A libretro core's machine, by the core's name.
    Core(&'static str),
    /// The built-in Acorn machines.
    Acorn,
}

#[derive(Clone)]
enum What {
    File(BiosFile),
    Data(DataFolder),
    Acorn(&'static AcornFile),
    /// A MAME set for the built-in VZ or Aquarius.
    Micro(&'static MicroFile),
}

impl What {
    fn size(&self) -> Option<u64> {
        match self {
            What::File(f) => Some(f.size),
            What::Data(_) => None,
            What::Acorn(a) => Some(a.size),
            What::Micro(m) => Some(m.size),
        }
    }
}

struct Row {
    what: What,
    label: String,
    here: bool,
    needed: bool,
    ticked: bool,
}

struct Section {
    /// The core, or None for the built-in Acorn machines.
    core: Option<&'static str>,
    title: String,
    rows: Vec<Row>,
    /// Opened at first.
    open: bool,
}

enum Stage {
    /// Asking the person to confirm they understand, with whether they've ticked I understand.
    Understand { ticked: bool },
    Loading(Receiver<Result<Vec<(String, CoreFiles)>, String>>),
    Ready,
    Failed(String),
}

struct Job {
    result: Receiver<Vec<(String, Result<(), String>)>>,
    said: Arc<Mutex<String>>,
}

pub(super) struct BiosBox {
    stage: Stage,
    focus: Option<Focus>,
    sections: Vec<Section>,
    job: Option<Job>,
    note: String,
    /// Which opening this is, so each opens its sections afresh.
    opened: u64,
}

static OPENED: AtomicU64 = AtomicU64::new(0);

/// The downloads: none in tests, which never reach the network.
fn getter() -> fn(&str) -> Result<Vec<u8>, String> {
    if cfg!(test) { |_| Err("Tests don't download.".to_string()) } else { crate::emulator_get::get }
}

fn start_loading(fresh: bool) -> Stage {
    let (send, receive) = channel();
    let get = getter();
    std::thread::spawn(move || {
        let cores: Vec<&str> = retro::CORES.iter().map(|c| c.core).collect();
        let _ = send.send(bios_get::load_list(fresh, &get).and_then(|text| bios_get::read_list(&text, &cores)));
    });
    Stage::Loading(receive)
}

/// What a data folder is called: its folders, as "the Databases and Machines folders".
fn data_label(data: &DataFolder) -> String {
    let mut tops: Vec<&str> = data.files.iter().filter_map(|f| f.split_once('/').map(|(top, _)| top)).collect();
    tops.sort_unstable();
    tops.dedup();
    match tops.as_slice() {
        [] => crate::i18n::tr("The core's own data, from libretro's buildbot").into(),
        [one] => crate::i18n::tf!("The {one} folder, from libretro's buildbot"),
        [rest @ .., last] => crate::i18n::tf!("The {} and {last} folders, from libretro's buildbot", rest.join(", ")),
    }
}

fn file_label(core: &str, file: &BiosFile) -> String {
    let kickstart = (core == crate::amiga_setup::CORE).then(|| crate::amiga_setup::KNOWN.iter().find(|k| k.file == file.dest)).flatten();
    match kickstart {
        Some(k) => format!("{}: {}", file.dest, k.name),
        None => file.dest.clone(),
    }
}

/// Whether a row's file is in place: in the system folder, or for an Acorn ROM, chosen and right.
fn is_here(what: &What, system: Option<&Path>) -> bool {
    match what {
        What::File(f) => system.is_some_and(|s| bios_get::here(s, &f.dest)),
        What::Data(d) => system.is_some_and(|s| bios_get::data_here(s, d)),
        What::Acorn(a) => a.chosen(),
        What::Micro(m) => m.chosen(),
    }
}

/// Whether a section's files are ticked to start with: the machine the box was opened for, or with none, every
/// machine whose core is downloaded and the built-in Acorn machines.
fn wanted(core: Option<&str>, focus: Option<Focus>) -> bool {
    match (focus, core) {
        (Some(Focus::Core(c)), Some(core)) => c == core,
        (Some(Focus::Acorn), None) => true,
        (None, Some(bios_get::MICRO_SECTION)) => true,
        (Some(_), _) => false,
        (None, Some(core)) => retro::installed_core(core).is_some(),
        (None, None) => true,
    }
}

/// The box's sections: each core that reads files, in Limoniter's order with the one asked for first, then the
/// built-in Acorn machines. The needed files that are missing are ticked for the machines wanted.
fn sections(list: Vec<(String, CoreFiles)>, system: Option<&Path>, focus: Option<Focus>) -> Vec<Section> {
    let mut out = Vec::new();
    for (name, files) in list {
        let Some(core) = retro::CORES.iter().find(|c| c.core == name) else { continue };
        let mut rows: Vec<Row> = Vec::new();
        if let Some(data) = files.data {
            let label = data_label(&data);
            let needed = bios_get::data_needed(core.core);
            rows.push(Row { what: What::Data(data), label, here: false, needed, ticked: false });
        }
        for file in files.files {
            let needed = bios_get::needed(core.core, &file.dest);
            rows.push(Row { label: file_label(core.core, &file), what: What::File(file), here: false, needed, ticked: false });
        }
        if rows.is_empty() {
            continue;
        }
        // The needed ones first, then the rest as RetroBIOS lists them.
        rows.sort_by_key(|r| !r.needed);
        let machines: Vec<&str> = core.machines.iter().map(|m| m.name()).collect();
        out.push(Section { core: Some(core.core), title: crate::i18n::tf!("{} ({})", machines.join(", "), core.name), rows, open: false });
    }
    let acorn = bios_get::ACORN
        .iter()
        .map(|file| {
            let parts: Vec<&str> = file.gives.iter().map(|(part, _)| part.name()).collect();
            Row { what: What::Acorn(file), label: format!("{}: {}", file.file, parts.join(", ")), here: false, needed: file.needed(), ticked: false }
        })
        .collect();
    out.push(Section { core: None, title: crate::i18n::tr("The built-in BBC Micro, Master, Electron and Atom").into(), rows: acorn, open: false });
    let micro = bios_get::MICRO
        .iter()
        .map(|file| {
            let machines: Vec<&str> = file.gives.iter().map(|needs| needs.machine()).collect();
            let needed = file.gives.iter().any(|needs| !matches!(crate::micro_roms::rom(*needs), Some(Ok(_))));
            Row { what: What::Micro(file), label: format!("{}: {}", file.file, machines.join(", ")), here: false, needed, ticked: false }
        })
        .collect();
    out.push(Section { core: Some(bios_get::MICRO_SECTION), title: crate::i18n::tr("The built-in VZ200, VZ300 and Aquarius").into(), rows: micro, open: false });
    for section in &mut out {
        let wanted = wanted(section.core, focus);
        for row in &mut section.rows {
            row.here = is_here(&row.what, system);
            row.ticked = wanted && row.needed && !row.here;
        }
        section.open = match focus {
            Some(_) => wanted,
            None => section.rows.iter().any(|r| r.ticked),
        };
    }
    if let Some(at) = out.iter().position(|s| s.open && focus.is_some()) {
        let first = out.remove(at);
        out.insert(0, first);
    }
    out
}

/// Downloads each item in turn, telling `say` which; what became of each, by name. One that fails doesn't stop the
/// rest.
fn run_job(items: Vec<(String, What)>, system: Option<PathBuf>, acorn: Option<PathBuf>, get: &dyn Fn(&str) -> Result<Vec<u8>, String>, say: &dyn Fn(String)) -> Vec<(String, Result<(), String>)> {
    let count = items.len();
    let no_folder = || crate::i18n::tr("Limoniter has no folder to keep downloads in.").to_string();
    items
        .into_iter()
        .enumerate()
        .map(|(i, (name, what))| {
            say(crate::i18n::tf!("Downloading {name} ({} of {count})\u{2026}", i + 1));
            let result = match &what {
                What::File(file) => system.as_deref().ok_or_else(no_folder).and_then(|s| bios_get::fetch_file(file, s, get)),
                What::Data(data) => system.as_deref().ok_or_else(no_folder).and_then(|s| bios_get::fetch_data(data, s, get).map(|_| ())),
                What::Acorn(file) => acorn.as_deref().ok_or_else(no_folder).and_then(|f| bios_get::fetch_acorn(file, f, get)),
                What::Micro(file) => bios_get::micro_folder().ok_or_else(no_folder).and_then(|f| bios_get::fetch_micro(file, &f, get)),
            };
            (name, result)
        })
        .collect()
}

/// What's said when a job has finished.
fn job_words(results: &[(String, Result<(), String>)], system: Option<&Path>) -> String {
    let done = results.iter().filter(|(_, r)| r.is_ok()).count();
    let mut words = match (done, system) {
        (0, _) => String::new(),
        (1, Some(system)) => crate::i18n::tf!("1 file is downloaded and checked, into {}.", system.display()),
        (n, Some(system)) => crate::i18n::tf!("{n} files are downloaded and checked, into {}.", system.display()),
        (n, None) => crate::i18n::tf!("{n} files are downloaded and checked."),
    };
    for (name, result) in results {
        if let Err(problem) = result {
            if !words.is_empty() {
                words.push('\n');
            }
            words.push_str(&crate::i18n::tf!("{name}: {problem}"));
        }
    }
    words
}

impl Limoniter {
    /// Opens Get BIOS files: at the "I understand" box the first time, or at the list, at a machine if one is given.
    pub(super) fn open_bios_get(&mut self, focus: Option<Focus>) {
        if self.running.bios_get.as_ref().is_some_and(|b| b.job.is_some()) {
            return;
        }
        let stage = if bios_get::agreed() { start_loading(false) } else { Stage::Understand { ticked: false } };
        let opened = OPENED.fetch_add(1, Ordering::Relaxed);
        self.running.bios_get = Some(Box::new(BiosBox { stage, focus, sections: Vec::new(), job: None, note: String::new(), opened }));
    }

    /// Draws the box, and acts on it.
    pub(super) fn bios_get_dialog(&mut self, ctx: &Context) {
        let Some(mut state) = self.running.bios_get.take() else {
            return;
        };
        let system = retro::system_folder();
        if let Stage::Loading(receive) = &state.stage {
            match receive.try_recv() {
                Ok(Ok(list)) => {
                    state.sections = sections(list, system.as_deref(), state.focus);
                    state.stage = Stage::Ready;
                }
                Ok(Err(problem)) => state.stage = Stage::Failed(problem),
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => state.stage = Stage::Failed(crate::i18n::tr("Getting RetroBIOS's list stopped.").into()),
            }
        }
        let finished = state.job.as_ref().and_then(|job| job.result.try_recv().ok());
        if state.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut acorn_changed = false;
        if let Some(results) = finished {
            state.job = None;
            state.note = job_words(&results, system.as_deref());
            acorn_changed = results.iter().any(|(name, r)| r.is_ok() && bios_get::ACORN.iter().any(|a| name.starts_with(a.file)));
            for row in state.sections.iter_mut().flat_map(|s| s.rows.iter_mut()) {
                row.here = is_here(&row.what, system.as_deref());
                row.needed = match &row.what {
                    What::Acorn(file) => file.needed(),
                    What::Micro(file) => !file.chosen(),
                    _ => row.needed,
                };
                row.ticked &= !row.here;
            }
        }
        let busy = state.job.is_some();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut understood, mut retry, mut start) = (false, false, false);
        let mut chose: Option<(&'static str, usize)> = None;
        crate::fit::Dialog::new(crate::i18n::tr("Get BIOS files")).collapsible(false).resizable(true).default_width(640.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match (&mut state.stage, part) {
            (Stage::Understand { ticked }, crate::fit::Part::Body) => {
                ui.set_max_width(560.0);
                ui.label(RichText::new(crate::i18n::tr("Before downloading BIOS files")).strong());
                ui.add_space(4.0);
                ui.add(egui::Label::new(crate::i18n::tr("Limoniter can download the BIOS and ROM files that machines need from RetroBIOS (abdess.github.io/retrobios), a collection other people keep.")).wrap());
                ui.add_space(4.0);
                ui.add(egui::Label::new(crate::i18n::tr("These are third-party files. They belong to the companies that made the machines, or to whoever holds their rights now, and they are not necessarily free for you to use. You are responsible for your own checks that you are authorised to use each file before you use it.")).wrap());
                ui.add_space(8.0);
                ui.checkbox(ticked, crate::i18n::tr("I understand"));
            }
            (Stage::Understand { ticked }, crate::fit::Part::Buttons) => {
                ui.separator();
                ui.horizontal(|ui| {
                    understood = ui.add_enabled(*ticked, Button::new(crate::i18n::tr("Continue"))).on_disabled_hover_text(crate::i18n::tr("Tick I understand first")).clicked();
                    close |= ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            }
            (Stage::Loading(_), crate::fit::Part::Body) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::i18n::tr("Getting RetroBIOS's list of files\u{2026}"));
                });
            }
            (Stage::Failed(problem), crate::fit::Part::Body) => {
                ui.set_max_width(560.0);
                ui.add(egui::Label::new(RichText::new(crate::i18n::tf!("RetroBIOS's list of files couldn't be had: {problem}")).color(theme::problem_mark())).wrap());
            }
            (Stage::Failed(_), crate::fit::Part::Buttons) => {
                ui.separator();
                ui.horizontal(|ui| {
                    retry = ui.button(crate::i18n::tr("Try again")).clicked();
                    close |= ui.button(crate::i18n::tr("Close")).clicked();
                });
            }
            (Stage::Loading(_), crate::fit::Part::Buttons) => {
                ui.separator();
                close |= ui.button(crate::i18n::tr("Close")).clicked();
            }
            (Stage::Ready, crate::fit::Part::Body) => {
                ui.set_max_width(680.0);
                let folder = system.as_ref().map(|s| s.display().to_string()).unwrap_or_default();
                ui.add(egui::Label::new(crate::i18n::tf!("The BIOS and ROM files each machine reads, from RetroBIOS. Each is checked against RetroBIOS's list before it's kept. The cores' files go in their system folder, {folder}, where a file that's already there is never replaced.")).wrap());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("These are third-party files: check that you may use each one before you do.")).color(theme::text_faint()).size(12.0));
                    ui.hyperlink_to(crate::i18n::tr("RetroBIOS's systems"), bios_get::SYSTEMS_PAGE);
                });
                ui.add_space(4.0);
                let opened = state.opened;
                let prefs = retro::Prefs::load();
                egui::ScrollArea::vertical().max_height(440.0).auto_shrink([false, true]).show(ui, |ui| {
                    for section in &mut state.sections {
                        let missing = section.rows.iter().filter(|r| !r.here).count();
                        let missing_needed = section.rows.iter().filter(|r| !r.here && r.needed).count();
                        let status = match (missing, missing_needed) {
                            (0, _) => crate::i18n::tr("all here").to_string(),
                            (_, 0) => crate::i18n::tf!("what it needs is here; {missing} more it can use"),
                            (_, n) => crate::i18n::tf!("{n} it needs to start aren't here"),
                        };
                        let key = section.core.unwrap_or("acorn");
                        egui::CollapsingHeader::new(format!("{} \u{2014} {status}", section.title)).id_salt(("bios-section", key, opened)).default_open(section.open).show(ui, |ui| {
                            if let Some(core) = section.core {
                                let variants = bios_get::variants(core);
                                if !variants.is_empty() {
                                    let now = bios_get::variant_chosen(core, &prefs);
                                    ui.label(RichText::new(crate::i18n::tr("Starts with:")).color(theme::text_dim()));
                                    ui.indent(("bios-variants", key), |ui| {
                                        for (i, variant) in variants.iter().enumerate() {
                                            let here = variant.dest.is_none_or(|dest| system.as_deref().is_some_and(|s| bios_get::here(s, dest)));
                                            if !here {
                                                continue;
                                            }
                                            if ui.add_enabled(!busy, egui::RadioButton::new(now == Some(i), variant.name.as_str())).clicked() && now != Some(i) {
                                                chose = Some((core, i));
                                            }
                                        }
                                        if now.is_none() {
                                            ui.label(RichText::new(crate::i18n::tr("None chosen yet: the core picks for itself.")).color(theme::text_faint()).size(12.0));
                                        }
                                    });
                                    ui.add_space(4.0);
                                }
                            }
                            egui::Grid::new(("bios-files", key, opened)).num_columns(3).spacing([12.0, 3.0]).show(ui, |ui| {
                                for row in &mut section.rows {
                                    if row.here {
                                        let words = match row.what {
                                            What::Acorn(_) | What::Micro(_) => crate::i18n::tr("chosen"),
                                            _ => crate::i18n::tr("here"),
                                        };
                                        ui.label(RichText::new(format!("\u{2714} {}", row.label)).color(theme::text_dim()));
                                        ui.label(RichText::new(row.what.size().map(crate::catalogue_panel::size_words).unwrap_or_default()).color(theme::text_faint()));
                                        ui.label(RichText::new(words).color(theme::text_faint()));
                                    } else {
                                        ui.add_enabled(!busy, egui::Checkbox::new(&mut row.ticked, row.label.as_str()));
                                        ui.label(RichText::new(row.what.size().map(crate::catalogue_panel::size_words).unwrap_or_default()).color(theme::text_faint()));
                                        let words = if row.needed { crate::i18n::tr("needed to start") } else { crate::i18n::tr("extra") };
                                        ui.label(RichText::new(words).color(if row.needed { theme::text_dim() } else { theme::text_faint() }));
                                    }
                                    ui.end_row();
                                }
                            });
                        });
                    }
                });
                ui.add_space(4.0);
                if let Some(job) = &state.job {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(job.said.lock().map(|s| s.clone()).unwrap_or_default());
                    });
                }
                if !state.note.is_empty() {
                    ui.add(egui::Label::new(RichText::new(state.note.as_str()).color(theme::text_dim())).wrap());
                }
            }
            (Stage::Ready, crate::fit::Part::Buttons) => {
                ui.separator();
                let ticked: Vec<&Row> = state.sections.iter().flat_map(|s| s.rows.iter()).filter(|r| r.ticked && !r.here).collect();
                let bytes: u64 = ticked.iter().filter_map(|r| r.what.size()).sum();
                let words = match ticked.len() {
                    0 => crate::i18n::tr("Download the ticked files").to_string(),
                    1 => crate::i18n::tf!("Download 1 file ({})", crate::catalogue_panel::size_words(bytes)),
                    n => crate::i18n::tf!("Download {n} files ({})", crate::catalogue_panel::size_words(bytes)),
                };
                ui.horizontal(|ui| {
                    start = ui.add_enabled(!busy && !ticked.is_empty(), Button::new(words)).on_hover_text(crate::i18n::tr("Downloads each ticked file from RetroBIOS and checks it before it's kept")).clicked();
                    close |= ui.button(crate::i18n::tr("Close")).clicked();
                });
            }
        });
        if understood {
            bios_get::agree();
            state.stage = start_loading(false);
        }
        if retry {
            state.stage = start_loading(true);
        }
        if let Some((core, i)) = chose
            && let Some(variant) = bios_get::variants(core).into_iter().nth(i)
        {
            let mut prefs = retro::Prefs::load();
            bios_get::choose_variant(core, &variant, &mut prefs);
            prefs.save();
            let machine = retro::CORES.iter().find(|c| c.core == core).and_then(|c| c.machines.first()).map_or("", |m| m.name());
            state.note = crate::i18n::tf!("The {machine} starts with {} from the next time it's started.", variant.name);
        }
        if start {
            let items: Vec<(String, What)> = state.sections.iter().flat_map(|s| s.rows.iter()).filter(|r| r.ticked && !r.here).map(|r| (r.label.clone(), r.what.clone())).collect();
            let (system, acorn) = (system.clone(), bios_get::acorn_folder());
            let said = Arc::new(Mutex::new(String::new()));
            let (send, receive) = channel();
            let (heard, ctx2, get) = (said.clone(), ctx.clone(), getter());
            std::thread::spawn(move || {
                let results = run_job(items, system, acorn, &get, &|words| {
                    if let Ok(mut said) = heard.lock() {
                        *said = words;
                    }
                    ctx2.request_repaint();
                });
                let _ = send.send(results);
                ctx2.request_repaint();
            });
            state.job = Some(Job { result: receive, said });
            state.note.clear();
        }
        if acorn_changed {
            self.acorn_roms_changed();
        }
        if !close || state.job.is_some() {
            self.running.bios_get = Some(state);
        }
    }

    /// For a screenshot: the box as it opens the first time ("understand"), or its list from the copy kept in Get
    /// an emulator's folder, at the Amiga ("amiga"), the Acorn machines ("acorn") or neither ("list").
    pub(super) fn bios_get_screenshot_step(&mut self, value: &str) {
        let focus = match value {
            "amiga" => Some(Focus::Core(crate::amiga_setup::CORE)),
            "acorn" => Some(Focus::Acorn),
            _ => None,
        };
        self.open_bios_get(focus);
        let Some(state) = self.running.bios_get.as_mut() else { return };
        if value == "understand" {
            state.stage = Stage::Understand { ticked: false };
            return;
        }
        let cores: Vec<&str> = retro::CORES.iter().map(|c| c.core).collect();
        state.stage = match bios_get::load_list(false, &getter()).and_then(|text| bios_get::read_list(&text, &cores)) {
            Ok(list) => {
                state.sections = sections(list, retro::system_folder().as_deref(), focus);
                Stage::Ready
            }
            Err(problem) => Stage::Failed(problem),
        };
    }
}

#[cfg(test)]
pub(super) fn sections_for_tests(list: Vec<(String, CoreFiles)>, system: Option<&Path>, focus: Option<Focus>) -> Vec<(Option<&'static str>, bool, Vec<(String, bool, bool, bool)>)> {
    sections(list, system, focus).into_iter().map(|s| (s.core, s.open, s.rows.into_iter().map(|r| (r.label, r.here, r.needed, r.ticked)).collect())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(dest: &str) -> BiosFile {
        BiosFile { dest: dest.into(), sha1: "0".repeat(40), size: 262_144, repo_path: format!("bios/{dest}"), release_asset: None }
    }

    #[test]
    fn the_machine_asked_for_comes_first_with_its_needed_files_ticked() {
        let system = std::env::temp_dir().join(format!("limoniter-bios-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&system);
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("kick34005.A500"), b"mine").unwrap();
        let list = vec![
            ("hatari".to_string(), CoreFiles { files: vec![file("tos.img")], data: None }),
            ("puae".to_string(), CoreFiles { files: vec![file("kick40060.CD32"), file("kick34005.A500"), file("kick40068.A1200")], data: None }),
            ("fuse".to_string(), CoreFiles::default()),
        ];
        let all = sections_for_tests(list, Some(&system), Some(Focus::Core("puae")));
        assert_eq!(all.iter().map(|s| s.0).collect::<Vec<_>>(), [Some("puae"), Some("hatari"), None, Some(bios_get::MICRO_SECTION)], "a core with no files has no section");
        let (_, open, rows) = &all[0];
        assert!(open);
        // Needed first; the Kickstart that's here isn't ticked; the extra isn't either.
        assert_eq!(rows[0], ("kick34005.A500: Kickstart 1.3 (A500, A1000, A2000)".to_string(), true, true, false));
        assert_eq!(rows[1], ("kick40068.A1200: Kickstart 3.1 (A1200)".to_string(), false, true, true));
        assert_eq!(rows[2], ("kick40060.CD32: Kickstart 3.1 (CD32)".to_string(), false, false, false));
        // The other machines aren't ticked when the box was opened for the Amiga.
        assert!(!all[1].1 && !all[1].2[0].3);
        assert!(all[2].2.iter().all(|r| !r.3));
        // The built-in VZ's and Aquarius's sets, which aren't either.
        assert!(all[3].2.iter().all(|r| !r.3) && all[3].2.iter().any(|r| r.0.starts_with("laser310.zip")));
        let _ = std::fs::remove_dir_all(&system);
    }

    #[test]
    fn a_job_carries_on_past_a_file_that_fails_and_says_which() {
        let system = std::env::temp_dir().join(format!("limoniter-bios-job-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&system);
        std::fs::create_dir_all(&system).unwrap();
        use sha1::{Digest, Sha1};
        let good = BiosFile { dest: "tos.img".into(), sha1: Sha1::digest(b"tos").iter().map(|b| format!("{b:02x}")).collect(), size: 3, repo_path: "bios/Atari/ST/tos.img".into(), release_asset: None };
        let bad = BiosFile { dest: "MacII.ROM".into(), repo_path: "bios/Apple/Macintosh II/MacII.ROM".into(), ..good.clone() };
        let items = vec![("MacII.ROM".to_string(), What::File(bad)), ("tos.img".to_string(), What::File(good))];
        let said = std::cell::RefCell::new(Vec::new());
        let get = |address: &str| if address.ends_with("tos.img") { Ok(b"tos".to_vec()) } else { Ok(b"nope".to_vec()) };
        let results = run_job(items, Some(system.clone()), None, &get, &|w| said.borrow_mut().push(w));
        assert_eq!(said.borrow().len(), 2);
        assert!(said.borrow()[1].contains("2 of 2"));
        assert!(results[0].1.is_err() && results[1].1.is_ok(), "{results:?}");
        assert!(system.join("tos.img").is_file() && !system.join("MacII.ROM").exists());
        let words = job_words(&results, Some(&system));
        assert!(words.starts_with("1 file is downloaded and checked"), "{words}");
        assert!(words.contains("MacII.ROM: MacII.ROM came as 4 bytes"), "{words}");
        let _ = std::fs::remove_dir_all(&system);
    }

    /// One frame of the whole window, with the box drawn; what it said to AccessKit.
    fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
        output.textures_delta.clear();
        output
    }

    fn click(app: &mut Limoniter, ctx: &Context, role: egui::accesskit::Role, name: &str) {
        use crate::access::tests::{find, listing, nodes};
        let output = frame(app, ctx, Vec::new());
        let found = nodes(&output);
        let node = find(&found, role, name).unwrap_or_else(|| panic!("no {name}:\n{}", listing(&found)));
        let b = node.bounds().unwrap();
        let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame(app, ctx, vec![egui::Event::PointerMoved(at), press(true)]);
        frame(app, ctx, vec![press(false)]);
    }

    #[test]
    fn the_first_time_it_asks_the_person_to_say_they_understand_before_anything_is_downloaded() {
        use crate::access::tests::{find, listing, nodes};
        use egui::accesskit::Role;
        bios_get::forget_agreed_for_tests();
        let (mut app, ctx) = super::super::tests::app_with("");
        ctx.enable_accesskit();
        app.open_bios_get(None);
        frame(&mut app, &ctx, Vec::new());
        let output = frame(&mut app, &ctx, Vec::new());
        let found = nodes(&output);
        assert!(found.iter().any(|(_, n)| n.label().or(n.value()).is_some_and(|l| l.contains("not necessarily free for you to use") && l.contains("authorised"))), "{}", listing(&found));
        let carry_on = find(&found, Role::Button, "Continue").unwrap_or_else(|| panic!("{}", listing(&found)));
        assert!(carry_on.is_disabled(), "Continue waits for I understand");
        assert!(matches!(app.running.bios_get.as_ref().unwrap().stage, Stage::Understand { ticked: false }));
        click(&mut app, &ctx, Role::CheckBox, "I understand");
        let output = frame(&mut app, &ctx, Vec::new());
        assert!(!find(&nodes(&output), Role::Button, "Continue").unwrap().is_disabled());
        assert!(!bios_get::agreed(), "nothing is kept until Continue");
        click(&mut app, &ctx, Role::Button, "Continue");
        assert!(bios_get::agreed());
        // Tests don't download, so the list can't be had; the box says so and offers to try again.
        for _ in 0..50 {
            frame(&mut app, &ctx, Vec::new());
            if matches!(app.running.bios_get.as_ref().unwrap().stage, Stage::Failed(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(matches!(app.running.bios_get.as_ref().unwrap().stage, Stage::Failed(_)));
        // Opened again, it doesn't ask again.
        app.running.bios_get = None;
        app.open_bios_get(Some(Focus::Acorn));
        assert!(!matches!(app.running.bios_get.as_ref().unwrap().stage, Stage::Understand { .. }));
        bios_get::forget_agreed_for_tests();
    }

    #[test]
    fn a_data_folder_is_named_by_its_folders() {
        let data = DataFolder { url: String::new(), dest: String::new(), files: vec!["Machines/a/config.ini".into(), "Databases/x.xml".into(), "Machines/b/config.ini".into()] };
        assert_eq!(data_label(&data), "The Databases and Machines folders, from libretro's buildbot");
    }
}

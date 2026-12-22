//! The window's side of boot block recognition: Scan for boot-block viruses (Retro, Set up), which looks through a
//! folder of disk images on a background thread and tells what each one's boot block is, and Get it (Settings, Boot
//! block brainfile), which downloads Safe Hex International's brainfile after an I understand box. The logic is in
//! `amiga_bootblock_id`, `amiga_bootblock_scan` and `amiga_bootblock_get`.

use super::{Limoniter, theme};
use crate::amiga_bootblock_get as get;
use crate::amiga_bootblock_id::{self as id};
use crate::amiga_bootblock_scan::{self as scan, Row};
use eframe::egui::{self, Button, Context, Key, RichText};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

/// A scan going on in the background.
struct Going {
    cancel: Arc<AtomicBool>,
    /// How many are looked at, of how many, and the one just looked at.
    progress: Arc<Mutex<(usize, usize, String)>>,
    result: Receiver<Vec<Row>>,
}

pub(super) struct ScanBox {
    folder: String,
    going: Option<Going>,
    rows: Vec<Row>,
    /// Whether a scan has finished (or been stopped) to show the rows of.
    scanned: bool,
    stopped: bool,
    /// The folder the rows are of, so a click on one opens the disk in it.
    scanned_folder: PathBuf,
}

enum GetStage {
    Understand { ticked: bool },
    Downloading(Receiver<Result<PathBuf, String>>),
    Done(String),
    Failed(String),
}

pub(super) struct GetBox {
    stage: GetStage,
}

/// The two boxes, either of which may be open.
#[derive(Default)]
pub(super) struct BootBoxes {
    scan: Option<Box<ScanBox>>,
    get: Option<Box<GetBox>>,
}

/// The downloads: none in tests, which never reach the network.
fn getter() -> fn(&str) -> Result<Vec<u8>, String> {
    if cfg!(test) { |_| Err("Tests don't download.".to_string()) } else { crate::emulator_get::get }
}

impl Limoniter {
    /// Retro, Set up, Scan for boot-block viruses.
    pub(super) fn open_boot_scan(&mut self) {
        let start = self.archive_folder().map(|f| f.display().to_string()).unwrap_or_default();
        let folder = self.docs.get(self.active).and_then(|d| d.path.as_ref()).and_then(|p| p.parent()).map(|p| p.display().to_string()).filter(|_| !self.no_file()).unwrap_or(start);
        self.running.boot_blocks.scan = Some(Box::new(ScanBox { folder, going: None, rows: Vec::new(), scanned: false, stopped: false, scanned_folder: PathBuf::new() }));
    }

    /// Settings, Boot block brainfile, Get it.
    pub(super) fn open_brainfile_get(&mut self) {
        let stage = if crate::bios_get::agreed() { GetStage::Understand { ticked: true } } else { GetStage::Understand { ticked: false } };
        self.running.boot_blocks.get = Some(Box::new(GetBox { stage }));
    }

    /// Settings, Boot block brainfile, Choose file: any brainfile Limoniter reads.
    pub(super) fn choose_brainfile(&mut self) {
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose a boot block brainfile")).pick_file() else { return };
        self.keep_brainfile(&path);
    }

    /// Retro, Set up, Boot block brainfile, Use none.
    pub(super) fn forget_brainfile(&mut self) {
        let said = match id::set_brainfile(None) {
            Ok(()) => crate::i18n::tr("No boot block brainfile is used now: only the boot blocks Limoniter knows itself are named.").to_string(),
            Err(problem) => problem,
        };
        self.running.note = Some((said, std::time::Instant::now()));
    }

    fn keep_brainfile(&mut self, path: &std::path::Path) {
        let said = match id::set_brainfile(Some(path)) {
            Ok(()) => crate::i18n::tf!("{} is the boot block brainfile now.", path.display()),
            Err(problem) => problem,
        };
        self.running.note = Some((said, std::time::Instant::now()));
    }

    pub(super) fn boot_block_dialogs(&mut self, ctx: &Context) {
        self.boot_get_dialog(ctx);
        self.boot_scan_dialog(ctx);
    }

    fn boot_get_dialog(&mut self, ctx: &Context) {
        let Some(mut state) = self.running.boot_blocks.get.take() else { return };
        let mut done: Option<Result<PathBuf, String>> = None;
        if let GetStage::Downloading(receive) = &state.stage {
            match receive.try_recv() {
                Ok(result) => done = Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => done = Some(Err(crate::i18n::tr("The download stopped.").into())),
            }
        }
        match done {
            Some(Ok(path)) => {
                state.stage = match id::set_brainfile(Some(&path)) {
                    Ok(()) => GetStage::Done(crate::i18n::tf!("The brainfile is downloaded, checked and chosen: {}", id::brainfile_summary())),
                    Err(problem) => GetStage::Failed(problem),
                };
            }
            Some(Err(problem)) => state.stage = GetStage::Failed(problem),
            None => {}
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut start = false;
        crate::fit::Dialog::new(crate::i18n::tr("Get the boot block brainfile")).collapsible(false).resizable(false).default_width(520.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match (&mut state.stage, part) {
            (GetStage::Understand { ticked }, crate::fit::Part::Body) => {
                ui.set_max_width(480.0);
                ui.add(egui::Label::new(crate::i18n::tr("Limoniter can download Safe Hex International's boot block brainfile, the list old virus checkers used to tell boot block viruses by, from Aminet (aminet.net/util/virus). It is one small data file, taken out of its archive and checked before it's kept. Nothing from the archive is run.")).wrap());
                ui.add_space(4.0);
                ui.add(egui::Label::new(crate::i18n::tr("This is a third-party file. It belongs to its authors, and you are responsible for your own checks that you are authorised to use it.")).wrap());
                ui.add_space(8.0);
                ui.checkbox(ticked, crate::i18n::tr("I understand"));
            }
            (GetStage::Understand { ticked }, crate::fit::Part::Buttons) => {
                ui.separator();
                ui.horizontal(|ui| {
                    start = ui.add_enabled(*ticked, Button::new(crate::i18n::tr("Download"))).on_disabled_hover_text(crate::i18n::tr("Tick I understand first")).clicked();
                    close |= ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            }
            (GetStage::Downloading(_), crate::fit::Part::Body) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::i18n::tr("Downloading the brainfile\u{2026}"));
                });
            }
            (GetStage::Done(words), crate::fit::Part::Body) => {
                ui.set_max_width(480.0);
                ui.add(egui::Label::new(words.as_str()).wrap());
            }
            (GetStage::Failed(problem), crate::fit::Part::Body) => {
                ui.set_max_width(480.0);
                ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::problem_mark())).wrap());
            }
            (_, crate::fit::Part::Buttons) => {
                ui.separator();
                close |= ui.button(crate::i18n::tr("Close")).clicked();
            }
        });
        if start {
            crate::bios_get::agree();
            let (send, receive) = channel();
            let (ctx2, fetch) = (ctx.clone(), getter());
            std::thread::spawn(move || {
                let result = get::folder().ok_or_else(|| crate::i18n::tr("Limoniter has no folder to keep the file in.").to_string()).and_then(|folder| get::fetch(&fetch, &folder));
                let _ = send.send(result);
                ctx2.request_repaint();
            });
            state.stage = GetStage::Downloading(receive);
        }
        if !close || matches!(state.stage, GetStage::Downloading(_)) {
            self.running.boot_blocks.get = Some(state);
        }
    }

    fn boot_scan_dialog(&mut self, ctx: &Context) {
        let Some(mut state) = self.running.boot_blocks.scan.take() else { return };
        if let Some(going) = &state.going {
            match going.result.try_recv() {
                Ok(rows) => {
                    state.stopped = going.cancel.load(Ordering::Relaxed);
                    state.rows = rows;
                    state.scanned = true;
                    state.going = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => state.going = None,
            }
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut begin, mut stop, mut choose, mut use_archive) = (false, false, false, false);
        let mut open: Option<PathBuf> = None;
        let archive = self.archive_folder();
        let busy = state.going.is_some();
        crate::fit::Dialog::new(crate::i18n::tr("Scan for boot-block viruses")).collapsible(false).resizable(true).default_width(700.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(760.0);
                ui.add(egui::Label::new(crate::i18n::tr("Looks at the boot block of every .adf, .adz and .dms disk image in a folder and the folders inside it, and says which are known viruses. Nothing is changed.")).wrap());
                ui.add(egui::Label::new(RichText::new(id::brainfile_summary()).color(theme::text_faint()).size(12.0)).wrap());
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Folder:"));
                    ui.add_enabled(!busy, egui::TextEdit::singleline(&mut state.folder).desired_width(380.0));
                    choose = ui.add_enabled(!busy, Button::new(crate::i18n::tr("Choose folder\u{2026}"))).clicked();
                    if archive.is_some() {
                        use_archive = ui.add_enabled(!busy, Button::new(crate::i18n::tr("The curated archive"))).on_hover_text(crate::i18n::tr("Use the folder set in Settings, Curated archive folder")).clicked();
                    }
                });
                ui.add_space(4.0);
                if let Some(going) = &state.going {
                    let (done, total, name) = going.progress.lock().map(|p| p.clone()).unwrap_or_default();
                    let fraction = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                    ui.add(egui::ProgressBar::new(fraction).text(crate::i18n::tf!("{done} of {total}")));
                    ui.label(RichText::new(name).color(theme::text_faint()).size(12.0));
                } else if state.scanned {
                    let viruses = state.rows.iter().filter(|r| r.identity.as_ref().is_some_and(|i| i.is_virus())).count();
                    let words = if state.rows.is_empty() {
                        crate::i18n::tr("No disk images were found there.").to_string()
                    } else if viruses == 0 {
                        crate::i18n::tf!("{} disk(s) looked at: no known boot block viruses.", state.rows.len())
                    } else {
                        crate::i18n::tf!("{} disk(s) looked at: {viruses} with a known boot block virus.", state.rows.len())
                    };
                    let stopped = if state.stopped { crate::i18n::tr(" The scan was stopped early.") } else { "" };
                    ui.label(RichText::new(format!("{words}{stopped}")).strong().color(if viruses > 0 { theme::problem_mark() } else { theme::text_dim() }));
                    ui.label(RichText::new(crate::i18n::tr("Click a disk to open it.")).color(theme::text_faint()).size(12.0));
                    egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                        egui::Grid::new("boot-scan-rows").num_columns(3).spacing([14.0, 3.0]).striped(true).show(ui, |ui| {
                            ui.label(RichText::new(crate::i18n::tr("Disk")).strong());
                            ui.label(RichText::new(crate::i18n::tr("Boot block")).strong());
                            ui.label(RichText::new(crate::i18n::tr("Kind")).strong());
                            ui.end_row();
                            for row in &state.rows {
                                let shown = row.path.strip_prefix(&state.scanned_folder).unwrap_or(&row.path).display().to_string();
                                let bad = row.identity.as_ref().is_some_and(|i| i.is_virus());
                                let colour = if bad { theme::problem_mark() } else { theme::text_dim() };
                                if ui.add(egui::Label::new(RichText::new(shown).color(colour)).sense(egui::Sense::click())).on_hover_text(row.path.display().to_string()).clicked() {
                                    open = Some(row.path.clone());
                                }
                                match &row.identity {
                                    Some(i) => {
                                        ui.label(RichText::new(&i.name).color(colour));
                                        ui.label(RichText::new(i.kind_word()).color(colour));
                                    }
                                    None => {
                                        ui.label(RichText::new(&row.problem).color(theme::text_faint()));
                                        ui.label(RichText::new(crate::i18n::tr("Couldn't be read")).color(theme::text_faint()));
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    });
                }
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                ui.horizontal(|ui| {
                    if busy {
                        stop = ui.button(crate::i18n::tr("Cancel")).clicked();
                    } else {
                        begin = ui.add_enabled(!state.folder.trim().is_empty(), Button::new(crate::i18n::tr("Scan"))).clicked();
                        close |= ui.button(crate::i18n::tr("Close")).clicked();
                    }
                });
            }
        });
        if choose && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("The folder of disk images to scan")).pick_folder() {
            state.folder = folder.display().to_string();
        }
        if use_archive && let Some(folder) = &archive {
            state.folder = folder.display().to_string();
        }
        if stop && let Some(going) = &state.going {
            going.cancel.store(true, Ordering::Relaxed);
        }
        if begin {
            let folder = PathBuf::from(state.folder.trim());
            let cancel = Arc::new(AtomicBool::new(false));
            let progress = Arc::new(Mutex::new((0usize, 0usize, String::new())));
            let (send, receive) = channel();
            let (cancel2, progress2, ctx2, brain, from) = (cancel.clone(), progress.clone(), ctx.clone(), id::current_brain(), folder.clone());
            std::thread::spawn(move || {
                let rows = scan::scan(&from, brain.as_deref(), &cancel2, &mut |done, total, path| {
                    if let Ok(mut p) = progress2.lock() {
                        *p = (done, total, path.display().to_string());
                    }
                    ctx2.request_repaint();
                });
                let _ = send.send(rows);
                ctx2.request_repaint();
            });
            state.going = Some(Going { cancel, progress, result: receive });
            state.scanned = false;
            state.rows.clear();
            state.scanned_folder = folder;
        }
        if let Some(path) = open {
            self.open_path(&path);
        }
        // A scan under way keeps the box open: it's stopped with Cancel.
        if !close || state.going.is_some() {
            self.running.boot_blocks.scan = Some(state);
        }
    }
}

/// What the kinds are worth to the table's order, for tests: viruses first.
#[cfg(test)]
fn first_is_virus(rows: &[Row]) -> bool {
    rows.first().and_then(|r| r.identity.as_ref()).is_some_and(|i| i.kind == id::Kind::Virus)
}

#[cfg(test)]
#[path = "amiga_bootblock_host_tests.rs"]
mod tests;

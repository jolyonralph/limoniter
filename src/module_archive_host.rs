//! The box for finding tracker modules online: a search over Modland's list, hearing one first, and adding it to an
//! Audioscape. Nothing goes to the web until the person asks for the list or for a module, and it all happens on a
//! thread.

use crate::module_archive::{self as archive, Entry};
use crate::theme;
use eframe::egui::{self, Context, RichText};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::Arc;

enum Index {
    /// The list isn't here yet, and the web hasn't been asked.
    NotAsked,
    Loading(Receiver<Result<Vec<Entry>, String>>, Arc<AtomicU64>),
    Ready(Vec<Entry>),
    Failed(String),
}

enum Event {
    Finished(usize, bool, Result<PathBuf, String>),
}

struct Job {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
}

pub(super) struct ModuleBox {
    index: Index,
    query: String,
    results: Vec<usize>,
    folder: Option<PathBuf>,
    address: String,
    /// Where a module is fetched from: the archive's address, unless the tests say otherwise.
    url: Arc<dyn Fn(&Entry) -> String + Send + Sync>,
    job: Option<Job>,
    problems: HashMap<usize, String>,
    /// The Audioscape the modules go to.
    pub target: String,
    /// A module to hear, left for the Themes box to play.
    pub open: Option<PathBuf>,
    /// The module a preview is playing, for its button to say Stop.
    pub playing: Option<PathBuf>,
    /// Modules added, to be put in the Audioscape (or, when `opening`, opened in tabs).
    added: Vec<PathBuf>,
    /// Opened from File, Open a module from Modland: each module chosen is kept and opened in a tab, and there's no
    /// Audioscape. A module can still be heard first with Preview; Open then keeps the copy already fetched.
    pub opening: bool,
}

/// Where a preview is kept: Limoniter's own folder in the system's temporary files, not the modules folder.
fn preview_folder() -> PathBuf {
    // Each test has its own (tests run side by side, and one clearing previews mustn't take another's).
    if cfg!(test) {
        let thread = format!("{:?}", std::thread::current().id()).chars().filter(char::is_ascii_digit).collect::<String>();
        return std::env::temp_dir().join(format!("limoniter-module-preview-{}-{thread}", std::process::id()));
    }
    std::env::temp_dir().join(format!("limoniter-module-preview-{}", std::process::id()))
}

/// Clears away every preview fetched, when the box closes (its preview stopped first, so nothing is still reading one).
pub(super) fn clear_previews() {
    let _ = std::fs::remove_dir_all(preview_folder());
}

/// A module already fetched to hear, kept by copying it into the modules folder rather than fetching it again.
fn keep_preview(entry: &archive::Entry, folder: &std::path::Path) -> Option<Result<PathBuf, String>> {
    let heard = archive::path_of(&preview_folder(), entry);
    if !std::fs::metadata(&heard).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return None;
    }
    let target = archive::path_of(folder, entry);
    let copied = std::fs::create_dir_all(folder).and_then(|()| std::fs::copy(&heard, &target));
    Some(copied.map(|_| target).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", entry.file())))
}

fn size_words(bytes: u64) -> String {
    if bytes >= 1_000_000 { format!("{:.1} MB", bytes as f64 / 1_000_000.0) } else { format!("{} KB", bytes.div_ceil(1000)) }
}

impl ModuleBox {
    /// Opens the box. A list kept from before is read (no web); otherwise the person is asked.
    pub fn new(target: String, folder: Option<PathBuf>, address: Option<String>) -> ModuleBox {
        let address = address.filter(|a| !a.trim().is_empty()).unwrap_or_else(|| archive::INDEX_URL.to_string());
        let mut found = ModuleBox { index: Index::NotAsked, query: String::new(), results: Vec::new(), folder: folder.clone(), address, url: Arc::new(archive::url_of), job: None, problems: HashMap::new(), target, open: None, playing: None, added: Vec::new(), opening: false };
        if let Some(folder) = folder.filter(|f| f.join("modland-index.txt").is_file()) {
            found.load(move |_, _| archive::cached(&folder).ok_or_else(|| crate::i18n::tr("The list kept from before couldn't be read.").to_string()));
        }
        found
    }

    /// A box with the list already read (the tests).
    #[cfg(test)]
    pub fn with_entries(entries: Vec<Entry>, folder: Option<PathBuf>) -> ModuleBox {
        ModuleBox { index: Index::Ready(entries), query: String::new(), results: Vec::new(), folder, address: String::new(), url: Arc::new(archive::url_of), job: None, problems: HashMap::new(), target: String::new(), open: None, playing: None, added: Vec::new(), opening: false }
    }

    fn load(&mut self, work: impl FnOnce(&AtomicU64, &AtomicBool) -> Result<Vec<Entry>, String> + Send + 'static) {
        let (send, receive) = channel();
        let bytes = Arc::new(AtomicU64::new(0));
        let counting = bytes.clone();
        let started = std::thread::Builder::new().name("modules-list".into()).spawn(move || {
            let _ = send.send(work(&counting, &AtomicBool::new(false)));
        });
        self.index = if started.is_ok() { Index::Loading(receive, bytes) } else { Index::Failed(crate::i18n::tr("The list couldn't be fetched.").to_string()) };
    }

    /// Asks the web for the list (a fresh one is kept for a week).
    pub fn fetch_list(&mut self, fresh: bool) {
        let Some(folder) = self.folder.clone() else { return };
        if fresh {
            let _ = std::fs::remove_file(folder.join("modland-index.txt"));
        }
        let address = self.address.clone();
        self.load(move |bytes, stop| archive::fetch_index(&address, &folder, bytes, stop));
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn search(&mut self) {
        self.results = match &self.index {
            Index::Ready(entries) => archive::search(entries, &self.query),
            _ => Vec::new(),
        };
    }

    /// Hears from the list's thread and the download's.
    pub fn poll(&mut self) {
        if let Index::Loading(receive, _) = &self.index {
            match receive.try_recv() {
                Ok(Ok(entries)) => {
                    self.index = Index::Ready(entries);
                    self.search();
                }
                Ok(Err(why)) => self.index = Index::Failed(why),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.index = Index::Failed(crate::i18n::tr("The list couldn't be fetched.").to_string()),
            }
        }
        let Some(job) = &self.job else { return };
        match job.events.try_recv() {
            Ok(Event::Finished(i, preview, result)) => {
                match result {
                    Ok(path) => {
                        self.problems.remove(&i);
                        if preview {
                            self.open = Some(path);
                        } else {
                            self.added.push(path);
                        }
                    }
                    Err(why) => {
                        self.problems.insert(i, why);
                    }
                }
                self.job = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.job = None,
        }
    }

    /// Fetches one module on a thread, to hear (into a temporary folder) or to keep.
    pub fn get(&mut self, i: usize, preview: bool) {
        let Index::Ready(entries) = &self.index else { return };
        let (Some(entry), false) = (entries.get(i).cloned(), self.job.is_some()) else { return };
        let Some(folder) = (if preview { Some(preview_folder()) } else { self.folder.clone() }) else { return };
        // Kept after being heard: the copy fetched for the preview, not a second download.
        if !preview && let Some(kept) = keep_preview(&entry, &folder) {
            match kept {
                Ok(path) => {
                    self.problems.remove(&i);
                    self.added.push(path);
                }
                Err(why) => {
                    self.problems.insert(i, why);
                }
            }
            return;
        }
        let address = (self.url)(&entry);
        let (send, events) = channel();
        let (stop, bytes) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let (stopping, counting) = (stop.clone(), bytes.clone());
        let started = std::thread::Builder::new().name("modules-download".into()).spawn(move || {
            let result = archive::download(&entry, &address, &folder, &counting, &stopping);
            let _ = send.send(Event::Finished(i, preview, result));
        });
        if started.is_ok() {
            self.job = Some(Job { events, stop, bytes });
        }
    }

    pub fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The box for File, Open a module from Modland: a module chosen is kept in the modules folder and opened in a tab.
    pub fn for_opening(folder: Option<PathBuf>, address: Option<String>) -> ModuleBox {
        ModuleBox { opening: true, ..ModuleBox::new(String::new(), folder, address) }
    }

    /// The modules added since last asked.
    pub fn take_added(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.added)
    }
}

/// What the box asks of the Themes box.
#[derive(Default)]
pub(super) struct Outcome {
    pub close: bool,
    /// Modules to put in the Audioscape.
    pub add: Vec<PathBuf>,
    pub stop_preview: bool,
}

/// Draws the box.
pub(super) fn show(ctx: &Context, state: &mut ModuleBox) -> Outcome {
    state.poll();
    let mut outcome = Outcome { close: ctx.input(|i| i.key_pressed(egui::Key::Escape)), add: state.take_added(), ..Outcome::default() };
    let mut want: Option<(usize, bool)> = None;
    let (mut ask_list, mut refresh, mut stop, mut searched) = (false, false, false, false);
    let most = (ctx.content_rect().height() - 120.0).max(300.0);
    let title = if state.opening { crate::i18n::tr("Open a module from Modland") } else { crate::i18n::tr("Find modules online") };
    crate::fit::Dialog::new(title).id(egui::Id::unique("modules-box")).collapsible(false).resizable(true).default_width(680.0).max_height(most).show(ctx, |ui| {
        ui.label(RichText::new(crate::i18n::tf!("Modules are the work of their authors, shared by {}.", archive::ARCHIVE_NAME)).color(theme::text_dim()));
        ui.hyperlink_to(archive::ARCHIVE_SITE, archive::ARCHIVE_SITE);
        if state.opening {
            ui.label(RichText::new(crate::i18n::tr("The one you open is kept in Limoniter's modules folder and opens in a tab, where it plays, goes into the tracker or LimAmp.")).color(theme::text_faint()).small());
        } else if !state.target.is_empty() {
            ui.label(RichText::new(crate::i18n::tf!("They're added to the Audioscape {}.", state.target)).color(theme::text_faint()).small());
        }
        ui.separator();
        match &state.index {
            Index::NotAsked => {
                ui.label(crate::i18n::tr("Searching needs the archive's list of modules, about 6 MB, which Limoniter keeps afterwards. Nothing is fetched until you ask."));
                if ui.add_enabled(state.folder.is_some(), egui::Button::new(crate::i18n::tr("Get the list"))).clicked() {
                    ask_list = true;
                }
            }
            Index::Loading(_, bytes) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::i18n::tf!("Getting the list: {}", size_words(bytes.load(Ordering::Relaxed))));
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
            Index::Failed(why) => {
                ui.colored_label(theme::rainbow_mistake(), why);
                if ui.button(crate::i18n::tr("Try again")).clicked() {
                    ask_list = true;
                }
            }
            Index::Ready(entries) => {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Search:"));
                    let field = ui.add(egui::TextEdit::singleline(&mut state.query).desired_width(280.0).hint_text(crate::i18n::tr("a title, an author or a tracker")));
                    searched = field.changed();
                    ui.label(RichText::new(crate::i18n::tf!("{} modules", entries.len())).color(theme::text_faint()).small());
                    if ui.small_button(crate::i18n::tr("Update the list")).on_hover_text(crate::i18n::tr("Fetches the archive's list again")).clicked() {
                        refresh = true;
                    }
                });
                rows(ui, &*state, entries, &mut want, &mut outcome.stop_preview);
            }
        }
        ui.separator();
        if let Some(job) = &state.job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::tf!("Fetching: {}", size_words(job.bytes.load(Ordering::Relaxed))));
                if ui.button(crate::i18n::tr("Stop")).clicked() {
                    stop = true;
                }
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if ui.button(crate::i18n::tr("Close")).clicked() {
            outcome.close = true;
        }
    });
    if stop {
        state.stop();
    }
    if searched {
        state.search();
    }
    if ask_list || refresh {
        state.fetch_list(refresh);
    }
    if let Some((i, preview)) = want {
        state.get(i, preview);
    }
    outcome
}

fn rows(ui: &mut egui::Ui, state: &ModuleBox, entries: &[Entry], want: &mut Option<(usize, bool)>, stop_preview: &mut bool) {
    if state.query.trim().is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Type a title, an author or a tracker's name to search.")).color(theme::text_dim()));
        return;
    }
    if state.results.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Nothing found.")).color(theme::text_dim()));
        return;
    }
    if state.results.len() >= archive::MOST_RESULTS {
        ui.label(RichText::new(crate::i18n::tf!("The first {} are shown. Add a word to narrow it down.", archive::MOST_RESULTS)).color(theme::text_faint()).small());
    }
    let idle = state.job.is_none();
    let can_keep = state.folder.is_some();
    egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
        for &i in &state.results {
            let entry = &entries[i];
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(entry.title()).strong());
                    let author = if entry.author().is_empty() { crate::i18n::tr("unknown author").to_string() } else { entry.author().to_string() };
                    ui.label(RichText::new(crate::i18n::tf!("{} \u{B7} {} \u{B7} {}", entry.format(), author, size_words(entry.bytes))).color(theme::text_faint()).small());
                    if let Some(problem) = state.problems.get(&i) {
                        ui.colored_label(theme::rainbow_mistake(), problem);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.opening {
                        if ui.add_enabled(idle && can_keep, egui::Button::new(crate::i18n::tr("Open"))).on_hover_text(crate::i18n::tr("Saves it in Limoniter's modules folder and opens it in a tab")).clicked() {
                            *want = Some((i, false));
                        }
                    } else if ui.add_enabled(idle && can_keep && !state.target.is_empty(), egui::Button::new(crate::i18n::tr("Add"))).on_hover_text(crate::i18n::tr("Saves it in Limoniter's modules folder and puts it in the Audioscape")).clicked() {
                        *want = Some((i, false));
                    }
                    let this = Some(archive::path_of(&preview_folder(), entry));
                    if state.playing == this {
                        if ui.button(crate::i18n::tr("\u{25A0} Stop")).on_hover_text(crate::i18n::tr("Stops the preview")).clicked() {
                            *stop_preview = true;
                        }
                    } else if ui.add_enabled(idle, egui::Button::new(crate::i18n::tr("\u{25B6} Preview"))).on_hover_text(crate::i18n::tr("Fetches it and plays it here")).clicked() {
                        *want = Some((i, true));
                    }
                });
            });
        }
    });
}

#[cfg(test)]
#[path = "module_archive_host_tests.rs"]
mod tests;

impl super::Limoniter {
    /// File, Open a module from Modland: the archive's box, whose Open keeps a module and opens it in a tab.
    pub(super) fn open_module_online_box(&mut self) {
        let modules = ModuleBox::for_opening(archive::folder(), std::env::var("LIMONITER_MODULES_INDEX").ok());
        self.dialog = super::Dialog::ModuleOpen(Box::new(modules));
    }

    pub(super) fn module_open_dialog(&mut self, ctx: &Context) -> bool {
        let super::Dialog::ModuleOpen(state) = &mut self.dialog else {
            return false;
        };
        let outcome = show(ctx, state);
        let close = outcome.close;
        if close && state.busy() {
            state.stop();
        }
        let done = close && !state.busy();
        let heard = state.open.take();
        if outcome.stop_preview {
            state.playing = None;
        }
        for path in outcome.add {
            self.open_path(&path);
        }
        // Preview: the module plays here, over the box, as in the Audioscape's box.
        if outcome.stop_preview || done {
            self.stop_preview();
        }
        if let Some(path) = heard.filter(|_| !done) {
            let played = self.preview_sound(&path);
            if let super::Dialog::ModuleOpen(state) = &mut self.dialog {
                state.playing = played.is_ok().then_some(path);
            }
        }
        // A preview that has come to its end lets its button say Preview again.
        let previewing = self.previewing();
        if let super::Dialog::ModuleOpen(state) = &mut self.dialog
            && !previewing
        {
            state.playing = None;
        }
        if done && matches!(self.dialog, super::Dialog::ModuleOpen(_)) {
            self.dialog = super::Dialog::None;
            clear_previews();
        }
        true
    }
}

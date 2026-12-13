//! "Your collection" in the Software catalogue panel: the folders chosen, looking through them, and what was found
//! (how many files the catalogues know and how many they don't, with the ones they don't listed). The work is in
//! `collection.rs`; this is what the panel keeps and how it looks.

use crate::catalogue::{Job, Source};
use crate::collection::{Collection, Counts, FolderInfo, Live, ScanReport, Unknown};
use crate::i18n::{tf, tr};
use eframe::egui::{self, RichText, Ui};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How many of the files nobody knows are shown at a time.
const PAGE: usize = 50;

/// A look through the folders under way.
struct Scanning {
    job: Job<ScanReport>,
    live: Arc<Live>,
}

/// What the panel keeps for the collection.
pub struct CollectionPanel {
    folder: Option<PathBuf>,
    /// Whether the folders and counts have been read since something changed.
    loaded: bool,
    pub folders: Vec<FolderInfo>,
    pub counts: Counts,
    /// A catalogue has changed since some file was matched.
    pub stale: bool,
    /// A path being typed.
    pub typed: String,
    /// What was last said: what a look through did, or why something failed.
    pub said: Option<String>,
    scanning: Option<Scanning>,
    /// The files nobody knows, once asked for; how many are shown.
    pub unknown: Option<Vec<Unknown>>,
    pub shown: usize,
}

impl CollectionPanel {
    pub fn new(folder: Option<PathBuf>) -> CollectionPanel {
        CollectionPanel { folder, loaded: false, folders: Vec::new(), counts: Counts::default(), stale: false, typed: String::new(), said: None, scanning: None, unknown: None, shown: PAGE }
    }

    fn collection(&self) -> Option<Collection> {
        self.folder.clone().map(Collection::new)
    }

    /// Reads the folders and the counts again.
    pub fn refresh(&mut self, sources: &[Arc<dyn Source>]) {
        let Some(collection) = self.collection() else { return };
        self.folders = collection.folders().unwrap_or_default();
        self.counts = collection.counts().unwrap_or_default();
        self.stale = collection.stale(sources);
        self.unknown = None;
        self.shown = PAGE;
        self.loaded = true;
    }

    /// Hears from the look under way; true when one has just finished, so the sources are asked afresh.
    pub fn tick(&mut self, sources: &[Arc<dyn Source>]) -> bool {
        if !self.loaded && self.scanning.is_none() {
            self.refresh(sources);
        }
        let Some(result) = self.scanning.as_ref().and_then(|s| s.job.result()) else { return false };
        self.scanning = None;
        self.said = Some(match result {
            Ok(report) => report.describe(),
            Err(why) => why,
        });
        self.refresh(sources);
        true
    }

    pub fn busy(&self) -> bool {
        self.scanning.is_some()
    }

    /// Starts looking through some folders (all of them when none is named).
    pub fn scan(&mut self, only: Vec<i64>, sources: &[Arc<dyn Source>]) {
        let Some(collection) = self.collection() else { return };
        if self.scanning.is_some() {
            return;
        }
        let sources = sources.to_vec();
        let live = Arc::new(Live::default());
        let shared = live.clone();
        self.said = None;
        self.scanning = Some(Scanning { job: Job::start("collection-scan", move |progress| collection.scan(&only, &sources, progress, &shared)), live });
    }

    /// Adds a folder, and looks through it.
    pub fn add(&mut self, path: &Path, sources: &[Arc<dyn Source>]) {
        let Some(collection) = self.collection() else { return };
        match collection.add_folder(path) {
            Ok(true) => {
                self.refresh(sources);
                let id = self.folders.iter().find(|f| Path::new(&f.path) == path).map(|f| f.id);
                self.scan(id.into_iter().collect(), sources);
            }
            Ok(false) => self.said = Some(tf!("{} is already inside a folder you chose.", path.display())),
            Err(why) => self.said = Some(why),
        }
    }

    pub fn remove(&mut self, id: i64, sources: &[Arc<dyn Source>]) {
        let Some(collection) = self.collection() else { return };
        if self.scanning.is_some() {
            return;
        }
        match collection.remove_folder(id) {
            Ok(()) => self.said = None,
            Err(why) => self.said = Some(why),
        }
        self.refresh(sources);
    }

    pub fn stop(&self) {
        if let Some(scanning) = &self.scanning {
            scanning.job.progress.stop();
        }
    }

    /// The files nobody knows, read when first wanted.
    fn load_unknown(&mut self) {
        if self.unknown.is_none() {
            self.unknown = Some(self.collection().and_then(|c| c.unmatched(self.counts.unmatched.max(PAGE as u64) as usize, 0).ok()).unwrap_or_default());
        }
    }
}

/// The panel's section. Returns an entry the person asked to open (its number and name), if any.
pub fn draw(ui: &mut Ui, state: &mut CollectionPanel, sources: &[Arc<dyn Source>]) -> Option<(i64, String)> {
    let mut open = None;
    ui.add_space(6.0);
    ui.separator();
    ui.label(RichText::new(tr("Your collection")).strong());
    if state.folder.is_none() {
        ui.label(tr("Limoniter has no folder of its own to keep your collection in."));
        return None;
    }
    ui.label(small(tr("Choose the folders where you keep old programs. Limoniter looks through them here, on this computer, and matches what it finds to the catalogues by checksum, so their entries can be opened and run from your own copies. Nothing is sent anywhere.")));

    let busy = state.scanning.is_some();
    let mut remove = None;
    let mut scan_one = None;
    for folder in &state.folders {
        ui.horizontal_wrapped(|ui| {
            ui.label(&folder.path);
            ui.label(small(&tf!("{} files", folder.files)));
            if ui.add_enabled(!busy, egui::Button::new(tr("Scan again")).small()).clicked() {
                scan_one = Some(folder.id);
            }
            if ui.add_enabled(!busy, egui::Button::new(tr("Remove")).small()).on_hover_text(tr("Takes the folder and what was found in it out of your collection. Nothing on disk is touched.")).clicked() {
                remove = Some(folder.id);
            }
        });
    }
    let mut add: Option<PathBuf> = None;
    ui.horizontal(|ui| {
        let field = ui.add(egui::TextEdit::singleline(&mut state.typed).desired_width(180.0).hint_text(tr("a folder's path")));
        let typed = state.typed.trim().to_string();
        let go = ui.add_enabled(!typed.is_empty(), egui::Button::new(tr("Add"))).clicked() || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !typed.is_empty());
        if go {
            add = Some(PathBuf::from(&typed));
            state.typed.clear();
        }
        if ui.button(tr("Choose a folder\u{2026}")).clicked()
            && let Some(chosen) = crate::sys_dialogs::folder_dialog().set_title(tr("A folder of old programs")).pick_folder()
        {
            add = Some(chosen);
        }
    });
    if !state.folders.is_empty() && ui.add_enabled(!busy, egui::Button::new(tr("Scan all again"))).on_hover_text(tr("Reads the files that are new or changed since last time, and matches them all again if a catalogue has been updated.")).clicked() {
        scan_one = Some(0);
    }

    if let Some(scanning) = &state.scanning {
        let progress = &scanning.job.progress;
        if let Some(fraction) = progress.fraction() {
            ui.add(egui::ProgressBar::new(fraction).desired_width(ui.available_width().min(300.0)));
        }
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(scanning.live.words());
            if ui.button(tr("Stop")).clicked() {
                state.stop();
            }
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    if let Some(said) = &state.said {
        ui.label(said.as_str());
    }
    if state.stale && !busy {
        ui.label(small(tr("A catalogue has changed since your files were matched. Scan again to match them against it.")));
    }
    if !state.folders.is_empty() {
        let Counts { matched, unmatched } = state.counts;
        ui.label(RichText::new(tf!("{matched} files matched, {unmatched} not matched")).strong());
        if unmatched > 0 {
            egui::CollapsingHeader::new(tf!("Files the catalogues don't know ({unmatched})")).id_salt("collection-unknown").default_open(false).show(ui, |ui| {
                state.load_unknown();
                let shown = state.shown;
                let Some(list) = &state.unknown else { return };
                for file in list.iter().take(shown) {
                    ui.horizontal_wrapped(|ui| {
                        if ui.link(&file.name).on_hover_text(tr("Its page in your collection")).clicked() {
                            open = Some((file.id, file.name.clone()));
                        }
                        ui.label(small(&format!("{} \u{B7} {}", crate::catalogue_panel::size_words(file.size), file.place)));
                    });
                }
                if list.len() > shown && ui.button(tr("Show more")).clicked() {
                    state.shown += PAGE;
                }
            });
        }
    }

    if let Some(path) = add {
        state.add(&path, sources);
    }
    match scan_one {
        Some(0) => state.scan(Vec::new(), sources),
        Some(id) => state.scan(vec![id], sources),
        None => {}
    }
    if let Some(id) = remove {
        state.remove(id, sources);
    }
    open
}

fn small(text: &str) -> RichText {
    RichText::new(text).color(crate::theme::text_faint()).small()
}

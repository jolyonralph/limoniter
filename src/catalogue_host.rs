//! The Software catalogue in the window: the panel (File, Open retro, From the software catalogue) for finding things in the catalogues the
//! person has fetched, an entry's page as a tab, and the quiet help elsewhere (a tape, disk or snapshot that's
//! opened is named when a catalogue knows it). What the panel and the pages know and do is in `catalogue_panel.rs`
//! and `catalogue_entry.rs`; here is how they look, and what a click leads to in the rest of the program.

use super::*;
use crate::catalogue::{self, Download, Hit, Job, Reference, Source};
use crate::catalogue_entry::{self as pages, Content, EntryPage, Fetched, Target, Then};
use crate::catalogue_hooks::{self, Recognised};
use crate::catalogue_panel::{self as panel, Key, PanelState};
use crate::i18n::{tf, tr};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// The height of one result in the panel, and its picture's size.
const ROW: f32 = 66.0;
const THUMB: egui::Vec2 = egui::vec2(80.0, 60.0);

/// An entry's page as a tab: its model, and the pictures drawn from it.
pub(super) struct EntryTab {
    pub page: EntryPage,
    textures: HashMap<Key, egui::TextureHandle>,
}

enum Recognising {
    Running(Job<Option<Recognised>>),
    Done(Option<Recognised>),
}

/// Everything the window keeps for the catalogue.
#[derive(Default)]
pub(super) struct State {
    pub panel: Option<PanelState>,
    textures: HashMap<Key, egui::TextureHandle>,
    /// What each open tape, disk or snapshot (by its tab's number) turned out to be.
    recognised: HashMap<u64, Recognising>,
    /// The sources to use in place of the shared ones: the tests', and the screenshots'.
    pub sources: Option<Vec<Arc<dyn Source>>>,
    /// The note under a game's name: the title it was looked up for, and what was found.
    pub title_note: Option<(String, Option<Job<Option<String>>>, Option<String>)>,
}

impl State {
    pub fn sources(&self) -> Vec<Arc<dyn Source>> {
        self.sources.clone().unwrap_or_else(|| catalogue::all().to_vec())
    }
}

fn job_running(state: &Option<(String, Option<Job<Option<String>>>, Option<String>)>) -> bool {
    state.as_ref().is_some_and(|(_, job, _)| job.is_some())
}

/// What the panel asks for.
enum PanelAct {
    Open(&'static str, i64, String),
    Get(&'static str),
    Stop,
}

/// What a page asks for.
enum TabAct {
    Go(Target),
    Back,
    /// A file to fetch and do something with.
    Fetch(Box<Download>, Then),
    /// The same for a file of another source (one of the person's own, from their collection).
    FetchFrom(&'static str, Box<Download>, Then),
    Stop,
    /// Look for the entry in the demoscene archive.
    FindScene,
}

fn nearest() -> egui::TextureOptions {
    egui::TextureOptions { magnification: egui::TextureFilter::Nearest, minification: egui::TextureFilter::Linear, ..egui::TextureOptions::default() }
}

fn faint(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(theme::text_faint()).small()
}

impl Limoniter {
    /// File, Open retro, From the software catalogue: the panel opens with the search box ready (for one source only, when asked).
    pub(super) fn catalogue_search(&mut self, only: Option<&'static str>) {
        self.panels.catalogue = true;
        let sources = self.catalogue.sources();
        let state = self.catalogue.panel.get_or_insert_with(|| PanelState::new(sources));
        state.focus_search = true;
        state.filters.source = only;
    }

    /// The panel, docked at the side while it's on.
    pub(super) fn catalogue_panel(&mut self, ui: &mut Ui) {
        if !self.panels.catalogue {
            return;
        }
        let sources = self.catalogue.sources();
        let State { panel, textures, .. } = &mut self.catalogue;
        let state = panel.get_or_insert_with(|| PanelState::new(sources));
        state.tick(Instant::now());
        for (key, image) in state.thumbs.take_finished() {
            if let Some(image) = image {
                textures.insert(key, ui.ctx().load_texture(format!("catalogue-{}-{}", key.0, key.1), image, nearest()));
            }
        }
        let mut shown = true;
        let mut acts = Vec::new();
        panels::dock(ui, true, "catalogue-panel", "Software catalogue", 380.0, &mut shown, |ui| acts = draw_panel(ui, state, textures));
        if state.busy() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.panels.catalogue = shown;
        for act in acts {
            match act {
                PanelAct::Open(source, id, title) => self.open_catalogue_entry(source, id, &title),
                PanelAct::Get(id) => {
                    if let Some(state) = &mut self.catalogue.panel {
                        state.get(id);
                    }
                }
                PanelAct::Stop => {
                    if let Some(state) = &self.catalogue.panel {
                        state.stop_getting();
                    }
                }
            }
        }
    }

    /// An entry's page, in a tab of its own (the one already open for it, if there is one).
    pub(super) fn open_catalogue_entry(&mut self, source: &'static str, id: i64, title: &str) {
        let target = Target::Entry(source, id);
        if let Some(i) = self.docs.iter().position(|d| d.catalogue.as_ref().is_some_and(|t| t.page.target == target)) {
            self.active = i;
            self.pending_focus = true;
            return;
        }
        if self.no_file() {
            self.docs.clear();
        }
        let page = EntryPage::new(self.catalogue.sources(), target);
        let mut doc = Document::new(title.to_string());
        doc.text.read_only = true;
        doc.catalogue = Some(Box::new(EntryTab { page, textures: HashMap::new() }));
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// A magazine's issue, once fetched, opened in the Paper tab at the page the catalogue names (a printed page,
    /// counted from 1, which is the PDF's own page in a scan of the whole issue). A PDF the Paper tab can't read
    /// opens as Limoniter opens any file.
    pub(super) fn open_issue_pdf(&mut self, path: &Path, page: Option<u32>) {
        let page = page.map_or(0, |p| p.saturating_sub(1) as usize);
        if !self.open_paper(path, page, false) {
            self.open_path(path);
        }
    }

    /// The page of an entry in front, drawn in the tab's place.
    pub(super) fn catalogue_tab_view(&mut self, ui: &mut Ui) {
        let index = self.active;
        let Some(mut tab) = self.docs[index].catalogue.take() else { return };
        let finished = tab.page.tick();
        for (key, image) in tab.page.pictures.take_finished() {
            if let Some(image) = image {
                tab.textures.insert(key, ui.ctx().load_texture(format!("catalogue-picture-{}-{}", key.0, key.1), image, nearest()));
            }
        }
        let devices: Vec<String> = self.sends.devices.iter().map(|d| d.name.clone()).collect();
        let mut acts = Vec::new();
        draw_tab(ui, &mut tab, &devices, &mut acts);
        if tab.page.busy() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        match &tab.page.content {
            Content::Entry(entry) if self.docs[index].untitled != entry.title => self.docs[index].untitled = entry.title.clone(),
            Content::Label(label) if self.docs[index].untitled != label.name => self.docs[index].untitled = label.name.clone(),
            _ => {}
        }
        self.docs[index].catalogue = Some(tab);
        for act in acts {
            let Some(tab) = self.docs[index].catalogue.as_mut() else { break };
            match act {
                TabAct::Go(target) => tab.page.go(target),
                TabAct::Back => tab.page.back(),
                TabAct::Stop => tab.page.stop(),
                TabAct::FindScene => tab.page.find_in_scene(),
                TabAct::Fetch(download, then) => tab.page.fetch(*download, then),
                TabAct::FetchFrom(source, download, then) => tab.page.fetch_from(source, *download, then),
            }
        }
        if let Some(done) = finished {
            self.catalogue_fetched(done);
        }
    }

    /// A file fetched for a page: opened, run or sent, as was asked.
    pub(super) fn catalogue_fetched(&mut self, done: Fetched) {
        let Ok(path) = done.result else { return };
        // What the catalogue says a tape is for is kept with it, for running it on the right Spectrum.
        let model = done.model;
        match done.then {
            Then::Open => {
                if self.open_path(&path) {
                    self.note_catalogue_model(self.active, model);
                }
            }
            Then::OpenIssue(page) => self.open_issue_pdf(&path, page),
            Then::Run => {
                if self.open_path(&path) {
                    self.note_catalogue_model(self.active, model);
                    self.catalogue_run(&path);
                }
            }
            Then::Send(device) => {
                if self.open_path(&path) {
                    self.note_catalogue_model(self.active, model);
                    if device < self.sends.devices.len() {
                        if matches!(self.sends.devices[device].place, crate::deploy::Place::Emulator { .. }) {
                            self.run_on_target(run_host::Target::Device(device));
                        } else {
                            self.open_send_box(device);
                        }
                    }
                }
            }
        }
    }

    /// Runs the program just opened, on the machine it's for: built into Limoniter where it is, else wherever the
    /// person has said that machine's programs run (asking, the first time).
    fn catalogue_run(&mut self, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => return self.message("Run on", tf!("{name} couldn't be read.\n\n{e}")),
        };
        let Some(mut run) = crate::running::Runnable::from_file(&name, bytes) else {
            return self.message("Run on", tf!("{name} isn't a program Limoniter knows how to run."));
        };
        // A tape runs on the Spectrum the catalogue (or the tape) says it's for.
        self.apply_tape_model(self.active, &mut run);
        match self.catalogue_target(&run) {
            Some(target) => self.run_on(target, run),
            None => self.run_made(run),
        }
    }

    /// Where a program from the catalogue runs without asking: the Spectrum, ZX80 and ZX81 Limoniter has built in, and
    /// the Next's own runner.
    pub(super) fn catalogue_target(&self, run: &crate::running::Runnable) -> Option<run_host::Target> {
        use crate::running::Machine;
        let target = match run.machine {
            Machine::Spectrum48 | Machine::Spectrum128 | Machine::SpectrumPlus3 | Machine::Pentagon => run_host::Target::BuiltIn,
            Machine::Zx80 => run_host::Target::Zx80,
            Machine::Zx81 => run_host::Target::Zx81,
            Machine::Next => run_host::Target::Retro(Machine::Next),
            _ => return None,
        };
        self.suits(target, run).is_ok().then_some(target)
    }

    /// The line above a tape, disk or snapshot that a catalogue knows: "Manic Miner (1983), in ZXDB", a link to its page.
    /// The file is looked up on a thread when it's first drawn, so opening it is never slowed.
    pub(super) fn catalogue_note(&mut self, ui: &mut Ui, index: usize) {
        let (id, path) = (self.docs[index].id, self.docs[index].path.clone());
        let Some(path) = path.filter(|p| p.file_name().is_some_and(|n| catalogue_hooks::worth_recognising(&n.to_string_lossy()))) else { return };
        let sources = self.catalogue.sources();
        if !self.catalogue.recognised.contains_key(&id) {
            if !sources.iter().any(|s| s.installed()) {
                return;
            }
            if self.catalogue.recognised.len() > 200 {
                self.catalogue.recognised.clear();
            }
            self.catalogue.recognised.insert(id, Recognising::Running(catalogue_hooks::start_recognising(sources.clone(), path)));
        }
        if let Some(Recognising::Running(job)) = self.catalogue.recognised.get(&id) {
            match job.result() {
                Some(found) => {
                    self.catalogue.recognised.insert(id, Recognising::Done(found.ok().flatten()));
                }
                None => {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                    return;
                }
            }
        }
        let Some(Recognising::Done(Some(found))) = self.catalogue.recognised.get(&id) else { return };
        let found = found.clone();
        let source_name = catalogue::source(&sources, found.source).map_or(found.source, |s| s.name());
        // A tape the catalogue lists for the 128K runs there, unless a catalogue has already said.
        if let Some(model) = found.model
            && self.docs[index].tape_model.catalogue.is_none()
        {
            self.docs[index].tape_model.catalogue = Some((model, source_name.to_string()));
        }
        let mut open = false;
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            open = ui.link(found.words(source_name)).on_hover_text(tr("Open its page in the catalogue")).clicked();
        });
        if open {
            self.open_catalogue_entry(found.source, found.id, &found.title);
        }
    }

    /// What a tape image read from a recording is named, when a catalogue knows what's on it.
    pub(super) fn catalogue_tape_name(&self, image: &[u8], name: &str) -> Option<String> {
        catalogue_hooks::tape_name(&self.catalogue.sources(), image, name)
    }

    /// The note under a game's name, when a catalogue has a title called the same. It's looked for on a thread once the
    /// name has stopped changing, and never blocks.
    pub(super) fn catalogue_title_note(&mut self, ctx: &Context, title: &str) -> Option<String> {
        let title = title.trim();
        let sources = self.catalogue.sources();
        if !sources.iter().any(|s| s.installed()) {
            return None;
        }
        let state = &mut self.catalogue.title_note;
        if state.as_ref().is_none_or(|(asked, _, _)| asked != title) {
            let job = catalogue_hooks::start_title_note(sources, title.to_string());
            *state = Some((title.to_string(), Some(job), None));
        }
        if let Some((_, job, note)) = state
            && let Some(running) = job
            && let Some(result) = running.result()
        {
            *note = result.ok().flatten();
            *job = None;
        }
        if job_running(state) {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        state.as_ref().and_then(|(_, _, note)| note.clone())
    }

    /// A catalogue made ready for the screenshots: the sources are as given, and the panel opens on a search.
    pub(super) fn catalogue_screenshot_step(&mut self, value: &str) {
        let mut parts = value.split(';');
        let words = parts.next().unwrap_or("");
        self.panels.catalogue = true;
        let sources = self.catalogue.sources();
        let state = self.catalogue.panel.get_or_insert_with(|| PanelState::new(sources));
        state.query = words.to_string();
        state.focus_search = false;
        let mut open = None;
        let mut fetch_first = false;
        for part in parts {
            if part == "fetch" {
                fetch_first = true;
            }
            if let Some(machine) = part.strip_prefix("machine=") {
                state.filters.machine = Some(machine.to_string());
            }
            if part == "source=scene" {
                state.filters.source = Some(crate::scene::SOURCE_ID);
            }
            if let Some(entry) = part.strip_prefix("entry=") {
                open = entry.parse::<i64>().ok();
            }
        }
        // The search and the pictures of the rows on show are waited for here, so the picture has them.
        let mut clock = Instant::now();
        for _ in 0..400 {
            clock += std::time::Duration::from_secs(1);
            state.tick(clock);
            if state.done || !state.searching() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for _ in 0..600 {
            let shown: Vec<Hit> = state.visible().iter().take(10).cloned().collect();
            let mut all = true;
            for hit in &shown {
                if let Some(screen) = hit.screen.as_ref().filter(|s| panel::is_screen(s)) {
                    state.thumbs.show((hit.source, hit.id), screen);
                    all &= state.thumbs.known(&(hit.source, hit.id));
                }
            }
            clock += std::time::Duration::from_secs(1);
            state.tick(clock);
            if all {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if let Some(id) = open {
            let from = self.catalogue.panel.as_ref().and_then(|p| p.filters.source).unwrap_or(crate::zxdb::SOURCE_ID);
            self.open_catalogue_entry(from, id, &id.to_string());
            let index = self.active;
            if let Some(tab) = self.docs[index].catalogue.as_mut() {
                for _ in 0..600 {
                    tab.page.tick();
                    let pictures: Vec<Download> = match &tab.page.content {
                        Content::Entry(entry) => entry.pictures().into_iter().take(4).cloned().collect(),
                        _ => Vec::new(),
                    };
                    let mut all = !pictures.is_empty();
                    for picture in &pictures {
                        tab.page.pictures.show((tab.page.target.source(), picture.id), picture);
                        all &= tab.page.pictures.known(&(tab.page.target.source(), picture.id));
                    }
                    if all {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                // "fetch": the first program is fetched, as Open would, and where it went is said.
                let first = match &tab.page.content {
                    Content::Entry(entry) => entry.programs().first().map(|d| (*d).clone()),
                    _ => None,
                };
                if let (true, Some(program)) = (fetch_first, first) {
                    tab.page.fetch(program, Then::Open);
                    while tab.page.fetching.is_some() {
                        if let Some(done) = tab.page.tick() {
                            eprintln!("fetched: {:?}", done.result);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
            }
        }
    }
}

// ---------- The panel ----------

fn draw_panel(ui: &mut Ui, state: &mut PanelState, textures: &HashMap<Key, egui::TextureHandle>) -> Vec<PanelAct> {
    let mut acts = Vec::new();
    if state.any_installed() {
        search_box(ui, state);
        filters(ui, state);
        updates(ui, state, &mut acts);
        results(ui, state, textures, &mut acts);
    }
    // The person's own collection is made from folders, not got: it has its own section below.
    let missing: Vec<panel::SourceInfo> = state.infos.iter().filter(|i| !i.installed && i.id != crate::collection::SOURCE_ID).cloned().collect();
    if !missing.is_empty() {
        if state.any_installed() {
            ui.separator();
            ui.label(RichText::new(tr("More catalogues to get")).strong());
        }
        for info in &missing {
            offer(ui, state, info, &mut acts);
        }
    }
    if let Some((id, title)) = state.draw_collection(ui) {
        acts.push(PanelAct::Open(crate::collection::SOURCE_ID, id, title));
    }
    ui.add_space(6.0);
    for credit in state.credits() {
        ui.label(faint(credit));
    }
    acts
}

/// A source that isn't here: what it is, its size and licence, and the button to get it.
fn offer(ui: &mut Ui, state: &PanelState, info: &panel::SourceInfo, acts: &mut Vec<PanelAct>) {
    ui.add_space(4.0);
    ui.label(RichText::new(info.name).strong());
    ui.label(info.summary.as_str());
    ui.label(faint(info.credit.clone()));
    let getting = state.getting.as_ref().filter(|g| g.source == info.id);
    match getting {
        Some(_) => {
            if let Some(fraction) = state.getting_fraction() {
                ui.add(egui::ProgressBar::new(fraction).desired_width(ui.available_width().min(300.0)));
            }
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(state.getting_words().unwrap_or_default());
                if ui.button(tr("Stop")).clicked() {
                    acts.push(PanelAct::Stop);
                }
            });
        }
        None => {
            let label = if info.size > 0 { tf!("Get {}, {}", info.name, panel::size_words(info.size)) } else { tf!("Get {}", info.name) };
            if ui.add_enabled(state.getting.is_none(), egui::Button::new(label)).on_hover_text(tr("Nothing is fetched until you ask. Limoniter keeps it in its own folder.")).clicked() {
                acts.push(PanelAct::Get(info.id));
            }
            if let Some(said) = state.said.get(info.id) {
                ui.colored_label(theme::rainbow_mistake(), said);
            }
        }
    }
}

fn search_box(ui: &mut Ui, state: &mut PanelState) {
    let field = ui.add(egui::TextEdit::singleline(&mut state.query).desired_width(f32::INFINITY).hint_text(tr("a title, an author or a publisher")));
    if state.focus_search {
        field.request_focus();
        state.focus_search = false;
    }
}

fn filters(ui: &mut Ui, state: &mut PanelState) {
    let title = if state.filters.any() { tr("Filters (on)") } else { tr("Filters") };
    egui::CollapsingHeader::new(title).id_salt("catalogue-filters").default_open(false).show(ui, |ui| {
        let sources: Vec<(&'static str, &'static str)> = state.infos.iter().filter(|i| i.installed).map(|i| (i.id, i.name)).collect();
        if sources.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(tr("Catalogue"));
                let shown = state.filters.source.and_then(|id| sources.iter().find(|(s, _)| *s == id)).map_or_else(|| tr("All").to_string(), |(_, n)| n.to_string());
                egui::ComboBox::from_id_salt("catalogue-source").selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.filters.source, None, tr("All"));
                    for (id, name) in &sources {
                        ui.selectable_value(&mut state.filters.source, Some(*id), *name);
                    }
                });
            });
        }
        let machines = state.machines();
        ui.horizontal(|ui| {
            ui.label(tr("Machine"));
            let shown = state.filters.machine.as_deref().and_then(crate::running::Machine::from_id).map_or_else(|| tr("Any").to_string(), |m| m.name().to_string());
            egui::ComboBox::from_id_salt("catalogue-machine").selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut state.filters.machine, None, tr("Any"));
                for id in machines {
                    if let Some(machine) = crate::running::Machine::from_id(id) {
                        ui.selectable_value(&mut state.filters.machine, Some(id.to_string()), machine.name());
                    }
                }
            });
        });
        let genres: Vec<String> = state.genres().to_vec();
        if !genres.is_empty() {
            ui.horizontal(|ui| {
                ui.label(tr("Genre"));
                let shown = state.filters.genre.clone().unwrap_or_else(|| tr("Any").to_string());
                egui::ComboBox::from_id_salt("catalogue-genre").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        ui.selectable_value(&mut state.filters.genre, None, tr("Any"));
                        for genre in &genres {
                            ui.selectable_value(&mut state.filters.genre, Some(genre.clone()), genre.as_str());
                        }
                    });
                });
            });
        }
        ui.horizontal(|ui| {
            ui.label(tr("Years"));
            ui.add(egui::TextEdit::singleline(&mut state.filters.from).desired_width(44.0).hint_text("1982"));
            ui.label(tr("to"));
            ui.add(egui::TextEdit::singleline(&mut state.filters.to).desired_width(44.0).hint_text("1990"));
        });
        ui.horizontal(|ui| {
            ui.label(tr("Files"));
            egui::ComboBox::from_id_salt("catalogue-availability").selected_text(state.filters.availability.words()).show_ui(ui, |ui| {
                for choice in panel::Availability::ALL {
                    ui.selectable_value(&mut state.filters.availability, choice, choice.words());
                }
            });
        });
        ui.checkbox(&mut state.filters.type_ins_only, tr("Only programs to type in from a magazine or book"));
        if state.filters.any() && ui.small_button(tr("Clear the filters")).clicked() {
            state.filters = panel::Filters::default();
        }
    });
}

/// The quiet line for a newer copy of a source, and what getting it says.
fn updates(ui: &mut Ui, state: &PanelState, acts: &mut Vec<PanelAct>) {
    for info in state.infos.iter().filter(|i| i.installed) {
        let Some(version) = state.updates.get(info.id) else { continue };
        ui.horizontal_wrapped(|ui| {
            ui.label(faint(tf!("A newer {} is out ({version}).", info.name)));
            if state.getting.is_none() && ui.small_button(tr("Update")).clicked() {
                acts.push(PanelAct::Get(info.id));
            }
        });
    }
    if let Some(getting) = &state.getting {
        let name = state.name_of(getting.source);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(faint(tf!("Getting {name}: {}", state.getting_words().unwrap_or_default())));
            if ui.small_button(tr("Stop")).clicked() {
                acts.push(PanelAct::Stop);
            }
        });
    }
}

fn results(ui: &mut Ui, state: &mut PanelState, textures: &HashMap<Key, egui::TextureHandle>, acts: &mut Vec<PanelAct>) {
    if state.query.trim().is_empty() && !state.filters.any() {
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Type a title, an author or a publisher to search.")).color(theme::text_dim()));
        return;
    }
    if let Some(problem) = &state.problem {
        ui.colored_label(theme::rainbow_mistake(), problem);
    }
    if state.searching() {
        ui.label(faint(tr("Searching\u{2026}")));
    } else if state.hits.is_empty() && state.problem.is_none() {
        ui.label(RichText::new(tr("Nothing found.")).color(theme::text_dim()));
    }
    let names: HashMap<&'static str, &'static str> = state.infos.iter().map(|i| (i.id, i.name)).collect();
    let rows = state.visible().len();
    let room = (ui.available_height() - 70.0).max(160.0);
    let mut shown: Vec<Hit> = Vec::new();
    egui::ScrollArea::vertical().id_salt("catalogue-results").max_height(room).auto_shrink([false, true]).show_rows(ui, ROW, rows, |ui, range| {
        shown = state.visible()[range].to_vec();
        for hit in &shown {
            let key = (hit.source, hit.id);
            let source_name = names.get(hit.source).copied().unwrap_or(hit.source);
            if result_row(ui, hit, source_name, textures.get(&key)) {
                acts.push(PanelAct::Open(hit.source, hit.id, hit.title.clone()));
            }
        }
    });
    // Only the rows on show have their pictures fetched.
    for hit in &shown {
        if let Some(screen) = hit.screen.as_ref().filter(|s| panel::is_screen(s)) {
            state.thumbs.show((hit.source, hit.id), screen);
        }
    }
    if state.shown < state.hits.len() {
        ui.horizontal(|ui| {
            ui.label(faint(tf!("{} of {} shown", state.shown, state.hits.len())));
            if ui.small_button(tr("Show more")).clicked() {
                state.show_more();
            }
        });
    } else if !state.hits.is_empty() {
        ui.label(faint(tf!("{} found", state.hits.len())));
    }
}

/// One result: its picture, title, and what it is. True when it's clicked.
fn result_row(ui: &mut Ui, hit: &Hit, source_name: &str, texture: Option<&egui::TextureHandle>) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW - ui.spacing().item_spacing.y), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, theme::field());
    }
    let thumb = egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 2.0), THUMB);
    match texture {
        Some(texture) => {
            egui::Image::new((texture.id(), THUMB)).paint_at(ui, thumb);
        }
        None => {
            ui.painter().rect_filled(thumb, 2.0, theme::field());
        }
    }
    let text_left = thumb.right() + 8.0;
    let clip = egui::Rect::from_min_max(egui::pos2(text_left, rect.top()), rect.right_bottom());
    let painter = ui.painter().with_clip_rect(clip);
    let font = |size: f32| egui::FontId::proportional(size);
    painter.text(egui::pos2(text_left, rect.top() + 4.0), egui::Align2::LEFT_TOP, &hit.title, font(14.0), theme::text());
    painter.text(egui::pos2(text_left, rect.top() + 24.0), egui::Align2::LEFT_TOP, panel::hit_line(hit, source_name), font(11.0), theme::text_dim());
    let third = panel::why_words(hit).or_else(|| (!hit.availability.programs_fetchable()).then(|| tr("not to be given away").to_string()));
    if let Some(third) = third {
        painter.text(egui::pos2(text_left, rect.top() + 40.0), egui::Align2::LEFT_TOP, third, font(11.0), theme::text_faint());
    }
    response.clicked()
}

// ---------- An entry's page ----------

fn draw_tab(ui: &mut Ui, tab: &mut EntryTab, devices: &[String], acts: &mut Vec<TabAct>) {
    let credit = tab.page.credit();
    egui::ScrollArea::vertical().id_salt("catalogue-page").auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(1000.0));
            if !tab.page.trail.is_empty() && ui.button(tr("\u{2190} Back")).clicked() {
                acts.push(TabAct::Back);
            }
            fetch_line(ui, tab, acts);
            match &tab.page.content {
                Content::Loading => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Looking it up\u{2026}"));
                    });
                }
                Content::Failed(why) => {
                    ui.colored_label(theme::rainbow_mistake(), why);
                }
                Content::Label(label) => label_page(ui, label, acts),
                Content::Entry(_) => entry_page(ui, tab, devices, acts),
            }
            ui.add_space(14.0);
            ui.separator();
            ui.label(faint(credit));
        });
    });
}

fn fetch_line(ui: &mut Ui, tab: &EntryTab, acts: &mut Vec<TabAct>) {
    if let Some(fetching) = &tab.page.fetching {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tf!("Fetching {}: {}", fetching.download.name, fetching.job.progress.describe()));
            if ui.button(tr("Stop")).clicked() {
                acts.push(TabAct::Stop);
            }
        });
        if let Some(fraction) = fetching.job.progress.fraction() {
            ui.add(egui::ProgressBar::new(fraction).desired_width(300.0));
        }
    }
    if let Some(said) = &tab.page.said {
        ui.colored_label(theme::rainbow_mistake(), said);
    }
}

fn label_page(ui: &mut Ui, label: &catalogue::Label, acts: &mut Vec<TabAct>) {
    ui.heading(&label.name);
    let mut line: Vec<String> = Vec::new();
    line.extend(label.kind.clone());
    line.extend(label.country.clone());
    if !line.is_empty() {
        ui.label(RichText::new(line.join(" \u{B7} ")).color(theme::text_dim()));
    }
    for address in [&label.site, &label.wikipedia].into_iter().flatten() {
        ui.hyperlink(address);
    }
    ui.add_space(8.0);
    ui.label(RichText::new(tf!("Works ({})", label.works.len())).strong());
    for work in &label.works {
        ui.horizontal(|ui| {
            let year = work.year.map(|y| y.to_string()).unwrap_or_default();
            ui.label(RichText::new(format!("{year:>4}")).monospace().color(theme::text_dim()));
            if ui.link(&work.title).clicked() {
                acts.push(TabAct::Go(Target::Entry(work.source, work.id)));
            }
            if let Some(machine) = &work.machine {
                ui.label(faint(machine.clone()));
            }
        });
    }
}

fn entry_page(ui: &mut Ui, tab: &mut EntryTab, devices: &[String], acts: &mut Vec<TabAct>) {
    let EntryTab { page, textures } = tab;
    let Content::Entry(entry) = &page.content else { return };
    let source = page.target.source();
    let busy = page.fetching.is_some();
    ui.heading(&entry.title);
    let mut line: Vec<String> = Vec::new();
    line.extend(entry.year.map(|y| y.to_string()));
    line.extend(entry.machine.clone());
    line.extend(entry.genre.clone());
    if !line.is_empty() {
        ui.label(RichText::new(line.join(" \u{B7} ")).color(theme::text_dim()));
    }
    ui.add_space(6.0);

    // Screens and inlays, fetched one at a time as they come into view.
    let pictures = entry.pictures();
    if !pictures.is_empty() {
        egui::ScrollArea::horizontal().id_salt("catalogue-pictures").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                for picture in pictures.iter().take(24) {
                    let key = (source, picture.id);
                    ui.vertical(|ui| {
                        let size = egui::vec2(256.0, 192.0);
                        match textures.get(&key) {
                            Some(texture) => {
                                let scale = (256.0 / texture.size_vec2().x).min(192.0 / texture.size_vec2().y).max(0.01);
                                let shown = texture.size_vec2() * scale;
                                ui.add(egui::Image::new((texture.id(), shown)));
                            }
                            None => {
                                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                                ui.painter().rect_filled(rect, 3.0, theme::field());
                                if ui.is_rect_visible(rect) && picture.fetchable {
                                    page.pictures.show(key, picture);
                                }
                                if !picture.fetchable {
                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, tr("not offered"), egui::FontId::proportional(12.0), theme::text_faint());
                                } else if page.pictures.known(&key) {
                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, tr("can't be shown here"), egui::FontId::proportional(12.0), theme::text_faint());
                                }
                            }
                        }
                        ui.label(faint(picture.kind_text.clone()));
                    });
                }
            });
        });
        ui.add_space(6.0);
    }

    // Details.
    egui::Grid::new("catalogue-details").num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
        let row = |ui: &mut Ui, name: &str, value: String| {
            if !value.is_empty() {
                ui.label(RichText::new(name).color(theme::text_dim()));
                ui.label(value);
                ui.end_row();
            }
        };
        row(ui, tr("Machine"), entry.machine.clone().unwrap_or_default());
        row(ui, tr("Year"), entry.year.map(|y| y.to_string()).unwrap_or_default());
        row(ui, tr("Genre"), entry.genre.clone().unwrap_or_default());
        row(ui, tr("Players"), entry.players.map(|p| p.to_string()).unwrap_or_default());
        row(ui, tr("Language"), entry.language.clone().unwrap_or_default());
        row(ui, tr("Availability"), entry.availability.text.clone());
        if !entry.aliases.is_empty() {
            row(ui, tr("Also known as"), entry.aliases.join(", "));
        }
    });
    if let Some(words) = pages::denied_words(entry) {
        ui.add_space(4.0);
        ui.colored_label(theme::rainbow_mistake(), words);
    }

    // Who made it, and who published it.
    if !entry.authors.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Authors")).strong());
        for credit in &entry.authors {
            ui.horizontal_wrapped(|ui| {
                if ui.link(&credit.label.name).on_hover_text(tr("Their other works")).clicked() {
                    acts.push(TabAct::Go(Target::Label(source, credit.label.id)));
                }
                if let Some(team) = &credit.team {
                    ui.label(faint(tr("of")));
                    if ui.link(&team.name).clicked() {
                        acts.push(TabAct::Go(Target::Label(source, team.id)));
                    }
                }
                if !credit.roles.is_empty() {
                    ui.label(faint(credit.roles.join(", ")));
                }
            });
        }
    }
    if !entry.releases.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Releases")).strong());
        for release in &entry.releases {
            ui.horizontal_wrapped(|ui| {
                let when = catalogue::date_words(release.year, release.month, release.day);
                ui.label(RichText::new(if release.number == 0 { tr("Original").to_string() } else { tf!("Re-release {}", release.number) }).color(theme::text_dim()));
                if !when.is_empty() {
                    ui.label(when);
                }
                for publisher in &release.publishers {
                    if ui.link(&publisher.name).on_hover_text(tr("Their other works")).clicked() {
                        acts.push(TabAct::Go(Target::Label(source, publisher.id)));
                    }
                }
                if let Some(price) = &release.price {
                    ui.label(faint(price.clone()));
                }
            });
        }
    }

    // Files.
    let offers = pages::offers(entry);
    if !offers.is_empty() {
        ui.add_space(8.0);
        egui::CollapsingHeader::new(RichText::new(tf!("Files ({})", offers.len())).strong()).id_salt("catalogue-files").default_open(true).show(ui, |ui| {
            for offer in &offers {
                let d = &offer.download;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&d.kind_text).color(theme::text_dim()));
                    ui.label(&d.name);
                    let mut more: Vec<String> = Vec::new();
                    more.extend(d.machine.clone());
                    more.extend(d.size.map(panel::size_words));
                    more.extend(d.comments.clone());
                    if !more.is_empty() {
                        ui.label(faint(more.join(" \u{B7} ")));
                    }
                    if let Some(why) = &offer.why_not {
                        ui.label(faint(why.clone()));
                        return;
                    }
                    file_buttons(ui, d, None, offer.run, offer.send, busy, devices, acts);
                });
            }
        });
    }

    // From a checksum list's demo or music disk to the demoscene archive, which has such files.
    if crate::scene_find::wanted(entry).is_some() {
        scene_section(ui, &page.finder, acts);
    }

    // The person's own copies.
    if !page.owned.is_empty() {
        ui.add_space(8.0);
        egui::CollapsingHeader::new(RichText::new(tf!("In your collection ({})", page.owned.len())).strong()).id_salt("catalogue-owned").default_open(true).show(ui, |ui| {
            for d in &page.owned {
                ui.horizontal_wrapped(|ui| {
                    ui.label(&d.name);
                    ui.label(faint(d.link.clone()));
                    let kind = d.kind;
                    file_buttons(ui, d, Some(crate::collection::SOURCE_ID), matches!(kind, catalogue::FileKind::Tape | catalogue::FileKind::Snapshot | catalogue::FileKind::Disk), kind.is_program(), busy, devices, acts);
                });
            }
        });
    }

    // Magazines.
    if !entry.references.is_empty() {
        ui.add_space(8.0);
        egui::CollapsingHeader::new(RichText::new(tf!("In magazines ({})", entry.references.len())).strong()).id_salt("catalogue-references").default_open(entry.references.len() <= 12).show(ui, |ui| {
            for (kind, list) in pages::grouped_references(entry) {
                ui.label(RichText::new(kind).color(theme::text_dim()));
                for reference in list {
                    reference_row(ui, reference, busy, acts);
                }
            }
        });
    }

    // Related entries, remakes and notes.
    if !entry.relations.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Related")).strong());
        for relation in &entry.relations {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&relation.kind).color(theme::text_dim()));
                if ui.link(&relation.title).clicked() {
                    acts.push(TabAct::Go(Target::Entry(source, relation.entry)));
                }
            });
        }
    }
    if !entry.remakes.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Remakes")).strong());
        for remake in &entry.remakes {
            ui.horizontal_wrapped(|ui| {
                match &remake.url {
                    Some(url) => ui.hyperlink_to(&remake.title, url),
                    None => ui.label(&remake.title),
                };
                let more: Vec<String> = [remake.authors.clone(), remake.platforms.clone(), remake.years.clone()].into_iter().flatten().collect();
                if !more.is_empty() {
                    ui.label(faint(more.join(" \u{B7} ")));
                }
            });
        }
    }
    if !entry.notes.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Notes")).strong());
        for note in &entry.notes {
            ui.label(RichText::new(&note.kind).color(theme::text_dim()));
            ui.label(&note.text);
        }
    }
}

/// "Find it in the demoscene archive": a button, and once pressed the productions that may be the same, each with what
/// agrees. Nothing is called a match: the person opens one and sees for themselves.
fn scene_section(ui: &mut Ui, finder: &crate::scene_find::Finder, acts: &mut Vec<TabAct>) {
    use crate::scene_find::Finder;
    ui.add_space(8.0);
    ui.label(RichText::new(tr("Demoscene archive")).strong());
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!finder.busy(), egui::Button::new(tr("Find it in the demoscene archive")).small()).on_hover_text(tr("Asks Pouët and scene.org for productions like this one, once, now")).clicked() {
            acts.push(TabAct::FindScene);
        }
        if finder.busy() {
            ui.spinner();
        }
    });
    match finder {
        Finder::Failed(why) => {
            ui.colored_label(theme::rainbow_mistake(), why);
        }
        Finder::Done(found) if found.is_empty() => {
            ui.label(faint(tr("Nothing in the archive has this title or its group.")));
        }
        Finder::Done(found) => {
            ui.label(faint(tr("These may be the same: open one to see. Limoniter doesn't say any of them is.")));
            for candidate in found {
                ui.horizontal_wrapped(|ui| {
                    if ui.link(&candidate.hit.title).clicked() {
                        acts.push(TabAct::Go(Target::Entry(candidate.hit.source, candidate.hit.id)));
                    }
                    let mut more: Vec<String> = Vec::new();
                    more.extend(candidate.hit.publisher.clone());
                    more.extend(candidate.hit.year.map(|y| y.to_string()));
                    more.extend(candidate.hit.machine.clone());
                    ui.label(faint(more.join(" \u{B7} ")));
                    ui.label(RichText::new(candidate.words()).color(theme::text_dim()));
                });
            }
        }
        _ => {}
    }
}

/// The buttons of one file: Open, Run and Send to device. `from` names the source the file is fetched from when that
/// isn't the page's own (the person's collection).
#[allow(clippy::too_many_arguments)]
fn file_buttons(ui: &mut Ui, d: &Download, from: Option<&'static str>, run: bool, send: bool, busy: bool, devices: &[String], acts: &mut Vec<TabAct>) {
    let fetch = |then| match from {
        Some(source) => TabAct::FetchFrom(source, Box::new(d.clone()), then),
        None => TabAct::Fetch(Box::new(d.clone()), then),
    };
    let (open_tip, run_tip) = if from.is_some() { (tr("Opens your copy in Limoniter"), tr("Runs your copy on the machine it's for")) } else { (tr("Fetches it and opens it in Limoniter"), tr("Fetches it and runs it on the machine it's for")) };
    if ui.add_enabled(!busy, egui::Button::new(tr("Open")).small()).on_hover_text(open_tip).clicked() {
        acts.push(fetch(Then::Open));
    }
    if run && ui.add_enabled(!busy, egui::Button::new(tr("Run")).small()).on_hover_text(run_tip).clicked() {
        acts.push(fetch(Then::Run));
    }
    if send && !devices.is_empty() {
        let button = ui.add_enabled(!busy, egui::Button::new(tr("Send to device\u{2026}")).small());
        crate::fit::popup_menu(&button, |ui| {
            for (n, name) in devices.iter().enumerate() {
                if ui.button(name).clicked() {
                    acts.push(fetch(Then::Send(n)));
                    ui.close();
                }
            }
        });
    }
}

/// One magazine reference: where, and the buttons for its page's scan and its issue's PDF.
fn reference_row(ui: &mut Ui, reference: &Reference, busy: bool, acts: &mut Vec<TabAct>) {
    ui.horizontal_wrapped(|ui| {
        let when = catalogue::date_words(reference.year, reference.month, None);
        let mut text = format!("{} {}", reference.magazine, reference.issue);
        if !when.is_empty() {
            text += &format!(" ({when})");
        }
        if reference.page > 0 {
            text += &tf!(", page {}", reference.page);
        }
        ui.label(text);
        if reference.page_url.is_some() && ui.add_enabled(!busy, egui::Button::new(tr("Open page")).small()).on_hover_text(tr("Fetches the scan of this page and opens it")).clicked() {
            acts.push(TabAct::Fetch(Box::new(pages::plain_download(&pages::issue_file_name(reference, true), reference.page_url.as_deref().unwrap_or_default())), Then::Open));
        }
        if reference.issue_pdf.is_some() && ui.add_enabled(!busy, egui::Button::new(tr("Open issue")).small()).on_hover_text(tr("Fetches the whole issue as a PDF (it can be large; it's kept for next time) and opens it")).clicked() {
            let page = (reference.page > 0).then_some(reference.page);
            acts.push(TabAct::Fetch(Box::new(pages::plain_download(&pages::issue_file_name(reference, false), reference.issue_pdf.as_deref().unwrap_or_default())), Then::OpenIssue(page)));
        }
    });
}

#[cfg(test)]
#[path = "catalogue_host_tests.rs"]
mod tests;

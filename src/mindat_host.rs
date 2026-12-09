//! The window's side of mindat.org on the map: the locality search box and its results in the map's toolbar, and
//! Edit with Limoniter (File, Open mindat link, the box that asks before anything is fetched, the tab a locality's
//! boundary is edited in, with its parent's outline for reference, and sending it back). The talking to mindat is in
//! `mindat`, `mindat_edit` and `mindat_web`.

use super::*;
use crate::geo_formats::Feat;
use crate::geo_scene::Scene;
use crate::mindat::{Fetched, Finder, Locality, Purpose, Status};
use crate::mindat_edit::{Handoff, Link, Sent};
use crate::mindat_web::{Answer, HttpWeb, Progress, Server, Web};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Slot<T> = Arc<Mutex<Option<T>>>;

fn lock<T>(slot: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A map's outline for reference: its scene for drawing, and what it is.
pub(super) struct Reference {
    scene: Scene,
    name: String,
    bbox: Option<[f64; 4]>,
}

/// A tab a locality's boundary is being edited in, for mindat.
pub(super) struct EditTab {
    server: Server,
    token: String,
    handoff: Handoff,
    reference: Option<Reference>,
    /// What fetching the parent's outline said, if it couldn't be.
    reference_note: Option<String>,
    /// Where to look the first time it's drawn, when there's no boundary yet.
    fit: Option<[f64; 4]>,
    sending: Option<Slot<Result<Sent, String>>>,
    /// The last send's outcome, in a few words, for the bar.
    last: Option<(String, bool)>,
}

impl EditTab {
    /// Where to look, the first time the map is drawn.
    pub(super) fn take_fit(&mut self) -> Option<[f64; 4]> {
        self.fit.take()
    }
}

/// The Open mindat link box.
#[derive(Default)]
struct LinkBox {
    text: String,
    problem: String,
    /// The settings Edit with Limoniter needs that aren't on yet, offered in the box. Worked out when the box opens
    /// (not each frame: asking Windows' registry is slow), and kept showing once turned on, ticked.
    setup: LinkSetup,
}

/// What the Open mindat link box offers to set up.
#[derive(Default)]
struct LinkSetup {
    /// limoniter:// links don't open this copy yet (Windows only), and whether they do now.
    offer_links: bool,
    links_on: bool,
    /// mindat's test server isn't allowed yet, and whether it is now.
    offer_test: bool,
    test_on: bool,
    status: String,
}

impl LinkSetup {
    fn now() -> Self {
        let links_on = crate::associations::links_registered();
        let test_on = crate::mindat_web::test_server_allowed();
        LinkSetup { offer_links: cfg!(windows) && !links_on, links_on, offer_test: !test_on, test_on, status: String::new() }
    }
}

/// The box that asks before a link's locality is fetched.
struct Confirm {
    link: Link,
    server: Server,
    fetching: Option<Slot<Result<Opened, String>>>,
    problem: String,
}

/// What a link brought: the locality to edit, its parent's outline, and anything to tell about that outline.
struct Opened {
    handoff: Handoff,
    parent: Option<Vec<Feat>>,
    note: Option<String>,
}

/// What a send said, shown in a box of its own.
struct AnswerBox {
    doc: u64,
    name: String,
    result: Result<Sent, String>,
}

#[derive(Default)]
pub(super) struct MindatHost {
    /// Each map's locality search, made while online map services are on and dropped when they're turned off.
    finders: HashMap<u64, Finder>,
    /// Tabs a boundary is edited in, by document.
    pub(super) edits: HashMap<u64, EditTab>,
    link_box: Option<LinkBox>,
    confirm: Option<Confirm>,
    answer: Option<AnswerBox>,
    /// Only for screenshots: a made-up mindat answers, never the network.
    pretend: bool,
    /// A screenshot step waiting for its map.
    shot: Option<String>,
}

impl MindatHost {
    fn web(&self) -> Arc<dyn Web> {
        if self.pretend { Arc::new(Pretend) } else { Arc::new(HttpWeb) }
    }

    /// The map's search, under the same rule as the other online services: nothing is made while they're off.
    pub(super) fn finder_for(&mut self, id: u64, online: bool) {
        if !online {
            self.finders.clear();
            return;
        }
        if !self.finders.contains_key(&id) {
            let web = self.web();
            let test = !self.pretend && crate::mindat_web::test_server_allowed();
            let folder = if self.pretend { None } else { crate::settings::data_folder().map(|f| f.join("mindat-outlines")) };
            let mut finder = Finder::new(web, Server::for_search(test), folder.as_deref());
            if self.shot.as_deref() == Some("mindat-search") {
                self.shot = None;
                finder.query = "Tsumeb".into();
                finder.search_now();
            }
            self.finders.insert(id, finder);
        }
    }

    pub(super) fn finder(&mut self, id: u64) -> Option<&mut Finder> {
        self.finders.get_mut(&id)
    }

    /// Moves a map's search on, and keeps the window drawing while anything's going.
    pub(super) fn tick(&mut self, id: u64, ctx: &Context) {
        if let Some(f) = self.finders.get_mut(&id) {
            f.tick(std::time::Instant::now());
            if f.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
    }

    /// The credit to show on a map: mindat's, if it's a boundary being edited or holds mindat's outlines.
    pub(super) fn credits(&self, id: u64, from_mindat: bool) -> Vec<&'static crate::geo_layers::Layer> {
        if from_mindat || self.edits.contains_key(&id) { vec![&crate::geo_layers::MINDAT_LOCALITIES] } else { Vec::new() }
    }

    /// The outline to draw for reference on a map, if it has one.
    pub(super) fn reference(&mut self, id: u64) -> Option<&mut Scene> {
        self.edits.get_mut(&id).and_then(|e| e.reference.as_mut()).map(|r| &mut r.scene)
    }
}

/// The search box, beside the place search. Gives whether Enter was pressed in it.
pub(super) fn search_box(ui: &mut Ui, finder: &mut Finder) {
    let response = ui.add(egui::TextEdit::singleline(&mut finder.query).hint_text(crate::i18n::tr("mindat.org locality")).desired_width(150.0));
    response.clone().on_hover_text(crate::i18n::tr("Search mindat.org's locality outlines by name (2 letters or more) or by number; the search goes once typing stops"));
    if response.changed() {
        finder.typed(std::time::Instant::now());
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && crate::mindat::asked(&finder.query).is_some() {
        finder.search_now();
    }
}

/// What was chosen from the results.
pub(super) enum Choice {
    Fetch(Locality, Purpose),
    Show([f64; 4]),
}

/// The search's results under the toolbar, with paging and the outline being fetched.
pub(super) fn search_results(ui: &mut Ui, finder: &mut Finder) -> Option<Choice> {
    let mut choice = None;
    if let Some((locality, (got, total))) = finder.fetching() {
        let name = locality.name.clone();
        ui.horizontal(|ui| {
            ui.spinner();
            let mb = |n: u64| n as f64 / 1_048_576.0;
            match total {
                Some(total) if total > 0 => {
                    ui.label(crate::i18n::tf!("Fetching the outline of {name}: {:.1} of {:.1} MB", mb(got), mb(total)));
                    ui.add(egui::ProgressBar::new((got as f32 / total as f32).min(1.0)).desired_width(160.0));
                }
                _ => {
                    ui.label(crate::i18n::tf!("Fetching the outline of {name}: {:.1} MB", mb(got)));
                }
            }
        });
    }
    let status = finder.status().clone();
    let mut close = false;
    match &status {
        Status::Idle => return choice,
        Status::TooShort => {
            ui.label(RichText::new(crate::i18n::tf!("Type {} letters or more, or a locality's number.", crate::mindat::SHORTEST)).color(theme::text_faint()));
            return choice;
        }
        Status::Searching => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(crate::i18n::tr("Searching mindat.org\u{2026}")).color(theme::text_faint()));
            });
            return choice;
        }
        Status::Failed(why) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tf!("The mindat.org search failed: {}", why)).color(theme::rainbow_mistake()));
                close = ui.small_button("\u{2715}").on_hover_text(crate::i18n::tr("Close the results")).clicked();
            });
        }
        Status::Found { page, .. } => {
            ui.horizontal_wrapped(|ui| {
                if page.results.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("No mindat.org locality with an outline has that name.")).color(theme::text_faint()));
                } else {
                    let (from, to) = (page.offset + 1, page.offset + page.results.len() as u64);
                    ui.label(RichText::new(crate::i18n::tf!("Localities {from}\u{2013}{to} of {}", page.total)).color(theme::text_faint()));
                }
                if ui.add_enabled(page.offset > 0, Button::new("\u{2190}").small()).on_hover_text(crate::i18n::tr("The previous ones")).clicked() {
                    finder.page(page.offset.saturating_sub(crate::mindat::PAGE));
                }
                if ui.add_enabled(page.more, Button::new("\u{2192}").small()).on_hover_text(crate::i18n::tr("The next ones")).clicked() {
                    finder.page(page.offset + page.results.len() as u64);
                }
                close = ui.small_button("\u{2715}").on_hover_text(crate::i18n::tr("Close the results")).clicked();
                if ui.add(Button::new(RichText::new(crate::mindat::CREDIT).small()).frame(false)).on_hover_text(crate::i18n::tr("Locality outlines from mindat.org: open mindat.org")).clicked() {
                    let _ = crate::platform::open_web_page(crate::mindat::CREDIT_LINK);
                }
            });
            let busy = finder.fetching().is_some();
            egui::ScrollArea::vertical().max_height(150.0).id_salt("mindat-results").show(ui, |ui| {
                for locality in &page.results {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy, Button::new(crate::i18n::tr("Open as a new map")).small()).on_hover_text(crate::i18n::tr("Fetch this locality's outline into a map of its own")).clicked() {
                            choice = Some(Choice::Fetch(locality.clone(), Purpose::NewMap));
                        }
                        if ui.add_enabled(!busy, Button::new(crate::i18n::tr("Add to this map")).small()).on_hover_text(crate::i18n::tr("Fetch this locality's outline and add it to this map as a feature (Undo takes it out)")).clicked() {
                            choice = Some(Choice::Fetch(locality.clone(), Purpose::AddHere));
                        }
                        let tip = format!("{}\n{}\n{}", locality.path, locality.url, crate::i18n::tr("Click to show where it is"));
                        let name = ui.add(egui::Label::new(RichText::new(&locality.name).strong()).sense(egui::Sense::click())).on_hover_text(tip);
                        if name.clicked()
                            && let Some(b) = locality.bbox
                        {
                            choice = Some(Choice::Show(b));
                        }
                        let place = locality.path.strip_prefix(&locality.name).map_or(locality.path.as_str(), |rest| rest.trim_start_matches([',', ' ']));
                        if !place.is_empty() {
                            ui.add(egui::Label::new(RichText::new(place).color(theme::text_dim())).truncate());
                        }
                        ui.label(RichText::new(&locality.geometry).small().color(theme::text_faint()));
                        if locality.estimated {
                            ui.label(RichText::new(crate::i18n::tr("estimated")).small().color(theme::change_unsaved())).on_hover_text(crate::i18n::tr("mindat.org says this outline is approximate"));
                        }
                        if locality.bounds_only {
                            ui.label(RichText::new(crate::i18n::tr("box only")).small().color(theme::change_unsaved())).on_hover_text(crate::i18n::tr("mindat.org only has this locality's bounding box"));
                        }
                    });
                }
            });
        }
    }
    if close {
        finder.close();
    }
    choice
}

/// What to do with an outline that has come.
pub(super) enum Came {
    /// Tell the person this.
    Said(String),
    /// Open a new map: its name, text and notes.
    NewTab(String, String, Vec<String>),
    /// Add these features to the map in front, with these notes.
    Add(Vec<Feat>, Vec<String>),
}

/// Where a fetched outline goes: a new map, or the map in front as a feature (one Undo), or why it didn't come.
pub(super) fn outline_came(locality: &Locality, purpose: Purpose, result: Result<Fetched, String>) -> Came {
    match result {
        Err(why) => Came::Said(crate::i18n::tf!("The outline of {} couldn't be fetched: {why}", locality.name)),
        Ok(Fetched::NoOutline(said)) => Came::Said(said),
        Ok(Fetched::Outline(outline)) => {
            let notes = crate::mindat::notes(&outline, locality);
            if purpose == Purpose::AddHere {
                return Came::Add(outline.feats, notes);
            }
            let name = outline.feats.iter().find_map(|f| f.props.get("name").and_then(|v| v.as_str()).map(str::to_string)).unwrap_or_else(|| locality.name.clone());
            Came::NewTab(format!("{}.geojson", crate::mindat::file_name(&name)), crate::geo_formats::collection_text(&outline.feats), notes)
        }
    }
}

/// What the bar of a tab being edited for mindat asks for.
#[derive(Default)]
pub(super) struct BarAsks {
    pub send: bool,
    pub copy: bool,
}

/// The bar across the top of a tab whose boundary is being edited for mindat: what and for whom, how long the link
/// lasts, Send to mindat and Save a copy, and the parent's outline explained.
pub(super) fn edit_bar(ui: &mut Ui, edit: &mut EditTab) -> BarAsks {
    let mut asks = BarAsks::default();
    let sending = edit.sending.is_some();
    egui::Frame::new().fill(theme::mix(theme::editor_back(), theme::accent(), 0.12)).inner_margin(egui::Margin::symmetric(8, 4)).corner_radius(4.0).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(crate::i18n::tf!("Editing the boundary of {} for {}", edit.handoff.name, edit.server.host)).strong()).on_hover_text(edit.handoff.path.as_str());
            if edit.server.host != crate::mindat_web::LIVE_HOST {
                ui.label(RichText::new(crate::i18n::tr("(mindat's test server)")).color(theme::change_unsaved()));
            }
            if ui.add_enabled(!sending, Button::new(crate::i18n::tr("Send to mindat"))).on_hover_text(crate::i18n::tr("Ctrl+S. Every polygon on this map goes back to the mindat page as one boundary; check it on the map there and save the page")).clicked() {
                asks.send = true;
            }
            if ui.button(crate::i18n::tr("Save a copy\u{2026}")).on_hover_text(crate::i18n::tr("Keep this map as a GeoJSON file of your own")).clicked() {
                asks.copy = true;
            }
            if sending {
                ui.spinner();
                ui.label(crate::i18n::tr("Sending\u{2026}"));
            }
            let now = chrono::Utc::now().timestamp();
            let until = crate::mindat_edit::local_time(&edit.handoff.expires).unwrap_or_else(|| edit.handoff.expires.clone());
            match crate::mindat_edit::seconds_of(&edit.handoff.expires).map(|at| crate::mindat_edit::time_left(at, now)) {
                Some(Some(left)) => {
                    ui.label(RichText::new(crate::i18n::tf!("The link lasts until {until} ({left} left)")).color(theme::text_faint()));
                }
                Some(None) => {
                    ui.label(RichText::new(crate::i18n::tf!("The link ran out at {until}: start again from the mindat page, or save a copy")).color(theme::rainbow_mistake()));
                }
                None => {}
            }
        });
        if let Some(reference) = &edit.reference {
            ui.label(RichText::new(crate::i18n::tf!("Dashed: {}, the locality it's in, for reference. It can't be picked or changed.", reference.name)).color(theme::text_faint()));
        } else if let Some(note) = &edit.reference_note {
            ui.label(RichText::new(note.as_str()).color(theme::text_faint()));
        }
        if !edit.handoff.has_boundary && edit.last.is_none() {
            ui.label(RichText::new(crate::i18n::tr("There's no boundary yet: draw one with the Polygon tool.")).color(theme::text_faint()));
        }
        if let Some((said, ok)) = &edit.last {
            ui.label(RichText::new(said.as_str()).color(if *ok { theme::text_dim() } else { theme::rainbow_mistake() }));
        }
    });
    if sending {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    asks
}

/// A tab's name has no .geojson at the end, so it's told it's GeoJSON for the map to be shown (once the grammars
/// have loaded, which they may not have when a link starts Limoniter).
fn mark_geojson(doc: &mut Document) {
    if let Some(geojson) = crate::highlight::syntax_named(crate::highlight::GEOJSON) {
        doc.set_language(Language::Named(geojson));
    }
}

/// Fetches what a link names: the locality, then its parent's outline (a parent with none, or that can't be
/// fetched, still opens the locality).
fn fetch_opened(web: &dyn Web, server: &Server, token: &str) -> Result<Opened, String> {
    let handoff = crate::mindat_edit::parse_get(&web.get(&crate::mindat_edit::get_url(server, token), None)?)?;
    let (mut parent, mut note) = (None, None);
    if let Some(id) = handoff.parent_id {
        match web.get(&crate::mindat_edit::parent_url(server, id), None).and_then(|a| crate::mindat_edit::parse_parent(&a, id)) {
            Ok(Some(feats)) => parent = Some(feats),
            Ok(None) => {}
            Err(why) => note = Some(crate::i18n::tf!("The outline of the locality it's in couldn't be fetched: {why}")),
        }
    }
    Ok(Opened { handoff, parent, note })
}

impl Limoniter {
    /// File, Open mindat link: a box to paste a link in, for when the browser doesn't hand it over.
    pub(super) fn open_mindat_link_box(&mut self) {
        self.geo.mindat.link_box = Some(LinkBox { setup: LinkSetup::now(), ..LinkBox::default() });
    }

    /// A limoniter:// link given to Limoniter (on its command line, from a second Limoniter, or pasted). Nothing is
    /// fetched yet: a link that's wrong or for another server is said to be so, and a good one is asked about.
    pub(super) fn take_mindat_link(&mut self, text: &str) {
        let checked = crate::mindat_edit::parse_link(text).and_then(|link| {
            let test = self.geo.mindat.pretend || crate::mindat_web::test_server_allowed();
            crate::mindat_web::allowed(&link.host, test).map(|server| (link, server))
        });
        match checked {
            Ok((link, server)) => {
                // The same link again (a second click on the page) brings its tab to the front.
                let open = self.geo.mindat.edits.iter().find(|(_, e)| e.token == link.token && e.server == server).map(|(id, _)| *id);
                if let Some(index) = open.and_then(|id| self.docs.iter().position(|d| d.id == id)) {
                    self.active = index;
                    self.pending_focus = true;
                    return;
                }
                self.geo.mindat.link_box = None;
                self.geo.mindat.confirm = Some(Confirm { link, server, fetching: None, problem: String::new() });
            }
            Err(problem) => self.geo.mindat.link_box = Some(LinkBox { text: text.trim().to_string(), problem, setup: LinkSetup::now() }),
        }
    }

    /// Opens a fetched locality as a map tab of its own, named after it.
    fn open_mindat_edit(&mut self, server: Server, token: String, opened: Opened) {
        let Opened { handoff, parent, note } = opened;
        let name = crate::i18n::tf!("{} \u{2014} mindat.org", handoff.name);
        self.open_geojson_tab(name, handoff.text.clone(), &[]);
        let doc = &mut self.docs[self.active];
        mark_geojson(doc);
        let id = doc.id;
        let reference = parent.map(|feats| {
            let name = feats.iter().find_map(|f| f.props.get("name").and_then(|v| v.as_str()).map(str::to_string)).unwrap_or_else(|| crate::i18n::tr("the parent locality").to_string());
            let geo = crate::geojson::parse(&crate::geo_formats::collection_text(&feats));
            Reference { scene: Scene::new(&geo), name, bbox: geo.bbox }
        });
        // With no boundary yet, the map starts on the parent, where the new one will be drawn.
        let fit = if handoff.has_boundary { None } else { reference.as_ref().and_then(|r| r.bbox) };
        self.geo.mindat.edits.insert(id, EditTab { server, token, handoff, reference, reference_note: note, fit, sending: None, last: None });
    }

    /// Whether the tab is one whose boundary is being edited for mindat, with no file of its own (so Ctrl+S sends it).
    pub(super) fn sends_to_mindat(&self, index: usize) -> bool {
        self.docs.get(index).is_some_and(|d| d.path.is_none() && self.geo.mindat.edits.contains_key(&d.id))
    }

    pub(super) fn is_mindat_edit(&self, index: usize) -> bool {
        self.docs.get(index).is_some_and(|d| self.geo.mindat.edits.contains_key(&d.id))
    }

    /// Send to mindat: the map's polygons, unioned, go back to the mindat page (on a thread of its own).
    pub(super) fn mindat_send(&mut self, index: usize) {
        let Some(doc) = self.docs.get(index) else { return };
        let id = doc.id;
        let text = Self::geo_source(doc);
        let web = self.geo.mindat.web();
        let Some(edit) = self.geo.mindat.edits.get_mut(&id) else { return };
        if edit.sending.is_some() {
            return;
        }
        let Some(text) = text else {
            edit.last = Some((crate::i18n::tr("This map is too large to send.").to_string(), false));
            return;
        };
        let slot: Slot<Result<Sent, String>> = Arc::new(Mutex::new(None));
        let (put, server, token, handoff) = (slot.clone(), edit.server.clone(), edit.token.clone(), edit.handoff.clone());
        std::thread::spawn(move || *lock(&put) = Some(crate::mindat_edit::send(&*web, &server, &token, &handoff, &text)));
        edit.sending = Some(slot);
        edit.last = None;
    }

    /// Save a copy of a tab being edited for mindat, as a GeoJSON file named after the locality.
    pub(super) fn mindat_save_copy(&mut self, index: usize) -> bool {
        let Some(name) = self.docs.get(index).and_then(|d| self.geo.mindat.edits.get(&d.id)).map(|e| e.handoff.name.clone()) else { return false };
        match Self::ask_save_path(format!("{}.geojson", crate::mindat::file_name(&name))) {
            Some(path) => self.write_to(index, &path),
            None => false,
        }
    }

    /// The boxes of mindat's links and sends, each frame: the Open mindat link box, the one asking before a link's
    /// locality is fetched, and what a send said. Also takes in sends that have finished, wherever the tab is.
    pub(super) fn mindat_windows(&mut self, ctx: &Context) {
        // Tabs that have closed take their edits and searches with them.
        if !self.geo.mindat.edits.is_empty() || !self.geo.mindat.finders.is_empty() {
            let open: Vec<u64> = self.docs.iter().map(|d| d.id).collect();
            self.geo.mindat.edits.retain(|id, _| open.contains(id));
            self.geo.mindat.finders.retain(|id, _| open.contains(id));
            // A tab opened before the grammars had loaded is told what it is once they have.
            for doc in &mut self.docs {
                if self.geo.mindat.edits.contains_key(&doc.id) && doc.language == Language::Auto {
                    mark_geojson(doc);
                }
            }
        }
        self.mindat_sends_done(ctx);
        self.mindat_link_window(ctx);
        self.mindat_confirm_window(ctx);
        self.mindat_answer_window(ctx);
    }

    fn mindat_sends_done(&mut self, ctx: &Context) {
        let mut answered = None;
        for (id, edit) in &mut self.geo.mindat.edits {
            let Some(slot) = &edit.sending else { continue };
            let Some(result) = lock(slot).take() else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                continue;
            };
            edit.sending = None;
            let time = chrono::Local::now().format("%H:%M").to_string();
            edit.last = Some(match &result {
                Ok(Sent::Taken { version, .. }) => (crate::i18n::tf!("Sent at {time} (version {version}): check it on the mindat page and save there."), true),
                Ok(Sent::Refused { message, .. }) => (crate::i18n::tf!("Not taken at {time}: {message}"), false),
                Err(why) => (crate::i18n::tf!("Not sent: {why}"), false),
            });
            answered = Some(AnswerBox { doc: *id, name: edit.handoff.name.clone(), result });
        }
        if answered.is_some() {
            self.geo.mindat.answer = answered;
        }
    }

    fn mindat_link_window(&mut self, ctx: &Context) {
        let Some(state) = &mut self.geo.mindat.link_box else { return };
        let (mut go, mut close) = (false, ctx.input(|i| i.key_pressed(Key::Escape)));
        crate::fit::Dialog::new(crate::i18n::tr("Open a mindat.org link")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(crate::i18n::tr("When mindat's Edit with Limoniter can't start Limoniter, the page shows a link to copy. Paste it here:"));
            let field = ui.add(egui::TextEdit::singleline(&mut state.text).desired_width(520.0).hint_text("limoniter://mindat-edit?host=www.mindat.org&token=\u{2026}"));
            if state.problem.is_empty() {
                field.request_focus();
            }
            go = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if !state.problem.is_empty() {
                ui.colored_label(theme::change_unsaved(), &state.problem);
            }
            link_setup(ui, &mut state.setup);
            ui.horizontal(|ui| {
                go |= ui.add_enabled(!state.text.trim().is_empty(), Button::new(crate::i18n::tr("Open"))).clicked();
                close |= ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if go {
            let text = state.text.clone();
            self.take_mindat_link(&text);
        } else if close {
            self.geo.mindat.link_box = None;
            self.pending_focus = true;
        }
    }

    /// Open, in the box asking about a link: the locality is fetched (on a thread of its own).
    fn mindat_open_confirmed(&mut self) {
        let web = self.geo.mindat.web();
        let Some(state) = &mut self.geo.mindat.confirm else { return };
        if state.fetching.is_some() {
            return;
        }
        let slot: Slot<Result<Opened, String>> = Arc::new(Mutex::new(None));
        let (put, server, token) = (slot.clone(), state.server.clone(), state.link.token.clone());
        std::thread::spawn(move || *lock(&put) = Some(fetch_opened(&*web, &server, &token)));
        state.fetching = Some(slot);
        state.problem.clear();
    }

    fn mindat_confirm_window(&mut self, ctx: &Context) {
        let Some(state) = &mut self.geo.mindat.confirm else { return };
        let came = state.fetching.as_ref().and_then(|slot| lock(slot).take());
        if state.fetching.is_some() {
            match came {
                Some(Ok(opened)) => {
                    let (server, token) = (state.server.clone(), state.link.token.clone());
                    self.geo.mindat.confirm = None;
                    self.open_mindat_edit(server, token, opened);
                    return;
                }
                Some(Err(problem)) => {
                    state.problem = problem;
                    state.fetching = None;
                }
                None => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        let (mut open, mut cancel) = (false, ctx.input(|i| i.key_pressed(Key::Escape)));
        crate::fit::Dialog::new(crate::i18n::tr("Edit a mindat.org locality")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(RichText::new(crate::i18n::tf!("{} is asking to open a locality's boundary for editing.", state.server.host)).strong());
            if state.server.host != crate::mindat_web::LIVE_HOST {
                ui.label(RichText::new(crate::i18n::tr("This is mindat's test server, on this computer.")).color(theme::change_unsaved()));
            }
            ui.label(crate::i18n::tf!("Open fetches it from {} into a map of its own. Nothing goes back until you choose Send to mindat, and then only the boundary.", state.server.host));
            if state.fetching.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::i18n::tr("Fetching the locality\u{2026}"));
                });
            } else if !state.problem.is_empty() {
                ui.colored_label(theme::change_unsaved(), &state.problem);
            }
            ui.horizontal(|ui| {
                open = ui.add_enabled(state.fetching.is_none(), Button::new(crate::i18n::tr("Open"))).clicked();
                cancel |= ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if open {
            self.mindat_open_confirmed();
        } else if cancel {
            // Cancel does nothing at all: no request has gone.
            self.geo.mindat.confirm = None;
            self.pending_focus = true;
        }
    }

    fn mindat_answer_window(&mut self, ctx: &Context) {
        let Some(state) = &self.geo.mindat.answer else { return };
        let (mut close, mut copy) = (false, false);
        let title = match &state.result {
            Ok(Sent::Taken { .. }) => crate::i18n::tr("Sent to mindat.org"),
            _ => crate::i18n::tr("Not sent to mindat.org"),
        };
        crate::fit::Dialog::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(480.0);
            match &state.result {
                Ok(Sent::Taken { warnings, .. }) => {
                    ui.label(RichText::new(crate::i18n::tf!("Sent; check {} on the mindat page and save there.", state.name)).strong());
                    if !warnings.is_empty() {
                        ui.label(crate::i18n::tr("mindat.org noticed:"));
                        for w in warnings {
                            ui.label(format!("\u{2022} {w}"));
                        }
                    }
                    ui.label(RichText::new(crate::i18n::tr("You can go on editing and send again: mindat takes the latest.")).color(theme::text_faint()));
                }
                Ok(Sent::Refused { message, expired }) => {
                    ui.label(RichText::new(message.as_str()).color(theme::rainbow_mistake()));
                    if *expired {
                        ui.label(crate::i18n::tr("The link has expired, so this map can't go back to that page. Save a copy, then start again from the mindat page and add it there."));
                    }
                }
                Err(why) => {
                    ui.label(RichText::new(why.as_str()).color(theme::rainbow_mistake()));
                }
            }
            ui.horizontal(|ui| {
                if !matches!(state.result, Ok(Sent::Taken { .. })) {
                    copy = ui.button(crate::i18n::tr("Save a copy\u{2026}")).clicked();
                }
                close = ui.button(crate::i18n::tr("OK")).clicked() || ui.input(|i| i.key_pressed(Key::Escape));
            });
        });
        if copy {
            let doc = state.doc;
            self.geo.mindat.answer = None;
            if let Some(index) = self.docs.iter().position(|d| d.id == doc) {
                self.mindat_save_copy(index);
            }
        } else if close {
            self.geo.mindat.answer = None;
            self.pending_focus = true;
        }
    }

    /// Screenshot steps: the search's results, the box asking about a link, and a tab being edited with its parent,
    /// all from a made-up mindat. "mindat-yes" and "mindat-send" are for trying a real link by hand (given on the
    /// command line): Open pressed in the box, then Send to mindat, each waited for, against the real server.
    pub(super) fn mindat_screenshot_step(&mut self, step: &str) {
        match step {
            "mindat-yes" => {
                let web = self.geo.mindat.web();
                if let Some(state) = self.geo.mindat.confirm.take() {
                    match fetch_opened(&*web, &state.server, &state.link.token) {
                        Ok(opened) => self.open_mindat_edit(state.server, state.link.token, opened),
                        Err(problem) => self.geo.mindat.confirm = Some(Confirm { problem, ..state }),
                    }
                }
                return;
            }
            "mindat-send" => {
                let (index, web) = (self.active, self.geo.mindat.web());
                let text = self.docs.get(index).and_then(Self::geo_source).unwrap_or_default();
                let id = self.docs.get(index).map_or(0, |d| d.id);
                if let Some(edit) = self.geo.mindat.edits.get(&id) {
                    let result = crate::mindat_edit::send(&*web, &edit.server, &edit.token, &edit.handoff, &text);
                    let slot: Slot<Result<Sent, String>> = Arc::new(Mutex::new(Some(result)));
                    if let Some(edit) = self.geo.mindat.edits.get_mut(&id) {
                        edit.sending = Some(slot);
                    }
                }
                return;
            }
            _ => {}
        }
        self.geo.mindat.pretend = true;
        match step {
            // The Open mindat link box, offering what isn't set up yet (on Linux only the test server).
            "mindat-link" => self.open_mindat_link_box(),
            "mindat-search" => {
                self.doc().preview_view = settings::PreviewView::Full;
                self.prefs.geo_osm = true;
                self.geo.pretend_online = true;
                self.geo.mindat.shot = Some(step.to_string());
            }
            "mindat-confirm" => self.take_mindat_link(&format!("limoniter://mindat-edit?host=www.mindat.org&token={}", "5eed".repeat(12))),
            _ => {
                if let Ok(opened) = fetch_opened(&Pretend, &Server::live(), &"5eed".repeat(12)) {
                    self.open_mindat_edit(Server::live(), "5eed".repeat(12), opened);
                }
            }
        }
    }
}

/// A made-up mindat for screenshots: canned answers in the shapes mindat gives, never the network.
struct Pretend;

const PRETEND_SEARCH: &str = r#"{"query":{"q":"tsumeb"},"total":3,"offset":0,"limit":25,"more":false,"results":[{"id":43981,"name":"Tsumeb","path":"Tsumeb, Oshikoto Region, Namibia","bbox":[17.609828,-19.316831,17.838882,-19.17187],"geometry":"Polygon","estimated":false,"bounds_only":false,"url":"https://www.mindat.org/loc-43981.html","gjson":"https://www.mindat.org/gjson-43981.html?format=feature"},{"id":11232,"name":"Tsumeb Mine","path":"Tsumeb Mine, Tsumeb, Oshikoto Region, Namibia","bbox":[17.70,-19.25,17.73,-19.23],"geometry":"Polygon","estimated":true,"bounds_only":false,"url":"https://www.mindat.org/loc-11232.html","gjson":"https://www.mindat.org/gjson-11232.html?format=feature"},{"id":43980,"name":"Oshikoto Region","path":"Oshikoto Region, Namibia","bbox":[16.0,-19.9,18.6,-17.6],"geometry":"MultiPolygon","estimated":false,"bounds_only":false,"url":"https://www.mindat.org/loc-43980.html","gjson":"https://www.mindat.org/gjson-43980.html?format=feature"}]}"#;

const PRETEND_TSUMEB: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"handoff":true,"locality_id":43981,"name":"Tsumeb","path":"Tsumeb, Oshikoto Region, Namibia","url":"https://www.mindat.org/loc-43981.html","parent_id":43980,"version":1,"expires":"2099-01-01T12:00:00+00:00"},"geometry":{"type":"Polygon","coordinates":[[[17.61,-19.30],[17.70,-19.317],[17.80,-19.29],[17.839,-19.22],[17.79,-19.172],[17.68,-19.18],[17.62,-19.23],[17.61,-19.30]]]}}]}"#;

const PRETEND_PARENT: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","id":43980,"properties":{"id":43980,"name":"Oshikoto Region","attribution":"mindat.org"},"geometry":{"type":"Polygon","coordinates":[[[17.58,-19.34],[17.74,-19.345],[17.87,-19.31],[17.88,-19.18],[17.80,-19.15],[17.66,-19.155],[17.59,-19.20],[17.58,-19.34]]]}}]}"#;

impl Web for Pretend {
    fn get(&self, url: &str, progress: Option<&Progress>) -> Result<Answer, String> {
        let body = if url.contains("loc_polygon_search") {
            PRETEND_SEARCH.to_string()
        } else if url.contains("action=get") {
            // A link lasts two hours from when it was made.
            let expires = (chrono::Utc::now() + chrono::TimeDelta::hours(2)).format("%Y-%m-%dT%H:%M:%S+00:00").to_string();
            PRETEND_TSUMEB.replace("2099-01-01T12:00:00+00:00", &expires)
        } else if url.contains("gjson-43980") {
            PRETEND_PARENT.to_string()
        } else {
            PRETEND_TSUMEB.replace("\"handoff\":true,", "\"attribution\":\"mindat.org\",")
        };
        if let Some(p) = progress {
            p.total.store(body.len() as u64, std::sync::atomic::Ordering::Relaxed);
            p.got.store(body.len() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(Answer { status: 200, body: body.into_bytes(), url: url.to_string() })
    }

    fn post(&self, url: &str, _: &str, _: &[u8]) -> Result<Answer, String> {
        Ok(Answer { status: 200, body: br#"{"ok":true,"version":2,"warnings":[]}"#.to_vec(), url: url.to_string() })
    }
}

#[cfg(test)]
#[path = "mindat_host_tests.rs"]
mod tests;

/// In the Open mindat link box: the settings Edit with Limoniter needs that weren't on when the box opened, so they
/// can be turned on there rather than looked for in Settings (File types and Maps keep them too).
fn link_setup(ui: &mut Ui, setup: &mut LinkSetup) {
    if !setup.offer_links && !setup.offer_test {
        return;
    }
    ui.add_space(6.0);
    ui.separator();
    ui.label(RichText::new(crate::i18n::tr("Not set up yet")).strong());
    if setup.offer_links {
        ui.horizontal_wrapped(|ui| {
            if setup.links_on {
                ui.label(RichText::new(format!("\u{2714} {}", crate::i18n::tr("limoniter:// links now open in this copy, so Edit with Limoniter can start it."))).color(theme::text_dim()));
            } else {
                ui.label(crate::i18n::tr("limoniter:// links don't open Limoniter yet, so mindat's Edit with Limoniter button can't start it."));
                if ui.button(crate::i18n::tr("Open limoniter:// links in Limoniter")).on_hover_text(crate::i18n::tr("For this Windows user only. Settings, File types can stop it again")).clicked() {
                    match crate::associations::register_links() {
                        Ok(()) => setup.links_on = true,
                        Err(problem) => setup.status = problem,
                    }
                }
            }
        });
    }
    if setup.offer_test {
        let before = setup.test_on;
        ui.checkbox(&mut setup.test_on, crate::i18n::tr("Allow mindat's test server on this computer (127.0.0.1:8123)")).on_hover_text(crate::i18n::tr("For mindat.org's own developers. Off by default; Settings, Maps has it too. Nothing but www.mindat.org and this is ever allowed"));
        if setup.test_on != before {
            crate::mindat_web::set_test_server(setup.test_on);
        }
    }
    if !setup.status.is_empty() {
        ui.colored_label(theme::change_unsaved(), &setup.status);
    }
    ui.add_space(4.0);
}

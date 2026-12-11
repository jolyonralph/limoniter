//! The window's side of the GeoJSON map: reading the text (in the background when it's big), keeping each tab's
//! view of the map, moving the caret to a clicked feature and the map's highlight to the caret's, and the
//! Map and Tree tabs. The drawing is in `geo_view`, the reading in `geojson`.

use super::*;
use crate::geo_scene::Scene;
use crate::geo_layers::{Keys, LayerPrefs, Selection};
use crate::geo_search::{Searcher, Status};
use crate::geo_tiles::{Fetch, HttpFetch, Loader};
use crate::geo_actions::{Action, After, Op};
use crate::geo_draw::{Draw, Tool};
use crate::geo_view::{Tiles, View};
use crate::geojson::{self, Geo};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The most text a map is made of.
const MOST_GEO_BYTES: usize = 64 << 20;
/// Text over this is read on another thread, so the window stays alive.
const BACKGROUND_BYTES: usize = 256 << 10;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Map,
    Tree,
    Table,
}

enum State {
    Reading(Arc<Mutex<Option<(Geo, Scene)>>>),
    Ready(Box<Geo>, Box<Scene>),
    TooLarge,
}

/// What the editor remembers between sessions, in a small file beside the settings.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GeoPrefs {
    /// Decimal places written for coordinates.
    pub places: usize,
    pub sides: usize,
    pub snap: bool,
    pub lock: bool,
    pub keep_circle: bool,
    pub tolerance_m: f64,
    pub buffer_m: f64,
    pub angle: f64,
}

impl Default for GeoPrefs {
    fn default() -> Self {
        GeoPrefs { places: 6, sides: 64, snap: true, lock: false, keep_circle: false, tolerance_m: 10.0, buffer_m: 100.0, angle: 15.0 }
    }
}

impl GeoPrefs {
    fn file() -> Option<PathBuf> {
        Some(crate::settings::data_folder()?.join("geo-edit.txt"))
    }

    pub(super) fn parse(text: &str) -> GeoPrefs {
        let mut p = GeoPrefs::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "places" => p.places = v.trim().parse().map_or(p.places, |n: usize| n.min(12)),
                "sides" => p.sides = v.trim().parse().map_or(p.sides, |n: usize| n.clamp(3, 720)),
                "snap" => p.snap = v.trim() == "true",
                "lock" => p.lock = v.trim() == "true",
                "keep_circle" => p.keep_circle = v.trim() == "true",
                "tolerance_m" => p.tolerance_m = v.trim().parse().unwrap_or(p.tolerance_m),
                "buffer_m" => p.buffer_m = v.trim().parse().unwrap_or(p.buffer_m),
                "angle" => p.angle = v.trim().parse().unwrap_or(p.angle),
                _ => {}
            }
        }
        p
    }

    pub(super) fn text(&self) -> String {
        format!("places={}\nsides={}\nsnap={}\nlock={}\nkeep_circle={}\ntolerance_m={}\nbuffer_m={}\nangle={}\n", self.places, self.sides, self.snap, self.lock, self.keep_circle, self.tolerance_m, self.buffer_m, self.angle)
    }

    fn load() -> GeoPrefs {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(GeoPrefs::default, |t| Self::parse(&t))
    }

    fn save(&self) {
        if let Some(f) = Self::file() {
            let _ = std::fs::write(f, self.text());
        }
    }
}

struct GeoTab {
    version: u64,
    state: State,
    view: View,
    page: Page,
    draw: Draw,
    editor: crate::geo_editor::EditorState,
    table_state: crate::geo_table_view::TableState,
    show_editor: bool,
    /// Properties of every feature, for the editor and the table, read once per version of the text.
    table: Option<(u64, Arc<crate::geo_table::Table>)>,
    /// The text joined, once per version.
    source: Option<(u64, Arc<String>)>,
    /// What to select once the text has been read again after an edit.
    pending: Option<After>,
    last_caret: Option<usize>,
    /// The place typed in the "Go to" box.
    goto: String,
    status: Option<String>,
    /// Where the map was drawn last (the tests click on it).
    frame: Option<crate::geo_view::Frame>,
    /// The online layers chosen for this file, and the path they're remembered under (None for an unsaved file).
    layers: Selection,
    layers_path: Option<String>,
    /// What the place search last said, when this tab asked.
    search: Status,
    /// The Import / Export menu's windows.
    io: super::geo_io_host::IoState,
    /// The box that asks for a vertex's altitude, while it's open.
    altitude: Option<AltitudeAsk>,
    /// Pictures with a place laid on the map (GeoTIFFs): they aren't in the text.
    rasters: Vec<RasterLayer>,
}

/// A picture on this map.
struct RasterLayer {
    raster: Arc<crate::geo_tiff::GeoRaster>,
    texture: Option<egui::TextureHandle>,
    opacity: f32,
}

/// A vertex whose altitude is being typed.
struct AltitudeAsk {
    hit: crate::geo_scene::VertexHit,
    text: String,
    /// It has an altitude now (so "Remove" is offered).
    had: bool,
}

#[derive(Default)]
pub(super) struct GeoHost {
    tabs: HashMap<u64, GeoTab>,
    tiles: Option<Tiles>,
    pub(super) prefs: GeoPrefs,
    prefs_loaded: bool,
    /// A screenshot step waiting for the map to be read.
    shot: Option<String>,
    /// The layers chosen per file, and the default.
    layer_prefs: LayerPrefs,
    layer_prefs_loaded: bool,
    /// Place search, made when first wanted and dropped when online map services are turned off.
    searcher: Option<Searcher>,
    /// The tab (document id) whose search is running.
    search_tab: Option<u64>,
    /// Only for the screenshot step that shows layers: nothing goes to the network.
    pub(super) pretend_online: bool,
    /// New GeoJSON tabs asked for by an import (name, text, notes), made when the drawing is done.
    opens: Vec<(String, String, Vec<String>)>,
    /// What an import said, to show in the tab it made (by the tab's id).
    pub(super) notes: HashMap<u64, String>,
    /// mindat.org's locality search on each map, and boundaries being edited for mindat.
    pub(super) mindat: super::mindat_host::MindatHost,
}

impl GeoHost {
    /// The OpenStreetMap tiles, if the setting asks for them: made when first wanted, dropped when it's turned off.
    /// With it off nothing is made, so nothing can be fetched. `make` says how tiles are got.
    fn tiles_for(&mut self, on: bool, make: impl FnOnce() -> Option<Loader>) -> Option<&mut Tiles> {
        if !on {
            self.tiles = None;
            return None;
        }
        if self.tiles.is_none() {
            self.tiles = make().map(|loader| Tiles { loader: Arc::new(loader), textures: HashMap::new(), layers: Vec::new(), keys: Keys::default() });
        }
        self.tiles.as_mut()
    }

    /// The place search, under the same rule as the tiles: nothing is made while online map services are off.
    fn searcher_for(&mut self, on: bool, make: impl FnOnce() -> Option<Searcher>) {
        if !on {
            self.searcher = None;
            self.search_tab = None;
        } else if self.searcher.is_none() {
            self.searcher = make();
        }
    }
}

/// The real way to search: over the web, with answers kept in a folder beside the settings.
fn web_search() -> Option<Searcher> {
    let fetch: Arc<dyn Fetch> = Arc::new(HttpFetch);
    Some(Searcher::new(fetch, &crate::settings::data_folder()?.join("map-search")))
}

/// The real way to get tiles: over the web, into a folder beside the settings.
fn web_tiles() -> Option<Loader> {
    let fetch: Arc<dyn Fetch> = Arc::new(HttpFetch);
    Some(Loader::new(fetch, &crate::settings::data_folder()?.join("map-tiles")))
}

/// A made-up tile server for the screenshot: a test pattern, never the network.
struct PatternServer;

impl Fetch for PatternServer {
    fn get(&self, url: &str, _: &str, _: Option<&str>) -> Result<crate::geo_tiles::Reply, String> {
        let hash = url.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
        let veil = url.contains("macrostrat") || url.contains("Hillshade");
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 64, 64);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            let data: Vec<u8> = (0..64 * 64).flat_map(|i| {
                let (x, y) = (i % 64, i / 64);
                let edge = x < 2 || y < 2;
                let stripe = (x + y) / 8 % 2 == 0;
                let base = if url.contains("macrostrat") { [200u8, 120, 60] } else if veil { [90, 90, 90] } else { [(hash >> 8) as u8 | 128, (hash >> 16) as u8 | 128, 200] };
                let shade = if edge { 60 } else if stripe { 0 } else { 30 };
                [base[0].saturating_sub(shade), base[1].saturating_sub(shade), base[2].saturating_sub(shade), if veil && stripe { 0 } else { 255 }]
            }).collect();
            writer.write_image_data(&data).map_err(|e| e.to_string())?;
        }
        Ok(crate::geo_tiles::Reply::Tile { bytes, cache_control: None, etag: None })
    }
}

struct PlaceServer;

impl Fetch for PlaceServer {
    fn get(&self, _: &str, _: &str, _: Option<&str>) -> Result<crate::geo_tiles::Reply, String> {
        let body = r#"[{"lat": "52.5170365", "lon": "13.3888599", "type": "administrative", "display_name": "Berlin, Germany", "boundingbox": ["52.3382448", "52.6755087", "13.0883450", "13.7611609"]}, {"lat": "52.5", "lon": "13.4", "type": "city", "display_name": "Berlin, Connecticut, United States"}]"#;
        Ok(crate::geo_tiles::Reply::Tile { bytes: body.as_bytes().to_vec(), cache_control: None, etag: None })
    }
}

fn pretend_tiles() -> Option<Loader> {
    Some(Loader::new(Arc::new(PatternServer), &std::env::temp_dir().join(format!("limoniter-pretend-tiles-{}", std::process::id()))))
}

fn pretend_search() -> Option<Searcher> {
    Some(Searcher::new(Arc::new(PlaceServer), &std::env::temp_dir().join(format!("limoniter-pretend-search-{}", std::process::id()))))
}

fn read(text: String, proj: crate::geo_proj::Projection) -> (Geo, Scene) {
    let geo = geojson::parse(&text);
    let scene = Scene::with(&geo, proj);
    (geo, scene)
}

/// Makes what an action asks of the text, as one undoable change. The message of what went wrong, or what to select.
fn run_action(doc: &mut Document, source: &str, geo: &Geo, action: &Action, places: usize, proj: crate::geo_proj::Projection) -> Result<After, String> {
    let applied = crate::geo_actions::apply_in(source, geo, action, places, proj)?;
    if crate::geo_edit::put_in_buffer(&mut doc.text, source, &applied.text) { Ok(applied.select) } else { Err(crate::i18n::tr("That changed nothing.").to_string()) }
}

/// Adds imported features to the end of the file's collection: one change in the text, one Undo. What to tell the person.
fn add_features(doc: &mut Document, feats: &[crate::geo_formats::Feat], notes: &[String]) -> Result<String, String> {
    let source = Limoniter::geo_source(doc).unwrap_or_default();
    let values: Vec<serde_json::Value> = feats.iter().map(crate::geo_formats::Feat::to_json).collect();
    let new = if source.trim().is_empty() { crate::geo_formats::collection_text(feats) } else { crate::geo_edit::append_json(&source, &values)? };
    if !crate::geo_edit::put_in_buffer(&mut doc.text, &source, &new) {
        return Err(crate::i18n::tr("That changed nothing.").to_string());
    }
    let n = values.len();
    let mut said = crate::i18n::tf!("Added {n} features.");
    for note in notes {
        said.push_str("  ");
        said.push_str(note);
    }
    Ok(said)
}

impl Limoniter {
    /// Screenshot steps for the editor: drawing, the feature editor, the table, an operation.
    pub(super) fn geo_screenshot_step(&mut self, step: &str) {
        self.doc().preview_view = settings::PreviewView::Full;
        if step == "geo-layers" || step == "geo-moon" {
            // Online services on, answered by a made-up server (a test pattern for tiles, one place for the search).
            self.prefs.geo_osm = true;
            self.geo.pretend_online = true;
        }
        self.geo.shot = Some(step.to_string());
    }

    /// The text as GeoJSON would be read from it: None if it's too large.
    pub(super) fn geo_source(doc: &Document) -> Option<String> {
        if doc.text.is_disk_backed() {
            return None;
        }
        let lines = doc.text.all_lines();
        if lines.iter().map(|line| line.len() + 1).sum::<usize>() > MOST_GEO_BYTES {
            return None;
        }
        Some(lines.iter().map(|line| doc.text.format.readable_text(line)).collect::<Vec<_>>().join("\n"))
    }

    /// Draws the map (and the tabs for the JSON tree and the table beside it) of the GeoJSON in front.
    pub(super) fn draw_geo_preview(&mut self, ui: &mut Ui) {
        let tiles_on = self.prefs.geo_osm;
        // The map's own Settings menu can turn online services on or off, or open Settings at its Maps part.
        let mut online = tiles_on;
        let mut more_settings = false;
        if !self.geo.prefs_loaded {
            self.geo.prefs = GeoPrefs::load();
            self.geo.prefs_loaded = true;
        }
        if !self.geo.layer_prefs_loaded {
            self.geo.layer_prefs = LayerPrefs::load();
            self.geo.layer_prefs_loaded = true;
        }
        let prefs = self.geo.prefs.clone();
        let doc = &mut self.docs[self.active];
        let layers_path = doc.path.as_ref().map(|p| p.to_string_lossy().to_string());
        let (id, version) = (doc.id, doc.text.version());
        let first_layers = self.geo.layer_prefs.layers_for(layers_path.as_deref());
        let proj = self.geo.tabs.get(&id).map_or(first_layers.map, |t| t.layers.map);
        if self.geo.tabs.get(&id).is_none_or(|t| t.version != version) {
            let state = match Self::geo_source(doc) {
                None => State::TooLarge,
                Some(text) if text.len() > BACKGROUND_BYTES => {
                    let slot = Arc::new(Mutex::new(None));
                    let put = slot.clone();
                    std::thread::spawn(move || *put.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(read(text, proj)));
                    State::Reading(slot)
                }
                Some(text) => {
                    let (geo, scene) = read(text, proj);
                    State::Ready(Box::new(geo), Box::new(scene))
                }
            };
            // An edit keeps the map, the tools and the selection where they were.
            match self.geo.tabs.get_mut(&id) {
                Some(tab) => {
                    tab.version = version;
                    tab.state = state;
                    tab.table = None;
                    tab.source = None;
                }
                None => {
                    let mut draw = Draw::default();
                    (draw.snap, draw.lock, draw.sides, draw.keep_circle) = (prefs.snap, prefs.lock, prefs.sides, prefs.keep_circle);
                    self.geo.tabs.insert(id, GeoTab { version, state, view: View { proj, ..View::default() }, altitude: None, rasters: Vec::new(), page: Page::Map, draw, editor: Default::default(), table_state: Default::default(), show_editor: true, table: None, source: None, pending: None, last_caret: None, goto: String::new(), status: None, frame: None, layers: first_layers, layers_path, search: Status::Idle, io: Default::default() });
                }
            }
        }
        if self.geo.pretend_online {
            self.geo.tiles_for(tiles_on, pretend_tiles);
            self.geo.searcher_for(tiles_on, pretend_search);
        } else {
            self.geo.tiles_for(tiles_on, web_tiles);
            self.geo.searcher_for(tiles_on, web_search);
        }
        self.geo.mindat.finder_for(id, tiles_on);
        self.geo.mindat.tick(id, ui.ctx());
        let GeoHost { tabs, tiles, prefs: host_prefs, shot, layer_prefs, searcher, search_tab, opens, notes: carried_notes, mindat, .. } = &mut self.geo;
        let mut tiles = tiles.as_mut();
        let Some(tab) = tabs.get_mut(&id) else { return };
        if let Some(said) = carried_notes.remove(&id) {
            tab.status = Some(said);
        }
        if let Some(t) = tiles.as_mut() {
            t.layers = tab.layers.visible();
            t.keys = Keys::current();
        }
        // The search moves on: a queued one goes when the limit allows, an answer comes in.
        match searcher {
            Some(s) => {
                s.tick(std::time::Instant::now());
                if s.busy() {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
                if *search_tab == Some(id) {
                    tab.search = s.status().clone();
                }
            }
            None => tab.search = Status::Idle,
        }
        let mut layers_changed = false;
        if let State::Reading(slot) = &tab.state {
            let done = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            if let Some((geo, scene)) = done {
                tab.state = State::Ready(Box::new(geo), Box::new(scene));
            }
        }
        // After an edit, what the editing made is selected.
        if let (State::Ready(geo, _), Some(after)) = (&tab.state, tab.pending.take()) {
            let n = geo.features.len();
            let keep = matches!(after, After::Keep);
            match after {
                After::Keep => {}
                After::Clear => tab.draw.selection.clear(),
                After::Last(k) => tab.draw.selection = (n.saturating_sub(k)..n).collect(),
                After::Features(v) => tab.draw.selection = v.into_iter().filter(|i| *i < n).collect(),
            }
            if !keep {
                tab.draw.vertex = None;
            }
        } else if matches!(tab.state, State::Reading(_)) {
            // Not read yet: keep what is to be selected for then.
        }
        if let State::Ready(geo, _) = &tab.state {
            let n = geo.features.len();
            tab.draw.selection.retain(|i| *i < n);
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut tab.page, Page::Map, crate::i18n::tr("Map"));
            ui.selectable_value(&mut tab.page, Page::Tree, crate::i18n::tr("Tree"));
            ui.selectable_value(&mut tab.page, Page::Table, crate::i18n::tr("Table"));
        });
        if tab.page == Page::Tree {
            // The same tree as any JSON file's, editable in place.
            let split = doc.preview_view == settings::PreviewView::Split;
            let state = self.json_trees.entry(id).or_default();
            crate::json_view::show(ui, state, &mut doc.text, id, crate::json_view::Source::Json, split);
            return;
        }
        // A boundary being edited for mindat.org says so, with Send to mindat, above the map or the table.
        let mut mindat_asks = super::mindat_host::BarAsks::default();
        if let Some(edit) = mindat.edits.get_mut(&id) {
            mindat_asks = super::mindat_host::edit_bar(ui, edit);
            if let Some(b) = edit.take_fit() {
                tab.view.fit = Some(b);
            }
        }
        let (caret_line, caret_col) = (doc.text.caret_line, doc.text.caret_col);
        let mut select: Option<((usize, usize), (usize, usize))> = None;
        let places = host_prefs.places;
        let mut actions: Vec<Action> = Vec::new();
        let mut io_done: Vec<super::geo_io_host::Done> = Vec::new();
        let mut prefs_changed = false;
        if let Some(message) = ui.ctx().data_mut(|d| d.remove_temp::<String>(egui::Id::unique("geo-note"))) {
            tab.status = Some(message);
        }
        match &mut tab.state {
            State::TooLarge => {
                ui.label(RichText::new(crate::i18n::tf!("This file is too large for a map. It can be up to {} MB.", MOST_GEO_BYTES >> 20)).color(theme::text_faint()));
            }
            State::Reading(_) => {
                ui.label(RichText::new(crate::i18n::tr("Reading the map\u{2026}")).color(theme::text_faint()));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            State::Ready(geo, scene) => {
                // A different map was chosen: the data is laid out on it afresh and the view shows all of it.
                if tab.view.proj != tab.layers.map {
                    tab.view.proj = tab.layers.map;
                    tab.view.started = false;
                    tab.view.fit = geo.bbox;
                }
                if scene.full.proj != tab.view.proj {
                    **scene = Scene::with(geo, tab.view.proj);
                }
                // Lengths and areas are measured on the body this map is of.
                crate::geo_calc::set_radius(tab.view.proj.body_radius());
                if let Some(step) = shot.take() {
                    let c = geo.bbox.map_or([0.0, 0.0], |b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
                    let span = geo.bbox.map_or(1.0, |b| ((b[2] - b[0]).max(b[3] - b[1])) / 6.0);
                    match step.as_str() {
                        "geo-draw" => {
                            tab.draw.select_only(0);
                            tab.draw.tool = Tool::Polygon;
                            tab.draw.draft = vec![[c[0] - span, c[1] - span], [c[0] + span, c[1] - span * 0.5], [c[0] + span * 0.5, c[1] + span]];
                            tab.draw.ruler = vec![[c[0] - span * 2.0, c[1] + span * 2.0], [c[0], c[1] + span * 2.5], [c[0] + span * 2.0, c[1] + span * 1.5]];
                        }
                        "geo-layers" => {
                            tab.layers = Selection { base: Some("osm".into()), overlays: vec![("macrostrat".into(), 0.6), ("esri-hillshade".into(), 0.5)], map: Default::default() };
                            tab.view.centre = tab.view.proj.world(13.4, 52.5);
                            tab.view.zoom = 5.0;
                            tab.view.started = true;
                            if let Some(s) = searcher.as_mut() {
                                s.search("Berlin");
                                *search_tab = Some(id);
                            }
                        }
                        // For looking at the other maps and the cutting tool.
                        "geo-moon" => tab.layers.set_map(crate::geo_proj::Projection::Moon),
                        "geo-polar" => tab.layers.set_map(crate::geo_proj::Projection::Antarctic),
                        "geo-split" => {
                            let cut = vec![[c[0] - span * 3.0, c[1] + span * 0.5], [c[0] + span * 0.3, c[1] - span * 0.4], [c[0] + span * 3.0, c[1] + span * 1.5]];
                            if let Ok(after) = run_action(doc, &Self::geo_source(doc).unwrap_or_default(), geo, &Action::Op(Op::SplitPolygon(cut), vec![0]), host_prefs.places, tab.view.proj) {
                                tab.pending = Some(after);
                            }
                            tab.draw.tool = Tool::Split;
                        }
                        "geo-editor" => tab.draw.select_only(0),
                        "geo-table" => tab.page = Page::Table,
                        "geo-import" => tab.io.show_sample(),
                        _ => {
                            tab.draw.selection = (0..geo.features.len().min(3)).collect();
                            let all: Vec<usize> = tab.draw.selection.iter().copied().collect();
                            if let Ok(after) = run_action(doc, &Self::geo_source(doc).unwrap_or_default(), geo, &Action::Op(Op::ConvexHull, all), host_prefs.places, tab.view.proj) {
                                tab.pending = Some(after);
                            }
                        }
                    }
                    ui.ctx().request_repaint();
                }
                let under_caret = geo.feature_at(caret_line, caret_col);
                // The map follows the caret: a feature the caret moves into becomes the selection.
                if under_caret != tab.last_caret {
                    if let Some(c) = under_caret
                        && !tab.draw.selection.contains(&c)
                    {
                        tab.draw.select_only(c);
                    }
                    tab.last_caret = under_caret;
                }
                if tab.source.as_ref().is_none_or(|(v, _)| *v != version) && (tab.page == Page::Table || (tab.show_editor && !tab.draw.selection.is_empty())) {
                    tab.source = Self::geo_source(doc).map(|s| (version, Arc::new(s)));
                }
                if tab.table.as_ref().is_none_or(|(v, _)| *v != version)
                    && let Some((_, src)) = &tab.source
                {
                    tab.table = Some((version, Arc::new(crate::geo_table::Table::build(src, geo))));
                }
                if tab.page == Page::Table {
                    if let Some((_, table)) = &tab.table {
                        let shown = crate::geo_table_view::show(ui, &mut tab.table_state, table, geo, &tab.draw);
                        actions.extend(shown.actions);
                        if let Some((i, shift)) = shown.clicked {
                            if shift {
                                if !tab.draw.selection.remove(&i) {
                                    tab.draw.selection.insert(i);
                                }
                            } else {
                                tab.draw.select_only(i);
                            }
                            let f = &geo.features[i];
                            select = Some((f.end, f.start));
                        }
                    }
                } else {
                    // ----- Tools -----
                    ui.horizontal_wrapped(|ui| {
                        for (t, key) in [(Tool::Select, ""), (Tool::Point, "1"), (Tool::Line, "2"), (Tool::Polygon, "3"), (Tool::Rectangle, "4"), (Tool::Circle, "5"), (Tool::Hole, ""), (Tool::Split, ""), (Tool::Ruler, "")] {
                            let tip = match t {
                                Tool::Select => crate::i18n::tr("Pick features; drag handles to edit; Shift-drag for a box").to_string(),
                                Tool::Hole => crate::i18n::tr("Draw a hole in the selected polygon").to_string(),
                                Tool::Split => crate::i18n::tr("Draw a line across polygons to cut them in two along it; double-click or Enter to finish. Cuts the selected polygons, or those the line crosses if none is selected").to_string(),
                                Tool::Ruler => crate::i18n::tr("Measure distance and area; double-click to end, right-click to clear").to_string(),
                                Tool::Line | Tool::Polygon => crate::i18n::tf!("Click points, double-click or Enter to finish ({})", key),
                                _ => crate::i18n::tf!("Key {}", key),
                            };
                            if ui.selectable_label(tab.draw.tool == t, t.label()).on_hover_text(tip).clicked() {
                                tab.draw.draft.clear();
                                tab.draw.tool = t;
                            }
                        }
                        ui.separator();
                        if ui.checkbox(&mut tab.draw.snap, crate::i18n::tr("Snap")).on_hover_text(crate::i18n::tr("Snap to other vertices; hold Shift to turn it off")).changed() {
                            prefs_changed = true;
                        }
                        if ui.checkbox(&mut tab.draw.lock, crate::i18n::tr("Lock")).on_hover_text(crate::i18n::tr("Select can't move features by dragging or the arrow keys; their points can still be dragged, and new ones pulled out of the middle of a side")).changed() {
                            prefs_changed = true;
                        }
                        ui.checkbox(&mut tab.show_editor, crate::i18n::tr("Editor"));
                        if ui.button("\u{21B6}").on_hover_text(crate::i18n::tr("Undo")).clicked() {
                            doc.text.undo();
                        }
                        if ui.button("\u{21B7}").on_hover_text(crate::i18n::tr("Redo")).clicked() {
                            doc.text.redo();
                        }
                        if ui.add_enabled(!geo.features.is_empty(), egui::Button::new(crate::i18n::tr("Clear all"))).on_hover_text(crate::i18n::tr("Take out every feature, leaving an empty map; Undo brings them back")).clicked() {
                            tab.draw.selection.clear();
                            tab.draw.vertex = None;
                            actions.push(Action::Delete((0..geo.features.len()).collect()));
                        }
                        let chosen: Vec<usize> = tab.draw.selection.iter().copied().collect();
                        if let Some(a) = operations_menu(ui, &chosen, host_prefs, &mut prefs_changed) {
                            actions.push(a);
                        }
                        if let Some(said) = super::geo_io_host::menu(ui, &mut tab.io) {
                            io_done.push(said);
                        }
                        crate::fit::menu_button(ui, crate::i18n::tr("Settings"), |ui| {
                            ui.checkbox(&mut online, crate::i18n::tr("Online map services")).on_hover_text(crate::i18n::tr("Map layers (OpenStreetMap, Macrostrat and others, in the Layers menu) and place search, fetched from the internet. Off, nothing is fetched and the built-in coastlines are used"));
                            if ui.button(crate::i18n::tr("More map settings\u{2026}")).on_hover_text(crate::i18n::tr("Settings, Maps: keys for layers that need one")).clicked() {
                                more_settings = true;
                                ui.close();
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(crate::i18n::tr("Decimal places written"));
                                prefs_changed |= ui.add(egui::DragValue::new(&mut host_prefs.places).range(0..=12)).changed();
                            });
                            ui.horizontal(|ui| {
                                ui.label(crate::i18n::tr("Sides of a circle"));
                                if ui.add(egui::DragValue::new(&mut tab.draw.sides).range(3..=720)).changed() {
                                    host_prefs.sides = tab.draw.sides;
                                    prefs_changed = true;
                                }
                            });
                            if ui.checkbox(&mut tab.draw.keep_circle, crate::i18n::tr("Keep a circle's centre and radius in properties")).changed() {
                                host_prefs.keep_circle = tab.draw.keep_circle;
                                prefs_changed = true;
                            }
                        });
                    });
                    // ----- The view's own controls -----
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("+").on_hover_text(crate::i18n::tr("Zoom in")).clicked() {
                            tab.view.zoom_by(1.0);
                        }
                        if ui.button("\u{2212}").on_hover_text(crate::i18n::tr("Zoom out")).clicked() {
                            tab.view.zoom_by(-1.0);
                        }
                        if ui.button(crate::i18n::tr("Fit")).on_hover_text(crate::i18n::tr("Show all of the data")).clicked() {
                            tab.view.fit = geo.bbox;
                            if geo.bbox.is_none() {
                                tab.view.started = false;
                            }
                        }
                        let bbox = under_caret.and_then(|i| geo.features[i].bbox);
                        if ui.add_enabled(bbox.is_some(), Button::new(crate::i18n::tr("Show this one"))).on_hover_text(crate::i18n::tr("Zoom to the feature the cursor is in")).clicked() {
                            tab.view.fit = bbox;
                        }
                        crate::fit::menu_button(ui, crate::i18n::tr("Projection"), |ui| {
                            ui.label(RichText::new(crate::i18n::tr("The map's own projection and coordinates, for editing as well")).small().color(theme::text_faint()));
                            for p in crate::geo_proj::ALL {
                                if ui.radio(tab.layers.map == p, crate::i18n::tr(p.name())).on_hover_text(p.code()).clicked() {
                                    tab.layers.set_map(p);
                                    layers_changed = true;
                                    ui.close();
                                }
                            }
                        });
                        if !tab.rasters.is_empty() {
                            crate::fit::menu_button(ui, crate::i18n::tr("Pictures"), |ui| {
                                let mut gone = None;
                                for (i, layer) in tab.rasters.iter_mut().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.label(&layer.raster.name);
                                        ui.add(egui::Slider::new(&mut layer.opacity, 0.0..=1.0).show_value(false)).on_hover_text(crate::i18n::tr("Opacity"));
                                        if ui.button(crate::i18n::tr("Remove")).clicked() {
                                            gone = Some(i);
                                        }
                                        if ui.button(crate::i18n::tr("Show")).on_hover_text(crate::i18n::tr("Zoom to this picture")).clicked() {
                                            tab.view.fit = Some(layer.raster.bbox());
                                        }
                                    });
                                }
                                if let Some(i) = gone {
                                    tab.rasters.remove(i);
                                }
                            });
                        }
                        ui.checkbox(&mut tab.view.base, crate::i18n::tr("Base map")).on_hover_text(crate::i18n::tr("Coastlines, borders and lakes from Natural Earth, which work with no network"));
                        if tiles_on {
                            let chosen = crate::geo_layer_view::menu(ui, &mut tab.layers, &Keys::current());
                            layers_changed |= chosen.changed || chosen.make_default;
                            if chosen.make_default {
                                layer_prefs.default = tab.layers.clone();
                            }
                        }
                        let found = crate::geo_coords::parse(&tab.goto);
                        let can_search = searcher.is_some() && found.is_none() && !tab.goto.trim().is_empty();
                        let hint = if searcher.is_some() { crate::i18n::tr("Go to or search: lat, lon or a place") } else { crate::i18n::tr("Go to: lat, lon") };
                        let box_response = ui.add(egui::TextEdit::singleline(&mut tab.goto).hint_text(hint).desired_width(if searcher.is_some() { 170.0 } else { 110.0 }));
                        box_response.clone().on_hover_text(crate::i18n::tr("Type coordinates: 52.52, 13.405 or 52\u{B0}31'12\"N 13\u{B0}24'18\"E or a box (west, south, east, north); Enter goes there. With Online map services on, anything else is searched for as a place (Nominatim, one search a second)"));
                        let search_now = can_search && (ui.add(Button::new(crate::i18n::tr("Search"))).on_hover_text(crate::i18n::tr("Search for this place with Nominatim")).clicked() || (box_response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))));
                        if search_now && let Some(s) = searcher.as_mut() {
                            // Coordinates never get here: they're tried first and go without any request.
                            s.search(&tab.goto);
                            *search_tab = Some(id);
                            tab.search = s.status().clone();
                        } else if (box_response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.add_enabled(found.is_some(), Button::new(crate::i18n::tr("Go"))).clicked() {
                            match found {
                                Some(crate::geo_coords::Found::Point(p)) => {
                                    tab.view.centre = tab.view.proj.world(p[0], p[1]);
                                    tab.view.zoom = tab.view.zoom.max(13.0);
                                    tab.view.started = true;
                                }
                                Some(crate::geo_coords::Found::Box(b)) => tab.view.fit = Some(b),
                                None => tab.status = Some(crate::i18n::tr("That isn't a place I can read.").to_string()),
                            }
                        }
                        if let Some(f) = mindat.finder(id) {
                            super::mindat_host::search_box(ui, f);
                        }
                        if let Some(crate::geo_coords::Found::Point(p)) = found
                            && ui.button(crate::i18n::tr("Add point")).on_hover_text(crate::i18n::tr("Add this place as a point feature")).clicked()
                        {
                            actions.push(Action::Add(vec![(crate::geo_ops::Geom::Point(p), Vec::new())]));
                        }
                        if found.is_none()
                            && let Some(pasted) = crate::geo_formats::from_pasted(&tab.goto)
                            && ui.button(crate::i18n::tr("Add")).on_hover_text(crate::i18n::tr("Add what is typed or pasted in the box: a place, a box, WKT, a polyline or GeoJSON")).clicked()
                        {
                            io_done.push(super::geo_io_host::Done::Add(pasted.feats, pasted.notes));
                            tab.goto.clear();
                        }
                        if !tab.draw.ruler.is_empty() && ui.button(crate::i18n::tr("Clear ruler")).clicked() {
                            tab.draw.ruler.clear();
                        }
                        let (features, points) = (geo.features.len(), geo.points);
                        let chosen = tab.draw.selection.len();
                        if chosen > 0 {
                            ui.label(RichText::new(crate::i18n::tf!("{chosen} selected of {features} features, {points} positions")).color(theme::text_faint()));
                        } else {
                            ui.label(RichText::new(crate::i18n::tf!("{features} features, {points} positions")).color(theme::text_faint()));
                        }
                        if !geo.problems.is_empty() {
                            let count = geo.problems.len();
                            let response = ui.add(Button::new(RichText::new(crate::i18n::tf!("{count} problems")).color(theme::rainbow_mistake())).frame(false));
                            let list: Vec<String> = geo.problems.iter().take(10).map(|p| crate::i18n::tf!("Line {}: {}", p.line + 1, p.message)).collect();
                            let first = geo.problems[0].line;
                            if response.on_hover_text(format!("{}\n\n{}", list.join("\n"), crate::i18n::tr("Click to go to the first"))).clicked() {
                                select = Some(((first, 0), (first, 0)));
                            }
                        }
                    });
                    if let Some(message) = &tab.status {
                        ui.label(RichText::new(message).color(theme::rainbow_mistake()));
                    }
                    // ----- What the place search found -----
                    if tab.search != Status::Idle {
                        let places = match &tab.search {
                            Status::Found { places, .. } => places.clone(),
                            _ => Vec::new(),
                        };
                        let mut close = false;
                        match crate::geo_layer_view::results(ui, &tab.search, &places, &mut close) {
                            Some(crate::geo_layer_view::Pick::Go(place)) => match place.bbox {
                                Some(b) if b[2] - b[0] > 0.0005 || b[3] - b[1] > 0.0005 => tab.view.fit = Some(b),
                                _ => {
                                    tab.view.centre = tab.view.proj.world(place.lon, place.lat);
                                    tab.view.zoom = tab.view.zoom.max(14.0);
                                    tab.view.started = true;
                                }
                            },
                            Some(crate::geo_layer_view::Pick::Add(place)) => actions.push(Action::Add(vec![(crate::geo_ops::Geom::Point([place.lon, place.lat]), vec![("name".to_string(), place.name)])])),
                            None => {}
                        }
                        if close {
                            tab.search = Status::Idle;
                            *search_tab = None;
                        }
                    }
                    // ----- What the mindat.org locality search found, and an outline that has come -----
                    if let Some(f) = mindat.finder(id) {
                        match super::mindat_host::search_results(ui, f) {
                            Some(super::mindat_host::Choice::Fetch(locality, purpose)) => f.fetch(locality, purpose),
                            Some(super::mindat_host::Choice::Show(b)) => tab.view.fit = Some(b),
                            None => {}
                        }
                        if let Some((locality, purpose, result)) = f.take_fetched() {
                            match super::mindat_host::outline_came(&locality, purpose, result) {
                                super::mindat_host::Came::Said(said) => tab.status = Some(said),
                                super::mindat_host::Came::NewTab(name, text, notes) => opens.push((name, text, notes)),
                                super::mindat_host::Came::Add(feats, notes) => io_done.push(super::geo_io_host::Done::Add(feats, notes)),
                            }
                        }
                    }
                    // ----- The feature editor beside the map -----
                    if tab.show_editor {
                        let (src, table) = (tab.source.clone(), tab.table.clone());
                        egui::Panel::right("geo-editor").default_size(360.0).size_range(240.0..=560.0).resizable(true).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
                            let (Some((_, src)), Some((_, table))) = (src, table) else {
                                ui.label(RichText::new(crate::i18n::tr("Feature editor")).strong());
                                ui.label(RichText::new(crate::i18n::tr("Select a feature on the map to edit it here.")).color(theme::text_faint()));
                                return;
                            };
                            let raw_of = |i: usize| geo.features.get(i).and_then(|f| crate::geo_edit::feature_text(&src, f.span.bytes.start));
                            let id_of = |i: usize| geo.features.get(i).and_then(|f| crate::geo_edit::feature_id(&src, f.span.bytes.start)).map(|t| t.trim_matches('"').to_string());
                            actions.extend(crate::geo_editor::show(ui, &mut tab.editor, geo, &table.rows, &mut tab.draw, places, version, &raw_of, &id_of));
                        });
                    }
                    let from_mindat = geo.features.iter().any(|f| crate::mindat::from_mindat(&f.props));
                    for layer in &mut tab.rasters {
                        if layer.texture.is_none() {
                            let r = &layer.raster;
                            let image = egui::ColorImage::from_rgba_unmultiplied([r.width, r.height], &r.rgba);
                            layer.texture = Some(ui.ctx().load_texture(format!("geo-picture-{id}-{}", r.name), image, egui::TextureOptions::LINEAR));
                        }
                    }
                    let pictures = tab.rasters.iter().filter_map(|l| l.texture.as_ref().map(|t| crate::geo_view::Picture { raster: &l.raster, texture: t.id(), opacity: l.opacity })).collect();
                    let extras = crate::geo_view::Extras { credits: mindat.credits(id, from_mindat), reference: mindat.reference(id), pictures };
                    let out = crate::geo_view::show(ui, &mut tab.view, geo, scene, under_caret, tiles, Some(&mut tab.draw), extras);
                    if let Some(index) = out.clicked {
                        let f = &geo.features[index];
                        // The caret goes to the start, which is what comes into view, with the feature selected.
                        select = Some((f.end, f.start));
                        tab.last_caret = Some(index);
                    }
                    tab.frame = out.frame;
                    if let Some(text) = out.pasted {
                        match crate::geo_formats::from_pasted(&text) {
                            Some(found) => io_done.push(super::geo_io_host::Done::Add(found.feats, found.notes)),
                            None => tab.status = Some(crate::i18n::tr("What was pasted isn't GeoJSON, WKT or coordinates the map can read.").to_string()),
                        }
                    }
                    if let Some(hit) = tab.draw.ask_altitude.take() {
                        let current = Self::geo_source(doc).and_then(|src| geo.features.get(hit.feature).and_then(|f| crate::geo_edit::altitude(&src, f, hit.shape, hit.ring, hit.index).ok().flatten()));
                        tab.altitude = Some(AltitudeAsk { hit, text: current.map(|a| crate::geo_edit::fmt_num(a, 4)).unwrap_or_default(), had: current.is_some() });
                    }
                    if let Some(note) = out.note {
                        tab.status = Some(note);
                    }
                    actions.extend(out.actions);
                }
                // ----- A vertex's altitude -----
                if let Some(ask) = &mut tab.altitude {
                    let mut open = true;
                    let mut done_with = false;
                    crate::fit::Dialog::new(crate::i18n::tr("Altitude")).open(&mut open).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                        ui.label(crate::i18n::tr("The height of this position in metres: the third number of its coordinates."));
                        let response = ui.add(egui::TextEdit::singleline(&mut ask.text).hint_text("123.5").desired_width(160.0));
                        response.request_focus();
                        let value = ask.text.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite());
                        ui.horizontal(|ui| {
                            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (ui.add_enabled(value.is_some(), Button::new(crate::i18n::tr("Set"))).clicked() || (enter && value.is_some())) && let Some(v) = value {
                                actions.push(Action::SetAltitude { feature: ask.hit.feature, shape: ask.hit.shape, ring: ask.hit.ring, index: ask.hit.index, altitude: Some(v) });
                                done_with = true;
                            }
                            if ask.had && ui.button(crate::i18n::tr("Remove")).clicked() {
                                actions.push(Action::SetAltitude { feature: ask.hit.feature, shape: ask.hit.shape, ring: ask.hit.ring, index: ask.hit.index, altitude: None });
                                done_with = true;
                            }
                            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                done_with = true;
                            }
                        });
                    });
                    if !open || done_with {
                        tab.altitude = None;
                    }
                }
                // ----- Import and export -----
                {
                    let selected: Vec<usize> = tab.draw.selection.iter().copied().collect();
                    let stem = doc.name().rsplit_once('.').map_or_else(|| doc.name(), |(s, _)| s.to_string());
                    let source = || Self::geo_source(doc);
                    let env = super::geo_io_host::Env { source: &source, geo, selected, stem };
                    io_done.extend(super::geo_io_host::windows(ui.ctx(), &mut tab.io, &env));
                }
                for item in io_done {
                    match item {
                        super::geo_io_host::Done::Said(message) => tab.status = Some(message),
                        super::geo_io_host::Done::NewTab { name, text, notes } => opens.push((name, text, notes)),
                        super::geo_io_host::Done::Rasters(found) => {
                            let n = found.len();
                            if let Some(b) = found.first().map(|r| r.bbox()) {
                                tab.view.fit = Some(b);
                            }
                            tab.rasters.extend(found.into_iter().map(|r| RasterLayer { raster: Arc::new(r), texture: None, opacity: 1.0 }));
                            tab.status = Some(crate::i18n::tf!("Laid {n} pictures on the map. They stay until the tab is closed."));
                        }
                        super::geo_io_host::Done::Add(feats, notes) => match add_features(doc, &feats, &notes) {
                            Ok(said) => {
                                tab.pending = Some(After::Last(feats.len()));
                                tab.status = Some(said);
                            }
                            Err(e) => tab.status = Some(e),
                        },
                    }
                }
                // ----- Making the changes -----
                if let Some(action) = actions.into_iter().next() {
                    let source = Self::geo_source(doc).unwrap_or_default();
                    match run_action(doc, &source, geo, &action, places, tab.view.proj) {
                        Ok(after) => {
                            tab.pending = Some(after);
                            tab.status = None;
                            if matches!(action, Action::Delete(_)) {
                                tab.draw.selection.clear();
                            }
                        }
                        Err(message) => tab.status = Some(message),
                    }
                    ui.ctx().request_repaint();
                }
            }
        }
        if prefs_changed {
            host_prefs.snap = tab.draw.snap;
            host_prefs.lock = tab.draw.lock;
            host_prefs.save();
        }
        if layers_changed {
            if let Some(path) = &tab.layers_path {
                layer_prefs.remember(path, &tab.layers);
            }
            layer_prefs.save();
        }
        if let Some((from, to)) = select {
            doc.text.set_selection(from, to, false);
        }
        for (name, text, notes) in std::mem::take(&mut self.geo.opens) {
            self.open_geojson_tab(name, text, &notes);
        }
        self.prefs.geo_osm = online;
        if mindat_asks.send {
            self.mindat_send(self.active);
        }
        if mindat_asks.copy {
            self.mindat_save_copy(self.active);
        }
        if more_settings {
            self.dialog = Dialog::Settings(settings::WindowState { focus: true, section: settings::section_with("Maps"), ..settings::WindowState::default() });
        }
    }
}

/// The operations on the selection, as a menu. Gives the action chosen.
fn operations_menu(ui: &mut Ui, chosen: &[usize], prefs: &mut GeoPrefs, changed: &mut bool) -> Option<Action> {
    let n = chosen.len();
    let mut result: Option<Action> = None;
    crate::fit::menu_button(ui, crate::i18n::tr("Operations"), |ui| {
        let mut op = |ui: &mut Ui, label: &str, enabled: bool, op: Op| {
            if ui.add_enabled(enabled, Button::new(crate::i18n::tr(label))).clicked() {
                result = Some(Action::Op(op, chosen.to_vec()));
                ui.close();
            }
        };
        op(ui, "Merge into one", n >= 2, Op::Merge);
        op(ui, "Explode multi-part features", n >= 1, Op::Explode);
        op(ui, "Convex hull", n >= 1, Op::ConvexHull);
        op(ui, "Centroid points", n >= 1, Op::Centroid);
        op(ui, "Bounding box polygon", n >= 1, Op::BoxPolygon);
        op(ui, "Polygon to line", n >= 1, Op::PolygonToLine);
        op(ui, "Line to polygon", n >= 1, Op::LineToPolygon);
        op(ui, "Geometry to points", n >= 1, Op::ToPoints);
        op(ui, "Reverse direction", n >= 1, Op::Reverse);
        ui.separator();
        op(ui, "Union", n >= 2, Op::Union);
        op(ui, "Intersection", n >= 2, Op::Intersection);
        op(ui, "Difference (first minus the rest)", n >= 2, Op::Difference);
        ui.separator();
        ui.horizontal(|ui| {
            *changed |= ui.add(egui::DragValue::new(&mut prefs.tolerance_m).range(0.01..=1.0e6).speed(0.5).suffix(" m")).changed();
            op(ui, "Simplify", n >= 1, Op::Simplify(prefs.tolerance_m));
        });
        ui.horizontal(|ui| {
            *changed |= ui.add(egui::DragValue::new(&mut prefs.buffer_m).range(-1.0e6..=1.0e6).speed(1.0).suffix(" m")).changed();
            op(ui, "Buffer", n >= 1, Op::Buffer(prefs.buffer_m));
        });
        ui.horizontal(|ui| {
            *changed |= ui.add(egui::DragValue::new(&mut prefs.angle).range(-360.0..=360.0).speed(0.5).suffix("\u{B0}")).changed();
            op(ui, "Rotate", n >= 1, Op::Rotate(prefs.angle));
        });
        ui.horizontal(|ui| {
            op(ui, "Round coordinates to", n >= 1, Op::Round(prefs.places));
            ui.label(crate::i18n::tf!("{} places", prefs.places));
        });
    });
    result
}

#[cfg(test)]
#[path = "geo_host_tests.rs"]
mod tests;

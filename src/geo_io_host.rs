//! The window's side of map import and export: the Import / Export menu in the GeoJSON preview's toolbar, the two
//! small windows it opens, and File, Open's "Open as a map". The conversions are in `geo_formats` and its modules.

use super::*;
use crate::geo_formats::{self as gf, Feat, Format, Imported, Options};
use crate::geojson::Geo;

/// A little GPX for the screenshot step.
const SAMPLE_GPX: &str = include_str!("../data/testmedia/sample.gpx");

pub(super) struct ImportDialog {
    files: Vec<(String, Vec<u8>)>,
    /// The first CSV's column names, for choosing which are latitude and longitude.
    header: Vec<String>,
    opt: Options,
    result: Result<Imported, String>,
    /// What the tab made from it is called.
    name: String,
}

impl ImportDialog {
    fn from_files(files: Vec<(String, Vec<u8>)>) -> ImportDialog {
        let name = files.first().map_or_else(|| "map".to_string(), |(n, _)| stem(n));
        let header = files.iter().find(|(n, _)| matches!(gf::sniff(n, &[]), Some(Format::Csv))).map(|(_, b)| gf::csv_header(&String::from_utf8_lossy(b))).unwrap_or_default();
        let opt = Options::default();
        let result = gf::import_files(files.clone(), &opt);
        ImportDialog { files, header, opt, result, name }
    }
    fn from_imported(name: &str, imported: Imported) -> ImportDialog {
        ImportDialog { files: Vec::new(), header: Vec::new(), opt: Options::default(), result: Ok(imported), name: name.to_string() }
    }
}

struct ExportDialog {
    format: Format,
    selected_only: bool,
    said: Option<String>,
}

#[derive(Default)]
pub(super) struct IoState {
    import: Option<ImportDialog>,
    export: Option<ExportDialog>,
}

impl IoState {
    /// Whether the import window is showing.
    #[cfg(test)]
    pub(super) fn import_open(&self) -> bool {
        self.import.is_some()
    }

    /// For the screenshot step: the import window, showing a GPX.
    pub(super) fn show_sample(&mut self) {
        self.import = Some(ImportDialog::from_files(vec![("morning-run.gpx".to_string(), SAMPLE_GPX.as_bytes().to_vec())]));
    }
}

/// What the person chose in the windows, for the host to carry out on the text.
pub(super) enum Done {
    Add(Vec<Feat>, Vec<String>),
    NewTab { name: String, text: String, notes: Vec<String> },
    Said(String),
    /// Pictures with a place, to lay on the map.
    Rasters(Vec<crate::geo_tiff::GeoRaster>),
}

/// What the windows need to know about the file in front.
pub(super) struct Env<'a> {
    pub source: &'a dyn Fn() -> Option<String>,
    pub geo: &'a Geo,
    pub selected: Vec<usize>,
    pub stem: String,
}

fn stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.rsplit_once('.').map_or(base, |(s, _)| s).to_string()
}

/// Files with the others of a Shapefile (.dbf, .prj, .cpg) beside them.
fn read_with_siblings(path: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = Vec::new();
    if let Ok(bytes) = std::fs::read(path) {
        out.push((name, bytes));
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")) {
        for ext in ["dbf", "prj", "cpg"] {
            for e in [ext.to_string(), ext.to_uppercase()] {
                let side = path.with_extension(&e);
                if let Ok(bytes) = std::fs::read(&side) {
                    out.push((side.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), bytes));
                    break;
                }
            }
        }
    }
    out
}

const PICTURE_ENDINGS: [&str; 8] = ["jpg", "jpeg", "tif", "tiff", "heic", "heif", "dng", "png"];

fn pictures_in(folder: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let path = e.path();
            if path.is_dir() {
                if depth < 3 {
                    stack.push((path, depth + 1));
                }
            } else if path.extension().is_some_and(|x| PICTURE_ENDINGS.iter().any(|p| x.eq_ignore_ascii_case(p))) && out.len() < 5000 {
                // The location is near the start of the file; the rest of a big picture isn't needed.
                use std::io::Read;
                let mut bytes = Vec::new();
                if std::fs::File::open(&path).and_then(|f| f.take(4 << 20).read_to_end(&mut bytes)).is_ok() {
                    out.push((path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), bytes));
                }
            }
        }
    }
    out
}

enum Pick {
    Files,
    Photos,
    Paste,
    Export,
}

/// The toolbar's Import / Export menu. What it opens is drawn by `windows`.
pub(super) fn menu(ui: &mut Ui, io: &mut IoState) -> Option<Done> {
    let mut pick = None;
    crate::fit::menu_button(ui, crate::i18n::tr("Import / Export"), |ui| {
        if ui.button(crate::i18n::tr("Import files\u{2026}")).on_hover_text(crate::i18n::tr("KML, KMZ, GPX, TCX, CSV, TSV, XLSX, WKT, TopoJSON, GeoJSONL, FlatGeobuf, polylines, OSM XML, Shapefiles (.shp with its .dbf and .prj, or zipped), GTFS transit feeds (a ZIP), GeoTIFF pictures (laid on the map) and pictures with a location")).clicked() {
            pick = Some(Pick::Files);
            ui.close();
        }
        if ui.button(crate::i18n::tr("Import photo locations from a folder\u{2026}")).clicked() {
            pick = Some(Pick::Photos);
            ui.close();
        }
        if ui.button(crate::i18n::tr("Paste places")).on_hover_text(crate::i18n::tr("Add what is on the clipboard: coordinates, a box (west, south, east, north), WKT, an encoded polyline or GeoJSON")).clicked() {
            pick = Some(Pick::Paste);
            ui.close();
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Export\u{2026}")).clicked() {
            pick = Some(Pick::Export);
            ui.close();
        }
    });
    match pick? {
        Pick::Files => {
            let dialog = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Import"));
            let dialog = dialog.add_filter(crate::i18n::tr("Map files"), &["kml", "kmz", "gpx", "tcx", "csv", "tsv", "xlsx", "wkt", "topojson", "json", "geojson", "geojsonl", "ndjson", "osm", "fgb", "shp", "dbf", "prj", "zip", "txt", "jpg", "jpeg", "tif", "tiff", "heic", "png"]);
            let paths = dialog.add_filter(crate::i18n::tr("All files"), &["*"]).pick_files()?;
            let files: Vec<(String, Vec<u8>)> = paths.iter().flat_map(|p| read_with_siblings(p)).collect();
            if files.is_empty() {
                return Some(Done::Said(crate::i18n::tr("Those files couldn't be read.").to_string()));
            }
            io.import = Some(ImportDialog::from_files(files));
            None
        }
        Pick::Photos => {
            let folder = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Folder of pictures")).pick_folder()?;
            let files = pictures_in(&folder);
            if files.is_empty() {
                return Some(Done::Said(crate::i18n::tr("There are no pictures in that folder.").to_string()));
            }
            let mut d = ImportDialog::from_files(files);
            d.name = folder.file_name().map_or_else(|| "photos".to_string(), |n| n.to_string_lossy().into_owned());
            io.import = Some(d);
            None
        }
        Pick::Paste => {
            let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
            match gf::from_pasted(&text) {
                Some(found) => {
                    io.import = Some(ImportDialog::from_imported("pasted", found));
                    None
                }
                None => Some(Done::Said(crate::i18n::tr("Nothing on the clipboard looks like a place.").to_string())),
            }
        }
        Pick::Export => {
            io.export = Some(ExportDialog { format: Format::Kml, selected_only: false, said: None });
            None
        }
    }
}

/// The import and export windows. Gives what was chosen in them.
pub(super) fn windows(ctx: &egui::Context, io: &mut IoState, env: &Env) -> Vec<Done> {
    let mut done = Vec::new();
    let mut close_import = false;
    if let Some(d) = &mut io.import {
        let mut open = true;
        crate::fit::Dialog::new(crate::i18n::tr("Import into the map")).open(&mut open).collapsible(false).default_width(420.0).show(ctx, |ui| {
            match &d.result {
                Err(e) => {
                    ui.label(RichText::new(e).color(theme::rainbow_mistake()));
                }
                Ok(found) => {
                    let n = found.feats.len();
                    if n > 0 || found.rasters.is_empty() {
                        ui.label(RichText::new(crate::i18n::tf!("{n} features found")).strong());
                    }
                    for raster in &found.rasters {
                        let (name, w, h) = (&raster.name, raster.width, raster.height);
                        ui.label(RichText::new(crate::i18n::tf!("A picture of {w} by {h} pixels with a place: {name}")).strong());
                    }
                    let kinds: std::collections::BTreeMap<&str, usize> = found.feats.iter().fold(Default::default(), |mut m, f| {
                        *m.entry(f.geom.as_ref().map_or("none", |g| g.type_name())).or_insert(0) += 1;
                        m
                    });
                    ui.label(RichText::new(kinds.iter().map(|(k, v)| format!("{v} {k}")).collect::<Vec<_>>().join(", ")).color(theme::text_faint()));
                    for note in &found.notes {
                        ui.label(RichText::new(note).color(theme::text_faint()));
                    }
                }
            }
            if !d.header.is_empty() {
                ui.separator();
                let mut changed = false;
                let auto = crate::i18n::tr("(by name)").to_string();
                for (label, slot) in [(crate::i18n::tr("Latitude column"), 0), (crate::i18n::tr("Longitude column"), 1)] {
                    let current = if slot == 0 { &mut d.opt.columns.lat } else { &mut d.opt.columns.lon };
                    let text = (*current).and_then(|i| d.header.get(i).cloned()).unwrap_or_else(|| auto.clone());
                    egui::ComboBox::from_label(label).selected_text(text).show_ui(ui, |ui| {
                        changed |= ui.selectable_value(current, None, &auto).changed();
                        for (i, h) in d.header.iter().enumerate() {
                            changed |= ui.selectable_value(current, Some(i), h).changed();
                        }
                    });
                }
                if changed {
                    d.result = gf::import_files(d.files.clone(), &d.opt);
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                let ok = d.result.is_ok();
                if ui.add_enabled(ok, Button::new(crate::i18n::tr("Add to this file"))).on_hover_text(crate::i18n::tr("One change in the text: Undo takes it back. A picture with a place is laid on the map and isn't part of the text")).clicked() {
                    if let Ok(found) = &d.result {
                        if !found.feats.is_empty() {
                            done.push(Done::Add(found.feats.clone(), found.notes.clone()));
                        }
                        if !found.rasters.is_empty() {
                            done.push(Done::Rasters(found.rasters.clone()));
                        }
                    }
                    close_import = true;
                }
                let has_features = d.result.as_ref().is_ok_and(|f| !f.feats.is_empty());
                if ui.add_enabled(has_features, Button::new(crate::i18n::tr("Open in a new tab"))).on_hover_text(crate::i18n::tr("A new, unsaved GeoJSON tab; the files are not changed")).clicked() {
                    if let Ok(found) = &d.result {
                        done.push(Done::NewTab { name: format!("{}.geojson", d.name), text: gf::collection_text(&found.feats), notes: found.notes.clone() });
                    }
                    close_import = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    close_import = true;
                }
            });
        });
        if !open || close_import {
            io.import = None;
        }
    }
    let mut close_export = false;
    if let Some(x) = &mut io.export {
        let mut open = true;
        crate::fit::Dialog::new(crate::i18n::tr("Export the map")).open(&mut open).collapsible(false).default_width(380.0).show(ctx, |ui| {
            egui::ComboBox::from_label(crate::i18n::tr("Format")).selected_text(x.format.label()).show_ui(ui, |ui| {
                for f in gf::EXPORTS {
                    ui.selectable_value(&mut x.format, f, f.label());
                }
            });
            let all = env.geo.features.len();
            let some = env.selected.len();
            ui.radio_value(&mut x.selected_only, false, crate::i18n::tf!("All {all} features"));
            ui.add_enabled_ui(some > 0, |ui| ui.radio_value(&mut x.selected_only, true, crate::i18n::tf!("The {some} selected")));
            if some == 0 {
                x.selected_only = false;
            }
            ui.label(RichText::new(hint(x.format)).color(theme::text_faint()));
            if let Some(said) = &x.said {
                ui.label(said);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Save\u{2026}")).clicked() {
                    x.said = Some(save(x, env, &mut done));
                }
                if ui.button(crate::i18n::tr("Close")).clicked() {
                    close_export = true;
                }
            });
        });
        if !open || close_export {
            io.export = None;
        }
    }
    done
}

fn hint(f: Format) -> String {
    match f {
        Format::GeoJson => crate::i18n::tr("The features as they are."),
        Format::GeoJsonL => crate::i18n::tr("One feature to a line."),
        Format::Kml | Format::Kmz => crate::i18n::tr("Colours become KML styles; other properties become extended data."),
        Format::Gpx => crate::i18n::tr("Points become waypoints and lines tracks; polygons become tracks too."),
        Format::Csv => crate::i18n::tr("Points as lat and lon columns; anything else as WKT; other properties as columns."),
        Format::Wkt => crate::i18n::tr("The geometries only, one to a line."),
        Format::TopoJson => crate::i18n::tr("One arc to each line and ring; shared borders are not merged."),
        Format::Polyline => crate::i18n::tr("Lines only, precision 5, one to a line."),
        Format::Shapefile => crate::i18n::tr("A ZIP with a set of .shp .shx .dbf .prj files for each kind of geometry, in WGS 84."),
        _ => "",
    }
    .to_string()
}

/// The features to write: all, or the selected ones, read from the text.
fn features_for(env: &Env, selected_only: bool) -> Result<Vec<Feat>, String> {
    let src = (env.source)().ok_or_else(|| crate::i18n::tr("The file is too large to export from here.").to_string())?;
    if !selected_only {
        return gf::read_geojson(&src);
    }
    let mut out = Vec::new();
    for i in &env.selected {
        let Some(f) = env.geo.features.get(*i) else { continue };
        if let Some(text) = crate::geo_edit::feature_text(&src, f.span.bytes.start)
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
        {
            out.extend(gf::feat_from_value(&v));
        }
    }
    if out.is_empty() { Err(crate::i18n::tr("The selected features could not be read.").to_string()) } else { Ok(out) }
}

fn save(x: &ExportDialog, env: &Env, done: &mut Vec<Done>) -> String {
    let feats = match features_for(env, x.selected_only) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let stem = if env.stem.is_empty() { "map".to_string() } else { env.stem.clone() };
    let made = match gf::export(x.format, &feats, &stem) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let ext = x.format.ext();
    let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Export")).set_file_name(format!("{stem}.{ext}")).add_filter(x.format.label(), &[ext]).save_file() else {
        return String::new();
    };
    match std::fs::write(&path, &made.bytes) {
        Ok(()) => {
            let n = feats.len();
            let shown = path.display();
            let mut message = crate::i18n::tf!("Saved {n} features to {shown}.");
            for note in &made.notes {
                message.push('\n');
                message.push_str(note);
            }
            done.push(Done::Said(message.clone()));
            message
        }
        Err(e) => crate::i18n::tf!("Couldn't save: {e}"),
    }
}

impl Limoniter {
    /// A new, unsaved GeoJSON tab with this text. The notes show under the map's toolbar.
    pub(super) fn open_geojson_tab(&mut self, name: String, text: String, notes: &[String]) {
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        let preset = self.new_file_preset_now();
        let mut doc = Document::untitled(name, preset);
        doc.text.set_content(text.lines().map(str::to_string).collect());
        doc.carried = true;
        doc.preview_view = settings::PreviewView::Full;
        if !notes.is_empty() {
            self.geo.notes.insert(doc.id, notes.join("  "));
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// File, Open on a map format: converts it into a new GeoJSON tab, leaving the file alone. False if it couldn't.
    pub(super) fn open_as_map(&mut self, path: &Path) -> bool {
        let files = read_with_siblings(path);
        match gf::import_files(files, &Options::default()) {
            Ok(found) => {
                let name = format!("{}.geojson", stem(&path.to_string_lossy()));
                self.open_geojson_tab(name, gf::collection_text(&found.feats), &found.notes);
                true
            }
            Err(e) => {
                warn(&crate::i18n::tf!("Couldn't turn {} into a map.\n\n{e}", path.display()));
                false
            }
        }
    }

    /// Asks whether to open a map format as a map; Yes converts it.
    pub(super) fn offer_open_as_map(&mut self, path: &Path) -> bool {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !gf::is_map_name(&name) || !path.is_file() {
            return false;
        }
        let question = crate::i18n::tf!("{name} can be shown on a map. Open it as a map? That makes a new, unsaved GeoJSON tab and leaves the file alone. Choose No to open the file as it is.");
        ask_yes_no(crate::i18n::tr("Open as a map"), &question) && self.open_as_map(path)
    }
}

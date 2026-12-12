//! The online map layers a GeoJSON map can show under or over its data: a table that is easy to extend (add a row to
//! `LAYERS`), the URL each tile is asked for at, and which layers are chosen (per file, with a remembered default).
//!
//! Nothing here fetches anything and there is no window: `geo_tiles` gets the tiles, `geo_layer_view` draws the
//! chooser. All tiles are 256 pixels (no layer in the table has other sizes; add a field when one does). Every layer is shown only when "Online map services" is on. A layer that needs a key (or a version
//! number) takes it from `Keys`, typed into Settings and kept in a side file beside them, never in the source; a
//! version can have a default, used until another is typed.

use crate::geo_proj::Projection;
use crate::geo_tiles::TileId;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One at a time (or none: the offline Natural Earth map shows).
    Base,
    /// Any number, each with an opacity, over the base.
    Overlay,
}

/// A value a layer's address needs from the person: `{key}` in the template becomes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need {
    /// What it's kept under (in `Keys`).
    pub name: &'static str,
    /// What the chooser says is needed ("needs a key").
    pub label: &'static str,
    /// What Settings calls the field.
    pub setting: &'static str,
    /// Hidden as it's typed (an API key; a version number isn't).
    pub secret: bool,
    /// What's used when nothing is typed (a version the site uses now); None for a key that must be given.
    pub default: Option<&'static str>,
}

#[derive(Clone, Copy, Debug)]
pub struct Layer {
    /// Short, lower case, never changes: it names the cache folder and is what's remembered.
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    /// `{z}` `{x}` `{y}`, `{s}` a subdomain, `{r}` retina (always empty here), `{q}` a quadkey, `{key}` the `need`.
    pub url: &'static str,
    pub subdomains: &'static [&'static str],
    /// The zooms the layer has tiles for: nothing is drawn below `min_zoom`, past `max_zoom` its tiles are stretched.
    pub min_zoom: u32,
    pub max_zoom: u32,
    /// West, south, east, north in degrees; where the layer has tiles at all.
    pub bounds: Option<[f64; 4]>,
    pub credit: &'static str,
    pub credit_link: &'static str,
    /// A second link beside the credit (OpenStreetMap's "Report a map issue").
    pub extra_link: Option<(&'static str, &'static str)>,
    pub licence: &'static str,
    pub need: Option<Need>,
    /// The map it is laid out for: its tiles are cut for that projection, so it shows on no other.
    pub proj: Projection,
}

const WORLD: Option<[f64; 4]> = None;
const US: Option<[f64; 4]> = Some([-171.8, 18.9, -67.0, 71.4]);
const OSM_CREDIT: &str = "\u{A9} OpenStreetMap contributors";
const OSM_COPYRIGHT: &str = "https://www.openstreetmap.org/copyright";
const ESRI: &str = "https://www.esri.com/";

const fn layer(id: &'static str, name: &'static str, kind: Kind, url: &'static str, zooms: (u32, u32), credit: &'static str, credit_link: &'static str, licence: &'static str) -> Layer {
    Layer { id, name, kind, url, subdomains: &[], min_zoom: zooms.0, max_zoom: zooms.1, bounds: WORLD, credit, credit_link, extra_link: None, licence, need: None, proj: Projection::Mercator }
}

/// Not a layer of tiles: the credit shown on a map holding mindat.org's locality outlines (fetched with the locality
/// search, or a boundary being edited for mindat). Never offered in the Layers menu.
pub const MINDAT_LOCALITIES: Layer = layer("mindat-localities", "mindat.org localities", Kind::Overlay, "", (0, 0), "\u{A9} mindat.org", "https://www.mindat.org/", "mindat.org's own data");

/// Every layer, bases first. The data is from mindat.org's map code (4 Dec 2026) and Macrostrat's own page.
pub const LAYERS: &[Layer] = &[
    Layer { extra_link: Some(("Report a map issue", "https://www.openstreetmap.org/fixthemap")), ..layer("osm", "OpenStreetMap", Kind::Base, "https://tile.openstreetmap.org/{z}/{x}/{y}.png", (1, 18), OSM_CREDIT, OSM_COPYRIGHT, "Data ODbL; OSMF tile usage policy") },
    layer("osm-de", "OpenStreetMap (Germany)", Kind::Base, "https://tile.openstreetmap.de/{z}/{x}/{y}.png", (1, 18), OSM_CREDIT, OSM_COPYRIGHT, "Data ODbL; openstreetmap.de fair use"),
    layer("esri-topo", "Esri World Topo", Kind::Base, "https://server.arcgisonline.com/ArcGIS/rest/services/World_Topo_Map/MapServer/tile/{z}/{y}/{x}", (0, 16), "\u{A9} Esri \u{2014} Esri, DeLorme, NAVTEQ, TomTom, Intermap, iPC, USGS, FAO, NPS, NRCAN, GeoBase, Kadaster NL, Ordnance Survey, Esri Japan, METI, Esri China (Hong Kong), and the GIS User Community", ESRI, "Esri terms: attribution; free for non-commercial or limited use"),
    layer("esri-natgeo", "Esri NatGeo", Kind::Base, "https://server.arcgisonline.com/ArcGIS/rest/services/NatGeo_World_Map/MapServer/tile/{z}/{y}/{x}", (0, 16), "\u{A9} Esri \u{2014} National Geographic, Esri, DeLorme, NAVTEQ, UNEP-WCMC, USGS, NASA, ESA, METI, NRCAN, GEBCO, NOAA, iPC", ESRI, "Esri terms; retired by Esri, may stop working"),
    Layer { subdomains: &["a", "b", "c"], ..layer("opentopomap", "OpenTopoMap", Kind::Base, "https://{s}.tile.opentopomap.org/{z}/{x}/{y}.png", (0, 17), "Map data: \u{A9} OpenStreetMap contributors, SRTM (viewfinderpanoramas.org) | Map style: \u{A9} OpenTopoMap (CC-BY-SA)", "https://opentopomap.org/credits", "CC-BY-SA; fair use, no bulk fetching") },
    layer("esri-ocean", "Esri Ocean", Kind::Base, "https://server.arcgisonline.com/ArcGIS/rest/services/Ocean/World_Ocean_Base/MapServer/tile/{z}/{y}/{x}", (0, 13), "Tiles \u{A9} Esri \u{2014} Sources: GEBCO, NOAA, CHS, OSU, UNH, CSUMB, National Geographic, DeLorme, NAVTEQ, and Esri", ESRI, "Esri terms"),
    Layer { proj: Projection::Moon, ..layer("moon-opm", "The Moon (OpenPlanetary)", Kind::Base, "https://cartocdn-gusc.global.ssl.fastly.net/opmbuilder/api/v1/map/named/opm-moon-basemap-v0-1/all/{z}/{x}/{y}.png", (0, 7), "Moon basemap: OpenPlanetary, from NASA's LRO cameras and laser altimeter", "https://openplanetarymap.org/basemaps/moon/opm-moon-basemap-v0-1/", "Offered by OpenPlanetary for anyone's maps, with this credit (checked 12 Dec 2026)") },
    Layer { proj: Projection::ArcticEsri, ..layer("esri-arctic-ocean", "Esri Arctic Ocean", Kind::Base, "https://server.arcgisonline.com/arcgis/rest/services/Polar/Arctic_Ocean_Base/MapServer/tile/{z}/{y}/{x}", (0, 16), "\u{A9} Esri, Garmin, GEBCO, NOAA NGDC, and other contributors", ESRI, "Esri terms") },
    Layer { proj: Projection::ArcticEsri, ..layer("esri-arctic-imagery", "Esri Arctic Imagery", Kind::Base, "https://server.arcgisonline.com/arcgis/rest/services/Polar/Arctic_Imagery/MapServer/tile/{z}/{y}/{x}", (0, 13), "\u{A9} Esri \u{2014} Source: Earthstar Geographics", ESRI, "Esri terms") },
    Layer { proj: Projection::Antarctic, ..layer("esri-antarctic-imagery", "Esri Antarctic Imagery", Kind::Base, "https://server.arcgisonline.com/arcgis/rest/services/Polar/Antarctic_Imagery/MapServer/tile/{z}/{y}/{x}", (0, 13), "\u{A9} Esri \u{2014} Source: Earthstar Geographics", ESRI, "Esri terms") },
    layer("macrostrat", "Macrostrat geology", Kind::Overlay, "https://tiles.macrostrat.org/carto/{z}/{x}/{y}.png", (0, 19), "Macrostrat", "https://macrostrat.org/", "CC-BY 4.0"),
    layer("esri-satellite", "Esri Satellite", Kind::Overlay, "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}", (1, 19), "\u{A9} Esri \u{2014} Source: Esri, i-cubed, USDA, USGS, AEX, GeoEye, Getmapping, Aerogrid, IGN, IGP, UPR-EGP, and the GIS User Community", ESRI, "Esri terms"),
    Layer { bounds: Some([-180.0, -75.0, 180.0, 81.0]), ..layer("geoportail", "G\u{E9}oportail France satellite", Kind::Overlay, "https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&STYLE=normal&TILEMATRIXSET=PM&FORMAT=image/jpeg&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}", (4, 19), "Geoportail France", "https://www.geoportail.gouv.fr/", "Licence Ouverte 2.0") },
    Layer { bounds: US, ..layer("esri-historic", "Esri Historic (USA)", Kind::Overlay, "https://services.arcgisonline.com/ArcGIS/rest/services/USA_Topo_Maps/MapServer/tile/{z}/{y}/{x}", (8, 15), "\u{A9} Esri", ESRI, "Esri terms") },
    Layer { bounds: US, ..layer("usgs-topo", "USGS Topo", Kind::Overlay, "https://basemap.nationalmap.gov/ArcGIS/rest/services/USGSTopo/MapServer/tile/{z}/{y}/{x}", (0, 16), "U.S. Department of the Interior | U.S. Geological Survey", "https://www.usgs.gov/", "US public domain") },
    Layer { subdomains: &["a", "b", "c", "d"], bounds: Some([16.0, 47.20, 22.58, 49.83]), ..layer("freemap-sk", "Freemap Slovakia", Kind::Overlay, "https://{s}.freemap.sk/T/{z}/{x}/{y}.jpeg", (8, 16), "\u{A9} OpenStreetMap contributors, visualization CC-By-SA 2.0 Freemap.sk", "https://www.freemap.sk/", "CC-BY-SA 2.0") },
    Layer { bounds: Some([8.78, 46.36, 17.19, 49.04]), ..layer("basemap-at", "basemap.at grey (Austria)", Kind::Overlay, "https://mapsneu.wien.gv.at/basemap/bmapgrau/normal/google3857/{z}/{y}/{x}.png", (6, 19), "Datenquelle: basemap.at", "https://basemap.at/", "CC BY 4.0") },
    layer("esri-hillshade", "Esri Hillshade", Kind::Overlay, "https://server.arcgisonline.com/ArcGIS/rest/services/Elevation/World_Hillshade/MapServer/tile/{z}/{y}/{x}", (1, 16), "Hillshade \u{A9} Esri \u{2014} Source: Esri, Airbus DS, USGS, NGA, NASA, CGIAR, N Robinson, NCEAS, NLS, OS, NMA, Geodatastyrelsen, Rijkswaterstaat, GSA, Geoland, FEMA, Intermap and the GIS user community", ESRI, "Esri terms"),
    layer("nasa-night", "NASA Earth at night", Kind::Overlay, "https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/VIIRS_CityLights_2012/default//GoogleMapsCompatible_Level8/{z}/{y}/{x}.jpg", (1, 8), "Imagery provided by services from the Global Imagery Browse Services (GIBS), operated by the NASA/GSFC/Earth Science Data and Information System (ESDIS) with funding provided by NASA/HQ.", "https://earthdata.nasa.gov/gibs", "No restrictions"),
    Layer { bounds: Some([-12.0, 49.6, 3.0, 61.7]), ..layer("os-2016", "Ordnance Survey (UK, 2016)", Kind::Overlay, "https://os.openstreetmap.org/sv/{z}/{x}/{y}.png", (5, 18), "Ordnance Survey data \u{A9} Crown copyright and database right 2016", "https://os.openstreetmap.org/", "Open Government Licence; frozen at 2016") },
    // mindat.org's own tiles are numbered by version: each build is kept under its own name and a page names the one it
    // shows (mindat's map.php names "v2", 4 Dec 2026; there's no "latest"). A newer one can be typed into Settings.
    Layer { need: Some(Need { name: "mindat-version", label: "a tile version", setting: "mindat.org locality density: tile version", secret: false, default: Some("v2") }), ..layer("mindat-density", "mindat.org locality density", Kind::Overlay, "https://www.mindat.org/tiles/locality-density/{key}/{z}/{x}/{y}.png", (2, 7), "Recorded locality density \u{A9} mindat.org", "https://www.mindat.org/", "mindat.org's own site") },
    // The Moon, and the polar maps: tiles cut for their own projections (checked 10 Dec 2026: all served). Esri's Arctic
    // tiles are laid out in EPSG:5936, not 3995, so they go with the map of that name; the Arctic of EPSG:3995 has the
    // offline coastlines only. Esri's Antarctic is EPSG:3031.
    Layer { proj: Projection::ArcticEsri, ..layer("esri-arctic-names", "Esri Arctic place names", Kind::Overlay, "https://server.arcgisonline.com/arcgis/rest/services/Polar/Arctic_Ocean_Reference/MapServer/tile/{z}/{y}/{x}", (0, 16), "\u{A9} Esri \u{2014} Sources: Esri, GEBCO, NOAA, National Geographic, Garmin, HERE, Geonames.org, and other contributors", ESRI, "Esri terms") },
];

/// What a layer needs before it can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    Yes,
    Needs(Need),
}

pub fn find(id: &str) -> Option<&'static Layer> {
    LAYERS.iter().find(|l| l.id == id)
}

/// Every `Need` in the table, once each (what Settings has fields for).
pub fn needs() -> Vec<Need> {
    let mut out: Vec<Need> = Vec::new();
    for need in LAYERS.iter().filter_map(|l| l.need) {
        if !out.contains(&need) {
            out.push(need);
        }
    }
    out
}

/// A text made safe to put in a URL.
fn escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The quadkey of a tile (Bing style).
pub fn quadkey(id: TileId) -> String {
    (1..=id.z).rev().map(|i| {
        let mask = 1u32 << (i - 1);
        char::from(b'0' + u8::from(id.x & mask != 0) + 2 * u8::from(id.y & mask != 0))
    }).collect()
}

impl Layer {
    pub fn ready(&self, keys: &Keys) -> Ready {
        match self.need {
            Some(need) if keys.get(need.name).or(need.default).is_none() => Ready::Needs(need),
            _ => Ready::Yes,
        }
    }

    /// Where a tile is: None if the layer isn't ready (its key is missing) or the template isn't understood.
    pub fn tile_url(&self, id: TileId, keys: &Keys) -> Option<String> {
        let key = match self.need {
            Some(need) => Some(escape(keys.get(need.name).or(need.default)?)),
            None => None,
        };
        let subdomain = if self.subdomains.is_empty() { "" } else { self.subdomains[(id.x + id.y) as usize % self.subdomains.len()] };
        let url = self
            .url
            .replace("{z}", &id.z.to_string())
            .replace("{x}", &id.x.to_string())
            .replace("{y}", &id.y.to_string())
            .replace("{s}", subdomain)
            .replace("{r}", "")
            .replace("{q}", &quadkey(id))
            .replace("{key}", key.as_deref().unwrap_or(""));
        (!url.contains('{') && url.starts_with("https://")).then_some(url)
    }

    /// Whether anything is drawn at this (fractional) zoom.
    pub fn shows_at(&self, zoom: f64) -> bool {
        zoom >= f64::from(self.min_zoom)
    }
}

/// What the person typed for layers that need it: kept beside the settings in `map-keys.txt`, one `name=value` a line.
/// Never in the source, never in a test (tests make their own).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys(BTreeMap<String, String>);

impl Keys {
    pub fn parse(text: &str) -> Keys {
        Keys(text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).filter(|(k, v)| !k.is_empty() && !v.is_empty()).collect())
    }

    pub fn text(&self) -> String {
        self.0.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str).filter(|v| !v.is_empty())
    }

    pub fn set(&mut self, name: &str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            self.0.remove(name);
        } else {
            self.0.insert(name.to_string(), value.to_string());
        }
    }

    fn file() -> Option<std::path::PathBuf> {
        Some(crate::settings::data_folder()?.join("map-keys.txt"))
    }

    /// The saved keys (once, then as changed).
    pub fn current() -> Keys {
        Self::shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Changes the saved keys and writes them.
    pub fn edit(change: impl FnOnce(&mut Keys)) {
        let mut keys = Self::shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        change(&mut keys);
        if let Some(file) = Self::file() {
            let _ = std::fs::write(file, keys.text());
        }
    }

    fn shared() -> &'static Mutex<Keys> {
        static KEYS: std::sync::OnceLock<Mutex<Keys>> = std::sync::OnceLock::new();
        KEYS.get_or_init(|| Mutex::new(Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(Keys::default, |t| Keys::parse(&t))))
    }
}

/// The layers that are on: one base (or none) and overlays, each with an opacity, bottom first.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub base: Option<String>,
    pub overlays: Vec<(String, f32)>,
    /// Which map: the Earth, the Moon or a polar one. Layers are for one of them.
    pub map: Projection,
}

impl Default for Selection {
    /// OpenStreetMap, as before there was a choice.
    fn default() -> Self {
        Selection { base: Some("osm".into()), overlays: Vec::new(), map: Projection::Mercator }
    }
}

impl Selection {
    /// Changes the map. The base layer becomes the first one made for it (or none), and overlays for other maps go.
    pub fn set_map(&mut self, map: Projection) {
        if self.map == map {
            return;
        }
        self.map = map;
        self.base = LAYERS.iter().find(|l| l.kind == Kind::Base && l.proj == map).map(|l| l.id.to_string());
        self.overlays.retain(|(id, _)| find(id).is_some_and(|l| l.proj == map));
    }

    pub fn has_overlay(&self, id: &str) -> bool {
        self.overlays.iter().any(|(o, _)| o == id)
    }

    pub fn set_overlay(&mut self, id: &str, on: bool) {
        if on && !self.has_overlay(id) {
            self.overlays.push((id.to_string(), 1.0));
        } else if !on {
            self.overlays.retain(|(o, _)| o != id);
        }
    }

    /// The layers to draw, bottom first, with their opacity: only ones in the table.
    pub fn visible(&self) -> Vec<(&'static Layer, f32)> {
        let base = self.base.as_deref().and_then(find).filter(|l| l.kind == Kind::Base && l.proj == self.map).map(|l| (l, 1.0));
        let overlays = self.overlays.iter().filter_map(|(id, a)| find(id).filter(|l| l.kind == Kind::Overlay && l.proj == self.map).map(|l| (l, a.clamp(0.0, 1.0))));
        base.into_iter().chain(overlays).collect()
    }

    /// `base=osm;over=macrostrat:0.6,esri-hillshade:1`
    pub fn text(&self) -> String {
        let overlays: Vec<String> = self.overlays.iter().map(|(id, a)| format!("{id}:{a:.2}")).collect();
        let map = if self.map == Projection::Mercator { String::new() } else { format!(";map={}", self.map.id()) };
        format!("base={};over={}{map}", self.base.as_deref().unwrap_or("none"), overlays.join(","))
    }

    pub fn parse(text: &str) -> Selection {
        let mut s = Selection { base: None, overlays: Vec::new(), map: Projection::Mercator };
        for part in text.split(';') {
            match part.split_once('=') {
                Some(("map", v)) => s.map = Projection::from_id(v).unwrap_or_default(),
                Some(("base", v)) if v != "none" && !v.is_empty() => s.base = Some(v.to_string()),
                Some(("over", v)) => {
                    for item in v.split(',').filter(|i| !i.is_empty()) {
                        let (id, a) = item.split_once(':').unwrap_or((item, "1"));
                        if !s.has_overlay(id) {
                            s.overlays.push((id.to_string(), a.parse::<f32>().map_or(1.0, |a| a.clamp(0.0, 1.0))));
                        }
                    }
                }
                _ => {}
            }
        }
        s
    }
}

/// What's remembered between sessions, in `geo-layers.txt` beside the settings: the default and a choice per file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerPrefs {
    pub default: Selection,
    /// Most recently used last.
    pub files: Vec<(String, Selection)>,
}

/// The most files remembered.
const MOST_FILES: usize = 200;

impl LayerPrefs {
    pub fn parse(text: &str) -> LayerPrefs {
        let mut p = LayerPrefs::default();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("default\t") {
                p.default = Selection::parse(v);
            } else if let Some((path, v)) = line.strip_prefix("file\t").and_then(|r| r.split_once('\t')) {
                p.files.push((path.to_string(), Selection::parse(v)));
            }
        }
        p
    }

    pub fn text(&self) -> String {
        let mut out = format!("default\t{}\n", self.default.text());
        for (path, s) in &self.files {
            out.push_str(&format!("file\t{path}\t{}\n", s.text()));
        }
        out
    }

    /// What a file shows: its own choice, else the default.
    pub fn for_file(&self, path: &str) -> Selection {
        self.files.iter().find(|(p, _)| p == path).map_or_else(|| self.default.clone(), |(_, s)| s.clone())
    }

    /// As `for_file`, for a file that may not have a path (an unsaved one gets the default).
    pub fn layers_for(&self, path: Option<&str>) -> Selection {
        path.map_or_else(|| self.default.clone(), |p| self.for_file(p))
    }

    /// Remembers a file's choice (unless it's the default, when it's forgotten).
    pub fn remember(&mut self, path: &str, selection: &Selection) {
        self.files.retain(|(p, _)| p != path);
        if *selection != self.default {
            self.files.push((path.to_string(), selection.clone()));
        }
        let extra = self.files.len().saturating_sub(MOST_FILES);
        self.files.drain(..extra);
    }

    fn file() -> Option<std::path::PathBuf> {
        Some(crate::settings::data_folder()?.join("geo-layers.txt"))
    }

    pub fn load() -> LayerPrefs {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(LayerPrefs::default, |t| Self::parse(&t))
    }

    pub fn save(&self) {
        if let Some(f) = Self::file() {
            let _ = std::fs::write(f, self.text());
        }
    }
}

#[cfg(test)]
#[path = "geo_layers_tests.rs"]
mod tests;

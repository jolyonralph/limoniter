//! Drawing the GeoJSON map and handling the mouse on it: the base map (or OpenStreetMap tiles, if the setting lets),
//! a graticule, the features in their simplestyle colours, hover, click, pan and zoom, a scale bar and the
//! pointer's longitude and latitude. The arithmetic is in `geo_math` and `geo_scene`.

use crate::geo_basemap::Layer;
use crate::geo_math::{self as gm, P};
use crate::geo_proj::Projection;
use crate::geo_scene::{Part, Projected, Scene, VertexHit, fit_in, pick, pick_vertex, zoom_about};
use crate::geo_layers::Keys;
use crate::geo_tiles::{self as tiles, Loader, TileKey};
use crate::geojson::{Feature, Geo, MarkerSize};
use crate::theme;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, vec2};
use std::collections::HashMap;
use std::sync::Arc;

pub const MIN_ZOOM: f64 = 0.0;
pub const MAX_ZOOM: f64 = 22.0;

/// Where the map is looking.
pub struct View {
    pub centre: P,
    pub zoom: f64,
    /// A box (west, south, east, north) to fit at the next draw: the data, at first.
    pub fit: Option<[f64; 4]>,
    /// The first draw fits the data.
    pub started: bool,
    pub base: bool,
    /// Which map: the Earth, the Moon or a polar one.
    pub proj: Projection,
}

impl Default for View {
    fn default() -> Self {
        View { centre: [0.5, 0.5], zoom: 1.0, fit: None, started: false, base: true, proj: Projection::Mercator }
    }
}

impl View {
    pub fn zoom_by(&mut self, steps: f64) {
        self.zoom = (self.zoom + steps).clamp(MIN_ZOOM, MAX_ZOOM);
    }
}

/// Online map tiles: where they come from, the pictures made from them so far, and the layers to draw (bottom first,
/// each with its opacity), which the host sets each frame from the tab's choice.
pub struct Tiles {
    pub loader: Arc<Loader>,
    pub textures: HashMap<TileKey, egui::TextureHandle>,
    pub layers: Vec<(&'static crate::geo_layers::Layer, f32)>,
    pub keys: Keys,
}

/// What happened on the map this frame.
#[derive(Default)]
pub struct Output {
    /// A feature was clicked (an index into `Geo::features`).
    pub clicked: Option<usize>,
    /// The feature under the pointer.
    pub hovered: Option<usize>,
    /// The vertex under the pointer (within 7 pixels), of the data as read.
    pub vertex: Option<VertexHit>,
    /// The projection as drawn this frame, for whatever is layered on top.
    pub frame: Option<Frame>,
    /// What the mouse and keys asked of the text this frame (with a `Draw`).
    pub actions: Vec<crate::geo_actions::Action>,
    pub note: Option<String>,
    /// Text pasted on the map with Ctrl+V.
    pub pasted: Option<String>,
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn with_opacity(c: Color32, opacity: f32) -> Color32 {
    c.gamma_multiply(opacity.clamp(0.0, 1.0))
}

/// The map's colours, from the theme.
struct Ink {
    sea: Color32,
    graticule: Color32,
    coast: Color32,
    border: Color32,
    lake: Color32,
    text: Color32,
    accent: Color32,
}

impl Ink {
    fn now() -> Self {
        let (back, text, accent) = (theme::editor_back(), theme::editor_text(), theme::accent());
        let water = if theme::document_is_light() { Color32::from_rgb(120, 170, 230) } else { Color32::from_rgb(40, 80, 140) };
        Ink {
            sea: theme::mix(back, water, 0.22),
            graticule: theme::mix(back, text, 0.09),
            coast: theme::mix(back, text, 0.6),
            border: theme::mix(back, text, 0.28),
            lake: theme::mix(back, water, 0.8),
            text: theme::text_dim(),
            accent,
        }
    }
}

/// How the world square is laid on the screen: the map's projection. Web Mercator: `world` and `lon_lat` in `geo_math`
/// go between longitude/latitude and the world square (0 to 1 each way, y down); this goes on to pixels.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The map's place on the screen.
    pub rect: Rect,
    /// The place in the world square at the rect's middle.
    pub centre: P,
    /// Pixels to the whole world's width: 256 * 2^zoom.
    pub scale: f64,
    /// The map's projection.
    pub proj: Projection,
}

impl Frame {
    /// The frame for a view drawn in a rect.
    pub fn of(view: &View, rect: Rect) -> Frame {
        Frame { rect, centre: view.centre, scale: gm::TILE * 2f64.powf(view.zoom), proj: view.proj }
    }

    /// A longitude and latitude on the screen.
    #[allow(dead_code, reason = "public for the editing layer to be built on this viewer (see NOTES.md)")]
    pub fn lon_lat_to_screen(self, lon: f64, lat: f64) -> Pos2 {
        self.to_screen(self.proj.world(lon, lat))
    }

    /// The longitude and latitude at a point of the screen.
    #[allow(dead_code, reason = "public for the editing layer to be built on this viewer (see NOTES.md)")]
    pub fn screen_to_lon_lat(self, pos: Pos2) -> [f64; 2] {
        self.proj.lon_lat(self.to_world(pos))
    }

    /// A place in the world square on the screen.
    pub fn to_screen(self, p: P) -> Pos2 {
        Pos2::new(self.rect.center().x + ((p[0] - self.centre[0]) * self.scale) as f32, self.rect.center().y + ((p[1] - self.centre[1]) * self.scale) as f32)
    }

    /// The place in the world square at a point of the screen.
    pub fn to_world(self, pos: Pos2) -> P {
        [self.centre[0] + f64::from(pos.x - self.rect.center().x) / self.scale, self.centre[1] + f64::from(pos.y - self.rect.center().y) / self.scale]
    }

    /// Whether a box in the world square is in view (with a margin in pixels).
    fn sees(self, b: &[f64; 4], margin: f64) -> bool {
        let m = margin / self.scale;
        let (a, c) = (self.to_world(self.rect.min), self.to_world(self.rect.max));
        b[2] >= a[0] - m && b[0] <= c[0] + m && b[3] >= a[1] - m && b[1] <= c[1] + m
    }
}

/// The entry point: draws the map in the room left in `ui`, and takes the mouse (drag pans, wheel zooms at the
/// pointer, double click zooms in, click picks a feature). `view` is where it looks (and is moved by the mouse),
/// `geo` and `scene` the data (`Scene::new(&geo)`), `highlight` the feature the caret is in, `osm` the tiles if
/// the setting has them. What happened is in the `Output`.
/// What's drawn on a map that isn't the file's own.
#[derive(Default)]
pub struct Extras<'a> {
    /// An outline to work against (a mindat.org locality's parent, while its boundary is edited): drawn dashed under
    /// the features, never picked, selected or edited.
    pub reference: Option<&'a mut Scene>,
    /// Credits for where the data came from, shown with the layers' own.
    pub credits: Vec<&'static crate::geo_layers::Layer>,
    /// Pictures with a place (GeoTIFFs), laid over the tiles and under the features.
    pub pictures: Vec<Picture<'a>>,
}

/// A picture on the map: its pixels' place, the texture they are in, and how solid it is.
pub struct Picture<'a> {
    pub raster: &'a crate::geo_tiff::GeoRaster,
    pub texture: egui::TextureId,
    pub opacity: f32,
}

#[allow(clippy::too_many_arguments, reason = "the map's data, its view and what's drawn with it, none worth a struct of its own")]
pub fn show(ui: &mut Ui, view: &mut View, geo: &Geo, scene: &mut Scene, highlight: Option<usize>, osm: Option<&mut Tiles>, mut draw: Option<&mut crate::geo_draw::Draw>, extras: Extras<'_>) -> Output {
    let size = ui.available_size().max(vec2(80.0, 80.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let mut out = Output::default();
    let ink = Ink::now();

    if !view.started || view.fit.is_some() {
        let bbox = view.fit.take().or(geo.bbox);
        match bbox {
            Some(b) => (view.centre, view.zoom) = fit_in(view.proj, b, f64::from(rect.width()), f64::from(rect.height())),
            None => {
                let (centre, zoom) = view.proj.home();
                // The Earth and the Moon open on the whole world; a polar map on its pole.
                let whole = (f64::from(rect.width().min(rect.height())) / gm::TILE).max(1.0).log2();
                (view.centre, view.zoom) = (centre, if view.proj.is_polar() { zoom.max(whole - 1.0) } else { whole });
            }
        }
        view.started = true;
    }

    // The editing tools get the mouse first; what they don't use pans and zooms the map.
    let frame = Frame::of(view, rect);
    let data = scene.at_zoom(view.zoom);
    let per_pixel = 1.0 / frame.scale;
    let hovered = response.hover_pos().and_then(|pos| pick(&data, frame.to_world(pos), per_pixel, 6.0));
    let mut captured = false;
    let mut select_tool = true;
    if let Some(d) = draw.as_deref_mut() {
        let result = crate::geo_draw::interact(ui, &response, frame, geo, scene, d, hovered);
        captured = result.captured;
        out.actions = result.actions;
        out.note = result.note;
        out.pasted = result.pasted;
        select_tool = matches!(d.tool, crate::geo_draw::Tool::Select);
    }
    if response.dragged() && !captured {
        let d = response.drag_delta();
        view.centre = [view.centre[0] - f64::from(d.x) / frame.scale, view.centre[1] - f64::from(d.y) / frame.scale];
    }
    if let Some(pos) = response.hover_pos() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let steps = f64::from(scroll) * 0.004 + f64::from(pinch).log2();
        if steps != 0.0 {
            let new = (view.zoom + steps).clamp(MIN_ZOOM, MAX_ZOOM);
            let mouse = [f64::from(pos.x - rect.center().x), f64::from(pos.y - rect.center().y)];
            view.centre = zoom_about(view.centre, view.zoom, new, mouse);
            view.zoom = new;
        }
        if response.double_clicked() && select_tool {
            let new = (view.zoom + 1.0).clamp(MIN_ZOOM, MAX_ZOOM);
            let mouse = [f64::from(pos.x - rect.center().x), f64::from(pos.y - rect.center().y)];
            view.centre = zoom_about(view.centre, view.zoom, new, mouse);
            view.zoom = new;
        }
    }
    // The world's top and bottom can't be dragged out of view.
    view.centre[1] = view.centre[1].clamp(0.0, 1.0);
    let frame = Frame::of(view, rect);

    let data = scene.at_zoom(view.zoom);
    if response.clicked() && select_tool {
        out.clicked = hovered;
    }
    out.hovered = hovered;
    out.frame = Some(frame);
    out.vertex = response.hover_pos().and_then(|pos| pick_vertex(&scene.full, frame.to_world(pos), per_pixel, 7.0));
    if draw.as_deref().is_some_and(|d| d.tool != crate::geo_draw::Tool::Select) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    } else if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    } else if response.dragged() && !captured {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ink.sea);
    draw_graticule(&painter, &frame, &ink);
    if view.base && view.proj.is_earth() {
        draw_basemap(&painter, &frame, view.zoom, &ink);
    }
    let mut credits: Vec<&'static crate::geo_layers::Layer> = Vec::new();
    if let Some(osm) = osm {
        credits = draw_tiles(ui, &painter, &frame, view.zoom, osm);
    }
    credits.extend(extras.credits);
    draw_pictures(&painter, &frame, &extras.pictures);
    if let Some(outline_scene) = extras.reference.filter(|r| r.full.proj == view.proj) {
        draw_reference(&painter, &frame, view.zoom, outline_scene, &ink);
    }
    draw_features(&painter, &frame, view.zoom, &data, geo, scene, &ink, highlight, hovered);
    if let Some(d) = draw.as_deref() {
        crate::geo_draw::paint(&painter, &frame, geo, scene, d);
    }

    // The pointer's place, and the scale bar.
    let mut note = String::new();
    if let Some(pos) = response.hover_pos() {
        note = readout(view.proj, frame.screen_to_lon_lat(pos));
    }
    let [_, centre_lat] = view.proj.lon_lat(frame.centre);
    let per_pixel_metres = view.proj.metres_per_pixel(centre_lat, view.zoom);
    let (metres, label) = gm::scale_length(per_pixel_metres * 120.0);
    let bar_px = (metres / per_pixel_metres) as f32;
    let corner = rect.left_bottom() + vec2(10.0, -10.0);
    let font = egui::FontId::proportional(11.5);
    if bar_px > 4.0 {
        let backing = Rect::from_min_size(corner + vec2(-4.0, -38.0), vec2(bar_px.max(140.0) + 8.0, 36.0));
        painter.rect_filled(backing, 3.0, with_opacity(theme::editor_back(), 0.75));
        let y = corner.y - 10.0;
        let stroke = Stroke::new(1.5, ink.text);
        painter.line_segment([Pos2::new(corner.x, y), Pos2::new(corner.x + bar_px, y)], stroke);
        painter.line_segment([Pos2::new(corner.x, y - 4.0), Pos2::new(corner.x, y + 4.0)], stroke);
        painter.line_segment([Pos2::new(corner.x + bar_px, y - 4.0), Pos2::new(corner.x + bar_px, y + 4.0)], stroke);
        painter.text(Pos2::new(corner.x + bar_px + 6.0, y), egui::Align2::LEFT_CENTER, label, font.clone(), ink.text);
        painter.text(Pos2::new(corner.x, y - 8.0), egui::Align2::LEFT_BOTTOM, &note, font.clone(), ink.text);
    } else if !note.is_empty() {
        painter.text(corner, egui::Align2::LEFT_BOTTOM, &note, font.clone(), ink.text);
    }
    draw_credits(ui, &painter, rect, &credits, ink.text, &font);

    // What's under the pointer.
    if let Some(index) = hovered
        && select_tool
        && !captured
        && let Some(feature) = geo.features.get(index)
    {
        response.on_hover_ui_at_pointer(|ui| properties_ui(ui, feature));
    }
    out
}

/// A feature's kind and properties, as the tooltip shows them.
fn properties_ui(ui: &mut Ui, feature: &Feature) {
    ui.set_max_width(320.0);
    ui.label(egui::RichText::new(feature.label()).strong());
    if feature.label() != feature.kind {
        ui.label(egui::RichText::new(&feature.kind).color(theme::text_dim()));
    }
    for (key, value) in feature.props.iter().take(14) {
        let shown: String = value.chars().take(80).collect();
        ui.label(egui::RichText::new(format!("{key}: {shown}")).size(12.0));
    }
    if feature.props.len() > 14 {
        ui.label(egui::RichText::new(crate::i18n::tf!("and {} more", feature.props.len() - 14)).color(theme::text_dim()));
    }
}

/// The nicest spacing in degrees for lines at least `least` pixels apart.
fn graticule_step(scale: f64, least: f64) -> f64 {
    const STEPS: [f64; 16] = [90.0, 45.0, 30.0, 15.0, 10.0, 5.0, 2.0, 1.0, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01, 0.005, 0.001];
    let px_per_degree = scale / 360.0;
    STEPS.iter().rev().copied().find(|s| s * px_per_degree >= least).unwrap_or(90.0)
}

fn draw_graticule(painter: &egui::Painter, frame: &Frame, ink: &Ink) {
    let step = graticule_step(frame.scale, 70.0);
    let stroke = Stroke::new(1.0, ink.graticule);
    let font = egui::FontId::proportional(10.5);
    if frame.proj.is_polar() {
        draw_polar_graticule(painter, frame, ink, &font);
        return;
    }
    let [west, north] = frame.proj.lon_lat(frame.to_world(frame.rect.left_top()));
    let [east, south] = frame.proj.lon_lat(frame.to_world(frame.rect.right_bottom()));
    let mut lon = (west / step).floor() * step;
    while lon <= east + step {
        let x = frame.to_screen(frame.proj.world(lon, 0.0)).x;
        painter.line_segment([Pos2::new(x, frame.rect.top()), Pos2::new(x, frame.rect.bottom())], stroke);
        painter.text(Pos2::new(x + 3.0, frame.rect.top() + 2.0), egui::Align2::LEFT_TOP, format_degrees(lon, step), font.clone(), ink.text.gamma_multiply(0.7));
        lon += step;
    }
    let mut lat = (south / step).floor() * step;
    while lat <= north + step && lat <= 90.0 {
        if lat.abs() <= gm::MAX_LAT {
            let y = frame.to_screen(frame.proj.world(0.0, lat)).y;
            painter.line_segment([Pos2::new(frame.rect.left(), y), Pos2::new(frame.rect.right(), y)], stroke);
            painter.text(Pos2::new(frame.rect.left() + 3.0, y - 1.0), egui::Align2::LEFT_BOTTOM, format_degrees(lat, step), font.clone(), ink.text.gamma_multiply(0.7));
        }
        lat += step;
    }
}

/// A polar map's graticule: meridians as spokes from the pole and parallels as circles, drawn as many short lines.
fn draw_polar_graticule(painter: &egui::Painter, frame: &Frame, ink: &Ink, font: &egui::FontId) {
    let proj = frame.proj;
    let (south, north) = proj.lat_range();
    let stroke = Stroke::new(1.0, ink.graticule);
    let label = ink.text.gamma_multiply(0.7);
    let on_screen = |p: Pos2| frame.rect.expand(40.0).contains(p);
    // Parallels every 10 degrees (finer when zoomed far in), meridians every 30.
    let parallel_step = if frame.scale > 256.0 * 2f64.powi(8) { 1.0 } else if frame.scale > 256.0 * 2f64.powi(6) { 5.0 } else { 10.0 };
    let meridian_step = if frame.scale > 256.0 * 2f64.powi(8) { 5.0 } else if frame.scale > 256.0 * 2f64.powi(6) { 15.0 } else { 30.0 };
    let mut lat = (south / parallel_step).ceil() * parallel_step;
    while lat <= north {
        if lat.abs() < 89.999 {
            let points: Vec<Pos2> = (0..=180).map(|i| frame.to_screen(proj.world(-180.0 + f64::from(i) * 2.0, lat))).collect();
            if points.iter().any(|p| on_screen(*p)) {
                painter.add(Shape::line(points.clone(), stroke));
                if let Some(at) = points.iter().copied().filter(|p| frame.rect.shrink(14.0).contains(*p)).min_by(|a, b| a.y.total_cmp(&b.y)) {
                    painter.text(at + vec2(3.0, 0.0), egui::Align2::LEFT_TOP, format_degrees(lat, parallel_step), font.clone(), label);
                }
            }
        }
        lat += parallel_step;
    }
    let mut lon = -180.0;
    while lon < 180.0 {
        let points: Vec<Pos2> = (0..=36).map(|i| frame.to_screen(proj.world(lon, south + (north - south) * f64::from(i) / 36.0))).collect();
        if points.iter().any(|p| on_screen(*p)) {
            painter.add(Shape::line(points.clone(), stroke));
            if let Some(at) = points.iter().copied().rev().find(|p| frame.rect.shrink(14.0).contains(*p)) {
                painter.text(at + vec2(3.0, 0.0), egui::Align2::LEFT_TOP, format_degrees(lon, meridian_step), font.clone(), label);
            }
        }
        lon += meridian_step;
    }
}

/// What the pointer's place is called at the map's foot: latitude and longitude, and for a map with a coordinate
/// system of its own (a polar one) its easting and northing in metres.
pub fn readout(proj: Projection, [lon, lat]: [f64; 2]) -> String {
    let degrees = format!("{lat:.5}\u{B0}, {lon:.5}\u{B0}");
    match proj {
        Projection::Mercator => degrees,
        Projection::Moon => crate::i18n::tf!("{degrees} (on the Moon)"),
        _ => {
            let [e, n] = proj.metres(lon, lat);
            let code = proj.code();
            crate::i18n::tf!("{degrees}  {code}: {e:.0} m E, {n:.0} m N")
        }
    }
}

fn format_degrees(value: f64, step: f64) -> String {
    let digits = if step >= 1.0 { 0 } else { (-step.log10().floor()) as usize };
    format!("{value:.digits$}\u{B0}")
}

fn draw_basemap(painter: &egui::Painter, frame: &Frame, zoom: f64, ink: &Ink) {
    let Some(map) = crate::geo_basemap::basemap_for(frame.proj) else { return };
    let scale = map.for_zoom(zoom);
    let lines = |paths: &[crate::geo_basemap::Path], colour: Color32, width: f32, closed: bool| {
        for path in paths {
            if !frame.sees(&path.bounds, 2.0) {
                continue;
            }
            // Tiny paths at this zoom are a dot at most.
            if (path.bounds[2] - path.bounds[0]) * frame.scale < 0.5 && (path.bounds[3] - path.bounds[1]) * frame.scale < 0.5 {
                continue;
            }
            let points: Vec<Pos2> = path.points.iter().map(|p| frame.to_screen(*p)).collect();
            painter.add(if closed { Shape::closed_line(points, Stroke::new(width, colour)) } else { Shape::line(points, Stroke::new(width, colour)) });
        }
    };
    lines(scale.layer(Layer::Border), ink.border, 0.8, false);
    lines(scale.layer(Layer::Lake), ink.lake, 1.0, true);
    lines(scale.layer(Layer::Coast), ink.coast, 1.2, false);
}

/// Draws the tiles that are in hand, layer by layer, and asks for the rest. Gives the layers that are showing (whose
/// credits are to be shown).
fn draw_tiles(ui: &Ui, painter: &egui::Painter, frame: &Frame, zoom: f64, osm: &mut Tiles) -> Vec<&'static crate::geo_layers::Layer> {
    for (key, bytes) in osm.loader.take_ready() {
        if let Some((w, h, rgba)) = tiles::decode_tile(&bytes) {
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let texture = ui.ctx().load_texture(format!("map-{}-{}-{}-{}", key.layer, key.id.z, key.id.x, key.id.y), image, egui::TextureOptions::LINEAR);
            osm.textures.insert(key, texture);
        }
    }
    let (width, height) = (f64::from(frame.rect.width()), f64::from(frame.rect.height()));
    let mut showing = Vec::new();
    let mut waiting = osm.loader.busy();
    let mut in_view: Vec<TileKey> = Vec::new();
    for (layer, opacity) in osm.layers.clone() {
        if layer.proj != frame.proj || !layer.shows_at(zoom) || layer.ready(&osm.keys) != crate::geo_layers::Ready::Yes {
            continue;
        }
        showing.push(layer);
        let tint = Color32::from_white_alpha((opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
        for (id, column) in tiles::visible_placed_in(zoom, frame.centre, width, height, layer.max_zoom, layer.bounds, !frame.proj.is_polar()) {
            let key = TileKey { layer: layer.id, id };
            in_view.push(key);
            let n = 2f64.powi(id.z as i32);
            match osm.textures.get(&key) {
                Some(texture) => {
                    let min = frame.to_screen([column as f64 / n, f64::from(id.y) / n]);
                    let max = frame.to_screen([(column as f64 + 1.0) / n, f64::from(id.y + 1) / n]);
                    // A hair over, so no seams show.
                    let area = Rect::from_min_max(min, max + vec2(0.5, 0.5));
                    painter.image(texture.id(), area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint);
                }
                None => {
                    if let Some(url) = layer.tile_url(id, &osm.keys) {
                        osm.loader.request(key, url);
                    }
                    waiting |= !osm.loader.failed_lately(key);
                }
            }
        }
    }
    // Only the tiles in view are kept as pictures.
    if osm.textures.len() > 250 {
        osm.textures.retain(|key, _| in_view.contains(key));
    }
    if waiting {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
    }
    showing
}

/// Pictures with a place, each drawn as a grid of small quads whose corners are put where the map has their places, so a
/// picture laid out in one projection comes out right on another.
fn draw_pictures(painter: &egui::Painter, frame: &Frame, pictures: &[Picture<'_>]) {
    const N: usize = 24;
    for picture in pictures {
        let (w, h) = (picture.raster.width as f64, picture.raster.height as f64);
        let tint = Color32::from_white_alpha((picture.opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut mesh = egui::Mesh::with_texture(picture.texture);
        for j in 0..=N {
            for i in 0..=N {
                let (u, v) = (i as f64 / N as f64, j as f64 / N as f64);
                let [lon, lat] = picture.raster.lon_lat(u * w, v * h);
                let pos = frame.lon_lat_to_screen(lon, lat);
                mesh.vertices.push(egui::epaint::Vertex { pos: if pos.x.is_finite() && pos.y.is_finite() { pos } else { Pos2::ZERO }, uv: Pos2::new(u as f32, v as f32), color: tint });
            }
        }
        for j in 0..N {
            for i in 0..N {
                let a = (j * (N + 1) + i) as u32;
                let row = (N + 1) as u32;
                mesh.indices.extend([a, a + 1, a + row, a + 1, a + row + 1, a + row]);
            }
        }
        painter.add(Shape::mesh(mesh));
    }
}

/// The credit of each layer showing, in the map's bottom right corner, each a link to its own page (and a second
/// link where a layer has one). Layers that share a credit show it once.
fn draw_credits(ui: &Ui, painter: &egui::Painter, rect: Rect, layers: &[&'static crate::geo_layers::Layer], ink: Color32, font: &egui::FontId) {
    let mut seen: Vec<&str> = Vec::new();
    let mut bottom = rect.bottom() - 6.0;
    for layer in layers.iter().rev().filter(|l| {
        let fresh = !seen.contains(&l.credit);
        seen.push(l.credit);
        fresh
    }) {
        let mut entries = vec![(layer.credit.to_string(), layer.credit_link, crate::i18n::tf!("Open the page for {}", layer.name))];
        if let Some((text, link)) = layer.extra_link {
            entries.push((crate::i18n::tr(text).to_string(), link, crate::i18n::tr(text).to_string()));
        }
        for (text, link, tip) in entries.into_iter().rev() {
            let galley = painter.layout(text, font.clone(), ink, (rect.width() * 0.6).max(120.0));
            let at = Pos2::new(rect.right() - galley.size().x - 8.0, bottom - galley.size().y);
            let area = Rect::from_min_size(at, galley.size()).expand(3.0);
            painter.rect_filled(area, 3.0, with_opacity(theme::editor_back(), 0.8));
            let response = ui.interact(area, ui.make_persistent_id(("map-credit", link, at.y as i32)), Sense::click());
            let underline = if response.hovered() { Stroke::new(1.0, ink) } else { Stroke::NONE };
            painter.galley(at, galley.clone(), ink);
            painter.line_segment([at + vec2(0.0, galley.size().y), at + galley.size()], underline);
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.on_hover_text(tip).clicked() {
                let _ = crate::platform::open_web_page(link);
            }
            bottom = area.top() - 2.0;
        }
    }
}

/// An outline only to work against: dashed, unfilled, in the text's colour so it reads on any base map, and drawn
/// under the features so they're always on top.
fn draw_reference(painter: &egui::Painter, frame: &Frame, zoom: f64, scene: &mut Scene, ink: &Ink) {
    let data = scene.at_zoom(zoom);
    let stroke = Stroke::new(2.0, ink.text.gamma_multiply(0.85));
    let clip = frame.rect.expand(4.0);
    for items in &data.features {
        for item in items {
            if !frame.sees(&item.bounds, 12.0) {
                continue;
            }
            match &item.part {
                Part::Polygon(rings) => {
                    for ring in rings {
                        let mut points: Vec<Pos2> = ring.iter().map(|p| frame.to_screen(*p)).collect();
                        if let (Some(first), Some(last)) = (points.first().copied(), points.last().copied())
                            && first != last
                        {
                            points.push(first);
                        }
                        dashed(painter, &points, stroke, clip);
                    }
                }
                Part::Line(points) => {
                    let points: Vec<Pos2> = points.iter().map(|p| frame.to_screen(*p)).collect();
                    dashed(painter, &points, stroke, clip);
                }
                Part::Point(p) => {
                    painter.circle_stroke(frame.to_screen(*p), 5.0, stroke);
                }
            }
        }
    }
}

/// The part of a segment inside a box, as the share of the way along it where it goes in and comes out
/// (Liang and Barsky's clipping). None if it misses the box.
fn clip_segment(a: Pos2, b: Pos2, r: Rect) -> Option<(f32, f32)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d.x, a.x - r.min.x), (d.x, r.max.x - a.x), (-d.y, a.y - r.min.y), (d.y, r.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((t0, t1))
}

/// A dashed line, drawn only where it's on screen: a large outline seen close up has most of its length far off
/// the screen, and dashing all of it would be hundreds of thousands of dashes a frame.
fn dashed(painter: &egui::Painter, points: &[Pos2], stroke: Stroke, clip: Rect) {
    const DASH: f32 = 9.0;
    const PERIOD: f32 = 14.0;
    let mut travelled = 0.0f32;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        if !length.is_finite() || length <= 0.0 {
            continue;
        }
        if let Some((t0, t1)) = clip_segment(a, b, clip) {
            let (from, to) = (t0 * length, t1 * length);
            let mut at = from;
            while at < to {
                let phase = (travelled + at).rem_euclid(PERIOD);
                if phase < DASH {
                    let end = (at + DASH - phase).min(to);
                    painter.line_segment([a + (b - a) * (at / length), a + (b - a) * (end / length)], stroke);
                    at = end.max(at + 0.01);
                } else {
                    at += PERIOD - phase;
                }
            }
        }
        travelled = (travelled + length).rem_euclid(PERIOD);
    }
}

fn marker_radius(size: Option<MarkerSize>) -> f32 {
    match size {
        Some(MarkerSize::Small) => 4.0,
        Some(MarkerSize::Large) => 9.0,
        _ => 6.5,
    }
}

#[allow(clippy::too_many_arguments, reason = "everything the drawing needs, none of it worth a struct")]
fn draw_features(painter: &egui::Painter, frame: &Frame, zoom: f64, data: &Projected, geo: &Geo, scene: &mut Scene, ink: &Ink, highlight: Option<usize>, hovered: Option<usize>) {
    // Polygons first, then lines, then points, each over the last.
    for pass in 0..3 {
        for (index, items) in data.features.iter().enumerate() {
            let Some(feature) = geo.features.get(index) else { continue };
            let style = &feature.style;
            let line_colour = with_opacity(style.stroke.map_or(ink.accent, rgb), style.stroke_opacity.unwrap_or(1.0));
            let width = style.stroke_width.unwrap_or(2.0).clamp(0.5, 30.0);
            for (part_index, item) in items.iter().enumerate() {
                if !frame.sees(&item.bounds, 12.0) {
                    continue;
                }
                match &item.part {
                    Part::Polygon(rings) if pass == 0 => {
                        let fill = with_opacity(style.fill.map_or(ink.accent, rgb), style.fill_opacity.unwrap_or(0.5));
                        if let Some(tris) = scene.fill(zoom, index, part_index, rings) {
                            let vertices = tris.points.iter().map(|p| egui::epaint::Vertex { pos: frame.to_screen(*p), uv: egui::epaint::WHITE_UV, color: fill }).collect();
                            painter.add(Shape::mesh(egui::Mesh { vertices, indices: tris.indices.clone(), ..Default::default() }));
                        }
                        for ring in rings {
                            painter.add(Shape::closed_line(ring.iter().map(|p| frame.to_screen(*p)).collect(), Stroke::new(width.min(3.0), line_colour)));
                        }
                    }
                    Part::Line(points) if pass == 1 => {
                        painter.add(Shape::line(points.iter().map(|p| frame.to_screen(*p)).collect(), Stroke::new(width, line_colour)));
                    }
                    Part::Point(p) if pass == 2 => {
                        let colour = style.marker_color.map_or(ink.accent, rgb);
                        let at = frame.to_screen(*p);
                        painter.circle(at, marker_radius(style.marker_size), colour, Stroke::new(1.5, Color32::WHITE));
                    }
                    _ => {}
                }
            }
        }
    }
    for (which, colour, extra) in [(hovered, Color32::from_white_alpha(200), 2.0), (highlight, Color32::from_rgb(255, 196, 0), 3.5)] {
        let Some(index) = which else { continue };
        let Some(items) = data.features.get(index) else { continue };
        let stroke = Stroke::new(extra, colour);
        for item in items {
            match &item.part {
                Part::Point(p) => {
                    let radius = geo.features.get(index).map_or(6.5, |f| marker_radius(f.style.marker_size));
                    painter.circle_stroke(frame.to_screen(*p), radius + 3.0, stroke);
                }
                Part::Line(points) => {
                    painter.add(Shape::line(points.iter().map(|p| frame.to_screen(*p)).collect(), Stroke::new(extra + 2.0, colour.gamma_multiply(0.8))));
                }
                Part::Polygon(rings) => {
                    for ring in rings {
                        painter.add(Shape::closed_line(ring.iter().map(|p| frame.to_screen(*p)).collect(), stroke));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_part_of_a_segment_on_screen_is_dashed() {
        let screen = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 100.0));
        assert_eq!(clip_segment(Pos2::new(10.0, 10.0), Pos2::new(90.0, 90.0), screen), Some((0.0, 1.0)), "all on screen");
        let (t0, t1) = clip_segment(Pos2::new(-100.0, 50.0), Pos2::new(1e6, 50.0), screen).unwrap();
        assert!((t0 * 1_000_100.0 - 100.0).abs() < 1.0 && (t1 * 1_000_100.0 - 200.0).abs() < 1.0, "a long line across: only the 100 px seen");
        assert_eq!(clip_segment(Pos2::new(-50.0, -50.0), Pos2::new(-10.0, 200.0), screen), None, "off to the left");
        assert_eq!(clip_segment(Pos2::new(150.0, 0.0), Pos2::new(150.0, 100.0), screen), None);
    }
}

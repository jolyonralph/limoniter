//! A picture behind the text of the editor, made quiet enough to write over. A document theme can carry one: the
//! picture (kept in Limoniter's themes folder, or one of the examples built in), and sliders that turn it into a
//! backdrop. The picture's colours are worked on once each time a slider changes, on another thread, at the picture's
//! own size (not the editor's), and kept as one texture with mipmaps. Where it goes (fill, fit, centre, tile, the
//! position, the zoom and the scrolling) is worked out each frame in points and left to the graphics card, so resizing
//! the window or the panels is smooth and exact, and never makes the picture be worked on again.

use crate::picture_theme::{WORDS_CONTRAST, contrast_of_luminances, luminance};
use crate::quantise::Image;
use eframe::egui::{self, Color32, Rect, TextureHandle, Ui, pos2};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How the picture fills the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Filling the editor, keeping its shape, its edges cut off.
    Fill,
    /// All of it, keeping its shape, with the background round it.
    Whole,
    /// Its own size, in the middle (or where Position says).
    Centre,
    /// Its own size, repeated.
    Tile,
}

impl Fit {
    pub const ALL: [Fit; 4] = [Fit::Fill, Fit::Whole, Fit::Centre, Fit::Tile];

    pub fn label(self) -> &'static str {
        match self {
            Fit::Fill => "Fill",
            Fit::Whole => "Fit inside",
            Fit::Centre => "Centre",
            Fit::Tile => "Tile",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Fit::Fill => "fill",
            Fit::Whole => "fit",
            Fit::Centre => "centre",
            Fit::Tile => "tile",
        }
    }
}

/// Where the picture sits when it doesn't fill the editor: nine places, row by row from the top left.
pub const POSITION_LABELS: [&str; 9] = ["Top left", "Top", "Top right", "Left", "Middle", "Right", "Bottom left", "Bottom", "Bottom right"];

/// How a tab moves on from its picture to the next, once it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Every so many minutes (1 to 120), counted from when the tab took its picture.
    Minutes(i32),
    /// Only when Limoniter starts: a tab opened in a later run takes the next picture after the one the last run began on.
    EachStart,
    /// Not at all: the tab keeps its picture (Next picture still moves it on).
    Stay,
    /// With the Audioscape's tracks: each time the track changes, every tab showing the theme goes to the picture the
    /// track has been given, or else to another at random.
    Tracks,
}

impl Turn {
    fn key(self) -> String {
        match self {
            Turn::Minutes(m) => format!("minutes:{m}"),
            Turn::EachStart => "start".to_string(),
            Turn::Stay => "stay".to_string(),
            Turn::Tracks => "tracks".to_string(),
        }
    }

    fn from_key(text: &str) -> Option<Turn> {
        match text {
            "start" => Some(Turn::EachStart),
            "stay" => Some(Turn::Stay),
            "tracks" => Some(Turn::Tracks),
            _ => text.strip_prefix("minutes:").and_then(|m| m.trim().parse::<i32>().ok()).map(|m| Turn::Minutes(m.clamp(1, 120))),
        }
    }
}

/// A backdrop's settings. Each slider is a whole number of percent, so they're kept exactly in a theme file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backdrop {
    /// The picture: a file name in the themes folder, or `builtin:` and the name of one of the examples.
    pub file: String,
    /// How much of the picture shows, 0 to 100.
    pub strength: i32,
    /// -100 to 100.
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    /// 0 to 100: how soft, up to a sixteenth of the editor's width.
    pub blur: i32,
    /// 0 to 100: how far it's pulled towards the theme's background.
    pub tint: i32,
    /// 100 to 400: how much larger than the fit makes it, which cuts off more of its edges (see Position).
    pub zoom: i32,
    pub fit: Fit,
    /// 0 to 8, as POSITION_LABELS.
    pub position: u8,
    /// Whether it stays where it is when the text scrolls, or goes with it.
    pub stays_put: bool,
    /// Whether a picture taller than the editor moves through itself as the file is moved through: its top at the
    /// top of the file, its bottom at the bottom. Before `stays_put` where both are on.
    pub follows_file: bool,
    /// Whether it also shows through the line number margin.
    pub behind_panels: bool,
    /// Whether the picture is held back until the text can be read on every part of it.
    pub keep_readable: bool,
    /// More pictures after `file`, in order, kept the same way. The settings above are shared by every picture.
    pub more: Vec<String>,
    /// How a tab moves on from one picture to the next (with more than one picture).
    pub turn: Turn,
    /// Whether the pictures come in a shuffled order, each once before any comes round again.
    pub shuffle: bool,
    /// Whether one picture fades into the next.
    pub fade: bool,
    /// Pictures given to Audioscape tracks: the picture, then the track (as the Audioscape lists it). A track has at
    /// most one picture; a picture may have several tracks.
    pub tracks: Vec<(String, String)>,
}

impl Backdrop {
    pub fn new(file: &str) -> Self {
        Backdrop { file: file.to_string(), strength: 30, brightness: 0, contrast: 0, saturation: 0, blur: 8, tint: 20, zoom: 100, fit: Fit::Fill, position: 4, stays_put: true, follows_file: false, behind_panels: false, keep_readable: true, more: Vec::new(), turn: Turn::Minutes(10), shuffle: false, fade: true, tracks: Vec::new() }
    }

    /// Every picture, in order.
    pub fn files(&self) -> Vec<&str> {
        std::iter::once(self.file.as_str()).chain(self.more.iter().map(String::as_str)).collect()
    }

    /// Adds a picture at the end, unless it's there already. True if it was added.
    pub fn add(&mut self, file: &str) -> bool {
        if self.files().contains(&file) {
            return false;
        }
        self.more.push(file.to_string());
        true
    }

    /// Takes out the picture at a place (the last one can't be: that would be no backdrop). True if it went.
    pub fn remove(&mut self, at: usize) -> bool {
        if self.more.is_empty() || at > self.more.len() {
            return false;
        }
        if at == 0 {
            self.file = self.more.remove(0);
        } else {
            self.more.remove(at - 1);
        }
        true
    }

    /// Moves the picture at `from` to the place `to`.
    pub fn move_picture(&mut self, from: usize, to: usize) {
        let mut all: Vec<String> = self.files().into_iter().map(str::to_string).collect();
        if from >= all.len() || to >= all.len() || from == to {
            return;
        }
        let one = all.remove(from);
        all.insert(to, one);
        self.file = all.remove(0);
        self.more = all;
    }

    /// This backdrop as it is when one picture of it is showing: that picture alone, with nothing about taking turns.
    pub fn showing(&self, file: &str) -> Backdrop {
        Backdrop { file: file.to_string(), more: Vec::new(), turn: Turn::Minutes(10), shuffle: false, fade: true, tracks: Vec::new(), ..self.clone() }
    }

    /// The lines a theme file holds for it.
    pub fn to_text(&self) -> String {
        let base = format!(
            "backdrop = {}\nbackdrop_strength = {}\nbackdrop_brightness = {}\nbackdrop_contrast = {}\nbackdrop_saturation = {}\nbackdrop_blur = {}\nbackdrop_tint = {}\nbackdrop_zoom = {}\nbackdrop_fit = {}\nbackdrop_position = {}\nbackdrop_stays_put = {}\nbackdrop_follows_file = {}\nbackdrop_behind_panels = {}\nbackdrop_keep_readable = {}\n",
            self.file,
            self.strength,
            self.brightness,
            self.contrast,
            self.saturation,
            self.blur,
            self.tint,
            self.zoom,
            self.fit.key(),
            self.position,
            yes(self.stays_put),
            yes(self.follows_file),
            yes(self.behind_panels),
            yes(self.keep_readable)
        );
        format!("{base}{}", self.turns_text())
    }

    /// The extra lines for several pictures, after the ones an older Limoniter reads: it still shows the first.
    /// Nothing for one picture, so its text is what it always was. The names are on one line, between bars.
    fn turns_text(&self) -> String {
        if self.more.is_empty() {
            return String::new();
        }
        let mut out = format!("backdrop_more = {}\nbackdrop_turn = {}\nbackdrop_order = {}\nbackdrop_fade = {}\n", self.more.join("|"), self.turn.key(), if self.shuffle { "shuffle" } else { "order" }, yes(self.fade));
        // One line each, numbered, as a theme file keeps one value for a name.
        for (i, (picture, track)) in self.tracks.iter().enumerate() {
            out += &format!("backdrop_track_{} = {picture}|{track}\n", i + 1);
        }
        out
    }

    /// The picture the track has been given, if there is one that is in the list and the track is among `available`.
    pub fn picture_for_track(&self, track: &str, available: &[String]) -> Option<&str> {
        if !available.iter().any(|t| t == track) {
            return None;
        }
        self.tracks.iter().find(|(p, t)| t == track && self.files().contains(&p.as_str())).map(|(p, _)| p.as_str())
    }

    /// Gives a track to a picture (taking it from whichever had it), or takes it away again.
    pub fn set_track(&mut self, picture: &str, track: &str, on: bool) {
        self.tracks.retain(|(_, t)| t != track);
        if on {
            self.tracks.push((picture.to_string(), track.to_string()));
        }
    }

    /// Reads them back; a theme without a `backdrop` line has none.
    pub fn from_values(values: &HashMap<String, String>) -> Option<Backdrop> {
        let file = values.get("backdrop").filter(|f| !f.is_empty())?;
        let mut b = Backdrop::new(file);
        let number = |key: &str, low: i32, high: i32, now: i32| values.get(key).and_then(|v| v.parse::<i32>().ok()).map_or(now, |v| v.clamp(low, high));
        let flag = |key: &str, now: bool| values.get(key).map_or(now, |v| matches!(v.as_str(), "yes" | "true"));
        b.strength = number("backdrop_strength", 0, 100, b.strength);
        b.brightness = number("backdrop_brightness", -100, 100, b.brightness);
        b.contrast = number("backdrop_contrast", -100, 100, b.contrast);
        b.saturation = number("backdrop_saturation", -100, 100, b.saturation);
        b.blur = number("backdrop_blur", 0, 100, b.blur);
        b.tint = number("backdrop_tint", 0, 100, b.tint);
        b.zoom = number("backdrop_zoom", 100, 400, b.zoom);
        b.position = number("backdrop_position", 0, 8, i32::from(b.position)) as u8;
        if let Some(fit) = values.get("backdrop_fit").and_then(|v| Fit::ALL.into_iter().find(|f| f.key() == v)) {
            b.fit = fit;
        }
        b.stays_put = flag("backdrop_stays_put", b.stays_put);
        b.follows_file = flag("backdrop_follows_file", b.follows_file);
        b.behind_panels = flag("backdrop_behind_panels", b.behind_panels);
        b.keep_readable = flag("backdrop_keep_readable", b.keep_readable);
        b.more = values.get("backdrop_more").map(|m| m.split('|').map(str::trim).filter(|f| !f.is_empty() && *f != b.file).map(str::to_string).collect()).unwrap_or_default();
        if let Some(turn) = values.get("backdrop_turn").and_then(|t| Turn::from_key(t)) {
            b.turn = turn;
        }
        b.shuffle = values.get("backdrop_order").is_some_and(|o| o == "shuffle");
        let mut numbered: Vec<(usize, &String)> = values.iter().filter_map(|(k, v)| Some((k.strip_prefix("backdrop_track_")?.parse::<usize>().ok()?, v))).collect();
        numbered.sort();
        b.tracks = numbered.into_iter().filter_map(|(_, v)| v.split_once('|')).map(|(p, t)| (p.trim().to_string(), t.trim().to_string())).filter(|(p, t)| !p.is_empty() && !t.is_empty()).collect();
        // A track has one picture: the first given counts.
        let mut seen = Vec::new();
        b.tracks.retain(|(_, t)| !seen.contains(t) && { seen.push(t.clone()); true });
        b.fade = flag("backdrop_fade", b.fade);
        Some(b)
    }
}

fn yes(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

// Working on the picture.

/// A picture made into a backdrop: opaque pixels already over the background, and how much of the picture the
/// text can stand.
pub struct Processed {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    /// The most strength (0 to 1) at which the text still has 4.5 to 1 against every part, whatever the slider says.
    pub limit: f32,
    /// The strength the pixels were made with: the slider's, or the limit if it's lower and the backdrop is kept readable.
    pub used: f32,
}

fn to_f(c: Color32) -> [f32; 3] {
    [f32::from(c.r()), f32::from(c.g()), f32::from(c.b())]
}

/// The picture shrunk, by averaging blocks, to no more than twice the size wanted, so that sampling it later doesn't
/// skip over detail.
fn shrink(source: &Image, wanted_w: usize, wanted_h: usize) -> Image {
    let fx = (source.width / (wanted_w * 2).max(1)).max(1);
    let fy = (source.height / (wanted_h * 2).max(1)).max(1);
    let f = fx.min(fy);
    if f <= 1 {
        return source.clone();
    }
    let (w, h) = (source.width / f, source.height / f);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..f {
                for dx in 0..f {
                    let at = ((y * f + dy) * source.width + x * f + dx) * 4;
                    for c in 0..4 {
                        sum[c] += u32::from(source.rgba[at + c]);
                    }
                }
            }
            for c in 0..4 {
                rgba[(y * w + x) * 4 + c] = (sum[c] / (f * f) as u32) as u8;
            }
        }
    }
    Image { width: w, height: h, rgba }
}

/// The picture's colour at a place (in its own pixels), by bilinear sampling, with how solid it is there.
fn sample(image: &Image, x: f32, y: f32) -> ([f32; 3], f32) {
    let (x, y) = ((x - 0.5).clamp(0.0, image.width as f32 - 1.0), (y - 0.5).clamp(0.0, image.height as f32 - 1.0));
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(image.width - 1), (y0 + 1).min(image.height - 1));
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let at = |px: usize, py: usize| {
        let i = (py * image.width + px) * 4;
        let a = f32::from(image.rgba[i + 3]) / 255.0;
        [f32::from(image.rgba[i]) * a, f32::from(image.rgba[i + 1]) * a, f32::from(image.rgba[i + 2]) * a, a]
    };
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    let mut out = [0.0f32; 4];
    for i in 0..4 {
        out[i] = (a[i] * (1.0 - tx) + b[i] * tx) * (1.0 - ty) + (c[i] * (1.0 - tx) + d[i] * tx) * ty;
    }
    if out[3] <= 0.0 { ([0.0; 3], 0.0) } else { ([out[0] / out[3], out[1] / out[3], out[2] / out[3]], out[3]) }
}

/// Where a picture of this size goes on a canvas: its top left, and how many canvas pixels each of its own is.
fn placement(fit: Fit, zoom: i32, position: u8, picture: (usize, usize), canvas: (usize, usize)) -> (f32, f32, f32) {
    let (pw, ph) = (picture.0 as f32, picture.1 as f32);
    let (cw, ch) = (canvas.0 as f32, canvas.1 as f32);
    let zoom = zoom.clamp(100, 400) as f32 / 100.0;
    let scale = match fit {
        Fit::Fill => (cw / pw).max(ch / ph) * zoom,
        Fit::Whole => (cw / pw).min(ch / ph) * zoom,
        Fit::Centre | Fit::Tile => 1.0,
    };
    let (ax, ay) = ([0.0, 0.5, 1.0][usize::from(position % 3)], [0.0, 0.5, 1.0][usize::from(position / 3 % 3)]);
    ((cw - pw * scale) * ax, (ch - ph * scale) * ay, scale)
}

/// The longest side, in pixels, the picture is worked on at for the editor: enough for a large screen, with the
/// graphics card's mipmaps smoothing it down for smaller windows.
const WORKED_LONGEST: usize = 1920;

/// The picture itself made into a backdrop, at its own size: made brighter or more contrasty, more or less colourful,
/// softened and pulled towards the background, its see-through parts filled with the background. Nothing about the
/// editor's size goes in, so the answer stays the same however the window is resized.
pub fn process_picture(source: &Image, b: &Backdrop, back: Color32, text: Color32) -> Processed {
    let source = limited(source, WORKED_LONGEST);
    let (width, height) = (source.width.max(1), source.height.max(1));
    if source.rgba.is_empty() {
        let back = to_f(back);
        let rgba = (0..width * height).flat_map(|_| [back[0] as u8, back[1] as u8, back[2] as u8, 255]).collect();
        return Processed { width, height, rgba, limit: 1.0, used: 0.0 };
    }
    let mut plain = b.clone();
    plain.fit = Fit::Fill;
    plain.zoom = 100;
    plain.position = 4;
    // At its own size, Fill puts each of the picture's pixels on one of the canvas's.
    process(&source, width, height, &plain, back, text)
}

/// The backdrop's pixels: the picture placed, then made brighter or more contrasty, more or less colourful, softened
/// and pulled towards the background, all over the background. Each step is a whole picture-wide pass.
pub fn process(source: &Image, width: usize, height: usize, b: &Backdrop, back: Color32, text: Color32) -> Processed {
    let (width, height) = (width.max(1), height.max(1));
    let back_f = to_f(back);
    let source = if matches!(b.fit, Fit::Centre | Fit::Tile) { source.clone() } else { shrink(source, width, height) };
    let (left, top, scale) = placement(b.fit, b.zoom, b.position, (source.width.max(1), source.height.max(1)), (width, height));
    let contrast = 1.0 + b.contrast as f32 / 100.0;
    let bright = b.brightness as f32 / 100.0 * 128.0;
    let colour = 1.0 + b.saturation as f32 / 100.0;
    let mut canvas = vec![[0.0f32; 3]; width * height];
    for y in 0..height {
        for x in 0..width {
            let (mut px, mut py) = ((x as f32 + 0.5 - left) / scale, (y as f32 + 0.5 - top) / scale);
            let mut inside = px >= 0.0 && py >= 0.0 && px < source.width as f32 && py < source.height as f32;
            if b.fit == Fit::Tile && source.width > 0 && source.height > 0 {
                px = px.rem_euclid(source.width as f32);
                py = py.rem_euclid(source.height as f32);
                inside = true;
            }
            canvas[y * width + x] = if inside && !source.rgba.is_empty() {
                let (rgb, alpha) = sample(&source, px, py);
                let rgb = adjust(rgb, contrast, bright, colour);
                [back_f[0] + (rgb[0] - back_f[0]) * alpha, back_f[1] + (rgb[1] - back_f[1]) * alpha, back_f[2] + (rgb[2] - back_f[2]) * alpha]
            } else {
                back_f
            };
        }
    }
    // A gradient has nothing to soften, so Blur isn't used for it.
    let gradient = crate::backdrop_gradient::is_gradient(&b.file);
    let radius = if gradient { 0 } else { (b.blur as f32 / 100.0 * width as f32 / 16.0).round() as usize };
    if radius > 0 {
        for _ in 0..3 {
            box_blur(&mut canvas, width, height, (radius / 2).max(1));
        }
    }
    let tint = b.tint as f32 / 100.0;
    for p in &mut canvas {
        for c in 0..3 {
            p[c] += (back_f[c] - p[c]) * tint;
        }
    }
    let wanted = b.strength as f32 / 100.0;
    let limit = readable_limit(&canvas, back_f, text);
    let used = if b.keep_readable { wanted.min(limit) } else { wanted };
    let mut rgba = Vec::with_capacity(width * height * 4);
    for (i, p) in canvas.iter().enumerate() {
        // A gradient is finished with a little noise (up to one colour level either way) before the colours are
        // rounded, so the slow change of colour never shows as bands, whatever the strength has done to it.
        let noise = if gradient { crate::backdrop_gradient::noise_at(i % width, i / width) } else { 0.0 };
        for c in 0..3 {
            rgba.push((back_f[c] + (p[c] - back_f[c]) * used + noise).round().clamp(0.0, 255.0) as u8);
        }
        rgba.push(255);
    }
    Processed { width, height, rgba, limit, used }
}

/// Brightness (added), contrast (about the middle grey) and saturation (about the pixel's own grey), in that order.
pub fn adjust(rgb: [f32; 3], contrast: f32, bright: f32, colour: f32) -> [f32; 3] {
    let mut out = rgb.map(|v| ((v - 128.0) * contrast + 128.0 + bright).clamp(0.0, 255.0));
    let grey = 0.2126 * out[0] + 0.7152 * out[1] + 0.0722 * out[2];
    for v in &mut out {
        *v = (grey + (*v - grey) * colour).clamp(0.0, 255.0);
    }
    out
}

/// A box blur of the given radius along both directions, in place.
pub fn box_blur(pixels: &mut [[f32; 3]], width: usize, height: usize, radius: usize) {
    let radius = radius.min(width.max(height));
    let mut line = vec![[0.0f32; 3]; width.max(height)];
    for pass in 0..2 {
        let (outer, inner) = if pass == 0 { (height, width) } else { (width, height) };
        for o in 0..outer {
            let index = |i: usize| if pass == 0 { o * width + i } else { i * width + o };
            // A running sum over the window, which at the edges is the part that's inside.
            let mut sum = [0.0f32; 3];
            let mut count = 0usize;
            for i in 0..=radius.min(inner - 1) {
                for c in 0..3 {
                    sum[c] += pixels[index(i)][c];
                }
                count += 1;
            }
            for i in 0..inner {
                line[i] = [sum[0] / count as f32, sum[1] / count as f32, sum[2] / count as f32];
                if i + radius + 1 < inner {
                    for c in 0..3 {
                        sum[c] += pixels[index(i + radius + 1)][c];
                    }
                    count += 1;
                }
                if i >= radius {
                    for c in 0..3 {
                        sum[c] -= pixels[index(i - radius)][c];
                    }
                    count -= 1;
                }
            }
            for i in 0..inner {
                pixels[index(i)] = line[i];
            }
        }
    }
}

/// The least contrast the text has on the picture shown at this strength, over every pixel.
fn worst_contrast(pixels: &[[f32; 3]], back: [f32; 3], text_lum: f32, strength: f32) -> f32 {
    let table = lum_table();
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for p in pixels {
        let level = |c: usize| (back[c] + (p[c] - back[c]) * strength).round().clamp(0.0, 255.0) as usize;
        let y = 0.2126 * table[level(0)] + 0.7152 * table[level(1)] + 0.0722 * table[level(2)];
        low = low.min(y);
        high = high.max(y);
    }
    // The text is hardest to read on the colour nearest its own lightness: if that's in the range, it's there.
    if low <= text_lum && text_lum <= high { 1.0 } else { contrast_of_luminances(low, text_lum).min(contrast_of_luminances(high, text_lum)) }
}

fn lum_table() -> &'static [f32; 256] {
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|i| crate::quantise::linear_of(i as f32)))
}

/// The most strength, 0 to 1, the picture can be shown at with the text still 4.5 to 1 on every part of it. The
/// picture is held back towards the background; with no strength at all the text is on the background, which has
/// its own contrast, and if even that is under 4.5 nothing is held back (it's the theme's fault, not the picture's).
pub fn readable_limit(pixels: &[[f32; 3]], back: [f32; 3], text: Color32) -> f32 {
    let text_lum = luminance([text.r(), text.g(), text.b()]);
    if worst_contrast(pixels, back, text_lum, 0.0) < WORDS_CONTRAST {
        return 1.0;
    }
    if worst_contrast(pixels, back, text_lum, 1.0) >= WORDS_CONTRAST {
        return 1.0;
    }
    let (mut ok, mut bad) = (0.0f32, 1.0f32);
    for _ in 0..12 {
        let middle = (ok + bad) / 2.0;
        if worst_contrast(pixels, back, text_lum, middle) >= WORDS_CONTRAST {
            ok = middle;
        } else {
            bad = middle;
        }
    }
    ok
}

// Pictures, from the themes folder or the examples built in.

/// The prefix of a picture that is built in.
pub const BUILT_IN: &str = "builtin:";

thread_local! {
    static FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static MEMORY: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

/// Where the pictures kept with themes are.
pub fn folder() -> Option<PathBuf> {
    FOLDER.with(|f| f.borrow().clone()).or_else(|| crate::app::settings_folder().map(|dir| dir.join("themes")))
}

/// Keeps the themes' pictures somewhere else (the tests do).
#[cfg(test)]
pub fn set_folder(folder: Option<PathBuf>) {
    FOLDER.with(|f| *f.borrow_mut() = folder);
}

/// A picture that isn't in the folder (yet), by the file name it will have: a theme being made shows it meanwhile.
pub fn set_in_memory(file: &str, image: Option<Arc<Image>>) {
    MEMORY.with(|m| match image {
        Some(image) => {
            m.borrow_mut().insert(file.to_string(), image);
        }
        None => {
            m.borrow_mut().remove(file);
        }
    });
}

/// Reads a backdrop's picture.
pub fn load(file: &str, folder: Option<&Path>) -> Result<Image, String> {
    if crate::backdrop_gradient::is_gradient(file) {
        return crate::backdrop_gradient::render(file);
    }
    if let Some(name) = file.strip_prefix(BUILT_IN) {
        let bytes = crate::picture_examples::picture_bytes(name).ok_or_else(|| crate::i18n::tf!("There's no built-in picture called {name}."))?;
        return crate::quantise::read_jpeg(bytes);
    }
    let path = folder.ok_or(crate::i18n::tr("Limoniter has no folder for themes' pictures."))?.join(file);
    let bytes = std::fs::read(&path).map_err(|e| crate::i18n::tf!("Couldn't read the picture {file}: {e}"))?;
    crate::quantise::read_picture(file, &bytes)
}

/// Saves a picture as a PNG in the folder, named by what's in it, and says the name. The same picture twice is one file.
pub fn keep_picture(folder: &Path, image: &Image) -> Result<String, String> {
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("Couldn't make the themes folder: {e}"))?;
    let name = picture_file_name(image);
    let path = folder.join(&name);
    if !path.exists() {
        let file = std::fs::File::create(&path).map_err(|e| crate::i18n::tf!("Couldn't save the picture: {e}"))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.width as u32, image.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&image.rgba).map_err(|e| e.to_string())?;
    }
    Ok(name)
}

/// The name a picture is kept under: a hash of its pixels.
pub fn picture_file_name(image: &Image) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in (image.width as u32).to_le_bytes().into_iter().chain((image.height as u32).to_le_bytes()).chain(image.rgba.iter().copied()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("picture-{hash:016x}.png")
}

/// A picture made smaller (never larger) so that its longest side is at most `longest`.
pub fn limited(image: &Image, longest: usize) -> Image {
    let big = image.width.max(image.height);
    if big <= longest {
        return image.clone();
    }
    let k = longest as f32 / big as f32;
    let (w, h) = (((image.width as f32 * k) as usize).max(1), ((image.height as f32 * k) as usize).max(1));
    let small = shrink(image, w / 2 + 1, h / 2 + 1);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = ((x as f32 + 0.5) * small.width as f32 / w as f32, (y as f32 + 0.5) * small.height as f32 / h as f32);
            let (rgb, a) = sample(&small, px, py);
            rgba.extend(rgb.map(|v| v.round() as u8));
            rgba.push((a * 255.0).round() as u8);
        }
    }
    Image { width: w, height: h, rgba }
}

// The picture on screen.

#[derive(Clone, PartialEq)]
struct Key {
    backdrop: Backdrop,
    back: Color32,
    text: Color32,
}

impl Key {
    /// Whether a change from `other` needs the picture's colours worked on again: placing it doesn't.
    fn same_pixels(&self, other: &Key) -> bool {
        let (mut a, mut b) = (self.backdrop.clone(), other.backdrop.clone());
        for one in [&mut a, &mut b] {
            one.fit = Fit::Fill;
            one.zoom = 100;
            one.position = 4;
            one.stays_put = true;
            one.follows_file = false;
            one.behind_panels = false;
        }
        // Tiles repeat and the rest mirror at their edges, which is the texture's own setting.
        let tiled = |k: &Key| k.backdrop.fit == Fit::Tile;
        a == b && self.back == other.back && self.text == other.text && tiled(self) == tiled(other)
    }
}

/// How many worked-on pictures are kept ready, so that going back to a theme shows its picture at once.
const KEEP: usize = 4;

/// How long, in seconds, one picture takes to fade into the next when the theme in front changes.
const FADE: f64 = 0.3;

/// How long a picture takes to fade into the next of the same theme, when it takes turns.
const TURN_FADE: f64 = 1.0;

/// How long a fade lasts: the usual one when a theme comes in front, a longer one between a theme's own pictures, and
/// none if the theme asks for none.
pub(crate) fn fade_length(turning: Option<&Backdrop>) -> f64 {
    turning.map_or(FADE, |b| if b.fade { TURN_FADE } else { 0.0 })
}

/// How far a fade that began at `began` and lasts `length` has got at `now`: 0 at the start, 1 from the end on.
pub(crate) fn fade_share(began: f64, length: f64, now: f64) -> f32 {
    if length <= 0.0 { 1.0 } else { ((now - began) / length).clamp(0.0, 1.0) as f32 }
}

/// A picture worked on and on the graphics card.
struct Ready {
    key: Key,
    texture: TextureHandle,
    size: [usize; 2],
    /// The strength limit and the strength used, which the tests look at.
    #[cfg_attr(not(test), allow(dead_code))]
    limit: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    used: f32,
    /// When it was last wanted, to let go of the longest unused first.
    last: u64,
}

#[derive(Default)]
struct Cache {
    /// Pictures ready to show.
    ready: Vec<Ready>,
    /// What's drawn in front now (a key into `ready`), and one fading out behind it with when the fade began.
    front: Option<Key>,
    fading: Option<(Key, f64, f64)>,
    /// What's being worked on now, and the answer when it comes.
    working: Option<Key>,
    waiting: Option<std::sync::mpsc::Receiver<Result<(Arc<Image>, Processed), String>>>,
    /// Pictures wanted soon: the one in front first, then the other open tabs' themes'.
    queue: Vec<Key>,
    /// Whether any open tab's theme has a backdrop (else the pictures are let go of).
    any_wanted: bool,
    tick: u64,
    /// Pictures read from their files, so that working one on again doesn't read and decode it again.
    decoded: Vec<(String, Arc<Image>)>,
}

impl Cache {
    fn find(&self, key: &Key) -> Option<usize> {
        self.ready.iter().position(|r| r.key.same_pixels(key))
    }

    /// Wants a picture: in front of the queue when it's the one to show now, at the back when it's for later.
    fn want(&mut self, key: Key, now: bool) {
        if self.find(&key).is_some() || self.working.as_ref().is_some_and(|w| w.same_pixels(&key)) {
            return;
        }
        self.queue.retain(|q| !q.same_pixels(&key));
        if now {
            self.queue.insert(0, key);
        } else {
            self.queue.push(key);
        }
    }

    /// Takes in an answer that has come, and starts on the next wanted picture when nothing is being worked on.
    fn work(&mut self, ctx: &egui::Context) {
        let received = self.waiting.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(answer) = received {
            self.waiting = None;
            if let (Some(done), Ok((image, processed))) = (self.working.take(), answer) {
                let picture = egui::ColorImage::from_rgba_unmultiplied([processed.width, processed.height], &processed.rgba);
                let options = egui::TextureOptions {
                    magnification: egui::TextureFilter::Linear,
                    minification: egui::TextureFilter::Linear,
                    wrap_mode: if done.backdrop.fit == Fit::Tile { egui::TextureWrapMode::Repeat } else { egui::TextureWrapMode::MirroredRepeat },
                    mipmap_mode: Some(egui::TextureFilter::Linear),
                };
                self.tick += 1;
                let texture = ctx.load_texture("theme-backdrop", picture, options);
                self.decoded.retain(|(file, _)| *file != done.backdrop.file);
                self.decoded.insert(0, (done.backdrop.file.clone(), image));
                self.decoded.truncate(KEEP);
                self.ready.push(Ready { key: done, texture, size: [processed.width, processed.height], limit: processed.limit, used: processed.used, last: self.tick });
                // Too many: the one wanted longest ago goes, unless it's in front or fading.
                while self.ready.len() > KEEP {
                    let busy = |r: &Ready| self.front.as_ref().is_some_and(|f| r.key.same_pixels(f)) || self.fading.as_ref().is_some_and(|(f, _, _)| r.key.same_pixels(f));
                    let Some(oldest) = self.ready.iter().enumerate().filter(|(_, r)| !busy(r)).min_by_key(|(_, r)| r.last).map(|(i, _)| i) else { break };
                    self.ready.remove(oldest);
                }
            }
        } else if self.waiting.is_some() && self.working.is_none() {
            self.waiting = None;
        }
        if self.waiting.is_none()
            && !self.queue.is_empty()
        {
            let job = self.queue.remove(0);
            let (tx, rx) = std::sync::mpsc::channel();
            let folder = folder();
            let memory = MEMORY.with(|m| m.borrow().get(&job.backdrop.file).cloned()).or_else(|| self.decoded.iter().find(|(f, _)| *f == job.backdrop.file).map(|(_, i)| i.clone()));
            self.working = Some(job.clone());
            self.waiting = Some(rx);
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let result = match memory {
                    Some(image) => Ok(image),
                    None => load(&job.backdrop.file, folder.as_deref()).map(|image| Arc::new(limited(&image, WORKED_LONGEST))),
                }
                .map(|image| {
                    let processed = process_picture(&image, &job.backdrop, job.back, job.text);
                    (image, processed)
                });
                let _ = tx.send(result);
                wake.request_repaint();
            });
        }
        if self.waiting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
    }
}

/// The limit and strength of the backdrop shown, which the tests look at.
#[cfg(test)]
pub fn last_limits() -> Option<(f32, f32)> {
    CACHE.with(|c| {
        let c = c.borrow();
        let front = c.front.as_ref()?;
        c.find(front).map(|i| (c.ready[i].limit, c.ready[i].used))
    })
}

/// Whether a backdrop is being worked on (a screenshot waits for it).
pub fn busy() -> bool {
    CACHE.with(|c| c.borrow().waiting.is_some())
}

/// Lets go of every picture: no open document's theme has a backdrop.
pub fn release() {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if !c.ready.is_empty() || c.front.is_some() || c.working.is_some() || !c.queue.is_empty() {
            *c = Cache::default();
        }
    });
}

/// Gets the pictures of the open tabs' themes ready before they're switched to, so that switching shows them at once.
/// Called each frame with the document themes of the open tabs; cheap when nothing is new.
pub fn prepare(ctx: &egui::Context, themes: &[(u64, std::rc::Rc<crate::theme::DocumentTheme>)]) {
    let now = ctx.input(|i| i.time);
    crate::backdrop_turns::forget_closed(&themes.iter().map(|(tab, _)| *tab).collect::<Vec<_>>());
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let mut any = false;
        for (tab, theme) in themes {
            if let Some(backdrop) = theme.backdrop.as_ref().filter(|b| b.strength > 0) {
                any = true;
                let file = crate::backdrop_turns::shown(*tab, backdrop, now);
                cache.want(Key { backdrop: backdrop.showing(&file), back: theme.editor_back, text: theme.editor_text }, false);
            }
        }
        cache.any_wanted = any;
        cache.work(ctx);
    });
}

/// How far the picture moves for each point the text scrolls, when it goes with the text: a slow drift, so it feels
/// behind the text rather than printed on it.
const DRIFT: f32 = 0.3;

/// Where the picture goes in the editor, in points: the rectangle the whole picture would cover (which may be larger
/// than the editor, for Fill and zoom, or smaller, for Fit inside), for a picture of `size` pixels.
pub fn placed(view: Rect, size: [usize; 2], b: &Backdrop, pixels_per_point: f32) -> Rect {
    // A gradient has no edges to keep: it's stretched over the whole view.
    if crate::backdrop_gradient::is_gradient(&b.file) {
        return view;
    }
    let (pw, ph) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let zoom = b.zoom.clamp(100, 400) as f32 / 100.0;
    let scale = match b.fit {
        Fit::Fill => (view.width() / pw).max(view.height() / ph) * zoom,
        Fit::Whole => (view.width() / pw).min(view.height() / ph) * zoom,
        // At its own size: one of its pixels to one of the screen's.
        Fit::Centre | Fit::Tile => 1.0 / pixels_per_point.max(0.1),
    };
    // Fit inside, following the file: as wide as the editor (and the zoom), so a tall picture runs down past it.
    // Fill already covers the editor, cropping the sides of a wide picture, and a tall one runs down past it.
    let scale = if b.follows_file && b.fit == Fit::Whole { view.width() / pw * zoom } else { scale };
    let (w, h) = (pw * scale, ph * scale);
    let (ax, ay) = ([0.0, 0.5, 1.0][usize::from(b.position % 3)], [0.0, 0.5, 1.0][usize::from(b.position / 3 % 3)]);
    Rect::from_min_size(pos2(view.left() + (view.width() - w) * ax, view.top() + (view.height() - h) * ay), egui::vec2(w, h))
}

/// The part of the texture to show over `view` (as texture coordinates, which may run past 0 and 1 where the
/// picture repeats), and the rectangle of the screen to show it in.
pub fn mapping(view: Rect, at: Rect, b: &Backdrop, scroll: f32, through: f32) -> (Rect, Rect) {
    // A gradient always covers its view and stays put.
    let gradient_cover;
    let b = if crate::backdrop_gradient::is_gradient(&b.file) {
        gradient_cover = Backdrop { fit: Fit::Fill, stays_put: true, follows_file: false, ..b.clone() };
        &gradient_cover
    } else {
        b
    };
    // Following the file: a picture taller than the editor shows its top at the top of the file and its bottom at
    // the bottom, moving evenly between; one that isn't taller stays put.
    let drift = if b.follows_file && matches!(b.fit, Fit::Fill | Fit::Whole) {
        let excess = (at.height() - view.height()).max(0.0);
        if excess > 0.0 { at.top() - view.top() + excess * through.clamp(0.0, 1.0) } else { 0.0 }
    } else if b.stays_put {
        0.0
    } else {
        scroll * DRIFT
    };
    // Fill never shows past the picture's own edges: it moves (with the text or through the file) only as far as
    // the picture is taller than the editor, and not at all when it's cropped at the sides to fill it top to bottom.
    let drift = if b.fit == Fit::Fill {
        let (least, most) = (at.top() - view.top(), at.bottom() - view.bottom());
        drift.clamp(least.min(most), most.max(least))
    } else {
        drift
    };
    let to_uv = |x: f32, y: f32| pos2((x - at.left()) / at.width(), (y + drift - at.top()) / at.height());
    match b.fit {
        // Repeated: the texture's own repeating covers the whole editor.
        Fit::Tile => (view, Rect::from_two_pos(to_uv(view.left(), view.top()), to_uv(view.right(), view.bottom()))),
        // Covering the editor, cropped where it's larger.
        Fit::Fill => (view, Rect::from_two_pos(to_uv(view.left(), view.top()), to_uv(view.right(), view.bottom()))),
        // Smaller than the editor: the picture alone, drifting up with the text and the background round it.
        Fit::Whole | Fit::Centre => (at.translate(egui::vec2(0.0, -drift)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
    }
}

/// Paints the document theme's backdrop (if it has one, and it's ready) over `view`. `scroll` is how far the text
/// has scrolled, in points, and `through` how far through the file the view is (0 at the top, 1 at the end); a
/// backdrop that goes with the text drifts with it, and one that follows the file moves through itself with it. When
/// the theme in front changes, the old picture fades into the new one.
pub fn paint(ui: &Ui, view: Rect, scroll: f32, through: f32) {
    let theme = crate::theme::document_theme_now();
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let turning = theme.backdrop.as_ref().filter(|b| b.strength > 0 && !b.more.is_empty());
    let fade_length = fade_length(turning);
    if let Some(b) = turning
        && matches!(b.turn, Turn::Minutes(_))
    {
        // Wakes up now and then, so that a picture's turn comes even with nothing else happening.
        ctx.request_repaint_after(std::time::Duration::from_secs(10));
    }
    let wanted = theme.backdrop.as_ref().filter(|b| b.strength > 0).map(|b| {
        let file = crate::backdrop_turns::shown_in_front(b, now);
        Key { backdrop: b.showing(&file), back: theme.editor_back, text: theme.editor_text }
    });
    if wanted.is_none() && !CACHE.with(|c| c.borrow().any_wanted) && !CACHE.with(|c| c.borrow().fading.is_some()) {
        release();
        return;
    }
    if view.width() < 8.0 || view.height() < 8.0 {
        return;
    }
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(key) = &wanted {
            cache.want(key.clone(), true);
        }
        cache.work(&ctx);
        // The picture to have in front: the wanted one once it's ready (until then the one before stays), or none.
        let target = match &wanted {
            Some(key) => cache.find(key).map(|i| cache.ready[i].key.clone()).or_else(|| cache.front.clone()),
            None => None,
        };
        let changed = match (&target, &cache.front) {
            (Some(t), Some(f)) => !t.same_pixels(f),
            (None, None) => false,
            _ => true,
        };
        if changed {
            cache.fading = cache.front.take().filter(|_| fade_length > 0.0).map(|old| (old, now, fade_length));
            cache.front = target;
        }
        if cache.fading.as_ref().is_some_and(|(_, began, length)| now - began >= *length) {
            cache.fading = None;
        }
        cache.tick += 1;
        let tick = cache.tick;
        if let Some(i) = cache.front.as_ref().and_then(|f| cache.find(f)) {
            cache.ready[i].last = tick;
        }
        let ppp = ctx.pixels_per_point();
        let painter = ui.painter_at(view);
        let draw = |ready: &Ready, backdrop: &Backdrop, alpha: f32| {
            let at = placed(view, ready.size, backdrop, ppp);
            let (screen, uv) = mapping(view, at, backdrop, scroll, through);
            let tint = Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
            painter.image(ready.texture.id(), screen, uv, tint);
        };
        // The one in front uses the placement asked for now (moving a slider moves it at once); the one fading out keeps its own.
        let fade = cache.fading.as_ref().map(|(_, began, length)| fade_share(*began, *length, now));
        let eased = fade.map(|t| t * t * (3.0 - 2.0 * t));
        if let Some((old, _, _)) = &cache.fading
            && let Some(i) = cache.find(old)
        {
            // Under a picture fading in, the old stays whole, so the background never shows through between them.
            let alpha = if cache.front.is_some() { 1.0 } else { 1.0 - eased.unwrap_or(1.0) };
            draw(&cache.ready[i], &old.backdrop, alpha);
        }
        if let Some(front) = &cache.front
            && let Some(i) = cache.find(front)
        {
            let placing = wanted.as_ref().map_or(&front.backdrop, |w| &w.backdrop);
            draw(&cache.ready[i], placing, eased.unwrap_or(1.0));
        }
        if cache.fading.is_some() {
            ctx.request_repaint();
        }
    });
}

// Pictures behind the side panels. They have a small cache of their own, so that the editor's picture and its fade
// are never disturbed by them, but the picture is worked on and placed by the same code.

/// A picture for a panel, worked on and on the graphics card.
struct PanelReady {
    key: Key,
    texture: TextureHandle,
    size: [usize; 2],
    last: u64,
}

#[derive(Default)]
struct PanelCache {
    ready: Vec<PanelReady>,
    working: Option<Key>,
    waiting: Option<std::sync::mpsc::Receiver<Result<Processed, String>>>,
    /// Pictures that couldn't be read, so they aren't tried again every frame.
    failed: Vec<Key>,
    tick: u64,
}

thread_local! {
    static PANEL_CACHE: RefCell<PanelCache> = RefCell::new(PanelCache::default());
}

/// How many panel pictures are kept ready.
const PANEL_KEEP: usize = 4;

/// The longest side a panel's picture is worked on at: panels are narrow, so it needn't be large.
const PANEL_LONGEST: usize = 1024;

/// Lets go of the panels' pictures: the project open has none.
pub fn release_panels() {
    PANEL_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if !c.ready.is_empty() || c.working.is_some() || !c.failed.is_empty() {
            *c = PanelCache::default();
        }
    });
}

/// Whether a panel's picture is being worked on (a screenshot waits for it).
pub fn panels_busy() -> bool {
    PANEL_CACHE.with(|c| c.borrow().waiting.is_some())
}

/// Paints a picture over `view`, behind a panel's contents, covering it and cropped where it's larger. `back` and
/// `text` are the panel's colours, which a picture that keeps the text readable is worked on against. Nothing is
/// painted until the picture is ready, which it is a moment after it's first wanted.
pub fn paint_panel(ui: &Ui, view: Rect, backdrop: &Backdrop, back: Color32, text: Color32) {
    if view.width() < 8.0 || view.height() < 8.0 || backdrop.strength <= 0 {
        return;
    }
    // A gradient is made in the panel's own proportions, so that its angle comes out as set.
    let shaped = Backdrop { file: crate::backdrop_gradient::shaped(&backdrop.file, view.width(), view.height()), ..backdrop.clone() };
    let key = Key { backdrop: shaped, back, text };
    let ctx = ui.ctx().clone();
    PANEL_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let received = cache.waiting.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(answer) = received {
            cache.waiting = None;
            if let Some(done) = cache.working.take() {
                match answer {
                    Ok(processed) => {
                        let picture = egui::ColorImage::from_rgba_unmultiplied([processed.width, processed.height], &processed.rgba);
                        let options = egui::TextureOptions { magnification: egui::TextureFilter::Linear, minification: egui::TextureFilter::Linear, wrap_mode: egui::TextureWrapMode::MirroredRepeat, mipmap_mode: Some(egui::TextureFilter::Linear) };
                        cache.tick += 1;
                        let texture = ctx.load_texture("panel-backdrop", picture, options);
                        let tick = cache.tick;
                        cache.ready.push(PanelReady { key: done, texture, size: [processed.width, processed.height], last: tick });
                        while cache.ready.len() > PANEL_KEEP {
                            let Some(oldest) = cache.ready.iter().enumerate().min_by_key(|(_, r)| r.last).map(|(i, _)| i) else { break };
                            cache.ready.remove(oldest);
                        }
                    }
                    Err(_) => cache.failed.push(done),
                }
            }
        }
        let have = cache.ready.iter().position(|r| r.key == key);
        if have.is_none() && cache.waiting.is_none() && !cache.failed.contains(&key) {
            let (tx, rx) = std::sync::mpsc::channel();
            let folder = folder();
            let job = key.clone();
            cache.working = Some(key.clone());
            cache.waiting = Some(rx);
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let result = load(&job.backdrop.file, folder.as_deref()).map(|image| process_picture(&limited(&image, PANEL_LONGEST), &job.backdrop, job.back, job.text));
                let _ = tx.send(result);
                wake.request_repaint();
            });
        }
        if cache.waiting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
        if let Some(i) = have {
            cache.tick += 1;
            let tick = cache.tick;
            cache.ready[i].last = tick;
            let ready = &cache.ready[i];
            let at = placed(view, ready.size, backdrop, ctx.pixels_per_point());
            let (screen, uv) = mapping(view, at, backdrop, 0.0, 0.0);
            ui.painter_at(view).image(ready.texture.id(), screen, uv, Color32::WHITE);
        }
    });
}

#[cfg(test)]
#[path = "backdrop_tests.rs"]
mod tests;

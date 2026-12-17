//! A gradient used as a backdrop in place of a picture. It's kept as a short piece of text in the place a picture's
//! file name goes (`gradient:linear,135,#1d2433@0,#3b4a6b@100`), so a theme or a project holds it with no picture file
//! at all, and an older Limoniter, which looks for a file of that name and finds none, shows no backdrop and keeps the
//! text as it was.
//!
//! The text is turned into pixels by `backdrop::load` (through [`render`]), after which the gradient goes through the
//! same working-on as a picture: strength, brightness, contrast, saturation, tint and keeping the writing readable.
//! It is made at a modest size and stretched over the panel by the graphics card, which smooths it; a little noise is
//! added when it's made and again when it's finished, so that a slow change of colour never shows bands.

use crate::gradient::{Gradient, Mix, Stop};
use crate::quantise::Image;
use eframe::egui::Color32;

/// How many colours a gradient is worked out at along its length before the pixels take theirs from them.
const LUT: usize = 1024;

/// What a gradient's text starts with.
pub const PREFIX: &str = "gradient:";

/// The most and fewest colours a gradient has.
pub const MOST_STOPS: usize = 4;
pub const FEWEST_STOPS: usize = 2;

/// The longest side a gradient is made at, in pixels. A gradient has no detail, so this is plenty; the graphics card
/// smooths it up to any size.
pub const MADE_LONGEST: usize = 512;

/// Whether a backdrop's `file` is a gradient and not a picture.
pub fn is_gradient(file: &str) -> bool {
    file.starts_with(PREFIX)
}

/// A gradient: linear, at any angle, or radial from a chosen centre, with two to four colours at places along it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackdropGradient {
    pub radial: bool,
    /// Linear: the direction it runs in, in degrees as CSS counts them (0 runs up, 90 to the right, 180 down).
    pub angle: i32,
    /// Radial: where the centre is, in percent across and down the panel.
    pub centre: [i32; 2],
    /// Each colour and its place along the gradient, in percent.
    pub stops: Vec<([u8; 3], i32)>,
}

impl Default for BackdropGradient {
    fn default() -> Self {
        BackdropGradient { radial: false, angle: 135, centre: [50, 50], stops: vec![([40, 52, 84], 0), ([18, 22, 34], 100)] }
    }
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn unhex(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

fn mixed(a: Color32, b: Color32, share: f32) -> [u8; 3] {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * share).round().clamp(0.0, 255.0) as u8;
    [m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b())]
}

impl BackdropGradient {
    /// The gradient in the held range: two to four colours in order of place, places 0 to 100, the angle 0 to 359.
    pub fn tidy(&self) -> BackdropGradient {
        let mut stops: Vec<([u8; 3], i32)> = self.stops.iter().map(|(c, at)| (*c, (*at).clamp(0, 100))).collect();
        stops.truncate(MOST_STOPS);
        while stops.len() < FEWEST_STOPS {
            stops.push(stops.last().copied().unwrap_or(([0; 3], 0)));
        }
        stops.sort_by_key(|(_, at)| *at);
        BackdropGradient { radial: self.radial, angle: self.angle.rem_euclid(360), centre: self.centre.map(|c| c.clamp(0, 100)), stops }
    }

    /// The text that stands for it where a picture's file name would be.
    pub fn to_text(&self) -> String {
        let g = self.tidy();
        let stops: Vec<String> = g.stops.iter().map(|(c, at)| format!("{}@{at}", hex(*c))).collect();
        if g.radial { format!("{PREFIX}radial,{},{},{}", g.centre[0], g.centre[1], stops.join(",")) } else { format!("{PREFIX}linear,{},{}", g.angle, stops.join(",")) }
    }

    /// Reads the text back. A gradient's text may be followed by `~` and a shape (see [`shaped`]), which is ignored here.
    pub fn from_text(text: &str) -> Option<BackdropGradient> {
        let body = text.strip_prefix(PREFIX)?;
        let body = body.split('~').next().unwrap_or(body);
        let mut parts = body.split(',').map(str::trim);
        let kind = parts.next()?;
        let number = |part: Option<&str>| part?.parse::<i32>().ok();
        let (radial, angle, centre) = match kind {
            "linear" => (false, number(parts.next())?, [50, 50]),
            "radial" => (true, 135, [number(parts.next())?, number(parts.next())?]),
            _ => return None,
        };
        let mut stops = Vec::new();
        for part in parts {
            let (colour, at) = part.split_once('@')?;
            stops.push((unhex(colour)?, at.parse::<i32>().ok()?));
        }
        if stops.len() < FEWEST_STOPS || stops.len() > MOST_STOPS {
            return None;
        }
        Some(BackdropGradient { radial, angle, centre, stops }.tidy())
    }

    /// A pleasant gradient made from a theme's background and accent: the background easing towards the accent and
    /// back, so the colours already belong together. Two colours, or three for a little more going on.
    pub fn from_colours(back: Color32, accent: Color32, three: bool) -> BackdropGradient {
        let stops = if three {
            vec![(mixed(back, accent, 0.0), 0), (mixed(back, accent, 0.55), 55), (mixed(back, accent, 0.2), 100)]
        } else {
            vec![(mixed(back, accent, 0.0), 0), (mixed(back, accent, 0.5), 100)]
        };
        BackdropGradient { radial: false, angle: 135, centre: [50, 50], stops }
    }

    /// How far along the gradient (0 to 1, not held to that) a point is, for a point `(x, y)` across and down a shape
    /// of `width` by `height`, each from 0 to 1.
    fn along(&self, x: f32, y: f32, width: f32, height: f32) -> f32 {
        if self.radial {
            // Reaching the farthest corner, in the shape's own proportions, so a round gradient stays round.
            let (cx, cy) = (self.centre[0] as f32 / 100.0, self.centre[1] as f32 / 100.0);
            let far = [(0.0f32, 0.0f32), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].iter().map(|(px, py)| (((px - cx) * width).powi(2) + ((py - cy) * height).powi(2)).sqrt()).fold(0.0f32, f32::max);
            if far <= 0.0 { 0.0 } else { (((x - cx) * width).powi(2) + ((y - cy) * height).powi(2)).sqrt() / far }
        } else {
            // As CSS does it: the line through the middle at the angle, long enough for the corners to be 0 and 1.
            let a = (self.angle as f32).to_radians();
            let (dx, dy) = (a.sin(), -a.cos());
            let length = (width * dx).abs() + (height * dy).abs();
            if length <= 0.0 { 0.0 } else { 0.5 + ((x - 0.5) * width * dx + (y - 0.5) * height * dy) / length }
        }
    }

    fn as_gradient(&self) -> Gradient {
        Gradient::new(self.stops.iter().map(|(c, at)| Stop::new(*at as f32 / 100.0, *c)).collect(), Mix::Oklab)
    }

    /// The colour at a point (see `along`), as sRGB from 0 to 255 without being rounded.
    pub fn colour_at(&self, x: f32, y: f32, width: f32, height: f32) -> [f32; 3] {
        let c = self.as_gradient().colour_at(self.along(x, y, width, height).clamp(0.0, 1.0));
        c.map(|v| v * 255.0)
    }

    /// The gradient as pixels of the given size, with a little noise so that no bands show.
    pub fn render(&self, width: usize, height: usize) -> Image {
        let g = self.tidy();
        // The colours along the gradient, made once: a thousand steps, each pixel taking the nearest two.
        let lut = g.as_gradient().sample(LUT);
        let colour = |t: f32| {
            let at = t * (LUT - 1) as f32;
            let (i, share) = (at.floor() as usize, at.fract());
            let (a, b) = (lut[i.min(LUT - 1)], lut[(i + 1).min(LUT - 1)]);
            [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share, a[2] + (b[2] - a[2]) * share]
        };
        let (width, height) = (width.max(1), height.max(1));
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let t = g.along((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32, width as f32, height as f32).clamp(0.0, 1.0);
                let c = colour(t);
                let noise = noise_at(x, y);
                for v in c {
                    rgba.push((v * 255.0 + noise).round().clamp(0.0, 255.0) as u8);
                }
                rgba.push(255);
            }
        }
        Image { width, height, rgba }
    }
}

/// A little noise, between -1 and 1 of a colour level and gathered round 0, that depends only on the place: the same
/// gradient comes out the same every time. Two flat noises added make it triangular, which hides bands best.
pub fn noise_at(x: usize, y: usize) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ 0x27D4_EB2F;
    let mut next = || {
        h ^= h << 13;
        h ^= h >> 17;
        h ^= h << 5;
        (h >> 8) as f32 / 16_777_216.0
    };
    next() + next() - 1.0
}

/// The text with a shape added after it, so that a panel's gradient is made in the panel's own proportions (an angle
/// then stays the angle it was set at on a tall, thin panel). The shape is rounded to coarse steps so that dragging a
/// panel wider doesn't make a new picture at every pixel.
pub fn shaped(file: &str, width: f32, height: f32) -> String {
    let base = file.split('~').next().unwrap_or(file);
    if !is_gradient(base) || width < 1.0 || height < 1.0 {
        return file.to_string();
    }
    let (w, h) = shape_for(width, height);
    format!("{base}~{w}x{h}")
}

/// The pixel size to make a gradient at for a panel of this size: a ratio held to steps of about a quarter, the long
/// side at [`MADE_LONGEST`].
pub fn shape_for(width: f32, height: f32) -> (usize, usize) {
    // The ratio on a log scale in steps of 0.25 of an octave (a step of about 19%), within 1:6 to 6:1.
    let steps = ((width / height).log2() * 4.0).round().clamp(-10.0, 10.0);
    let ratio = 2f32.powf(steps / 4.0);
    if ratio >= 1.0 { (MADE_LONGEST, ((MADE_LONGEST as f32 / ratio).round() as usize).max(8)) } else { (((MADE_LONGEST as f32 * ratio).round() as usize).max(8), MADE_LONGEST) }
}

/// The size a gradient's text asks to be made at, or the editor's usual shape (16 to 10) when it asks for none.
pub fn size_of(file: &str) -> (usize, usize) {
    file.split_once('~')
        .and_then(|(_, shape)| shape.split_once('x'))
        .and_then(|(w, h)| Some((w.parse::<usize>().ok()?.clamp(8, MADE_LONGEST), h.parse::<usize>().ok()?.clamp(8, MADE_LONGEST))))
        .unwrap_or((MADE_LONGEST, MADE_LONGEST * 10 / 16))
}

/// The pixels for a gradient's text (shaped or not).
pub fn render(file: &str) -> Result<Image, String> {
    let g = BackdropGradient::from_text(file).ok_or_else(|| crate::i18n::tf!("{file} isn't a gradient Limoniter can read."))?;
    let (w, h) = size_of(file);
    Ok(g.render(w, h))
}

#[cfg(test)]
#[path = "backdrop_gradient_tests.rs"]
mod tests;

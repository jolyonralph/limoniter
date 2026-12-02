//! Picture, Effects and Remove stray pixels: the sums. A layer's pixels are made colours, adjusted and given an effect
//! (all in plain numbers, so a box can show the result before it is kept), and the colours that changed are worked
//! out as inks for the page: a colour for a true colour or HAM layer, the nearest palette colour (dithered if
//! asked) for an indexed one. `apply` then paints them as one stroke, so the machine's rules (cells, HAM values,
//! the layer's lock) are kept to exactly as they are for a brush.
//!
//! The pictures here are lists of `[f32; 3]`, sRGB levels from 0 to 255, row by row. Anything with randomness takes
//! a seed, so that the preview and the result are the same picture.

use super::page::{Ink, Page, Rect, Surface};
use super::palette::Rgb;
use super::select::Selection;
use crate::i18n::{tf, tr};
use crate::quantise::{self, Dither};

pub type Px = [f32; 3];

/// How strong the dither is when an indexed picture is matched back to its palette (as the import's).
const DITHER_STRENGTH: f32 = 0.8;

/// A slider's smallest change that counts: below it the adjustment is off, and the picture is exactly as it was.
const TINY: f32 = 0.005;

/// An effect with its own sliders, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Displace,
    Glow,
    Ripples,
    Speckles,
    Texture,
    Dehaze,
    Pixelate,
    Emboss,
    EdgeDetect,
    Posterize,
    Noise,
}

/// One of an effect's sliders.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    pub name: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

fn slider(name: &str, min: f32, max: f32, default: f32) -> Slider {
    Slider { name: tr(name).to_string(), min, max, default }
}

impl Effect {
    pub const ALL: [Effect; 12] = [Effect::None, Effect::Displace, Effect::Glow, Effect::Ripples, Effect::Speckles, Effect::Texture, Effect::Dehaze, Effect::Pixelate, Effect::Emboss, Effect::EdgeDetect, Effect::Posterize, Effect::Noise];

    pub fn name(self) -> &'static str {
        match self {
            Effect::None => "No effect",
            Effect::Displace => "Displace",
            Effect::Glow => "Glow",
            Effect::Ripples => "Ripples",
            Effect::Speckles => "Speckles",
            Effect::Texture => "Texture",
            Effect::Dehaze => "Dehaze",
            Effect::Pixelate => "Pixelate",
            Effect::Emboss => "Emboss",
            Effect::EdgeDetect => "Edge detect",
            Effect::Posterize => "Posterize",
            Effect::Noise => "Noise",
        }
    }

    /// What the effect does, for its hover note.
    pub fn note(self) -> String {
        match self {
            Effect::None => tr("Only the adjustments above"),
            Effect::Displace => tr("Moves each pixel a little, by a random wobbly field, as if seen through rippled glass"),
            Effect::Glow => tr("The bright parts are blurred and added back, so they shine"),
            Effect::Ripples => tr("Rings spreading out from the middle of the picture, like a stone dropped in water"),
            Effect::Speckles => tr("Random dots that take the colour of a pixel nearby"),
            Effect::Texture => tr("A grain like paper or canvas over the picture"),
            Effect::Dehaze => tr("Takes away mist or fog (by finding the haze's colour from the darkest parts)"),
            Effect::Pixelate => tr("The picture in big blocks, each one colour"),
            Effect::Emboss => tr("The picture as if pressed into metal, lit from one side"),
            Effect::EdgeDetect => tr("Draws only the edges, where the picture changes quickly"),
            Effect::Posterize => tr("Each of red, green and blue cut to a few levels, so smooth shading becomes flat bands"),
            Effect::Noise => tr("Adds random grain, like film or a poor signal"),
        }
        .to_string()
    }

    /// Whether the effect has random parts, which a different seed changes.
    pub fn is_random(self) -> bool {
        matches!(self, Effect::Displace | Effect::Speckles | Effect::Texture | Effect::Noise)
    }

    /// The effect's sliders (none, one or two), with where each starts.
    pub fn sliders(self) -> Vec<Slider> {
        match self {
            Effect::None => vec![],
            Effect::Displace => vec![slider("How far (pixels)", 0.0, 40.0, 6.0), slider("Size of the wobbles", 2.0, 100.0, 20.0)],
            Effect::Glow => vec![slider("Strength", 0.0, 100.0, 60.0), slider("Spread (pixels)", 1.0, 30.0, 8.0)],
            Effect::Ripples => vec![slider("Height (pixels)", 0.0, 30.0, 5.0), slider("Distance between rings", 4.0, 100.0, 24.0)],
            Effect::Speckles => vec![slider("How many (percent)", 0.0, 60.0, 15.0), slider("How far to borrow (pixels)", 1.0, 12.0, 3.0)],
            Effect::Texture => vec![slider("Strength", 0.0, 100.0, 40.0), slider("Coarseness", 1.0, 8.0, 2.0)],
            Effect::Dehaze => vec![slider("Strength", 0.0, 100.0, 70.0), slider("Patch size (pixels)", 1.0, 15.0, 7.0)],
            Effect::Pixelate => vec![slider("Block size (pixels)", 1.0, 64.0, 8.0)],
            Effect::Emboss => vec![slider("Strength", 0.0, 100.0, 100.0), slider("Light from (degrees)", 0.0, 360.0, 135.0)],
            Effect::EdgeDetect => vec![slider("Strength", 0.0, 100.0, 100.0), slider("Sensitivity", 1.0, 10.0, 3.0)],
            Effect::Posterize => vec![slider("Levels", 2.0, 16.0, 4.0)],
            Effect::Noise => vec![slider("Amount", 0.0, 100.0, 20.0), slider("Colourfulness", 0.0, 100.0, 30.0)],
        }
    }

    /// The sliders at their starting places.
    pub fn defaults(self) -> [f32; 2] {
        let s = self.sliders();
        [s.first().map_or(0.0, |s| s.default), s.get(1).map_or(0.0, |s| s.default)]
    }
}

/// Everything the box sets. Every adjustment at 0 (and Invert off) leaves the picture exactly as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// -100 to 100.
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Degrees, -180 to 180.
    pub hue: f32,
    pub gamma: f32,
    /// A radius in pixels, 0 to 20.
    pub blur: f32,
    /// 0 to 200.
    pub sharpen: f32,
    /// 0 to 100.
    pub sepia: f32,
    pub invert: bool,
    /// How much of each colour, -100 to 100.
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub effect: Effect,
    /// The effect's sliders.
    pub params: [f32; 2],
    pub seed: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { brightness: 0.0, contrast: 0.0, saturation: 0.0, hue: 0.0, gamma: 0.0, blur: 0.0, sharpen: 0.0, sepia: 0.0, invert: false, red: 0.0, green: 0.0, blue: 0.0, effect: Effect::None, params: [0.0; 2], seed: 1 }
    }
}

fn on(v: f32) -> bool {
    v.abs() >= TINY
}

impl Settings {
    /// Whether nothing is asked for.
    pub fn is_none(&self) -> bool {
        self.effect == Effect::None && !self.invert && !self.adjusts()
    }

    /// Whether any adjustment is set (Invert and the effect apart).
    pub fn adjusts(&self) -> bool {
        [self.brightness, self.contrast, self.saturation, self.hue, self.gamma, self.blur, self.sharpen, self.sepia, self.red, self.green, self.blue].into_iter().any(on)
    }

    /// Back to the picture as it is (the effect stays chosen, its sliders at their start).
    pub fn reset_adjustments(&mut self) {
        *self = Settings { effect: self.effect, params: self.params, seed: self.seed, ..Settings::default() };
    }

    /// Chooses an effect, its sliders at their start.
    pub fn choose(&mut self, effect: Effect) {
        self.effect = effect;
        self.params = effect.defaults();
    }

    /// The pixels made as asked: the adjustments (colours, then blur and sharpen), then the effect.
    pub fn apply(&self, pixels: &mut [Px], width: usize, height: usize) {
        if self.is_none() || width == 0 || height == 0 {
            return;
        }
        if self.adjusts() || self.invert {
            self.colours(pixels);
        }
        if on(self.blur) {
            blur(pixels, width, height, self.blur / 2.0);
        }
        if on(self.sharpen) {
            let soft = {
                let mut s = pixels.to_vec();
                blur(&mut s, width, height, 1.0);
                s
            };
            let k = self.sharpen / 100.0;
            for (p, s) in pixels.iter_mut().zip(&soft) {
                *p = std::array::from_fn(|c| (p[c] + k * (p[c] - s[c])).clamp(0.0, 255.0));
            }
        }
        run_effect(self.effect, self.params, self.seed, pixels, width, height);
    }

    /// The per-pixel adjustments. Colours work in linear light (as the eye adds light), contrast and brightness in the
    /// levels the picture is written in (as the import's Adjust does).
    fn colours(&self, pixels: &mut [Px]) {
        let gains = [self.red, self.green, self.blue].map(|v| (2f32).powf(v / 100.0));
        let levels = [self.red, self.green, self.blue].into_iter().any(on);
        let turn = on(self.hue).then(|| hue_matrix(self.hue));
        let saturation = 1.0 + self.saturation / 100.0;
        let linear = levels || turn.is_some() || on(self.saturation);
        let gamma = (2f32).powf(self.gamma / 50.0);
        let contrast = (2f32).powf(self.contrast / 100.0);
        let sepia = (self.sepia / 100.0).clamp(0.0, 1.0);
        for p in pixels {
            if linear {
                let mut lin = p.map(quantise::linear_of);
                if levels {
                    lin = std::array::from_fn(|c| lin[c] * gains[c]);
                }
                if let Some(m) = &turn {
                    lin = std::array::from_fn(|r| m[r][0] * lin[0] + m[r][1] * lin[1] + m[r][2] * lin[2]);
                }
                if on(self.saturation) {
                    let y = 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
                    lin = lin.map(|v| y + (v - y) * saturation);
                }
                *p = lin.map(|v| quantise::srgb_of(v.clamp(0.0, 1.0)));
            }
            if on(self.sepia) {
                let s = [0.393 * p[0] + 0.769 * p[1] + 0.189 * p[2], 0.349 * p[0] + 0.686 * p[1] + 0.168 * p[2], 0.272 * p[0] + 0.534 * p[1] + 0.131 * p[2]];
                *p = std::array::from_fn(|c| (p[c] + (s[c].min(255.0) - p[c]) * sepia).clamp(0.0, 255.0));
            }
            if on(self.gamma) {
                *p = p.map(|v| 255.0 * (v / 255.0).clamp(0.0, 1.0).powf(1.0 / gamma));
            }
            if on(self.brightness) {
                let d = self.brightness * 1.275;
                *p = p.map(|v| (v + d).clamp(0.0, 255.0));
            }
            if on(self.contrast) {
                *p = p.map(|v| ((v - 127.5) * contrast + 127.5).clamp(0.0, 255.0));
            }
            if self.invert {
                *p = p.map(|v| 255.0 - v);
            }
        }
    }
}

/// Turning colours round the grey axis by this many degrees: a matrix for linear red, green, blue.
fn hue_matrix(degrees: f32) -> [[f32; 3]; 3] {
    let (s, c) = degrees.to_radians().sin_cos();
    let third = (1.0 - c) / 3.0;
    let root = s / 3f32.sqrt();
    [[c + third, third - root, third + root], [third + root, c + third, third - root], [third - root, third + root, c + third]]
}

// Blurring and sampling.

/// A Gaussian blur of this sigma, along rows and then columns; the edges repeat.
pub fn blur(pixels: &mut [Px], width: usize, height: usize, sigma: f32) {
    if sigma < 0.05 || width == 0 || height == 0 {
        return;
    }
    let half = ((sigma * 3.0).ceil() as usize).max(1);
    let mut kernel: Vec<f32> = (0..=2 * half).map(|i| (-((i as f32 - half as f32).powi(2)) / (2.0 * sigma * sigma)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|k| *k /= total);
    let mut tmp = pixels.to_vec();
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0f32; 3];
            for (i, k) in kernel.iter().enumerate() {
                let sx = (x as isize + i as isize - half as isize).clamp(0, width as isize - 1) as usize;
                let p = pixels[y * width + sx];
                for c in 0..3 {
                    sum[c] += p[c] * k;
                }
            }
            tmp[y * width + x] = sum;
        }
    }
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0f32; 3];
            for (i, k) in kernel.iter().enumerate() {
                let sy = (y as isize + i as isize - half as isize).clamp(0, height as isize - 1) as usize;
                let p = tmp[sy * width + x];
                for c in 0..3 {
                    sum[c] += p[c] * k;
                }
            }
            pixels[y * width + x] = sum;
        }
    }
}

/// The picture's colour between pixels (the centres of pixels are at whole numbers plus a half), edges repeating.
fn sample(pixels: &[Px], width: usize, height: usize, x: f32, y: f32) -> Px {
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let at = |ix: f32, iy: f32| pixels[(iy as isize).clamp(0, height as isize - 1) as usize * width + (ix as isize).clamp(0, width as isize - 1) as usize];
    let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
    std::array::from_fn(|k| (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty)
}

fn luma(p: Px) -> f32 {
    quantise::level_of(p)
}

// Random numbers that depend only on where they are asked for, so a preview and a result agree.

fn hash(seed: u32, x: i32, y: i32, salt: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1) ^ (x as u32).wrapping_mul(0x85EB_CA6B) ^ (y as u32).wrapping_mul(0xC2B2_AE35) ^ salt.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth noise between 0 and 1 whose wobbles are about `size` pixels across.
fn noise(seed: u32, x: f32, y: f32, size: f32, salt: u32) -> f32 {
    let (gx, gy) = (x / size.max(1.0), y / size.max(1.0));
    let (x0, y0) = (gx.floor(), gy.floor());
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (smooth(gx - x0), smooth(gy - y0));
    let h = |dx: i32, dy: i32| hash(seed, x0 as i32 + dx, y0 as i32 + dy, salt);
    (h(0, 0) * (1.0 - tx) + h(1, 0) * tx) * (1.0 - ty) + (h(0, 1) * (1.0 - tx) + h(1, 1) * tx) * ty
}

// The effects.

fn run_effect(effect: Effect, params: [f32; 2], seed: u32, pixels: &mut [Px], w: usize, h: usize) {
    let src = pixels.to_vec();
    let at = |x: usize, y: usize| y * w + x;
    match effect {
        Effect::None => {}
        Effect::Displace => {
            if params[0] < TINY {
                return;
            }
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let dx = (noise(seed, fx, fy, params[1], 1) - 0.5) * 2.0 * params[0];
                    let dy = (noise(seed, fx, fy, params[1], 2) - 0.5) * 2.0 * params[0];
                    pixels[at(x, y)] = sample(&src, w, h, fx + dx, fy + dy);
                }
            }
        }
        Effect::Glow => {
            if params[0] < TINY {
                return;
            }
            // Only what is brighter than the middle shines.
            let mut bright: Vec<Px> = src.iter().map(|&p| p.map(|v| v * ((luma(p) - 128.0) / 127.0).clamp(0.0, 1.0))).collect();
            if bright.iter().all(|p| *p == [0.0; 3]) {
                return;
            }
            blur(&mut bright, w, h, params[1] / 2.0);
            let k = params[0] / 100.0 * 2.0;
            for (p, b) in pixels.iter_mut().zip(&bright) {
                *p = std::array::from_fn(|c| quantise::srgb_of(quantise::linear_of(p[c]) + k * quantise::linear_of(b[c])));
            }
        }
        Effect::Ripples => {
            if params[0] < TINY {
                return;
            }
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let wave = params[1].max(1.0);
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let (dx, dy) = (fx - cx, fy - cy);
                    let r = dx.hypot(dy);
                    if r < 0.001 {
                        continue;
                    }
                    let d = params[0] * (r / wave * std::f32::consts::TAU).sin();
                    pixels[at(x, y)] = sample(&src, w, h, fx + dx / r * d, fy + dy / r * d);
                }
            }
        }
        Effect::Speckles => {
            let (share, reach) = (params[0] / 100.0, params[1].round().max(1.0) as i32);
            for y in 0..h {
                for x in 0..w {
                    if hash(seed, x as i32, y as i32, 3) < share {
                        let sx = (x as i32 + (hash(seed, x as i32, y as i32, 4) * (2 * reach + 1) as f32) as i32 - reach).clamp(0, w as i32 - 1) as usize;
                        let sy = (y as i32 + (hash(seed, x as i32, y as i32, 5) * (2 * reach + 1) as f32) as i32 - reach).clamp(0, h as i32 - 1) as usize;
                        pixels[at(x, y)] = src[at(sx, sy)];
                    }
                }
            }
        }
        Effect::Texture => {
            let (strength, scale) = (params[0] / 100.0, params[1].max(1.0));
            if strength < TINY / 100.0 {
                return;
            }
            let period = 2.0 * scale;
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32, y as f32);
                    // Threads over and under, and the fibres between.
                    let weave = (std::f32::consts::TAU * fx / period).sin() * (std::f32::consts::TAU * fy / period).sin();
                    let fibre = noise(seed, fx, fy, scale * 1.5, 6) - 0.5;
                    let grain = hash(seed, x as i32, y as i32, 7) - 0.5;
                    let k = 1.0 + strength * (0.35 * weave + 0.8 * fibre + 0.5 * grain);
                    pixels[at(x, y)] = src[at(x, y)].map(|v| (v * k).clamp(0.0, 255.0));
                }
            }
        }
        Effect::Dehaze => dehaze(pixels, w, h, params[0] / 100.0, params[1].round().max(1.0) as usize),
        Effect::Pixelate => {
            let n = params[0].round().max(1.0) as usize;
            if n <= 1 {
                return;
            }
            for by in (0..h).step_by(n) {
                for bx in (0..w).step_by(n) {
                    let (x1, y1) = ((bx + n).min(w), (by + n).min(h));
                    let mut sum = [0.0f32; 3];
                    for y in by..y1 {
                        for x in bx..x1 {
                            for c in 0..3 {
                                sum[c] += src[at(x, y)][c];
                            }
                        }
                    }
                    let count = ((x1 - bx) * (y1 - by)) as f32;
                    let mean = sum.map(|v| v / count);
                    for y in by..y1 {
                        for x in bx..x1 {
                            pixels[at(x, y)] = mean;
                        }
                    }
                }
            }
        }
        Effect::Emboss => {
            let mix = params[0] / 100.0;
            let (sin, cos) = params[1].to_radians().sin_cos();
            // The light comes from this direction (up is 90 degrees): the surface is seen by how it slopes towards it.
            let (lx, ly) = (cos, -sin);
            let grey: Vec<Px> = src.iter().map(|&p| [luma(p); 3]).collect();
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let a = sample(&grey, w, h, fx + lx, fy + ly)[0];
                    let b = sample(&grey, w, h, fx - lx, fy - ly)[0];
                    let v = (128.0 + (b - a)).clamp(0.0, 255.0);
                    pixels[at(x, y)] = std::array::from_fn(|c| src[at(x, y)][c] * (1.0 - mix) + v * mix);
                }
            }
        }
        Effect::EdgeDetect => {
            let (mix, gain) = (params[0] / 100.0, params[1]);
            let l: Vec<f32> = src.iter().map(|&p| luma(p)).collect();
            let g = |x: isize, y: isize| l[(y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize];
            for y in 0..h as isize {
                for x in 0..w as isize {
                    let gx = (g(x + 1, y - 1) + 2.0 * g(x + 1, y) + g(x + 1, y + 1)) - (g(x - 1, y - 1) + 2.0 * g(x - 1, y) + g(x - 1, y + 1));
                    let gy = (g(x - 1, y + 1) + 2.0 * g(x, y + 1) + g(x + 1, y + 1)) - (g(x - 1, y - 1) + 2.0 * g(x, y - 1) + g(x + 1, y - 1));
                    // A step of the whole range across gives about 255 before the sensitivity.
                    let v = (gx.hypot(gy) / 4.0 * gain / 2.0).clamp(0.0, 255.0);
                    let at = y as usize * w + x as usize;
                    pixels[at] = std::array::from_fn(|c| src[at][c] * (1.0 - mix) + v * mix);
                }
            }
        }
        Effect::Posterize => {
            let n = params[0].round().clamp(2.0, 16.0) - 1.0;
            for p in pixels.iter_mut() {
                *p = p.map(|v| (v.clamp(0.0, 255.0) / 255.0 * n).round() / n * 255.0);
            }
        }
        Effect::Noise => {
            let (amount, colour) = (params[0] / 100.0 * 255.0, params[1] / 100.0);
            for y in 0..h {
                for x in 0..w {
                    let mono = hash(seed, x as i32, y as i32, 8) - 0.5;
                    pixels[at(x, y)] = std::array::from_fn(|c| {
                        let own = hash(seed, x as i32, y as i32, 9 + c as u32) - 0.5;
                        (src[at(x, y)][c] + (mono * (1.0 - colour) + own * colour) * amount).clamp(0.0, 255.0)
                    });
                }
            }
        }
    }
}

/// The smallest value in each square of side 2 * `radius` + 1 around a pixel.
fn lowest_near(values: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let r = radius as isize;
    let mut along = vec![0.0f32; values.len()];
    for y in 0..h {
        for x in 0..w as isize {
            along[y * w + x as usize] = (x - r..=x + r).map(|sx| values[y * w + sx.clamp(0, w as isize - 1) as usize]).fold(f32::MAX, f32::min);
        }
    }
    let mut out = vec![0.0f32; values.len()];
    for y in 0..h as isize {
        for x in 0..w {
            out[y as usize * w + x] = (y - r..=y + r).map(|sy| along[sy.clamp(0, h as isize - 1) as usize * w + x]).fold(f32::MAX, f32::min);
        }
    }
    out
}

/// Haze removed by the dark channel prior: in a clear picture some channel is nearly dark in every small patch, so
/// what dark there is in a patch is haze. The haze's colour is taken from the brightest of the haziest pixels.
fn dehaze(pixels: &mut [Px], w: usize, h: usize, strength: f32, patch: usize) {
    if strength < TINY / 100.0 {
        return;
    }
    let dark = lowest_near(&pixels.iter().map(|p| p[0].min(p[1]).min(p[2]) / 255.0).collect::<Vec<_>>(), w, h, patch);
    let mut order: Vec<usize> = (0..pixels.len()).collect();
    order.sort_by(|&a, &b| dark[b].total_cmp(&dark[a]));
    let top = (pixels.len() / 1000).max(1);
    let light = order[..top].iter().copied().max_by(|&a, &b| pixels[a].iter().sum::<f32>().total_cmp(&pixels[b].iter().sum::<f32>())).unwrap_or(0);
    let a = pixels[light].map(|v| (v / 255.0).max(0.2));
    let scaled: Vec<f32> = pixels.iter().map(|p| (p[0] / 255.0 / a[0]).min(p[1] / 255.0 / a[1]).min(p[2] / 255.0 / a[2])).collect();
    let haze = lowest_near(&scaled, w, h, patch);
    for (p, d) in pixels.iter_mut().zip(&haze) {
        let t = (1.0 - strength * d).max(0.1);
        *p = std::array::from_fn(|c| (((p[c] / 255.0 - a[c]) / t + a[c]) * 255.0).clamp(0.0, 255.0));
    }
}

// The page.

/// What a layer's pixels become: the inks to paint, at page places.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The layer, by place.
    pub layer: usize,
    pub inks: Vec<(i32, i32, Ink)>,
    /// What the change found: pixels that are different (for Effects), or islands filled in (for Remove stray pixels).
    pub found: usize,
}

/// Why the picture's layer can't be changed, if it can't.
pub fn refusal(page: &Page) -> Option<String> {
    if page.ham_values_mode() {
        return Some(tr("Go back to editing colours first: the HAM values can't have effects.").to_string());
    }
    if page.plane.is_some() {
        return Some(tr("Go back to colours first: a single bitplane can't have effects.").to_string());
    }
    if page.layers.get(page.current).is_none_or(|l| l.props.locked) {
        return Some(tr("The layer is locked.").to_string());
    }
    None
}

/// The layer's pixels as colours, and whether each is there. Where nothing is, the average colour stands in, so that
/// blurring doesn't pull black in from the edges of what is drawn.
fn layer_colours(page: &Page) -> (Vec<Px>, Vec<bool>) {
    let layer = &page.layers[page.current];
    let mut px: Vec<Px> = match &layer.surface {
        Surface::Indexed(v) => v.iter().map(|&i| page.palette.get(i).map(f32::from)).collect(),
        Surface::Rgb(v) => v.iter().map(|c| c.map(f32::from)).collect(),
    };
    let there: Vec<bool> = layer.mask.iter().map(|&m| m > 0).collect();
    let count = there.iter().filter(|&&t| t).count();
    if count > 0 && count < px.len() {
        let mut sum = [0.0f32; 3];
        for (p, _) in px.iter().zip(&there).filter(|(_, t)| **t) {
            for c in 0..3 {
                sum[c] += p[c];
            }
        }
        let mean = sum.map(|v| v / count as f32);
        for (p, t) in px.iter_mut().zip(&there) {
            if !t {
                *p = mean;
            }
        }
    }
    (px, there)
}

/// Whether the page's pixel is selected (all are, with no selection).
fn chosen(sel: Option<&Selection>, x: i32, y: i32) -> bool {
    sel.is_none_or(|s| s.contains(x, y))
}

/// The change these settings make to the current layer, inside the selection if there is one.
pub fn make(page: &Page, sel: Option<&Selection>, s: &Settings, dither: Dither) -> Result<Change, String> {
    if let Some(why) = refusal(page) {
        return Err(why);
    }
    let layer = &page.layers[page.current];
    let (w, h) = (layer.width, layer.height);
    let (before, there) = layer_colours(page);
    let mut after = before.clone();
    s.apply(&mut after, w, h);
    let (ox, oy) = layer.props.offset;
    let differs = |i: usize| {
        let (x, y) = ((i % w) as i32 + ox, (i / w) as i32 + oy);
        there[i] && chosen(sel, x, y) && (0..3).any(|c| (after[i][c] - before[i][c]).abs() >= 0.5)
    };
    let mut inks = Vec::new();
    match &layer.surface {
        Surface::Rgb(old) => {
            for i in (0..w * h).filter(|&i| differs(i)) {
                let c: Rgb = after[i].map(|v| v.round().clamp(0.0, 255.0) as u8);
                if c != old[i] {
                    inks.push(((i % w) as i32 + ox, (i / w) as i32 + oy, Ink::Rgb(c)));
                }
            }
        }
        Surface::Indexed(old) => {
            // Only what changed is matched to the palette, but the dither looks at the whole picture, as an import's.
            let colours: Vec<Rgb> = (0..page.palette.len()).map(|i| page.palette.get(i as u8)).collect();
            if !colours.is_empty() {
                let picked = quantise::choose(&after, w, h, &colours, dither, DITHER_STRENGTH);
                for i in (0..w * h).filter(|&i| differs(i)) {
                    if picked[i] != old[i] {
                        inks.push(((i % w) as i32 + ox, (i / w) as i32 + oy, Ink::Index(picked[i])));
                    }
                }
            }
        }
    }
    let found = inks.len();
    Ok(Change { layer: page.current, inks, found })
}

/// Paints a change into the current layer as one step. Gives the rectangle that was redrawn, if anything changed.
pub fn apply(page: &mut Page, change: &Change, name: &str) -> Option<Rect> {
    if page.current != change.layer || change.inks.is_empty() {
        return None;
    }
    page.stroke(name, |p| {
        let at = p.current;
        for &(x, y, ink) in &change.inks {
            let layer = &p.layers[at];
            let (lx, ly) = (x - layer.props.offset.0, y - layer.props.offset.1);
            if lx < 0 || ly < 0 || lx as usize >= layer.width || ly as usize >= layer.height {
                continue;
            }
            let i = ly as usize * layer.width + lx as usize;
            let kept = layer.mask[i];
            // Painting makes a pixel solid; a half-clear one stays as clear as it was.
            if p.plot(x, y, ink) {
                p.layers[at].mask[i] = kept;
            }
        }
    })
    .1
}

/// The picture as it would be seen with the change made, row by row. The page itself is not touched.
pub fn preview(page: &Page, change: &Change) -> Vec<Rgb> {
    let mut seen = Page::new(super::format::Format { width: page.width, height: page.height, ..page.format.clone() });
    seen.palette = page.palette.clone();
    seen.background = page.background;
    seen.aspect = page.aspect;
    seen.flash = page.flash.clone();
    seen.artifact = page.artifact;
    seen.layers = page.layers.clone();
    seen.current = page.current;
    seen.ham = page.ham.clone();
    apply(&mut seen, change, "Effects");
    seen.flatten().rgb
}

// Remove stray pixels.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrayOptions {
    /// Pixels touching at a corner are neighbours (8 neighbours); otherwise only those above, below and beside (4).
    pub corners: bool,
    /// The most pixels a lone group may have and still be removed, 1 to 4.
    pub size: usize,
}

impl Default for StrayOptions {
    fn default() -> Self {
        StrayOptions { corners: true, size: 1 }
    }
}

/// A pixel's colour for comparing: palette index or colour, or nothing when it isn't there.
fn key_at(layer: &super::page::Layer, i: usize) -> Option<u32> {
    if layer.mask[i] == 0 {
        return None;
    }
    Some(match &layer.surface {
        Surface::Indexed(v) => u32::from(v[i]),
        Surface::Rgb(v) => u32::from(v[i][0]) << 16 | u32::from(v[i][1]) << 8 | u32::from(v[i][2]),
    })
}

/// Lone pixels, and groups of up to `size` joined pixels, taken for the colour all around them. A group is only
/// taken when every pixel touching it is one other colour, and (with a selection) when all of it is selected.
/// `found` is how many groups there are.
pub fn stray(page: &Page, sel: Option<&Selection>, o: StrayOptions) -> Result<Change, String> {
    if let Some(why) = refusal(page) {
        return Err(why);
    }
    let layer = &page.layers[page.current];
    let (w, h) = (layer.width, layer.height);
    let (ox, oy) = layer.props.offset;
    let size = o.size.clamp(1, 4);
    let near: &[(isize, isize)] = if o.corners { &[(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] } else { &[(0, -1), (-1, 0), (1, 0), (0, 1)] };
    let keys: Vec<Option<u32>> = (0..w * h).map(|i| key_at(layer, i)).collect();
    let mut seen = vec![false; w * h];
    let mut inks = Vec::new();
    let mut found = 0;
    for start in 0..w * h {
        let Some(key) = keys[start] else { continue };
        if seen[start] {
            continue;
        }
        // The group this pixel is in, found as far as one pixel past the size allowed.
        let mut group = vec![start];
        seen[start] = true;
        let mut next = 0;
        while next < group.len() {
            let i = group[next];
            next += 1;
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            for &(dx, dy) in near {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if !seen[j] && keys[j] == Some(key) {
                    seen[j] = true;
                    group.push(j);
                }
            }
        }
        if group.len() > size {
            continue;
        }
        // What touches the group.
        let mut around: Option<usize> = None;
        let mut single = true;
        'ring: for &i in &group {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            for &(dx, dy) in near {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if keys[j] == Some(key) {
                    continue;
                }
                match (keys[j], around) {
                    (None, _) => {
                        single = false;
                        break 'ring;
                    }
                    (Some(k), None) => around = (k != key).then_some(j),
                    (Some(k), Some(first)) if keys[first] != Some(k) => {
                        single = false;
                        break 'ring;
                    }
                    _ => {}
                }
            }
        }
        let Some(from) = around.filter(|_| single) else { continue };
        if !group.iter().all(|&i| chosen(sel, (i % w) as i32 + ox, (i / w) as i32 + oy)) {
            continue;
        }
        let ink = match &layer.surface {
            Surface::Indexed(v) => Ink::Index(v[from]),
            Surface::Rgb(v) => Ink::Rgb(v[from]),
        };
        found += 1;
        inks.extend(group.iter().map(|&i| ((i % w) as i32 + ox, (i / w) as i32 + oy, ink)));
    }
    Ok(Change { layer: page.current, inks, found })
}

/// A line saying how many islands were found, for the box.
pub fn stray_note(found: usize) -> String {
    match found {
        0 => tr("No stray pixels found.").to_string(),
        1 => tr("1 stray spot found.").to_string(),
        n => tf!("{n} stray spots found."),
    }
}

//! Themes made from a picture: the picture's main colours (found in Oklab, by how much of the picture each covers and
//! how vivid it is), and from them a window theme, a document theme and a set of syntax colours, each text colour
//! nudged in lightness until it can be read on the background (7 to 1 for the text, 4.5 to 1 for the words).

use crate::quantise::{Image, as_f32, distance, find_palette, nearest, oklab};
use crate::theme::{self, DocumentTheme, WindowTheme};
use eframe::egui::Color32;

/// What the text must have against its background (WCAG's level AAA for ordinary text).
pub const TEXT_CONTRAST: f32 = 7.0;
/// What each syntax colour, and anything else shown as words, must have.
pub const WORDS_CONTRAST: f32 = 4.5;
/// What the scheme's names start with.
pub const SCHEME_PREFIX: &str = "picture:";

/// One of the picture's main colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub rgb: [u8; 3],
    /// How much of the picture it covers, 0 to 1.
    pub share: f32,
    /// How vivid it is: its chroma in Oklab, up to about 0.3.
    pub chroma: f32,
}

// Colour arithmetic.

fn linear_lum(rgb: [u8; 3]) -> f32 {
    let [r, g, b] = rgb.map(|v| crate::quantise::linear_of(f32::from(v)));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG's contrast ratio of two colours: 1 for the same, 21 for black and white.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    contrast_of_luminances(linear_lum(a), linear_lum(b))
}

pub fn contrast_of_luminances(x: f32, y: f32) -> f32 {
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The relative luminance of a colour, as WCAG works it out.
pub fn luminance(rgb: [u8; 3]) -> f32 {
    linear_lum(rgb)
}

fn lch(rgb: [u8; 3]) -> [f32; 3] {
    let [l, a, b] = oklab(as_f32(rgb));
    [l, a.hypot(b), b.atan2(a)]
}

/// A colour from lightness, chroma and hue (in radians) in Oklab. One that's outside what a screen shows loses
/// chroma until it isn't, which keeps its hue.
fn from_lch(l: f32, chroma: f32, hue: f32) -> [u8; 3] {
    let convert = |c: f32| {
        let (a, b) = (c * hue.cos(), c * hue.sin());
        let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        [4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_93 * s_, -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_, -0.004_196_086 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_]
    };
    let inside = |v: [f32; 3]| v.iter().all(|c| (-0.002..=1.002).contains(c));
    let mut c = chroma.max(0.0);
    let mut found = convert(c);
    if !inside(found) {
        let (mut low, mut high) = (0.0f32, c);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            if inside(convert(middle)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        c = low;
        found = convert(c);
    }
    found.map(|v| crate::quantise::srgb_of(v.clamp(0.0, 1.0)).round() as u8)
}

/// The colour with its lightness moved towards white (or black) in small steps until it has `ratio` to 1 against
/// `back`; left as it is if it already does. Its hue and chroma are kept as far as the screen's colours allow.
fn readable(rgb: [u8; 3], back: [u8; 3], ratio: f32, lighter: bool) -> [u8; 3] {
    if contrast(rgb, back) >= ratio {
        return rgb;
    }
    let [l, c, h] = lch(rgb);
    let mut level = l;
    loop {
        level = if lighter { (level + 0.01).min(1.0) } else { (level - 0.01).max(0.0) };
        let candidate = from_lch(level, c, h);
        if contrast(candidate, back) >= ratio {
            return candidate;
        }
        if level <= 0.0 || level >= 1.0 {
            return if lighter { [255; 3] } else { [0; 3] };
        }
    }
}

/// The distance between two hues, in degrees, the short way round.
fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).to_degrees().rem_euclid(360.0);
    d.min(360.0 - d)
}

// Finding the colours.

/// The picture's main colours, up to eight, the most covering first.
pub fn find_colours(image: &Image) -> Vec<Swatch> {
    // A small copy is as good for finding colours, and much quicker.
    let step = (image.width.max(image.height) as f32 / 96.0).max(1.0);
    let (w, h) = (((image.width as f32 / step) as usize).max(1), ((image.height as f32 / step) as usize).max(1));
    let mut pixels: Vec<[f32; 3]> = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = (((x as f32 + 0.5) * step) as usize, ((y as f32 + 0.5) * step) as usize);
            let at = (sy.min(image.height.saturating_sub(1)) * image.width + sx.min(image.width.saturating_sub(1))) * 4;
            if let Some(p) = image.rgba.get(at..at + 4)
                && p[3] >= 128
            {
                pixels.push([f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]);
            }
        }
    }
    if pixels.is_empty() {
        return vec![Swatch { rgb: [128; 3], share: 1.0, chroma: 0.0 }];
    }
    let snap = |c: [f32; 3]| c.map(|v| v.round().clamp(0.0, 255.0) as u8);
    let palette = find_palette(&pixels, &[None; 8], &snap, None);
    let labs: Vec<[f32; 3]> = palette.iter().map(|&c| oklab(as_f32(c))).collect();
    let mut counts = vec![0usize; palette.len()];
    for p in &pixels {
        counts[nearest(&labs, oklab(*p)).0] += 1;
    }
    // Colours that are all but the same are one.
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (i, &count) in counts.iter().enumerate() {
        match merged.iter_mut().find(|(j, _)| distance(labs[*j], labs[i]) < 0.02 * 0.02) {
            Some(slot) => slot.1 += count,
            None => merged.push((i, count)),
        }
    }
    let mut out: Vec<Swatch> = merged.into_iter().filter(|&(_, n)| n > 0).map(|(i, n)| Swatch { rgb: palette[i], share: n as f32 / pixels.len() as f32, chroma: labs[i][1].hypot(labs[i][2]) }).collect();
    out.sort_by(|a, b| b.share.total_cmp(&a.share));
    out
}

/// How much a colour stands out as the picture's accent: its chroma, and a little for how much of the picture it is.
/// Specks (under half of one percent) are left out, as noise.
fn vividness(s: &Swatch) -> f32 {
    if s.share < 0.005 { 0.0 } else { s.chroma * (0.35 + s.share.sqrt()) }
}

// Making themes.

/// What the person has chosen about which colour does what, over what's found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// A swatch (by its place in the found colours) to use as the background, and as the accent.
    pub background: Option<usize>,
    pub accent: Option<usize>,
    /// Another arrangement of the syntax colours: 0 is the first.
    pub shuffle: u32,
}

/// The colours of the words in code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub comment: [u8; 3],
    pub string: [u8; 3],
    pub keyword: [u8; 3],
    pub number: [u8; 3],
    pub function: [u8; 3],
    pub kind: [u8; 3],
    pub constant: [u8; 3],
}

impl Words {
    pub fn all(&self) -> [[u8; 3]; 7] {
        [self.comment, self.string, self.keyword, self.number, self.function, self.kind, self.constant]
    }
}

/// A theme's colours before they're put into a window theme and a document theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub light: bool,
    pub back: [u8; 3],
    pub window: [u8; 3],
    pub text: [u8; 3],
    pub accent: [u8; 3],
    pub words: Words,
}

/// The swatch that is the background by default: the darkest broad colour for a dark theme, the lightest for a light one.
pub fn default_background(swatches: &[Swatch], light: bool) -> usize {
    let lightness = |s: &Swatch| lch(s.rgb)[0];
    let broad: Vec<usize> = (0..swatches.len()).filter(|&i| swatches[i].share >= 0.04).collect();
    let pool = if broad.is_empty() { (0..swatches.len()).collect() } else { broad };
    let order = |a: &usize, b: &usize| lightness(&swatches[*a]).total_cmp(&lightness(&swatches[*b]));
    (if light { pool.iter().copied().max_by(order) } else { pool.iter().copied().min_by(order) }).unwrap_or(0)
}

/// The swatch that is the accent by default: the most vivid.
pub fn default_accent(swatches: &[Swatch]) -> usize {
    (0..swatches.len()).max_by(|&a, &b| vividness(&swatches[a]).total_cmp(&vividness(&swatches[b]))).unwrap_or(0)
}

/// A small, steady stream of numbers from a seed, for shuffling.
fn random(seed: &mut u64) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 16) as u32
}

/// The colours of a theme from the found colours, light or dark.
pub fn make_colours(swatches: &[Swatch], light: bool, choice: Choice) -> Made {
    let swatches: &[Swatch] = if swatches.is_empty() { &[Swatch { rgb: [128; 3], share: 1.0, chroma: 0.0 }] } else { swatches };
    let pick = |wanted: Option<usize>, otherwise: usize| wanted.filter(|&i| i < swatches.len()).unwrap_or(otherwise);
    let source = swatches[pick(choice.background, default_background(swatches, light))].rgb;
    let accent_source = swatches[pick(choice.accent, default_accent(swatches))].rgb;
    // The background: the picture's colour, toned down so that it's a calm place for writing.
    let [bl, bc, bh] = lch(source);
    let (level, chroma) = if light { (bl.clamp(0.95, 0.985), (bc * 0.35).min(0.03)) } else { (bl.clamp(0.17, 0.27), (bc * 0.6).min(0.06)) };
    let back = from_lch(level, chroma, bh);
    let window = from_lch(level - 0.02, chroma, bh);
    // Text is the background's own hue, nearly white (or nearly black).
    let text = readable(from_lch(if light { 0.22 } else { 0.92 }, 0.015, bh), back, TEXT_CONTRAST + 0.3, !light);
    let window_text = readable(text, window, TEXT_CONTRAST + 0.3, !light);
    let text = if contrast(window_text, back) >= TEXT_CONTRAST { window_text } else { text };
    let [al, ac, ah] = lch(accent_source);
    let accent = readable(from_lch(al, ac.max(0.04), ah), back, 3.0, !light);
    // The words: the picture's other colours, kept apart in hue, then filled out with hues of their own.
    let mut pool: Vec<(f32, f32)> = vec![(ah, ac.max(0.1))];
    let mut order: Vec<usize> = (0..swatches.len()).filter(|&i| swatches[i].chroma >= 0.03 && swatches[i].share >= 0.005).collect();
    order.sort_by(|&a, &b| vividness(&swatches[b]).total_cmp(&vividness(&swatches[a])));
    let mut seed = 0x9E37_79B9_7F4A_7C15u64 ^ (u64::from(choice.shuffle) + 1).wrapping_mul(0xD1B5_4A32_D192_ED03);
    if choice.shuffle > 0 {
        for i in (1..order.len()).rev() {
            order.swap(i, random(&mut seed) as usize % (i + 1));
        }
    }
    for i in order {
        let [_, c, h] = lch(swatches[i].rgb);
        if pool.len() < 6 && pool.iter().all(|&(other, _)| hue_gap(h, other) >= 28.0) {
            pool.push((h, c.clamp(0.09, 0.2)));
        }
    }
    let typical = pool.iter().map(|p| p.1).sum::<f32>() / pool.len() as f32;
    let turn = (random(&mut seed) % 24) as f32 * 7.5_f32.to_radians();
    while pool.len() < 6 {
        let start = if choice.shuffle > 0 { turn } else { 0.0 };
        let best = (0..48).map(|k| (start + k as f32 * 7.5_f32.to_radians()).rem_euclid(std::f32::consts::TAU)).max_by(|&a, &b| {
            let far = |h: f32| pool.iter().map(|&(o, _)| hue_gap(h, o)).fold(f32::MAX, f32::min);
            far(a).total_cmp(&far(b))
        });
        pool.push((best.unwrap_or(0.0), typical.clamp(0.1, 0.16)));
    }
    if choice.shuffle > 0 {
        // The accent stays where it is as the keywords' colour only at first; another arrangement moves it on.
        let n = pool.len();
        for i in (1..n).rev() {
            pool.swap(i, random(&mut seed) as usize % (i + 1));
        }
    }
    let middle = if light { 0.5 } else { 0.72 };
    let words_back = back;
    let word = |h: f32, c: f32| readable(from_lch(middle, c, h), words_back, WORDS_CONTRAST + 0.2, !light);
    // Keywords and strings are the two furthest apart in hue.
    let keyword = pool[0];
    let (far, _) = pool.iter().enumerate().skip(1).map(|(i, p)| (i, hue_gap(p.0, keyword.0))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((1, 0.0));
    let mut rest: Vec<(f32, f32)> = pool.iter().enumerate().filter(|&(i, _)| i != 0 && i != far).map(|(_, p)| *p).collect();
    let string = pool[far];
    let words = Words {
        comment: readable(from_lch(0.55, 0.025, bh), back, WORDS_CONTRAST + 0.1, !light),
        string: word(string.0, string.1),
        keyword: word(keyword.0, keyword.1),
        number: word(rest[0].0, rest[0].1),
        function: word(rest[1].0, rest[1].1),
        kind: word(rest[2].0, rest[2].1),
        constant: word(rest[3].0, rest[3].1),
    };
    rest.clear();
    Made { light, back, window, text, accent, words }
}

fn colour(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// The name a picture's syntax colours go by: the colours themselves, so a theme file carries them.
pub fn scheme_name(made: &Made) -> String {
    let mut out = String::from(SCHEME_PREFIX);
    let mut first = true;
    for rgb in [made.back, made.text].into_iter().chain(made.words.all()) {
        if !first {
            out.push(',');
        }
        first = false;
        out += &theme::to_hex(colour(rgb))[1..];
    }
    out
}

/// A window theme and a document theme from the colours.
/// The document theme names the window theme made with it as the one to go with it.
pub fn themes_from(name: &str, made: &Made) -> (WindowTheme, DocumentTheme) {
    let mut document = theme::document_from(name, made.light, colour(made.back), colour(made.text), colour(made.accent), &scheme_name(made));
    document.window_theme = Some(name.to_string());
    (theme::window_from(name, made.light, colour(made.window), colour(made.text), colour(made.accent)), document)
}

/// The syntax colour scheme a name made by `scheme_name` stands for.
pub fn scheme_from_name(name: &str) -> Option<syntect::highlighting::Theme> {
    use syntect::highlighting::{Color, ScopeSelectors, StyleModifier, ThemeItem, ThemeSettings};
    use std::str::FromStr;
    let list = name.strip_prefix(SCHEME_PREFIX)?;
    let colours: Vec<Color32> = list.split(',').map(|hex| theme::from_hex(&format!("#{hex}"))).collect::<Option<_>>()?;
    let [back, text, comment, string, keyword, number, function, kind, constant] = colours[..] else {
        return None;
    };
    let c = |x: Color32| Color { r: x.r(), g: x.g(), b: x.b(), a: 255 };
    let settings = ThemeSettings { foreground: Some(c(text)), background: Some(c(back)), ..ThemeSettings::default() };
    let rules: [(&str, Color32); 14] = [
        ("comment", comment),
        ("string", string),
        ("keyword, storage", keyword),
        ("constant.numeric", number),
        ("entity.name.function, support.function, meta.function-call", function),
        ("entity.name.type, entity.name.class, entity.other.inherited-class, support.type, support.class, storage.type", kind),
        ("constant, support.constant, variable.language", constant),
        ("punctuation.definition.string", string),
        ("entity.name.tag, entity.name.section", keyword),
        ("entity.other.attribute-name", function),
        ("markup.heading", keyword),
        ("markup.bold, markup.italic", constant),
        ("variable.parameter", text),
        ("invalid", text),
    ];
    let scopes = rules.iter().filter_map(|(selector, colour)| Some(ThemeItem { scope: ScopeSelectors::from_str(selector).ok()?, style: StyleModifier { foreground: Some(c(*colour)), background: None, font_style: None } })).collect();
    Some(syntect::highlighting::Theme { name: Some(name.to_string()), author: None, settings, scopes })
}

/// A name for a theme from the file it was made from: "sunset-over-sea.jpg" is "Sunset over sea".
pub fn name_from_file(file: &str) -> String {
    let stem = std::path::Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let spaced: String = stem.chars().map(|ch| if matches!(ch, '_' | '-' | '.') { ' ' } else { ch }).collect();
    let spaced = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => crate::i18n::tr("Picture").into(),
    }
}

/// The window theme, among those there are, nearest in look to the one a picture's colours would make: the same
/// kind (dark or light) first, then by how far apart the colours that cover the most of the window are, in Oklab
/// (the window's own colour counted most, then the text, the fields, the accent and the selection).
pub fn nearest_window<'a>(made: &WindowTheme, windows: impl IntoIterator<Item = &'a WindowTheme>) -> Option<&'a WindowTheme> {
    let ok = |c: Color32| oklab(as_f32([c.r(), c.g(), c.b()]));
    let parts = |t: &WindowTheme| [(t.window, 4.0), (t.text, 2.0), (t.field, 1.5), (t.accent, 1.0), (t.selected, 1.0)];
    let want = parts(made).map(|(c, w)| (ok(c), w));
    let far = |t: &WindowTheme| -> f32 { parts(t).iter().zip(&want).map(|((c, _), (o, w))| w * distance(ok(*c), *o).sqrt()).sum() };
    windows.into_iter().filter(|t| t.name != made.name).min_by(|a, b| {
        let key = |t: &WindowTheme| (t.light != made.light, far(t));
        let (ka, kb) = (key(a), key(b));
        ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
    })
}

#[cfg(test)]
#[path = "picture_theme_tests.rs"]
mod tests;

//! Bringing a picture into the Limonite Paint picture that is open: it is scaled to the page (with the machine's pixel
//! shape in mind), given the page's colours, dithered if asked, kept to the machine's cell rules, and made a layer.
//! The scaling, palette finding and dithering are `quantise`'s; this decides where the picture goes, which colours
//! are kept fixed and what to do where the picture doesn't reach.

use crate::paint::format::{self, Clash, Kind};
use crate::paint::page::{Layer, Page, Props, Rect, Surface};
use crate::paint::palette::{self, Palette, Rgb};
use crate::quantise::{self, Dither, Filter, Image};

/// What to do when a picture is opened while a Paint picture is in front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum OnOpen {
    #[default]
    Ask,
    /// Load it into the picture in front, converting it.
    Convert,
    /// Open it as a new picture, as always.
    New,
}

impl OnOpen {
    pub(super) const ALL: [OnOpen; 3] = [OnOpen::Ask, OnOpen::Convert, OnOpen::New];

    pub(super) fn name(self) -> &'static str {
        match self {
            OnOpen::Ask => "Ask",
            OnOpen::Convert => "Convert it into the picture",
            OnOpen::New => "Open it as a new picture",
        }
    }

    pub(super) fn code(self) -> &'static str {
        match self {
            OnOpen::Ask => "ask",
            OnOpen::Convert => "convert",
            OnOpen::New => "new",
        }
    }

    pub(super) fn from_code(code: &str) -> OnOpen {
        OnOpen::ALL.into_iter().find(|o| o.code() == code).unwrap_or_default()
    }
}

/// How the picture is made to fit the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Placing {
    /// All of it, keeping its shape, with a border where it doesn't reach.
    Inside,
    /// Filling the page, keeping its shape, its edges cut off.
    Fill,
    /// All of it, stretched to fill the page.
    Stretch,
    /// Its own pixels, one for one, in the middle of the page, with a border or cut off.
    Actual,
    /// Made bigger or smaller by `Options::zoom` (1 is its actual size), and moved to show any part of it.
    Zoom,
}

/// How far Resize can make the picture smaller and bigger.
pub(super) const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 1.0 / 16.0..=16.0;

impl Placing {
    pub(super) const ALL: [Placing; 5] = [Placing::Inside, Placing::Fill, Placing::Stretch, Placing::Actual, Placing::Zoom];

    pub(super) fn name(self) -> &'static str {
        match self {
            Placing::Inside => "Fit inside, with a border",
            Placing::Fill => "Fill, cutting the edges off",
            Placing::Stretch => "Stretch to fit",
            Placing::Actual => "Actual size",
            Placing::Zoom => "Resize",
        }
    }

    /// Whether the picture can leave part of the page uncovered.
    pub(super) fn leaves_border(self) -> bool {
        matches!(self, Placing::Inside | Placing::Actual | Placing::Zoom)
    }
}

/// Which colours the picture is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Colours {
    /// The picture's palette is left as it is, and the colours are mapped onto it.
    Keep,
    /// A palette found from the picture, as many colours as the machine allows.
    Best,
    /// A picture converted from another picture: its own palette, as the target keeps colours.
    Source,
    /// A palette loaded from a file (`Options::loaded`), as the target keeps colours.
    Loaded,
    /// The picture made grey, and the best greys for it found as Best finds colours (black and white for one
    /// bitplane). A machine that picks from a set uses its greys, and with `Options::tints` its nearly grey colours.
    Grey,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Options {
    pub(super) placing: Placing,
    pub(super) dither: Dither,
    /// How strong the dither is, 0 to 1.
    pub(super) strength: f32,
    pub(super) colours: Colours,
    /// The palette index of the border.
    pub(super) border: u8,
    /// With a new palette, the colours the picture's other layers use stay as they are.
    pub(super) keep_others: bool,
    /// The current layer is replaced, rather than a new one made.
    pub(super) replace: bool,
    /// How wide a pixel of the picture is, for a picture that came from a machine with pixels that aren't square.
    pub(super) source_aspect: f32,
    /// The picture's own palette, when it came from a picture that has one.
    /// A palette loaded from a file, by its file's name, for `Colours::Loaded`.
    pub(super) loaded: Option<(String, Vec<Rgb>)>,
    pub(super) source_palette: Option<Vec<Rgb>>,
    /// Which part of the picture the page shows when the picture is bigger than it (Fill, Actual size), across and
    /// down: 0 its left or top, 0.5 its middle, 1 its right or bottom. Moved with the preview's scroll bars.
    pub(super) anchor: [f32; 2],
    /// For Resize: how many times its own size the picture is made, 1 for its actual size.
    pub(super) zoom: f32,
    /// For Actual size and Resize: the picture keeps its shape where the source's pixels and the machine's are
    /// different shapes (its rows one for one, its width made to fit). Off, its pixels go one for one.
    pub(super) keep_shape: bool,
    /// For Greyscale on a machine that picks from a set: its nearly grey colours (creams, browns) may be used too.
    pub(super) tints: bool,
    /// The picture made ready before its colours are matched: how colourful (1 as it is, more for stronger colours,
    /// 0 for grey), how much contrast (1 as it is), and how many levels each of red, green and blue is cut to (0 for
    /// all of them). Fewer, stronger colours leave less for the dither to do, so an 8-bit picture is less messy.
    pub(super) adjust: Adjust,
    /// For a Spectrum picture: whether the cells may use BRIGHT.
    pub(super) bright: crate::retro_convert::Bright,
    /// For C64 multicolour: the background colour every cell shares, or `None` to find the best.
    pub(super) background: Option<u8>,
}

impl Options {
    /// The choices to start with for this picture.
    pub(super) fn for_page(page: &Page) -> Options {
        let border = if usize::from(page.background) < page.palette.len() { page.background } else { 0 };
        Options { placing: Placing::Inside, dither: Dither::FloydSteinberg, strength: 0.8, colours: Colours::Keep, border, keep_others: page.layers.len() > 1, replace: false, source_aspect: 1.0, source_palette: None, loaded: None, anchor: [0.5, 0.5], zoom: 1.0, keep_shape: true, tints: true, adjust: Adjust::NONE, bright: crate::retro_convert::Bright::Choose, background: None }
    }
}

/// What a conversion makes.
pub(super) struct Converted {
    pub(super) layer: Layer,
    /// The whole palette the picture now has, when it was changed.
    pub(super) palette: Option<Palette>,
    /// For C64 multicolour: the background colour the cells share, when the conversion chose it.
    pub(super) background: Option<u8>,
}

impl Converted {
    /// The page's colours for each pixel, for showing.
    pub(super) fn shown(&self, page: &Page) -> Vec<Rgb> {
        let palette = self.palette.as_ref().unwrap_or(&page.palette);
        match &self.layer.surface {
            Surface::Indexed(v) => v.iter().map(|&i| palette.get(i)).collect(),
            Surface::Rgb(v) => v.clone(),
        }
    }
}

/// Whether Paint offers to load this file into a picture: the pictures it opens, and GIFs. An OpenRaster file is
/// layers of its own, so it is never one.
pub(super) fn is_importable(name: &str) -> bool {
    let lower = name.to_lowercase();
    !lower.ends_with(".ora") && (crate::paint::files::is_paint_name(&lower) || lower.ends_with(".gif"))
}

/// A picture's pixels from a file: any picture Limoniter reads, or failing that one of Paint's own.
pub(super) fn read_source(name: &str, bytes: Vec<u8>) -> Result<Image, String> {
    match quantise::read_picture(name, &bytes) {
        Ok(image) if image.width > 0 && image.height > 0 => Ok(image),
        first => match crate::paint::files::load(name, bytes) {
            Ok(page) => {
                let flat = page.flatten();
                let rgba = flat.rgb.iter().zip(&flat.alpha).flat_map(|(c, &a)| [c[0], c[1], c[2], a]).collect();
                Ok(Image { width: flat.width, height: flat.height, rgba })
            }
            Err(second) => Err(first.err().unwrap_or(second)),
        },
    }
}

/// Where a whole picture of `sw` by `sh` lands on a page `tw` by `th` of `aspect` pixels, keeping its shape: left, top,
/// width and height. It is worked out as `quantise::scale` does for its whole-picture fit, so the two agree.
fn whole_rect(sw: f32, sh: f32, tw: usize, th: usize, aspect: f32) -> [usize; 4] {
    let (shown_w, shown_h) = (tw as f32 * aspect, th as f32);
    let k = (shown_w / sw).min(shown_h / sh);
    let (w, h) = (((sw * k / aspect).round() as usize).clamp(1, tw), ((sh * k).round() as usize).clamp(1, th));
    [(tw - w) / 2, (th - h) / 2, w, h]
}

/// The picture at its own size in the middle of a page `tw` by `th`, cut off where it is bigger, and where it lies.
fn actual_size(image: &Image, tw: usize, th: usize, anchor: [f32; 2]) -> (Vec<[f32; 3]>, [usize; 4]) {
    let mut out = vec![[0.0f32; 3]; tw * th];
    // That share of the difference before it: none at the left or top, all of it at the right or bottom.
    let offset = |page: usize, picture: usize, at: f32| ((page as f32 - picture as f32) * at.clamp(0.0, 1.0)).floor() as i64;
    let (ox, oy) = (offset(tw, image.width, anchor[0]), offset(th, image.height, anchor[1]));
    for y in 0..th {
        for x in 0..tw {
            let (sx, sy) = (x as i64 - ox, y as i64 - oy);
            if sx < 0 || sy < 0 || sx >= image.width as i64 || sy >= image.height as i64 {
                continue;
            }
            let p = &image.rgba[(sy as usize * image.width + sx as usize) * 4..][..4];
            let alpha = f32::from(p[3]) / 255.0;
            out[y * tw + x] = std::array::from_fn(|c| quantise::srgb_of(quantise::linear_of(f32::from(p[c])) * alpha));
        }
    }
    let rect = [ox.max(0) as usize, oy.max(0) as usize, image.width.min(tw), image.height.min(th)];
    (out, rect)
}

/// How many page pixels a pixel of the picture (as `convert` has it) takes across and down, for Actual size and
/// Resize: the zoom, with the width made to fit the machine's pixel shape when the shape is kept.
fn placed_scale(page: &Page, o: &Options) -> [f32; 2] {
    let z = if o.placing == Placing::Zoom { o.zoom.clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end()) } else { 1.0 };
    if o.keep_shape { [z / page.aspect.max(0.01), z] } else { [z, z] }
}

/// The picture's size on the page, in page pixels, for Actual size and Resize.
fn placed_size(page: &Page, image: &Image, o: &Options) -> [f32; 2] {
    let k = placed_scale(page, o);
    let width = if o.keep_shape { (image.width as f32 * o.source_aspect).round().max(1.0) } else { image.width.max(1) as f32 };
    [(width * k[0]).round().max(1.0), (image.height.max(1) as f32 * k[1]).round().max(1.0)]
}

/// Whether the machine's pixels or the source's aren't square, so that keeping the picture's shape means something.
pub(super) fn shapes_differ(page: &Page, o: &Options) -> bool {
    (page.aspect - 1.0).abs() > 0.005 || (o.source_aspect - 1.0).abs() > 0.005
}

/// The picture at `scale` times its own size (across, down), placed on a page `tw` by `th` as Actual size places it
/// (`anchor` says how far across and down it sits), and where it lies. Only the part of it that lands on the page is
/// scaled, so a big picture zoomed in doesn't make a huge one first.
fn zoomed(image: &Image, tw: usize, th: usize, scale: [f32; 2], anchor: [f32; 2]) -> (Vec<[f32; 3]>, [usize; 4]) {
    if scale.iter().all(|k| (k - 1.0).abs() < 0.001) || image.width == 0 || image.height == 0 {
        return actual_size(image, tw, th, anchor);
    }
    let mut out = vec![[0.0f32; 3]; tw * th];
    let (zw, zh) = ((image.width as f32 * scale[0]).round().max(1.0), (image.height as f32 * scale[1]).round().max(1.0));
    let offset = |page: usize, picture: f32, at: f32| ((page as f32 - picture) * at.clamp(0.0, 1.0)).floor();
    let (ox, oy) = (offset(tw, zw, anchor[0]), offset(th, zh, anchor[1]));
    // Page pixels to a picture pixel, across and down (nearly `zoom`, but exactly what the rounded size makes).
    let k = [zw / image.width as f32, zh / image.height as f32];
    // The picture's pixels that land on the page, with a few more round them for the filter to reach.
    const PAD: f32 = 4.0;
    let from = |o: f32, k: f32, size: usize| (((-o / k).floor() - PAD).max(0.0) as usize).min(size);
    let to = |o: f32, k: f32, page: usize, size: usize| ((((page as f32 - o) / k).ceil() + PAD).max(0.0) as usize).min(size);
    let (x0, y0) = (from(ox, k[0], image.width), from(oy, k[1], image.height));
    let (x1, y1) = (to(ox, k[0], tw, image.width), to(oy, k[1], th, image.height));
    let rect_of = |o: f32, size: f32, page: usize| {
        let start = o.max(0.0).min(page as f32);
        let end = (o + size).max(0.0).min(page as f32);
        (start as usize, (end - start).max(0.0) as usize)
    };
    let ((rx, rw), (ry, rh)) = (rect_of(ox, zw, tw), rect_of(oy, zh, th));
    if x1 <= x0 || y1 <= y0 || rw == 0 || rh == 0 {
        return (out, [0, 0, 0, 0]);
    }
    let mut part = Image { width: x1 - x0, height: y1 - y0, rgba: Vec::with_capacity((x1 - x0) * (y1 - y0) * 4) };
    for y in y0..y1 {
        part.rgba.extend_from_slice(&image.rgba[(y * image.width + x0) * 4..(y * image.width + x1) * 4]);
    }
    let (pw, ph) = (((part.width as f32 * k[0]).round() as usize).max(1), ((part.height as f32 * k[1]).round() as usize).max(1));
    let scaled = quantise::scale(&part, pw, ph, 1.0, quantise::Fit::Stretch, Filter::Lanczos);
    // Where the part's top left corner falls on the page.
    let (px, py) = ((ox + x0 as f32 * k[0]).round() as i64, (oy + y0 as f32 * k[1]).round() as i64);
    for y in ry..ry + rh {
        let sy = y as i64 - py;
        if sy < 0 || sy >= ph as i64 {
            continue;
        }
        for x in rx..rx + rw {
            let sx = x as i64 - px;
            if sx >= 0 && sx < pw as i64 {
                out[y * tw + x] = scaled[sy as usize * pw + sx as usize];
            }
        }
    }
    (out, [rx, ry, rw, rh])
}

/// The colours of the picture's other layers (or of all of them, when none is to be replaced) that the machine's
/// palette must keep, as palette places.
fn used_elsewhere(page: &Page, replace: bool) -> Vec<bool> {
    let mut used = vec![false; page.palette.len()];
    for (i, layer) in page.layers.iter().enumerate() {
        if replace && i == page.current {
            continue;
        }
        if let Surface::Indexed(v) = &layer.surface {
            for (&c, &m) in v.iter().zip(&layer.mask) {
                if m > 0
                    && let Some(u) = used.get_mut(usize::from(c))
                {
                    *u = true;
                }
            }
        }
    }
    used
}

/// A palette for the pixels covered: the page's palette with the colours the picture needs in the places that are free.
/// What the machine can't change (locked colours, the border, the colours of other layers if asked) stays.
/// The colours of a machine's set that Greyscale may use: its greys, and with `tints` its colours with little colour
/// in them, such as cream and brown.
pub(super) fn grey_pool(pool: &[Rgb], tints: bool) -> Vec<Rgb> {
    // How much colour (Oklab chroma) a colour may have and still pass for a tinted grey.
    const NEARLY_GREY: f32 = 0.1;
    pool.iter()
        .copied()
        .filter(|c| {
            let lab = quantise::oklab(quantise::as_f32(*c));
            c[0] == c[1] && c[1] == c[2] || tints && lab[1].hypot(lab[2]) < NEARLY_GREY
        })
        .collect()
}

/// Whether the machine picks from a set that has colours that are nearly grey but not grey, so that the choice of
/// using them means something.
pub(super) fn has_tints(page: &Page) -> bool {
    grey_pool(&page.palette.pool, true).len() > grey_pool(&page.palette.pool, false).len()
}

/// What is done to the picture before its colours are matched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Adjust {
    pub(super) saturation: f32,
    pub(super) contrast: f32,
    pub(super) posterize: u8,
}

impl Adjust {
    pub(super) const NONE: Adjust = Adjust { saturation: 1.0, contrast: 1.0, posterize: 0 };
    pub(super) const SATURATION: std::ops::RangeInclusive<f32> = 0.0..=3.0;
    pub(super) const CONTRAST: std::ops::RangeInclusive<f32> = 0.5..=2.0;
    pub(super) const POSTERIZE: std::ops::RangeInclusive<u8> = 2..=16;

    pub(super) fn is_none(&self) -> bool {
        (self.saturation - 1.0).abs() < 0.005 && (self.contrast - 1.0).abs() < 0.005 && self.posterize == 0
    }

    /// The pixels (sRGB levels 0 to 255) with the saturation, contrast and posterizing applied, in that order.
    pub(super) fn apply(&self, pixels: &mut [[f32; 3]]) {
        if self.is_none() {
            return;
        }
        let (s, c) = (self.saturation.clamp(*Self::SATURATION.start(), *Self::SATURATION.end()), self.contrast.clamp(*Self::CONTRAST.start(), *Self::CONTRAST.end()));
        let levels = (self.posterize >= 2).then(|| f32::from(self.posterize.min(*Self::POSTERIZE.end())) - 1.0);
        for p in pixels {
            if (s - 1.0).abs() >= 0.005 {
                // Further from (or nearer to) its own grey, in linear light so that the brightness stays.
                let lin = p.map(quantise::linear_of);
                let y = 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
                *p = lin.map(|v| quantise::srgb_of((y + (v - y) * s).clamp(0.0, 1.0)));
            }
            if (c - 1.0).abs() >= 0.005 {
                *p = p.map(|v| ((v - 127.5) * c + 127.5).clamp(0.0, 255.0));
            }
            if let Some(n) = levels {
                *p = p.map(|v| (v.clamp(0.0, 255.0) / 255.0 * n).round() / n * 255.0);
            }
        }
    }
}

/// The pixels made grey by how bright they are (in linear light, as the eye weighs red, green and blue).
fn greyed(pixels: &mut [[f32; 3]]) {
    for p in pixels {
        let y = 0.2126 * quantise::linear_of(p[0]) + 0.7152 * quantise::linear_of(p[1]) + 0.0722 * quantise::linear_of(p[2]);
        *p = [quantise::srgb_of(y); 3];
    }
}

fn best_palette(page: &Page, pixels: &[[f32; 3]], o: &Options) -> Palette {
    let p = &page.palette;
    let base = if p.half_bright { p.len() / 2 } else { p.len() };
    let others = if o.keep_others { used_elsewhere(page, o.replace) } else { Vec::new() };
    let mut slots: Vec<Option<Rgb>> = (0..base)
        .map(|i| {
            let fixed = p.is_locked(i as u8) || (o.placing.leaves_border() && usize::from(o.border) == i) || others.get(i).copied().unwrap_or(false);
            fixed.then(|| p.get(i as u8))
        })
        .collect();
    if slots.iter().all(Option::is_some) {
        return p.clone();
    }
    // A palette with nothing to choose from has no colours to find.
    if pixels.is_empty() {
        slots.iter_mut().for_each(|s| *s = s.or(Some([0, 0, 0])));
    }
    let snap = |c: [f32; 3]| p.snapped(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
    let mut found = quantise::find_palette(pixels, &slots, &snap, if p.half_bright { Some(&palette::half) } else { None });
    // A machine choosing from a set of colours gets different ones, the best of the set for the picture.
    if !p.pool.is_empty() && !p.half_bright {
        let mut free: Vec<usize> = (0..base).filter(|&i| slots[i].is_none()).collect();
        // For Greyscale, only its greys (and nearly greys); places beyond those it has keep the machine's colours.
        let pool = if o.colours == Colours::Grey { grey_pool(&p.pool, o.tints) } else { p.pool.clone() };
        let mut distinct = pool.clone();
        distinct.sort();
        distinct.dedup();
        if o.colours == Colours::Grey && distinct.len() < free.len() {
            for &i in &free[distinct.len()..] {
                found[i] = p.get(i as u8);
            }
            free.truncate(distinct.len());
        }
        quantise::choose_from_pool(pixels, &mut found, &free, &pool);
    }
    let mut out = p.clone();
    for (i, c) in found.into_iter().enumerate().take(base) {
        out.set(i as u8, c);
    }
    out
}

/// Whether the source's own palette fits the page's palette places and the machine lets them be chosen.
/// Whether a loaded palette can be given to this page: one that keeps its own colours.
pub(super) fn loaded_palette_fits(page: &Page, o: &Options) -> bool {
    page.is_indexed() && !page.format.fixed && o.loaded.as_ref().is_some_and(|(_, p)| !p.is_empty())
}

/// The colours in a palette file: GIMP (`.gpl`), Lospec's `.hex`, Adobe's `.ase` and `.aco`, JASC and Microsoft RIFF (`.pal`), Photoshop (`.act`), an IFF
/// picture's CMAP, raw RGB, and the assembler, C and copper-list forms the bitplane converter reads.
pub(super) fn read_palette_file(bytes: &[u8]) -> Option<Vec<Rgb>> {
    read_palette_loaded(bytes).map(|l| l.colours)
}

/// A palette file with the names, groups and notes its format has (see `paint::palette_formats`).
pub(super) fn read_palette_loaded(bytes: &[u8]) -> Option<crate::paint::palette_formats::Loaded> {
    if let Some(loaded) = crate::paint::palette_formats::read(bytes) {
        return Some(loaded);
    }
    read_older_palette(bytes).map(crate::paint::palette_formats::Loaded::plain)
}

fn read_older_palette(bytes: &[u8]) -> Option<Vec<Rgb>> {
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"PAL " {
        let mut at = 12;
        while at + 8 <= bytes.len() {
            let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
            let body = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
            if &bytes[at..at + 4] == b"data" && body.len() >= 4 {
                let count = usize::from(u16::from_le_bytes([body[2], body[3]]));
                return Some(body[4..].as_chunks::<4>().0.iter().take(count).map(|c| [c[0], c[1], c[2]]).collect()).filter(|p: &Vec<Rgb>| !p.is_empty());
            }
            at += 8 + size + (size & 1);
        }
        return None;
    }
    // Photoshop's with its count after the 256 colours (0 or more than 256 meaning all of them).
    if bytes.len() == 772 {
        let count = usize::from(u16::from_be_bytes([bytes[768], bytes[769]]));
        let count = if count == 0 || count > 256 { 256 } else { count };
        return Some(bytes[..768].as_chunks::<3>().0.iter().take(count).copied().collect());
    }
    crate::amiga_planar::read_palette(bytes).filter(|p| !p.is_empty())
}

/// Puts a loaded palette's colours into a picture's palette from the first place, as the machine keeps them, as many
/// as it has places for (the first half, for Extra Halfbrite). Says how many were used.
pub(super) fn apply_palette(palette: &mut crate::paint::palette::Palette, colours: &[Rgb]) -> usize {
    let base = if palette.half_bright { palette.len() / 2 } else { palette.len() };
    let used = colours.len().min(base);
    for (i, c) in colours.iter().take(used).enumerate() {
        let snapped = palette.snapped(*c);
        palette.set(i as u8, snapped);
    }
    used
}

/// Greys from black to white for a palette's places, as the machine keeps them: evenly spaced, or for a machine that
/// picks from a set, the set's own greys (fewer when it has fewer, so the rest of the places stay as they are).
pub(super) fn grey_ramp(palette: &crate::paint::palette::Palette) -> Vec<Rgb> {
    let base = if palette.half_bright { palette.len() / 2 } else { palette.len() };
    if base == 0 {
        return Vec::new();
    }
    if !palette.pool.is_empty() {
        let mut greys: Vec<Rgb> = palette.pool.iter().copied().filter(|c| c[0] == c[1] && c[1] == c[2]).collect();
        greys.sort();
        greys.dedup();
        if greys.len() <= base {
            return greys;
        }
        // More greys than places: evenly through them, black and white at the ends.
        return (0..base).map(|i| greys[if base == 1 { 0 } else { i * (greys.len() - 1) / (base - 1) }]).collect();
    }
    let mut ramp: Vec<Rgb> = (0..base).map(|i| { let v = if base == 1 { 0 } else { (i * 255 / (base - 1)) as u8 }; palette.snapped([v, v, v]) }).collect();
    ramp.dedup();
    ramp
}

/// Whether the page can be given greys: an indexed picture whose machine lets its colours be chosen.
pub(super) fn grey_fits(page: &Page) -> bool {
    page.is_indexed() && !page.format.fixed && page.format.cells.is_none()
}

pub(super) fn source_palette_fits(page: &Page, o: &Options) -> bool {
    let base = if page.palette.half_bright { page.palette.len() / 2 } else { page.palette.len() };
    page.is_indexed() && !page.format.fixed && o.source_palette.as_ref().is_some_and(|p| !p.is_empty() && p.len() <= base)
}

/// How much more of the picture there is than the page shows, across and down, in square units of the page (a
/// page pixel is `page.aspect` wide and 1 tall): where Fill cuts it, or where at its actual size it's bigger than the
/// page. Nothing for the other ways of fitting, which show all of it.
pub(super) fn overflow(page: &Page, image: &Image, o: &Options) -> [f32; 2] {
    let (sw, sh) = ((image.width as f32 * o.source_aspect).round().max(1.0), image.height.max(1) as f32);
    let (pw, ph) = (page.width as f32 * page.aspect, page.height as f32);
    match o.placing {
        Placing::Fill => {
            let k = (pw / sw).max(ph / sh);
            [(sw * k - pw).max(0.0), (sh * k - ph).max(0.0)]
        }
        Placing::Actual => {
            let size = placed_size(page, image, o);
            [(size[0] - page.width as f32).max(0.0) * page.aspect, (size[1] - ph).max(0.0)]
        }
        // Bigger or smaller: either way the picture can be moved, over the page or about on it.
        Placing::Zoom => {
            let size = placed_size(page, image, o);
            [(size[0] - page.width as f32).abs() * page.aspect, (size[1] - ph).abs()]
        }
        _ => [0.0, 0.0],
    }
}

/// For Resize, which ways the picture is smaller than the page, so that moving it moves it about on the page rather
/// than the page over it.
pub(super) fn inside(page: &Page, image: &Image, o: &Options) -> [bool; 2] {
    if o.placing != Placing::Zoom {
        return [false, false];
    }
    let size = placed_size(page, image, o);
    [size[0] < page.width as f32, size[1] < page.height as f32]
}

/// Which ways the page can be moved over the picture: where there's at least a pixel more of it than shows.
pub(super) fn scrollable(page: &Page, image: &Image, o: &Options) -> [bool; 2] {
    overflow(page, image, o).map(|more| more >= 0.5)
}

/// The picture with its pixels made square, by how wide they were meant to look.
fn squared(image: &Image, aspect: f32) -> Image {
    if (aspect - 1.0).abs() < 0.005 || image.width == 0 || image.height == 0 {
        return image.clone();
    }
    let w = ((image.width as f32 * aspect).round() as usize).max(1);
    let rgb = quantise::scale(image, w, image.height, 1.0, quantise::Fit::Stretch, Filter::Lanczos);
    let mut rgba = Vec::with_capacity(w * image.height * 4);
    for y in 0..image.height {
        for x in 0..w {
            let sx = (x * image.width / w).min(image.width - 1);
            let alpha = image.rgba[(y * image.width + sx) * 4 + 3];
            let c = rgb[y * w + x];
            let a = f32::from(alpha) / 255.0;
            // `scale` leaves the colours weighted by their alpha, so they are undone for the new pixels.
            let back = |v: f32| if a > 0.0 { (v / a).round().clamp(0.0, 255.0) as u8 } else { 0 };
            rgba.extend_from_slice(&[back(c[0]), back(c[1]), back(c[2]), alpha]);
        }
    }
    Image { width: w, height: image.height, rgba }
}

/// The machines whose cells the existing converters know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CellMachine {
    Retro(crate::retro_convert::Mode),
    C64(crate::c64_gfx::Mode),
}

/// Which converter makes this page's pictures, if it is one of the cell machines with its own size.
pub(super) fn cell_machine(page: &Page) -> Option<CellMachine> {
    use crate::retro_convert::Mode as R;
    if page.format.kind == Kind::TrueColour || !page.format.fixed || page.format.cells.is_none() {
        return None;
    }
    let machine = match page.format.id {
        "zx-spectrum" => CellMachine::Retro(R::Spectrum),
        "zx-timex-hicolour" => CellMachine::Retro(R::Timex),
        "msx-screen2" => CellMachine::Retro(R::Msx2),
        "c64-hires" => CellMachine::C64(crate::c64_gfx::Mode::Hires),
        "c64-multicolour" => CellMachine::C64(crate::c64_gfx::Mode::Multicolour),
        _ => return None,
    };
    let size = match machine {
        CellMachine::Retro(m) => m.size(),
        CellMachine::C64(m) => (m.width(), 200),
    };
    (size == (page.width, page.height) && page.palette.len() == 16).then_some(machine)
}

/// Whether the page is converted with a background colour the converter may choose (C64 multicolour).
pub(super) fn has_background_choice(page: &Page) -> bool {
    cell_machine(page) == Some(CellMachine::C64(crate::c64_gfx::Mode::Multicolour))
}

/// The scaled pixels made into page indices by the machine's own converter, which picks each cell's colours from the
/// picture and dithers within them; and the background it used, for C64 multicolour.
fn convert_cells(page: &Page, machine: CellMachine, pixels: &[[f32; 3]], o: &Options) -> (Vec<u8>, Option<u8>) {
    let (w, h) = (page.width, page.height);
    match machine {
        CellMachine::Retro(mode) => {
            let settings = crate::retro_convert::Settings { mode, dither: o.dither, strength: o.strength, bright: o.bright, ..Default::default() };
            let screen = crate::retro_convert::convert_pixels(pixels, &settings);
            let rule = page.format.cells.unwrap_or(format::CellRule { width: 8, height: 8, max: 2, shared_bright: false, background: false, banks: None });
            let across = w / rule.width;
            let indices = (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let (ink, paper) = screen.cells[(y / rule.height) * across + x / rule.width];
                    if screen.values[i] == 1 { ink } else { paper }
                })
                .collect();
            (indices, None)
        }
        CellMachine::C64(mode) => {
            // Other layers have their cells' background already: it stays.
            let background = if mode.multicolour() && page.layers.len() > 1 { Some(page.background) } else { o.background };
            let settings = crate::c64_gfx::Settings { mode, palette: crate::c64_gfx::Palette::Pepto, dither: o.dither, strength: o.strength, background, ..Default::default() };
            let bitmap = crate::c64_gfx::convert_pixels(pixels, &settings);
            let full = bitmap.indices();
            let step = if mode.multicolour() { 2 } else { 1 };
            let indices = (0..w * h).map(|i| full[(i / w) * 320 + (i % w) * step]).collect();
            (indices, mode.multicolour().then_some(bitmap.background))
        }
    }
}

/// For a machine with palette banks, when the best colours are wanted: the banks found from the picture's tiles and
/// each tile dithered within its bank (see `paint::banks`), then held to the rule. Other choices of colours are
/// converted as usual and then held to the rule.
fn convert_banked(page: &Page, pixels: &mut [[f32; 3]], covered: &dyn Fn(usize) -> bool, o: &Options) -> Option<crate::paint::banks::Banked> {
    let rule = page.format.cells.filter(|r| r.banks.is_some() && page.format.kind == Kind::Indexed)?;
    if o.colours != Colours::Best || page.format.fixed {
        return None;
    }
    let (w, h) = (page.width, page.height);
    let border = o.border.min(page.palette.len().saturating_sub(1) as u8);
    let edge = page.palette.get(border).map(f32::from);
    for (i, p) in pixels.iter_mut().enumerate() {
        if !covered(i) {
            *p = edge;
        }
    }
    let others = if o.keep_others { used_elsewhere(page, o.replace) } else { Vec::new() };
    let keep: Vec<bool> = (0..page.palette.len()).map(|i| (o.placing.leaves_border() && usize::from(o.border) == i) || others.get(i).copied().unwrap_or(false)).collect();
    let mut made = crate::paint::banks::convert(pixels, (w, h), &rule, &page.palette, page.background, &keep, o.dither, o.strength);
    for (i, v) in made.indices.iter_mut().enumerate() {
        if !covered(i) {
            *v = border;
        }
    }
    let before = vec![page.background; w * h];
    format::enforce(&rule, Clash::Recolour, &made.palette, page.background, (w, h), &before, &mut made.indices, Rect::new(0, 0, w as i32, h as i32));
    Some(made)
}

/// The picture made into a layer of the page's size.
pub(super) fn convert(page: &Page, image: &Image, name: &str, o: &Options) -> Converted {
    let squared_image;
    // Pixel for pixel, the source's pixel shape is left as it is too.
    let one_for_one = !o.keep_shape && matches!(o.placing, Placing::Actual | Placing::Zoom);
    let image = if (o.source_aspect - 1.0).abs() < 0.005 || one_for_one {
        image
    } else {
        squared_image = squared(image, o.source_aspect);
        &squared_image
    };
    let (w, h) = (page.width, page.height);
    let (mut pixels, rect) = match o.placing {
        Placing::Inside => (quantise::scale(image, w, h, page.aspect, quantise::Fit::Whole, Filter::Lanczos), whole_rect(image.width as f32, image.height as f32, w, h, page.aspect)),
        Placing::Fill => (quantise::scale_at(image, w, h, page.aspect, quantise::Fit::Fill, Filter::Lanczos, o.anchor.map(|a| a.clamp(0.0, 1.0))), [0, 0, w, h]),
        Placing::Stretch => (quantise::scale(image, w, h, page.aspect, quantise::Fit::Stretch, Filter::Lanczos), [0, 0, w, h]),
        Placing::Actual | Placing::Zoom => zoomed(image, w, h, placed_scale(page, o), o.anchor),
    };
    o.adjust.apply(&mut pixels);
    // Greyscale: the picture is made grey first, so that its greys are found and dithered from its brightness.
    if o.colours == Colours::Grey && grey_fits(page) {
        greyed(&mut pixels);
    }
    let covered = |i: usize| {
        let (x, y) = (i % w, i / w);
        x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3]
    };
    let mut layer = Layer::transparent(w, h, page.is_indexed(), name);
    layer.mask.fill(255);
    let border = o.border.min(page.palette.len().saturating_sub(1) as u8);
    if !page.is_indexed() {
        // A picture of colours keeps the colours: nothing to find or dither.
        let edge = page.palette.get(border);
        let rgb = (0..w * h).map(|i| if covered(i) { pixels[i].map(|v| v.round().clamp(0.0, 255.0) as u8) } else { edge }).collect();
        layer.surface = Surface::Rgb(rgb);
        return Converted { layer, palette: None, background: None };
    }
    if let Some(machine) = cell_machine(page) {
        let edge = page.palette.get(border).map(f32::from);
        for (i, p) in pixels.iter_mut().enumerate() {
            if !covered(i) {
                *p = edge;
            }
        }
        let (indices, background) = convert_cells(page, machine, &pixels, o);
        layer.surface = Surface::Indexed(indices);
        layer.props = Props::named(name);
        return Converted { layer, palette: None, background };
    }
    if let Some(made) = convert_banked(page, &mut pixels, &covered, o) {
        layer.surface = Surface::Indexed(made.indices);
        layer.props = Props::named(name);
        return Converted { layer, palette: Some(made.palette).filter(|n| n != &page.palette), background: None };
    }
    let new_palette = match o.colours {
        Colours::Best if !page.format.fixed => {
            let inside: Vec<[f32; 3]> = (0..w * h).filter(|&i| covered(i)).map(|i| pixels[i]).collect();
            Some(best_palette(page, &inside, o))
        }
        Colours::Source if source_palette_fits(page, o) => {
            let mut p = page.palette.clone();
            for (i, c) in o.source_palette.iter().flatten().enumerate() {
                p.set(i as u8, p.snapped(*c));
            }
            Some(p)
        }
        Colours::Grey if grey_fits(page) => {
            let inside: Vec<[f32; 3]> = (0..w * h).filter(|&i| covered(i)).map(|i| pixels[i]).collect();
            Some(best_palette(page, &inside, o))
        }
        Colours::Loaded if loaded_palette_fits(page, o) => {
            let mut p = page.palette.clone();
            if let Some((_, colours)) = &o.loaded {
                apply_palette(&mut p, colours);
            }
            Some(p)
        }
        _ => None,
    };
    let palette = new_palette.as_ref().unwrap_or(&page.palette);
    // The border is the border's colour before the colours are chosen, so that dithering leaves it alone.
    let edge = palette.get(border).map(f32::from);
    for (i, p) in pixels.iter_mut().enumerate() {
        if !covered(i) {
            *p = edge;
        }
    }
    let mut indices = quantise::choose(&pixels, w, h, &palette.colours, o.dither, o.strength);
    for (i, v) in indices.iter_mut().enumerate() {
        if !covered(i) {
            *v = border;
        }
    }
    if let Some(rule) = page.format.cells.filter(|_| page.format.kind != Kind::TrueColour) {
        let before = vec![page.background; w * h];
        format::enforce(&rule, Clash::Recolour, palette, page.background, (w, h), &before, &mut indices, Rect::new(0, 0, w as i32, h as i32));
    }
    layer.surface = Surface::Indexed(indices);
    layer.props = Props::named(name);
    Converted { layer, palette: new_palette.filter(|n| n != &page.palette), background: None }
}

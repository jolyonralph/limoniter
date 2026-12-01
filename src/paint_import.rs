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
}

impl Placing {
    pub(super) const ALL: [Placing; 4] = [Placing::Inside, Placing::Fill, Placing::Stretch, Placing::Actual];

    pub(super) fn name(self) -> &'static str {
        match self {
            Placing::Inside => "Fit inside, with a border",
            Placing::Fill => "Fill, cutting the edges off",
            Placing::Stretch => "Stretch to fit",
            Placing::Actual => "Actual size",
        }
    }

    /// Whether the picture can leave part of the page uncovered.
    pub(super) fn leaves_border(self) -> bool {
        matches!(self, Placing::Inside | Placing::Actual)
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
    pub(super) source_palette: Option<Vec<Rgb>>,
    /// Which part of the picture the page shows when the picture is bigger than it (Fill, Actual size), across and
    /// down: 0 its left or top, 0.5 its middle, 1 its right or bottom. Moved with the preview's scroll bars.
    pub(super) anchor: [f32; 2],
}

impl Options {
    /// The choices to start with for this picture.
    pub(super) fn for_page(page: &Page) -> Options {
        let border = if usize::from(page.background) < page.palette.len() { page.background } else { 0 };
        Options { placing: Placing::Inside, dither: Dither::FloydSteinberg, strength: 0.8, colours: Colours::Keep, border, keep_others: page.layers.len() > 1, replace: false, source_aspect: 1.0, source_palette: None, anchor: [0.5, 0.5] }
    }
}

/// What a conversion makes.
pub(super) struct Converted {
    pub(super) layer: Layer,
    /// The whole palette the picture now has, when it was changed.
    pub(super) palette: Option<Palette>,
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
    let found = quantise::find_palette(pixels, &slots, &snap, if p.half_bright { Some(&palette::half) } else { None });
    let mut out = p.clone();
    for (i, c) in found.into_iter().enumerate().take(base) {
        out.set(i as u8, c);
    }
    out
}

/// Whether the source's own palette fits the page's palette places and the machine lets them be chosen.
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
        Placing::Actual => [(sw - page.width as f32).max(0.0) * page.aspect, (sh - ph).max(0.0)],
        _ => [0.0, 0.0],
    }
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

/// The picture made into a layer of the page's size.
pub(super) fn convert(page: &Page, image: &Image, name: &str, o: &Options) -> Converted {
    let squared_image;
    let image = if (o.source_aspect - 1.0).abs() < 0.005 {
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
        Placing::Actual => actual_size(image, w, h, o.anchor),
    };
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
        return Converted { layer, palette: None };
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
    Converted { layer, palette: new_palette.filter(|n| n != &page.palette) }
}

//! Crop, resize and canvas size: a picture made a new size, every layer and the machine's rules kept to. Nothing
//! here changes the page: each function works out a `WholeSnap` (what `Page::replace_whole` puts in as one undo
//! step), so a box can show it before it is applied.
//!
//! Layers are baked as they go: a layer's offset becomes nothing, its pixels moved to where they are on the page, and
//! what was off the page is lost. A picture with cells is made legal again (`format::enforce`, recolouring each cell),
//! and a HAM picture's values are worked out again from the new colours.

use super::flatten;
use super::format::{self, Clash, Kind};
use super::ham_encode;
use super::page::{Ink, Layer, Page, Rect, Surface, WholeSnap};
use super::palette::Rgb;
use crate::i18n::{tf, tr};
use crate::quantise::{self, Dither, Filter, Fit, Image};

/// How a picture's pixels are worked out when it is scaled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Pixels are picked, never blended: pixel art stays sharp and an indexed picture keeps its exact colours.
    Nearest,
    Bilinear,
    /// Photographs.
    Lanczos,
}

impl Method {
    pub const ALL: [Method; 3] = [Method::Nearest, Method::Bilinear, Method::Lanczos];

    pub fn name(self) -> &'static str {
        match self {
            Method::Nearest => "Nearest (pixel art)",
            Method::Bilinear => "Bilinear",
            Method::Lanczos => "Lanczos (photographs)",
        }
    }

    fn filter(self) -> Filter {
        match self {
            Method::Nearest => Filter::Nearest,
            Method::Bilinear => Filter::Bilinear,
            Method::Lanczos => Filter::Lanczos,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResizeOptions {
    pub method: Method,
    /// How an indexed picture is mapped back to its palette (not used by Nearest, which keeps the indexes).
    pub dither: Dither,
    pub strength: f32,
}

impl Default for ResizeOptions {
    fn default() -> Self {
        ResizeOptions { method: Method::Lanczos, dither: Dither::None, strength: 0.8 }
    }
}

/// Why the picture can't change size at all, if it can't.
pub fn refusal(page: &Page) -> Option<String> {
    if page.format.size_fixed {
        let (w, h) = (page.format.width, page.format.height);
        return Some(tf!("This machine's pictures are always {w} \u{D7} {h}, so the size can't be changed."));
    }
    if page.ham_values_mode() {
        return Some(tr("Go back to editing colours first: the HAM values can't be resized.").to_string());
    }
    None
}

/// The size the machine allows nearest to this one: kept to the format's steps of width and to its largest size.
pub fn fit_size(page: &Page, w: usize, h: usize) -> (usize, usize) {
    let step = page.format.step.max(1);
    let (most_w, most_h) = page.format.max_size;
    let across = ((w.max(1) + step / 2) / step * step).clamp(step, (most_w / step * step).max(step));
    (across, h.clamp(1, most_h.max(1)))
}

/// A note for a size that was changed to suit the machine.
pub fn size_note(page: &Page, asked: (usize, usize)) -> Option<String> {
    let got = fit_size(page, asked.0, asked.1);
    if got == (asked.0.max(1), asked.1.max(1)) {
        return None;
    }
    let (w, h) = got;
    let step = page.format.step.max(1);
    Some(if step > 1 { tf!("This machine's widths go in steps of {step}: the size will be {w} \u{D7} {h}.") } else { tf!("The most this machine allows is {w} \u{D7} {h}.") })
}

/// The picture's layers as they are on the page, each moved to `offset` (-`origin`) in a layer of `size`, with
/// the first layer's new area filled as asked.
fn translated(page: &Page, (nw, nh): (usize, usize), (ox, oy): (i32, i32), fill: Option<Ink>) -> Vec<Layer> {
    let (pw, ph) = (page.width as i32, page.height as i32);
    page.layers
        .iter()
        .enumerate()
        .map(|(at, l)| {
            let mut out = Layer::transparent(nw, nh, matches!(l.surface, Surface::Indexed(_)), &l.props.name);
            out.props = l.props.clone();
            out.props.offset = (0, 0);
            for ny in 0..nh {
                for nx in 0..nw {
                    let (px, py) = (nx as i32 + ox, ny as i32 + oy);
                    let to = ny * nw + nx;
                    let inside = px >= 0 && py >= 0 && px < pw && py < ph;
                    if inside {
                        let (lx, ly) = (px - l.props.offset.0, py - l.props.offset.1);
                        if lx >= 0 && ly >= 0 && lx < l.width as i32 && ly < l.height as i32 {
                            let from = ly as usize * l.width + lx as usize;
                            out.mask[to] = l.mask[from];
                            match (&l.surface, &mut out.surface) {
                                (Surface::Indexed(s), Surface::Indexed(d)) => d[to] = s[from],
                                (Surface::Rgb(s), Surface::Rgb(d)) => d[to] = s[from],
                                _ => {}
                            }
                        }
                    } else if at == 0 {
                        match (fill, &mut out.surface) {
                            (Some(Ink::Index(c)), Surface::Indexed(d)) => {
                                d[to] = c;
                                out.mask[to] = 255;
                            }
                            (Some(Ink::Rgb(c)), Surface::Rgb(d)) => {
                                d[to] = c;
                                out.mask[to] = 255;
                            }
                            _ => {}
                        }
                    }
                }
            }
            // The layer's mask moves with its pixels.
            out.grey = l.grey.as_ref().map(|g| {
                g.remapped(nw * nh, |to| {
                    let (lx, ly) = ((to % nw) as i32 + ox - l.props.offset.0, (to / nw) as i32 + oy - l.props.offset.1);
                    (lx >= 0 && ly >= 0 && (lx as usize) < l.width && (ly as usize) < l.height).then(|| ly as usize * l.width + lx as usize)
                })
            });
            out
        })
        .collect()
}

/// A page of the new size holding these layers, for seeing them and for the rules that look at what is seen.
fn shell(page: &Page, (w, h): (usize, usize), layers: Vec<Layer>) -> Page {
    let mut s = Page::new(format::Format { width: w, height: h, ..page.format.clone() });
    s.palette = page.palette.clone();
    s.background = page.background;
    s.aspect = page.aspect;
    s.layers = layers;
    s
}

/// The new layers made legal for the machine and put with what goes with them. `source` says where in the old
/// picture a new pixel came from, for the cells' FLASH.
fn finish(page: &Page, size: (usize, usize), mut layers: Vec<Layer>, source: &dyn Fn(usize, usize) -> Option<(usize, usize)>) -> WholeSnap {
    let (nw, nh) = size;
    let mut flash = Vec::new();
    let mut cell_attrs = Vec::new();
    let mut ham_values = None;
    if let Some(rule) = page.format.cells {
        if layers.iter().all(|l| matches!(l.surface, Surface::Indexed(_))) {
            let seen = shell(page, size, layers.clone());
            let flat = flatten::composite_all(&seen);
            let mut after = flat.index.clone();
            let before = vec![0u8; nw * nh];
            // Each cell is recoloured: what the picture was before has no cells like these to keep.
            let fixes = format::enforce(&rule, Clash::Recolour, &page.palette, page.background, size, &before, &mut after, Rect::new(0, 0, nw as i32, nh as i32));
            for (x, y, index) in fixes {
                let at = y as usize * nw + x as usize;
                if let Some(l) = layers.iter_mut().rev().find(|l| l.mask[at] > 0)
                    && let Surface::Indexed(v) = &mut l.surface
                {
                    v[at] = index;
                }
            }
        }
        let old_across = page.width.div_ceil(rule.width);
        let across = nw.div_ceil(rule.width);
        let rows = nh.div_ceil(rule.height);
        flash = (0..across * rows)
            .map(|i| {
                let (x, y) = ((i % across) * rule.width, (i / across) * rule.height);
                source(x, y).is_some_and(|(sx, sy)| page.flash.get((sy / rule.height) * old_across + sx / rule.width).copied().unwrap_or(false))
            })
            .collect();
        // A cell keeps its attributes only where it is still a whole cell, pixel for pixel, of the old picture (a crop
        // or canvas change by whole cells); elsewhere they are worked out from the pixels again.
        cell_attrs = (0..across * rows)
            .map(|i| {
                let (x, y) = ((i % across) * rule.width, (i / across) * rule.height);
                let (sx, sy) = source(x, y)?;
                let (x1, y1) = ((x + rule.width).min(nw) - 1, (y + rule.height).min(nh) - 1);
                let lined_up = sx % rule.width == 0 && sy % rule.height == 0 && source(x1, y1) == Some((sx + x1 - x, sy + y1 - y)) && x1 - x == (sx + rule.width).min(page.width) - 1 - sx && y1 - y == (sy + rule.height).min(page.height) - 1 - sy;
                if lined_up { page.cell_attrs.get((sy / rule.height) * old_across + sx / rule.width).copied().flatten() } else { None }
            })
            .collect();
    }
    if let Some(bits) = page.ham_bits() {
        let seen = shell(page, size, layers.clone());
        let rgb = flatten::composite_all(&seen).rgb;
        let mut values = vec![0u16; nw * nh];
        let options = if nw * nh <= 400_000 { ham_encode::Options::best() } else { ham_encode::Options::quick() };
        ham_encode::encode_rows(&rgb, nw, &page.palette.colours, bits, &mut values, 0..nh, &|_| 0, &options);
        ham_values = Some(values);
    }
    WholeSnap { width: nw, height: nh, layers, ham_values, flash, cell_attrs }
}

/// The part of the picture to keep when the picture's edges of this colour, or of nothing, are trimmed. None when
/// there is nothing but that.
pub fn trim_rect(page: &Page, background: Ink) -> Option<Rect> {
    let flat = flatten::composite_all(page);
    let (w, h) = (page.width, page.height);
    let empty = |i: usize| {
        flat.alpha[i] == 0
            || match background {
                Ink::Index(c) => flat.index.get(i) == Some(&c),
                Ink::Rgb(c) => flat.index.is_empty() && flat.rgb[i] == c,
            }
    };
    let mut r = Rect::empty();
    for y in 0..h {
        for x in 0..w {
            if !empty(y * w + x) {
                r = r.union(Rect::new(x as i32, y as i32, x as i32 + 1, y as i32 + 1));
            }
        }
    }
    (!r.is_empty()).then_some(r)
}

/// The picture cut to this rectangle of the page. The rectangle's width may be made up to a step the machine
/// has, the new area taking the fill.
pub fn crop(page: &Page, area: Rect, fill: Option<Ink>) -> Result<WholeSnap, String> {
    if let Some(why) = refusal(page) {
        return Err(why);
    }
    let area = area.intersect(page.rect());
    if area.is_empty() || area == page.rect() {
        return Err(tr("There is nothing to cut off.").to_string());
    }
    let size = fit_size(page, area.width() as usize, area.height() as usize);
    let layers = translated(page, size, (area.x0, area.y0), fill);
    let (ox, oy) = (area.x0 as usize, area.y0 as usize);
    Ok(finish(page, size, layers, &|x, y| (x + ox < page.width && y + oy < page.height).then_some((x + ox, y + oy))))
}

/// The page made this size, the picture staying where the anchor puts it (0, 1 or 2 across and down: left, middle,
/// right; top, middle, bottom). The new area takes the fill.
pub fn canvas(page: &Page, (w, h): (usize, usize), anchor: (u8, u8), fill: Option<Ink>) -> Result<WholeSnap, String> {
    if let Some(why) = refusal(page) {
        return Err(why);
    }
    let size = fit_size(page, w, h);
    if size == (page.width, page.height) {
        return Err(tr("The picture is that size already.").to_string());
    }
    let along = |new: usize, old: usize, at: u8| (new as i32 - old as i32) * i32::from(at.min(2)) / 2;
    let (dx, dy) = (along(size.0, page.width, anchor.0), along(size.1, page.height, anchor.1));
    let layers = translated(page, size, (-dx, -dy), fill);
    let moved = |x: usize, y: usize| {
        let (sx, sy) = (x as i32 - dx, y as i32 - dy);
        (sx >= 0 && sy >= 0 && (sx as usize) < page.width && (sy as usize) < page.height).then_some((sx as usize, sy as usize))
    };
    Ok(finish(page, size, layers, &moved))
}

/// Picks of an old length for each of a new one, the middle of each new pixel's place.
fn pick(old: usize, new: usize, i: usize) -> usize {
    (((i as f64 + 0.5) * old as f64 / new as f64) as usize).min(old - 1)
}

/// Colours and how much of each is there (0 to 1), scaled from `sw` by `sh` to `dw` by `dh`.
fn scaled(colours: &[[f32; 3]], alpha: &[u8], (sw, sh): (usize, usize), (dw, dh): (usize, usize), method: Method) -> (Vec<[f32; 3]>, Vec<u8>) {
    let image = |f: &dyn Fn(usize) -> [u8; 4]| Image { width: sw, height: sh, rgba: (0..sw * sh).flat_map(f).collect() };
    if method == Method::Nearest {
        let at = |x: usize, y: usize| pick(sh, dh, y) * sw + pick(sw, dw, x);
        let mut rgb = Vec::with_capacity(dw * dh);
        let mut mask = Vec::with_capacity(dw * dh);
        for y in 0..dh {
            for x in 0..dw {
                rgb.push(colours[at(x, y)]);
                mask.push(alpha[at(x, y)]);
            }
        }
        return (rgb, mask);
    }
    let level = |c: f32| c.round().clamp(0.0, 255.0) as u8;
    let solid = alpha.iter().all(|&a| a == 255);
    let src = image(&|i| [level(colours[i][0]), level(colours[i][1]), level(colours[i][2]), alpha[i]]);
    let got = quantise::scale(&src, dw, dh, 1.0, Fit::Stretch, method.filter());
    if solid {
        return (got, vec![255; dw * dh]);
    }
    // What is there at each new pixel: a white picture of the same cover scaled the same way.
    let white = image(&|i| [255, 255, 255, alpha[i]]);
    let cover = quantise::scale(&white, dw, dh, 1.0, Fit::Stretch, method.filter());
    let mut rgb = Vec::with_capacity(dw * dh);
    let mut mask = Vec::with_capacity(dw * dh);
    for (c, w) in got.iter().zip(&cover) {
        let a = quantise::linear_of(w[0]).clamp(0.0, 1.0);
        mask.push((a * 255.0).round() as u8);
        // The colours were scaled with their cover in them: out again.
        rgb.push(if a > 1e-4 { c.map(|v| quantise::srgb_of(quantise::linear_of(v) / a)) } else { [0.0; 3] });
    }
    (rgb, mask)
}

fn resampled(page: &Page, layer: &Layer, size: (usize, usize), o: &ResizeOptions) -> Layer {
    let from = (layer.width, layer.height);
    let mut out = Layer::transparent(size.0, size.1, matches!(layer.surface, Surface::Indexed(_)), &layer.props.name);
    out.props = layer.props.clone();
    match &layer.surface {
        Surface::Rgb(v) => {
            let colours: Vec<[f32; 3]> = v.iter().map(|c| c.map(f32::from)).collect();
            let (rgb, mask) = scaled(&colours, &layer.mask, from, size, o.method);
            out.surface = Surface::Rgb(rgb.iter().map(|c| c.map(|v| v.round().clamp(0.0, 255.0) as u8)).collect());
            out.mask = mask;
        }
        Surface::Indexed(v) if o.method == Method::Nearest => {
            let at = |x: usize, y: usize| pick(from.1, size.1, y) * from.0 + pick(from.0, size.0, x);
            out.surface = Surface::Indexed((0..size.0 * size.1).map(|i| v[at(i % size.0, i / size.0)]).collect());
            out.mask = (0..size.0 * size.1).map(|i| layer.mask[at(i % size.0, i / size.0)]).collect();
        }
        Surface::Indexed(v) => {
            let colours: Vec<[f32; 3]> = v.iter().map(|&i| page.palette.get(i).map(f32::from)).collect();
            let (rgb, mask) = scaled(&colours, &layer.mask, from, size, o.method);
            let palette: Vec<Rgb> = (0..page.palette.len()).map(|i| page.palette.get(i as u8)).collect();
            out.surface = Surface::Indexed(quantise::choose(&rgb, size.0, size.1, &palette, o.dither, o.strength));
            // An indexed layer's pixel is there or it isn't.
            out.mask = mask.iter().map(|&m| if m >= 128 { 255 } else { 0 }).collect();
        }
    }
    // The layer's mask is scaled the same way, as a grey picture.
    out.grey = layer.grey.as_ref().map(|g| {
        let greys: Vec<[f32; 3]> = g.grey.iter().map(|&v| [f32::from(v); 3]).collect();
        let (scaled_grey, _) = scaled(&greys, &vec![255; g.grey.len()], from, size, o.method);
        crate::paint::page::GreyMask { grey: scaled_grey.iter().map(|c| c[0].round().clamp(0.0, 255.0) as u8).collect(), on: g.on }
    });
    out
}

/// The picture made this size (kept to what the machine allows), every layer scaled, an indexed one mapped back
/// to the palette.
pub fn resize(page: &Page, (w, h): (usize, usize), o: &ResizeOptions) -> Result<WholeSnap, String> {
    if let Some(why) = refusal(page) {
        return Err(why);
    }
    let size = fit_size(page, w, h);
    let baked = translated(page, (page.width, page.height), (0, 0), None);
    let layers: Vec<Layer> = baked.iter().map(|l| resampled(page, l, size, o)).collect();
    let (pw, ph) = (page.width, page.height);
    Ok(finish(page, size, layers, &|x, y| Some((pick(pw, size.0, x), pick(ph, size.1, y)))))
}

/// What the picture would look like with this change: its colours, row by row.
pub fn preview(page: &Page, made: &WholeSnap) -> Vec<Rgb> {
    let mut s = shell(page, (made.width, made.height), made.layers.clone());
    if let (Some(h), Some(v)) = (&mut s.ham, &made.ham_values) {
        h.values = v.clone();
    }
    s.flatten().rgb
}

/// Whether the picture is one whose fixed colours are bytes of indexes: used to say which fill makes sense.
pub fn is_indexed(page: &Page) -> bool {
    matches!(page.format.kind, Kind::Indexed | Kind::HalfBright)
}

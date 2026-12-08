//! Putting another picture on a Limonite Paint page: any picture Limoniter reads is made into a brush in the page's
//! colours (its see-through parts kept see-through), sized as its own pixels, to fit inside a box or to fill one, and
//! handed to Free transform. The colours are found as `paint_import` finds them, so a machine's page gets the machine's
//! colours; keeping the picture makes it a layer (`Editor::begin_placed`).

use super::paint_import::{self, Options, Placing};
use crate::paint::brush::CBrush;
use crate::paint::page::{Ink, Page, Rect, Surface};
use crate::paint::raster::Pt;
use crate::quantise::{self, Filter, Fit, Image};

/// How big the picture is made on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fitting {
    /// Its own size (made smaller to fit the page when it is bigger than it).
    Own,
    /// All of it inside the box, keeping its shape.
    Inside,
    /// Filling the box, keeping its shape, the edges that don't fit cut off.
    Fill,
}

/// A picture ready to be held: the brush, and the page pixel its handle (its middle) sits on.
pub(super) struct Placed {
    pub(super) brush: CBrush,
    pub(super) at: Pt,
}

/// The most either side of a placed picture may be, in page pixels.
const MOST: f32 = 4096.0;

/// The picture as a brush for `page`. With a `within` box (a selection's) it is fitted to the box as `fitting` says;
/// without one it is put with its middle on `centre`. None for a picture with nothing in it.
pub(super) fn prepare(page: &Page, image: &Image, name: &str, fitting: Fitting, within: Option<Rect>, centre: Pt) -> Option<Placed> {
    if image.width == 0 || image.height == 0 || image.rgba.len() < image.width * image.height * 4 {
        return None;
    }
    let aspect = page.aspect.clamp(0.1, 10.0);
    // The picture's size in page pixels, which may be taller or wider than they are.
    let (dw, dh) = (image.width as f32 / aspect, image.height as f32);
    let (bw, bh) = match within {
        Some(r) if !r.is_empty() => (r.width() as f32, r.height() as f32),
        _ => (page.width as f32, page.height as f32),
    };
    let zoom = match (within.is_some(), fitting) {
        (true, Fitting::Inside) | (false, Fitting::Inside) => (bw / dw).min(bh / dh),
        (_, Fitting::Fill) => (bw / dw).max(bh / dh),
        (_, Fitting::Own) => (bw / dw).min(bh / dh).min(1.0),
    };
    let zoom = zoom.min(MOST / dw.max(dh)).max(1.0 / dw.max(dh));
    let (w, h) = (((dw * zoom).round() as usize).clamp(1, MOST as usize), ((dh * zoom).round() as usize).clamp(1, MOST as usize));

    // The page the picture is converted for: the same machine and colours, as big as the picture is made.
    let mut format = page.format.clone();
    (format.width, format.height) = (w.div_ceil(16) * 16, h.div_ceil(16) * 16);
    let mut work = Page::new(format);
    work.palette = page.palette.clone();
    work.aspect = page.aspect;
    work.background = page.background;
    let mut options = Options::for_page(&work);
    options.placing = Placing::Zoom;
    options.zoom = zoom;
    options.anchor = [0.0, 0.0];
    options.keep_shape = true;
    options.border = page.background.min(page.palette.len().saturating_sub(1) as u8);
    // The colours are made from the picture's own, with its see-through parts made solid: they are put back below.
    let solid = Image { width: image.width, height: image.height, rgba: image.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
    let made = paint_import::convert(&work, &solid, name, &options);
    let alpha = alpha_of(image, w, h);

    // The part of the picture that is kept: all of it, or the middle of it where it overflows the box.
    let (cw, ch) = if fitting == Fitting::Fill && within.is_some() { (w.min(bw as usize), h.min(bh as usize)) } else { (w, h) };
    let (cx, cy) = ((w - cw) / 2, (h - ch) / 2);
    let stride = work.width;
    let mut brush = CBrush::new(cw as i32, ch as i32, Ink::Index(0));
    for y in 0..ch {
        for x in 0..cw {
            let (sx, sy) = (x + cx, y + cy);
            let i = y * cw + x;
            brush.pix[i] = match &made.layer.surface {
                Surface::Indexed(v) => Ink::Index(v[sy * stride + sx]),
                Surface::Rgb(v) => Ink::Rgb(v[sy * stride + sx]),
            };
            brush.shape[i] = alpha[sy * w + sx] >= 128;
        }
    }
    if !brush.shape.iter().any(|&s| s) {
        return None;
    }
    let (hx, hy) = (brush.handle.0, brush.handle.1);
    let (left, top) = match within {
        Some(r) if !r.is_empty() => (r.x0 + (bw as i32 - cw as i32) / 2, r.y0 + (bh as i32 - ch as i32) / 2),
        _ => (centre.0 - cw as i32 / 2, centre.1 - ch as i32 / 2),
    };
    Some(Placed { brush, at: (left + hx, top + hy) })
}

/// The picture's see-through-ness at the size it is placed: 0 for clear, 255 for solid.
fn alpha_of(image: &Image, w: usize, h: usize) -> Vec<u8> {
    let alpha: Vec<u8> = image.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    if alpha.iter().all(|&a| a == 255) {
        return vec![255; w * h];
    }
    if (image.width, image.height) == (w, h) {
        return alpha;
    }
    let grey = Image { width: image.width, height: image.height, rgba: alpha.iter().flat_map(|&a| [a, a, a, 255]).collect() };
    quantise::scale(&grey, w, h, 1.0, Fit::Stretch, Filter::Lanczos).iter().map(|p| p[0].round().clamp(0.0, 255.0) as u8).collect()
}

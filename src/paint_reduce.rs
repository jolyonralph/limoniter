//! Picture, Reduce colours: the picture made to use fewer colours, by a number of colours or of bitplanes, with a
//! palette found for them (or the first of the present one kept) and dithering. The scaling-free part of
//! `paint_import`'s machinery: `quantise` finds the colours and gives each pixel its own.

use crate::paint::format::Kind;
use crate::paint::page::{Page, Surface};
use crate::paint::palette::{Palette, Rgb};
use crate::quantise::{self, Dither};

/// What the number to reduce to counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    Colours,
    Bitplanes,
}

/// Which colours the reduced picture has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choose {
    /// Found from the picture, for the machine's levels and pool.
    Best,
    /// The first ones of the present palette.
    First,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReduceOptions {
    pub(super) by: By,
    pub(super) colours: usize,
    pub(super) planes: u8,
    pub(super) dither: Dither,
    pub(super) strength: f32,
    pub(super) choose: Choose,
    /// All the layers (the picture as it is seen gives the colours) rather than the current layer alone.
    pub(super) whole: bool,
}

impl ReduceOptions {
    pub(super) fn for_page(page: &Page) -> ReduceOptions {
        let planes = page.plane_count().max(2) - 1;
        ReduceOptions { by: By::Colours, colours: (page.palette.len() / 2).max(2), planes, dither: Dither::FloydSteinberg, strength: 0.8, choose: Choose::Best, whole: true }
    }

    /// How many colours the picture is reduced to, for this page.
    pub(super) fn target(&self, page: &Page) -> usize {
        let most = page.palette.len().max(2);
        match self.by {
            By::Colours => self.colours,
            By::Bitplanes => 1usize << self.planes.min(8),
        }
        .clamp(2, most)
    }
}

/// Whether a picture can be reduced: its pixels are plain palette places, the palette can be changed, and there are
/// no cells to keep to.
pub(super) fn can_reduce(page: &Page) -> bool {
    page.format.kind == Kind::Indexed && !page.format.fixed && page.format.cells.is_none() && page.palette.len() > 2
}

/// The reduced picture: each changed layer's new pixels, and the new palette.
pub(super) struct Reduced {
    pub(super) surfaces: Vec<(usize, Surface)>,
    pub(super) palette: Palette,
}

pub(super) fn reduce(page: &Page, o: &ReduceOptions) -> Reduced {
    let n = o.target(page);
    let p = &page.palette;
    let layers: Vec<usize> = if o.whole { (0..page.layers.len()).collect() } else { vec![page.current] };
    // The colours the picture has, as seen (or of the layer alone).
    let samples: Vec<[f32; 3]> = if o.whole {
        let flat = page.flatten();
        flat.rgb.iter().zip(&flat.alpha).filter(|(_, a)| **a > 0).map(|(c, _)| c.map(f32::from)).collect()
    } else {
        let l = &page.layers[page.current];
        match &l.surface {
            Surface::Indexed(v) => v.iter().zip(&l.mask).filter(|(_, m)| **m > 0).map(|(&i, _)| p.get(i).map(f32::from)).collect(),
            Surface::Rgb(v) => v.iter().zip(&l.mask).filter(|(_, m)| **m > 0).map(|(c, _)| c.map(f32::from)).collect(),
        }
    };
    let mut palette = p.clone();
    if o.choose == Choose::Best && !samples.is_empty() {
        let slots: Vec<Option<Rgb>> = (0..n).map(|i| p.is_locked(i as u8).then(|| p.get(i as u8))).collect();
        let snap = |c: [f32; 3]| p.snapped(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
        for (i, c) in quantise::find_palette(&samples, &slots, &snap, None).into_iter().enumerate() {
            palette.set(i as u8, c);
        }
    }
    // With every layer remapped, the palette is cut to the colours kept, which is what lowers the depth. With one
    // layer alone, the others may still use places beyond them, so the palette keeps its length.
    if o.whole {
        palette.colours.truncate(n);
        palette.locked.truncate(n);
        palette.ranges.retain(|r| usize::from(r.high) < n);
        palette.transparent = palette.transparent.filter(|&t| usize::from(t) < n);
    }
    let colours = &palette.colours[..n];
    let surfaces = layers
        .into_iter()
        .map(|at| {
            let l = &page.layers[at];
            let Surface::Indexed(v) = &l.surface else { return (at, l.surface.clone()) };
            let pixels: Vec<[f32; 3]> = v.iter().map(|&i| p.get(i).map(f32::from)).collect();
            let mut out = quantise::choose(&pixels, l.width, l.height, colours, o.dither, o.strength);
            // Where the layer has nothing the pixel stays as it was (or the first colour if that is gone).
            for ((o, &old), &m) in out.iter_mut().zip(v).zip(&l.mask) {
                if m == 0 {
                    *o = if usize::from(old) < n { old } else { 0 };
                }
            }
            (at, Surface::Indexed(out))
        })
        .collect();
    Reduced { surfaces, palette }
}

// Increase colours: more palette places, the pixels untouched.

/// What the new palette places start as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NewColours {
    /// The colours a new picture of this many colours starts with, after those the picture has.
    Starting,
    /// The picture's own colours again, in order.
    Copies,
    Black,
}

/// The most colours a picture of this format can have.
pub(super) fn most_colours(page: &Page) -> usize {
    if page.format.max_planes > 0 { 1usize << page.format.max_planes.min(8) } else { page.format.palette.len().max(page.palette.len()) }.min(256)
}

/// Whether a picture can have more colours: a plain palette picture with room for more.
pub(super) fn can_increase(page: &Page) -> bool {
    page.format.kind == Kind::Indexed && !page.format.fixed && page.format.cells.is_none() && page.palette.len() < most_colours(page)
}

/// The palette with `n` colours, the new places filled as asked.
pub(super) fn increased(page: &Page, n: usize, fill: NewColours) -> Palette {
    let mut palette = page.palette.clone();
    let had = palette.len().max(1);
    let n = n.clamp(had, most_colours(page));
    let starting = crate::paint::palette::starting_colours(n);
    for i in had..n {
        let c = match fill {
            NewColours::Starting => starting.get(i).copied().unwrap_or([0, 0, 0]),
            NewColours::Copies => palette.colours[i % had],
            NewColours::Black => [0, 0, 0],
        };
        palette.colours.push(palette.snapped(c));
        palette.locked.push(false);
    }
    palette
}

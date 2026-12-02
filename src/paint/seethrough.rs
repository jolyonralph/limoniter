//! See-through pixels when a picture is saved. A picture can have places with nothing on them (a New picture that
//! starts clear, an eraser's work, a layer's gaps). Most files can't hold that, so saving asks what to do: flatten the
//! picture onto one colour of its palette, keep the places see-through where the file can, or save a sprite (the picture
//! with those places set to one index) with a one-bit mask beside it. This works out the picture and the mask to write;
//! the box that asks, and the writing, are `paint_seethrough_host`.

use super::files::{self, FileKind};
use super::flatten;
use super::page::{Layer, Page, Surface};
use super::palette::Rgb;

/// What to do with the see-through places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handling {
    /// Paint them one colour of the palette.
    Flatten,
    /// Leave them see-through, in a file that can say so.
    Keep,
    /// The picture with them set to an index, and a mask file beside it.
    Sprite,
}

/// The choice made for a picture, kept with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub handling: Handling,
    /// The palette colour the places are flattened onto.
    pub colour: u8,
    /// The index the sprite's see-through places take (normally 0).
    pub index: u8,
    /// The mask is set where the picture is clear rather than where it is solid, for machines that AND the opposite way.
    pub inverted: bool,
    /// An IFF picture keeps them with a transparent colour (the sprite index) rather than a mask plane.
    pub colour_key: bool,
}

impl Choice {
    /// The first choice offered: flatten onto the background colour, or keep them where the file can.
    pub fn first(kind: FileKind, background: u8) -> Choice {
        Choice { handling: if can_keep(kind) { Handling::Keep } else { Handling::Flatten }, colour: background, index: 0, inverted: false, colour_key: false }
    }
}

/// Whether a file of this kind can leave places see-through.
pub fn can_keep(kind: FileKind) -> bool {
    matches!(kind, FileKind::Png | FileKind::Webp | FileKind::Ico | FileKind::Iff | FileKind::Bmp | FileKind::OpenRaster)
}

/// Whether this kind asks the question at all: flat files do; OpenRaster keeps the layers and their gaps as they are.
pub fn asks(kind: FileKind) -> bool {
    kind != FileKind::OpenRaster
}

/// Which pixels are solid, as saving sees the picture: something on them, and not the palette's see-through colour.
pub fn solid(page: &Page) -> Vec<bool> {
    let flat = flatten::flatten(page);
    (0..page.width * page.height).map(|i| flat.alpha[i] >= 128 && !(page.palette.transparent.is_some() && flat.index.get(i).copied() == page.palette.transparent)).collect()
}

/// The one layer a flat file would hold, every pixel solid: the see-through ones take `fill` (a palette index; its
/// colour on a picture of colours), and partly clear ones are mixed with it.
fn one_layer(page: &Page, fill: u8) -> Page {
    let flat = flatten::flatten(page);
    let seen = solid(page);
    let n = page.width * page.height;
    let surface = if page.is_indexed() {
        Surface::Indexed((0..n).map(|i| if seen[i] { flat.index[i] } else { fill }).collect())
    } else {
        let under = page.palette.get(fill);
        Surface::Rgb(
            (0..n)
                .map(|i| {
                    let a = u32::from(flat.alpha[i]);
                    if !seen[i] && a < 128 {
                        return under;
                    }
                    let c = flat.rgb[i];
                    [0, 1, 2].map(|k| ((u32::from(c[k]) * a + u32::from(under[k]) * (255 - a) + 127) / 255) as u8)
                })
                .collect(),
        )
    };
    let mut out = page.clone();
    let mut layer = Layer::transparent(page.width, page.height, page.is_indexed(), "Background");
    layer.surface = surface;
    layer.mask.fill(255);
    out.layers = vec![layer];
    out.current = 0;
    out.palette.transparent = None;
    out.ham = None;
    out
}

/// What is to be written for a picture: the page for the main file, and the mask for a sprite.
pub struct Prepared {
    pub page: Page,
    /// Set where the picture is solid, for a sprite's mask file.
    pub mask: Option<Vec<bool>>,
}

/// The picture to save as this choice says, for a file of `kind`. A picture with nothing see-through is left as it is.
pub fn prepare(page: &Page, choice: &Choice, kind: FileKind) -> Prepared {
    let seen = solid(page);
    if seen.iter().all(|&s| s) && !page.layers.iter().any(|l| l.mask.contains(&0)) {
        return Prepared { page: page.clone(), mask: None };
    }
    let handling = if choice.handling == Handling::Keep && !can_keep(kind) { Handling::Flatten } else { choice.handling };
    match handling {
        Handling::Flatten => Prepared { page: one_layer(page, choice.colour), mask: None },
        Handling::Sprite => Prepared { page: one_layer(page, choice.index), mask: Some(seen) },
        Handling::Keep if kind == FileKind::Iff && choice.colour_key && page.is_indexed() => {
            // A transparent colour: the places take that index, and the header says it is see-through.
            let mut p = one_layer(page, choice.index);
            p.palette.transparent = Some(choice.index);
            Prepared { page: p, mask: None }
        }
        Handling::Keep => Prepared { page: page.clone(), mask: None },
    }
}

/// The mask as a picture of one bit: white where the picture is solid (black, when inverted).
fn mask_page(width: usize, height: usize, solid: &[bool], inverted: bool) -> Page {
    let mut f = super::format::Format::custom(width, height, 3);
    f.palette = vec![[0, 0, 0], [255, 255, 255]];
    let mut page = Page::new(f);
    page.palette = super::palette::Palette::new(vec![[0, 0, 0], [255, 255, 255]], 8);
    if let Surface::Indexed(v) = &mut page.layers[0].surface {
        for (i, s) in solid.iter().enumerate() {
            v[i] = u8::from(*s != inverted);
        }
    }
    page
}

/// A one-bit greyscale PNG of the mask.
pub fn mask_png(width: usize, height: usize, solid: &[bool], inverted: bool) -> Result<Vec<u8>, String> {
    let row = width.div_ceil(8);
    let mut data = vec![0u8; row * height];
    for y in 0..height {
        for x in 0..width {
            if solid[y * width + x] != inverted {
                data[y * row + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    files::encode_grey_bit(width, height, &data)
}

/// An IFF ILBM of one bitplane holding the mask.
pub fn mask_iff(width: usize, height: usize, solid: &[bool], inverted: bool) -> Result<Vec<u8>, String> {
    files::iff_bytes(&mask_page(width, height, solid, inverted), None)
}

/// The mask file's name beside the picture's: `name_mask.png` or `.iff`.
pub fn mask_name(stem: &str, kind: FileKind) -> String {
    let ending = if kind == FileKind::Iff { FileKind::Iff.extension() } else { FileKind::Png.extension() };
    stem.to_string() + "_mask." + ending
}

/// The mask file's bytes: an IFF beside an IFF, a PNG beside anything else.
pub fn mask_file(kind: FileKind, width: usize, height: usize, solid: &[bool], inverted: bool) -> Result<Vec<u8>, String> {
    if kind == FileKind::Iff { mask_iff(width, height, solid, inverted) } else { mask_png(width, height, solid, inverted) }
}

/// A PNG with the places see-through, as a paletted picture with a tRNS chunk when it can be (one index that no solid
/// pixel uses says "clear"), else as red, green, blue and alpha. None when the picture isn't one to write that way.
pub fn keep_png(page: &Page, preferred: u8) -> Option<Result<Vec<u8>, String>> {
    if !page.is_indexed() || page.ham_values_mode() || page.palette.len() > 256 || super::composite::is_composite(page) {
        return None;
    }
    let flat = flatten::flatten(page);
    let seen = solid(page);
    if flat.alpha.iter().zip(&seen).any(|(&a, &s)| s && a < 255) {
        return None;
    }
    let mut used = vec![false; page.palette.len().max(1)];
    for (i, &s) in seen.iter().enumerate() {
        if s && let Some(u) = used.get_mut(usize::from(flat.index[i])) {
            *u = true;
        }
    }
    let clear = [Some(preferred), page.palette.transparent].into_iter().flatten().find(|&i| used.get(usize::from(i)) == Some(&false)).or_else(|| used.iter().position(|u| !u).map(|i| i as u8))?;
    let index: Vec<u8> = (0..seen.len()).map(|i| if seen[i] { flat.index[i] } else { clear }).collect();
    let bits = files::bits_for(page.palette.len());
    let depth = match bits {
        1 => png::BitDepth::One,
        2 => png::BitDepth::Two,
        4 => png::BitDepth::Four,
        _ => png::BitDepth::Eight,
    };
    let colours: Vec<u8> = page.palette.colours.iter().flatten().copied().collect();
    let mut trns = vec![255u8; usize::from(clear) + 1];
    trns[usize::from(clear)] = 0;
    Some(files::encode_indexed(page.width, page.height, depth, &files::pack(page.width, page.height, bits, &index), colours, trns))
}

/// The colours of the picture as the box shows them: each pixel's colour and whether it is solid, for a preview.
pub fn preview(page: &Page) -> (Vec<Rgb>, Vec<bool>) {
    let flat = flatten::flatten(page);
    (flat.rgb.clone(), solid(page))
}

/// The mask packed into bytes, a row at a time, the first pixel in the top bit, each row rounded up to `pad` bytes.
pub fn mask_bytes(width: usize, height: usize, solid: &[bool], inverted: bool, pad: usize) -> Vec<u8> {
    let row = width.div_ceil(8).div_ceil(pad.max(1)) * pad.max(1);
    let mut data = vec![0u8; row * height];
    for y in 0..height {
        for x in 0..width {
            if solid[y * width + x] != inverted {
                data[y * row + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    data
}

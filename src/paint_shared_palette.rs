//! Picture, Shared palette: one palette found for two or more pictures together, so that they can sit on one screen or
//! share a machine's colours. The colours are found from all the pictures' pixels, each picture counting as much as its
//! weight says, held to what the machine's format allows; then each picture is remapped to them. `quantise` finds the
//! colours and gives each pixel its own; this decides which pixels count, which colours are fixed, and the palette files.

use crate::paint::format::{Format, Kind};
use crate::paint::page::{Page, Surface};
use crate::paint::palette::{Palette, Rgb};
use crate::quantise::{self, Dither, Fit, Filter, Image};

/// How many pixels a picture of weight 1 gives the search; a picture of weight 4 gives four times as many, however large
/// or small it is, so that a big picture doesn't drown a small one.
pub(super) const SAMPLES: usize = 12_000;

/// The most a picture's weight can be.
pub(super) const MOST_WEIGHT: u8 = 4;

/// Whether a format can take a shared palette: plain palette pictures whose colours the machine lets you choose.
pub(super) fn usable(f: &Format) -> bool {
    f.kind == Kind::Indexed && !f.fixed && f.cells.is_none() && most_colours(f) > 2
}

/// The most colours a picture of this format has.
pub(super) fn most_colours(f: &Format) -> usize {
    if f.max_planes > 0 { 1usize << f.max_planes.min(8) } else { f.palette.len() }.clamp(2, 256)
}

/// What the palette is made for.
#[derive(Clone, Debug)]
pub(super) struct Target {
    pub(super) format: Format,
    /// How many colours the palette has.
    pub(super) colours: usize,
    /// The colours that stay as they are, from the first place on.
    pub(super) fixed: Vec<Rgb>,
}

impl Target {
    #[cfg(test)]
    pub(super) fn new(format: Format) -> Target {
        let colours = most_colours(&format).clamp(2, 16);
        Target { format, colours, fixed: Vec::new() }
    }

    /// How many colours it holds: no more than the machine's, never fewer than the fixed ones leave room for.
    pub(super) fn count(&self) -> usize {
        self.colours.clamp(2, most_colours(&self.format))
    }

    /// An empty palette of the machine's kind: its levels and its list of colours, black everywhere.
    pub(super) fn blank(&self) -> Palette {
        let mut p = Palette::new(vec![[0, 0, 0]; self.count()], self.format.depth);
        p.pool = self.format.pool.clone();
        p
    }
}

/// The pictures' pixels that count: up to `SAMPLES * weight` of them, evenly spread over the picture (and repeated, when
/// it has fewer), leaving out what is see-through.
pub(super) fn sample(image: &Image, weight: u8) -> Vec<[f32; 3]> {
    let seen: Vec<usize> = (0..image.width * image.height).filter(|&i| image.rgba[i * 4 + 3] >= 128).collect();
    if seen.is_empty() {
        return Vec::new();
    }
    let n = SAMPLES * usize::from(weight.clamp(1, MOST_WEIGHT));
    (0..n)
        .map(|k| {
            let i = seen[k * seen.len() / n];
            [0, 1, 2].map(|c| f32::from(image.rgba[i * 4 + c]))
        })
        .collect()
}

/// The shared palette for these pictures (each with its weight): the fixed colours, then colours found from all of them.
pub(super) fn make(pictures: &[(&Image, u8)], target: &Target) -> Palette {
    let mut pixels = Vec::new();
    for (image, weight) in pictures {
        pixels.extend(sample(image, *weight));
    }
    let mut palette = target.blank();
    let n = palette.len();
    let fixed: Vec<Rgb> = target.fixed.iter().take(n).map(|&c| palette.snapped(c)).collect();
    let slots: Vec<Option<Rgb>> = (0..n).map(|i| fixed.get(i).copied()).collect();
    let found = if pixels.is_empty() || fixed.len() >= n {
        slots.iter().map(|s| s.unwrap_or([0, 0, 0])).collect()
    } else {
        let snap = |c: [f32; 3]| palette.snapped(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
        quantise::find_palette(&pixels, &slots, &snap, None)
    };
    for (i, c) in found.into_iter().enumerate().take(n) {
        palette.colours[i] = c;
    }
    palette
}

/// A picture converted to a palette, for showing.
pub(super) struct Preview {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) rgb: Vec<Rgb>,
    /// The average Oklab difference from the picture.
    pub(super) error: f32,
}

/// The picture remapped to the palette, shrunk to no more than `side` pixels across or down for speed.
pub(super) fn preview(image: &Image, palette: &Palette, dither: Dither, strength: f32, side: usize) -> Preview {
    let (mut w, mut h) = (image.width.max(1), image.height.max(1));
    if w.max(h) > side {
        let k = side as f32 / w.max(h) as f32;
        w = ((w as f32 * k).round() as usize).max(1);
        h = ((h as f32 * k).round() as usize).max(1);
    }
    let pixels = if (w, h) == (image.width, image.height) {
        (0..w * h).map(|i| [0, 1, 2].map(|c| f32::from(image.rgba[i * 4 + c]))).collect()
    } else {
        quantise::scale(image, w, h, 1.0, Fit::Stretch, Filter::Lanczos)
    };
    let indices = quantise::choose(&pixels, w, h, &palette.colours, dither, strength);
    let rgb: Vec<Rgb> = indices.iter().map(|&i| palette.get(i)).collect();
    let rgba: Vec<u8> = rgb.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    let error = quantise::average_error(&pixels, &rgba);
    Preview { width: w, height: h, rgb, error }
}

/// The picture's pixels as it is seen, for a palette to be found from.
pub(super) fn image_of(page: &Page) -> Image {
    let flat = page.flatten();
    let rgba = flat.rgb.iter().zip(&flat.alpha).flat_map(|(c, &a)| [c[0], c[1], c[2], a]).collect();
    Image { width: flat.width, height: flat.height, rgba }
}

/// Why the shared palette can't be applied to this picture, or None if it can.
pub(super) fn why_not(page: &Page, colours: usize) -> Option<String> {
    use crate::i18n::tr;
    if page.format.kind != Kind::Indexed || page.format.fixed || page.format.cells.is_some() {
        Some(tr("It is made of cells or colours the palette can't change").to_string())
    } else if colours > super::paint_reduce::most_colours(page) {
        Some(tr("It can't hold so many colours").to_string())
    } else {
        None
    }
}

/// A picture's palette and pixels once the shared palette is applied: the palette, and the new pixels of each layer.
pub(super) fn applied(page: &Page, shared: &Palette, dither: Dither, strength: f32) -> (Palette, Vec<(usize, Surface)>) {
    let n = shared.len();
    let mut palette = page.palette.clone();
    palette.colours.resize(n, [0, 0, 0]);
    palette.locked.resize(n, false);
    palette.ranges.retain(|r| usize::from(r.high) < n);
    palette.transparent = palette.transparent.filter(|&t| usize::from(t) < n);
    for (i, &c) in shared.colours.iter().enumerate() {
        palette.colours[i] = palette.snapped(c);
    }
    let old = &page.palette;
    let surfaces = page
        .layers
        .iter()
        .enumerate()
        .map(|(at, l)| {
            let Surface::Indexed(v) = &l.surface else { return (at, l.surface.clone()) };
            let pixels: Vec<[f32; 3]> = v.iter().map(|&i| old.get(i).map(f32::from)).collect();
            let mut out = quantise::choose(&pixels, l.width, l.height, &palette.colours, dither, strength);
            for ((o, &was), &m) in out.iter_mut().zip(v).zip(&l.mask) {
                if m == 0 {
                    *o = if usize::from(was) < n { was } else { 0 };
                }
            }
            (at, Surface::Indexed(out))
        })
        .collect();
    (palette, surfaces)
}

// ---- The palette in files ----

/// A GIMP palette (`.gpl`).
pub(super) fn gpl(name: &str, colours: &[Rgb]) -> String {
    crate::paint::palette_formats::gpl(name, colours, None, None)
}

/// A Paint Shop Pro palette (`.pal`, JASC).
pub(super) fn jasc(colours: &[Rgb]) -> String {
    let mut out = format!("JASC-PAL\r\n0100\r\n{}\r\n", colours.len());
    for c in colours {
        out.push_str(&format!("{} {} {}\r\n", c[0], c[1], c[2]));
    }
    out
}

/// A Photoshop colour table (`.act`): 256 colours of three bytes, then, when there are fewer, their count and the
/// see-through colour (none: 0xFFFF), each as a big-endian word.
pub(super) fn act(colours: &[Rgb]) -> Vec<u8> {
    let mut out = vec![0u8; 768];
    for (i, c) in colours.iter().take(256).enumerate() {
        out[i * 3..i * 3 + 3].copy_from_slice(c);
    }
    if colours.len() < 256 {
        out.extend((colours.len() as u16).to_be_bytes());
        out.extend(0xFFFFu16.to_be_bytes());
    }
    out
}

#[cfg(test)]
/// The colours in a `.gpl`, `.pal` or `.act` file's bytes.
pub(super) fn read_palette(bytes: &[u8]) -> Option<Vec<Rgb>> {
    if let Ok(text) = std::str::from_utf8(bytes)
        && (text.starts_with("GIMP Palette") || text.starts_with("JASC-PAL"))
    {
        let gimp = text.starts_with("GIMP");
        let mut lines = text.lines();
        let mut colours = Vec::new();
        if !gimp {
            // The header, the version and the count.
            lines.nth(2);
        }
        for line in lines {
            let numbers: Vec<u8> = line.split_whitespace().take(3).map_while(|n| n.parse().ok()).collect();
            if numbers.len() == 3 {
                colours.push([numbers[0], numbers[1], numbers[2]]);
            }
        }
        return Some(colours);
    }
    match bytes.len() {
        768 => Some(bytes.as_chunks::<3>().0.to_vec()),
        772 => {
            let n = usize::from(u16::from_be_bytes([bytes[768], bytes[769]])).min(256);
            Some(bytes.as_chunks::<3>().0[..n.min(256)].to_vec())
        }
        _ => None,
    }
}

/// How a machine wants its colours written in source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Words {
    /// `$0RGB`, four bits of each (the Amiga's original chips).
    Amiga12,
    /// Two words a colour: the high nibbles, then the low nibbles (AGA).
    Amiga24,
    /// `$00RRGGBB`, a longword each (AAA's own colour table).
    AmigaLong,
    /// `$0RGB` of three bits each (the Atari ST).
    AtariSt,
    /// Red, green and blue bytes.
    Bytes,
}

impl Words {
    pub(super) fn of(f: &Format) -> Words {
        match f.group {
            "Amiga AGA" => Words::Amiga24,
            "Amiga AAA" => Words::AmigaLong,
            "Amiga OCS/ECS" => Words::Amiga12,
            "Atari ST" if f.depth <= 3 => Words::AtariSt,
            _ => Words::Bytes,
        }
    }
}

/// The colours as assembler source, in the syntax of Limoniter's assembler.
pub(super) fn source(label: &str, colours: &[Rgb], words: Words) -> String {
    use std::fmt::Write;
    let label = quantise::identifier(label);
    let nib = |c: Rgb, shift: u32| (u16::from(c[0] >> shift & 15) << 8) | (u16::from(c[1] >> shift & 15) << 4) | u16::from(c[2] >> shift & 15);
    let mut out = String::new();
    let _ = writeln!(out, "; {}", crate::i18n::tf!("{} colours", colours.len()));
    let _ = writeln!(out, "{label}:");
    match words {
        Words::Amiga12 | Words::Amiga24 | Words::AtariSt => {
            let value = |c: Rgb| -> Vec<u16> {
                match words {
                    Words::Amiga12 => vec![nib(c, 4)],
                    Words::Amiga24 => vec![nib(c, 4), nib(c, 0)],
                    _ => vec![(u16::from(c[0] >> 5) << 8) | (u16::from(c[1] >> 5) << 4) | u16::from(c[2] >> 5)],
                }
            };
            let all: Vec<String> = colours.iter().flat_map(|&c| value(c)).map(|w| format!("${w:04x}")).collect();
            for line in all.chunks(8) {
                let _ = writeln!(out, "        dc.w    {}", line.join(","));
            }
        }
        Words::AmigaLong => {
            for line in colours.chunks(4) {
                let v: Vec<String> = line.iter().map(|c| format!("$00{:02x}{:02x}{:02x}", c[0], c[1], c[2])).collect();
                let _ = writeln!(out, "        dc.l    {}", v.join(","));
            }
        }
        Words::Bytes => {
            for line in colours.chunks(4) {
                let v: Vec<String> = line.iter().flat_map(|c| c.map(|b| format!("${b:02x}"))).collect();
                let _ = writeln!(out, "        dc.b    {}", v.join(","));
            }
        }
    }
    out
}

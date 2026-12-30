//! A better HAM encoder for Paint: look-ahead over the next few pixels, dithering that only pushes error right and
//! down, a base palette chosen for HAM, and the error measure for showing before and after.
//!
//! HAM values are `(control << bits) | data`, `bits` 4 for HAM6, 6 for HAM8 and 8 for AAA's HAM10. Control 0 takes the
//! base colour `data`; 1, 2 and 3 change the held colour's blue, red or green level to `data`. A row starts from base
//! colour 0.

use crate::quantise::{self, Dither};
use std::ops::Range;

type Rgb = [u8; 3];

#[derive(Clone, Debug)]
pub struct Options {
    /// How many pixels after this one are looked at when choosing it (0 = the nearest choice only).
    pub look_ahead: usize,
    pub dither: Dither,
    /// How much of the dither is used (0 to 1).
    pub strength: f32,
}

impl Options {
    /// For painting: nearest only, no dither.
    pub fn quick() -> Options {
        Options { look_ahead: 0, dither: Dither::None, strength: 0.0 }
    }

    /// For making a picture: look three pixels ahead, a light error diffusion.
    pub fn best() -> Options {
        Options { look_ahead: 3, dither: Dither::FloydSteinberg, strength: 0.5 }
    }
}

// Oklab of 8-bit colours with a table for the sRGB step.

fn linear_table() -> &'static [f32; 256] {
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|i| quantise::linear_of(i as f32)))
}

fn lab_of_linear([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn lab8(c: Rgb) -> [f32; 3] {
    let t = linear_table();
    lab_of_linear([t[c[0] as usize], t[c[1] as usize], t[c[2] as usize]])
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    quantise::distance(a, b)
}

/// The colours the first 2^bits palette entries stand for.
fn usable(palette: &[Rgb], bits: u32) -> Vec<Rgb> {
    (0..1usize << bits).map(|i| palette.get(i).copied().unwrap_or([0, 0, 0])).collect()
}

fn widen4(level: u8) -> u8 {
    (level << 4) | level
}

/// A gun's level after a pixel has changed it: HAM8 can only change the upper six bits, and HAM10 changes all eight.
pub fn changed(old: u8, data: u8, bits: u32) -> u8 {
    match bits {
        4 => widen4(data),
        8 => data,
        _ => (data << 2) | (old & 3),
    }
}

/// One pixel's value applied to the held colour, as the hardware does.
fn apply(held: Rgb, value: u16, base: &[Rgb], bits: u32) -> Rgb {
    let control = u32::from(value) >> bits;
    let data = (value & ((1 << bits) - 1)) as u8;
    let level = |old: u8| changed(old, data, bits);
    let mut c = held;
    match control {
        0 => c = base[data as usize],
        1 => c[2] = level(held[2]),
        2 => c[0] = level(held[0]),
        _ => c[1] = level(held[1]),
    }
    c
}

/// Decodes values to colours (exactly as the Amiga does), row-major.
pub fn decode(values: &[u16], width: usize, palette: &[Rgb], bits: u32) -> Vec<Rgb> {
    let base = usable(palette, bits);
    let mut out = Vec::with_capacity(values.len());
    for row in values.chunks(width.max(1)) {
        let mut held = base[0];
        for &v in row {
            held = apply(held, v, &base, bits);
            out.push(held);
        }
    }
    out
}

/// The mean error (Oklab distance) between a picture and its HAM values, for showing before/after.
pub fn error(rgb: &[Rgb], values: &[u16], width: usize, palette: &[Rgb], bits: u32) -> f32 {
    if rgb.is_empty() {
        return 0.0;
    }
    let shown = decode(values, width, palette, bits);
    let sum: f64 = rgb.iter().zip(&shown).map(|(&a, &b)| f64::from(dist(lab8(a), lab8(b)).sqrt())).sum();
    (sum / rgb.len() as f64) as f32
}

/// What a pixel could be: its value, the colour that gives, and the error against the target.
#[derive(Clone, Copy)]
struct Choice {
    err: f32,
    value: u16,
    colour: Rgb,
}

struct Coder {
    bits: u32,
    base: Vec<Rgb>,
    base_lab: Vec<[f32; 3]>,
}

impl Coder {
    /// The nearest and second nearest base colours to a target: (index, error).
    fn nearest_two(&self, lab: [f32; 3]) -> [(u8, f32); 2] {
        let mut best = [(0u8, f32::MAX), (0u8, f32::MAX)];
        for (i, &c) in self.base_lab.iter().enumerate() {
            let d = dist(c, lab);
            if d < best[0].1 {
                best[1] = best[0];
                best[0] = (i as u8, d);
            } else if d < best[1].1 {
                best[1] = (i as u8, d);
            }
        }
        best
    }

    fn base_choice(&self, i: u8, err: f32) -> Choice {
        Choice { err, value: u16::from(i), colour: self.base[i as usize] }
    }

    /// The modify of `channel` (0 red, 1 green, 2 blue) to data `data`.
    fn modify(&self, held: Rgb, channel: usize, data: u8, target: [f32; 3]) -> Choice {
        let control = [2u16, 3, 1][channel];
        let mut colour = held;
        colour[channel] = changed(held[channel], data, self.bits);
        let _ = target;
        Choice { err: 0.0, value: (control << self.bits) | u16::from(data), colour }
    }

    /// The data that brings a channel nearest the wanted level, as a real number (before rounding).
    fn wanted(&self, held: Rgb, channel: usize, want: f32) -> f32 {
        match self.bits {
            4 => want / 17.0,
            8 => want,
            _ => (want - f32::from(held[channel] & 3)) / 4.0,
        }
    }

    /// The best choice for a pixel by itself, given the held colour. `near` is the nearest base colour.
    fn greedy(&self, held: Rgb, rgb: [f32; 3], lab: [f32; 3], near: (u8, f32)) -> Choice {
        let mut best = self.base_choice(near.0, near.1);
        let top = ((1u32 << self.bits) - 1) as f32;
        for channel in [2usize, 0, 1] {
            let data = self.wanted(held, channel, rgb[channel]).round().clamp(0.0, top) as u8;
            let mut c = self.modify(held, channel, data, rgb);
            c.err = dist(lab8(c.colour), lab);
            if c.err < best.err {
                best = c;
            }
        }
        best
    }
}

/// A target colour from a (possibly dithered) work value, kept in the 0 to 255 range.
fn clamp_rgb(p: [f32; 3]) -> [f32; 3] {
    p.map(|v| v.clamp(0.0, 255.0))
}

/// Encodes `rgb` (row-major, `width` wide) to HAM values with `palette`'s first 2^bits colours. Rows in `rows` only,
/// each from `from_x[row]` (values left of it are taken from `values` as they are, and set the held colour there).
#[allow(clippy::too_many_arguments)]
pub fn encode_rows(rgb: &[Rgb], width: usize, palette: &[Rgb], bits: u32, values: &mut [u16], rows: Range<usize>, from_x: &dyn Fn(usize) -> usize, o: &Options) {
    if width == 0 {
        return;
    }
    let height = rgb.len() / width;
    let rows = rows.start..rows.end.min(height);
    if rows.is_empty() {
        return;
    }
    let base = usable(palette, bits);
    let coder = Coder { bits, base_lab: base.iter().map(|&c| lab8(c)).collect(), base };
    let diffusion = o.dither.is_diffusion() && o.strength > 0.0;
    let patterned = matches!(o.dither, Dither::Ordered | Dither::BlueNoise | Dither::VoidAndCluster) && o.strength > 0.0;
    let step = match bits {
        4 => 17.0,
        8 => 1.0,
        _ => 4.0,
    };
    let look = o.look_ahead;
    // Error diffusion works on a copy of the rows being done, pushing error to the right and down within them.
    let mut work: Vec<[f32; 3]> = if diffusion { rgb[rows.start * width..rows.end * width].iter().map(|&c| c.map(f32::from)).collect() } else { Vec::new() };
    let mut targets: Vec<[f32; 3]> = vec![[0.0; 3]; width];
    let mut labs: Vec<[f32; 3]> = vec![[0.0; 3]; width];
    let mut near: Vec<[(u8, f32); 2]> = vec![[(0, 0.0); 2]; width];
    for y in rows.clone() {
        let start = from_x(y);
        if start >= width {
            continue;
        }
        // The held colour at the start, from the values already there.
        let mut held = coder.base[0];
        for x in 0..start {
            held = apply(held, values[y * width + x], &coder.base, bits);
        }
        // Targets and their nearest base colours for the row (diffusion's are refreshed pixel by pixel).
        for x in start..width {
            let c = rgb[y * width + x];
            if diffusion {
                targets[x] = clamp_rgb(work[(y - rows.start) * width + x]);
                labs[x] = quantise::oklab(targets[x]);
            } else if patterned {
                let offset = (o.dither.threshold(x, y).unwrap_or(0.5) - 0.5) * step * o.strength * 2.0;
                targets[x] = clamp_rgb(c.map(|v| f32::from(v) + offset));
                labs[x] = quantise::oklab(targets[x]);
            } else {
                targets[x] = c.map(f32::from);
                labs[x] = lab8(c);
            }
        }
        let mut cache: Option<([f32; 3], [(u8, f32); 2])> = None;
        for x in start..width {
            if diffusion {
                // This pixel's target has all the error passed to it by now.
                targets[x] = clamp_rgb(work[(y - rows.start) * width + x]);
                labs[x] = quantise::oklab(targets[x]);
            }
            let nearest_at = |i: usize, cache: &mut Option<([f32; 3], [(u8, f32); 2])>| -> [(u8, f32); 2] {
                if let Some((l, n)) = cache
                    && *l == labs[i]
                {
                    return *n;
                }
                let n = coder.nearest_two(labs[i]);
                *cache = Some((labs[i], n));
                n
            };
            near[x] = nearest_at(x, &mut cache);
            let pick = if look == 0 {
                coder.greedy(held, targets[x], labs[x], near[x][0])
            } else {
                // The pixels ahead, with their nearest bases.
                let last = (x + look).min(width - 1);
                for (i, slot) in near.iter_mut().enumerate().take(last + 1).skip(x + 1) {
                    *slot = nearest_at(i, &mut cache);
                }
                // Candidates: the two nearest base colours, and for each channel the levels each side of the wanted one.
                let mut candidates: Vec<Choice> = Vec::with_capacity(8);
                candidates.push(coder.base_choice(near[x][0].0, near[x][0].1));
                if near[x][1].1 < f32::MAX {
                    candidates.push(coder.base_choice(near[x][1].0, near[x][1].1));
                }
                let top = ((1u32 << bits) - 1) as f32;
                for channel in [2usize, 0, 1] {
                    let want = coder.wanted(held, channel, targets[x][channel]).clamp(0.0, top);
                    let (lo, hi) = (want.floor() as u8, want.ceil() as u8);
                    let first = if want - want.floor() < 0.5 { [lo, hi] } else { [hi, lo] };
                    for (k, data) in first.into_iter().enumerate() {
                        if k == 1 && lo == hi {
                            break;
                        }
                        let mut c = coder.modify(held, channel, data, targets[x]);
                        c.err = dist(lab8(c.colour), labs[x]);
                        candidates.push(c);
                    }
                }
                let mut best: Option<(f32, Choice)> = None;
                for c in candidates {
                    let mut total = c.err;
                    // Early out: this already costs more than the best's whole span.
                    if best.is_some_and(|(b, _)| total >= b) {
                        continue;
                    }
                    let mut h = c.colour;
                    for i in x + 1..=last {
                        let g = coder.greedy(h, targets[i], labs[i], near[i][0]);
                        total += g.err;
                        h = g.colour;
                    }
                    if best.is_none_or(|(b, _)| total < b) {
                        best = Some((total, c));
                    }
                }
                best.map_or_else(|| coder.greedy(held, targets[x], labs[x], near[x][0]), |b| b.1)
            };
            values[y * width + x] = pick.value;
            held = pick.colour;
            if diffusion {
                let p = targets[x];
                let error: [f32; 3] = std::array::from_fn(|c| (p[c] - f32::from(held[c])) * o.strength);
                // Left to right always: HAM depends on the pixel to the left.
                o.dither.spread(&mut work, width, rows.len(), x, y - rows.start, false, error, quantise::level_of(p));
            }
        }
    }
}

/// The snap to what the hardware's palette holds: 4 bits for HAM6, 8 for the others.
fn snap(bits: u32) -> impl Fn([f32; 3]) -> Rgb {
    move |c: [f32; 3]| {
        c.map(|v| {
            let v = v.round().clamp(0.0, 255.0);
            if bits == 4 { widen4((v / 17.0).round() as u8) } else { v as u8 }
        })
    }
}

/// How well a base palette serves a picture, from a quick encode: the total error, and each pixel's own error.
fn judge(rgb: &[Rgb], width: usize, palette: &[Rgb], bits: u32) -> (f64, Vec<f32>) {
    let mut values = vec![0u16; rgb.len()];
    let height = rgb.len() / width;
    encode_rows(rgb, width, palette, bits, &mut values, 0..height, &|_| 0, &Options::quick());
    let shown = decode(&values, width, palette, bits);
    let errors: Vec<f32> = rgb.iter().zip(&shown).map(|(&p, &s)| dist(lab8(p), lab8(s)).sqrt()).collect();
    (errors.iter().map(|&e| f64::from(e)).sum(), errors)
}

/// A base palette for this picture chosen for HAM: `fixed[i]` colours are kept; snapped to 4 bits (HAM6) or 8 bits.
pub fn base_palette(rgb: &[Rgb], width: usize, bits: u32, fixed: &[Option<Rgb>], o: &Options) -> Vec<Rgb> {
    let n = 1usize << bits;
    let snap = snap(bits);
    let slots: Vec<Option<Rgb>> = (0..n).map(|i| fixed.get(i).copied().flatten().map(|c| snap(c.map(f32::from)))).collect();
    let pixels: Vec<[f32; 3]> = rgb.iter().map(|&c| c.map(f32::from)).collect();
    let mut palette = quantise::find_palette(&pixels, &slots, &snap, None);
    if width == 0 || rgb.len() < width {
        return palette;
    }
    // More look-ahead means more rounds.
    let rounds = 4 + 2 * o.look_ahead.min(3);
    let free: Vec<usize> = (0..n).filter(|&i| slots[i].is_none()).collect();
    if free.is_empty() {
        return palette;
    }
    let (mut best_total, mut errors) = judge(rgb, width, &palette, bits);
    // HAM is worst served where the colour jumps from the pixel to the left: a base colour for the far side of an
    // edge is worth more than one in the middle of a smooth field.
    let labs: Vec<[f32; 3]> = rgb.iter().map(|&c| lab8(c)).collect();
    let jumps: Vec<f32> = (0..rgb.len()).map(|i| if i % width == 0 { 0.0 } else { dist(labs[i], labs[i - 1]).sqrt() }).collect();
    let mut emphasis = 1.0f32;
    for round in 0..rounds {
        let mut weighted = pixels.clone();
        if round % 2 == 0 {
            // Pixels HAM served worse than average count for more.
            let mean = (errors.iter().map(|&e| f64::from(e)).sum::<f64>() / errors.len() as f64) as f32;
            for (&p, &e) in pixels.iter().zip(&errors) {
                let copies = ((e / mean.max(1e-6) - 1.0) * emphasis).round().clamp(0.0, 8.0) as usize;
                weighted.extend(std::iter::repeat_n(p, copies));
            }
        } else {
            for (&p, &j) in pixels.iter().zip(&jumps) {
                let copies = (j * 20.0 * emphasis).round().clamp(0.0, 6.0) as usize;
                weighted.extend(std::iter::repeat_n(p, copies));
            }
        }
        let candidate = quantise::find_palette(&weighted, &slots, &snap, None);
        let (total, e) = judge(rgb, width, &candidate, bits);
        if total < best_total {
            best_total = total;
            palette = candidate;
            errors = e;
        } else if round % 2 == 1 {
            emphasis *= 0.6;
        }
    }
    palette
}

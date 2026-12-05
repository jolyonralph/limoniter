//! Gradients: colour stops along a line from 0 to 1, mixed between in a chosen way, sampled into as many colours as
//! are wanted, and made the nearest a machine can show (see `colour_picker::snap`). The Gradient maker, the raster
//! gradients of other machines, the Amiga's copper gradient and Paint's palette ranges all take their colours from
//! here, so a gradient comes out the same wherever it's used.
//!
//! Between two stops the colour goes by: the stop's `mid` (a colour hint, as CSS has it: a power curve that puts the
//! half-way colour at `mid` of the gap), then its `ease` (applied to the share that comes out of the hint), then the
//! mix, which is done in the space `Mix` names. Colours that fall outside what sRGB can show are held at its edge.

use crate::colour_picker::{Machine, Snapped};

pub type Rgb = [u8; 3];

/// A colour stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    /// Where it is, from 0 (the start) to 1 (the end).
    pub at: f32,
    pub rgb: Rgb,
    /// Where between this stop and the next the colour is half-way, as a share of the gap (0.5 is even).
    pub mid: f32,
    /// How the colour moves from this stop to the next.
    pub ease: Ease,
}

impl Stop {
    pub fn new(at: f32, rgb: Rgb) -> Stop {
        Stop { at, rgb, mid: 0.5, ease: Ease::Linear }
    }

    /// How far a share of the way to the next stop (0 to 1) the mix has got: the colour hint's curve, then the easing.
    pub fn shaped(&self, share: f32) -> f32 {
        let share = share.clamp(0.0, 1.0);
        let hint = self.mid.clamp(0.001, 0.999);
        let curved = if (hint - 0.5).abs() < 1e-6 { share } else { share.powf(0.5f32.ln() / hint.ln()) };
        self.ease.apply(curved)
    }
}

/// How the colour moves between two stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ease {
    #[default]
    Linear,
    In,
    Out,
    InOut,
    /// Smoothstep.
    Smooth,
}

/// What the colours are mixed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mix {
    /// Straight sRGB numbers, as old programs and demos mixed them.
    Rgb,
    /// Linear light.
    Linear,
    /// OKLab: even steps to the eye, without a grey middle.
    #[default]
    Oklab,
    /// OKLCH, the hue going round the shorter way.
    Oklch,
    /// HSL, the hue going round the shorter way.
    HslShort,
    /// HSL, the hue going round the longer way (through more colours).
    HslLong,
}

/// How colours a machine can't show are made, a line at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Dither {
    /// The nearest colour it has.
    #[default]
    None,
    /// Lines alternating between the two nearest colours either side, in proportion, as raster bars on the C64,
    /// Spectrum and CPC fake the shades between.
    Lines,
}

impl Ease {
    pub const ALL: [Ease; 5] = [Ease::Linear, Ease::In, Ease::Out, Ease::InOut, Ease::Smooth];

    pub fn name(self) -> &'static str {
        match self {
            Ease::Linear => "Linear",
            Ease::In => "Ease in",
            Ease::Out => "Ease out",
            Ease::InOut => "Ease in and out",
            Ease::Smooth => "Smoothstep",
        }
    }

    /// The share (0 to 1) after the easing: `In` is cubic (t cubed), `Out` its mirror, `InOut` the cubic that does both
    /// halves, `Smooth` is smoothstep (3t squared less 2t cubed). They're near, not the same as, CSS's
    /// `ease-in` and the others, which are Bezier curves.
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::Smooth => t * t * (3.0 - 2.0 * t),
        }
    }
}

impl Mix {
    pub const ALL: [Mix; 6] = [Mix::Rgb, Mix::Linear, Mix::Oklab, Mix::Oklch, Mix::HslShort, Mix::HslLong];

    pub fn name(self) -> &'static str {
        match self {
            Mix::Rgb => "Straight RGB",
            Mix::Linear => "Linear light",
            Mix::Oklab => "OKLab",
            Mix::Oklch => "OKLCH (hue the short way)",
            Mix::HslShort => "HSL (hue the short way)",
            Mix::HslLong => "HSL (hue the long way)",
        }
    }

    /// The words CSS puts after `in` for this space, if it has them (straight RGB is CSS's `srgb`, which is also what a
    /// gradient is without any `in`).
    pub fn css(self) -> &'static str {
        match self {
            Mix::Rgb => "srgb",
            Mix::Linear => "srgb-linear",
            Mix::Oklab => "oklab",
            Mix::Oklch => "oklch",
            Mix::HslShort => "hsl",
            Mix::HslLong => "hsl longer hue",
        }
    }

    /// The same, with the hue's way for OKLCH too, when it isn't the short one.
    pub fn key(self) -> &'static str {
        match self {
            Mix::Rgb => "rgb",
            Mix::Linear => "linear",
            Mix::Oklab => "oklab",
            Mix::Oklch => "oklch",
            Mix::HslShort => "hsl-short",
            Mix::HslLong => "hsl-long",
        }
    }

    pub fn from_key(key: &str) -> Option<Mix> {
        Mix::ALL.into_iter().find(|m| m.key() == key)
    }
}

impl Ease {
    pub fn key(self) -> &'static str {
        match self {
            Ease::Linear => "linear",
            Ease::In => "in",
            Ease::Out => "out",
            Ease::InOut => "inout",
            Ease::Smooth => "smooth",
        }
    }

    pub fn from_key(key: &str) -> Option<Ease> {
        Ease::ALL.into_iter().find(|e| e.key() == key)
    }
}

// Colour spaces. Colours go in and out as sRGB from 0 to 1.

fn levels(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| v.clamp(0.0, 1.0) * 255.0)
}

fn from_levels(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| (v / 255.0).clamp(0.0, 1.0))
}

/// OKLab back to sRGB (0 to 1), held in range.
fn from_oklab(lab: [f32; 3]) -> [f32; 3] {
    let [lightness, a, b] = lab;
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let linear = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_93 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ];
    from_levels(linear.map(crate::quantise::srgb_of))
}

fn to_oklab(c: [f32; 3]) -> [f32; 3] {
    crate::quantise::oklab(levels(c))
}

fn to_hsl(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c;
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return [0.0, 0.0, l];
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s, l]
}

fn from_hsl([h, s, l]: [f32; 3]) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m].map(|v| v.clamp(0.0, 1.0))
}

/// The way round from hue `a` to hue `b` as a signed change in degrees, the short way or the long.
fn hue_change(a: f32, b: f32, long: bool) -> f32 {
    let d = b.rem_euclid(360.0) - a.rem_euclid(360.0);
    if long {
        if d > 0.0 && d < 180.0 {
            d - 360.0
        } else if d > -180.0 && d <= 0.0 {
            d + 360.0
        } else {
            d
        }
    } else if d > 180.0 {
        d - 360.0
    } else if d < -180.0 {
        d + 360.0
    } else {
        d
    }
}

/// Two colours mixed `share` of the way from `a` to `b` (0 to 1) in the space `mix` names, as sRGB from 0 to 1.
pub fn mix_colours(a: Rgb, b: Rgb, share: f32, mix: Mix) -> [f32; 3] {
    let (x, y) = (a.map(|v| f32::from(v) / 255.0), b.map(|v| f32::from(v) / 255.0));
    let lerp = |p: f32, q: f32| p + (q - p) * share;
    match mix {
        Mix::Rgb => [0, 1, 2].map(|i| lerp(x[i], y[i])),
        Mix::Linear => {
            let (p, q) = (levels(x).map(crate::quantise::linear_of), levels(y).map(crate::quantise::linear_of));
            from_levels([0, 1, 2].map(|i| crate::quantise::srgb_of(lerp(p[i], q[i]))))
        }
        Mix::Oklab => {
            let (p, q) = (to_oklab(x), to_oklab(y));
            from_oklab([0, 1, 2].map(|i| lerp(p[i], q[i])))
        }
        Mix::Oklch => {
            let (p, q) = (to_oklab(x), to_oklab(y));
            let polar = |l: [f32; 3]| (l[0], l[1].hypot(l[2]), l[2].atan2(l[1]).to_degrees());
            let ((l1, c1, mut h1), (l2, c2, mut h2)) = (polar(p), polar(q));
            // A grey has no hue of its own: it takes its neighbour's.
            if c1 < 1e-4 {
                h1 = h2;
            }
            if c2 < 1e-4 {
                h2 = h1;
            }
            let h = (h1 + hue_change(h1, h2, false) * share).to_radians();
            let c = lerp(c1, c2);
            from_oklab([lerp(l1, l2), c * h.cos(), c * h.sin()])
        }
        Mix::HslShort | Mix::HslLong => {
            let (p, q) = (to_hsl(x), to_hsl(y));
            let (mut h1, mut h2) = (p[0], q[0]);
            if p[1] < 1e-4 {
                h1 = h2;
            }
            if q[1] < 1e-4 {
                h2 = h1;
            }
            let h = h1 + hue_change(h1, h2, mix == Mix::HslLong) * share;
            from_hsl([h, lerp(p[1], q[1]), lerp(p[2], q[2])])
        }
    }
}

/// A gradient: its stops, in any order (they're sorted when used), and how they're mixed.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub stops: Vec<Stop>,
    pub mix: Mix,
}

impl Gradient {
    pub fn new(stops: Vec<Stop>, mix: Mix) -> Gradient {
        Gradient { stops, mix }
    }

    /// The stops in order down the gradient.
    pub fn sorted(&self) -> Vec<Stop> {
        let mut stops = self.stops.clone();
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        stops
    }

    /// The colour at `t` (0 to 1), as sRGB from 0 to 1. Before the first stop it's the first stop's colour, after
    /// the last the last's.
    pub fn colour_at(&self, t: f32) -> [f32; 3] {
        let stops = self.sorted();
        let as_f = |rgb: Rgb| rgb.map(|v| f32::from(v) / 255.0);
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return [0.0; 3];
        };
        if t <= first.at {
            return as_f(first.rgb);
        }
        if t >= last.at {
            return as_f(last.rgb);
        }
        for pair in stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t <= b.at {
                let share = if b.at > a.at { (t - a.at) / (b.at - a.at) } else { 1.0 };
                return mix_colours(a.rgb, b.rgb, a.shaped(share), self.mix);
            }
        }
        as_f(last.rgb)
    }

    /// `n` colours evenly from the start to the end (both included when `n` is 2 or more).
    pub fn sample(&self, n: usize) -> Vec<[f32; 3]> {
        match n {
            0 => Vec::new(),
            1 => vec![self.colour_at(0.0)],
            _ => (0..n).map(|i| self.colour_at(i as f32 / (n - 1) as f32)).collect(),
        }
    }

    /// The same as 8-bit sRGB.
    pub fn sample_rgb(&self, n: usize) -> Vec<Rgb> {
        self.sample(n).into_iter().map(to_rgb).collect()
    }
}

/// A colour from 0 to 1 as 8-bit sRGB, rounded and held in range.
pub fn to_rgb(c: [f32; 3]) -> Rgb {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// `n` colours of the gradient made the nearest the machine can show, the number that asks for each beside it.
/// With `Dither::Lines` each is one line of a raster gradient: the two colours the machine has that bracket the wanted
/// one (the nearest, and the one that, mixed with it, comes closest to the wanted colour), shared out down the lines
/// by an ordered threshold, so that the mix is in proportion. A 4-line pattern has the thresholds 1/8, 5/8, 3/8, 7/8:
/// a colour a quarter of the way from A to B is B on the first line of every four.
pub fn on_machine(gradient: &Gradient, n: usize, machine: Machine, dither: Dither) -> Vec<Snapped> {
    let wanted = gradient.sample_rgb(n);
    if dither == Dither::None {
        return wanted.into_iter().map(|rgb| crate::colour_picker::snap(machine, rgb)).collect();
    }
    let fixed: Vec<(Snapped, [f32; 3])> = crate::colour_picker::palette(machine).into_iter().map(|c| crate::colour_picker::snap(machine, c)).map(|s| (s, lab_of(s.rgb))).collect();
    wanted
        .into_iter()
        .enumerate()
        .map(|(line, rgb)| {
            let near = crate::colour_picker::snap(machine, rgb);
            let candidates;
            let list = if fixed.is_empty() {
                candidates = neighbours(machine, near);
                &candidates
            } else {
                &fixed
            };
            match bracket(list, lab_of(rgb), lab_of(near.rgb)) {
                Some((other, share)) if share > THRESHOLDS[line % 4] => other,
                _ => near,
            }
        })
        .collect()
}

/// A line's place in the 4-line ordered pattern, as the share above which it takes the second colour.
const THRESHOLDS: [f32; 4] = [0.125, 0.625, 0.375, 0.875];


fn lab_of(rgb: Rgb) -> [f32; 3] {
    crate::quantise::oklab(crate::quantise::as_f32(rgb))
}

/// Of the colours a machine has, the one that mixed with `near` comes closest to `wanted`, and how much of it (0 to 1).
fn bracket(list: &[(Snapped, [f32; 3])], wanted: [f32; 3], near: [f32; 3]) -> Option<(Snapped, f32)> {
    let mut best: Option<(f32, Snapped, f32)> = None;
    for (colour, lab) in list {
        let d = [lab[0] - near[0], lab[1] - near[1], lab[2] - near[2]];
        let length2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        if length2 < 1e-9 {
            continue;
        }
        let w = [wanted[0] - near[0], wanted[1] - near[1], wanted[2] - near[2]];
        let share = ((w[0] * d[0] + w[1] * d[1] + w[2] * d[2]) / length2).clamp(0.0, 1.0);
        if share <= 0.0 {
            continue;
        }
        let miss = [0, 1, 2].map(|i| near[i] + d[i] * share - wanted[i]);
        // Of mixes that fit as well, the nearer neighbour: the finer steps.
        let score = (miss[0] * miss[0] + miss[1] * miss[1] + miss[2] * miss[2]).sqrt() + 0.005 * length2.sqrt();
        if best.is_none_or(|(b, _, _)| score < b) {
            best = Some((score, *colour, share));
        }
    }
    best.map(|(_, colour, share)| (colour, share))
}

/// For a machine with too many colours to list (the Amiga's): the colours one step either way in each of red, green
/// and blue from `near`.
fn neighbours(machine: Machine, near: Snapped) -> Vec<(Snapped, [f32; 3])> {
    let mut out = Vec::new();
    for channel in 0..3 {
        for up in [true, false] {
            let mut rgb = near.rgb;
            let mut level = i32::from(rgb[channel]);
            while (0..=255).contains(&level) {
                level += if up { 1 } else { -1 };
                if !(0..=255).contains(&level) {
                    break;
                }
                rgb[channel] = level as u8;
                let found = crate::colour_picker::snap(machine, rgb);
                if found.rgb != near.rgb {
                    out.push((found, lab_of(found.rgb)));
                    break;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two(a: Rgb, b: Rgb, mix: Mix) -> Gradient {
        Gradient::new(vec![Stop::new(0.0, a), Stop::new(1.0, b)], mix)
    }

    #[test]
    fn a_gradient_runs_from_its_first_stop_to_its_last() {
        let g = Gradient::new(vec![Stop::new(1.0, [255, 255, 255]), Stop::new(0.0, [0, 0, 0])], Mix::Rgb);
        let colours = g.sample_rgb(3);
        assert_eq!(colours, [[0, 0, 0], [128, 128, 128], [255, 255, 255]]);
        let amiga = on_machine(&g, 2, Machine::Amiga, Dither::None);
        assert_eq!(amiga.iter().map(|s| s.value).collect::<Vec<_>>(), [0x000, 0xFFF]);
    }

    #[test]
    fn linear_light_and_oklab_mid_points_are_known() {
        // Half the light, not half the number.
        assert_eq!(two([0; 3], [255; 3], Mix::Linear).sample_rgb(3)[1], [188; 3]);
        // L of 0.5 in OKLab is a linear 0.125 in every channel, 99 as sRGB.
        assert_eq!(two([0; 3], [255; 3], Mix::Oklab).sample_rgb(3)[1], [99; 3]);
        assert_eq!(two([0; 3], [255; 3], Mix::Oklch).sample_rgb(3)[1], [99; 3]);
        // The ends are always exact.
        for mix in Mix::ALL {
            assert_eq!(two([200, 30, 90], [10, 250, 120], mix).sample_rgb(2), [[200, 30, 90], [10, 250, 120]], "{mix:?}");
        }
    }

    #[test]
    fn hsl_goes_round_the_short_way_or_the_long() {
        let (red, blue) = ([255, 0, 0], [0, 0, 255]);
        // Short: red to blue through magenta; long: through yellow and green.
        assert_eq!(two(red, blue, Mix::HslShort).sample_rgb(3)[1], [255, 0, 255]);
        assert_eq!(two(red, blue, Mix::HslLong).sample_rgb(3)[1], [0, 255, 0]);
        // OKLCH takes the short way too: the mid-point of red and blue is purple, not green.
        let mid = two(red, blue, Mix::Oklch).sample_rgb(3)[1];
        assert!(mid[0] > mid[1] && mid[2] > mid[1]);
        // A grey takes its neighbour's hue rather than pulling the hue round.
        let grey = two([128, 128, 128], [255, 0, 0], Mix::HslShort).sample_rgb(3)[1];
        assert!(grey[0] > grey[1] && grey[1] == grey[2]);
    }

    #[test]
    fn a_hint_puts_the_half_way_colour_where_it_says() {
        let mut g = two([0; 3], [255; 3], Mix::Rgb);
        g.stops[0].mid = 0.25;
        let c = g.colour_at(0.25);
        assert!((c[0] - 0.5).abs() < 1e-4, "{c:?}");
        // Out at the ends still, and a hint of a half is no change.
        assert_eq!(g.colour_at(0.0), [0.0; 3]);
        assert_eq!(g.colour_at(1.0), [1.0; 3]);
        g.stops[0].mid = 0.5;
        assert!((g.colour_at(0.3)[0] - 0.3).abs() < 1e-5);
    }

    #[test]
    fn each_ease_runs_from_nothing_to_all() {
        for ease in Ease::ALL {
            assert_eq!((ease.apply(0.0), ease.apply(1.0)), (0.0, 1.0), "{ease:?}");
            assert!(ease.apply(0.25) <= ease.apply(0.75), "{ease:?}");
        }
        assert_eq!(Ease::In.apply(0.5), 0.125);
        assert_eq!(Ease::Out.apply(0.5), 0.875);
        assert_eq!(Ease::InOut.apply(0.5), 0.5);
        assert_eq!(Ease::Smooth.apply(0.5), 0.5);
        let mut g = two([0; 3], [255; 3], Mix::Rgb);
        g.stops[0].ease = Ease::In;
        assert!((g.colour_at(0.5)[0] - 0.125).abs() < 1e-5);
    }

    #[test]
    fn a_stop_not_at_the_ends_holds_the_colour_beyond() {
        let g = Gradient::new(vec![Stop::new(0.25, [255, 0, 0]), Stop::new(0.75, [0, 0, 255])], Mix::Rgb);
        assert_eq!(g.sample_rgb(5), [[255, 0, 0], [255, 0, 0], [128, 0, 128], [0, 0, 255], [0, 0, 255]]);
    }

    #[test]
    fn dithered_lines_mix_the_two_nearest_colours_in_proportion() {
        let c64 = crate::colour_picker::palette(Machine::C64);
        let (dark, grey) = (c64[11], c64[12]);
        // A colour a quarter of the way from the dark grey to the grey: not one the C64 has.
        let wanted = to_rgb(two(dark, grey, Mix::Oklab).colour_at(0.25));
        let flat = Gradient::new(vec![Stop::new(0.0, wanted), Stop::new(1.0, wanted)], Mix::Rgb);
        let plain = on_machine(&flat, 16, Machine::C64, Dither::None);
        assert!(plain.iter().all(|s| s.value == 11), "the nearest is the dark grey on every line");
        let lines = on_machine(&flat, 16, Machine::C64, Dither::Lines);
        let values: Vec<u32> = lines.iter().map(|s| s.value).collect();
        assert_eq!(values.iter().filter(|v| **v == 12).count(), 4, "a quarter of the lines: {values:?}");
        assert!(values.iter().all(|v| *v == 11 || *v == 12));
        assert_eq!(&values[..4], &[12, 11, 11, 11], "1/8 is under a quarter, 3/8 over");
        // Half way: two of every four, alternating by the ordered pattern.
        let half = to_rgb(two(dark, grey, Mix::Oklab).colour_at(0.5));
        let flat = Gradient::new(vec![Stop::new(0.0, half), Stop::new(1.0, half)], Mix::Rgb);
        let values: Vec<u32> = on_machine(&flat, 8, Machine::C64, Dither::Lines).iter().map(|s| s.value).collect();
        assert_eq!(values.iter().filter(|v| **v == 12).count(), 4, "{values:?}");
        // A colour the machine has is itself on every line.
        let own = Gradient::new(vec![Stop::new(0.0, grey), Stop::new(1.0, grey)], Mix::Rgb);
        assert!(on_machine(&own, 8, Machine::C64, Dither::Lines).iter().all(|s| s.value == 12));
    }

    #[test]
    fn dithering_a_machine_with_too_many_colours_to_list_still_works() {
        let g = two([0; 3], [255; 3], Mix::Rgb);
        let lines = on_machine(&g, 64, Machine::Amiga, Dither::Lines);
        assert_eq!(lines.len(), 64);
        // The Amiga's 4 bits: the ends are black and white, and the lines between never leave the greys.
        assert_eq!((lines[0].value, lines[63].value), (0x000, 0xFFF));
        assert!(lines.iter().all(|s| s.rgb[0] == s.rgb[1] && s.rgb[1] == s.rgb[2] || (s.rgb[0] % 17 == 0)));
    }
}

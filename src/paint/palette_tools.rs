//! Working on several palette colours at once: turning their hue, saturation, brightness and contrast together,
//! spreading an even ramp between the first and last chosen, reversing their order, and putting a whole palette from
//! the library into a picture. Every change goes through the palette's own `set`, so it is held to the machine's
//! levels and locked colours are left alone. There is no screen here.

use super::page::{Page, Surface};
use super::palette::{Palette, Rgb};

/// How much to change the chosen colours by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adjust {
    /// Degrees round the colour wheel, -180 to 180.
    pub hue: f32,
    /// -100 (grey) to 100 (as vivid as can be).
    pub saturation: f32,
    /// -100 (black) to 100 (white).
    pub brightness: f32,
    /// -100 (flat grey) to 100.
    pub contrast: f32,
}

impl Default for Adjust {
    fn default() -> Self {
        Adjust { hue: 0.0, saturation: 0.0, brightness: 0.0, contrast: 0.0 }
    }
}

fn to_hsv(c: Rgb) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

fn from_hsv(h: f32, s: f32, v: f32) -> Rgb {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m].map(|k| ((k * 255.0).round() as i32).clamp(0, 255) as u8)
}

/// A colour with the adjustments made.
pub fn adjust_colour(c: Rgb, a: &Adjust) -> Rgb {
    let (h, mut s, mut v) = to_hsv(c);
    let h = h + a.hue;
    s = if a.saturation >= 0.0 { s + (1.0 - s) * a.saturation / 100.0 } else { s * (1.0 + a.saturation / 100.0) };
    v = (v + a.brightness / 100.0).clamp(0.0, 1.0);
    let mut out = from_hsv(h, s.clamp(0.0, 1.0), v);
    if a.contrast != 0.0 {
        let k = if a.contrast >= 0.0 { 1.0 + a.contrast / 25.0 } else { 1.0 + a.contrast / 100.0 };
        out = out.map(|x| (((f32::from(x) / 255.0 - 0.5) * k + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8);
    }
    out
}

/// The chosen indexes in order, each once, those that the palette has.
pub fn chosen_in_order(palette: &Palette, chosen: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = chosen.iter().copied().filter(|&i| usize::from(i) < palette.len()).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The palette with the chosen colours adjusted, from `base`. Locked colours stay as they are.
pub fn adjusted(base: &Palette, chosen: &[u8], a: &Adjust) -> Palette {
    let mut p = base.clone();
    for i in chosen_in_order(base, chosen) {
        let c = adjust_colour(base.get(i), a);
        p.set(i, c);
    }
    p
}

/// An even ramp from the first chosen colour to the last, across the ones chosen between (by their order in the
/// palette). Returns how many changed.
pub fn spread_chosen(p: &mut Palette, chosen: &[u8]) -> usize {
    let list = chosen_in_order(p, chosen);
    if list.len() < 3 {
        return 0;
    }
    let (from, to) = (p.get(list[0]), p.get(list[list.len() - 1]));
    let last = (list.len() - 1) as f32;
    let mut changed = 0;
    for (k, &i) in list.iter().enumerate().skip(1).take(list.len() - 2) {
        let t = k as f32 / last;
        let mix = |c: usize| (f32::from(from[c]) + (f32::from(to[c]) - f32::from(from[c])) * t).round() as u8;
        if p.get(i) != p.snapped([mix(0), mix(1), mix(2)]) && p.set(i, [mix(0), mix(1), mix(2)]) {
            changed += 1;
        }
    }
    changed
}

/// The chosen colours in the opposite order. Locked ones keep their places, and the free ones swap among themselves.
/// Returns how many changed.
pub fn reverse_chosen(p: &mut Palette, chosen: &[u8]) -> usize {
    let free: Vec<u8> = chosen_in_order(p, chosen).into_iter().filter(|&i| !p.is_locked(i)).collect();
    let colours: Vec<Rgb> = free.iter().map(|&i| p.get(i)).collect();
    let mut changed = 0;
    for (&i, &c) in free.iter().zip(colours.iter().rev()) {
        if p.get(i) != c && p.set(i, c) {
            changed += 1;
        }
    }
    changed
}

/// Whether the palette changes the picture's colours when its indexes stay (an indexed page), or is only a list.
fn pixels_use_palette(page: &Page) -> bool {
    page.is_indexed() && page.format.kind.uses_palette()
}

/// A library palette put into a picture's palette: the first colours into the chosen places (or from place 0 when none
/// are chosen), as the machine keeps them. With `remap`, the pixels are changed to the nearest new colour so the picture
/// looks as it did; without, they keep their indexes and so change colour. One step. Returns how many colours were set.
pub fn use_palette(page: &mut Page, colours: &[Rgb], places: &[u8], remap: bool) -> usize {
    // With no places chosen, the colours are fitted to the machine as a palette file's are (see `palette_match`).
    if places.is_empty() {
        let plan = super::palette_match::plan(page, colours, None);
        return if plan.refused.is_none() && super::palette_match::apply(page, &plan, remap) { plan.set } else { 0 };
    }
    let base = if page.palette.half_bright { page.palette.len() / 2 } else { page.palette.len() };
    let targets: Vec<u8> = if places.is_empty() { (0..base.min(256)).map(|i| i as u8).collect() } else { chosen_in_order(&page.palette, places).into_iter().filter(|&i| usize::from(i) < base).collect() };
    let mut after = page.palette.clone();
    let mut set = 0;
    for (&i, &c) in targets.iter().zip(colours) {
        if after.set(i, c) {
            set += 1;
        }
    }
    if after == page.palette {
        return 0;
    }
    let name = crate::i18n::tr("Use a palette").to_string();
    if remap && pixels_use_palette(page) {
        // Each old colour goes to the nearest of the new palette's.
        let map: Vec<u8> = (0..page.palette.len()).map(|i| after.nearest(page.palette.get(i as u8))).collect();
        let surfaces: Vec<(usize, Surface)> = page
            .layers
            .iter()
            .enumerate()
            .filter_map(|(at, l)| match &l.surface {
                Surface::Indexed(v) => Some((at, Surface::Indexed(v.iter().map(|&p| map.get(usize::from(p)).copied().unwrap_or(p)).collect()))),
                Surface::Rgb(_) => None,
            })
            .collect();
        page.reduce_to(&name, after, surfaces);
    } else {
        page.edit_palette(&name, |p| *p = after);
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Format;
    use crate::paint::palette::Palette;

    fn palette() -> Palette {
        Palette::new(vec![[255, 0, 0], [0, 0, 255], [10, 20, 30], [40, 50, 60], [200, 200, 0], [0, 128, 0]], 8)
    }

    #[test]
    fn turning_the_hue_of_known_colours() {
        let a = Adjust { hue: 120.0, ..Adjust::default() };
        assert_eq!(adjust_colour([255, 0, 0], &a), [0, 255, 0]);
        assert_eq!(adjust_colour([0, 255, 0], &a), [0, 0, 255]);
        assert_eq!(adjust_colour([0, 0, 255], &a), [255, 0, 0]);
        assert_eq!(adjust_colour([128, 128, 128], &a), [128, 128, 128], "grey has no hue to turn");
    }

    #[test]
    fn saturation_brightness_and_contrast_move_the_ways_they_say() {
        let grey = Adjust { saturation: -100.0, ..Adjust::default() };
        let [r, g, b] = adjust_colour([200, 100, 50], &grey);
        assert!(r == g && g == b);
        let up = adjust_colour([100, 100, 100], &Adjust { brightness: 50.0, ..Adjust::default() });
        assert!(up[0] > 200);
        assert_eq!(adjust_colour([10, 10, 10], &Adjust { brightness: -100.0, ..Adjust::default() }), [0, 0, 0]);
        let flat = adjust_colour([250, 10, 128], &Adjust { contrast: -100.0, ..Adjust::default() });
        assert_eq!(flat, [128, 128, 128]);
        assert_eq!(adjust_colour([30, 90, 200], &Adjust::default()), [30, 90, 200], "no change is no change");
    }

    #[test]
    fn a_batch_hue_turn_changes_only_the_chosen_and_not_the_locked() {
        let mut base = palette();
        base.locked[1] = true;
        let p = adjusted(&base, &[0, 1, 5], &Adjust { hue: 120.0, ..Adjust::default() });
        assert_eq!(p.get(0), [0, 255, 0]);
        assert_eq!(p.get(1), [0, 0, 255], "locked");
        assert_eq!(p.get(2), [10, 20, 30], "not chosen");
        assert_ne!(p.get(5), [0, 128, 0]);
    }

    #[test]
    fn the_adjustment_is_held_to_the_machines_levels() {
        let base = Palette::new(vec![[0, 0, 0], [255, 0, 0], [0, 0, 0]], 4);
        let p = adjusted(&base, &[1], &Adjust { hue: 100.0, ..Adjust::default() });
        for v in p.get(1) {
            assert_eq!(v % 17, 0, "a four-bit level is a multiple of 17");
        }
    }

    #[test]
    fn spread_makes_an_even_ramp_between_the_first_and_last_chosen() {
        let mut p = Palette::new(vec![[0, 0, 0], [9, 9, 9], [77, 77, 77], [200, 0, 0], [100, 100, 100]], 8);
        p.locked[3] = true;
        let changed = spread_chosen(&mut p, &[0, 1, 2, 3, 4]);
        // The four steps from 0 to 100 are 25 apart, but colour 3 is locked.
        assert_eq!(p.get(1), [25, 25, 25]);
        assert_eq!(p.get(2), [50, 50, 50]);
        assert_eq!(p.get(3), [200, 0, 0]);
        assert_eq!(changed, 2);
        let mut q = Palette::new(vec![[0, 0, 0], [1, 2, 3], [255, 255, 255]], 8);
        assert_eq!(spread_chosen(&mut q, &[0, 2]), 0, "two colours have nothing between them");
        spread_chosen(&mut q, &[2, 0, 1]);
        assert_eq!(q.get(1), [128, 128, 128]);
    }

    #[test]
    fn reverse_turns_the_chosen_colours_round_and_leaves_locked_in_place() {
        let mut p = palette();
        reverse_chosen(&mut p, &[0, 1, 4]);
        assert_eq!((p.get(0), p.get(1), p.get(4)), ([200, 200, 0], [0, 0, 255], [255, 0, 0]));
        let mut q = palette();
        q.locked[0] = true;
        reverse_chosen(&mut q, &[0, 1, 4]);
        assert_eq!(q.get(0), [255, 0, 0]);
        assert_eq!((q.get(1), q.get(4)), ([200, 200, 0], [0, 0, 255]));
    }

    #[test]
    fn adjusting_is_one_undo_step_and_the_pixels_keep_their_indexes() {
        let mut page = Page::new(Format::custom(4, 4, 8));
        page.palette = palette();
        page.stroke("dot", |p| {
            p.plot(1, 1, crate::paint::page::Ink::Index(0));
        });
        let before = page.palette.clone();
        let p = adjusted(&before, &[0, 4], &Adjust { hue: 120.0, ..Adjust::default() });
        assert!(page.edit_palette("Adjust", |pal| *pal = p));
        assert_eq!(page.layers[0].ink_at(1, 1), Some(crate::paint::page::Ink::Index(0)));
        assert_ne!(page.palette, before);
        page.undo();
        assert_eq!(page.palette, before);
        assert_eq!(page.layers[0].ink_at(1, 1), Some(crate::paint::page::Ink::Index(0)));
    }

    #[test]
    fn using_a_palette_remaps_or_keeps_the_indexes_and_snaps_to_the_machine() {
        use crate::paint::page::Ink;
        let mut page = Page::new(Format::custom(4, 4, 8));
        page.palette = Palette::new(vec![[0, 0, 0], [255, 0, 0], [0, 0, 255], [255, 255, 255], [9, 9, 9], [8, 8, 8], [7, 7, 7], [6, 6, 6]], 8);
        page.stroke("dot", |p| {
            p.plot(0, 0, Ink::Index(1));
        });
        // The new palette has blue where red was, and red where blue was: remapping keeps the picture looking red.
        let new = [[0, 0, 0], [0, 0, 255], [255, 0, 0], [255, 255, 255]];
        assert_eq!(use_palette(&mut page, &new, &[], true), 4);
        assert_eq!(page.palette.get(1), [0, 0, 255]);
        assert_eq!(page.layers[0].ink_at(0, 0), Some(Ink::Index(2)), "the red pixel follows the red");
        page.undo();
        assert_eq!(page.palette.get(1), [255, 0, 0]);
        assert_eq!(page.layers[0].ink_at(0, 0), Some(Ink::Index(1)), "one step undoes both");
        assert_eq!(use_palette(&mut page, &new, &[], false), 4);
        assert_eq!(page.layers[0].ink_at(0, 0), Some(Ink::Index(1)), "kept index, so the pixel is now blue");
        // Into chosen places only, and snapped to four bits.
        let mut small = Page::new(Format::custom(4, 4, 8));
        small.palette = Palette::new(vec![[0, 0, 0]; 8], 4);
        assert_eq!(use_palette(&mut small, &[[250, 3, 100], [1, 1, 1]], &[5, 2], false), 2);
        assert_eq!(small.palette.get(2), small.palette.snapped([250, 3, 100]));
        assert_eq!(small.palette.get(5), small.palette.snapped([1, 1, 1]));
        assert_eq!(small.palette.get(0), [0, 0, 0]);
    }
}

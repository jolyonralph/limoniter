//! Palettes from one colour, worked in OKLCH so that lightness stays even as the hue turns. No window here:
//! `web_tools_ui` draws it, and the writers are `gradient_css`'s.

use crate::colour_picker::{Rgb, from_oklch, to_oklch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Harmony {
    #[default]
    Complementary,
    SplitComplementary,
    Analogous,
    Triadic,
    Tetradic,
    Monochrome,
    Tints,
    Shades,
    Tones,
}

impl Harmony {
    pub const ALL: [Harmony; 9] = [Harmony::Complementary, Harmony::SplitComplementary, Harmony::Analogous, Harmony::Triadic, Harmony::Tetradic, Harmony::Monochrome, Harmony::Tints, Harmony::Shades, Harmony::Tones];

    pub fn name(self) -> &'static str {
        match self {
            Harmony::Complementary => "Complementary",
            Harmony::SplitComplementary => "Split-complementary",
            Harmony::Analogous => "Analogous",
            Harmony::Triadic => "Triadic",
            Harmony::Tetradic => "Tetradic",
            Harmony::Monochrome => "Monochrome",
            Harmony::Tints => "Tints (towards white)",
            Harmony::Shades => "Shades (towards black)",
            Harmony::Tones => "Tones (towards grey)",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Harmony::Complementary => "The colour and the one opposite it on the wheel",
            Harmony::SplitComplementary => "The colour and the two beside its opposite",
            Harmony::Analogous => "The colour and its neighbours on the wheel, 30 degrees apart",
            Harmony::Triadic => "Three colours 120 degrees apart",
            Harmony::Tetradic => "Four colours 90 degrees apart",
            Harmony::Monochrome => "One hue from light to dark",
            Harmony::Tints => "The colour mixed with more and more white",
            Harmony::Shades => "The colour mixed with more and more black",
            Harmony::Tones => "The colour mixed with more and more grey",
        }
    }

    /// The hue turns, in degrees, for the hue-turning harmonies.
    fn turns(self) -> Option<&'static [f64]> {
        match self {
            Harmony::Complementary => Some(&[0.0, 180.0]),
            Harmony::SplitComplementary => Some(&[0.0, 150.0, 210.0]),
            Harmony::Analogous => Some(&[-60.0, -30.0, 0.0, 30.0, 60.0]),
            Harmony::Triadic => Some(&[0.0, 120.0, 240.0]),
            Harmony::Tetradic => Some(&[0.0, 90.0, 180.0, 270.0]),
            _ => None,
        }
    }
}

/// The colours of a harmony: `steps` of them for the ones that are a run (monochrome, tints, shades, tones), the base
/// colour first in those but the first of the run in monochrome.
pub fn make(base: Rgb, harmony: Harmony, steps: usize) -> Vec<Rgb> {
    let (l, c, h) = to_oklch(base);
    let steps = steps.clamp(2, 24);
    if let Some(turns) = harmony.turns() {
        return turns.iter().map(|d| from_oklch(l, c, (h + d).rem_euclid(360.0))).collect();
    }
    let along = |i: usize| i as f64 / (steps - 1) as f64;
    (0..steps)
        .map(|i| {
            let t = along(i);
            match harmony {
                // Even steps of lightness from near white to near black.
                Harmony::Monochrome => from_oklch(0.95 - t * 0.75, c.min(chroma_room(0.95 - t * 0.75, c)), h),
                Harmony::Tints => from_oklch(l + (0.98 - l) * t, c * (1.0 - t), h),
                Harmony::Shades => from_oklch(l * (1.0 - t * 0.9), c * (1.0 - t * 0.6), h),
                _ => from_oklch(l, c * (1.0 - t), h),
            }
        })
        .collect()
}

/// Near white and near black there's little room for chroma: it's eased off there.
fn chroma_room(lightness: f64, chroma: f64) -> f64 {
    chroma * (1.0 - ((lightness - 0.6).abs() / 0.5).powi(2)).clamp(0.25, 1.0)
}

/// Tailwind's eleven shades (50 to 950) of the colour, light to dark.
pub fn tailwind_ramp(base: Rgb) -> Vec<Rgb> {
    let (_, c, h) = to_oklch(base);
    const LIGHTNESS: [f64; 11] = [0.97, 0.93, 0.87, 0.79, 0.70, 0.62, 0.54, 0.46, 0.38, 0.31, 0.23];
    LIGHTNESS.iter().map(|l| from_oklch(*l, c * chroma_room(*l, 1.0).max(0.3), h)).collect()
}

/// The colours to write for a form of output: the Tailwind form wants its eleven shades.
pub fn for_form(base: Rgb, harmony: Harmony, steps: usize, form: crate::gradient_css::Scale) -> Vec<Rgb> {
    if form == crate::gradient_css::Scale::Tailwind { tailwind_ramp(base) } else { make(base, harmony, steps) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Rgb = [0, 122, 204];

    #[test]
    fn harmonies_have_the_colours_they_should() {
        for (h, n) in [(Harmony::Complementary, 2), (Harmony::SplitComplementary, 3), (Harmony::Analogous, 5), (Harmony::Triadic, 3), (Harmony::Tetradic, 4)] {
            assert_eq!(make(BASE, h, 5).len(), n, "{h:?}");
        }
        assert_eq!(make(BASE, Harmony::Monochrome, 7).len(), 7);
    }

    #[test]
    fn turning_the_hue_keeps_the_lightness_even() {
        let (l0, _, h0) = to_oklch(BASE);
        for colour in make(BASE, Harmony::Triadic, 3).into_iter().skip(1) {
            let (l, _, h) = to_oklch(colour);
            assert!((l - l0).abs() < 0.03, "{l} vs {l0}");
            assert!((h - h0).abs() > 60.0);
        }
        // The first is the base, give or take a rounding to 8 bits.
        let first = make(BASE, Harmony::Triadic, 3)[0];
        assert!(first.iter().zip(BASE).all(|(a, b)| a.abs_diff(b) <= 2), "{first:?}");
    }

    #[test]
    fn complements_are_opposite() {
        // A muted colour, so that its opposite is inside what sRGB can show.
        let base = [150, 110, 110];
        let c = make(base, Harmony::Complementary, 2)[1];
        let (_, _, h) = to_oklch(c);
        let (_, _, h0) = to_oklch(base);
        assert!(((h - h0).rem_euclid(360.0) - 180.0).abs() < 6.0, "{h} vs {h0}");
    }

    #[test]
    fn tints_get_lighter_and_shades_darker_and_tones_greyer() {
        let lightness = |v: &[Rgb]| v.iter().map(|c| to_oklch(*c).0).collect::<Vec<_>>();
        let t = lightness(&make(BASE, Harmony::Tints, 5));
        assert!(t.windows(2).all(|w| w[1] > w[0]));
        let s = lightness(&make(BASE, Harmony::Shades, 5));
        assert!(s.windows(2).all(|w| w[1] < w[0]));
        let tones = make(BASE, Harmony::Tones, 5);
        let chroma: Vec<f64> = tones.iter().map(|c| to_oklch(*c).1).collect();
        assert!(chroma.windows(2).all(|w| w[1] < w[0] + 1e-3));
    }

    #[test]
    fn the_tailwind_form_gets_eleven_even_steps() {
        let r = for_form(BASE, Harmony::Triadic, 5, crate::gradient_css::Scale::Tailwind);
        assert_eq!(r.len(), 11);
        let l: Vec<f64> = r.iter().map(|c| to_oklch(*c).0).collect();
        assert!(l.windows(2).all(|w| w[1] < w[0]));
        let text = crate::gradient_css::scale(&r, crate::gradient_css::Scale::Tailwind, "brand");
        assert!(text.contains("50: '#") && text.contains("950: '#"));
    }
}

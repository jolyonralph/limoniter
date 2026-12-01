//! Fading the window from one theme to the next: every colour is mixed in Oklab (which keeps the in-between
//! colours looking even, rather than muddy) with a gentle start and finish, over about a third of a second.

use crate::theme::WindowTheme;
use eframe::egui::Color32;
use std::rc::Rc;

/// How long a fade takes, in seconds.
pub const SECONDS: f64 = 0.3;

fn to_linear(value: u8) -> f32 {
    let share = f32::from(value) / 255.0;
    if share <= 0.04045 { share / 12.92 } else { ((share + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let share = if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 };
    (share * 255.0).round() as u8
}

fn to_oklab(colour: Color32) -> [f32; 3] {
    let (r, g, b) = (to_linear(colour.r()), to_linear(colour.g()), to_linear(colour.b()));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

fn from_oklab([l, a, b]: [f32; 3], alpha: u8) -> Color32 {
    let (x, y, z) = ((l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3), (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3), (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3));
    Color32::from_rgba_unmultiplied(from_linear(4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z), from_linear(-1.268_438 * x + 2.609_757_4 * y - 0.341_319_38 * z), from_linear(-0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z), alpha)
}

/// A colour part way from one to another, mixed in Oklab: exactly the first at 0 and the second at 1.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    if t <= 0.0 || a == b {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let (x, y) = (to_oklab(a), to_oklab(b));
    let alpha = (f32::from(a.a()) + (f32::from(b.a()) - f32::from(a.a())) * t).round() as u8;
    from_oklab([x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t], alpha)
}

/// Slow at both ends, quick in the middle.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A window theme part way from one to another. The light or dark look of egui's own widgets can't be mixed, so it
/// changes at the half-way point.
pub fn blend(from: &WindowTheme, to: &WindowTheme, t: f32) -> WindowTheme {
    let t = t.clamp(0.0, 1.0);
    let mut out = to.clone();
    for (key, _, _) in WindowTheme::COLOURS {
        if let (Some(a), Some(b), Some(slot)) = (from.colour(key), to.colour(key), out.colour_mut(key)) {
            *slot = mix(a, b, t);
        }
    }
    // The name and the light or dark look change together, so the first half is the old theme in every way but colour.
    if t < 0.5 {
        out.light = from.light;
        out.name.clone_from(&from.name);
    }
    out
}

/// What's on show now, and the fade to what it's heading for.
#[derive(Default)]
pub struct Fader {
    /// The colours shown at the last look.
    shown: Option<Rc<WindowTheme>>,
    target: Option<Rc<WindowTheme>>,
    /// Where the running fade began, and when.
    from: Option<Rc<WindowTheme>>,
    started: f64,
}

impl Fader {
    /// Whether a fade is going on.
    pub fn running(&self) -> bool {
        self.from.is_some()
    }

    /// The theme to draw with at this time, when the window should be heading for `wanted`. With `fade` off, or the
    /// first time, it's `wanted` at once. A theme of the same name that's only been edited (its colours being
    /// picked, say) is taken at once too. Heading somewhere new while fading starts from the colours shown now.
    pub fn show(&mut self, wanted: &Rc<WindowTheme>, now: f64, fade: bool) -> Rc<WindowTheme> {
        let same_theme = self.target.as_ref().is_some_and(|t| t.name == wanted.name);
        if !fade || self.shown.is_none() {
            self.settle(wanted);
        } else if !same_theme {
            self.from = self.shown.clone();
            self.started = now;
            self.target = Some(wanted.clone());
        } else if self.target.as_ref() != Some(wanted) {
            self.target = Some(wanted.clone());
            if !self.running() {
                self.settle(wanted);
            }
        }
        if let (Some(from), Some(target)) = (self.from.clone(), self.target.clone()) {
            let t = ((now - self.started) / SECONDS) as f32;
            if t >= 1.0 {
                self.settle(&target);
            } else {
                self.shown = Some(Rc::new(blend(&from, &target, ease(t))));
            }
        }
        self.shown.clone().unwrap_or_else(|| wanted.clone())
    }

    fn settle(&mut self, theme: &Rc<WindowTheme>) {
        self.shown = Some(theme.clone());
        self.target = Some(theme.clone());
        self.from = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{limoniter_dark_window, limoniter_light_window};

    #[test]
    fn mixing_starts_and_ends_exactly_and_goes_through_the_middle() {
        let (a, b) = (Color32::from_rgb(10, 20, 30), Color32::from_rgb(240, 230, 100));
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        let half = mix(a, b, 0.5);
        for (x, y, z) in [(a.r(), half.r(), b.r()), (a.g(), half.g(), b.g()), (a.b(), half.b(), b.b())] {
            assert!(x < y && y < z, "{x} {y} {z}");
        }
        // The round trip through Oklab loses nothing a person could see.
        let back = from_oklab(to_oklab(b), 255);
        assert!(back.r().abs_diff(b.r()) <= 1 && back.g().abs_diff(b.g()) <= 1 && back.b().abs_diff(b.b()) <= 1);
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(0.5), 0.5);
        assert_eq!(ease(1.0), 1.0);
        assert!(ease(0.25) < 0.25 && ease(0.75) > 0.75);
    }

    #[test]
    fn a_fade_is_the_old_colours_then_the_new_with_looks_changing_half_way() {
        let (dark, light) = (Rc::new(limoniter_dark_window()), Rc::new(limoniter_light_window()));
        let mut fader = Fader::default();
        assert_eq!(*fader.show(&dark, 10.0, true), *dark, "the first time is at once");
        assert!(!fader.running());
        assert_eq!(*fader.show(&light, 11.0, true), *dark, "time 0 is the old colours");
        assert!(fader.running());
        assert!(!fader.show(&light, 11.0, true).light);
        let middle = fader.show(&light, 11.0 + SECONDS / 2.0, true);
        assert_eq!(middle.window, mix(dark.window, light.window, 0.5));
        assert!(middle.light, "light or dark changes at half-way");
        assert!(!fader.show(&light, 11.0 + SECONDS * 0.49, true).light);
        assert_eq!(*fader.show(&light, 11.0 + SECONDS, true), *light);
        assert!(!fader.running());
        assert_eq!(*fader.show(&light, 20.0, true), *light, "and nothing starts again");
        assert!(!fader.running());
    }

    #[test]
    fn heading_somewhere_else_mid_fade_starts_from_what_is_shown() {
        let (dark, light) = (Rc::new(limoniter_dark_window()), Rc::new(limoniter_light_window()));
        let other = Rc::new(crate::theme::window_from("Other", false, Color32::from_rgb(0, 72, 150), Color32::WHITE, Color32::YELLOW));
        let mut fader = Fader::default();
        fader.show(&dark, 0.0, true);
        fader.show(&light, 1.0, true);
        let shown = fader.show(&light, 1.0 + SECONDS * 0.4, true);
        let again = fader.show(&other, 1.0 + SECONDS * 0.4, true);
        assert_eq!(*again, *shown, "no jump");
        assert!(fader.running());
        let later = fader.show(&other, 1.0 + SECONDS * 0.4 + SECONDS * 0.5, true);
        assert_eq!(later.window, mix(shown.window, other.window, ease(0.5)));
    }

    #[test]
    fn with_fading_off_it_changes_at_once_and_an_edited_theme_is_taken_at_once() {
        let (dark, light) = (Rc::new(limoniter_dark_window()), Rc::new(limoniter_light_window()));
        let mut fader = Fader::default();
        fader.show(&dark, 0.0, false);
        assert_eq!(*fader.show(&light, 1.0, false), *light);
        assert!(!fader.running());
        let mut edited = (*light).clone();
        edited.accent = Color32::RED;
        assert_eq!(fader.show(&Rc::new(edited), 2.0, true).accent, Color32::RED);
        assert!(!fader.running());
    }
}

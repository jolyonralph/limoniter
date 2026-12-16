//! Which skin LimAmp wears, as LimAmp's settings name it: one of its own three (Light and Dark in Limoniter's
//! standard themes' colours, Grey from before), the one that follows the window theme, or a classic skin's file.
//! A name an older Limoniter can't read is read there as a file that isn't there, so it falls back to LimAmp's own
//! skin.

use crate::limamp_skin::{Palette, Rgb, Skin, ThemeColours};

/// The setting's words for the own skins.
const PREFIX: &str = "limamp:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    /// LimAmp's own, Light in a light window theme and Dark in a dark one.
    Theme,
    Light,
    Dark,
    Grey,
    /// Drawn from the colours of the window theme in force, whatever it is, and drawn again when the theme changes.
    Matched,
    /// A classic skin's file.
    File(String),
}

impl Look {
    /// From the setting: nothing and `limamp:theme` follow the theme, and a name that isn't known does too.
    pub fn from_setting(setting: Option<&str>) -> Look {
        match setting.map(str::trim) {
            None | Some("") => Look::Theme,
            Some(s) => match s.strip_prefix(PREFIX) {
                Some("light") => Look::Light,
                Some("dark") => Look::Dark,
                Some("grey") => Look::Grey,
                Some("matched") => Look::Matched,
                Some(_) => Look::Theme,
                None => Look::File(s.to_string()),
            },
        }
    }

    /// As the setting keeps it: following the theme is the empty setting, as it was when LimAmp had one own skin.
    pub fn setting(&self) -> Option<String> {
        match self {
            Look::Theme => None,
            Look::Light => Some(format!("{PREFIX}light")),
            Look::Dark => Some(format!("{PREFIX}dark")),
            Look::Grey => Some(format!("{PREFIX}grey")),
            Look::Matched => Some(format!("{PREFIX}matched")),
            Look::File(path) => Some(path.clone()),
        }
    }

    /// What the theme settles: Light or Dark for following it, the rest as they are.
    pub fn resolved(&self, light_theme: bool) -> Look {
        match self {
            Look::Theme => {
                if light_theme { Look::Light } else { Look::Dark }
            }
            other => other.clone(),
        }
    }

    /// The name shown for an own skin.
    pub fn title(&self) -> &'static str {
        match self {
            Look::Theme => crate::i18n::tr("LimAmp"),
            Look::Light => crate::i18n::tr("LimAmp Light"),
            Look::Dark => crate::i18n::tr("LimAmp Dark"),
            Look::Grey => crate::i18n::tr("LimAmp Grey"),
            Look::Matched => crate::i18n::tr("LimAmp Theme colours"),
            Look::File(_) => "",
        }
    }

    /// The own skin drawn (a skin file isn't drawn here), with Limoniter's own themes' colours where it matches the
    /// window theme.
    #[cfg(test)]
    pub fn drawn(&self, light_theme: bool) -> Option<Skin> {
        self.drawn_for(&theme_colours(light_theme))
    }

    /// The own skin drawn for the window theme in force, whose colours are `window`.
    pub fn drawn_for(&self, window: &ThemeColours) -> Option<Skin> {
        let look = self.resolved(window.light);
        let palette = match look {
            Look::Light => Palette::from_theme(&theme_colours(true)),
            Look::Dark => Palette::from_theme(&theme_colours(false)),
            Look::Matched => Palette::from_theme(window),
            Look::Grey => Palette::grey(),
            _ => return None,
        };
        Some(Skin::drawn(look.title(), &palette))
    }
}

fn rgb(c: eframe::egui::Color32) -> Rgb {
    [c.r(), c.g(), c.b()]
}

/// Limoniter's own light or dark window theme's colours, which the own skins take theirs from.
pub fn theme_colours(light: bool) -> ThemeColours {
    colours_of(&if light { crate::theme::limoniter_light_window() } else { crate::theme::limoniter_dark_window() })
}

/// Any window theme's colours, for the skin that matches it.
pub fn colours_of(t: &crate::theme::WindowTheme) -> ThemeColours {
    ThemeColours { light: t.light, window: rgb(t.window), ribbon: rgb(t.ribbon), hover: rgb(t.hover), selected: rgb(t.selected), field: rgb(t.field), text: rgb(t.text), text_faint: rgb(t.text_faint), accent: rgb(t.accent) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_round_trips_and_an_unknown_name_follows_the_theme() {
        for look in [Look::Theme, Look::Light, Look::Dark, Look::Grey, Look::Matched, Look::File("/skins/a.wsz".into())] {
            assert_eq!(Look::from_setting(look.setting().as_deref()), look);
        }
        assert_eq!(Look::from_setting(None), Look::Theme);
        assert_eq!(Look::from_setting(Some("limamp:theme")), Look::Theme);
        assert_eq!(Look::from_setting(Some("limamp:mauve")), Look::Theme);
        assert_eq!(Look::Theme.resolved(true), Look::Light);
        assert_eq!(Look::Theme.resolved(false), Look::Dark);
        assert_eq!(Look::Grey.resolved(true), Look::Grey);
    }

    #[test]
    fn light_and_dark_take_the_themes_colours() {
        for light in [false, true] {
            let t = theme_colours(light);
            let p = Palette::from_theme(&t);
            assert_eq!(p.pl.normal, t.text);
            assert_eq!(p.pl.normal_bg, t.field);
            assert_eq!(p.pl.selected_bg, t.selected);
            assert_eq!(p.accent, t.accent);
            let skin = Look::Theme.drawn(light).unwrap();
            let main = &skin.sheets[&crate::limamp_skin::Sheet::Main];
            let b = p.body;
            assert_eq!(main.get(100, 5), Some([b[0], b[1], b[2], 255]), "the body is the theme's");
            // The bevel: light at the top left, dark at the bottom right.
            let (hi, lo) = (main.get(0, 40).unwrap(), main.get(274, 40).unwrap());
            assert!(hi[0] > lo[0], "{hi:?} {lo:?}");
            // Dark's displays stay dark glass with lemon digits; Light's are tinted paper with dark digits.
            let (w, l) = (p.well, p.lit);
            let sum = |c: [u8; 3]| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]);
            if light {
                assert!(sum(w) > 3 * 200 && sum(l) < 3 * 110, "{w:?} {l:?}");
            } else {
                assert!(sum(w) < 3 * 90, "{w:?}");
            }
        }
        assert_ne!(Look::Light.drawn(false).unwrap().sheets[&crate::limamp_skin::Sheet::Main], Look::Dark.drawn(false).unwrap().sheets[&crate::limamp_skin::Sheet::Main]);
    }

    /// A made-up theme from a few colours; the rest follow from them.
    fn made_up(light: bool, window: Rgb, ribbon: Rgb, field: Rgb, text: Rgb, accent: Rgb, selected: Rgb) -> ThemeColours {
        ThemeColours { light, window, ribbon, hover: ribbon, selected, field, text, text_faint: text, accent }
    }

    /// Themes a photo could make that LimAmp's own never are: very light and dark, saturated, grey, and text hardly
    /// different from its background.
    fn spread() -> Vec<(&'static str, ThemeColours)> {
        vec![
            ("white", made_up(true, [255, 255, 255], [250, 250, 250], [255, 255, 255], [20, 20, 20], [0, 90, 200], [200, 220, 255])),
            ("white with pale text", made_up(true, [255, 255, 255], [252, 252, 252], [255, 255, 255], [235, 235, 235], [250, 250, 200], [245, 245, 245])),
            ("black", made_up(false, [0, 0, 0], [0, 0, 0], [0, 0, 0], [240, 240, 240], [255, 160, 0], [40, 40, 40])),
            ("black with dark text", made_up(false, [0, 0, 0], [3, 3, 3], [5, 5, 5], [30, 30, 30], [20, 20, 20], [10, 10, 10])),
            ("saturated red", made_up(false, [200, 0, 0], [255, 0, 0], [180, 0, 0], [255, 40, 40], [255, 0, 0], [255, 60, 0])),
            ("saturated green light", made_up(true, [0, 255, 0], [60, 255, 60], [0, 255, 0], [0, 200, 0], [0, 255, 40], [120, 255, 120])),
            ("saturated blue", made_up(false, [0, 0, 255], [10, 10, 230], [0, 0, 200], [60, 60, 255], [0, 0, 255], [0, 0, 255])),
            ("mid grey", made_up(false, [128, 128, 128], [128, 128, 128], [128, 128, 128], [128, 128, 128], [128, 128, 128], [128, 128, 128])),
            ("mid grey light", made_up(true, [120, 120, 120], [130, 130, 130], [125, 125, 125], [122, 122, 122], [127, 127, 127], [124, 124, 124])),
            ("low contrast dark", made_up(false, [40, 44, 40], [44, 48, 44], [42, 46, 42], [60, 64, 60], [58, 62, 58], [50, 54, 50])),
            ("light body, dark theme flag", made_up(false, [250, 250, 240], [245, 245, 235], [20, 20, 20], [250, 250, 245], [240, 240, 230], [30, 30, 30])),
            ("dark body, light theme flag", made_up(true, [10, 10, 20], [8, 8, 16], [250, 250, 250], [12, 12, 20], [30, 30, 60], [240, 240, 255])),
        ]
    }

    #[test]
    fn whatever_the_colours_the_skin_is_readable() {
        use crate::picture_theme::contrast;
        let lum = |c: Rgb| 0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]);
        let mut all = spread();
        all.push(("limoniter light", theme_colours(true)));
        all.push(("limoniter dark", theme_colours(false)));
        for (name, t) in all {
            let p = Palette::from_theme(&t);
            assert!(contrast(p.label, p.body) >= 4.5, "{name}: body text {:?} on {:?}", p.label, p.body);
            assert!(contrast(p.ink, p.well) >= 4.5, "{name}: display text");
            assert!(contrast(p.pl.normal, p.pl.normal_bg) >= 4.5, "{name}: playlist text");
            assert!(contrast(p.pl.current, p.pl.normal_bg) >= 4.5, "{name}: playlist's current track");
            assert!(contrast(p.lit, p.well) >= 3.0, "{name}: lit digits {:?} on {:?}", p.lit, p.well);
            assert!(contrast(p.lit_lt, p.well) >= 3.0, "{name}: lit marks");
            assert!(lum(p.body_hi) - lum(p.body) >= 11.5, "{name}: the light bevel shows ({:?} on {:?})", p.body_hi, p.body);
            assert!(lum(p.body) - lum(p.body_lo) >= 11.5, "{name}: the dark bevel shows ({:?} on {:?})", p.body_lo, p.body);
            // And it draws.
            let skin = Skin::drawn("x", &p);
            assert_eq!(skin.sheets.len(), crate::limamp_skin::Sheet::ALL.len());
        }
    }

    #[test]
    fn moving_lightness_keeps_the_hue() {
        // A reddish text on a reddish body that has no contrast is made lighter or darker, still red.
        let t = made_up(false, [60, 20, 20], [64, 24, 24], [60, 20, 20], [70, 30, 30], [90, 40, 40], [80, 30, 30]);
        let p = Palette::from_theme(&t);
        let (h, _, _) = {
            let c = p.label;
            (c[0] > c[1] && c[0] > c[2], 0, 0)
        };
        assert!(h, "still reddish: {:?}", p.label);
        assert_ne!(p.label, t.text);
    }

    #[test]
    fn the_matched_look_follows_the_window_theme_and_older_versions_follow_the_theme() {
        assert_eq!(Look::from_setting(Some("limamp:matched")), Look::Matched);
        assert_eq!(Look::Matched.setting().as_deref(), Some("limamp:matched"));
        // The setting an older Limoniter doesn't know is read there as following the theme (the arm for unknown names).
        assert_eq!(Look::from_setting(Some("limamp:something-new")), Look::Theme);
        assert_eq!(Look::Matched.resolved(true), Look::Matched);
        // A photo's theme: its colours, whatever they are, are the skin's.
        let t = made_up(false, [20, 40, 80], [24, 48, 96], [10, 20, 40], [230, 235, 250], [250, 200, 60], [40, 80, 160]);
        let skin = Look::Matched.drawn_for(&t).unwrap();
        let body = Palette::from_theme(&t).body;
        let main = &skin.sheets[&crate::limamp_skin::Sheet::Main];
        assert_eq!(main.get(100, 5), Some([body[0], body[1], body[2], 255]));
        assert_ne!(*main, Look::Dark.drawn_for(&t).unwrap().sheets[&crate::limamp_skin::Sheet::Main], "not the dark skin");
        // Under a different theme it is a different skin.
        let other = made_up(true, [240, 250, 240], [220, 240, 220], [255, 255, 255], [10, 40, 10], [0, 140, 40], [180, 230, 180]);
        assert_ne!(Look::Matched.drawn_for(&other).unwrap().sheets[&crate::limamp_skin::Sheet::Main], *main);
        // A theme can bring it, and an older Limoniter reading that file loses only that line.
        assert_eq!(crate::theme_skins::ThemeSkins::from_text("window\u{1}Sunny\u{1}limamp:matched\n").get(crate::theme_skins::Kind::Window, "Sunny"), Some(&crate::theme_skins::Choice::Fixed("limamp:matched".into())));
    }
}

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
            Look::File(_) => "",
        }
    }

    /// The own skin drawn (a skin file isn't drawn here).
    pub fn drawn(&self, light_theme: bool) -> Option<Skin> {
        let look = self.resolved(light_theme);
        let palette = match look {
            Look::Light => Palette::from_theme(&theme_colours(true)),
            Look::Dark => Palette::from_theme(&theme_colours(false)),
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
    let t = if light { crate::theme::limoniter_light_window() } else { crate::theme::limoniter_dark_window() };
    ThemeColours { light, window: rgb(t.window), ribbon: rgb(t.ribbon), hover: rgb(t.hover), selected: rgb(t.selected), field: rgb(t.field), text: rgb(t.text), text_faint: rgb(t.text_faint), accent: rgb(t.accent) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_round_trips_and_an_unknown_name_follows_the_theme() {
        for look in [Look::Theme, Look::Light, Look::Dark, Look::Grey, Look::File("/skins/a.wsz".into())] {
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
}

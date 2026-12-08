//! What the tracker's new look remembers between runs: which look, and for songs of four, of eight and of sixteen or
//! more channels each the sample panel (open or not, its width), the density and the bank size. Kept in a side file
//! of its own, so an older Limoniter's settings never drop it.

use super::geo::{ClassPrefs, Density, class_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    /// The new look (the 1990 one when false).
    pub modern: bool,
    pub classes: [ClassPrefs; 3],
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { modern: true, classes: [ClassPrefs::default(); 3] }
    }
}

fn density_word(d: Option<Density>) -> &'static str {
    match d {
        None => "auto",
        Some(Density::Studio) => "studio",
        Some(Density::Standard) => "standard",
        Some(Density::Compact) => "compact",
        Some(Density::Condensed) => "condensed",
    }
}

impl Prefs {
    pub fn class(&self, channels: usize) -> &ClassPrefs {
        &self.classes[class_of(channels)]
    }

    pub fn class_mut(&mut self, channels: usize) -> &mut ClassPrefs {
        &mut self.classes[class_of(channels)]
    }

    pub fn to_text(self) -> String {
        let mut out = format!("look={}\n", if self.modern { "modern" } else { "1990" });
        for (i, c) in self.classes.iter().enumerate() {
            out += &format!("class{i}={},{},{},{},{}\n", u8::from(c.panel_open), c.panel_w, u8::from(c.panel_user), density_word(c.density), c.bank);
        }
        out
    }

    pub fn from_text(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            if key == "look" {
                p.modern = value.trim() != "1990";
            } else if let Some(i) = key.strip_prefix("class").and_then(|n| n.parse::<usize>().ok()).filter(|&i| i < 3) {
                let f: Vec<&str> = value.split(',').map(str::trim).collect();
                if f.len() == 5 {
                    p.classes[i] = ClassPrefs {
                        panel_open: f[0] != "0",
                        panel_w: f[1].parse().unwrap_or(0),
                        panel_user: f[2] == "1",
                        density: Density::ALL.into_iter().find(|&d| density_word(Some(d)) == f[3]),
                        bank: f[4].parse().unwrap_or(0),
                    };
                }
            }
        }
        p
    }

    fn side_file() -> Option<std::path::PathBuf> {
        if cfg!(test) { None } else { crate::settings::data_folder().map(|d| d.join("tracker-look.txt")) }
    }

    /// What was chosen last time.
    pub fn remembered() -> Prefs {
        Prefs::side_file().and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Prefs::default, |t| Prefs::from_text(&t))
    }

    pub fn remember(&self) {
        if let Some(path) = Prefs::side_file() {
            if let Some(folder) = path.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(path, self.to_text());
        }
    }
}

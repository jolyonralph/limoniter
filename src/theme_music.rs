//! Audioscapes: named lists of audio files (MP3, Ogg, FLAC, WAV, AIFF, and tracker modules) that play while a
//! document theme linked to them is in front, with the settings for it all, and the places each one had got to. This
//! is only what's kept; `theme_audio` plays it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The endings of the files a theme's music can be made of.
pub const ENDINGS: [&str; 25] = ["mp3", "ogg", "oga", "flac", "wav", "aif", "aiff", "aifc", "mod", "s3m", "xm", "it", "med", "mmd0", "mmd1", "mmd2", "mmd3", "sid", "ym", "vgm", "vgz", "ay", "mdat", "tfx", "tfmx"];

/// Whether a file's name says it's music a theme can play.
pub fn is_music_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ENDINGS.contains(&e.to_ascii_lowercase().as_str())) || is_tfmx(path)
}

/// Whether a file is a tracker module, which is played by Limoniter's own player and kept at an order and a row.
pub fn is_module(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "mod" | "s3m" | "xm" | "it" | "med" | "mmd0" | "mmd1" | "mmd2" | "mmd3"))
}

/// Whether a file is chip music (SID, YM, VGM, VGZ, AY or TFMX), played by Limoniter's own chip players.
pub fn is_chip(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "sid" | "ym" | "vgm" | "vgz" | "ay")) || is_tfmx(path)
}

/// Whether a file is a TFMX song, by its name: `mdat.` and then the song's, usually, with its samples in another.
fn is_tfmx(path: &Path) -> bool {
    path.file_name().is_some_and(|name| crate::chiptune::tfmx::named_as_music(&name.to_string_lossy()))
}

/// The music files in a folder, sorted by name (not going into folders inside it).
pub fn music_files_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && is_music_file(p)).collect();
    found.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
    found
}

/// An Audioscape's music. The files are referred to where they are, not copied: music is big.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Music {
    pub files: Vec<String>,
    /// The next track is picked at random rather than the next in the list.
    pub shuffle: bool,
    /// The list starts again from the top when it's played through.
    pub looping: bool,
    /// The track that's playing starts again when it ends, whatever `looping` says about the list.
    pub repeat_one: bool,
    /// This Audioscape's own volume, in percent.
    pub volume: u8,
    /// Replay requests for this run only (LimAmp's): a file of the list to play again, and the file it plays after.
    /// Never saved: the Audioscape's file and LimAmp's playlist leave them out.
    pub requests: Vec<(String, String)>,
}

impl Default for Music {
    fn default() -> Self {
        Music { files: Vec::new(), shuffle: false, looping: true, repeat_one: false, volume: 100, requests: Vec::new() }
    }
}

/// What happens when a track ends: the three ways the player's repeat button goes round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    None,
    List,
    Track,
}

impl Repeat {
    /// The one after this, as the button goes round: none, the list, one track, and none again.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::None => Repeat::List,
            Repeat::List => Repeat::Track,
            Repeat::Track => Repeat::None,
        }
    }
}

fn yes(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

impl Music {
    /// What happens when a track ends. Repeating one track wins over repeating the list.
    pub fn repeat(&self) -> Repeat {
        if self.repeat_one {
            Repeat::Track
        } else if self.looping {
            Repeat::List
        } else {
            Repeat::None
        }
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat_one = repeat == Repeat::Track;
        // Repeating one track leaves the list's own setting alone, so that it's as it was when that's turned off.
        if repeat != Repeat::Track {
            self.looping = repeat == Repeat::List;
        }
    }

    /// The lines a theme file holds for it: the paths on one line, a tab between each.
    pub fn to_text(&self) -> String {
        let files: Vec<String> = self.files.iter().map(|f| f.replace(['\t', '\n', '\r', '\u{1}'], " ")).collect();
        format!("music_files = {}\nmusic_shuffle = {}\nmusic_loop = {}\nmusic_repeat_one = {}\nmusic_volume = {}\n", files.join("\t"), yes(self.shuffle), yes(self.looping), yes(self.repeat_one), self.volume)
    }

    /// Reads them back; a theme without a `music_files` line has no music.
    pub fn from_values(values: &HashMap<String, String>) -> Option<Music> {
        let list = values.get("music_files")?;
        let mut music = Music { files: list.split('\t').map(str::trim).filter(|f| !f.is_empty()).map(str::to_string).collect(), ..Music::default() };
        let flag = |key: &str, now: bool| values.get(key).map_or(now, |v| matches!(v.as_str(), "yes" | "true"));
        music.shuffle = flag("music_shuffle", music.shuffle);
        music.looping = flag("music_loop", music.looping);
        music.repeat_one = flag("music_repeat_one", music.repeat_one);
        if let Some(volume) = values.get("music_volume").and_then(|v| v.parse::<i32>().ok()) {
            music.volume = volume.clamp(0, 100) as u8;
        }
        Some(music)
    }

    /// Adds a file to the end, unless it's there or isn't music. True if it was added.
    pub fn add(&mut self, path: &Path) -> bool {
        let text = path.to_string_lossy().into_owned();
        if !is_music_file(path) || self.files.contains(&text) {
            return false;
        }
        self.files.push(text);
        true
    }

    /// Adds a folder's music files, sorted by name; how many were added.
    pub fn add_folder(&mut self, folder: &Path) -> usize {
        music_files_in(folder).iter().filter(|p| self.add(p)).count()
    }

    /// Adds what was dropped or chosen: files, and folders (their music files). How many were added.
    pub fn add_all(&mut self, paths: &[PathBuf]) -> usize {
        paths.iter().map(|p| if p.is_dir() { self.add_folder(p) } else { usize::from(self.add(p)) }).sum()
    }

    /// Moves a file in the list to another place.
    pub fn move_file(&mut self, from: usize, to: usize) {
        if from < self.files.len() && to < self.files.len() && from != to {
            let file = self.files.remove(from);
            self.files.insert(to, file);
        }
    }
}

/// Every Audioscape, and which document themes are linked to which. They live in a file of their own, so that a
/// theme that comes with Limoniter can have one too, and so that several themes can share one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audioscapes {
    pub list: Vec<(String, Music)>,
    /// Theme name, then Audioscape name.
    pub links: Vec<(String, String)>,
    /// Places that were kept under a theme's name before its music became an Audioscape: the old key, the new name.
    /// Only for this run; they are used once, when the places are read.
    pub moved_places: Vec<(String, String)>,
}

/// A name as it's kept: on one line, with no tab (which divides a link's two names), and no space at either end.
fn clean_name(name: &str) -> String {
    name.replace(['\t', '\n', '\r', '\u{1}'], " ").trim().to_string()
}

impl Audioscapes {
    pub fn get(&self, name: &str) -> Option<&Music> {
        self.list.iter().find(|(n, _)| n == name).map(|(_, m)| m)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Music> {
        self.list.iter_mut().find(|(n, _)| n == name).map(|(_, m)| m)
    }

    pub fn names(&self) -> Vec<String> {
        self.list.iter().map(|(n, _)| n.clone()).collect()
    }

    /// The name of the Audioscape a theme is linked to, if it's linked to one that exists.
    pub fn linked(&self, theme: &str) -> Option<&str> {
        self.links.iter().find(|(t, _)| t == theme).map(|(_, a)| a.as_str()).filter(|a| self.get(a).is_some())
    }

    /// The Audioscape a theme is linked to, with its name.
    pub fn for_theme(&self, theme: &str) -> Option<(&str, &Music)> {
        let name = self.linked(theme)?;
        self.get(name).map(|m| (name, m))
    }

    /// How many themes are linked to it.
    pub fn used_by(&self, name: &str) -> usize {
        self.links.iter().filter(|(_, a)| a == name).count()
    }

    /// A name no Audioscape has yet: the one wanted if it's free, else with a number after it.
    pub fn free_name(&self, wanted: &str) -> String {
        let wanted = clean_name(wanted);
        let wanted = if wanted.is_empty() { crate::i18n::tr("Audioscape").to_string() } else { wanted };
        if self.get(&wanted).is_none() {
            return wanted;
        }
        (2..).map(|n| format!("{wanted} ({n})")).find(|n| self.get(n).is_none()).unwrap_or(wanted)
    }

    /// Makes an Audioscape, by a free name close to the one wanted; its name.
    pub fn add(&mut self, wanted: &str, music: Music) -> String {
        let name = self.free_name(wanted);
        self.list.push((name.clone(), music));
        name
    }

    /// Links a theme to an Audioscape that exists, in place of any it had.
    pub fn link(&mut self, theme: &str, audioscape: &str) {
        self.unlink(theme);
        if self.get(audioscape).is_some() {
            self.links.push((clean_name(theme), audioscape.to_string()));
        }
    }

    pub fn unlink(&mut self, theme: &str) {
        self.links.retain(|(t, _)| t != theme);
    }

    /// Gives an Audioscape another name, which the links follow. False if the name is empty or someone else's.
    pub fn rename(&mut self, old: &str, new: &str) -> bool {
        let new = clean_name(new);
        if new.is_empty() || self.get(old).is_none() || (new != old && self.get(&new).is_some()) {
            return false;
        }
        for (n, _) in &mut self.list {
            if n == old {
                n.clone_from(&new);
            }
        }
        for (_, a) in &mut self.links {
            if a == old {
                a.clone_from(&new);
            }
        }
        true
    }

    /// Takes an Audioscape away, and the links to it. The music files aren't touched.
    pub fn delete(&mut self, name: &str) {
        self.list.retain(|(n, _)| n != name);
        self.links.retain(|(_, a)| a != name);
    }

    /// The themes linked to an Audioscape, in the order they were linked.
    pub fn themes_using(&self, name: &str) -> Vec<String> {
        self.links.iter().filter(|(_, a)| a == name).map(|(t, _)| t.clone()).collect()
    }

    /// A name for the next new Audioscape: "Audioscape 2", "Audioscape 3"...
    pub fn suggested_name(&self) -> String {
        let base = crate::i18n::tr("Audioscape").to_string();
        (self.list.len() + 1..).map(|n| format!("{base} {n}")).find(|n| self.get(n).is_none()).unwrap_or(base)
    }

    /// A theme has been renamed: its link goes with it.
    pub fn rename_theme(&mut self, old: &str, new: &str) {
        for (t, _) in &mut self.links {
            if t == old {
                *t = new.to_string();
            }
        }
    }

    /// A theme has been deleted: its link goes too, but not the Audioscape, which others may use.
    pub fn remove_theme(&mut self, theme: &str) {
        self.unlink(theme);
    }

    /// A theme has been copied: the copy is linked to the same Audioscape.
    pub fn copy_link(&mut self, from: &str, to: &str) {
        if let Some(name) = self.linked(from).map(str::to_string) {
            self.link(to, &name);
        }
    }

    /// Music a theme used to carry in its own file becomes an Audioscape of the theme's name (or a free one), linked
    /// to it. A theme that's linked already, because this was done before, loses the old music without a second copy.
    pub fn migrate(&mut self, theme: &str, music: Music) {
        if self.linked(theme).is_some() {
            return;
        }
        let name = self.add(theme, music);
        self.link(theme, &name);
        if name != theme {
            self.moved_places.push((theme.to_string(), name));
        }
    }

    /// Adds music files to the Audioscape a theme is linked to, making one named after the theme first if there's
    /// none. How many files were added.
    pub fn add_files_for(&mut self, theme: &str, paths: &[PathBuf]) -> usize {
        let name = match self.linked(theme) {
            Some(name) => name.to_string(),
            None => {
                let name = self.add(theme, Music::default());
                self.link(theme, &name);
                name
            }
        };
        self.get_mut(&name).map_or(0, |m| m.add_all(paths))
    }

    /// Makes an Audioscape of each group (named for a style), or adds to the one of that name that's there already.
    /// None is linked to a theme. How many Audioscapes were made or added to.
    pub fn add_by_style(&mut self, groups: &[(String, Vec<PathBuf>)]) -> usize {
        let mut touched = 0;
        for (style, files) in groups.iter().filter(|(_, f)| !f.is_empty()) {
            let style = clean_name(style);
            let style = if style.is_empty() { crate::i18n::tr("Ambient").to_string() } else { style };
            if self.get(&style).is_none() {
                self.list.push((style.clone(), Music::default()));
            }
            if let Some(music) = self.get_mut(&style) {
                music.add_all(files);
                touched += 1;
            }
        }
        touched
    }

    /// What the file keeps: each Audioscape's lines, then the links.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (name, music) in &self.list {
            out += &format!("audioscape = {}\n{}", clean_name(name), music.to_text());
        }
        for (theme, name) in &self.links {
            out += &format!("link = {}\t{}\n", clean_name(theme), name);
        }
        out
    }

    pub fn from_text(text: &str) -> Audioscapes {
        let mut found = Audioscapes::default();
        let mut block: Option<(String, HashMap<String, String>)> = None;
        let finish = |found: &mut Audioscapes, block: Option<(String, HashMap<String, String>)>| {
            if let Some((name, values)) = block
                && !name.is_empty()
                && found.get(&name).is_none()
            {
                found.list.push((name, Music::from_values(&values).unwrap_or_default()));
            }
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "audioscape" => {
                    finish(&mut found, block.take());
                    block = Some((clean_name(value), HashMap::new()));
                }
                "link" => {
                    if let Some((theme, name)) = value.split_once('\t') {
                        found.links.push((theme.trim().to_string(), name.trim().to_string()));
                    }
                }
                _ => {
                    if let Some((_, values)) = &mut block {
                        values.insert(key.to_string(), value.to_string());
                    }
                }
            }
        }
        finish(&mut found, block);
        let known: Vec<String> = found.names();
        found.links.retain(|(_, a)| known.contains(a));
        let mut seen: Vec<String> = Vec::new();
        found.links.retain(|(t, _)| !seen.contains(t) && { seen.push(t.clone()); true });
        found
    }
}

/// Where the Audioscapes and their links are kept, beside the settings.
pub fn audioscapes_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|dir| dir.join("audioscapes.txt"))
}

/// Where an Audioscape's music had got to: the track, and how far into it. A module is kept at an order and a row, which
/// stay right if the player is improved; its time is only for show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub file: String,
    pub seconds: f64,
    pub order: usize,
    pub row: usize,
}

impl Place {
    fn to_line(&self, theme: &str) -> String {
        let clean = |s: &str| s.replace(['\n', '\r', '\u{1}'], " ");
        format!("{}\u{1}{}\u{1}{:.2}\u{1}{}\u{1}{}", clean(theme), clean(&self.file), self.seconds, self.order, self.row)
    }

    fn from_line(line: &str) -> Option<(String, Place)> {
        let mut parts = line.split('\u{1}');
        let theme = parts.next()?.to_string();
        let file = parts.next()?.to_string();
        let seconds = parts.next()?.parse::<f64>().ok().filter(|s| s.is_finite() && *s >= 0.0)?;
        let order = parts.next()?.parse().ok()?;
        let row = parts.next()?.parse().ok()?;
        Some((theme, Place { file, seconds, order, row }))
    }
}

/// Every theme's place, as the little file beside the settings keeps them.
pub fn places_to_text(places: &HashMap<String, Place>) -> String {
    let mut names: Vec<&String> = places.keys().collect();
    names.sort();
    names.into_iter().map(|name| places[name].to_line(name) + "\n").collect()
}

pub fn places_from_text(text: &str) -> HashMap<String, Place> {
    text.lines().filter_map(Place::from_line).collect()
}

/// Where the places are kept: beside the settings, so that music carries on after a restart.
pub fn places_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|dir| dir.join("theme-music-places.txt"))
}

/// The choices about theme music as a whole, kept in the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MusicPrefs {
    /// Off until chosen: sound starting by itself must be asked for.
    pub on: bool,
    /// Overall volume, in percent.
    pub volume: u8,
    /// How long a crossfade takes, in tenths of a second.
    pub fade_tenths: u8,
    /// Paused while Limoniter's window isn't the one in front.
    pub pause_behind: bool,
    /// Paused by the person, which lasts until they play it again, closing Limoniter in between.
    pub paused: bool,
    /// How tracker modules are played, here and in the module player (see `tracker::enhance`): each enhancement
    /// on unless turned off.
    pub modules: crate::tracker::enhance::Options,
    /// How the display over music in the preview looks: the Decade slider's choice, the 1980s (the text spectrum)
    /// unless another is chosen.
    pub decade: crate::decade_display::Decade,
    /// The 1990s look shows oscilloscopes rather than spectra (a click on it swaps them).
    pub decade_scope: bool,
    /// The 2000s look's display colour: one of its six presets (see `decade_display`).
    pub car_colour: u8,
    /// The 2000s look's display shows the playing time and the scrolling name rather than the skyline.
    pub car_name: bool,
    /// The 1990s look's time display shows the time left rather than the time played.
    pub decade_remaining: bool,
    /// The 1980s look's screen: 0 a colour CRT, 1 a green one, 2 an amber one (its [ … CRT ] link goes round them).
    pub crt: u8,
    /// The preview player's volume, in percent (the Sound menu's, and the 2000s look's knob).
    pub preview_volume: u8,
    /// The 2020s look's options (its pills).
    pub spatial: crate::decade_display::SpatialPrefs,
    /// The Now playing strip in the status bar, while another program has a session: on unless turned off.
    pub now_playing: bool,
    /// Other programs' music paused while Limoniter plays, and played again after: on unless turned off.
    pub pause_others: bool,
}

pub const MOST_FADE_TENTHS: u8 = 100;

impl Default for MusicPrefs {
    fn default() -> Self {
        MusicPrefs { on: false, volume: 60, fade_tenths: 20, pause_behind: true, paused: false, modules: crate::tracker::enhance::Options::ALL, decade: crate::decade_display::Decade::Eighties, decade_scope: false, car_colour: 0, car_name: false, decade_remaining: false, crt: 0, preview_volume: 100, spatial: crate::decade_display::SpatialPrefs::default(), now_playing: true, pause_others: true }
    }
}

impl MusicPrefs {
    pub fn to_settings(self) -> String {
        format!("theme_music={}\ntheme_music_volume={}\ntheme_music_fade={}\ntheme_music_pause_behind={}\ntheme_music_paused={}\nspectrum_decade={}\nspectrum_decade_scope={}\nspectrum_car_colour={}\nspectrum_car_name={}\nspectrum_remaining={}\nspectrum_crt={}\npreview_volume={}\nnow_playing={}\npause_others_music={}\n{}{}", self.on, self.volume, self.fade_tenths, self.pause_behind, self.paused, self.decade.id(), self.decade_scope, self.car_colour, self.car_name, self.decade_remaining, self.crt, self.preview_volume, self.now_playing, self.pause_others, self.modules.to_settings(), self.spatial.to_settings())
    }

    /// Takes in one line of the settings if it's one of these; false if it isn't.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        match name {
            "theme_music" => self.on = value.parse().unwrap_or(self.on),
            "theme_music_volume" => self.volume = value.parse::<u8>().map_or(self.volume, |v| v.min(100)),
            "theme_music_fade" => self.fade_tenths = value.parse::<u8>().map_or(self.fade_tenths, |v| v.clamp(1, MOST_FADE_TENTHS)),
            // Kept in older settings files: the Audioscape is held, not ducked, under any other sound now.
            "theme_music_duck" => {}
            "theme_music_pause_behind" => self.pause_behind = value.parse().unwrap_or(self.pause_behind),
            "theme_music_paused" => self.paused = value.parse().unwrap_or(self.paused),
            // Kept in older settings files: the display over music is always shown now, and only its look is chosen.
            "text_spectrum" => {}
            "spectrum_decade" => self.decade = crate::decade_display::Decade::from_id(value).unwrap_or(self.decade),
            "spectrum_decade_scope" => self.decade_scope = value.parse().unwrap_or(self.decade_scope),
            "spectrum_car_colour" => self.car_colour = value.parse::<u8>().map_or(self.car_colour, |c| c.min(crate::decade_display::CAR_COLOURS as u8 - 1)),
            "spectrum_car_name" => self.car_name = value.parse().unwrap_or(self.car_name),
            "spectrum_remaining" => self.decade_remaining = value.parse().unwrap_or(self.decade_remaining),
            "spectrum_crt" => self.crt = value.parse::<u8>().map_or(self.crt, |c| c.min(2)),
            "preview_volume" => self.preview_volume = value.parse::<u8>().map_or(self.preview_volume, |v| v.min(100)),
            "now_playing" => self.now_playing = value.parse().unwrap_or(self.now_playing),
            "pause_others_music" => self.pause_others = value.parse().unwrap_or(self.pause_others),
            name if self.spatial.read(name, value) => {}
            _ => return self.modules.read(name, value),
        }
        true
    }

    pub fn fade_seconds(self) -> f32 {
        f32::from(self.fade_tenths) / 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-theme-music-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn repeat_one_is_kept_and_an_old_audioscape_without_it_reads_as_before() {
        let mut music = Music { files: vec!["/m/a.mp3".into()], ..Music::default() };
        assert_eq!(music.repeat(), Repeat::List);
        music.set_repeat(Repeat::Track);
        assert!(music.repeat_one && music.looping, "the list's own setting is left as it was");
        let mut all = Audioscapes::default();
        all.add("Rain", music.clone());
        let again = Audioscapes::from_text(&all.to_text()).get("Rain").cloned().unwrap();
        assert_eq!(again, music);
        assert_eq!(again.repeat(), Repeat::Track);
        let old = Audioscapes::from_text("audioscape = Old\nmusic_files = /m/a.mp3\nmusic_shuffle = no\nmusic_loop = no\nmusic_volume = 80\n");
        let old = old.get("Old").cloned().unwrap();
        assert!(!old.repeat_one);
        assert_eq!(old.repeat(), Repeat::None);
        let mut cycle = Repeat::None;
        let mut seen = Vec::new();
        for _ in 0..3 {
            cycle = cycle.next();
            seen.push(cycle);
        }
        assert_eq!(seen, [Repeat::List, Repeat::Track, Repeat::None]);
    }

    #[test]
    fn a_theme_file_reads_old_music_lines_but_no_longer_writes_them() {
        let music = Music { files: vec!["/music/a b.mp3".into(), "C:\\songs\\two.ogg".into()], shuffle: true, looping: false, repeat_one: false, volume: 35, requests: Vec::new() };
        let mut theme = crate::theme::limoniter_dark_document();
        theme.name = "Rainy".into();
        let old = format!("{}{}", theme.to_text(), music.to_text());
        assert_eq!(crate::theme::DocumentTheme::from_text(&old).unwrap().music, Some(music.clone()), "an old file's music is still read");
        theme.music = Some(music);
        assert!(!theme.to_text().contains("music_"), "but the theme doesn't write it");
    }

    #[test]
    fn a_theme_without_music_lines_reads_as_before() {
        let text = "kind = document\nname = Old\nlight = no\nsyntax = Limoniter Dark\n";
        assert!(crate::theme::DocumentTheme::from_text(text).unwrap().music.is_none());
        let values: HashMap<String, String> = [("music_files".to_string(), "a.mp3".to_string()), ("music_volume".to_string(), "900".to_string())].into();
        let music = Music::from_values(&values).unwrap();
        assert_eq!(music.volume, 100, "an out-of-range volume is held to the limit");
        assert!(music.looping && !music.shuffle, "what isn't said keeps its default");
    }

    #[test]
    fn a_folder_gives_only_music_files_sorted_by_name() {
        let dir = temp("folder");
        for name in ["b.mp3", "A.ogg", "notes.txt", "c.XM", "picture.png", "d.flac"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::fs::create_dir_all(dir.join("inside.mp3")).unwrap();
        let names: Vec<String> = music_files_in(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["A.ogg", "b.mp3", "c.XM", "d.flac"]);
        let mut music = Music::default();
        assert_eq!(music.add_all(&[dir.clone(), dir.join("b.mp3"), dir.join("notes.txt")]), 4, "the folder's four, and the copy of one and the text file turned away");
        assert_eq!(music.files.len(), 4);
    }

    #[test]
    fn the_list_can_be_reordered() {
        let mut music = Music { files: vec!["a.mp3".into(), "b.mp3".into(), "c.mp3".into()], ..Music::default() };
        music.move_file(2, 0);
        assert_eq!(music.files, ["c.mp3", "a.mp3", "b.mp3"]);
        music.move_file(0, 9);
        assert_eq!(music.files, ["c.mp3", "a.mp3", "b.mp3"], "a place that isn't there changes nothing");
    }

    #[test]
    fn places_are_kept_in_a_file_and_read_back() {
        let mut places = HashMap::new();
        places.insert("Rainy".to_string(), Place { file: "/m/rain.xm".into(), seconds: 12.5, order: 3, row: 17 });
        places.insert("Other theme".to_string(), Place { file: "x.mp3".into(), seconds: 99.0, order: 0, row: 0 });
        assert_eq!(places_from_text(&places_to_text(&places)), places);
        assert!(places_from_text("rubbish\nsome\u{1}file\u{1}-4\u{1}0\u{1}0\n").is_empty(), "lines that don't make sense are left out");
    }

    #[test]
    fn the_prefs_are_kept_and_off_by_default() {
        assert!(!MusicPrefs::default().on, "sound starting by itself must be chosen");
        let prefs = MusicPrefs { on: true, volume: 30, fade_tenths: 45, pause_behind: false, paused: true, modules: crate::tracker::enhance::Options { smooth: true, narrow: false, soften: true, room: false }, decade: crate::decade_display::Decade::Tens, decade_scope: true, car_colour: 4, car_name: true, decade_remaining: true, crt: 0, preview_volume: 35, spatial: crate::decade_display::SpatialPrefs { head_tracking: true, immersive: true, adaptive: false, energy: crate::decade_display::Energy::Energetic, aurora: true }, now_playing: false, pause_others: false };
        let mut back = MusicPrefs::default();
        for line in prefs.to_settings().lines() {
            let (name, value) = line.split_once('=').unwrap();
            assert!(back.read(name, value));
        }
        assert_eq!(back, prefs);
        assert!(!back.read("hex_row", "16"));
    }

    #[test]
    fn audioscapes_and_links_are_kept_in_a_file_and_read_back() {
        let mut all = Audioscapes::default();
        let a = all.add("Rain", Music { files: vec!["/m/a b.mp3".into(), "/m/c.ogg".into()], shuffle: true, looping: false, repeat_one: false, volume: 40, requests: Vec::new() });
        all.add("Wind", Music::default());
        all.link("Rainy", &a);
        all.link("Stormy", &a);
        let back = Audioscapes::from_text(&all.to_text());
        assert_eq!(back, all);
        assert_eq!(back.used_by("Rain"), 2);
        let broken = Audioscapes::from_text("link = X\tNowhere\nrubbish\naudioscape = Only\nmusic_files = a.mp3\n");
        assert!(broken.links.is_empty(), "a link to nothing is left out");
        assert_eq!(broken.get("Only").unwrap().files, ["a.mp3"]);
    }

    #[test]
    fn link_unlink_rename_and_delete() {
        let mut all = Audioscapes::default();
        let rain = all.add("Rain", Music::default());
        let wind = all.add("Wind", Music::default());
        all.link("A", &rain);
        all.link("B", &rain);
        assert_eq!(all.linked("A"), Some("Rain"));
        all.link("A", &wind);
        assert_eq!(all.linked("A"), Some("Wind"), "linking again replaces the link");
        assert_eq!(all.used_by("Rain"), 1);
        all.unlink("A");
        assert_eq!(all.linked("A"), None);
        assert!(!all.rename("Rain", "Wind"), "a name that's taken can't be used");
        assert!(!all.rename("Rain", "  "));
        assert!(all.rename("Rain", "Heavy rain"));
        assert_eq!(all.linked("B"), Some("Heavy rain"), "links follow the new name");
        assert_eq!(all.add("Wind", Music::default()), "Wind (2)", "a taken name gets a number");
        all.delete("Heavy rain");
        assert_eq!(all.linked("B"), None, "the links go with it");
        assert!(all.get("Heavy rain").is_none());
    }

    #[test]
    fn a_theme_rename_keeps_its_link_and_a_delete_drops_it() {
        let mut all = Audioscapes::default();
        let rain = all.add("Rain", Music::default());
        all.link("Old", &rain);
        all.link("Other", &rain);
        all.rename_theme("Old", "New");
        assert_eq!(all.linked("New"), Some("Rain"));
        assert_eq!(all.linked("Old"), None);
        all.remove_theme("New");
        assert_eq!(all.linked("New"), None);
        assert_eq!(all.used_by("Rain"), 1, "the Audioscape and the other link stay");
        all.copy_link("Other", "Copy");
        assert_eq!(all.linked("Copy"), Some("Rain"));
    }

    #[test]
    fn old_music_in_a_theme_becomes_an_audioscape_of_its_name() {
        let mut all = Audioscapes::default();
        all.add("Rainy", Music::default());
        let music = Music { files: vec!["a.mp3".into()], ..Music::default() };
        all.migrate("Rainy", music.clone());
        assert_eq!(all.linked("Rainy"), Some("Rainy (2)"), "the name was taken, so a free one is used");
        assert_eq!(all.get("Rainy (2)"), Some(&music));
        assert_eq!(all.moved_places, [("Rainy".to_string(), "Rainy (2)".to_string())]);
        all.migrate("Rainy", Music { files: vec!["b.mp3".into()], ..Music::default() });
        assert_eq!(all.list.len(), 2, "doing it again makes no second copy");
    }
}

#[cfg(test)]
mod page_tests {
    use super::*;

    #[test]
    fn listing_users_and_suggesting_names() {
        let mut all = Audioscapes::default();
        all.add("Rain", Music { volume: 30, ..Music::default() });
        all.link("Nord", "Rain");
        assert_eq!(all.themes_using("Rain"), ["Nord"]);
        assert_eq!(all.suggested_name(), "Audioscape 2");
        all.add("Audioscape 2", Music::default());
        assert_eq!(all.suggested_name(), "Audioscape 3");
    }
}

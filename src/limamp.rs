//! LimAmp, Limoniter's music player in the style of Winamp 2: the model without any window. Which playlist is
//! shown (an Audioscape, or one of LimAmp's own), M3U and PLS files, the playlist's editing, what LimAmp keeps beside
//! the settings, and how its three windows snap together. It plays through the same engine as theme music
//! (`theme_audio`); the windows are in `limamp_host.rs`.

use crate::limamp_eq::{self, Preset};
use crate::limamp_vis::Mode;
use crate::theme_music::Repeat;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};

/// Whether LimAmp can play a file: what theme music plays, which includes chip music (SID, YM, VGM, VGZ, AY and TFMX,
/// through `chiptune`; SNDH waits for a 68000 core).
pub fn playable(path: &Path) -> bool {
    crate::theme_music::is_music_file(path)
}

/// The playable files in a list of paths and folders (a folder's own files, sorted by name).
pub fn expand(paths: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            out.extend(crate::theme_music::music_files_in(p).into_iter().filter(|f| playable(f)).map(|f| f.to_string_lossy().into_owned()));
        } else if p.extension().is_some_and(|e| matches!(e.to_ascii_lowercase().to_str(), Some("m3u" | "m3u8" | "pls"))) {
            out.extend(read_playlist_file(p).unwrap_or_default());
        } else if playable(p) {
            out.push(p.to_string_lossy().into_owned());
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// M3U and PLS

pub(crate) fn resolve(entry: &str, base: &Path) -> String {
    let entry = entry.trim();
    let p = Path::new(entry);
    if p.is_absolute() || entry.starts_with('/') || entry.chars().nth(1) == Some(':') {
        entry.to_string()
    } else {
        // Either kind of slash, as the system writes it (a playlist from Windows read on Linux, and the other way).
        base.join(entry.replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR)).to_string_lossy().into_owned()
    }
}

/// The files an M3U (or M3U8) lists: lines that aren't comments, relative ones from `base`.
pub fn parse_m3u(text: &str, base: &Path) -> Vec<String> {
    text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| resolve(l, base)).collect()
}

/// An extended M3U: each file after its `#EXTINF` line (seconds, title).
pub fn write_m3u(entries: &[(String, Option<f64>, String)]) -> String {
    let mut out = String::from("#EXTM3U\n");
    for (file, seconds, title) in entries {
        out.push_str(&format!("#EXTINF:{},{}\n{}\n", seconds.map_or(-1, |s| s.round() as i64), title.replace(['\n', '\r'], " "), file));
    }
    out
}

/// The files a PLS lists: its `FileN=` lines in the order of N.
pub fn parse_pls(text: &str, base: &Path) -> Vec<String> {
    let mut found: Vec<(usize, String)> = text
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            let n = k.trim().to_ascii_lowercase().strip_prefix("file")?.parse::<usize>().ok()?;
            Some((n, resolve(v, base)))
        })
        .collect();
    found.sort_by_key(|(n, _)| *n);
    found.into_iter().map(|(_, f)| f).collect()
}

pub fn write_pls(entries: &[(String, Option<f64>, String)]) -> String {
    let mut out = String::from("[playlist]\n");
    for (i, (file, seconds, title)) in entries.iter().enumerate() {
        out.push_str(&format!("File{n}={file}\nTitle{n}={}\nLength{n}={}\n", title.replace(['\n', '\r'], " "), seconds.map_or(-1, |s| s.round() as i64), n = i + 1));
    }
    out.push_str(&format!("NumberOfEntries={}\nVersion=2\n", entries.len()));
    out
}

/// A playlist file's text. M3U (not M3U8) is traditionally in the system's code page; text that isn't UTF-8 is read
/// as Latin-1.
pub fn read_text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("The playlist couldn't be read ({e})."))?;
    Ok(String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect()))
}

/// The one file in a list of dropped or chosen paths when it is a DJ set (an M3U or M3U8 with Limoniter's lines).
pub fn dj_set_in(paths: &[PathBuf]) -> Option<PathBuf> {
    let [one] = paths else { return None };
    let m3u = one.extension().is_some_and(|e| matches!(e.to_ascii_lowercase().to_str(), Some("m3u" | "m3u8")));
    (m3u && one.is_file() && read_text(one).is_ok_and(|t| crate::autodj_set::is_set(&t))).then(|| one.clone())
}

pub fn read_playlist_file(path: &Path) -> Result<Vec<String>, String> {
    let text = read_text(path)?;
    let base = path.parent().unwrap_or(Path::new(""));
    let pls = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pls"));
    Ok(if pls { parse_pls(&text, base) } else { parse_m3u(&text, base) })
}

pub fn write_playlist_file(path: &Path, entries: &[(String, Option<f64>, String)]) -> Result<(), String> {
    let pls = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pls"));
    std::fs::write(path, if pls { write_pls(entries) } else { write_m3u(entries) }).map_err(|e| crate::i18n::tf!("The playlist couldn't be saved ({e})."))
}

// ---------------------------------------------------------------------------------------------------------------
// Playlists

/// Which playlist LimAmp shows and plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRef {
    /// An Audioscape, by name: editing it here edits the Audioscape.
    Audioscape(String),
    /// One of LimAmp's own.
    Own(String),
}

impl ListRef {
    pub fn name(&self) -> &str {
        match self {
            ListRef::Audioscape(n) | ListRef::Own(n) => n,
        }
    }
}

/// LimAmp's own playlists, kept in a file of their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnLists {
    pub lists: Vec<(String, Vec<String>)>,
}

impl OwnLists {
    pub fn get(&self, name: &str) -> Option<&Vec<String>> {
        self.lists.iter().find(|(n, _)| n == name).map(|(_, f)| f)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Vec<String>> {
        self.lists.iter_mut().find(|(n, _)| n == name).map(|(_, f)| f)
    }

    #[cfg(test)]
    pub fn names(&self) -> Vec<String> {
        self.lists.iter().map(|(n, _)| n.clone()).collect()
    }

    /// A name not in use, from `wanted`.
    pub fn free_name(&self, wanted: &str, also_taken: &[String]) -> String {
        let base = clean(wanted);
        let base = if base.is_empty() { crate::i18n::tr("Playlist").to_string() } else { base };
        let taken = |n: &str| self.get(n).is_some() || also_taken.iter().any(|t| t == n);
        if !taken(&base) {
            return base;
        }
        (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or(base)
    }

    pub fn add(&mut self, wanted: &str, also_taken: &[String]) -> String {
        let name = self.free_name(wanted, also_taken);
        self.lists.push((name.clone(), Vec::new()));
        name
    }

    /// Renames; false if the new name is empty or taken.
    pub fn rename(&mut self, old: &str, new: &str, also_taken: &[String]) -> bool {
        let new = clean(new);
        if new.is_empty() || new == old || self.get(&new).is_some() || also_taken.contains(&new) {
            return false;
        }
        match self.lists.iter_mut().find(|(n, _)| n == old) {
            Some(entry) => {
                entry.0 = new;
                true
            }
            None => false,
        }
    }

    pub fn delete(&mut self, name: &str) {
        self.lists.retain(|(n, _)| n != name);
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (name, files) in &self.lists {
            out.push_str(&format!("[{name}]\n"));
            for f in files {
                out.push_str(&f.replace(['\n', '\r'], " "));
                out.push('\n');
            }
        }
        out
    }

    pub fn from_text(text: &str) -> OwnLists {
        let mut lists: Vec<(String, Vec<String>)> = Vec::new();
        for line in text.lines() {
            let line = line.trim_end();
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                lists.push((clean(name), Vec::new()));
            } else if !line.trim().is_empty()
                && let Some((_, files)) = lists.last_mut()
            {
                files.push(line.trim().to_string());
            }
        }
        OwnLists { lists }
    }
}

fn clean(name: &str) -> String {
    name.replace(['\t', '\n', '\r', '\u{1}', '[', ']'], " ").trim().to_string()
}

pub fn lists_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("limamp-playlists.txt"))
}

pub fn prefs_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("limamp.txt"))
}

/// Where the skins downloaded from the museum are kept, beside the settings.
pub fn skins_folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("limamp-skins"))
}

/// Where what the museum showed is kept for a week.
pub fn museum_cache_folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("limamp-museum"))
}

/// What can be done to a playlist from its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListOp {
    RemoveSelected,
    Crop,
    Clear,
    RemoveMissing,
    RemoveDuplicates,
    SelectAll,
    SelectNone,
    Invert,
    SortTitle,
    SortFile,
    SortPath,
    Reverse,
    Randomise,
}

/// Does `op` to `files` with the rows `selected`, naming each by `title`. Selected rows after: where they've gone.
pub fn apply(op: ListOp, files: &mut Vec<String>, selected: &mut BTreeSet<usize>, title: &dyn Fn(&str) -> String, seed: u64) {
    let keep = |files: &mut Vec<String>, selected: &mut BTreeSet<usize>, wanted: &dyn Fn(usize, &String) -> bool| {
        let marks: Vec<bool> = files.iter().enumerate().map(|(i, f)| wanted(i, f)).collect();
        let was: Vec<bool> = (0..files.len()).map(|i| selected.contains(&i)).collect();
        let mut i = 0;
        files.retain(|_| {
            i += 1;
            marks[i - 1]
        });
        *selected = was.iter().zip(&marks).filter(|(_, m)| **m).enumerate().filter(|(_, (s, _))| **s).map(|(n, _)| n).collect();
    };
    match op {
        ListOp::RemoveSelected => {
            let sel = selected.clone();
            keep(files, selected, &|i, _| !sel.contains(&i));
            selected.clear();
        }
        ListOp::Crop => {
            let sel = selected.clone();
            keep(files, selected, &|i, _| sel.contains(&i));
        }
        ListOp::Clear => {
            files.clear();
            selected.clear();
        }
        ListOp::RemoveMissing => keep(files, selected, &|_, f| Path::new(f).is_file()),
        ListOp::RemoveDuplicates => {
            let mut seen = HashSet::new();
            let wanted: Vec<bool> = files.iter().map(|f| seen.insert(f.clone())).collect();
            keep(files, selected, &|i, _| wanted[i]);
        }
        ListOp::SelectAll => *selected = (0..files.len()).collect(),
        ListOp::SelectNone => selected.clear(),
        ListOp::Invert => *selected = (0..files.len()).filter(|i| !selected.contains(i)).collect(),
        ListOp::SortTitle | ListOp::SortFile | ListOp::SortPath | ListOp::Reverse | ListOp::Randomise => {
            match op {
                ListOp::SortTitle => files.sort_by_cached_key(|f| title(f).to_lowercase()),
                ListOp::SortFile => files.sort_by_cached_key(|f| Path::new(f).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()),
                ListOp::SortPath => files.sort_by_cached_key(|f| f.to_lowercase()),
                ListOp::Reverse => files.reverse(),
                _ => {
                    let mut s = seed | 1;
                    for i in (1..files.len()).rev() {
                        s ^= s << 13;
                        s ^= s >> 7;
                        s ^= s << 17;
                        files.swap(i, (s % (i as u64 + 1)) as usize);
                    }
                }
            }
            // The selection is by place, so it's let go: rows that have moved aren't the ones that were chosen.
            selected.clear();
        }
    }
}

/// After the list is sorted, reversed or randomised: the tracks the mix starts and ends with go back to the first and
/// last places, the others keeping the order they were put in.
pub fn keep_ends(files: &mut Vec<String>, start: Option<&str>, end: Option<&str>) {
    if let Some(start) = start
        && let Some(at) = files.iter().position(|f| f == start)
    {
        let track = files.remove(at);
        files.insert(0, track);
    }
    if let Some(end) = end
        && start != Some(end)
        && let Some(at) = files.iter().position(|f| f == end)
    {
        let track = files.remove(at);
        files.push(track);
    }
}

/// Adds files that aren't there already; how many were added.
pub fn add_files(files: &mut Vec<String>, more: Vec<String>) -> usize {
    let mut added = 0;
    for f in more {
        if !files.contains(&f) {
            files.push(f);
            added += 1;
        }
    }
    added
}

/// Moves the row `from` to `to`, and says where it ended up.
pub fn move_row(files: &mut Vec<String>, from: usize, to: usize) -> usize {
    if from >= files.len() {
        return from;
    }
    let to = to.min(files.len() - 1);
    let f = files.remove(from);
    files.insert(to, f);
    to
}

/// The row to jump to for what's been typed: the first title (after `after`, round to the top) starting with it, or
/// else the first with it somewhere in.
pub fn jump_match(titles: &[String], typed: &str, after: Option<usize>) -> Option<usize> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() || titles.is_empty() {
        return None;
    }
    let order: Vec<usize> = { let s = after.map_or(0, |a| (a + 1) % titles.len()); (0..titles.len()).map(|i| (s + i) % titles.len()).collect() };
    order.iter().copied().find(|&i| titles[i].to_lowercase().starts_with(&typed)).or_else(|| order.iter().copied().find(|&i| titles[i].to_lowercase().contains(&typed)))
}

/// "3:07", or "1:02:03" past an hour.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The total of the lengths known, as "3:07" and how many aren't known.
pub fn total(lengths: &[Option<f64>]) -> (f64, usize) {
    (lengths.iter().flatten().sum(), lengths.iter().filter(|l| l.is_none()).count())
}

// ---------------------------------------------------------------------------------------------------------------
// What a track says about itself, found in the background

/// What the playlist shows of a track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    pub seconds: Option<f64>,
    pub kbps: u32,
    pub khz: u32,
    pub stereo: bool,
}

impl TrackInfo {
    /// "Artist - Title", or just the title.
    pub fn display(&self) -> String {
        if self.artist.trim().is_empty() { self.title.clone() } else { format!("{} - {}", self.artist.trim(), self.title) }
    }
}

/// Opens the file as the player would, and reads what it says. Slow for a big file: it runs in a thread.
pub fn probe(path: &Path) -> Option<TrackInfo> {
    let source = crate::theme_audio::open_file(path, 44_100, None).ok()?;
    let about = source.about();
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    let kbps = about.seconds.filter(|s| *s > 0.5).map_or(0, |s| (size as f64 * 8.0 / s / 1000.0).round() as u32);
    Some(TrackInfo { title: about.title, artist: about.artist, seconds: about.seconds, kbps, khz: (about.rate.max(1) as f32 / 1000.0).round() as u32, stereo: about.channels != 1 })
}

/// Reads tracks' details one by one in a thread, and remembers them.
pub struct Prober {
    cache: HashMap<String, Option<TrackInfo>>,
    /// Titles and artists as they've just been edited in a file's tags in a tab, shown in place of the file's own.
    renamed: HashMap<String, (String, String)>,
    asked: HashSet<String>,
    ask: Sender<String>,
    answers: Receiver<(String, Option<TrackInfo>)>,
}

impl Default for Prober {
    fn default() -> Self {
        let (ask, wanted) = std::sync::mpsc::channel::<String>();
        let (reply, answers) = std::sync::mpsc::channel();
        // A thread that can't be made leaves the lengths unknown: nothing else depends on it.
        let _ = std::thread::Builder::new().name("limamp-details".into()).spawn(move || {
            for file in wanted {
                let info = probe(Path::new(&file));
                if reply.send((file, info)).is_err() {
                    break;
                }
            }
        });
        Prober { cache: HashMap::new(), renamed: HashMap::new(), asked: HashSet::new(), ask, answers }
    }
}

impl Prober {
    /// Takes in what the thread has found.
    pub fn collect(&mut self) -> bool {
        let mut any = false;
        while let Ok((file, info)) = self.answers.try_recv() {
            self.cache.insert(file, info);
            any = true;
        }
        any
    }

    /// What's known of a file; the first time it's asked for, it's put in the queue.
    pub fn get(&mut self, file: &str) -> Option<&TrackInfo> {
        if !self.cache.contains_key(file) && self.asked.insert(file.to_string()) {
            let _ = self.ask.send(file.to_string());
        }
        self.cache.get(file).and_then(|i| i.as_ref())
    }

    pub fn waiting(&self) -> bool {
        self.asked.len() > self.cache.len()
    }

    /// A file's title and artist as they've just been edited in its tags, shown at once in the list and as it plays.
    pub fn retitle(&mut self, file: &str, title: &str, artist: &str) {
        self.renamed.insert(file.to_string(), (title.trim().to_string(), artist.trim().to_string()));
    }

    /// The title and artist edited for a file, if they have been.
    pub fn renamed(&self, file: &str) -> Option<&(String, String)> {
        self.renamed.get(file)
    }

    /// The files with an edited title or artist.
    pub fn renamed_files(&self) -> Vec<String> {
        self.renamed.keys().cloned().collect()
    }

    /// Forgets what was edited for a file and what was read of it, so it's read again (its tab closed, perhaps unsaved).
    pub fn forget(&mut self, file: &str) {
        self.renamed.remove(file);
        self.cache.remove(file);
        self.asked.remove(file);
    }
}

/// How a file is named when nothing is known of it: its name without the ending.
pub fn plain_title(file: &str) -> String {
    Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file.to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// What LimAmp keeps

/// The three windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Main = 0,
    Equaliser = 1,
    Playlist = 2,
}

pub const PARTS: [Part; 3] = [Part::Main, Part::Equaliser, Part::Playlist];

/// Where LimAmp is: floating in Limoniter's window as three small windows, or docked in a panel at a side or the bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dock {
    #[default]
    Floating,
    Left,
    Right,
    Bottom,
}

impl Dock {
    pub fn id(self) -> &'static str {
        match self {
            Dock::Floating => "floating",
            Dock::Left => "left",
            Dock::Right => "right",
            Dock::Bottom => "bottom",
        }
    }

    pub fn from_id(id: &str) -> Dock {
        match id {
            "left" => Dock::Left,
            "right" => Dock::Right,
            "bottom" => Dock::Bottom,
            _ => Dock::Floating,
        }
    }
}

/// The least a docked playlist is tall (the frame's top and bottom and two rows).
pub const PLAYLIST_LEAST: f32 = 116.0;

/// The width of a side panel for windows `content` points wide: that, up to the next whole screen pixel.
pub fn panel_width(content: f32, pixels_per_point: f32) -> f32 {
    let ppp = pixels_per_point.max(0.1);
    (content * ppp - 0.001).ceil() / ppp
}

/// Where the three parts sit in a panel whose inside is `area`. `sizes` are each part's own size (none if not shown).
/// At a side they stack, main, equaliser, playlist, the playlist taking the width and what height is left; at the
/// bottom the main window and the equaliser sit side by side and the playlist takes the rest of the width, as tall
/// as the panel. A floating LimAmp has no layout here.
pub fn dock_layout(dock: Dock, area: Box2, sizes: [Option<(f32, f32)>; 3], playlist_shaded: bool) -> [Option<Box2>; 3] {
    let mut out = [None; 3];
    match dock {
        Dock::Floating => {}
        Dock::Left | Dock::Right => {
            let mut y = area.y;
            for part in [Part::Main, Part::Equaliser] {
                if let Some((w, h)) = sizes[part as usize] {
                    out[part as usize] = Some(Box2::new(area.x, y, w, h));
                    y += h;
                }
            }
            if sizes[2].is_some() {
                let h = if playlist_shaded { 14.0 } else { (area.bottom() - y).max(PLAYLIST_LEAST) };
                out[2] = Some(Box2::new(area.x, y, area.w.max(1.0), h));
            }
        }
        Dock::Bottom => {
            let mut x = area.x;
            for part in [Part::Main, Part::Equaliser] {
                if let Some((w, h)) = sizes[part as usize] {
                    out[part as usize] = Some(Box2::new(x, area.y, w, h));
                    x += w;
                }
            }
            if sizes[2].is_some() {
                let h = if playlist_shaded { 14.0 } else { area.h.max(PLAYLIST_LEAST) };
                out[2] = Some(Box2::new(x, area.y, (area.right() - x).max(275.0), h));
            }
        }
    }
    out
}

/// Everything LimAmp keeps beside the settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// LimAmp's windows are showing.
    pub open: bool,
    pub volume: u8,
    /// -100 (left) to 100 (right).
    pub balance: i8,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub eq: limamp_eq::Settings,
    pub presets: Vec<Preset>,
    /// The `.wsz` of a classic skin the person chose; none is LimAmp's own.
    pub skin: Option<String>,
    pub double: bool,
    pub shade: [bool; 3],
    /// Whether the equaliser and playlist windows show (the main window shows with LimAmp).
    pub shown: [bool; 3],
    pub pos: [Option<(f32, f32)>; 3],
    /// The playlist window's height, in rows of the frame's tiles (29 points each).
    pub tiles: u8,
    pub vis: Mode,
    /// The time shows what's left.
    pub remaining: bool,
    pub list: ListRef,
    /// The track last played in the list, to start from.
    pub last: String,
    /// Floating windows, or docked in a panel (and at which side).
    pub dock: Dock,
    /// The side it was last docked at (where "dock" goes from floating).
    pub side: Dock,
    /// Whether skins the museum marks NSFW are left out, allowed or the only ones (for browsing and searching).
    pub nsfw: crate::limamp_museum::Nsfw,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { open: false, volume: 80, balance: 0, shuffle: false, repeat: Repeat::None, eq: limamp_eq::Settings::default(), presets: Vec::new(), skin: None, double: false, shade: [false; 3], shown: [true; 3], pos: [None; 3], tiles: 4, vis: Mode::Analyser, remaining: false, list: ListRef::Own(String::new()), last: String::new(), dock: Dock::Right, side: Dock::Right, nsfw: crate::limamp_museum::Nsfw::No }
    }
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

impl Prefs {
    pub fn to_text(&self) -> String {
        let mut o = String::new();
        let mut put = |k: &str, v: String| o.push_str(&format!("{k} = {v}\n"));
        put("open", yes(self.open).into());
        put("volume", self.volume.to_string());
        put("balance", self.balance.to_string());
        put("shuffle", yes(self.shuffle).into());
        put("repeat", match self.repeat { Repeat::None => "none", Repeat::List => "list", Repeat::Track => "track" }.into());
        put("eq_on", yes(self.eq.on).into());
        put("eq_auto", yes(self.eq.auto).into());
        put("eq_preamp", format!("{:.1}", self.eq.preamp));
        put("eq_gains", self.eq.gains.iter().map(|g| format!("{g:.1}")).collect::<Vec<_>>().join(" "));
        for p in &self.presets {
            put("preset", limamp_eq::preset_to_line(p));
        }
        put("skin", self.skin.clone().unwrap_or_default().replace(['\n', '\r'], " "));
        put("double", yes(self.double).into());
        put("shade", self.shade.map(yes).join(" "));
        put("shown", self.shown.map(yes).join(" "));
        for (i, p) in self.pos.iter().enumerate() {
            if let Some((x, y)) = p {
                put(&format!("pos{i}"), format!("{x:.0} {y:.0}"));
            }
        }
        put("tiles", self.tiles.to_string());
        put("vis", self.vis.id().into());
        put("remaining", yes(self.remaining).into());
        put("list", match &self.list { ListRef::Audioscape(n) => format!("audioscape:{n}"), ListRef::Own(n) => format!("own:{n}") }.replace(['\n', '\r'], " "));
        put("last", self.last.replace(['\n', '\r'], " "));
        put("dock", self.dock.id().into());
        put("side", self.side.id().into());
        put("nsfw", self.nsfw.id().into());
        o
    }

    pub fn from_text(text: &str) -> Prefs {
        let mut p = Prefs::default();
        let flag = |v: &str| matches!(v, "yes" | "true");
        let flags = |v: &str, now: [bool; 3]| {
            let f: Vec<bool> = v.split_whitespace().map(flag).collect();
            if f.len() == 3 { [f[0], f[1], f[2]] } else { now }
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "open" => p.open = flag(v),
                "volume" => p.volume = v.parse::<i32>().map_or(p.volume, |n| n.clamp(0, 100) as u8),
                "balance" => p.balance = v.parse::<i32>().map_or(0, |n| n.clamp(-100, 100) as i8),
                "shuffle" => p.shuffle = flag(v),
                "repeat" => p.repeat = match v { "none" => Repeat::None, "track" => Repeat::Track, _ => Repeat::List },
                "eq_on" => p.eq.on = flag(v),
                "eq_auto" => p.eq.auto = flag(v),
                "eq_preamp" => p.eq.preamp = v.parse::<f32>().map_or(0.0, |g| g.clamp(-limamp_eq::RANGE, limamp_eq::RANGE)),
                "eq_gains" => {
                    for (g, n) in p.eq.gains.iter_mut().zip(v.split_whitespace()) {
                        *g = n.parse::<f32>().map_or(0.0, |g| g.clamp(-limamp_eq::RANGE, limamp_eq::RANGE));
                    }
                }
                "preset" => p.presets.extend(limamp_eq::preset_from_line(v)),
                "skin" => p.skin = Some(v.to_string()).filter(|s| !s.is_empty()),
                "double" => p.double = flag(v),
                "shade" => p.shade = flags(v, p.shade),
                "shown" => p.shown = flags(v, p.shown),
                "tiles" => p.tiles = v.parse::<u8>().map_or(4, |n| n.clamp(2, 12)),
                "vis" => p.vis = Mode::from_id(v),
                "remaining" => p.remaining = flag(v),
                "list" => {
                    p.list = match v.split_once(':') {
                        Some(("audioscape", n)) => ListRef::Audioscape(n.to_string()),
                        Some(("own", n)) => ListRef::Own(n.to_string()),
                        _ => p.list.clone(),
                    }
                }
                "last" => p.last = v.to_string(),
                "dock" => p.dock = Dock::from_id(v),
                "nsfw" => p.nsfw = crate::limamp_museum::Nsfw::from_id(v),
                "side" => p.side = Some(Dock::from_id(v)).filter(|d| *d != Dock::Floating).unwrap_or(Dock::Right),
                _ => {
                    if let Some(i) = k.strip_prefix("pos").and_then(|i| i.parse::<usize>().ok()).filter(|i| *i < 3) {
                        let n: Vec<f32> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                        if n.len() == 2 {
                            p.pos[i] = Some((n[0], n[1]));
                        }
                    }
                }
            }
        }
        p
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The windows snapping together

/// A window's place and size, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Box2 {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Box2 {
        Box2 { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    fn overlaps_x(&self, o: &Box2) -> bool {
        self.x < o.right() && o.x < self.right()
    }

    fn overlaps_y(&self, o: &Box2) -> bool {
        self.y < o.bottom() && o.y < self.bottom()
    }

    /// Whether two boxes touch along an edge (within a point).
    pub fn touches(&self, o: &Box2) -> bool {
        ((self.bottom() - o.y).abs() <= 1.0 || (o.bottom() - self.y).abs() <= 1.0) && self.overlaps_x(o) || ((self.right() - o.x).abs() <= 1.0 || (o.right() - self.x).abs() <= 1.0) && self.overlaps_y(o)
    }
}

/// The windows that move with `start`: those touching it, and those touching them. Dragging the main window takes
/// all that are docked to it; dragging another takes the ones docked to it without going back through the main one.
pub fn group(boxes: &[Option<Box2>; 3], start: usize) -> Vec<usize> {
    let mut found = vec![start];
    let mut i = 0;
    while i < found.len() {
        let at = found[i];
        for (j, other) in boxes.iter().enumerate() {
            if let (Some(a), Some(b)) = (boxes[at], other)
                && !found.contains(&j)
                && a.touches(b)
                && !(j == 0 && start != 0)
            {
                found.push(j);
            }
        }
        i += 1;
    }
    found.sort_unstable();
    found
}

/// How far to move a group by `delta` so that its edges snap to those of `others` and of `bounds` when within
/// `reach`; the delta adjusted.
pub fn snap(moving: &[Box2], others: &[Box2], bounds: Box2, delta: (f32, f32), reach: f32) -> (f32, f32) {
    let mut best_x: Option<f32> = None;
    let mut best_y: Option<f32> = None;
    let consider = |slot: &mut Option<f32>, gap: f32| {
        if gap.abs() <= reach && slot.is_none_or(|b| gap.abs() < b.abs()) {
            *slot = Some(gap);
        }
    };
    for m in moving {
        let m = Box2::new(m.x + delta.0, m.y + delta.1, m.w, m.h);
        // The screen's edges, from inside.
        consider(&mut best_x, bounds.x - m.x);
        consider(&mut best_x, bounds.right() - m.right());
        consider(&mut best_y, bounds.y - m.y);
        consider(&mut best_y, bounds.bottom() - m.bottom());
        for o in others {
            // Only edges that face each other, and only if the boxes are near enough along the other axis.
            let near_y = m.y < o.bottom() + 2.0 * reach && o.y < m.bottom() + 2.0 * reach;
            let near_x = m.x < o.right() + 2.0 * reach && o.x < m.right() + 2.0 * reach;
            if near_y {
                consider(&mut best_x, o.x - m.right());
                consider(&mut best_x, o.right() - m.x);
                // Lined up with its left or right edge, when the two are one above the other.
                if m.right() > o.x && o.right() > m.x {
                    consider(&mut best_x, o.x - m.x);
                    consider(&mut best_x, o.right() - m.right());
                }
            }
            if near_x {
                consider(&mut best_y, o.y - m.bottom());
                consider(&mut best_y, o.bottom() - m.y);
                if m.bottom() > o.y && o.bottom() > m.y {
                    consider(&mut best_y, o.y - m.y);
                    consider(&mut best_y, o.bottom() - m.bottom());
                }
            }
        }
    }
    (delta.0 + best_x.unwrap_or(0.0), delta.1 + best_y.unwrap_or(0.0))
}

/// Keeps a box on the screen, at least `keep` points of it showing.
pub fn on_screen(b: Box2, bounds: Box2, keep: f32) -> (f32, f32) {
    (b.x.clamp(bounds.x - b.w + keep, bounds.right() - keep), b.y.clamp(bounds.y, (bounds.bottom() - keep).max(bounds.y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(f: &str) -> String {
        plain_title(f)
    }

    #[test]
    fn m3u_and_pls_round_trip_and_resolve_relative_paths() {
        let base = Path::new("/music/set");
        let m3u = "#EXTM3U\n#EXTINF:12,Hello\nsong one.mp3\n\n/abs/two.ogg\n..\\up\\three.wav\n";
        let files = parse_m3u(m3u, base);
        // A relative one is joined to the playlist's folder with the system's own slashes.
        let j = |p: &str| base.join(p.replace('/', std::path::MAIN_SEPARATOR_STR)).to_string_lossy().into_owned();
        assert_eq!(files, vec![j("song one.mp3"), "/abs/two.ogg".into(), j("../up/three.wav")]);
        let entries: Vec<(String, Option<f64>, String)> = vec![("/a/x.mp3".into(), Some(61.4), "X".into()), ("/a/y.mp3".into(), None, "Y".into())];
        assert_eq!(parse_m3u(&write_m3u(&entries), base), vec!["/a/x.mp3", "/a/y.mp3"]);
        let pls = write_pls(&entries);
        assert!(pls.contains("NumberOfEntries=2") && pls.contains("Length1=61") && pls.contains("Length2=-1"));
        assert_eq!(parse_pls(&pls, base), vec!["/a/x.mp3", "/a/y.mp3"]);
        // Out of order, and a different case.
        assert_eq!(parse_pls("[playlist]\nfile2=b.mp3\nFILE1=a.mp3\n", base), vec![j("a.mp3"), j("b.mp3")]);
    }

    #[test]
    fn playlist_files_are_read_and_written_by_their_ending() {
        let dir = std::env::temp_dir().join(format!("limamp-lists-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let entries = vec![("/q/a.mp3".to_string(), Some(5.0), "A".to_string())];
        for name in ["a.m3u", "a.m3u8", "a.pls"] {
            let p = dir.join(name);
            write_playlist_file(&p, &entries).unwrap();
            assert_eq!(read_playlist_file(&p).unwrap(), vec!["/q/a.mp3"], "{name}");
        }
        assert!(read_playlist_file(&dir.join("none.m3u")).is_err());
    }

    #[test]
    fn own_lists_are_named_renamed_deleted_and_kept() {
        let mut l = OwnLists::default();
        let a = l.add("Road", &["Road".to_string()]);
        assert_eq!(a, "Road 2");
        let b = l.add("Chill", &[]);
        l.get_mut(&b).unwrap().extend(["/x/1.mp3".to_string(), "/x/2.mp3".to_string()]);
        assert!(!l.rename("Chill", "Road 2", &[]));
        assert!(!l.rename("Chill", "Audio", &["Audio".to_string()]));
        assert!(l.rename("Chill", "Calm", &[]));
        let back = OwnLists::from_text(&l.to_text());
        assert_eq!(back, l);
        assert_eq!(back.get("Calm").unwrap().len(), 2);
        l.delete("Calm");
        assert_eq!(l.names(), vec!["Road 2"]);
    }

    #[test]
    fn randomising_keeps_the_start_and_end_tracks_in_their_places() {
        let names: Vec<String> = (0..12).map(|i| format!("t{i}.mp3")).collect();
        for seed in 1..40 {
            let mut files = names.clone();
            let mut sel = BTreeSet::new();
            apply(ListOp::Randomise, &mut files, &mut sel, &|f| f.to_string(), seed);
            keep_ends(&mut files, Some("t5.mp3"), Some("t2.mp3"));
            assert_eq!(files.first().map(String::as_str), Some("t5.mp3"));
            assert_eq!(files.last().map(String::as_str), Some("t2.mp3"));
            assert_eq!(files.len(), 12);
        }
        // Only a start, a track no longer in the list, or the same track for both, are all fine.
        let mut files = names.clone();
        keep_ends(&mut files, Some("t3.mp3"), Some("gone.mp3"));
        assert_eq!(files[0], "t3.mp3");
        assert_eq!(files.last().unwrap(), "t11.mp3");
        let mut files = names.clone();
        keep_ends(&mut files, Some("t3.mp3"), Some("t3.mp3"));
        assert_eq!(files[0], "t3.mp3");
    }

    #[test]
    fn list_operations_keep_the_selection_on_the_right_rows() {
        let mut files: Vec<String> = ["/m/d.mp3", "/m/a.mp3", "/m/c.mp3", "/m/b.mp3"].map(String::from).to_vec();
        let mut sel: BTreeSet<usize> = [1, 3].into();
        apply(ListOp::Crop, &mut files, &mut sel, &titles, 1);
        assert_eq!(files, vec!["/m/a.mp3", "/m/b.mp3"]);
        assert_eq!(sel, [0, 1].into());
        apply(ListOp::Invert, &mut files, &mut sel, &titles, 1);
        assert!(sel.is_empty());
        let mut files: Vec<String> = ["/m/d.mp3", "/m/a.mp3", "/m/c.mp3"].map(String::from).to_vec();
        let mut sel: BTreeSet<usize> = [0, 2].into();
        apply(ListOp::RemoveSelected, &mut files, &mut sel, &titles, 1);
        assert_eq!(files, vec!["/m/a.mp3"]);
        files.extend(["/m/z.mp3", "/m/b.mp3", "/m/z.mp3"].map(String::from));
        apply(ListOp::RemoveDuplicates, &mut files, &mut sel, &titles, 1);
        apply(ListOp::SortTitle, &mut files, &mut sel, &titles, 1);
        assert_eq!(files, vec!["/m/a.mp3", "/m/b.mp3", "/m/z.mp3"]);
        apply(ListOp::Reverse, &mut files, &mut sel, &titles, 1);
        assert_eq!(files[0], "/m/z.mp3");
        apply(ListOp::Randomise, &mut files, &mut sel, &titles, 99);
        assert_eq!(files.len(), 3);
        apply(ListOp::RemoveMissing, &mut files, &mut sel, &titles, 1);
        assert!(files.is_empty());
        let mut f = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(move_row(&mut f, 0, 2), 2);
        assert_eq!(f, vec!["b", "c", "a"]);
        assert_eq!(add_files(&mut f, vec!["a".into(), "d".into()]), 1);
    }

    #[test]
    fn jumping_by_typing_prefers_a_start_and_goes_round() {
        let t: Vec<String> = ["Alpha", "Beta", "Alps", "Gamma beta"].map(String::from).to_vec();
        assert_eq!(jump_match(&t, "al", None), Some(0));
        assert_eq!(jump_match(&t, "al", Some(0)), Some(2));
        assert_eq!(jump_match(&t, "al", Some(2)), Some(0));
        assert_eq!(jump_match(&t, "amm", None), Some(3), "inside the title if nothing starts with it");
        assert_eq!(jump_match(&t, "zzz", None), None);
        assert_eq!(clock(187.4), "3:07");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(total(&[Some(10.0), None, Some(5.5)]), (15.5, 1));
    }

    #[test]
    fn prefs_round_trip_and_survive_junk() {
        let mut p = Prefs { open: true, volume: 55, balance: -30, shuffle: true, repeat: Repeat::Track, double: true, vis: Mode::Scope, ..Prefs::default() };
        p.eq.gains[3] = -4.5;
        p.eq.preamp = 3.0;
        p.eq.auto = true;
        p.presets.push(limamp_eq::builtin_presets().remove(2));
        p.skin = Some("/skins/a.wsz".into());
        p.shade = [true, false, true];
        p.pos[1] = Some((10.0, 200.0));
        p.list = ListRef::Audioscape("Calm".into());
        p.last = "/m/a.mp3".into();
        p.dock = Dock::Bottom;
        p.side = Dock::Left;
        p.nsfw = crate::limamp_museum::Nsfw::Only;
        assert_eq!(Prefs::from_text(&p.to_text()), p);
        assert_eq!(Prefs::from_text("volume = 999\nbalance = x\nnonsense\nshade = yes\n").volume, 100);
        assert_eq!(Prefs::from_text(""), Prefs::default());
    }

    #[test]
    fn docked_layouts_follow_the_panel() {
        let sizes = [Some((275.0, 116.0)), Some((275.0, 116.0)), Some((275.0, 174.0))];
        // At a side the three stack, the playlist taking the width and the height left.
        let side = dock_layout(Dock::Right, Box2::new(1000.0, 50.0, 300.0, 600.0), sizes, false);
        assert_eq!(side[0], Some(Box2::new(1000.0, 50.0, 275.0, 116.0)));
        assert_eq!(side[1], Some(Box2::new(1000.0, 166.0, 275.0, 116.0)));
        assert_eq!(side[2], Some(Box2::new(1000.0, 282.0, 300.0, 368.0)));
        // A panel too short keeps the playlist at its least height.
        let short = dock_layout(Dock::Left, Box2::new(0.0, 0.0, 275.0, 250.0), sizes, false);
        assert_eq!(short[2].map(|b| b.h), Some(PLAYLIST_LEAST));
        // At the bottom the player and equaliser sit side by side and the playlist has the rest, as tall as the panel.
        let bottom = dock_layout(Dock::Bottom, Box2::new(0.0, 600.0, 1000.0, 130.0), sizes, false);
        assert_eq!(bottom[0], Some(Box2::new(0.0, 600.0, 275.0, 116.0)));
        assert_eq!(bottom[1], Some(Box2::new(275.0, 600.0, 275.0, 116.0)));
        assert_eq!(bottom[2], Some(Box2::new(550.0, 600.0, 450.0, 130.0)));
        // A hidden equaliser leaves the playlist next to the player.
        let no_eq = dock_layout(Dock::Bottom, Box2::new(0.0, 600.0, 1000.0, 130.0), [sizes[0], None, sizes[2]], false);
        assert_eq!((no_eq[1], no_eq[2].map(|b| b.x)), (None, Some(275.0)));
        // A shaded playlist is a thin strip.
        assert_eq!(dock_layout(Dock::Left, Box2::new(0.0, 0.0, 275.0, 700.0), sizes, true)[2].map(|b| b.h), Some(14.0));
        assert_eq!(dock_layout(Dock::Floating, Box2::new(0.0, 0.0, 275.0, 700.0), sizes, false), [None; 3]);
        assert_eq!(Dock::from_id(Dock::Left.id()), Dock::Left);
        assert_eq!(Dock::from_id("nonsense"), Dock::Floating);
    }

    #[test]
    fn stacked_windows_move_as_one_and_snap() {
        let main = Box2::new(100.0, 100.0, 275.0, 116.0);
        let eq = Box2::new(100.0, 216.0, 275.0, 116.0);
        let pl = Box2::new(100.0, 332.0, 275.0, 116.0);
        let apart = Box2::new(600.0, 100.0, 275.0, 116.0);
        assert_eq!(group(&[Some(main), Some(eq), Some(pl)], 0), vec![0, 1, 2]);
        assert_eq!(group(&[Some(main), Some(eq), Some(pl)], 1), vec![1, 2], "the equaliser takes what's under it, not the main window");
        assert_eq!(group(&[Some(main), Some(eq), Some(apart)], 0), vec![0, 1]);
        assert_eq!(group(&[Some(main), None, Some(pl)], 0), vec![0]);
        // A window dragged near another's edge snaps to it.
        let bounds = Box2::new(0.0, 0.0, 1280.0, 720.0);
        let d = snap(&[apart], &[main], bounds, (-215.0, 7.0), 10.0);
        assert_eq!(d, (-225.0, 0.0), "against the right of the main window, and level with its top");
        // Far from everything: left alone.
        assert_eq!(snap(&[apart], &[main], bounds, (50.0, 50.0), 10.0), (50.0, 50.0));
        // The screen's edge.
        assert_eq!(snap(&[main], &[], bounds, (-95.0, 0.0), 10.0).0, -100.0);
        let (x, y) = on_screen(Box2::new(5000.0, -50.0, 275.0, 116.0), bounds, 40.0);
        assert_eq!((x, y), (1240.0, 0.0));
    }

    #[test]
    fn a_real_sound_file_is_probed_for_its_length() {
        let rate = 8000u32;
        let frames: Vec<f32> = (0..rate * 2).flat_map(|i| { let v = (i as f32 * 0.05).sin() * 0.3; [v, v] }).collect();
        let dir = std::env::temp_dir().join(format!("limamp-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two.wav");
        std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
        let info = probe(&path).expect("a WAV is read");
        assert!((info.seconds.unwrap() - 2.0).abs() < 0.05, "{:?}", info.seconds);
        assert_eq!(info.khz, 8);
        assert!(info.stereo && info.kbps > 100);
        assert_eq!(info.display(), "two");
        let mut prober = Prober::default();
        assert!(prober.get(&path.to_string_lossy()).is_none(), "not yet");
        for _ in 0..200 {
            if prober.collect() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(prober.get(&path.to_string_lossy()).is_some_and(|i| i.seconds.is_some()));
        assert_eq!(expand(std::slice::from_ref(&dir)).len(), 1);
    }
}

//! A DJ set: an ordinary extended M3U8 playlist that any player plays in order, with Limoniter's own comment lines
//! in it. They carry what Auto DJ was told about the playlist (the choice, the start and end, tracks kept in their
//! places or together, the shape of the set) and what the person set by hand for each track (its transition, level,
//! tempo, first downbeat and key). A player that doesn't know the lines skips them, as every M3U reader skips
//! comments; a newer Limoniter's lines this one doesn't know are skipped the same way.
//!
//! Every line starts `#LIMONITER-DJ` and a word. The first few say things about the whole set (`version`, `choice`,
//! `shape`); the rest come just before the track they are about, so the file still means the right thing if someone
//! moves a track by hand in a text editor (`start`, `end`, `pin`, `group`, `hand`).

use crate::autodj::Choice;
use crate::autodj_pairs::Ends;
use crate::autodj_rules::{Shape, Wishes};
use crate::autodj_store::{line_kind, tidy_line};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What starts each of Limoniter's lines.
pub const PREFIX: &str = "#LIMONITER-DJ";

/// The version this Limoniter writes. Lines of a newer version are read as far as they are understood.
pub const VERSION: u32 = 1;

/// One track of a set to be written.
pub struct Entry {
    pub file: String,
    pub seconds: Option<f64>,
    pub title: String,
}

/// Everything a set holds, to be written.
pub struct Set {
    pub entries: Vec<Entry>,
    pub choice: Choice,
    pub ends: Ends,
    pub wishes: Wishes,
    /// Each track's by-hand lines (tidy: see `autodj_store::hand_lines`), by file.
    pub hands: HashMap<String, Vec<String>>,
}

/// A path as the set writes it: relative to the set's folder (with forward slashes, which every system reads) when
/// it is inside it, whole otherwise.
fn written_path(file: &str, base: &Path) -> String {
    match Path::new(file).strip_prefix(base) {
        Ok(rest) if !base.as_os_str().is_empty() && !rest.as_os_str().is_empty() => rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"),
        _ => file.to_string(),
    }
}

fn plain(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

/// The text of a DJ set saved beside `base` (the folder the file goes in).
pub fn write(set: &Set, base: &Path) -> String {
    let mut out = String::from("#EXTM3U\n");
    let line = |out: &mut String, words: String| out.push_str(&format!("{PREFIX} {words}\n"));
    line(&mut out, format!("version {VERSION}"));
    let c = set.choice;
    let yes = |b: bool| if b { "yes" } else { "no" };
    line(&mut out, format!("choice mode={} level={} whole={} smooth={} tempo={:.1}", c.mode.word(), yes(c.level), yes(c.whole), c.smooth.map_or("auto".to_string(), |s| format!("{s:.1}")), c.tempo));
    if set.wishes.shape != Shape::Steady {
        line(&mut out, format!("shape {}", set.wishes.shape.word()));
    }
    let mut done: Vec<&str> = Vec::new();
    for e in &set.entries {
        // A track in the playlist twice has its settings written at the first place only.
        let first = !done.contains(&e.file.as_str());
        if first {
            done.push(&e.file);
            if set.ends.start.as_deref() == Some(e.file.as_str()) {
                line(&mut out, "start".to_string());
            }
            if set.ends.end.as_deref() == Some(e.file.as_str()) {
                line(&mut out, "end".to_string());
            }
            if let Some(place) = set.wishes.pin_of(&e.file) {
                line(&mut out, format!("pin {}", place + 1));
            }
            if let Some(g) = set.wishes.group_of(&e.file) {
                let at = set.wishes.groups[g].iter().position(|f| *f == e.file).unwrap_or(0);
                line(&mut out, format!("group {} {}", g + 1, at + 1));
            }
            for hand in set.hands.get(&e.file).into_iter().flatten() {
                line(&mut out, format!("hand {hand}"));
            }
        }
        out.push_str(&format!("#EXTINF:{},{}\n{}\n", e.seconds.map_or(-1, |s| s.round() as i64), plain(&e.title), plain(&written_path(&e.file, base))));
    }
    out
}

/// One track read from a set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// Where the set says it is (a relative path made whole from the set's folder).
    pub file: String,
    pub start: bool,
    pub end: bool,
    /// The place (from 0) it is kept at.
    pub pin: Option<usize>,
    /// The group it is in, and its place in the group (both from 0).
    pub group: Option<(usize, usize)>,
    /// Its by-hand lines, tidy.
    pub hands: Vec<String>,
}

/// What a set holds, as read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub tracks: Vec<Track>,
    pub choice: Option<Choice>,
    pub shape: Shape,
    /// The version of the newest line understood in the file's own words (0 when no `version` line was there).
    pub version: u32,
}

/// Whether a playlist's text has Limoniter's lines in it.
pub fn is_set(text: &str) -> bool {
    text.lines().any(|l| rest_of(l).is_some())
}

/// What follows the prefix on a line, if the line has it.
fn rest_of(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('\u{feff}').trim().strip_prefix(PREFIX)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

fn choice_from(words: &str) -> Choice {
    let defaults = Choice::default();
    let mut c = defaults;
    for w in words.split_whitespace() {
        let Some((k, v)) = w.split_once('=') else { continue };
        match k {
            "mode" => c.mode = crate::autodj::Mode::from_word(v).unwrap_or(defaults.mode),
            "level" => c.level = v == "yes",
            "whole" => c.whole = v == "yes",
            "smooth" => c.smooth = v.parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0),
            "tempo" => c.tempo = v.parse::<f32>().ok().filter(|t| t.is_finite() && (0.0..=50.0).contains(t)).unwrap_or(defaults.tempo),
            _ => {}
        }
    }
    c
}

/// Reads a set's text. Relative paths are made whole from `base`. Lines of the set that aren't understood are
/// skipped, whatever version wrote them.
pub fn parse(text: &str, base: &Path) -> Read {
    let mut read = Read::default();
    let mut next = Track::default();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = rest_of(line) {
            let (word, args) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(w, a)| (w, a.trim()));
            let number = |s: &str| s.split_whitespace().next().and_then(|n| n.parse::<usize>().ok()).filter(|n| *n >= 1);
            match word {
                "version" => read.version = args.parse().unwrap_or(0),
                "choice" => read.choice = Some(choice_from(args)),
                "shape" => read.shape = Shape::from_word(args).unwrap_or_default(),
                "start" => next.start = true,
                "end" => next.end = true,
                "pin" => next.pin = number(args).map(|n| n - 1),
                "group" => {
                    let mut n = args.split_whitespace().filter_map(|n| n.parse::<usize>().ok()).filter(|n| *n >= 1);
                    next.group = n.next().zip(n.next()).map(|(g, k)| (g - 1, k - 1));
                }
                "hand" if line_kind_known(args) => next.hands.extend(tidy_line(args)),
                _ => {}
            }
        } else if !line.starts_with('#') {
            next.file = crate::limamp::resolve(line, base);
            read.tracks.push(std::mem::take(&mut next));
        }
    }
    read
}

fn line_kind_known(line: &str) -> bool {
    crate::autodj_store::SET_KINDS.contains(&line_kind(line))
}

impl Read {
    /// The start and the end the set names, among the files it was given back (the set's own tracks, or where they
    /// were found).
    pub fn ends(&self, files: &[String]) -> Ends {
        let pick = |f: fn(&Track) -> bool| self.tracks.iter().zip(files).find(|(t, _)| f(t)).map(|(_, f)| f.clone());
        let start = pick(|t| t.start);
        Ends { start: start.clone(), end: pick(|t| t.end).filter(|e| Some(e) != start.as_ref()) }
    }

    /// The pins, groups and shape the set names, for the files where the tracks were found.
    pub fn wishes(&self, files: &[String]) -> Wishes {
        let mut w = Wishes { shape: self.shape, ..Wishes::default() };
        let mut groups: Vec<(usize, usize, String)> = Vec::new();
        for (t, f) in self.tracks.iter().zip(files) {
            if let Some(p) = t.pin
                && !w.pins.iter().any(|(_, q)| *q == p)
                && !w.pins.iter().any(|(g, _)| g == f)
            {
                w.pins.push((f.clone(), p));
            }
            if let Some((g, k)) = t.group {
                groups.push((g, k, f.clone()));
            }
        }
        groups.sort();
        for g in groups.iter().map(|(g, _, _)| *g).collect::<std::collections::BTreeSet<_>>() {
            let members: Vec<String> = groups.iter().filter(|(x, _, _)| *x == g).map(|(_, _, f)| f.clone()).collect();
            if members.len() >= 2 {
                w.groups.push(members);
            }
        }
        // A track with a start or an end mark can't be kept anywhere else as well, and a track is in one group only.
        let ends = self.ends(files);
        w.pins.retain(|(f, _)| Some(f) != ends.start.as_ref() && Some(f) != ends.end.as_ref());
        let mut seen: Vec<String> = Vec::new();
        w.groups.retain(|g| {
            let fresh = !g.iter().any(|f| seen.contains(f));
            seen.extend(g.iter().cloned());
            fresh
        });
        w
    }

    /// The by-hand lines for each file the tracks were found at (a track in the set twice keeps its first).
    pub fn hands(&self, files: &[String]) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for (t, f) in self.tracks.iter().zip(files) {
            if !t.hands.is_empty() && !out.iter().any(|(o, _)| o == f) {
                out.push((f.clone(), t.hands.clone()));
            }
        }
        out
    }
}

/// Finds where each of a set's tracks is on this computer: where the set says, else a file of the same name in the
/// set's folder or below it (the nearest match to the old path when there are several). A track not found keeps the
/// place the set gave, and is listed among the missing by that place.
pub fn locate(files: &[String], base: &Path) -> (Vec<String>, Vec<String>) {
    let mut missing = Vec::new();
    if files.iter().all(|f| Path::new(f).is_file()) {
        return (files.to_vec(), missing);
    }
    let found = names_below(base);
    let out = files
        .iter()
        .map(|f| {
            if Path::new(f).is_file() {
                return f.clone();
            }
            let name = Path::new(f).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let same = |a: &Path, b: &Path| a.components().rev().zip(b.components().rev()).take_while(|(x, y)| x == y).count();
            match found.get(&name).and_then(|c| c.iter().max_by_key(|p| (same(p, Path::new(f)), std::cmp::Reverse((*p).clone())))) {
                Some(p) => p.to_string_lossy().into_owned(),
                None => {
                    missing.push(f.clone());
                    f.clone()
                }
            }
        })
        .collect();
    (out, missing)
}

/// Every file in a folder and below it, by lower-case name (a limit stops a huge disk from being walked for ever).
fn names_below(base: &Path) -> HashMap<String, Vec<PathBuf>> {
    const MOST_FILES: usize = 100_000;
    const DEEPEST: usize = 12;
    let mut out: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let (mut seen, mut stack) = (0usize, vec![(base.to_path_buf(), 0usize)]);
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            seen += 1;
            if seen > MOST_FILES {
                return out;
            }
            if kind.is_dir() && depth < DEEPEST {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                out.entry(entry.file_name().to_string_lossy().to_lowercase()).or_default().push(entry.path());
            }
        }
    }
    out
}

/// One by-hand setting of a set that differs from what this computer already has.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    pub file: String,
    /// The set's line, and the one on this computer.
    pub set: String,
    pub mine: String,
}

/// What laying a set's by-hand settings on this computer's would do: the lines to lay without asking (the track has
/// none of that kind, or has the same) and the differences to ask about.
pub struct Plan {
    pub quiet: Vec<(String, Vec<String>)>,
    pub differ: Vec<Difference>,
}

pub fn plan(hands: &[(String, Vec<String>)], mine: &dyn Fn(&str) -> Vec<String>) -> Plan {
    let (mut quiet, mut differ) = (Vec::new(), Vec::new());
    for (file, lines) in hands {
        let have = mine(file);
        let mut easy = Vec::new();
        for l in lines {
            match have.iter().find(|h| line_kind(h) == line_kind(l)) {
                None => easy.push(l.clone()),
                Some(h) if h != l => differ.push(Difference { file: file.clone(), set: l.clone(), mine: h.clone() }),
                Some(_) => {}
            }
        }
        if !easy.is_empty() {
            quiet.push((file.clone(), easy));
        }
    }
    Plan { quiet, differ }
}

/// What an older Limoniter, or another player, makes of a set: the plain list of files.
#[cfg(test)]
pub fn plain_files(text: &str, base: &Path) -> Vec<String> {
    crate::limamp::parse_m3u(text, base)
}

#[cfg(test)]
#[path = "autodj_set_tests.rs"]
mod tests;

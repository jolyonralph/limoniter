//! Auto DJ's suggested order: a playlist put in the order that flows best by tempo, key and energy, offered to the
//! person as a new order beside the old, with the reason for each move. Nothing here changes a playlist: the person
//! accepts the new order, or doesn't.
//!
//! What's known of each track is read in one place, `Traits::of`. Today tempo and key come from the file's tags (low
//! confidence) and energy from the loudness curve; when the later phases measure tempo and key, they write them into
//! the analysis's own `later` parts, which `Traits::of` already looks at first, so this order gets better without
//! being touched.

use crate::autodj_pairs::Scores;
use crate::autodj_rules::Rules;
use crate::autodj_store::{Analysis, Shelf};
use std::sync::Arc;

/// A key on the Camelot wheel: its number (1 to 12) and whether it's the minor (A) or the major (B) ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Camelot {
    pub number: u8,
    pub minor: bool,
}

impl Camelot {
    /// How a DJ writes it: 8A, 11B.
    pub fn name(self) -> String {
        format!("{}{}", self.number, if self.minor { 'A' } else { 'B' })
    }

    /// Reads a key as tags write it: Camelot (8A), or a name (Am, A minor, C#m, Db major, F).
    pub fn parse(text: &str) -> Option<Camelot> {
        let t = text.trim().replace(['\u{266F}'], "#").replace(['\u{266D}'], "b");
        let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && digits.len() <= 2 {
            let ring = t[digits.len()..].trim();
            let number: u8 = digits.parse().ok().filter(|n| (1..=12).contains(n))?;
            return match ring {
                "A" | "a" => Some(Camelot { number, minor: true }),
                "B" | "b" => Some(Camelot { number, minor: false }),
                _ => None,
            };
        }
        let mut chars = t.chars();
        let pitch = match chars.next()?.to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let rest: String = chars.collect();
        let (shift, rest) = match rest.chars().next() {
            Some('#') => (1, &rest[1..]),
            Some('b') => (11, &rest[1..]),
            _ => (0, &rest[..]),
        };
        let rest = rest.trim().to_lowercase();
        let minor = match rest.as_str() {
            "" | "maj" | "major" => false,
            "m" | "min" | "minor" => true,
            _ => return None,
        };
        let pc = (pitch + shift) % 12;
        let fifths = (pc * 7) % 12;
        let number = if minor { (7 + fifths + 12 - 3) % 12 + 1 } else { (7 + fifths) % 12 + 1 };
        Some(Camelot { number: number as u8, minor })
    }

    /// How far apart two keys sound, from 0 (the same, or as good as) to 1 (clashing): neighbours on the wheel and
    /// the relative major or minor are close.
    pub fn distance(self, other: Camelot) -> f64 {
        let steps = {
            let d = (i32::from(self.number) - i32::from(other.number)).rem_euclid(12);
            d.min(12 - d)
        };
        if self.minor == other.minor {
            match steps {
                0 => 0.0,
                1 => 0.1,
                2 => 0.4,
                n => 0.4 + 0.6 * f64::from(n - 2) / 4.0,
            }
        } else if steps == 0 {
            0.1
        } else {
            0.5 + 0.5 * f64::from(steps) / 6.0
        }
    }
}

/// What the order is worked out from, for one track. Any of it may be unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Traits {
    pub tempo: Option<f64>,
    pub key: Option<Camelot>,
    /// How loud the track is on the whole, in LUFS (a louder track has more energy).
    pub energy: Option<f64>,
}

/// Values this quiet in the loudness curve are silence, not music.
const SILENT: f32 = -70.0;

impl Traits {
    /// Reads what the analysis knows. Measured tempo and key (the later phases') come before the tags' hints.
    pub fn of(analysis: Option<&Analysis>) -> Traits {
        let Some(a) = analysis else { return Traits::default() };
        // The beat grid's overall tempo first (with the person's own correction laid over it), then the first tempo
        // section, then the tags.
        let grid_tempo = crate::autodj_beats::Grid::of(a).filter(|g| g.bpm_confidence >= 60 && g.bpm > 0.0).map(|g| g.bpm);
        let measured_tempo = grid_tempo.or_else(|| a.later.tempo.marks.iter().filter(|m| m.confidence >= 50).find_map(|m| m.what.trim().parse::<f64>().ok()));
        let tempo = measured_tempo.or_else(|| a.tags.bpm.map(|b| b.value)).filter(|b| b.is_finite() && *b > 0.0);
        let measured_key = a.key_overall().map(|(k, _)| k);
        let key = measured_key.or_else(|| a.tags.key.as_ref().and_then(|(k, _)| Camelot::parse(k)));
        let heard: Vec<f32> = a.curve.values.iter().copied().filter(|v| v.is_finite() && *v > SILENT).collect();
        let energy = if heard.is_empty() {
            Some(a.loudness.integrated.value).filter(|v| a.loudness.integrated.confidence > 0 && v.is_finite())
        } else {
            Some(f64::from(heard.iter().sum::<f32>() / heard.len() as f32))
        };
        Traits { tempo, key, energy }
    }
}

/// How different two tempos are, from 0 to 1: half and double time count as near (a little worse than the same).
pub(crate) fn tempo_distance(a: f64, b: f64) -> f64 {
    let ln = |x: f64, y: f64| (x / y).ln().abs();
    let near = ln(a, b).min(ln(a, b * 2.0) + 0.1).min(ln(a * 2.0, b) + 0.1);
    (near / 1.15f64.ln()).min(1.0)
}

/// How different two energies are, from 0 to 1 (8 dB or more apart is as different as it gets).
pub(crate) fn energy_distance(a: f64, b: f64) -> f64 {
    ((a - b).abs() / 8.0).min(1.0)
}

/// How well `b` follows `a`, from 0 (as well as can be) up.
pub(crate) fn cost(a: &Traits, b: &Traits) -> f64 {
    let unknown = 0.5;
    let tempo = a.tempo.zip(b.tempo).map_or(unknown, |(x, y)| tempo_distance(x, y));
    let key = a.key.zip(b.key).map_or(unknown, |(x, y)| x.distance(y));
    let energy = a.energy.zip(b.energy).map_or(unknown, |(x, y)| energy_distance(x, y));
    tempo + 0.8 * key + 0.8 * energy
}

/// One track that has moved, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub file: String,
    /// Its place in the old order and the new, counting from 1.
    pub from: usize,
    pub to: usize,
    /// The reasons, in plain words.
    pub why: Vec<String>,
}

/// A new order beside the old.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    /// The old order's files, and the new order's (the same files).
    pub old: Vec<String>,
    pub new: Vec<String>,
    /// The tracks that moved, in the new order.
    pub moves: Vec<Move>,
    /// What of the person's rules had to give way, in words (empty when all were kept).
    pub notes: Vec<String>,
}

impl Suggestion {
    /// The new order is no different from the old one.
    pub fn is_same(&self) -> bool {
        self.old == self.new
    }
}

/// Puts the tracks in the order that flows best from what's known of each, with no analyses to ask (the first track
/// stays first). See `suggest_with` for the real thing.
#[cfg(test)]
pub fn suggest(files: &[String], traits: &[Traits]) -> Suggestion {
    let scores = Scores::from_traits(files, traits);
    suggest_rules(files, &scores, &Rules::default(), crate::autodj_pairs::SEARCH_TIME)
}

/// Puts the tracks in the order that flows best by the pair scores, keeping to the rules: the start track (the
/// playlist's first, unless the person chose one) stays first, the end track last, pinned tracks in their places, runs
/// kept together back to back. The order is made by going to the track that follows best each time and then improved
/// by moving tracks about for as long as that helps, within `limit`. Rules that couldn't all be met are eased, and
/// `notes` says which.
pub fn suggest_rules(files: &[String], scores: &Scores, rules: &Rules, limit: std::time::Duration) -> Suggestion {
    let (order, notes) = rules.search(files, scores, limit);
    let new: Vec<String> = order.iter().map(|&i| files[i].clone()).collect();
    Suggestion { moves: moves_between(files, &new, scores, rules), old: files.to_vec(), new, notes }
}

/// The tracks that are in a different place in `new` than in `old`, with why they follow the track before them.
pub fn moves_between(old: &[String], new: &[String], scores: &Scores, rules: &Rules) -> Vec<Move> {
    let traits = |f: &str| scores.index(f).map(|i| scores.traits[i]).unwrap_or_default();
    let mut moves = Vec::new();
    for (at, file) in new.iter().enumerate() {
        if old.get(at) != Some(file) {
            let before = at.checked_sub(1).map(|b| new[b].as_str());
            let from = old.iter().position(|f| f == file).map_or(at + 1, |p| p + 1);
            let mut why = Vec::new();
            if rules.ends.start.as_deref() == Some(file.as_str()) {
                why.push(crate::i18n::tr("you start the mix with it").to_string());
            } else if rules.ends.end.as_deref() == Some(file.as_str()) {
                why.push(crate::i18n::tr("you end the mix with it").to_string());
            }
            if let Some(p) = rules.wishes.pin_of(file) {
                let n = p + 1;
                why.push(crate::i18n::tf!("you keep it at place {n}"));
            }
            if let Some(g) = rules.wishes.group_of(file) {
                let n = g + 1;
                why.push(crate::i18n::tf!("it is kept together with the others in group {n}"));
            }
            if let (Some(b), Some(x), Some(y)) = (before, before.and_then(|b| scores.index(b)), scores.index(file))
                && let Some(stars) = scores.stars(x, y)
            {
                let name = std::path::Path::new(b).file_stem().map_or_else(|| b.to_string(), |s| s.to_string_lossy().into_owned());
                why.push(if stars == 1 { crate::i18n::tf!("you rated going into it from {name} 1 star, but nothing better was left") } else if stars <= 2 { crate::i18n::tf!("you rated going into it from {name} {stars} stars, but nothing better was left") } else { crate::i18n::tf!("you rated going into it from {name} {stars} stars") });
            }
            if at == 0 && why.is_empty() {
                why.push(crate::i18n::tr("the first track stays first").to_string());
            }
            why.extend(reasons(&traits(file), before.map(traits).as_ref(), before));
            moves.push(Move { file: file.clone(), from, to: at + 1, why });
        }
    }
    moves
}

/// Why a track follows the one before it, in words.
fn reasons(t: &Traits, before: Option<&Traits>, name: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(b) = before else { return out };
    if let Some((x, y)) = b.tempo.zip(t.tempo) {
        let (x, y) = (x.round(), y.round());
        if tempo_distance(x, y) < 0.35 {
            out.push(if x == y { crate::i18n::tf!("the same tempo ({x} BPM)") } else { crate::i18n::tf!("a close tempo ({x} to {y} BPM)") });
        } else {
            out.push(crate::i18n::tf!("a tempo change from {x} to {y} BPM, the nearest of what was left"));
        }
    }
    if let Some((x, y)) = b.key.zip(t.key) {
        let (xn, yn) = (x.name(), y.name());
        let d = x.distance(y);
        out.push(if d == 0.0 {
            crate::i18n::tf!("the same key ({xn})")
        } else if d <= 0.1 {
            crate::i18n::tf!("a key that goes with it ({xn} to {yn}, next door on the wheel)")
        } else {
            crate::i18n::tf!("a key change from {xn} to {yn}")
        });
    }
    if let Some((x, y)) = b.energy.zip(t.energy) {
        let (x, y) = (format!("{x:.0}"), format!("{y:.0}"));
        out.push(if energy_distance(b.energy.unwrap_or(0.0), t.energy.unwrap_or(0.0)) < 0.35 { crate::i18n::tf!("a similar loudness ({x} to {y} LUFS)") } else { crate::i18n::tf!("a different loudness ({x} to {y} LUFS)") });
    }
    if out.is_empty() {
        let name = name.map(|n| std::path::Path::new(n).file_stem().map_or_else(|| n.to_string(), |s| s.to_string_lossy().into_owned())).unwrap_or_default();
        out.push(crate::i18n::tf!("nothing is known of its tempo, key or loudness, so it follows {name}, the track before it"));
    }
    out
}

/// What a finished search gives: the suggestion, and the pair scores it was made from (the box uses them to tell
/// which swaps would help).
pub struct Made {
    pub suggestion: Suggestion,
    pub scores: Arc<Scores>,
}

/// A suggestion being worked out: the tracks not yet analysed are analysed first, which can take a while.
pub struct Pending {
    /// Tracks looked at so far, and how many there are.
    pub progress: Arc<(std::sync::atomic::AtomicUsize, usize)>,
    pub stop: Arc<std::sync::atomic::AtomicBool>,
    result: std::sync::mpsc::Receiver<Option<Made>>,
}

impl Pending {
    /// The suggestion, once it's made (None inside if it was stopped).
    pub fn poll(&self) -> Option<Option<Made>> {
        self.result.try_recv().ok()
    }
}

/// Looks at every track, analysing those not yet on the shelf, and works out the pair scores. None if it was stopped.
/// `seen` counts the tracks looked at.
pub fn score_files(files: &[String], shelf: &Shelf, seen: &std::sync::atomic::AtomicUsize, stopped: &(dyn Fn() -> bool + Sync)) -> Option<Scores> {
    use std::sync::atomic::Ordering;
    let open = crate::theme_audio::real_opener();
    let mut analyses = Vec::with_capacity(files.len());
    for file in files {
        if stopped() {
            return None;
        }
        if shelf.peek(file).is_none()
            && let Some(a) = shelf.analyse(file, &open, crate::music_export::RATE, stopped)
        {
            shelf.put(file, a);
        }
        // The shelf may be busy for a moment: look again.
        let mut found = shelf.peek(file);
        for _ in 0..20 {
            if found.is_some() || stopped() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            found = shelf.peek(file);
        }
        analyses.push(found);
        seen.fetch_add(1, Ordering::Relaxed);
    }
    let scores = Scores::build(files, &analyses, stopped);
    (!stopped()).then_some(scores)
}

/// Works out a suggestion for `files` on a thread of its own, calling `wake` when it's done.
pub fn start(files: Vec<String>, rules: Rules, shelf: Arc<Shelf>, wake: impl Fn() + Send + 'static) -> Pending {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let progress = Arc::new((AtomicUsize::new(0), files.len()));
    let stop = Arc::new(AtomicBool::new(false));
    let (send, result) = std::sync::mpsc::channel();
    let (seen, halt) = (progress.clone(), stop.clone());
    std::thread::spawn(move || {
        let stopped = || halt.load(Ordering::Relaxed);
        let made = score_files(&files, &shelf, &seen.0, &stopped).map(|scores| {
            let suggestion = suggest_rules(&files, &scores, &rules, crate::autodj_pairs::SEARCH_TIME);
            Made { suggestion, scores: Arc::new(scores) }
        });
        let _ = send.send(made);
        wake();
    });
    Pending { progress, stop, result }
}

#[cfg(test)]
#[path = "autodj_order_tests.rs"]
mod tests;

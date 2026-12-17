//! LimAmp's Auto DJ, phase 3: phrases and sections. Dance music is built in phrases of 8, 16 or 32 bars: the sound
//! changes (louder, busier, a part dropped out) on the first beat of a bar that begins one. This finds which length
//! and which bar the phrases begin on, from the loudness of each bar and how much new there is in it, and then names
//! the stretches between the big changes (intro, verse, build, drop, breakdown, outro) from how loud and busy each is
//! against the rest of the track.
//!
//! The rule over everything is Auto DJ's own: a good automatic DJ knows when to leave a song alone. A track with no
//! sure bars has no phrases; one whose sound hardly changes has phrases only at a low confidence (the planner then
//! treats a phrase boundary as no more than a bar), and no sections at all.

use crate::autodj_store::{Analysis, Curve, Mark};

/// The part's analyser version, kept in the data file (the phrases and the sections are found together).
pub const VERSION: u32 = 2;
/// The phrase lengths looked for, in bars.
const LENGTHS: [usize; 3] = [8, 16, 32];
/// The fewest bars a track needs to have phrases.
const LEAST_BARS: usize = 12;
/// Loudness is compared in steps of this many decibels, and the busyness in its own spread.
const LOUD_UNIT: f64 = 3.0;
/// The quietest the loudness curve counts as music.
const SILENT: f64 = -70.0;
/// How many bars each side of a bar line are compared to find how much changes there.
const REACH: usize = 2;
/// A sound is hardly structured when the phrase boundaries are not this many times stronger than other bar lines.
const STRUCTURED: f64 = 2.0;
/// Sections are looked for when the blocks differ by at least this many decibels.
const LEAST_RANGE: f64 = 2.0;

/// What a stretch of a song is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Intro,
    Verse,
    Build,
    Drop,
    Breakdown,
    Outro,
}

impl Section {
    pub const ALL: [Section; 6] = [Section::Intro, Section::Verse, Section::Build, Section::Drop, Section::Breakdown, Section::Outro];

    /// The word the data file keeps it by.
    pub fn word(self) -> &'static str {
        match self {
            Section::Intro => "intro",
            Section::Verse => "verse",
            Section::Build => "build",
            Section::Drop => "drop",
            Section::Breakdown => "breakdown",
            Section::Outro => "outro",
        }
    }

    pub fn from_word(word: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.word() == word)
    }

    /// Its name for the person to see.
    pub fn label(self) -> String {
        match self {
            Section::Intro => crate::i18n::tr("Intro").to_string(),
            Section::Verse => crate::i18n::tr("Verse").to_string(),
            Section::Build => crate::i18n::tr("Build").to_string(),
            Section::Drop => crate::i18n::tr("Drop").to_string(),
            Section::Breakdown => crate::i18n::tr("Breakdown").to_string(),
            Section::Outro => crate::i18n::tr("Outro").to_string(),
        }
    }
}

/// The mean of a series (values `step` seconds apart from time zero) over a stretch of time, counting only values
/// above `floor`.
fn mean_over(values: &[f32], step: f64, from: f64, to: f64, floor: f64) -> Option<f64> {
    if step <= 0.0 || to <= from {
        return None;
    }
    let first = (from / step).ceil().max(0.0) as usize;
    let last = ((to / step).ceil() as usize).min(values.len());
    let (mut sum, mut n) = (0.0, 0);
    for v in values.get(first..last.max(first))? {
        if f64::from(*v) > floor && v.is_finite() {
            sum += f64::from(*v);
            n += 1;
        }
    }
    (n > 0).then(|| sum / f64::from(n))
}

/// The phrases and the sections found in a track, as the marks the data file keeps. `bars` are the first beats of
/// the bars (`from_beats` when they are only every fourth beat of the beat grid, which makes them less sure),
/// `curve` the loudness and `change` how much new there was in each tenth of a second.
pub fn analyse(bars: &[f64], bars_confidence: u8, from_beats: bool, first_sound: f64, curve: &Curve, change: &[f32]) -> (Vec<Mark>, Vec<Mark>) {
    let nb = bars.len().saturating_sub(1);
    if nb < LEAST_BARS || curve.values.is_empty() || curve.step <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    let trust = f64::from(bars_confidence) / 100.0 * if from_beats { 0.6 } else { 1.0 };
    // What each bar was like: how loud, and how busy.
    let loud: Vec<Option<f64>> = (0..nb).map(|b| mean_over(&curve.values, curve.step, bars[b], bars[b + 1], SILENT)).collect();
    let busy: Vec<Option<f64>> = (0..nb).map(|b| mean_over(change, crate::autodj_key::STEP, bars[b], bars[b + 1], -1.0)).collect();
    let known: Vec<f64> = busy.iter().flatten().copied().collect();
    let mean = known.iter().sum::<f64>() / known.len().max(1) as f64;
    let spread = (known.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / known.len().max(1) as f64).sqrt().max(1e-6);
    let loud_n: Vec<f64> = loud.iter().map(|v| v.unwrap_or(SILENT) / LOUD_UNIT).collect();
    let busy_n: Vec<f64> = busy.iter().map(|v| v.map_or(0.0, |b| (b - mean) / spread)).collect();
    // How much changes at each bar line: the bars after it against the bars before it.
    let mut novelty = vec![0.0f64; nb];
    for (i, slot) in novelty.iter_mut().enumerate().skip(1) {
        let w = REACH.min(i).min(nb - i);
        if w < 2 {
            continue;
        }
        let avg = |v: &[f64], r: std::ops::Range<usize>| v[r.clone()].iter().sum::<f64>() / r.len() as f64;
        *slot = (avg(&loud_n, i..i + w) - avg(&loud_n, i - w..i)).abs() + 0.5 * (avg(&busy_n, i..i + w) - avg(&busy_n, i - w..i)).abs();
    }
    let interior: Vec<f64> = novelty.iter().copied().skip(2).take(nb.saturating_sub(4)).collect();
    // What a bar line is usually like: the middle one, which a few big changes don't move.
    let typical = {
        let mean = interior.iter().sum::<f64>() / interior.len().max(1) as f64;
        let mut sorted = interior.clone();
        sorted.sort_by(f64::total_cmp);
        sorted.get(sorted.len() / 2).copied().unwrap_or(0.0).max(0.25 * mean).max(1e-3)
    };
    // The bar the sound starts on: the phrases are counted from it unless the sound says otherwise.
    let start_bar = bars.iter().position(|b| *b + 0.05 >= first_sound).unwrap_or(0);
    // For each length, the bar it begins on that has the biggest changes, and how much stronger they are than the rest.
    let mut found: Vec<(usize, usize, f64)> = Vec::new();
    for &l in &LENGTHS {
        if nb < l + l / 2 {
            continue;
        }
        let mut best: Option<(usize, f64)> = None;
        for p in 0..l {
            let at: Vec<f64> = (p..nb).step_by(l).filter(|i| *i >= 2 && *i + 2 <= nb).map(|i| novelty[i]).collect();
            if at.len() < 2 {
                continue;
            }
            let mut score = at.iter().sum::<f64>() / at.len() as f64;
            if p == start_bar % l {
                // A little in favour of counting from where the sound begins.
                score *= 1.1;
            }
            if best.is_none_or(|(_, s)| score > s) {
                best = Some((p, score));
            }
        }
        if let Some((p, s)) = best {
            found.push((l, p, s / typical));
        }
    }
    let top = found.iter().map(|f| f.2).fold(0.0f64, f64::max);
    // The shortest length that is nearly as strong as the strongest: a 16-bar structure shows as strongly at 32 as at 16.
    let (length, phase, strength) = found.iter().copied().find(|f| f.2 >= 0.85 * top && top > 0.0).unwrap_or((16, start_bar % 16, 0.0));
    let structured = strength >= STRUCTURED;
    let confidence = if structured { (100.0 * ((strength - STRUCTURED) / 4.0).clamp(0.0, 1.0) * trust).round() as u8 } else { (15.0 * trust).round() as u8 };
    let phrases: Vec<Mark> = (phase..nb).step_by(length).map(|i| Mark { at: (bars[i] * 1000.0).round() / 1000.0, what: length.to_string(), confidence }).collect();
    let sections = if structured { sections_of(bars, nb, length, phase, &loud, &busy_n, confidence) } else { Vec::new() };
    (phrases, sections)
}

/// The sections: the track cut into blocks (at most 16 bars, on the phrases), each named by how loud and busy it is.
fn sections_of(bars: &[f64], nb: usize, length: usize, phase: usize, loud: &[Option<f64>], busy: &[f64], phrase_confidence: u8) -> Vec<Mark> {
    let size = length.min(16);
    let mut edges: Vec<usize> = Vec::new();
    let first = phase % size;
    if first >= 4 {
        edges.push(0);
    }
    edges.extend((first..nb).step_by(size));
    if edges.first() != Some(&0) && first < 4 {
        // A few bars before the first block belong to it.
        if let Some(e) = edges.first_mut() {
            *e = 0;
        }
    }
    if edges.len() < 3 {
        return Vec::new();
    }
    // A short last block belongs to the one before.
    if nb - edges[edges.len() - 1] < 4 {
        edges.pop();
    }
    let blocks: Vec<(usize, usize)> = edges.iter().enumerate().map(|(k, s)| (*s, edges.get(k + 1).copied().unwrap_or(nb))).collect();
    let level: Vec<(f64, f64)> = blocks
        .iter()
        .map(|&(s, e)| {
            let values: Vec<f64> = loud[s..e].iter().flatten().copied().collect();
            let l = if values.is_empty() { SILENT } else { values.iter().sum::<f64>() / values.len() as f64 };
            (l, busy[s..e].iter().sum::<f64>() / (e - s) as f64)
        })
        .collect();
    let (lo, hi) = level.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (l, _)| (lo.min(*l), hi.max(*l)));
    if hi - lo < LEAST_RANGE {
        return Vec::new();
    }
    let (blo, bhi) = level.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (_, b)| (lo.min(*b), hi.max(*b)));
    let q: Vec<f64> = level.iter().map(|(l, b)| 0.7 * (l - lo) / (hi - lo) + 0.3 * if bhi > blo { (b - blo) / (bhi - blo) } else { 0.5 }).collect();
    const HIGH: f64 = 0.62;
    const LOW: f64 = 0.38;
    let drops: Vec<usize> = (0..q.len()).filter(|k| q[*k] >= HIGH).collect();
    let (Some(&first_drop), Some(&last_drop)) = (drops.first(), drops.last()) else { return Vec::new() };
    let named: Vec<(Section, f64)> = (0..q.len())
        .map(|k| {
            let margin = (q[k] - HIGH).abs().min((q[k] - LOW).abs());
            let section = if q[k] >= HIGH {
                Section::Drop
            } else if k > last_drop {
                Section::Outro
            } else if k < first_drop {
                if q[k] > LOW && k + 1 == first_drop { Section::Build } else { Section::Intro }
            } else if q[k] <= LOW {
                Section::Breakdown
            } else if q.get(k + 1).is_some_and(|n| *n >= HIGH && *n > q[k] + 0.15) {
                Section::Build
            } else {
                Section::Verse
            };
            (section, margin)
        })
        .collect();
    let range = ((hi - lo) / 6.0).clamp(0.0, 1.0);
    let trust = f64::from(phrase_confidence.max(30)) / 100.0;
    let mut marks: Vec<Mark> = Vec::new();
    for (k, (section, margin)) in named.iter().enumerate() {
        let confidence = (90.0 * range * (margin / 0.2).clamp(0.2, 1.0) * trust.max(0.4)).round() as u8;
        if let Some(last) = marks.last_mut().filter(|m| m.what == section.word()) {
            last.confidence = last.confidence.min(confidence);
        } else {
            marks.push(Mark { at: (bars[blocks[k].0] * 1000.0).round() / 1000.0, what: section.word().to_string(), confidence });
        }
    }
    marks
}

/// One phrase of a track: where it begins, how many bars long it is, and how sure the analysis is of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Phrase {
    pub at: f64,
    pub bars: u32,
    pub confidence: u8,
}

/// A phrase from this confidence is believed to be where the sound changes, not only a count of bars.
pub const SURE: u8 = 40;

/// The phrases of an analysis, in order.
pub fn phrases_of(a: &Analysis) -> Vec<Phrase> {
    a.later.phrases.marks.iter().filter_map(|m| Some(Phrase { at: m.at, bars: m.what.trim().parse().ok()?, confidence: m.confidence })).collect()
}

/// The section playing at a time, and how sure.
pub fn section_at(a: &Analysis, t: f64) -> Option<(Section, u8)> {
    let marks = &a.later.sections.marks;
    let i = marks.partition_point(|m| m.at <= t + 1e-6);
    let m = marks.get(i.checked_sub(1)?)?;
    Some((Section::from_word(&m.what)?, m.confidence))
}

/// The mean loudness (the curve above silence) over a stretch of a track, in LUFS; None if there is nothing to say.
pub fn loudness_between(a: &Analysis, from: f64, to: f64) -> Option<f64> {
    mean_over(&a.curve.values, a.curve.step, from.max(0.0), to, SILENT)
}

#[cfg(test)]
#[path = "autodj_phrase_tests.rs"]
mod tests;

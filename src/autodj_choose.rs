//! LimAmp's Auto DJ, phase 3: the chooser. For a pair of tracks it lays out several candidate transitions (the outgoing
//! track leaves on a phrase boundary, the incoming one comes in on one, and the blend is short or long), scores each
//! for how well it will sound, and plays the best, or none when none is good enough.
//!
//! Each candidate is scored from 0 to 1 for
//!
//! - **rhythm**: both beat grids are sure, the tempo change needed is within the limit, bars are known, and both ends
//!   sit on phrase boundaries;
//! - **key**: the two keys mix (the same, a neighbour on the Camelot wheel, or the relative major or minor);
//! - **energy**: the music goes on rather than dropping, unless the outgoing track is at a breakdown or its outro
//!   (where it is meant to drop);
//! - **sound quality**: no blend over a part that is very quiet or over a track that clips;
//! - **vocals**: two voices are not heard at once. `vocal_at` says how much singing there is in a track at a time, or
//!   that it isn't known, which it is until the vocal analysis (phase 4) fills `later.vocals`. Unknown counts for
//!   nothing either way: the other scores decide.
//!
//! The rule over everything is Auto DJ's own: a good automatic DJ knows when to leave a song alone. The chooser
//! returns nothing when the best candidate is not good enough, or has a clash that is too bad whatever the rest says,
//! and the planner then falls back to DJ's blend and then to Smooth's fade.

use crate::autodj::{Beat, Choice, Kind, Plan};
use crate::autodj_beats::{Grid, SURE as BEATS_SURE};
use crate::autodj_order::Camelot;
use crate::autodj_phrase::{loudness_between, phrases_of, section_at, Section, SURE as PHRASE_SURE};
use crate::autodj_store::Analysis;

/// What was played, in the words the tab uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A long blend, 16 or 32 bars.
    Long,
    /// A shorter beatmatched blend.
    Blend,
    /// DJ's blend on a bar (the chooser found none of its own that was good enough).
    Dj,
    /// Smooth's fade (nothing rhythmic was good enough).
    Fade,
}

/// What kept the best blend from being played, when none was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The keys clash.
    Key,
    /// Two voices would be heard at once.
    Vocals,
    /// It would be over a very quiet part or a clipping track.
    Quality,
    /// The beats are not sure enough to line up.
    Rhythm,
    /// Nothing was wrong with it, but it did not score well enough.
    Score,
}

/// Why a transition is what it is: what was chosen, and its scores from 0 to 100 (None where nothing was known).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Why {
    pub pick: Pick,
    /// How long the blend is, in bars.
    pub bars: u16,
    /// The score of the candidate played, or (for a fall back) of the best one turned down.
    pub score: u8,
    pub rhythm: Option<u8>,
    pub key: Option<u8>,
    pub energy: Option<u8>,
    pub quality: Option<u8>,
    pub vocals: Option<u8>,
    /// The two keys, the outgoing track's and the incoming one's, when both are sure.
    pub keys: Option<(Camelot, Camelot)>,
    /// Both ends are on a phrase boundary the analysis is sure of.
    pub on_phrase: bool,
    /// How many candidates were scored.
    pub tried: u16,
    /// For a fall back: what held the best candidate back.
    pub held: Option<Held>,
}

/// The blend lengths tried, in beats: short (a beatmatched blend) and long (16 or 32 bars of four beats).
const SHORT: [u16; 2] = [16, 32];
const LONG: [u16; 2] = [64, 128];
/// How far back from the end of the outgoing sound a transition may begin, in seconds.
const FURTHEST_BACK: f64 = 150.0;
/// The incoming track's start is looked for no later than this far into it.
const MOST_INTRO: f64 = 75.0;
/// How far to look for energy before and after a blend, in seconds.
const LOOK: f64 = 12.0;
/// A candidate must score at least this to be played.
const GOOD_ENOUGH: f64 = 0.62;
/// Parts of a mix that are this much quieter than their track's average are very quiet, in dB.
const VERY_QUIET: f64 = 25.0;
/// What each score counts for.
const WEIGHTS: [f64; 5] = [0.30, 0.20, 0.20, 0.15, 0.15];
/// What Club prefers, added to a candidate's score: longer blends.
const LONG_BONUS: f64 = 0.10;
const SHORT_BONUS: f64 = 0.04;

/// What the person's stars add to a candidate's total (by stars, 1 to 5): one star puts it out of reach, two make
/// another way of going more likely, three leave it to the scores, four and five keep it.
const STAR_SHIFT: [f64; 6] = [0.0, -1.0, -0.25, 0.0, 0.15, 0.3];
/// A candidate rated this many stars or more is never turned down: the person liked how it sounded.
const LIKED: u8 = 4;

/// How much singing there is in a track at a time, from 0 to 1, or None when that isn't known: the vocal analysis's
/// own reader, which leaves out a curve it wasn't sure of.
pub use crate::autodj_vocal::vocal_at;

/// What the chooser made of a pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chosen {
    /// The plan of the best candidate, if one was good enough.
    pub plan: Option<Plan>,
    /// When there is none: the best of those turned down, as it was scored (with what held it back in `held`).
    pub turned_down: Option<Why>,
    pub tried: u16,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    mix_at: f64,
    out_end: f64,
    in_start: f64,
    /// The outgoing seconds the blend takes (the incoming track's heard seconds are these over the outgoing speed).
    length: f64,
    beat: Beat,
    why: Why,
    total: f64,
    cut: f64,
}

fn percent(x: f64) -> u8 {
    (x.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// How well two keys go together, from 0 to 1, or None when either isn't known. A key that is only half sure counts
/// for less.
fn key_score(out: Option<(Camelot, u8)>, inc: Option<(Camelot, u8)>) -> Option<f64> {
    let ((a, ca), (b, cb)) = (out?, inc?);
    let sure = f64::from(ca.min(cb)) / 100.0;
    let fit = 1.0 - a.distance(b);
    Some(0.6 + (fit - 0.6) * sure.clamp(0.0, 1.0))
}

/// The mean of a track's loudness over a stretch, with how far it is from its own average (when `level` the tracks are
/// brought to one loudness, so what counts is how much louder than its own average a part is).
fn relative_loudness(a: &Analysis, from: f64, to: f64, level: bool) -> Option<f64> {
    let here = loudness_between(a, from, to)?;
    let own = &a.loudness.integrated;
    Some(if level && own.confidence > 0 && own.value.is_finite() { here - own.value } else { here })
}

/// Whether a stretch is very quiet for its track.
fn very_quiet(a: &Analysis, from: f64, to: f64) -> bool {
    let own = &a.loudness.integrated;
    match loudness_between(a, from, to) {
        Some(here) => here < -50.0 || (own.confidence > 0 && here < own.value - VERY_QUIET),
        None => false,
    }
}

/// Whether a stretch is loud in a track that clips (its true peak reaches full scale).
fn clipping(a: &Analysis, from: f64, to: f64) -> bool {
    let (peak, own) = (&a.loudness.true_peak, &a.loudness.integrated);
    peak.confidence > 0 && peak.value >= -0.1 && own.confidence > 0 && loudness_between(a, from, to).is_some_and(|here| here >= own.value - 1.0)
}

/// Snaps a time to the nearest bar start (or beat, where bars aren't known) of a grid, if one is within two beats.
fn snap(g: &Grid, t: f64) -> Option<f64> {
    let list = if g.bars.is_empty() { &g.beats } else { &g.bars };
    let i = list.partition_point(|b| *b < t);
    let near = [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|k| list.get(k)).copied().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))?;
    ((near - t).abs() <= g.period_at(t).max(0.1) * 2.0).then_some(near)
}

/// The chooser for a pair of tracks: the best transition for Club, if one is good enough. `smooth` is the plan Smooth
/// would make (where the outgoing sound ends, and what Keep songs whole allows), `end` the length of the outgoing
/// track, `out_speed` the speed it is playing at (it may still be easing back from a beatmatch of its own).
pub fn choose(choice: &Choice, smooth: Plan, out: &Analysis, inc: &Analysis, end: f64, out_speed: f64) -> Chosen {
    let none = Chosen { plan: None, turned_down: None, tried: 0 };
    if smooth.kind != Kind::Crossfade || !smooth.fade_out || !(out_speed.is_finite() && out_speed > 0.0) {
        return none;
    }
    let (Some(go), Some(gi)) = (Grid::of(out), Grid::of(inc)) else { return none };
    if go.confidence < BEATS_SURE || gi.confidence < BEATS_SURE {
        return none;
    }
    let most = f64::from(choice.tempo.max(0.0)) / 100.0;
    let sound_end = smooth.out_end;
    let sound_start = Some(inc.sound_start()).filter(|s| s.confidence >= crate::autodj::SURE).map_or(0.0, |s| (s.value - 0.05).max(0.0));
    let (out_phrases, in_phrases) = (phrases_of(out), phrases_of(inc));
    // Where the outgoing track may leave: its phrase boundaries near the end (and its last bar, for when it has none).
    let mut leaving: Vec<(f64, Option<u8>)> = Vec::new();
    for p in out_phrases.iter().filter(|p| p.at >= sound_end - FURTHEST_BACK && p.at <= sound_end) {
        if let Some(t) = snap(&go, p.at) {
            leaving.push((t, Some(p.confidence)));
        }
    }
    if let Some(t) = go.last_start_to(sound_end - 8.0 * go.period_at(sound_end - 20.0).max(0.2)) {
        leaving.push((t, None));
    }
    // Where the incoming track may begin: its first phrase boundaries from where its sound starts, and its first bar.
    let mut entering: Vec<(f64, Option<u8>)> = Vec::new();
    for p in in_phrases.iter().filter(|p| p.at >= sound_start - 0.5).take(3) {
        if let Some(t) = snap(&gi, p.at).filter(|t| *t >= sound_start - 0.5) {
            entering.push((t, Some(p.confidence)));
        }
    }
    if let Some(t) = gi.first_start_from(sound_start) {
        entering.push((t, None));
    }
    let level = choice.level;
    let rated = out.ratings_into(&inc.hash);
    let mut best: Option<Candidate> = None;
    let mut turned_down: Option<(f64, Why)> = None;
    let mut tried = 0u16;
    for &(mix_at, out_phrase) in &leaving {
        if !go.covers(mix_at) || (choice.whole && mix_at < smooth.mix_at - 1e-6) {
            continue;
        }
        let out_bpm = go.bpm_at(mix_at);
        if out_bpm <= 0.0 {
            continue;
        }
        let heard_bpm = out_bpm * out_speed;
        for &(start, in_phrase) in &entering {
            // The incoming track's tempo, read at the multiple of it that comes nearest to the outgoing tempo.
            let mut speed_pick: Option<(f64, f64)> = None;
            for factor in [1.0, 2.0, 0.5] {
                let speed = heard_bpm / (gi.bpm_at(start) * factor);
                if speed.is_finite() && (speed - 1.0).abs() <= most + 1e-9 && speed_pick.is_none_or(|(_, s)| (speed - 1.0).abs() < (s - 1.0).abs() - 1e-9) {
                    speed_pick = Some((factor, speed));
                }
            }
            let Some((factor, speed)) = speed_pick else { continue };
            let Some(in_start) = gi.scaled(factor).first_start_from(start - 1e-3).filter(|t| *t <= MOST_INTRO) else { continue };
            for (beats, long) in SHORT.iter().map(|b| (*b, false)).chain(LONG.iter().map(|b| (*b, true))) {
                let length = f64::from(beats) * 60.0 / out_bpm;
                let out_end = mix_at + length;
                if out_end > sound_end + 0.05 || length > end / 2.0 || (choice.whole && out_end > smooth.out_end + 0.05) {
                    continue;
                }
                tried += 1;
                let bars = !go.bars.is_empty() && !gi.bars.is_empty();
                let beat = Beat { speed, factor, bars };
                let heard = length / out_speed;
                let mut candidate = score(choice, out, inc, &go, &gi, sound_start, mix_at, out_end, in_start, length, heard, beat, long, out_phrase, in_phrase, most, sound_end, level);
                // What the person thought of this very transition when they heard it counts for more than the scores.
                let stars = rated.iter().rev().find(|r| r.is_of(Kind::Crossfade, mix_at, in_start, out_end - mix_at)).map(|r| r.stars);
                if let Some(stars) = stars {
                    candidate.total += STAR_SHIFT[usize::from(stars.clamp(1, 5))];
                }
                let held = if stars.is_some_and(|s| s >= LIKED) { None } else { refusal(&candidate) };
                if let Some(held) = held {
                    if turned_down.is_none_or(|(t, _)| candidate.total > t) {
                        turned_down = Some((candidate.total, Why { held: Some(held), ..candidate.why }));
                    }
                } else if best.is_none_or(|b| candidate.total > b.total + 1e-9 || ((candidate.total - b.total).abs() <= 1e-9 && candidate.cut < b.cut)) {
                    best = Some(candidate);
                }
            }
        }
    }
    match best {
        Some(c) => {
            let plan = Plan { kind: Kind::Crossfade, mix_at: c.mix_at, out_end: c.out_end, fade_out: true, in_start: c.in_start, fade_in: c.length / out_speed, confidence: go.confidence.min(gi.confidence), beat: Some(c.beat), why: Some(Why { tried, ..c.why }) };
            Chosen { plan: Some(plan), turned_down: None, tried }
        }
        None => Chosen { plan: None, turned_down: turned_down.map(|t| Why { tried, ..t.1 }), tried },
    }
}

/// What keeps a scored candidate from being played: a total that isn't good enough, or a clash too bad to be covered
/// by the rest. None when it is good enough.
fn refusal(c: &Candidate) -> Option<Held> {
    let w = &c.why;
    let long = w.pick == Pick::Long;
    if w.rhythm.is_none_or(|r| r < 45) {
        Some(Held::Rhythm)
    } else if w.key.is_some_and(|k| k < if long { 50 } else { 35 }) {
        Some(Held::Key)
    } else if w.vocals.is_some_and(|v| v < 30) {
        Some(Held::Vocals)
    } else if w.quality.is_some_and(|q| q < 40) {
        Some(Held::Quality)
    } else if c.total < GOOD_ENOUGH {
        Some(Held::Score)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn score(choice: &Choice, out: &Analysis, inc: &Analysis, go: &Grid, gi: &Grid, sound_start: f64, mix_at: f64, out_end: f64, in_start: f64, length: f64, heard: f64, beat: Beat, long: bool, out_phrase: Option<u8>, in_phrase: Option<u8>, most: f64, sound_end: f64, level: bool) -> Candidate {
    // Rhythm: how sure the grids are, how far the tempo is moved, whether bars are known, and phrase boundaries.
    let sure = f64::from(go.confidence.min(gi.confidence).saturating_sub(BEATS_SURE)) / f64::from(100 - BEATS_SURE);
    let grids = 0.55 + 0.45 * sure;
    let moved = if most > 0.0 { 1.0 - 0.5 * ((beat.speed - 1.0).abs() / most).min(1.0) } else { 1.0 };
    let counted = if beat.bars { 1.0 } else { 0.8 };
    let end_phrase = |p: Option<u8>| p.map_or(0.6, |c| if c >= PHRASE_SURE { 1.0 } else { 0.6 + 0.4 * f64::from(c) / f64::from(PHRASE_SURE) });
    let phrases = (end_phrase(out_phrase) + end_phrase(in_phrase)) / 2.0;
    let rhythm = 0.7 * grids * moved * counted + 0.3 * phrases;
    // Key.
    let (key_out, key_in) = (out.key_at(mix_at), inc.key_at(in_start));
    let key = key_score(key_out, key_in);
    // Energy: the incoming track's after the blend against the outgoing track's before it.
    let before = relative_loudness(out, mix_at - LOOK, mix_at, level);
    let after = relative_loudness(inc, in_start + heard, in_start + heard + LOOK, level).or_else(|| relative_loudness(inc, in_start, in_start + LOOK, level));
    let leaving_gently = [section_at(out, mix_at - 2.0), section_at(out, out_end - 1.0)].into_iter().flatten().any(|(s, c)| c >= 30 && matches!(s, Section::Breakdown | Section::Outro));
    let energy = before.zip(after).map(|(b, a)| {
        let d = a - b;
        if d >= -1.0 {
            if d > 6.0 { 0.85 } else { 1.0 }
        } else if leaving_gently {
            (1.0 - ((-d - 8.0).max(0.0) / 8.0)).clamp(0.0, 1.0) * 0.1 + 0.9
        } else {
            (1.0 - (-1.0 - d) / 8.0).clamp(0.0, 1.0)
        }
    });
    // Sound quality: nothing very quiet or clipping under the blend.
    let (end_in, quiet_out, quiet_in) = (in_start + heard, very_quiet(out, mix_at, out_end), very_quiet(inc, in_start, in_start + heard));
    let known = out.loudness.integrated.confidence > 0 || inc.loudness.integrated.confidence > 0;
    let mut q = 1.0;
    if quiet_out || quiet_in {
        q *= 0.3;
    }
    if clipping(out, mix_at, out_end) || clipping(inc, in_start, end_in) {
        q *= 0.6;
    }
    let quality = known.then_some(q);
    // Vocals: how much of the blend has both tracks singing.
    let mut overlap = Vec::new();
    let mut s = 0.0;
    while s < length {
        if let (Some(a), Some(b)) = (vocal_at(out, mix_at + s), vocal_at(inc, in_start + s / beat.speed.max(0.01))) {
            overlap.push(f64::from(a.min(b)));
        }
        s += 0.5;
    }
    let vocals = (!overlap.is_empty()).then(|| 1.0 - overlap.iter().sum::<f64>() / overlap.len() as f64);
    // All of it together, over the scores that are known.
    let parts = [Some(rhythm), key, energy, quality, vocals];
    let (mut sum, mut weight) = (0.0, 0.0);
    for (p, w) in parts.iter().zip(WEIGHTS) {
        if let Some(p) = p {
            sum += p * w;
            weight += w;
        }
    }
    let cut = (sound_end - out_end).max(0.0);
    let bonus = if long { LONG_BONUS } else { SHORT_BONUS };
    // Cutting a good deal of the outgoing song's ending short counts against it.
    // Skipping the start of the incoming song counts against it as well: most of a song is worth hearing.
    let skipped = (in_start - sound_start).max(0.0);
    let total = (sum / weight.max(1e-9)) * (1.0 - 0.3 * (cut / 60.0).min(1.0)) * (1.0 - 0.3 * (skipped / 45.0).min(1.0)) + if choice.mode == crate::autodj::Mode::Club { bonus } else { 0.0 };
    let bars = (length / (60.0 / go.bpm_at(mix_at).max(1.0) * 4.0)).round() as u16;
    let on_phrase = out_phrase.is_some_and(|c| c >= PHRASE_SURE) && in_phrase.is_some_and(|c| c >= PHRASE_SURE);
    let why = Why { pick: if long { Pick::Long } else { Pick::Blend }, bars, score: percent(total.min(1.0)).max(1), rhythm: Some(percent(rhythm)), key: key.map(percent), energy: energy.map(percent), quality: quality.map(percent), vocals: vocals.map(percent), keys: key_out.zip(key_in).map(|(a, b)| (a.0, b.0)), on_phrase, tried: 0, held: None };
    Candidate { mix_at, out_end, in_start, length, beat, why, total, cut }
}

#[cfg(test)]
#[path = "autodj_choose_tests.rs"]
mod tests;

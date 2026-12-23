//! LimAmp's Auto DJ: "Suggest a swap". For a track the person picks, every other track is tinted from green (swapping
//! the two keeps the mix flowing as well or better) to red (it would make the transitions much worse). What counts is
//! the change in the cost of the transitions into and out of both places (the pair scores of `autodj_pairs`), with
//! two tracks side by side sharing the one between them.

use crate::autodj_order::{tempo_distance, Traits};
use crate::autodj_pairs::{swap_delta, Scores};
use crate::autodj_rules::Rules;
use eframe::egui::Color32;

/// A swap that costs no more than this is as good as none.
pub const EASY: f64 = 0.05;
/// A swap that costs this much or more is as bad as it gets (about one transition gone from good to poor).
pub const HARD: f64 = 1.0;

/// How a track is shown while a swap is being suggested.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The track the swap is for.
    Chosen,
    /// The start or end track, which isn't offered.
    Fixed,
    /// Nothing can be said (a track that couldn't be analysed).
    Unknown,
    /// Tinted: `heat` says how hard the swap is.
    Swap,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub kind: Kind,
    /// The change in the cost of the mix if the two swap (negative is better).
    pub delta: f64,
    /// 0 for green to 1 for red.
    pub heat: f32,
}

impl Tint {
    const fn plain(kind: Kind) -> Tint {
        Tint { kind, delta: 0.0, heat: 0.0 }
    }

    /// Whether a click on this track makes the swap.
    pub fn offered(&self) -> bool {
        matches!(self.kind, Kind::Swap | Kind::Unknown)
    }

    /// The tint's colour, from the theme's own green and red.
    pub fn colour(&self) -> Option<Color32> {
        match self.kind {
            Kind::Swap => Some(blend(crate::theme::git_added(), crate::theme::git_deleted(), self.heat)),
            _ => None,
        }
    }

    /// A little mark for those who can't tell green from red: a plus for easy, a tilde for in between, a cross for hard.
    pub fn mark(&self) -> &'static str {
        match self.kind {
            Kind::Swap if self.heat < 0.25 => "+",
            Kind::Swap if self.heat < 0.6 => "~",
            Kind::Swap => "x",
            _ => "",
        }
    }
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The scores' places of the tracks of an order, or None if one isn't in the scores (they're out of date).
fn places(scores: &Scores, order: &[String]) -> Option<Vec<usize>> {
    order.iter().map(|f| scores.index(f)).collect()
}

/// Whether the tracks of the playlist swap places or the chosen one is moved, the others shifting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Swap,
    Move,
}

/// Which tracks of an order are tied down: the start and end, tracks kept in place, tracks kept together.
pub fn locked(rules: &Rules, order: &[String]) -> Vec<bool> {
    let ends = rules.ends.kept_in(order);
    let wishes = rules.wishes.kept_in(order);
    order
        .iter()
        .map(|f| ends.start.as_ref() == Some(f) || ends.end.as_ref() == Some(f) || wishes.pin_of(f).is_some() || wishes.group_of(f).is_some())
        .collect()
}

fn heat_of(delta: f64) -> f32 {
    ((delta - EASY) / (HARD - EASY)).clamp(0.0, 1.0) as f32
}

/// The tint of every track in `order` for a swap with the track at `chosen`. The tracks that are tied down are not
/// offered, unless the chosen one starts or ends the mix.
pub fn tints(scores: &Scores, order: &[String], chosen: usize, rules: &Rules) -> Vec<Tint> {
    let unknown = || vec![Tint::plain(Kind::Unknown); order.len()];
    let Some(at) = places(scores, order) else { return unknown() };
    if chosen >= order.len() {
        return unknown();
    }
    let ends = rules.ends.kept_in(order);
    let lock = locked(rules, order);
    let chosen_is_end = ends.start.as_ref() == Some(&order[chosen]) || ends.end.as_ref() == Some(&order[chosen]);
    let cost = |a: usize, b: usize| scores.cost(a, b);
    (0..order.len())
        .map(|i| {
            if i == chosen {
                Tint::plain(Kind::Chosen)
            } else if lock[i] && !chosen_is_end {
                Tint::plain(Kind::Fixed)
            } else if !scores.analysed[at[i]] || !scores.analysed[at[chosen]] {
                Tint::plain(Kind::Unknown)
            } else {
                let delta = swap_delta(&at, chosen, i, &cost);
                Tint { kind: Kind::Swap, delta, heat: heat_of(delta) }
            }
        })
        .collect()
}

/// The order with the track at `from` taken out and put at `to`, the ones between shifting along.
pub fn moved(order: &[usize], from: usize, to: usize) -> Vec<usize> {
    let mut out = order.to_vec();
    let x = out.remove(from);
    out.insert(to, x);
    out
}

/// The tint of every track for moving the chosen track to its place. The chosen track can't be moved at all when it
/// is tied down, and a place is not offered when a tied-down track would be shifted by it.
pub fn tints_move(scores: &Scores, order: &[String], chosen: usize, rules: &Rules) -> Vec<Tint> {
    let unknown = || vec![Tint::plain(Kind::Unknown); order.len()];
    let Some(at) = places(scores, order) else { return unknown() };
    if chosen >= order.len() {
        return unknown();
    }
    let lock = locked(rules, order);
    let cost = |a: usize, b: usize| scores.cost(a, b);
    let total = |o: &[usize]| o.windows(2).map(|w| cost(w[0], w[1])).sum::<f64>();
    let before = total(&at);
    (0..order.len())
        .map(|i| {
            if i == chosen {
                Tint::plain(Kind::Chosen)
            } else if lock[chosen] || (chosen.min(i)..=chosen.max(i)).any(|k| k != chosen && lock[k]) {
                Tint::plain(Kind::Fixed)
            } else if !scores.analysed[at[i]] || !scores.analysed[at[chosen]] {
                Tint::plain(Kind::Unknown)
            } else {
                let delta = total(&moved(&at, chosen, i)) - before;
                Tint { kind: Kind::Swap, delta, heat: heat_of(delta) }
            }
        })
        .collect()
}

/// The small mark for a track the person has tied down: the start or end of the mix, a kept place, a group.
pub fn place_mark(ends: &crate::autodj_pairs::Ends, wishes: &crate::autodj_rules::Wishes, file: &str) -> String {
    let mut marks: Vec<String> = Vec::new();
    if ends.start.as_deref() == Some(file) {
        marks.push(crate::i18n::tr("start").to_string());
    } else if ends.end.as_deref() == Some(file) {
        marks.push(crate::i18n::tr("end").to_string());
    }
    if let Some(p) = wishes.pin_of(file) {
        let n = p + 1;
        marks.push(crate::i18n::tf!("kept at {n}"));
    }
    if let Some(t) = wishes.third_of(file) {
        marks.push(crate::autodj_rules::third_word(t));
    }
    if let Some(g) = wishes.group_of(file) {
        let n = g + 1;
        let (k, len) = wishes.groups.get(g).map_or((0, 0), |gr| (gr.iter().position(|f| f == file).unwrap_or(0) + 1, gr.len()));
        marks.push(crate::i18n::tf!("group {n}: {k}/{len}"));
    }
    marks.join(", ")
}

/// A short description of one transition, from the traits of the two tracks and what it costs.
fn edge(a: &Traits, b: &Traits, cost: f64) -> String {
    let key = a.key.zip(b.key);
    if let Some((x, y)) = key
        && x.distance(y) > 0.35
    {
        let (x, y) = (x.name(), y.name());
        return crate::i18n::tf!("keys clash: {x} into {y}");
    }
    if let Some((x, y)) = a.tempo.zip(b.tempo)
        && tempo_distance(x, y) > 0.7
    {
        let (x, y) = (x.round(), y.round());
        return crate::i18n::tf!("tempo jumps from {x} to {y} BPM");
    }
    let verdict = if cost < 0.6 { crate::i18n::tr("smooth") } else if cost < 1.2 { crate::i18n::tr("so-so") } else { crate::i18n::tr("rough") };
    let mut parts = Vec::new();
    if let Some((x, y)) = key {
        let (x, y) = (x.name(), y.name());
        parts.push(crate::i18n::tf!("into {y} from {x}"));
    }
    if let Some(t) = b.tempo {
        let t = t.round();
        parts.push(crate::i18n::tf!("out to {t} BPM"));
    }
    if parts.is_empty() {
        return crate::i18n::tf!("nothing is known of how they go together: {verdict}");
    }
    let parts = parts.join(", ");
    crate::i18n::tf!("{parts}: {verdict}")
}

/// For hovering a tinted track: what the swap would do, in words.
pub fn words(scores: &Scores, order: &[String], chosen: usize, other: usize, tint: &Tint, mode: Mode) -> String {
    match tint.kind {
        Kind::Chosen => return crate::i18n::tr("The track the swap or move is suggested for. Click a tinted track to use it.").to_string(),
        Kind::Fixed => return crate::i18n::tr("This track is kept in its place (the start or end of the mix, a pin, or a group kept together), so it isn't offered. Let it go first to move it.").to_string(),
        Kind::Unknown => return crate::i18n::tr("This track couldn't be analysed, so nothing can be said of how it would go there. Click to swap anyway.").to_string(),
        Kind::Swap => {}
    }
    let Some(at) = places(scores, order) else { return String::new() };
    let after = if mode == Mode::Move {
        moved(&at, chosen, other)
    } else {
        let mut after = at.clone();
        after.swap(chosen, other);
        after
    };
    // The transitions the change makes that weren't there before.
    let before: Vec<(usize, usize)> = at.windows(2).map(|w| (w[0], w[1])).collect();
    let starts: Vec<usize> = (0..after.len().saturating_sub(1)).filter(|&k| !before.contains(&(after[k], after[k + 1]))).collect();
    let edges: Vec<String> = starts.iter().map(|&k| edge(&scores.traits[after[k]], &scores.traits[after[k + 1]], scores.cost(after[k], after[k + 1]))).collect();
    let edges = edges.join("; ");
    let change = format!("{:+.1}", tint.delta);
    let verdict = match (tint.delta <= EASY, tint.heat < 0.5, mode) {
        (true, _, Mode::Swap) => crate::i18n::tr("Swapping keeps the mix flowing as well or better"),
        (false, true, Mode::Swap) => crate::i18n::tr("Swapping makes the mix a little worse"),
        (false, false, Mode::Swap) => crate::i18n::tr("Swapping makes the transitions much worse"),
        (true, _, Mode::Move) => crate::i18n::tr("Moving it here keeps the mix flowing as well or better"),
        (false, true, Mode::Move) => crate::i18n::tr("Moving it here makes the mix a little worse"),
        (false, false, Mode::Move) => crate::i18n::tr("Moving it here makes the transitions much worse"),
    };
    if mode == Mode::Move {
        return crate::i18n::tf!("{verdict} ({change}). After the move: {edges}. Click to move it here.");
    }
    crate::i18n::tf!("{verdict} ({change}). After the swap: {edges}. Click to swap.")
}

/// A swap's tints, for drawing them wherever the order is shown.
#[derive(Clone, Debug)]
pub struct SwapShow {
    pub order: Vec<String>,
    pub chosen: usize,
    pub tints: Vec<Tint>,
    pub scores: std::sync::Arc<Scores>,
    pub mode: Mode,
}

impl SwapShow {
    pub fn tint(&self, i: usize) -> Option<&Tint> {
        self.tints.get(i)
    }

    /// The words for hovering the track at `i`.
    pub fn words(&self, i: usize) -> String {
        self.tint(i).map_or_else(String::new, |t| words(&self.scores, &self.order, self.chosen, i, t, self.mode))
    }

    /// What a click on the track at `i` does, if it does anything: the two files to swap.
    pub fn click(&self, i: usize) -> Option<(String, String)> {
        self.tint(i)?.offered().then(|| (self.order[self.chosen].clone(), self.order[i].clone()))
    }
}

#[cfg(test)]
#[path = "autodj_swap_tests.rs"]
mod tests;

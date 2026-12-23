//! LimAmp's Auto DJ: the person's say over the order, and the search that keeps to it.
//!
//! Everything the person can ask for is one kind of rule for the search: some tracks are *anchored* at a place (the
//! start and end, a track kept in its place, the tracks already played when only the rest is re-ordered, and a run of
//! tracks kept together that has one of those inside it), and the rest are free to be put anywhere that is left. A
//! run of tracks kept together moves as one piece. The search never moves an anchored piece, and only puts free pieces
//! where they fit, so no rule is ever broken: rules that can't all be met are eased by `Rules::resolve`, which drops
//! the one that gives way and says why.
//!
//! The shape of the set (steady, building up, building up and winding down) is not a rule but a pull: a track's
//! loudness (the mean of its loudness curve, as `Traits` reads it) is ranked among the playlist's, and each place has
//! a rank it would like, so a set that builds up costs less than one that doesn't.

use crate::autodj_pairs::{Ends, Scores};
use std::time::{Duration, Instant};

/// How the energy of the set goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// As flows best, with no pull on the energy.
    #[default]
    Steady,
    /// Quiet to loud.
    BuildUp,
    /// Rising to a peak about two thirds through, then falling.
    BuildAndWind,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Shape::Steady, Shape::BuildUp, Shape::BuildAndWind];

    pub fn word(self) -> &'static str {
        match self {
            Shape::Steady => "steady",
            Shape::BuildUp => "build",
            Shape::BuildAndWind => "arc",
        }
    }

    pub fn from_word(word: &str) -> Option<Shape> {
        Shape::ALL.into_iter().find(|s| s.word() == word)
    }

    pub fn label(self) -> String {
        match self {
            Shape::Steady => crate::i18n::tr("Steady").to_string(),
            Shape::BuildUp => crate::i18n::tr("Build up").to_string(),
            Shape::BuildAndWind => crate::i18n::tr("Build up and wind down").to_string(),
        }
    }

    pub fn about(self) -> String {
        match self {
            Shape::Steady => crate::i18n::tr("The order that flows best, with no pull on the energy").to_string(),
            Shape::BuildUp => crate::i18n::tr("Quieter tracks first, louder ones later").to_string(),
            Shape::BuildAndWind => crate::i18n::tr("Rising to a peak about two thirds of the way through, then coming down").to_string(),
        }
    }

    /// The rank of loudness (0 the quietest track, 1 the loudest) a place `x` of the way through (0 to 1) would like.
    fn target(self, x: f64) -> Option<f64> {
        match self {
            Shape::Steady => None,
            Shape::BuildUp => Some(x),
            Shape::BuildAndWind => Some(if x <= 2.0 / 3.0 { x * 1.5 } else { 1.0 - (x - 2.0 / 3.0) * 2.4 }),
        }
    }
}

/// What the shape counts for beside how the tracks go into each other (per track, at the worst).
const SHAPE_WEIGHT: f64 = 3.0;

/// What each place a track is outside the third it is kept in costs: more than any order of transitions can gain.
const THIRD_WEIGHT: f64 = 100.0;

/// The tracks kept in their places and the tracks kept together, and the shape: what the person has asked for besides
/// the start and end. Kept per playlist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wishes {
    /// A track and the place it is kept at (counting from 0).
    pub pins: Vec<(String, usize)>,
    /// Runs of tracks kept back to back, in this order.
    pub groups: Vec<Vec<String>>,
    pub shape: Shape,
    /// A track and the third of the set (0 the first, 1 the middle, 2 the last) it is kept in.
    pub thirds: Vec<(String, u8)>,
}

/// The places (as a range, counting from 0) of a third of a set of `n` tracks: by count, so the three together cover
/// every place. None for a set too short to have thirds, or a third that isn't one.
pub fn third_places(third: u8, n: usize) -> Option<std::ops::Range<usize>> {
    if n < 3 || third > 2 {
        return None;
    }
    let t = usize::from(third);
    Some(t * n / 3..(t + 1) * n / 3)
}

/// The third (0 to 2) a place is in, in a set of `n` tracks.
#[cfg(test)]
pub fn third_of_place(place: usize, n: usize) -> Option<u8> {
    (0..3u8).find(|t| third_places(*t, n).is_some_and(|r| r.contains(&place)))
}

/// How the third is said to the person.
pub fn third_word(third: u8) -> String {
    match third {
        0 => crate::i18n::tr("first third").to_string(),
        1 => crate::i18n::tr("middle third").to_string(),
        _ => crate::i18n::tr("last third").to_string(),
    }
}

impl Wishes {
    pub fn is_empty(&self) -> bool {
        self.pins.is_empty() && self.groups.is_empty() && self.shape == Shape::Steady && self.thirds.is_empty()
    }

    /// The third a track is kept in (0 to 2), if it is kept in one.
    pub fn third_of(&self, file: &str) -> Option<u8> {
        self.thirds.iter().find(|(f, _)| f == file).map(|(_, t)| *t)
    }

    /// With a track kept in a third of the set of `n` tracks. Refused (in words) when the set is too short, the track
    /// starts or ends the mix or is kept at a place, or the third has no room left for it.
    pub fn with_third(&self, file: &str, third: u8, ends: &Ends, n: usize) -> Result<Wishes, String> {
        let Some(places) = third_places(third, n) else {
            return Err(crate::i18n::tr("A playlist needs at least three tracks to be split into thirds.").to_string());
        };
        if ends.start.as_deref() == Some(file) || ends.end.as_deref() == Some(file) {
            return Err(crate::i18n::tr("This track starts or ends the mix, so it is already kept in its place.").to_string());
        }
        if self.pin_of(file).is_some() {
            return Err(crate::i18n::tr("This track is kept at a place. Let it move first.").to_string());
        }
        let others = self.thirds.iter().filter(|(f, t)| *t == third && f != file).count();
        if others >= places.len() {
            let word = third_word(third);
            return Err(crate::i18n::tf!("The {word} is already full of tracks kept in it."));
        }
        let mut out = self.without_third(file);
        out.thirds.push((file.to_string(), third));
        Ok(out)
    }

    pub fn without_third(&self, file: &str) -> Wishes {
        Wishes { thirds: self.thirds.iter().filter(|(f, _)| f != file).cloned().collect(), ..self.clone() }
    }

    pub fn pin_of(&self, file: &str) -> Option<usize> {
        self.pins.iter().find(|(f, _)| f == file).map(|(_, p)| *p)
    }

    /// The number of the group (from 0) a track is in.
    pub fn group_of(&self, file: &str) -> Option<usize> {
        self.groups.iter().position(|g| g.iter().any(|f| f == file))
    }

    /// With a track kept at a place. Refused (in words) when another track is kept there, or the track is in a group
    /// (the group would have to move with it: take it out first).
    pub fn with_pin(&self, file: &str, place: usize, ends: &Ends, n: usize) -> Result<Wishes, String> {
        if ends.start.as_deref() == Some(file) || ends.end.as_deref() == Some(file) {
            return Err(crate::i18n::tr("This track starts or ends the mix, so it is already kept in its place.").to_string());
        }
        if place >= n || (place == 0 && ends.start.is_some()) || (place + 1 == n && ends.end.is_some()) {
            return Err(crate::i18n::tr("That place is taken by the start or the end of the mix. Clear that first.").to_string());
        }
        if let Some((other, _)) = self.pins.iter().find(|(f, p)| *p == place && f != file) {
            let other = std::path::Path::new(other).file_stem().map_or_else(|| other.clone(), |s| s.to_string_lossy().into_owned());
            let number = place + 1;
            return Err(crate::i18n::tf!("Place {number} is already kept for {other}. Let that one move first."));
        }
        let mut out = self.clone();
        out.pins.retain(|(f, _)| f != file);
        // A kept place says more than a third does.
        out.thirds.retain(|(f, _)| f != file);
        out.pins.push((file.to_string(), place));
        Ok(out)
    }

    pub fn without_pin(&self, file: &str) -> Wishes {
        Wishes { pins: self.pins.iter().filter(|(f, _)| f != file).cloned().collect(), ..self.clone() }
    }

    /// With these tracks kept together, in this order. A track can be in one group only.
    pub fn with_group(&self, tracks: &[String]) -> Result<Wishes, String> {
        if tracks.len() < 2 {
            return Err(crate::i18n::tr("Choose two or more tracks to keep together.").to_string());
        }
        if tracks.iter().any(|t| self.group_of(t).is_some()) {
            return Err(crate::i18n::tr("One of those tracks is already kept with others. Let that group go first.").to_string());
        }
        let mut out = self.clone();
        out.groups.push(tracks.to_vec());
        Ok(out)
    }

    pub fn without_group(&self, file: &str) -> Wishes {
        Wishes { groups: self.groups.iter().filter(|g| !g.iter().any(|f| f == file)).cloned().collect(), ..self.clone() }
    }

    /// Without what refers to tracks that aren't in the playlist any more (just forgotten).
    pub fn kept_in(&self, files: &[String]) -> Wishes {
        let n = files.len();
        let pins = self.pins.iter().filter(|(f, p)| files.contains(f) && *p < n).cloned().collect();
        let groups = self.groups.iter().map(|g| g.iter().filter(|f| files.contains(f)).cloned().collect::<Vec<_>>()).filter(|g| g.len() >= 2).collect();
        // A set too short for thirds has none.
        let thirds = if n >= 3 { self.thirds.iter().filter(|(f, _)| files.contains(f)).cloned().collect() } else { Vec::new() };
        Wishes { pins, groups, shape: self.shape, thirds }
    }

    /// Two tracks swapped in the playlist: a pin stays with its place (it goes to the track that takes it), and a
    /// group either of them is in is let go, with a word of it.
    pub fn swapped(&self, a: &str, b: &str) -> (Wishes, Vec<String>) {
        let mut notes = Vec::new();
        let pins = self.pins.iter().map(|(f, p)| (if f == a { b.to_string() } else if f == b { a.to_string() } else { f.clone() }, *p)).collect();
        let mut groups = Vec::new();
        for g in &self.groups {
            if g.iter().any(|f| f == a || f == b) {
                notes.push(crate::i18n::tr("A group of tracks kept together was let go, as one of its tracks moved out of it.").to_string());
            } else {
                groups.push(g.clone());
            }
        }
        (Wishes { pins, groups, shape: self.shape, thirds: self.thirds.clone() }, notes)
    }

    /// A track moved to another place in the playlist: pins and groups it is in are let go (the others stay).
    pub fn moved(&self, file: &str) -> (Wishes, Vec<String>) {
        let mut notes = Vec::new();
        if self.pin_of(file).is_some() || self.group_of(file).is_some() {
            notes.push(crate::i18n::tr("The track was kept in place or with others; that was let go as it moved.").to_string());
        }
        (self.without_pin(file).without_group(file), notes)
    }
}

/// All the rules for one search.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub ends: Ends,
    pub wishes: Wishes,
    /// The tracks at the front of the playlist that are left as they are (those already played, with the one
    /// playing), for re-ordering from here.
    pub frozen: usize,
}

/// A track's place: the piece it is in, from the start.
#[derive(Debug, Default)]
struct Pieces {
    /// Where each track has to be, if it does.
    anchor: Vec<Option<usize>>,
    /// Who is at each place, if it's decided.
    taken: Vec<Option<usize>>,
    /// Runs of tracks that move as one and aren't placed yet.
    free_groups: Vec<Vec<usize>>,
    notes: Vec<String>,
}

fn name_of(file: &str) -> String {
    std::path::Path::new(file).file_stem().map_or_else(|| file.to_string(), |s| s.to_string_lossy().into_owned())
}

impl Pieces {
    fn place(&mut self, track: usize, at: usize) -> bool {
        if at >= self.taken.len() || self.taken[at].is_some() || self.anchor[track].is_some_and(|a| a != at) {
            return false;
        }
        self.taken[at] = Some(track);
        self.anchor[track] = Some(at);
        true
    }
}

impl Rules {
    /// Works out what the rules come to for these files: the pieces that stay where they are, the runs that move as
    /// one, and what had to give way (in words). Higher rules win: the tracks already played, then the start and end,
    /// then tracks kept in place, then runs kept together.
    fn resolve(&self, files: &[String]) -> Pieces {
        let n = files.len();
        let find = |f: &str| files.iter().position(|x| x == f);
        let mut p = Pieces { anchor: vec![None; n], taken: vec![None; n], ..Pieces::default() };
        let frozen = self.frozen.min(n);
        for i in 0..frozen {
            p.place(i, i);
        }
        let ends = self.ends.kept_in(files);
        let (start, end) = (ends.start.as_deref().and_then(find), ends.end.as_deref().and_then(find));
        if let Some(s) = start
            && !p.place(s, 0)
            && p.anchor[s] != Some(0)
        {
            p.notes.push(crate::i18n::tf!("{name} can't start the mix: the tracks already played stay where they are.", name = name_of(&files[s])));
        }
        if let Some(e) = end.filter(|e| n > 1 && Some(*e) != start)
            && !p.place(e, n - 1)
            && p.anchor[e] != Some(n - 1)
        {
            p.notes.push(crate::i18n::tf!("{name} can't end the mix: that place is already taken.", name = name_of(&files[e])));
        }
        let wishes = self.wishes.kept_in(files);
        for (file, place) in &wishes.pins {
            let Some(t) = find(file) else { continue };
            let number = place + 1;
            let name = name_of(file);
            if p.anchor[t] == Some(*place) {
                continue;
            }
            if p.anchor[t].is_some() {
                p.notes.push(crate::i18n::tf!("{name} was to be kept at place {number}, but it already has to be elsewhere, so that wish was dropped."));
            } else if let Some(other) = p.taken[*place] {
                let other = name_of(&files[other]);
                p.notes.push(crate::i18n::tf!("{name} was to be kept at place {number}, but {other} has to be there, so that wish was dropped."));
            } else {
                p.place(t, *place);
            }
        }
        // Tracks kept together, one group after another.
        let mut used = vec![false; n];
        for g in &wishes.groups {
            let members: Vec<usize> = g.iter().filter_map(|f| find(f)).collect();
            let label = members.iter().map(|&t| name_of(&files[t])).collect::<Vec<_>>().join(", ");
            if members.len() < 2 || members.iter().any(|&t| used[t]) {
                p.notes.push(crate::i18n::tf!("The group ({label}) was dropped: a track can be in one group only."));
                continue;
            }
            let anchors: Vec<(usize, usize)> = members.iter().enumerate().filter_map(|(k, &t)| p.anchor[t].map(|a| (k, a))).collect();
            if anchors.is_empty() {
                // Free to go anywhere it fits (decided below).
                for &t in &members {
                    used[t] = true;
                }
                p.free_groups.push(members);
                continue;
            }
            // Pinned somewhere: the whole run has to sit round that place.
            let (k0, a0) = anchors[0];
            let ok = a0 >= k0
                && a0 - k0 + members.len() <= n
                && anchors.iter().all(|&(k, a)| a + k0 == a0 + k)
                && members.iter().enumerate().all(|(k, &t)| {
                    let at = a0 - k0 + k;
                    p.anchor[t].is_none_or(|a| a == at) && p.taken[at].is_none_or(|x| x == t)
                });
            if ok {
                for (k, &t) in members.iter().enumerate() {
                    used[t] = true;
                    if p.anchor[t].is_none() {
                        p.place(t, a0 - k0 + k);
                    }
                }
            } else {
                let (first, last) = (a0.saturating_sub(k0) + 1, a0.saturating_sub(k0) + members.len());
                p.notes.push(crate::i18n::tf!("The group ({label}) can't be kept together with the tracks that have to stay in place (it would need places {first} to {last}), so it was let go."));
            }
        }
        // The playlist's first track stays first unless something else has a say.
        if start.is_none() && frozen == 0 && p.taken.first().is_some_and(Option::is_none) && n > 0 && p.anchor[0].is_none() {
            match p.free_groups.iter().position(|g| g.contains(&0)) {
                Some(gi) if p.free_groups[gi][0] == 0 => {
                    let g = p.free_groups.remove(gi);
                    for (k, &t) in g.iter().enumerate() {
                        p.place(t, k);
                    }
                }
                Some(_) => {}
                None => {
                    p.place(0, 0);
                }
            }
        }
        // The free groups have to fit the gaps left between the anchored pieces; those that don't are let go.
        loop {
            let mut gaps = Self::gaps(&p.taken);
            let mut sizes: Vec<usize> = p.free_groups.iter().map(Vec::len).collect();
            sizes.sort_unstable_by(|a, b| b.cmp(a));
            let fits = sizes.iter().all(|&s| match gaps.iter_mut().find(|g| **g >= s) {
                Some(g) => {
                    *g -= s;
                    true
                }
                None => false,
            });
            if fits {
                break;
            }
            let dropped = p.free_groups.pop().unwrap_or_default();
            let label = dropped.iter().map(|&t| name_of(&files[t])).collect::<Vec<_>>().join(", ");
            p.notes.push(crate::i18n::tf!("The group ({label}) doesn't fit between the tracks that have to stay in place, so it was let go."));
        }
        p
    }

    /// The lengths of the runs of places not taken.
    fn gaps(taken: &[Option<usize>]) -> Vec<usize> {
        let mut gaps = Vec::new();
        let mut run = 0;
        for t in taken {
            if t.is_none() {
                run += 1;
            } else if run > 0 {
                gaps.push(run);
                run = 0;
            }
        }
        if run > 0 {
            gaps.push(run);
        }
        gaps
    }

    /// The places each track kept in a third may be at. A track that has to be at one place anyway (the start, the end,
    /// a kept place, one already played) has none: the rule is the lesser.
    fn third_windows(&self, files: &[String], pieces: &Pieces) -> Vec<Option<std::ops::Range<usize>>> {
        let n = files.len();
        let mut out = vec![None; n];
        for (file, third) in &self.wishes.kept_in(files).thirds {
            if let Some(t) = files.iter().position(|f| f == file).filter(|t| pieces.anchor[*t].is_none()) {
                out[t] = third_places(*third, n);
            }
        }
        out
    }

    /// The order of tracks (as places in `files`) the search comes to, and what gave way.
    pub fn search(&self, files: &[String], scores: &Scores, limit: Duration) -> (Vec<usize>, Vec<String>) {
        let pieces = self.resolve(files);
        let notes = pieces.notes.clone();
        let thirds = self.third_windows(files, &pieces);
        let search = Search::new(files.len(), pieces, scores, self.wishes.shape, thirds);
        let mut seq = search.greedy();
        search.improve(&mut seq, limit);
        (search.tracks(&seq), notes)
    }
}

/// The search over pieces: an order is a list of pieces, each a track or a run of tracks kept together.
pub struct Search<'a> {
    n: usize,
    /// The pieces, and whether each stays where it is.
    pub items: Vec<Vec<usize>>,
    fixed: Vec<bool>,
    scores: &'a Scores,
    /// How loud each track is among the playlist's, from 0 to 1, where it's known.
    rank: Vec<Option<f64>>,
    shape: Shape,
    /// The order of pieces the search starts from.
    start_order: Vec<usize>,
    /// Where each track kept in a third may be.
    windows: Vec<Option<std::ops::Range<usize>>>,
}

impl<'a> Search<'a> {
    fn new(n: usize, pieces: Pieces, scores: &'a Scores, shape: Shape, windows: Vec<Option<std::ops::Range<usize>>>) -> Search<'a> {
        let mut items: Vec<Vec<usize>> = Vec::new();
        let mut fixed = Vec::new();
        // The anchored pieces, in the order of their places: each track is a piece of its own, as none of them move.
        for t in pieces.taken.iter().flatten() {
            items.push(vec![*t]);
            fixed.push(true);
        }
        let anchored: std::collections::HashSet<usize> = items.iter().flatten().copied().collect();
        let grouped: std::collections::HashSet<usize> = pieces.free_groups.iter().flatten().copied().collect();
        for g in &pieces.free_groups {
            items.push(g.clone());
            fixed.push(false);
        }
        for t in 0..n {
            if !anchored.contains(&t) && !grouped.contains(&t) {
                items.push(vec![t]);
                fixed.push(false);
            }
        }
        let mut known: Vec<(usize, f64)> = (0..n).filter_map(|t| scores.traits.get(t).and_then(|x| x.energy).map(|e| (t, e))).collect();
        known.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut rank = vec![None; n];
        for (k, (t, _)) in known.iter().enumerate() {
            rank[*t] = Some(if known.len() > 1 { k as f64 / (known.len() - 1) as f64 } else { 0.5 });
        }
        let mut search = Search { n, items, fixed, scores, rank, shape, start_order: Vec::new(), windows };
        search.start_order = search.layout(&pieces);
        search
    }

    /// The order of pieces to start from: the anchored ones in their places, the gaps between them filled by going
    /// to the track that follows best each time.
    fn layout(&self, pieces: &Pieces) -> Vec<usize> {
        let n = self.n;
        let mut seq: Vec<usize> = Vec::new();
        let anchored: Vec<usize> = (0..self.items.len()).filter(|&i| self.fixed[i]).collect();
        let mut free_groups: Vec<usize> = (0..self.items.len()).filter(|&i| !self.fixed[i] && self.items[i].len() > 1).collect();
        let mut singles: Vec<usize> = (0..self.items.len()).filter(|&i| !self.fixed[i] && self.items[i].len() == 1).collect();
        // Which gap each group goes in (largest first, the first gap it fits).
        let mut gaps = Rules::gaps(&pieces.taken);
        let mut gap_groups: Vec<Vec<usize>> = vec![Vec::new(); gaps.len()];
        free_groups.sort_by_key(|&g| std::cmp::Reverse(self.items[g].len()));
        for g in free_groups {
            if let Some(k) = gaps.iter().position(|&l| l >= self.items[g].len()) {
                gaps[k] -= self.items[g].len();
                gap_groups[k].push(g);
            } else {
                singles.push(g);
            }
        }
        let gap_lengths = Rules::gaps(&pieces.taken);
        let mut next_anchored = anchored.into_iter();
        let (mut place, mut gap_no) = (0, 0);
        let mut prev: Option<usize> = None;
        while place < n {
            if pieces.taken[place].is_some() {
                let Some(item) = next_anchored.next() else { break };
                place += self.items[item].len();
                prev = self.items[item].last().copied();
                seq.push(item);
            } else {
                let mut remaining = gap_lengths.get(gap_no).copied().unwrap_or(0);
                let mut pending = gap_groups.get(gap_no).cloned().unwrap_or_default();
                gap_no += 1;
                place += remaining;
                while remaining > 0 {
                    let owed: usize = pending.iter().map(|&g| self.items[g].len()).sum();
                    let mut best: Option<(usize, f64, bool)> = None;
                    let consider = |item: usize, from_pending: bool, best: &mut Option<(usize, f64, bool)>| {
                        let first = self.items[item][0];
                        let pull = prev.map_or(0.0, |p| 0.3 * (first as f64 - p as f64).abs() / n.max(1) as f64);
                        let c = prev.map_or(0.0, |p| self.scores.cost(p, first)) + pull;
                        if best.is_none_or(|(_, b, _)| c < b - 1e-9) {
                            *best = Some((item, c, from_pending));
                        }
                    };
                    for &g in &pending {
                        if self.items[g].len() <= remaining {
                            consider(g, true, &mut best);
                        }
                    }
                    if remaining > owed {
                        for &s in &singles {
                            consider(s, false, &mut best);
                        }
                    }
                    let Some((item, _, from_pending)) = best else { break };
                    if from_pending {
                        pending.retain(|&g| g != item);
                    } else {
                        singles.retain(|&s| s != item);
                    }
                    remaining -= self.items[item].len();
                    prev = self.items[item].last().copied();
                    seq.push(item);
                }
            }
        }
        // Anything left over (it shouldn't be) goes on the end of its gap in the order it comes.
        for s in singles {
            seq.push(s);
        }
        seq
    }

    /// The order of pieces the search starts from.
    pub fn greedy(&self) -> Vec<usize> {
        self.start_order.clone()
    }

    /// The tracks of an order of pieces, in order.
    pub fn tracks(&self, seq: &[usize]) -> Vec<usize> {
        seq.iter().flat_map(|&i| self.items[i].iter().copied()).collect()
    }

    /// How much an order of pieces costs: the transitions between tracks, and the pull of the shape.
    pub fn objective(&self, seq: &[usize]) -> f64 {
        let mut total = 0.0;
        let mut prev: Option<usize> = None;
        let mut place = 0usize;
        let span = self.n.saturating_sub(1).max(1) as f64;
        for &i in seq {
            for &t in &self.items[i] {
                if let Some(p) = prev {
                    total += self.scores.cost(p, t);
                }
                if let Some((r, want)) = self.rank[t].zip(self.shape.target(place as f64 / span)) {
                    total += SHAPE_WEIGHT * (r - want) * (r - want);
                }
                // A track kept in a third costs far more than any transition for each place it is outside it.
                if let Some(w) = &self.windows[t] {
                    total += THIRD_WEIGHT * (w.start.saturating_sub(place) + (place + 1).saturating_sub(w.end)) as f64;
                }
                prev = Some(t);
                place += 1;
            }
        }
        total
    }

    /// Improves an order of pieces by moving them about for as long as that helps, within `limit`: a piece moved
    /// elsewhere in its gap, a stretch of single tracks reversed, two pieces of the same size swapped. Pieces that
    /// stay never move, so every rule still holds.
    pub fn improve(&self, seq: &mut [usize], limit: Duration) {
        let m = seq.len();
        let began = Instant::now();
        const EPS: f64 = 1e-7;
        // The gaps: which free stretch each place in the order is in.
        let mut gap: Vec<Option<usize>> = vec![None; m];
        let mut g = 0;
        let mut inside = false;
        for k in 0..m {
            if self.fixed[seq[k]] {
                if inside {
                    g += 1;
                    inside = false;
                }
            } else {
                gap[k] = Some(g);
                inside = true;
            }
        }
        let size = |k: usize, seq: &[usize]| self.items[seq[k]].len();
        let mut best = self.objective(seq);
        for _ in 0..500 {
            let mut better = false;
            for i in 0..m {
                let Some(gi) = gap[i] else { continue };
                // Moved elsewhere in its gap.
                for (j, gj) in gap.iter().enumerate() {
                    if j == i || *gj != Some(gi) {
                        continue;
                    }
                    let mut trial = seq.to_vec();
                    let x = trial.remove(i);
                    trial.insert(j, x);
                    let c = self.objective(&trial);
                    if c < best - EPS {
                        seq.copy_from_slice(&trial);
                        best = c;
                        better = true;
                    }
                }
                // A stretch of single tracks reversed.
                for j in i + 1..m {
                    if gap[j] != Some(gi) || (i..=j).any(|k| size(k, seq) != 1) {
                        break;
                    }
                    seq[i..=j].reverse();
                    let c = self.objective(seq);
                    if c < best - EPS {
                        best = c;
                        better = true;
                    } else {
                        seq[i..=j].reverse();
                    }
                }
                // Swapped with a piece of the same size (in any gap).
                for (j, gj) in gap.iter().enumerate().skip(i + 1) {
                    if gj.is_none() || size(j, seq) != size(i, seq) {
                        continue;
                    }
                    seq.swap(i, j);
                    let c = self.objective(seq);
                    if c < best - EPS {
                        best = c;
                        better = true;
                    } else {
                        seq.swap(i, j);
                    }
                }
                if began.elapsed() > limit {
                    return;
                }
            }
            if !better {
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "autodj_rules_tests.rs"]
mod tests;

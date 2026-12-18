//! LimAmp's Auto DJ: how well each track goes into each other one, and the search for the order that goes best.
//!
//! The cost of `b` after `a` is what the mix would really do. Where both tracks' beats are sure it is the chooser's own
//! score for the pair in Club (the way Club would mix them), turned round so that a lower number is better. Where they
//! aren't it is the rough distance of tempo, key and loudness, so that tracks nothing is known of still order sensibly.
//!
//! Working out all the pairs of a long playlist takes a few seconds, so the scores are worked out on several threads
//! and kept for as long as the analyses they came from don't change.

use crate::autodj::{Choice, Mode, Track};
use crate::autodj_order::{cost as traits_cost, Traits};
use crate::autodj_store::Analysis;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The chooser's scores run from 0 to 100; this turns a lost share of them into a cost on the same scale as the
/// distances (a perfect pair is 0, the worst about 2.6).
const CHOOSER_SCALE: f64 = 2.6;

/// How long the search for a better order may go on for.
pub const SEARCH_TIME: Duration = Duration::from_millis(1500);

/// Which track the person wants the mix to start and end with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    pub start: Option<String>,
    pub end: Option<String>,
}

impl Ends {
    pub fn is_empty(&self) -> bool {
        self.start.is_none() && self.end.is_none()
    }

    /// With this track to start with. A track can't both start and end the mix: that's refused, in words.
    pub fn with_start(&self, file: &str) -> Result<Ends, String> {
        if self.end.as_deref() == Some(file) {
            return Err(crate::i18n::tr("A track can't both start and end the mix. Choose another track, or clear the end first.").to_string());
        }
        Ok(Ends { start: Some(file.to_string()), end: self.end.clone() })
    }

    /// With this track to end with (refused the same way).
    pub fn with_end(&self, file: &str) -> Result<Ends, String> {
        if self.start.as_deref() == Some(file) {
            return Err(crate::i18n::tr("A track can't both start and end the mix. Choose another track, or clear the start first.").to_string());
        }
        Ok(Ends { start: self.start.clone(), end: Some(file.to_string()) })
    }

    /// Without a track that isn't in the playlist any more (it's just forgotten), and without an end that is also the
    /// start.
    pub fn kept_in(&self, files: &[String]) -> Ends {
        let here = |f: &Option<String>| f.clone().filter(|f| files.contains(f));
        let start = here(&self.start);
        let end = here(&self.end).filter(|e| Some(e) != start.as_ref());
        Ends { start, end }
    }

    /// Two tracks swapped places in the playlist: the first and last places keep their roles, so a mark moves to
    /// the track that takes its place.
    pub fn swapped(&self, a: &str, b: &str) -> Ends {
        let flip = |f: &Option<String>| f.as_ref().map(|f| if f == a { b.to_string() } else if f == b { a.to_string() } else { f.clone() });
        Ends { start: flip(&self.start), end: flip(&self.end) }
    }
}

/// How well every track goes into every other, for a playlist.
#[derive(Debug)]
pub struct Scores {
    files: Vec<String>,
    index: HashMap<String, usize>,
    pub traits: Vec<Traits>,
    /// Which tracks have an analysis (one that couldn't be read has none, and nothing is known to say how it mixes).
    pub analysed: Vec<bool>,
    /// `cost[a * n + b]`: how badly `b` follows `a`.
    cost: Vec<f32>,
    /// `stars[a * n + b]`: the most stars the person has given a transition from `a` into `b` (0 for none).
    stars: Vec<u8>,
}

impl Scores {
    /// Scores from what's known of tracks alone, with no analyses to ask the chooser.
    pub fn from_traits(files: &[String], traits: &[Traits]) -> Scores {
        let n = files.len();
        let traits: Vec<Traits> = (0..n).map(|i| traits.get(i).copied().unwrap_or_default()).collect();
        let mut cost = vec![0.0f32; n * n];
        for a in 0..n {
            for b in 0..n {
                if a != b {
                    cost[a * n + b] = traits_cost(&traits[a], &traits[b]) as f32;
                }
            }
        }
        Scores { index: index_of(files), files: files.to_vec(), analysed: traits.iter().map(|t| *t != Traits::default()).collect(), traits, cost, stars: vec![0; n * n] }
    }

    /// Scores from the analyses (None for a track that has none), using the chooser where both tracks' beats are sure.
    /// Pairs worked out before and unchanged are taken from the store. `stopped` is looked at now and then.
    pub fn build(files: &[String], analyses: &[Option<Arc<Analysis>>], stopped: &(dyn Fn() -> bool + Sync)) -> Scores {
        let n = files.len();
        let at = |i: usize| analyses.get(i).and_then(|a| a.clone());
        let traits: Vec<Traits> = (0..n).map(|i| Traits::of(at(i).as_deref())).collect();
        let sure: Vec<bool> = (0..n).map(|i| at(i).is_some_and(|a| crate::autodj_beats::Grid::of(&a).is_some_and(|g| g.confidence >= crate::autodj_beats::SURE))).collect();
        if n == 0 {
            return Scores { files: Vec::new(), index: HashMap::new(), traits, analysed: Vec::new(), cost: Vec::new(), stars: Vec::new() };
        }
        let mut cost = vec![f32::NAN; n * n];
        let ids: Vec<usize>;
        {
            let mut cache = lock();
            ids = (0..n).map(|i| cache.id_of(&files[i], at(i))).collect();
            for a in 0..n {
                for b in 0..n {
                    if a == b {
                        cost[a * n + b] = 0.0;
                    } else if let Some(c) = cache.pairs.get(&(ids[a], ids[b])) {
                        cost[a * n + b] = *c;
                    }
                }
            }
        }
        // The missing pairs, a share of the rows to each thread.
        let threads = std::thread::available_parallelism().map_or(2, std::num::NonZero::get).clamp(1, 4);
        let per = n.div_ceil(threads).max(1);
        let club = Choice { mode: Mode::Club, ..Choice::default() };
        let (traits_ref, sure_ref) = (&traits, &sure);
        std::thread::scope(|scope| {
            for (chunk, rows) in cost.chunks_mut(per * n.max(1)).enumerate() {
                let (analyses, club) = (analyses, &club);
                scope.spawn(move || {
                    for (r, row) in rows.chunks_mut(n).enumerate() {
                        let a = chunk * per + r;
                        if stopped() {
                            return;
                        }
                        for (b, slot) in row.iter_mut().enumerate() {
                            if slot.is_nan() {
                                let (x, y) = (analyses.get(a).and_then(Option::as_deref), analyses.get(b).and_then(Option::as_deref));
                                let own = pair_cost(club, &traits_ref[a], &traits_ref[b], x.filter(|_| sure_ref[a]), y.filter(|_| sure_ref[b]));
                                *slot = rated_cost(own, stars_between(x, y)) as f32;
                            }
                        }
                    }
                });
            }
        });
        // Only what was finished is kept (a stopped search leaves holes, which are cleared to a middling cost).
        {
            let mut cache = lock();
            for a in 0..n {
                for b in 0..n {
                    let c = cost[a * n + b];
                    if c.is_nan() {
                        let (x, y) = (at(a), at(b));
                        cost[a * n + b] = rated_cost(traits_cost(&traits[a], &traits[b]), stars_between(x.as_deref(), y.as_deref())) as f32;
                    } else if a != b {
                        cache.pairs.insert((ids[a], ids[b]), c);
                    }
                }
            }
        }
        let mut stars = vec![0u8; n * n];
        for a in 0..n {
            for b in 0..n {
                if a != b {
                    stars[a * n + b] = stars_between(at(a).as_deref(), at(b).as_deref()).unwrap_or(0);
                }
            }
        }
        Scores { index: index_of(files), files: files.to_vec(), analysed: (0..n).map(|i| at(i).is_some()).collect(), traits, cost, stars }
    }

    pub fn index(&self, file: &str) -> Option<usize> {
        self.index.get(file).copied()
    }

    /// How badly track `b` follows track `a` (by their places in `files`).
    pub fn cost(&self, a: usize, b: usize) -> f64 {
        f64::from(self.cost[a * self.files.len() + b])
    }

    /// The most stars the person has given a transition from track `a` into track `b`, if they've rated one.
    pub fn stars(&self, a: usize, b: usize) -> Option<u8> {
        self.stars.get(a * self.files.len() + b).copied().filter(|s| *s > 0)
    }
}

/// The most stars the person has given a transition from one analysed track into another.
fn stars_between(x: Option<&Analysis>, y: Option<&Analysis>) -> Option<u8> {
    x?.best_stars_into(&y?.hash)
}

/// The cost of a pair with the person's stars laid over it: what they've heard and liked is worth more than any
/// measurement, so four or five stars bring the cost down to at most what a pair the chooser scores 80% or 95% costs,
/// and one or two stars (when no way of going between them has been rated better) put it up to at least what 10% or
/// 35% costs. Three stars leave it as it was.
pub fn rated_cost(cost: f64, stars: Option<u8>) -> f64 {
    let as_score = |s: f64| CHOOSER_SCALE * (1.0 - s);
    match stars {
        Some(5) => cost.min(as_score(0.95)),
        Some(4) => cost.min(as_score(0.8)),
        Some(2) => cost.max(as_score(0.35)),
        Some(1) => cost.max(as_score(0.1)),
        _ => cost,
    }
}

fn index_of(files: &[String]) -> HashMap<String, usize> {
    let mut index = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        index.entry(f.clone()).or_insert(i);
    }
    index
}

/// The cost of one pair: Club's own score where the chooser has one, else the rough distances.
fn pair_cost(club: &Choice, a: &Traits, b: &Traits, x: Option<&Analysis>, y: Option<&Analysis>) -> f64 {
    if let (Some(x), Some(y)) = (x, y)
        && let Some(plan) = crate::autodj::plan(club, Track { analysis: Some(x), seconds: None }, Track { analysis: Some(y), seconds: None }, false)
        && let Some(why) = plan.why
    {
        return CHOOSER_SCALE * (1.0 - f64::from(why.score.min(100)) / 100.0);
    }
    traits_cost(a, b)
}

/// The pair scores kept from one search to the next, by track: a track's analysis changing (a new one on the shelf)
/// drops what was worked out with it.
#[derive(Default)]
struct Cache {
    ids: HashMap<String, usize>,
    held: Vec<Option<Arc<Analysis>>>,
    pairs: HashMap<(usize, usize), f32>,
}

impl Cache {
    fn id_of(&mut self, file: &str, analysis: Option<Arc<Analysis>>) -> usize {
        let id = match self.ids.get(file) {
            Some(id) => *id,
            None => {
                let id = self.held.len();
                self.ids.insert(file.to_string(), id);
                self.held.push(analysis.clone());
                return id;
            }
        };
        let same = match (&self.held[id], &analysis) {
            (None, None) => true,
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            _ => false,
        };
        if !same {
            self.held[id] = analysis;
            self.pairs.retain(|(a, b), _| *a != id && *b != id);
        }
        id
    }
}

static CACHE: std::sync::OnceLock<Mutex<Cache>> = std::sync::OnceLock::new();

fn lock() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.get_or_init(|| Mutex::new(Cache::default())).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The cost of a whole order.
#[cfg(test)]
pub fn path_cost(order: &[usize], cost: &dyn Fn(usize, usize) -> f64) -> f64 {
    order.windows(2).map(|w| cost(w[0], w[1])).sum()
}

/// How much the cost of an order changes if the tracks at `i` and `j` swap places: the transitions into and out of
/// both places, before and after (two places next to each other share one, which counts once). Negative is better.
pub fn swap_delta(order: &[usize], i: usize, j: usize, cost: &dyn Fn(usize, usize) -> f64) -> f64 {
    let (i, j) = (i.min(j), i.max(j));
    if i == j || j >= order.len() {
        return 0.0;
    }
    // The transitions are named by where they start.
    let mut starts: Vec<usize> = Vec::with_capacity(4);
    for k in [i.checked_sub(1), Some(i), j.checked_sub(1), Some(j)].into_iter().flatten() {
        if k + 1 < order.len() && !starts.contains(&k) {
            starts.push(k);
        }
    }
    let total = |o: &dyn Fn(usize) -> usize| starts.iter().map(|&k| cost(o(k), o(k + 1))).sum::<f64>();
    let before = total(&|k| order[k]);
    let after = total(&|k| if k == i { order[j] } else if k == j { order[i] } else { order[k] });
    after - before
}

#[cfg(test)]
#[path = "autodj_pairs_tests.rs"]
mod tests;

//! Which of a theme's several backdrop pictures a tab shows. Each tab has its own turn: a tab that first shows the
//! theme takes the next picture after the one the tab before it took (one count for the theme, in order or shuffled),
//! and from there moves on by itself when its own timer says, whatever the other tabs are doing. The working out is
//! plain numbers and a clock handed in, so it's tested with a made-up one.

use crate::backdrop::{Backdrop, Turn};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// The place in the order of pictures for a step: in order it goes round; shuffled, each round is a fresh order of
/// all of them (made from the seed), and the first of a round is never the last of the one before.
pub fn sequence_at(count: usize, shuffle: bool, seed: u64, step: u64) -> usize {
    if count <= 1 {
        return 0;
    }
    let (round, within) = (step / count as u64, (step % count as u64) as usize);
    if !shuffle {
        return within;
    }
    round_order(count, seed, round)[within]
}

/// A round's order: a fresh shuffle, turned about at its start if it would begin with the picture the round before ended on.
fn round_order(count: usize, seed: u64, round: u64) -> Vec<usize> {
    let mut last = None;
    let mut order = Vec::new();
    for r in 0..=round {
        order = shuffled(count, seed, r);
        if last == Some(order[0]) {
            order.swap(0, 1);
        }
        last = order.last().copied();
    }
    order
}

/// A fresh order of `count` places for a round, from a small generator seeded by the seed and the round.
fn shuffled(count: usize, seed: u64, round: u64) -> Vec<usize> {
    let mut state = seed ^ round.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut order: Vec<usize> = (0..count).collect();
    next();
    for i in (1..count).rev() {
        order.swap(i, (next() % (i as u64 + 1)) as usize);
    }
    order
}

/// A number made from the first picture's name, to seed the shuffles of a theme.
fn seed_of(file: &str) -> u64 {
    file.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)) | 1
}

/// What one tab has taken: where it is in the sequence and when it got there.
struct Taken {
    step: u64,
    since: f64,
}

/// What the theme's pictures are following the Audioscape's tracks has come to: the track last heard and the picture
/// every tab shows for it.
struct Follow {
    track: Option<String>,
    picture: String,
    changes: u64,
}

/// Which picture a new track gets: the one it was given, or else another of the theme's pictures (not the one showing,
/// when there are two or more) by a seeded choice, so the same run of tracks always goes the same way.
pub fn pick_for_track(b: &Backdrop, track: &str, available: &[String], showing: &str, seed: u64, there: &dyn Fn(&str) -> bool) -> String {
    if let Some(given) = b.picture_for_track(track, available).filter(|p| there(p)) {
        return given.to_string();
    }
    let others: Vec<&str> = b.files().into_iter().filter(|f| *f != showing && there(f)).collect();
    if others.is_empty() {
        return showing.to_string();
    }
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    for _ in 0..3 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    others[(x % others.len() as u64) as usize].to_string()
}

/// Every tab's turn, and the count of pictures taken by tabs of each theme (by its first picture).
#[derive(Default)]
pub struct Turns {
    counts: HashMap<String, u64>,
    tabs: HashMap<(u64, String), Taken>,
    /// Themes whose pictures follow the Audioscape's tracks, by first picture.
    follow: HashMap<String, Follow>,
    /// Where the count begins for a theme whose pictures move on only when Limoniter starts.
    start: u64,
}

impl Turns {
    pub fn with_start(start: u64) -> Turns {
        Turns { start, ..Turns::default() }
    }

    /// The picture a tab shows at `now` (seconds), taking the next in the theme's count if the tab hasn't shown this
    /// theme yet, and moving on if the tab's own time is up. `there` says whether a picture can be had: one that's gone
    /// is skipped.
    pub fn show(&mut self, tab: u64, b: &Backdrop, now: f64, there: &dyn Fn(&str) -> bool) -> String {
        let files = b.files();
        if files.len() < 2 {
            return b.file.clone();
        }
        if b.turn == Turn::Tracks {
            return self.follow.get(&b.file).map_or_else(|| b.file.clone(), |f| f.picture.clone());
        }
        let base = if b.turn == Turn::EachStart { self.start } else { 0 };
        let count = self.counts.entry(b.file.clone()).or_insert(base);
        let taken = self.tabs.entry((tab, b.file.clone())).or_insert_with(|| {
            let step = *count;
            *count += 1;
            Taken { step, since: now }
        });
        if let Turn::Minutes(minutes) = b.turn
            && now - taken.since >= f64::from(minutes) * 60.0
        {
            taken.step += 1;
            taken.since = now;
        }
        let seed = seed_of(&b.file);
        (0..files.len() as u64).map(|skip| files[sequence_at(files.len(), b.shuffle, seed, taken.step + skip)]).find(|f| there(f)).unwrap_or(&b.file).to_string()
    }

    /// The track heard now (if one is playing) and the tracks the Audioscape lists. When it isn't the one before, the
    /// pictures of every tab showing the theme change to the one for it.
    pub fn track_heard(&mut self, b: &Backdrop, track: Option<&str>, available: &[String], there: &dyn Fn(&str) -> bool) {
        let Some(track) = track.filter(|_| b.turn == Turn::Tracks && !b.more.is_empty()) else { return };
        let follow = self.follow.entry(b.file.clone()).or_insert_with(|| Follow { track: None, picture: b.file.clone(), changes: 0 });
        if follow.track.as_deref() == Some(track) {
            return;
        }
        follow.changes += 1;
        follow.track = Some(track.to_string());
        follow.picture = pick_for_track(b, track, available, &follow.picture, seed_of(&b.file) ^ follow.changes, there);
    }

    /// Moves a tab on to the next picture at once.
    pub fn next(&mut self, tab: u64, b: &Backdrop, now: f64) {
        if b.turn == Turn::Tracks {
            let files = b.files();
            if let Some(follow) = self.follow.get_mut(&b.file) {
                let at = files.iter().position(|f| *f == follow.picture).unwrap_or(0);
                follow.picture = files[(at + 1) % files.len()].to_string();
            }
            return;
        }
        if let Some(taken) = self.tabs.get_mut(&(tab, b.file.clone())) {
            taken.step += 1;
            taken.since = now;
        }
    }

    /// Lets go of what tabs that have been closed took.
    pub fn forget_closed(&mut self, open: &[u64]) {
        self.tabs.retain(|(tab, _), _| open.contains(tab));
    }
}

thread_local! {
    static TURNS: RefCell<Option<Turns>> = const { RefCell::new(None) };
    static FRONT: Cell<u64> = const { Cell::new(0) };
    static NEXT_TAB: Cell<u64> = const { Cell::new(1) };
    static NOW: Cell<f64> = const { Cell::new(0.0) };
}

/// A number for a new tab, which it keeps as long as it's open.
pub fn new_tab_id() -> u64 {
    NEXT_TAB.with(|n| n.replace(n.get() + 1))
}

/// Says which tab is in front, whose picture the editor shows.
pub fn set_front(tab: u64) {
    FRONT.with(|f| f.set(tab));
}

/// Whether a picture can be had: one of the examples, or a file still in the themes folder.
pub fn there(file: &str) -> bool {
    file.starts_with(crate::backdrop::BUILT_IN) || crate::backdrop_gradient::is_gradient(file) || crate::backdrop::folder().is_some_and(|f| f.join(file).is_file()) || cfg!(test)
}

/// Which pictures of a backdrop have gone from the themes folder.
pub fn missing(b: &Backdrop) -> Vec<String> {
    b.files().into_iter().filter(|f| !there(f)).map(str::to_string).collect()
}

/// The count that starts a run: how many runs have been made before, kept in the themes folder, and now one more.
fn run_count() -> u64 {
    if cfg!(test) {
        return 0;
    }
    let Some(file) = crate::backdrop::folder().map(|f| f.join("backdrop-starts.txt")) else { return 0 };
    let before = std::fs::read_to_string(&file).ok().and_then(|t| t.trim().parse::<u64>().ok()).unwrap_or(0);
    if file.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok()) {
        let _ = std::fs::write(&file, (before + 1).to_string());
    }
    before
}

fn with_turns<T>(f: impl FnOnce(&mut Turns) -> T) -> T {
    TURNS.with(|t| {
        let mut slot = t.borrow_mut();
        f(slot.get_or_insert_with(|| Turns::with_start(run_count())))
    })
}

/// The picture a tab shows now.
pub fn shown(tab: u64, b: &Backdrop, now: f64) -> String {
    NOW.with(|n| n.set(now));
    with_turns(|t| t.show(tab, b, now, &there))
}

/// The Audioscape's track heard now, for a theme whose pictures follow the tracks.
pub fn track_heard(b: &Backdrop, track: Option<&str>, available: &[String]) {
    with_turns(|t| t.track_heard(b, track, available, &there));
}

/// The picture the tab in front shows now.
pub fn shown_in_front(b: &Backdrop, now: f64) -> String {
    shown(FRONT.with(Cell::get), b, now)
}

/// Moves the tab in front to its next picture.
pub fn next_in_front(b: &Backdrop) {
    let now = NOW.with(Cell::get);
    with_turns(|t| t.next(FRONT.with(Cell::get), b, now));
}

/// Lets go of the tabs that have closed.
pub fn forget_closed(open: &[u64]) {
    with_turns(|t| t.forget_closed(open));
}

#[cfg(test)]
#[path = "backdrop_turns_tests.rs"]
mod tests;

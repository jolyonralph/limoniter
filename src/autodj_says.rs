//! What each transition of the mix will really do in the mode chosen, and, where it falls back to a plain fade, why;
//! and a one-line summary of the whole list. The modes DJ, Club and Crazy use their blends only where the beats (or
//! keys, or voices) are sure enough, so on real music they can sound just like Smooth; these words say so, and why.
//!
//! Nothing here plans anything: it reads the plan the engine makes (`autodj::plan`) and asks `autodj` for the reason
//! a beatmatch wasn't used.

use crate::autodj::{self, Choice, Kind, Mode, NoBeat, Plan, Track};
use crate::autodj_choose::{Held, Pick};
use crate::autodj_fx::Effect;
use crate::autodj_store::Analysis;
use crate::i18n::{tf, tr};

/// The short reasons a blend isn't used, for the summary of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Short {
    Unsure,
    NoBeats,
    Tempo,
    Room,
    Key,
    Vocals,
    Quality,
    Score,
}

impl Short {
    pub fn label(self) -> &'static str {
        match self {
            Short::Unsure => tr("beats not sure"),
            Short::NoBeats => tr("no beats found"),
            Short::Tempo => tr("tempos too far apart"),
            Short::Room => tr("no room for a blend"),
            Short::Key => tr("keys clash"),
            Short::Vocals => tr("voices would clash"),
            Short::Quality => tr("quiet or clipping part"),
            Short::Score => tr("no blend scored well enough"),
        }
    }
}

/// What a transition comes to, for counting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fate {
    /// Auto DJ is off.
    #[default]
    Off,
    /// Set by hand.
    Hand,
    /// Not enough is known yet.
    NotYet,
    /// A beatmatched blend (DJ's, or Club's second choice).
    Matched,
    /// One of Club's long blends from phrase to phrase.
    Phrase,
    /// One of Crazy's tricks.
    Trick,
    /// A plain crossfade, because that is what the mode does (Smooth) ...
    Crossfade,
    /// ... or because a blend wasn't possible, for the reason given.
    Fallback(Short),
    /// A short overlap (Radio).
    Overlap,
    /// The song is left to end, the next coming in as it dies away.
    Left,
    /// Straight on (Album).
    Gapless,
}

/// What one transition says of itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Says {
    pub fate: Fate,
    pub words: String,
}

/// What `says` is given for the transition from one song into the next.
pub struct Pair<'a> {
    pub choice: Choice,
    pub out: Track<'a>,
    pub inc: Track<'a>,
    pub out_title: &'a str,
    pub inc_title: &'a str,
    /// Auto DJ's plan for it (with the person's by-hand one in place of its own), if it has one.
    pub plan: Option<Plan>,
    pub by_hand: bool,
    pub same_album: bool,
}

fn seconds(plan: &Plan) -> String {
    format!("{:.1}", crate::autodj_tab::overlap_seconds(plan))
}

/// The reason a beatmatch wasn't made, as the end of a sentence.
pub fn no_beat_words(why: &NoBeat, out_title: &str, inc_title: &str) -> String {
    match why {
        NoBeat::Ending => tf!("{out_title} dies away by itself, so it isn't cut into"),
        NoBeat::NoBeats { out: true, inc: true } => tf!("no beat was found in {out_title} or {inc_title}"),
        NoBeat::NoBeats { out: true, .. } => tf!("no beat was found in {out_title}"),
        NoBeat::NoBeats { .. } => tf!("no beat was found in {inc_title}"),
        NoBeat::Unsure { out: Some(_), inc: Some(_) } => tf!("the beats of {out_title} and {inc_title} aren't sure"),
        NoBeat::Unsure { out: Some(sure), .. } => tf!("the beat of {out_title} isn't sure ({sure}%)"),
        NoBeat::Unsure { inc: Some(sure), .. } => tf!("the beat of {inc_title} isn't sure ({sure}%)"),
        NoBeat::Unsure { .. } => tr("the beats aren't sure").to_string(),
        NoBeat::Tempo { out_bpm, in_bpm, most } => {
            let (a, b, most) = (format!("{out_bpm:.0}"), format!("{in_bpm:.0}"), format!("{most:.0}"));
            tf!("tempos too far apart ({a} and {b} BPM; largest change {most}%)")
        }
        NoBeat::NoRoom => tf!("no bar of {out_title} leaves room for a blend"),
        NoBeat::NoIntro => tf!("the first bar of {inc_title} couldn't be found"),
    }
}

fn short_of(why: &NoBeat) -> Short {
    match why {
        NoBeat::Ending | NoBeat::NoRoom | NoBeat::NoIntro => Short::Room,
        NoBeat::NoBeats { .. } => Short::NoBeats,
        NoBeat::Unsure { .. } => Short::Unsure,
        NoBeat::Tempo { .. } => Short::Tempo,
    }
}

/// What Club found wrong with the best blend it tried, as the end of a sentence, and in a word.
fn held_words(held: Option<Held>, keys: Option<(crate::autodj_order::Camelot, crate::autodj_order::Camelot)>) -> (String, Short) {
    match held {
        Some(Held::Key) => match keys {
            Some((a, b)) => (tf!("the keys clash ({one} into {two})", one = a.name(), two = b.name()), Short::Key),
            None => (tr("the keys clash").to_string(), Short::Key),
        },
        Some(Held::Vocals) => (tr("two voices would be heard at once").to_string(), Short::Vocals),
        Some(Held::Quality) => (tr("it would be over a very quiet or clipping part").to_string(), Short::Quality),
        Some(Held::Rhythm) => (tr("the beats are not sure enough to line up").to_string(), Short::Unsure),
        _ => (tr("none scored well enough").to_string(), Short::Score),
    }
}

/// How many beats a beatmatched blend is, read from the outgoing track's own grid.
fn beats_in(plan: &Plan, out: Option<&Analysis>) -> Option<u32> {
    let grid = crate::autodj_beats::Grid::of(out?)?;
    let period = grid.period_at(plan.mix_at);
    (period > 0.0).then(|| ((plan.out_end - plan.mix_at) / period).round() as u32)
}

fn matched_words(plan: &Plan, out: Option<&Analysis>) -> String {
    let on = plan.beat.is_some_and(|b| b.bars);
    match (beats_in(plan, out), on) {
        (Some(beats), true) => tf!("Beatmatched blend, {beats} beats on a bar"),
        (Some(beats), false) => tf!("Beatmatched blend, {beats} beats on a beat"),
        (None, _) => tf!("Beatmatched blend, {seconds} s", seconds = seconds(plan)),
    }
}

/// What the transition is, and why, in the mode chosen.
pub fn says(p: &Pair) -> Says {
    let says = |fate, words: String| Says { fate, words };
    let mode = p.choice.mode;
    if mode == Mode::Off {
        return says(Fate::Off, tr("Auto DJ is off, so each song plays to its end and the next follows").to_string());
    }
    let Some(plan) = p.plan else {
        return says(Fate::NotYet, tr("Not analysed yet").to_string());
    };
    if p.by_hand {
        return says(Fate::Hand, tf!("Set by hand: {what}", what = crate::autodj_tab::describe(&plan)));
    }
    let (out, inc) = (p.out.analysis, p.inc.analysis);
    let what = crate::autodj_tab::describe(&plan);
    if out.is_none() {
        // Nothing is known of the song going out, so whatever the mode, it is the plain short crossfade.
        return says(Fate::NotYet, tf!("{what}: not analysed yet, so a plain one for now"));
    }
    if mode == Mode::Album {
        return says(Fate::Gapless, tf!("{what}: Album keeps each song's own ending", what = if plan.kind == Kind::Gapless { tr("Gapless").to_string() } else { what.clone() }));
    }
    // A song that dies away by itself is never cut into, in any mode.
    if !plan.fade_out && matches!(plan.kind, Kind::Overlap | Kind::Gapless) && !(mode == Mode::Crazy && inc.is_some() && trick_of(p, &plan).is_some()) {
        let title = p.out_title;
        // DJ, Club and Crazy blend out of a song that dies away unless Keep songs whole is on; where they didn't, the
        // reason the beatmatch wasn't made is the reason given.
        if matches!(mode, Mode::Dj | Mode::Club | Mode::Crazy)
            && !p.choice.whole
            && let Some(no) = autodj::beatmatch_reason(&p.choice, p.out, p.inc, p.same_album, 1.0).filter(|no| *no != NoBeat::Ending)
        {
            let why = no_beat_words(&no, p.out_title, p.inc_title);
            return says(Fate::Fallback(short_of(&no)), tf!("Left to end: {title} dies away by itself, as {why}"));
        }
        return says(Fate::Left, tf!("Left to end: {title} dies away by itself"));
    }
    match mode {
        Mode::Radio => says(Fate::Overlap, tf!("Short overlap, {seconds} s: the silence at the ends is trimmed", seconds = seconds(&plan))),
        Mode::Smooth => {
            let timed = out.is_some_and(|a| a.ending().0 == crate::autodj_measure::Ending::FadeOut && a.ending().1.confidence >= autodj::SURE);
            if timed && p.choice.smooth.is_none() {
                let title = p.out_title;
                says(Fate::Crossfade, tf!("Crossfade, {seconds} s, timed to the fade-out of {title}", seconds = seconds(&plan)))
            } else {
                says(Fate::Crossfade, tf!("Crossfade, {seconds} s", seconds = seconds(&plan)))
            }
        }
        _ => dj_family(p, &plan, &what),
    }
}

/// The trick Crazy plays in a plan, if the plan is one of its tricks.
fn trick_of(p: &Pair, plan: &Plan) -> Option<crate::autodj_fx::Trick> {
    let (out, inc) = (p.out.analysis?, p.inc.analysis?);
    match crate::autodj_fx::design(&p.choice, plan, Some(out), Some(inc), 1.0).effect {
        Some(Effect::Trick(t)) => Some(t),
        _ => None,
    }
}

/// DJ, Club and Crazy: a blend where one was possible, else a fade, and the reason.
fn dj_family(p: &Pair, plan: &Plan, what: &str) -> Says {
    let says = |fate, words: String| Says { fate, words };
    let (out_title, inc_title) = (p.out_title, p.inc_title);
    if p.inc.analysis.is_none() {
        return says(Fate::NotYet, tf!("{what}: {inc_title} isn't analysed yet, so a fade for now"));
    }
    if let Some(trick) = trick_of(p, plan) {
        let name = Effect::Trick(trick).label();
        return says(Fate::Trick, tf!("{name} on a beat of {out_title}, the next song in on the beat"));
    }
    let blend = |plan: &Plan| matched_words(plan, p.out.analysis);
    if p.choice.mode == Mode::Club
        && let Some(w) = plan.why
    {
        return match w.pick {
            Pick::Long | Pick::Blend => says(Fate::Phrase, tf!("Phrase blend over {bars} bars, the best of {tried} ways tried (scoring {score}%)", bars = w.bars, tried = w.tried, score = w.score)),
            Pick::Dj => {
                let (held, _) = held_words(w.held, w.keys);
                says(Fate::Matched, tf!("{blend}: no blend from phrase to phrase was used, as {held}", blend = blend(plan)))
            }
            Pick::Fade => {
                let (held, short) = held_words(w.held, w.keys);
                let then = match autodj::beatmatch_reason(&p.choice, p.out, p.inc, p.same_album, 1.0) {
                    Some(no) => no_beat_words(&no, out_title, inc_title),
                    None => tr("a beatmatch wasn't possible").to_string(),
                };
                says(Fate::Fallback(short), tf!("{what}: {held}, and {then}"))
            }
        };
    }
    if plan.beat.is_some() {
        return says(Fate::Matched, blend(plan));
    }
    match autodj::beatmatch_reason(&p.choice, p.out, p.inc, p.same_album, 1.0) {
        Some(no) => says(Fate::Fallback(short_of(&no)), tf!("{what}: {why}", why = no_beat_words(&no, out_title, inc_title))),
        None => says(Fate::Crossfade, what.to_string()),
    }
}

/// One line for the whole list in the mode chosen: what the transitions come to, and how much of the list is yet to
/// be listened to. `listened` is how many of the `total` songs have been analysed.
pub fn summary(choice: &Choice, says: &[Says], listened: usize, total: usize) -> String {
    let count = |f: &dyn Fn(Fate) -> bool| says.iter().filter(|s| f(s.fate)).count();
    let n = says.len();
    let name = choice.mode.label();
    let hand = count(&|f| f == Fate::Hand);
    let mut line = if choice.mode == Mode::Off {
        tr("Auto DJ is off: each song plays to its end and the next follows").to_string()
    } else if n == 0 {
        tf!("{name}: no transitions yet")
    } else {
        let left = count(&|f| f == Fate::Left);
        let mut text = match choice.mode {
            Mode::Radio => match count(&|f| f == Fate::Overlap) {
                1 => tr("1 short overlap").to_string(),
                k => tf!("{k} short overlaps"),
            },
            Mode::Smooth => match count(&|f| f == Fate::Crossfade) {
                1 => tr("1 crossfade").to_string(),
                k => tf!("{k} crossfades"),
            },
            Mode::Album => tr("all gapless").to_string(),
            _ => {
                let matched = count(&|f| f == Fate::Matched);
                let mut parts = Vec::new();
                if choice.mode == Mode::Crazy {
                    parts.push(match count(&|f| f == Fate::Trick) {
                        1 => tr("1 trick").to_string(),
                        k => tf!("{k} tricks"),
                    });
                }
                if choice.mode == Mode::Club {
                    parts.push(match count(&|f| f == Fate::Phrase) {
                        1 => tr("1 phrase blend").to_string(),
                        k => tf!("{k} phrase blends"),
                    });
                }
                parts.push(tf!("{matched} of {n} transitions beatmatched"));
                let mut why: Vec<(Short, usize)> = Vec::new();
                for s in says {
                    if let Fate::Fallback(w) = s.fate {
                        match why.iter_mut().find(|(x, _)| *x == w) {
                            Some((_, k)) => *k += 1,
                            None => why.push((w, 1)),
                        }
                    }
                }
                if !why.is_empty() {
                    let fades: usize = why.iter().map(|(_, k)| *k).sum();
                    why.sort_by_key(|(_, k)| std::cmp::Reverse(*k));
                    let reasons = why.iter().take(2).map(|(w, _)| w.label()).collect::<Vec<_>>().join(", ");
                    parts.push(tf!("{fades} fade ({reasons})"));
                }
                parts.join(", ")
            }
        };
        if left > 0 && choice.mode != Mode::Album {
            text = tf!("{text}, {left} left to end");
        }
        tf!("{name}: {text}")
    };
    if hand > 0 && choice.mode != Mode::Off {
        line = tf!("{line}, {hand} set by hand");
    }
    if listened < total {
        line = tf!("{line}. Analysing {listened} of {total} tracks");
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autodj_measure::Ending;
    use crate::autodj_store::{Hand, Loudness, Shape, Silence, Sure};

    /// A track of `length` seconds ending as `kind` from `at`, with a steady beat at `bpm` that the analysis is
    /// `sure` of (none when `sure` is 0).
    fn track(file: &str, length: f64, kind: Ending, at: f64, bpm: f64, sure: u8) -> Analysis {
        let mut a = Analysis {
            file: file.to_string(),
            loudness: Loudness { version: 1, integrated: Sure::new(-12.0, 95), blocks: 1000, true_peak: Sure::new(-0.5, 95) },
            silence: Silence { version: 1, length, made: false, start: Sure::new(0.8, 90), end: Sure::new(length - 2.0, 90) },
            shape: Shape { version: 1, fade_in: Sure::new(0.0, 85), ending: kind, ending_at: Sure::new(at, 85) },
            ..Analysis::default()
        };
        if sure > 0 {
            let period = 60.0 / bpm;
            let beats: Vec<f64> = (0..).map(|i| 0.3 + f64::from(i) * period).take_while(|t| *t < length - 1.0).collect();
            a.later.bars = crate::autodj_store::Times { version: 1, at: beats.iter().step_by(4).copied().collect(), confidence: 90 };
            a.later.beats = crate::autodj_store::Times { version: 1, at: beats, confidence: sure };
            a.later.rhythm.bpm = Sure::new(bpm, sure);
        }
        a
    }

    fn mix(mode: Mode, out: &Analysis, inc: Option<&Analysis>) -> Says {
        mix_as(Choice { mode, ..Choice::default() }, out, inc)
    }

    fn mix_as(choice: Choice, out: &Analysis, inc: Option<&Analysis>) -> Says {
        let (o, i) = (Track { analysis: Some(out), seconds: None }, Track { analysis: inc, seconds: None });
        let plan = autodj::plan(&choice, o, i, true);
        let hand = out.transition_by_hand().is_some();
        says(&Pair { choice, out: o, inc: i, out_title: "Lemon Drops", inc_title: "Zest of Life", plan, by_hand: hand, same_album: true })
    }

    fn fading(bpm: f64, sure: u8) -> Analysis {
        track("/music/a.flac", 200.0, Ending::FadeOut, 190.0, bpm, sure)
    }

    fn coming(bpm: f64, sure: u8) -> Analysis {
        track("/music/b.flac", 180.0, Ending::Abrupt, 178.0, bpm, sure)
    }

    #[test]
    fn dj_says_a_blend_where_the_beats_are_sure_and_why_not_where_they_are_not() {
        let blend = mix(Mode::Dj, &fading(124.0, 90), Some(&coming(120.0, 90)));
        assert_eq!(blend.fate, Fate::Matched);
        assert_eq!(blend.words, "Beatmatched blend, 16 beats on a bar", "{blend:?}");
        // The beat of the song going out isn't sure.
        let unsure = mix(Mode::Dj, &fading(124.0, 41), Some(&coming(120.0, 90)));
        assert_eq!(unsure.fate, Fate::Fallback(Short::Unsure));
        assert!(unsure.words.starts_with("Crossfade, ") && unsure.words.ends_with("the beat of Lemon Drops isn't sure (41%)"), "{unsure:?}");
        // The one coming in.
        let unsure = mix(Mode::Dj, &fading(124.0, 90), Some(&coming(120.0, 30)));
        assert!(unsure.words.ends_with("the beat of Zest of Life isn't sure (30%)"), "{unsure:?}");
        // Both.
        let unsure = mix(Mode::Dj, &fading(124.0, 40), Some(&coming(120.0, 30)));
        assert!(unsure.words.ends_with("the beats of Lemon Drops and Zest of Life aren't sure"), "{unsure:?}");
        // Tempos too far apart.
        let apart = mix(Mode::Dj, &fading(128.0, 90), Some(&coming(92.0, 90)));
        assert_eq!(apart.fate, Fate::Fallback(Short::Tempo));
        assert!(apart.words.ends_with("tempos too far apart (128 and 92 BPM; largest change 6%)"), "{apart:?}");
        // No beats found at all.
        let none = mix(Mode::Dj, &fading(124.0, 0), Some(&coming(120.0, 90)));
        assert_eq!(none.fate, Fate::Fallback(Short::NoBeats));
        assert!(none.words.ends_with("no beat was found in Lemon Drops"), "{none:?}");
        // The next isn't listened to yet.
        let waiting = mix(Mode::Dj, &fading(124.0, 90), None);
        assert_eq!(waiting.fate, Fate::NotYet);
        assert!(waiting.words.contains("Zest of Life isn't analysed yet"), "{waiting:?}");
    }

    #[test]
    fn a_song_that_dies_away_is_left_to_end_by_smooth_and_with_songs_kept_whole_and_mixed_out_before_it_otherwise() {
        let natural = track("/music/a.flac", 200.0, Ending::Decay, 195.0, 124.0, 90);
        let next = coming(120.0, 90);
        for (mode, whole) in [(Mode::Smooth, false), (Mode::Smooth, true), (Mode::Dj, true), (Mode::Club, true)] {
            let says = mix_as(Choice { mode, whole, ..Choice::default() }, &natural, Some(&next));
            assert_eq!(says.fate, Fate::Left, "{mode:?}, whole {whole}: {says:?}");
            assert_eq!(says.words, "Left to end: Lemon Drops dies away by itself");
        }
        // DJ and Club beatmatch out of it before the last sound rings away.
        for mode in [Mode::Dj, Mode::Club] {
            let says = mix_as(Choice { mode, whole: false, ..Choice::default() }, &natural, Some(&next));
            assert_ne!(says.fate, Fate::Left, "{mode:?}: {says:?}");
            assert!(!says.words.starts_with("Left to end"), "{mode:?}: {says:?}");
        }
    }

    #[test]
    fn each_mode_says_what_it_does() {
        let (a, b) = (fading(124.0, 90), coming(120.0, 90));
        let smooth = mix(Mode::Smooth, &a, Some(&b));
        assert_eq!(smooth.fate, Fate::Crossfade);
        assert!(smooth.words.starts_with("Crossfade, ") && smooth.words.ends_with("timed to the fade-out of Lemon Drops"), "{smooth:?}");
        let radio = mix(Mode::Radio, &a, Some(&b));
        assert_eq!(radio.fate, Fate::Overlap);
        assert!(radio.words.starts_with("Short overlap, "), "{radio:?}");
        let album = mix(Mode::Album, &a, Some(&b));
        assert_eq!(album.fate, Fate::Gapless);
        assert!(album.words.starts_with("Gapless"), "{album:?}");
        assert_eq!(mix(Mode::Off, &a, Some(&b)).fate, Fate::Off);
        // Club either blends from phrase to phrase, or says it used DJ's blend or the fade, and why.
        let club = mix(Mode::Club, &a, Some(&b));
        assert!(matches!(club.fate, Fate::Phrase | Fate::Matched | Fate::Fallback(_)), "{club:?}");
        assert!(!club.words.is_empty());
        // Set by hand.
        let mut by_hand = a.clone();
        by_hand.set_transition_by_hand(Some(Hand { kind: crate::autodj::Kind::Overlap, length: 3.0, at: Some(100.0) }));
        let hand = mix(Mode::Dj, &by_hand, Some(&b));
        assert_eq!(hand.fate, Fate::Hand);
        assert!(hand.words.starts_with("Set by hand: "), "{hand:?}");
        // Nothing planned yet: the song going out's length isn't known.
        let choice = Choice { mode: Mode::Smooth, ..Choice::default() };
        let unknown = says(&Pair { choice, out: Track::default(), inc: Track::default(), out_title: "A", inc_title: "B", plan: None, by_hand: false, same_album: true });
        assert_eq!((unknown.fate, unknown.words.as_str()), (Fate::NotYet, "Not analysed yet"));
        // Known length, but not listened to: a plain crossfade, said to be.
        let plain = Track { analysis: None, seconds: Some(200.0) };
        let plan = autodj::plan(&choice, plain, Track::default(), true);
        let plain = says(&Pair { choice, out: plain, inc: Track::default(), out_title: "A", inc_title: "B", plan, by_hand: false, same_album: true });
        assert_eq!(plain.fate, Fate::NotYet);
        assert!(plain.words.contains("not analysed yet"), "{plain:?}");
    }

    #[test]
    fn crazy_names_its_trick_where_it_plays_one_and_is_dj_otherwise() {
        let mut tricks = Vec::new();
        let mut blends = 0;
        for k in 0..40 {
            let a = track(&format!("/music/out{k}.flac"), 200.0, Ending::FadeOut, 190.0, 124.0, 90);
            let says = mix(Mode::Crazy, &a, Some(&coming(120.0, 90)));
            match says.fate {
                Fate::Trick => tricks.push(says.words),
                Fate::Matched => blends += 1,
                other => panic!("{other:?}: {says:?}"),
            }
        }
        assert!(tricks.len() >= 8 && blends >= 10, "about two in five: {} tricks, {blends} blends", tricks.len());
        let named = ["Spinback", "Brake", "Scratch"];
        assert!(tricks.iter().all(|t| named.iter().any(|n| t.starts_with(n)) && t.contains("Lemon Drops")), "{tricks:?}");
        assert!(named.iter().all(|n| tricks.iter().any(|t| t.starts_with(n))), "all three come up: {tricks:?}");
    }

    /// The transitions of a list of tracks, in the mode.
    fn list(mode: Mode, tracks: &[Analysis]) -> Vec<Says> {
        tracks.windows(2).map(|w| mix(mode, &w[0], Some(&w[1]))).collect()
    }

    #[test]
    fn the_summary_for_each_mode_counts_what_the_list_comes_to_and_changes_with_the_mode() {
        // Seven tracks: three pairs of sure beats near each other in tempo, then others that aren't.
        let tracks: Vec<Analysis> = [(124.0, 90), (122.0, 90), (124.0, 90), (121.0, 90), (124.0, 40), (123.0, 90), (92.0, 90), (91.0, 90)]
            .iter()
            .enumerate()
            .map(|(i, (bpm, sure))| track(&format!("/music/t{i}.flac"), 200.0, Ending::FadeOut, 190.0, *bpm, *sure))
            .collect();
        let c = |mode| Choice { mode, ..Choice::default() };
        let dj = summary(&c(Mode::Dj), &list(Mode::Dj, &tracks), 8, 8);
        assert_eq!(dj, "DJ: 4 of 7 transitions beatmatched, 3 fade (beats not sure, tempos too far apart)", "{dj}");
        assert_eq!(summary(&c(Mode::Smooth), &list(Mode::Smooth, &tracks), 8, 8), "Smooth: 7 crossfades");
        assert_eq!(summary(&c(Mode::Radio), &list(Mode::Radio, &tracks), 8, 8), "Radio: 7 short overlaps");
        assert_eq!(summary(&c(Mode::Album), &list(Mode::Album, &tracks), 8, 8), "Album: all gapless");
        assert_eq!(summary(&c(Mode::Off), &list(Mode::Off, &tracks), 8, 8), "Auto DJ is off: each song plays to its end and the next follows");
        let crazy = summary(&c(Mode::Crazy), &list(Mode::Crazy, &tracks), 8, 8);
        assert!(crazy.starts_with("Crazy: "), "{crazy}");
        let club = summary(&c(Mode::Club), &list(Mode::Club, &tracks), 8, 8);
        assert!(club.starts_with("Club: ") && club.contains("beatmatched"), "{club}");
        // Still listening: said after, and a list of one has no transitions to count.
        assert_eq!(summary(&c(Mode::Smooth), &list(Mode::Smooth, &tracks), 5, 8), "Smooth: 7 crossfades. Analysing 5 of 8 tracks");
        assert_eq!(summary(&c(Mode::Smooth), &[], 1, 1), "Smooth: no transitions yet");
        // A natural ending is counted as left to end, and one set by hand as set by hand.
        let mut mixed = tracks.clone();
        mixed[2] = track("/music/t2.flac", 200.0, Ending::Decay, 195.0, 124.0, 90);
        mixed[4].set_transition_by_hand(Some(Hand { kind: crate::autodj::Kind::Gapless, length: 0.0, at: None }));
        let line = summary(&c(Mode::Smooth), &list(Mode::Smooth, &mixed), 8, 8);
        assert_eq!(line, "Smooth: 5 crossfades, 1 left to end, 1 set by hand", "{line}");
    }
}

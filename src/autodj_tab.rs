//! What the Auto DJ tab shows, worked out from what LimAmp and its Auto DJ know, with nothing drawn: the playlist as
//! tracks and the transition between each pair, the two decks (which track is on which, how far in, where its mix-in
//! and mix-out points are), the crossfader, the next transition and its countdown. `autodj_tab_host` draws it.
//!
//! What stage 1 of Auto DJ doesn't measure yet (beats, tempo, key) isn't made up: the tab says so with `---`.

use crate::autodj_choose::{Held, Pick};
use crate::autodj::{self, Choice, Kind, Mode, Plan};
use crate::autodj_says::{Pair, Says};
use crate::autodj_store::{Analysis, Hand, Listen};
use crate::theme_audio::DjView;
use std::sync::Arc;

/// How many seconds before the next transition Preview goes to.
pub const PREVIEW_LEAD: f64 = 6.0;

/// A track of the playlist, as the tab shows it.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub file: String,
    pub title: String,
    pub artist: String,
    pub seconds: Option<f64>,
    pub analysis: Option<Arc<Analysis>>,
    /// Where it is in being listened to.
    pub listen: Listen,
}

impl Row {
    /// How long it is: the player's word if there is one, else what the analysis heard.
    pub fn length(&self) -> Option<f64> {
        self.seconds.or_else(|| self.analysis.as_ref().map(|a| a.silence.length).filter(|l| *l > 0.0))
    }

    /// "Artist - Title", or just the title.
    pub fn name(&self) -> String {
        if self.artist.is_empty() { self.title.clone() } else { format!("{} - {}", self.artist, self.title) }
    }
}

/// How one track goes into the next.
#[derive(Clone, Debug, Default)]
pub struct Link {
    /// Auto DJ's plan for it, with what the person set by hand in place of its own; None with Auto DJ off, or when the
    /// outgoing track's length isn't known.
    pub plan: Option<Plan>,
    /// What the person set by hand for it, if they have.
    pub hand: Option<Hand>,
    /// The outgoing track has been analysed, so a change by hand has a data file to go into.
    pub analysed: bool,
    /// What it will really do in the mode chosen and, where it falls back to a plain fade, why.
    pub says: Says,
    /// The person's stars for this very transition (as it's planned now), if they've rated it.
    pub rating: Option<u8>,
    /// Both tracks have been analysed and there's a plan, so it can be rated.
    pub rateable: bool,
    /// How the incoming track's speed is changed when they're beatmatched.
    pub way: crate::sound_stretch::Way,
}

/// One of the two decks.
#[derive(Clone, Debug, Default)]
pub struct DeckModel {
    /// Which track of the playlist is on it, if any.
    pub row: Option<usize>,
    /// How far into it the sound being heard is.
    pub position: f64,
    /// It's heard: playing, or part of a transition.
    pub audible: bool,
    /// Where its sound starts (the mix-in point), and where its transition out begins and its sound is let go.
    pub mix_in: Option<f64>,
    pub mix_out: Option<(f64, f64)>,
}

/// The next transition and how long until it begins.
#[derive(Clone, Copy, Debug)]
pub struct Coming {
    /// The track it goes out of.
    pub from: usize,
    pub plan: Plan,
    pub seconds: f64,
}

/// Everything the tab draws.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub rows: Vec<Row>,
    /// `links[i]` is how row `i` goes into row `i + 1`.
    pub links: Vec<Link>,
    /// The track playing (the one coming in, in a transition).
    pub current: Option<usize>,
    pub decks: [DeckModel; 2],
    /// 0 is all deck A, 1 all deck B.
    pub crossfader: f32,
    /// How far through a transition going on now: None when there isn't one.
    pub going: Option<f32>,
    /// And how that transition is planned.
    pub going_plan: Option<Plan>,
    pub choice: Choice,
    pub next: Option<Coming>,
    /// How far into the whole mix the sound heard is, for the 1970s counter.
    pub mix_time: f64,
    pub playing: bool,
    /// The decks' equalisers and the effect in play, through a transition, and which deck is going out.
    pub fx: crate::autodj_fx::View,
    pub out_deck: Option<usize>,
    /// The places of the tracks the mix is to start and end with, and a swap being suggested.
    pub ends: crate::autodj_pairs::Ends,
    pub wishes: crate::autodj_rules::Wishes,
    pub swap: Option<std::sync::Arc<crate::autodj_swap::SwapShow>>,
    /// One line for the whole list in the mode chosen, and how many of its tracks are listened to.
    pub summary: String,
    pub listened: usize,
    /// LimAmp is paused (not stopped), and what it last said about the list (a drag the rules refused, and so on).
    pub paused: bool,
    pub note: String,
    /// The list starts again after its last track (LimAmp's Repeat the list); otherwise the last track plays out
    /// and then there is silence. `repeat_one`: LimAmp repeats the track playing.
    pub looping: bool,
    pub repeat_one: bool,
    /// Replay requests for this run, and whether shuffle is on (when there are none).
    pub requests: Vec<crate::autodj_request::Request>,
    pub shuffle: bool,
}

/// What `build` is given.
pub struct Inputs<'a> {
    /// The playlist, each track with its title, artist and length (as the playlist knows them).
    pub tracks: Vec<(String, String, String, Option<f64>)>,
    /// The file playing, if one is, and how far into it (when Auto DJ has no view of its own).
    pub playing: Option<(String, f64)>,
    pub view: Option<DjView>,
    pub choice: Choice,
    pub analysis: &'a dyn Fn(&str) -> Option<Arc<Analysis>>,
    /// How far a track is in being listened to.
    pub listen: &'a dyn Fn(&str) -> Listen,
    pub transport_playing: bool,
}

/// The album a track is on, as Auto DJ tells albums apart.
fn album_of(row: &Row) -> String {
    row.analysis.as_ref().map_or_else(|| crate::autodj_store::folder_key(&row.file), |a| a.album_key())
}

pub fn build(input: Inputs) -> Model {
    let mut rows: Vec<Row> = input.tracks.into_iter().map(|(file, title, artist, seconds)| Row { analysis: (input.analysis)(&file), listen: Listen::Idle, file, title, artist, seconds }).collect();
    // What the player says of the lengths of the two tracks it has open, where the playlist doesn't know them yet.
    if let Some(view) = &input.view {
        for (file, length) in [(Some(&view.file), view.length), (view.going.as_ref().map(|g| &g.0), view.out_length)] {
            if let (Some(file), Some(length)) = (file, length)
                && let Some(row) = rows.iter_mut().find(|r| r.file == *file && r.seconds.is_none())
            {
                row.seconds = Some(length);
            }
        }
    }
    for row in &mut rows {
        row.listen = if row.analysis.is_some() { Listen::Done } else { (input.listen)(&row.file) };
    }
    let choice = input.choice;
    let links: Vec<Link> = rows
        .windows(2)
        .map(|pair| {
            let (a, b) = (&pair[0], &pair[1]);
            let hand = a.analysis.as_ref().and_then(|x| x.transition_by_hand());
            let (out, inc) = (autodj::Track { analysis: a.analysis.as_deref(), seconds: a.length() }, autodj::Track { analysis: b.analysis.as_deref(), seconds: None });
            let same_album = album_of(a) == album_of(b);
            let plan = (choice.mode != Mode::Off).then(|| autodj::plan(&choice, out, inc, same_album)).flatten();
            let says = crate::autodj_says::says(&Pair { choice, out, inc, out_title: &a.title, inc_title: &b.title, plan, by_hand: hand.is_some(), same_album });
            let into = b.analysis.as_ref().map(|y| y.hash.clone()).filter(|h| !h.is_empty());
            let rating = plan.zip(a.analysis.as_ref()).zip(into.as_ref()).and_then(|((p, x), into)| x.rating_of(into, &p));
            let rateable = plan.is_some() && a.analysis.is_some() && into.is_some();
            let way = a.analysis.as_ref().zip(into.as_ref()).map(|(x, into)| x.way_into(into)).unwrap_or_default();
            Link { plan, hand, analysed: a.analysis.is_some(), says, rating, rateable, way }
        })
        .collect();
    let at = |file: &str| rows.iter().position(|r| r.file == file);
    let mut model = Model { choice, playing: input.transport_playing, links, ..Model::default() };
    let sound_start = |row: Option<usize>| row.and_then(|i| rows[i].analysis.as_ref()).map(|a| a.sound_start()).filter(|s| s.confidence > 0).map(|s| s.value);
    if let Some(view) = input.view {
        let current = at(&view.file);
        let (own, other) = (usize::from(view.deck), 1 - usize::from(view.deck));
        model.current = current;
        model.crossfader = view.crossfader;
        model.fx = view.fx;
        model.out_deck = view.going.as_ref().map(|_| other);
        model.going = view.going.as_ref().map(|(_, _, progress)| *progress);
        model.going_plan = view.going.as_ref().map(|(_, plan, _)| *plan);
        model.decks[own] = DeckModel { row: current, position: view.position, audible: true, mix_in: sound_start(current), mix_out: None };
        match (&view.going, &view.next) {
            (Some((out_file, plan, _)), _) => {
                let row = at(out_file);
                model.decks[other] = DeckModel { row, position: view.out_position, audible: true, mix_in: sound_start(row), mix_out: Some((plan.mix_at, plan.out_end)) };
            }
            (None, Some((file, plan, seconds))) => {
                let row = at(file);
                model.decks[own].mix_out = Some((plan.mix_at, plan.out_end));
                // The next track waits on the other deck, cued at its first sound.
                model.decks[other] = DeckModel { row, position: 0.0, audible: false, mix_in: sound_start(row), mix_out: None };
                if let Some(from) = current {
                    model.next = Some(Coming { from, plan: *plan, seconds: *seconds });
                }
            }
            (None, None) => {}
        }
        let before: f64 = current.map_or(0.0, |c| rows[..c].iter().filter_map(Row::length).sum());
        model.mix_time = before + view.position;
    } else if let Some((file, position)) = input.playing {
        // Auto DJ is off: the tracks take the decks in turn by their places in the list.
        let current = at(&file);
        model.current = current;
        if let Some(c) = current {
            let (own, other) = (c % 2, 1 - c % 2);
            model.crossfader = own as f32;
            model.decks[own] = DeckModel { row: Some(c), position, audible: true, mix_in: sound_start(Some(c)), mix_out: None };
            let next = (c + 1 < rows.len()).then_some(c + 1);
            model.decks[other] = DeckModel { row: next, position: 0.0, audible: false, mix_in: sound_start(next), mix_out: None };
            // Out of Auto DJ's hands, the next transition is whatever the plan for the list would be.
            if let Some(plan) = model.links.get(c).and_then(|l| l.plan) {
                model.decks[own].mix_out = Some((plan.mix_at, plan.out_end));
                model.next = Some(Coming { from: c, plan, seconds: (plan.mix_at - position).max(0.0) });
            }
            model.mix_time = rows[..c].iter().filter_map(Row::length).sum::<f64>() + position;
        }
    }
    let listened = rows.iter().filter(|r| r.listen == Listen::Done).count();
    model.summary = crate::autodj_says::summary(&choice, &model.links.iter().map(|l| l.says.clone()).collect::<Vec<_>>(), listened, rows.len());
    model.listened = listened;
    model.rows = rows;
    model
}

/// A made-up mix in the middle of a transition, for pictures of the tab: five tracks of the lemon band's, the first
/// going out into the second.
pub fn demo(choice: Choice) -> Model {
    use crate::autodj_measure::Ending;
    use crate::autodj_store::{Curve, Loudness, Shape, Silence, Sure};
    let names = [("Lemon Drops", "The Zesters", 213.0), ("Zest of Life", "The Zesters", 205.0), ("Pith and Vinegar", "Citrus Sound System", 232.0), ("Marmalade Sunset", "Rind", 198.0), ("Sherbet Rain", "The Zesters", 244.0)];
    let analyses: Vec<(String, Arc<Analysis>)> = names
        .iter()
        .enumerate()
        .map(|(k, (title, _, length))| {
            let file = format!("/music/{title}.flac");
            let values: Vec<f32> = (0..(*length as usize * 10)).map(|i| {
                let t = i as f64 / 10.0;
                let body = -17.0 + 4.0 * (t * 0.35 + k as f64).sin() + 2.5 * (t * 1.9).sin() * (t * 0.07).cos();
                let fade = ((t - (length - 14.0)) / 14.0).clamp(0.0, 1.0);
                (body - 40.0 * fade * fade).max(-70.0) as f32
            }).collect();
            // A steady beat, a little different for each track.
            let bpm = 118.0 + 2.5 * k as f64;
            let beats: Vec<f64> = (0..).map(|i| 0.5 + i as f64 * 60.0 / bpm).take_while(|t| *t < length - 1.0).collect();
            let bars: Vec<f64> = beats.iter().step_by(4).copied().collect();
            // Phrases of sixteen bars from the first beat, and sections the way a dance track usually goes.
            let phrases: Vec<crate::autodj_store::Mark> = bars.iter().step_by(16).map(|t| crate::autodj_store::Mark { at: *t, what: "16".to_string(), confidence: 80 }).collect();
            let sections: Vec<crate::autodj_store::Mark> = [(0, "intro"), (1, "build"), (2, "drop"), (4, "breakdown"), (5, "drop"), (7, "outro")]
                .iter()
                .filter_map(|(phrase, name)| bars.get(phrase * 16).map(|t| crate::autodj_store::Mark { at: *t, what: (*name).to_string(), confidence: 75 }))
                .collect();
            let analysis = Analysis {
                hash: format!("{:064x}", k + 1),
                file: file.clone(),
                later: crate::autodj_store::Later {
                    beats: crate::autodj_store::Times { version: 1, at: beats, confidence: 92 },
                    bars: crate::autodj_store::Times { version: 1, at: bars, confidence: 85 },
                    rhythm: crate::autodj_store::Rhythm { bpm: Sure::new(bpm, 90), doubt: None },
                    keys: crate::autodj_store::Marks { version: crate::autodj_key::VERSION, marks: vec![crate::autodj_store::Mark { at: 0.0, what: ["8A", "9A", "9B", "10A", "8B"][k % 5].to_string(), confidence: 70 + 4 * k as u8 }] },
                    phrases: crate::autodj_store::Marks { version: crate::autodj_phrase::VERSION, marks: phrases },
                    sections: crate::autodj_store::Marks { version: crate::autodj_phrase::VERSION, marks: sections },
                    ..crate::autodj_store::Later::default()
                },
                loudness: Loudness { version: 1, integrated: Sure::new(-13.0 - k as f64, 95), blocks: 1000, true_peak: Sure::new(-0.8, 95) },
                silence: Silence { version: 1, length: *length, made: false, start: Sure::new(0.4, 90), end: Sure::new(length - 1.0, 90) },
                shape: Shape { version: 1, fade_in: Sure::new(0.0, 85), ending: Ending::FadeOut, ending_at: Sure::new(length - 14.0, 85) },
                curve: Curve { version: 1, step: 0.1, values },
                ..Analysis::default()
            };
            (file, Arc::new(analysis))
        })
        .collect();
    let tracks: Vec<(String, String, String, Option<f64>)> = names.iter().zip(&analyses).map(|((title, artist, length), (file, _))| (file.clone(), (*title).to_string(), (*artist).to_string(), Some(*length))).collect();
    let lookup = |file: &str| analyses.iter().find(|(f, _)| f == file).map(|(_, a)| a.clone());
    let mode = if choice.mode == Mode::Off { Mode::Smooth } else { choice.mode };
    let choice = Choice { mode, ..choice };
    let (a, b) = (lookup(&analyses[0].0), lookup(&analyses[1].0));
    let plan = autodj::plan(&choice, autodj::Track { analysis: a.as_deref(), seconds: Some(213.0) }, autodj::Track { analysis: b.as_deref(), seconds: None }, true).expect("a made-up track has a length");
    let length = (plan.out_end - plan.mix_at).max(0.1);
    // Where the bass swap is, if the transition has one, the picture is just after it.
    let fx = crate::autodj_fx::design(&choice, &plan, a.as_deref(), b.as_deref(), 1.0);
    let progress = fx.moves.map_or(0.45, |m| (m.swap + 0.05 - plan.mix_at) / length);
    let seen = crate::autodj_fx::View { effect: fx.effect, out: fx.moves.map(|m| m.out_gains(plan.mix_at + progress * length, 1.0)), inc: fx.moves.map(|m| m.in_gains(plan.mix_at + progress * length, 1.0)) };
    let view = DjView {
        fx: seen,
        deck: 1,
        file: analyses[1].0.clone(),
        position: plan.in_start + progress * length,
        length: Some(205.0),
        next: None,
        going: Some((analyses[0].0.clone(), plan, progress as f32)),
        out_position: plan.mix_at + progress * length,
        out_length: Some(213.0),
        crossfader: progress as f32,
    };
    let mut model = build(Inputs { tracks, playing: None, view: Some(view), choice, analysis: &lookup, transport_playing: true, listen: &|_| Listen::Done });
    // One transition the person has rated, to show how a rating looks.
    if let Some(link) = model.links.get_mut(1) {
        link.rating = Some(4);
    }
    model
}

/// The mode dial's stops, as they go round: a name, and the mode if it's built yet.
pub fn dial_stops() -> [(&'static str, Option<Mode>); 7] {
    [
        (crate::i18n::tr("Off"), Some(Mode::Off)),
        (crate::i18n::tr("Radio"), Some(Mode::Radio)),
        (crate::i18n::tr("Smooth"), Some(Mode::Smooth)),
        (crate::i18n::tr("DJ"), Some(Mode::Dj)),
        (crate::i18n::tr("Club"), Some(Mode::Club)),
        (crate::i18n::tr("Album"), Some(Mode::Album)),
        (crate::i18n::tr("Crazy"), Some(Mode::Crazy)),
    ]
}

/// The dial stop a mode is at.
pub fn stop_of(mode: Mode) -> usize {
    dial_stops().iter().position(|(_, m)| *m == Some(mode)).unwrap_or(0)
}

/// What hovering over a stop that isn't built yet says.
pub fn later_words(name: &str) -> String {
    crate::i18n::tf!("{name} comes in a later version of Auto DJ")
}

/// The angle of a stop round the dial, in radians clockwise from upright: seven stops across 270 degrees, the first at
/// the lower left.
pub fn dial_angle(stop: usize) -> f32 {
    (-135.0 + 270.0 * stop as f32 / 6.0).to_radians()
}

/// A transition in a few words, for its marker and its hover: "Crossfade, 6.0 s".
pub fn describe(plan: &Plan) -> String {
    match plan.kind {
        Kind::Gapless => Kind::Gapless.label(),
        Kind::Crossfade if plan.why.is_some_and(|w| w.pick == Pick::Long) => crate::i18n::tf!("Long blend, {bars} bars, {seconds} s", bars = plan.why.map_or(0, |w| w.bars), seconds = format!("{:.1}", overlap_seconds(plan))),
        Kind::Crossfade if plan.beat.is_some() => crate::i18n::tf!("Beatmatched blend, {seconds} s", seconds = format!("{:.1}", overlap_seconds(plan))),
        _ => crate::i18n::tf!("{kind}, {seconds} s", kind = plan.kind.label(), seconds = format!("{:.1}", overlap_seconds(plan))),
    }
}

/// Why Club made a transition what it is, in a few lines for a hover: what was chosen and how each way of judging it
/// scored. None for a transition Club had nothing to do with.
pub fn why_text(plan: &Plan) -> Option<String> {
    let w = plan.why?;
    let percent = |v: Option<u8>| v.map_or_else(|| crate::i18n::tr("not known").to_string(), |v| crate::i18n::tf!("{v}%"));
    let head = match w.pick {
        Pick::Long | Pick::Blend => crate::i18n::tf!("Chosen as the best of {tried} ways of going from this song to the next, scoring {score}%.", tried = w.tried, score = w.score),
        Pick::Dj | Pick::Fade => {
            let reason = match w.held {
                Some(Held::Key) => match w.keys {
                    Some((a, b)) => crate::i18n::tf!("the keys clash ({one} into {two})", one = a.name(), two = b.name()),
                    None => crate::i18n::tr("the keys clash").to_string(),
                },
                Some(Held::Vocals) => crate::i18n::tr("two voices would be heard at once").to_string(),
                Some(Held::Quality) => crate::i18n::tr("it would be over a very quiet or clipping part").to_string(),
                Some(Held::Rhythm) => crate::i18n::tr("the beats are not sure enough to line up").to_string(),
                _ => crate::i18n::tf!("it scored only {score}%", score = w.score),
            };
            let then = if w.pick == Pick::Dj { crate::i18n::tr("so this is DJ's blend on a bar") } else { crate::i18n::tr("so the songs are faded") };
            crate::i18n::tf!("No blend from phrase to phrase was good enough: of the {tried} tried, the best was turned down because {reason}, {then}.", tried = w.tried)
        }
    };
    if !matches!(w.pick, Pick::Long | Pick::Blend) {
        return Some(head);
    }
    let key = match w.keys {
        Some((a, b)) => crate::i18n::tf!("Key: {score} ({one} into {two})", score = percent(w.key), one = a.name(), two = b.name()),
        None => crate::i18n::tf!("Key: {score}", score = percent(w.key)),
    };
    let phrase = if w.on_phrase { crate::i18n::tr("Both ends are on phrase boundaries.") } else { crate::i18n::tr("Not both ends are on phrase boundaries the analysis is sure of.") };
    Some(crate::i18n::tf!(
        "{head}\nRhythm: {rhythm}. {phrase}\n{key}\nEnergy: {energy}\nSound quality: {quality}\nVocals: {vocals}",
        rhythm = percent(w.rhythm),
        energy = percent(w.energy),
        quality = percent(w.quality),
        vocals = percent(w.vocals)
    ))
}

/// How long two tracks are heard together in a plan.
pub fn overlap_seconds(plan: &Plan) -> f64 {
    (plan.out_end - plan.mix_at).max(0.0)
}

/// A countdown, as "0:42".
pub fn countdown(seconds: f64) -> String {
    crate::limamp::clock(seconds.max(0.0).ceil())
}

/// The shortest and longest a transition set by hand can be, and the steps its buttons take.
pub const LEAST_LENGTH: f64 = 0.5;
pub const MOST_LENGTH: f64 = 30.0;
pub const LENGTH_STEP: f64 = 0.5;
pub const AT_STEP: f64 = 1.0;

/// What the person has set, or Auto DJ's plan as the start of one they can change.
pub fn hand_of(link: &Link) -> Hand {
    link.hand.or_else(|| link.plan.map(|p| Hand { kind: p.kind, length: overlap_seconds(&p), at: None })).unwrap_or(Hand { kind: Kind::Crossfade, length: 4.0, at: None })
}

/// The same transition with another type: a crossfade and an overlap keep their length, a gapless one gets a usual
/// length if it's changed to one that has one.
pub fn with_kind(hand: Hand, kind: Kind) -> Hand {
    let length = match kind {
        Kind::Gapless => 0.0,
        _ if hand.length < LEAST_LENGTH => 2.0,
        _ => hand.length,
    };
    Hand { kind, length, at: hand.at }
}

/// The same transition a step longer or shorter (a gapless one has no length).
pub fn with_length(hand: Hand, steps: i32) -> Hand {
    if hand.kind == Kind::Gapless {
        return hand;
    }
    Hand { length: (hand.length + f64::from(steps) * LENGTH_STEP).clamp(LEAST_LENGTH, MOST_LENGTH), ..hand }
}

/// The same transition starting a step earlier or later in the outgoing track, from where it starts now.
pub fn with_start(hand: Hand, from: f64, steps: i32, longest: f64) -> Hand {
    Hand { at: Some((hand.at.unwrap_or(from) + f64::from(steps) * AT_STEP).clamp(0.0, longest.max(0.0))), ..hand }
}

/// The time bar's figures, in seconds of the mix.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Times {
    /// How long the whole list plays for, first track to last, with what the transitions overlap taken off.
    pub total: f64,
    /// How much of it is still to come from the sound heard now; None when nothing is playing.
    pub left: Option<f64>,
    /// How many tracks' lengths aren't known yet, so the figures are short by them.
    pub unknown: usize,
}

impl Model {
    /// How long the list plays for and how much is left. Each track is heard from where its sound starts (the
    /// previous transition's `in_start`; the first track from its beginning) to where the next one comes in (its
    /// transition's `mix_at`), or to its end when it's the last or has no plan. A beatmatched track's change of speed
    /// is small enough to leave out.
    pub fn times(&self) -> Times {
        let count = self.rows.len();
        // Where in the mix each track's own second 0 falls.
        let mut zero = Vec::with_capacity(count);
        let (mut at, mut entry, mut unknown) = (0.0, 0.0, 0);
        for (i, row) in self.rows.iter().enumerate() {
            zero.push(at - entry);
            let plan = if i + 1 < count { self.links.get(i).and_then(|l| l.plan) } else { None };
            let length = row.length();
            if length.is_none() {
                unknown += 1;
            }
            let out = plan.map(|p| p.mix_at).or(length).unwrap_or(entry);
            at += (out - entry).max(0.0);
            entry = plan.map_or(0.0, |p| p.in_start);
        }
        let left = self.current.filter(|&c| c < count).map(|c| {
            let position = self.decks.iter().find(|d| d.row == Some(c)).map_or(0.0, |d| d.position);
            (at - (zero[c] + position)).max(0.0)
        });
        Times { total: at, left, unknown }
    }
}

/// Seconds as hours, minutes and seconds ("01:02:03"); the hours go past 24 for a very long list.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
#[path = "autodj_tab_tests.rs"]
mod tests;

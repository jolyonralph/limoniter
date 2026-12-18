//! What Auto DJ knows of each track, kept so that a track is analysed once. One small text file per track, in a
//! folder beside the settings (`autodj/`), named by the SHA-256 of the track's file; an index maps a path, size and
//! modified time to that hash, so a file isn't hashed again each time and a moved or renamed one finds its analysis
//! again. Each part of the file says which version of its analyser made it, so a better analyser redoes only its own
//! part; the person's corrections (the **by hand** part) are never touched by analysis.
//!
//! The file has room from the start for what the later phases measure (beats, bars, phrases, tempo and key
//! sections, sections such as intro and chorus, and a vocal curve): those parts are written empty, at version 0,
//! until something fills them, and any part a newer Limoniter wrote is kept as it is.
//!
//! The analysis runs on a thread of its own while LimAmp plays with Auto DJ on: the tracks the next transition needs
//! first, then the rest of the list. It gives way to playback (it waits whenever the player is short of sound) and
//! nothing ever waits for it: the player asks for what's known without waiting, and mixes plainly without it.

use crate::autodj_beats::Beats;
use crate::autodj_measure::{Ending, Measured, Meter};
use crate::sound_stretch::Way;
use crate::theme_audio::Opener;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// The data file's format.
pub const FORMAT: u32 = 1;
/// Each part's analyser version: a part kept with an older one is measured again, and the others are kept.
pub const LOUDNESS: u32 = 1;
pub const SILENCE: u32 = 1;
pub const SHAPE: u32 = 1;
pub const CURVE: u32 = 1;
pub const TAGS: u32 = 1;
/// The beat part's (beats, bars and tempo are heard together): see `autodj_beats`.
pub const BEATS: u32 = crate::autodj_beats::VERSION;
pub const VOCALS: u32 = crate::autodj_vocal::VERSION;
/// The key part's, and the phrase part's (phrases and sections are found together): see `autodj_key`, `autodj_phrase`.
pub const KEYS: u32 = crate::autodj_key::VERSION;
pub const PHRASES: u32 = crate::autodj_phrase::VERSION;
/// The longest stretch of a track that's listened to: music that never ends is taken to end here, as made.
const MOST_SECONDS: f64 = 3.0 * 3600.0;
/// Files bigger than this aren't read whole for their tags (they're still hashed and measured).
const MOST_READ_WHOLE: u64 = 256 << 20;
/// How confident a tag's hint is: it's what someone typed, not what was heard.
const TAG_SURE: u8 = 30;
const TEMPO_TAG_SURE: u8 = 20;
/// Bars are counted on from this confidence (the beat part has none below it).
const BARS_SURE: u8 = 40;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A measurement and how sure it is, from 0 (a guess) to 100 (certain).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sure {
    pub value: f64,
    pub confidence: u8,
}

impl Sure {
    pub fn new(value: f64, confidence: u8) -> Sure {
        Sure { value, confidence: confidence.min(100) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loudness {
    pub version: u32,
    /// Integrated loudness, LUFS.
    pub integrated: Sure,
    /// The 400 ms blocks the gates let through, which weigh the track in an album's loudness.
    pub blocks: usize,
    /// True peak, dBTP.
    pub true_peak: Sure,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Silence {
    pub version: u32,
    /// How long the track plays, in seconds.
    pub length: f64,
    /// The end is the player's (a module or chip tune that would go on), not the music's own.
    pub made: bool,
    /// Where the sound starts and ends, in seconds.
    pub start: Sure,
    pub end: Sure,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub version: u32,
    /// How long it fades in for: 0 for not at all.
    pub fade_in: Sure,
    pub ending: Ending,
    /// Where the ending begins (the fade-out's start, the last note), and how sure the kind of ending is.
    pub ending_at: Sure,
}

impl Default for Shape {
    fn default() -> Self {
        Shape { version: 0, fade_in: Sure::default(), ending: Ending::Abrupt, ending_at: Sure::default() }
    }
}

/// Values at a steady step through the track: the loudness curve, and later the vocal one.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub version: u32,
    /// Seconds between values.
    pub step: f64,
    pub values: Vec<f32>,
}

impl Default for Curve {
    fn default() -> Self {
        Curve { version: 0, step: 0.1, values: Vec::new() }
    }
}

/// What the file's tags say, kept as hints.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tags {
    pub version: u32,
    pub album: String,
    pub artist: String,
    /// ReplayGain's track and album gains, in dB.
    pub track_gain: Option<Sure>,
    pub album_gain: Option<Sure>,
    pub bpm: Option<Sure>,
    pub key: Option<(String, u8)>,
}

/// Times through a track: every beat, or every bar's first beat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Times {
    pub version: u32,
    pub at: Vec<f64>,
    /// How sure they are, from 0 to 100.
    pub confidence: u8,
}

/// The tempo as heard: the whole track's, and the other octave when it's nearly as likely (the doubt).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rhythm {
    pub bpm: Sure,
    pub doubt: Option<Sure>,
}

/// Something that starts at a time: a phrase (`what` is its bars), a tempo (its BPM), a key, or a section (intro,
/// verse, chorus, breakdown...).
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at: f64,
    pub what: String,
    pub confidence: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub version: u32,
    pub marks: Vec<Mark>,
}

/// What the later phases measure: here from the start, so that files written now have their places.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Later {
    pub beats: Times,
    pub bars: Times,
    pub phrases: Marks,
    pub tempo: Marks,
    pub rhythm: Rhythm,
    pub keys: Marks,
    pub sections: Marks,
    pub vocals: Curve,
    /// How sure the vocal curve is, from 0 to 100.
    pub vocal_confidence: u8,
}

/// Everything known of one track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    /// The SHA-256 of the track's file, which names its data file.
    pub hash: String,
    /// Where the file was when last seen.
    pub file: String,
    pub loudness: Loudness,
    pub silence: Silence,
    pub shape: Shape,
    pub curve: Curve,
    pub tags: Tags,
    pub later: Later,
    /// The person's corrections, kept exactly as written: `start`, `end` (seconds), `ending` (a kind and the
    /// seconds it begins at) and `gain` (dB on top of the levelling). Analysis never changes them.
    pub by_hand: Vec<String>,
    /// Parts written by a newer Limoniter, kept as they were.
    pub unknown: Vec<Vec<String>>,
}

/// How the person has set one track to go into the next, kept in the outgoing track's by-hand part as a line like
/// `transition crossfade 6.0 at 190.0`: the kind, how long it takes, and (optionally) where in the outgoing track it
/// starts. Without a line, the transition is automatic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    pub kind: crate::autodj::Kind,
    /// How long the overlap lasts, in seconds (nothing for a gapless one).
    pub length: f64,
    /// Where in the outgoing track it starts, in seconds from its start; None lets Auto DJ place it.
    pub at: Option<f64>,
}

impl Hand {
    /// The by-hand line that says it.
    pub fn line(self) -> String {
        let at = self.at.map_or(String::new(), |a| format!(" at {a:.1}"));
        format!("transition {} {:.1}{at}", self.kind.word(), self.length)
    }

    /// Reads what follows the word `transition` in a by-hand line; None if it isn't sensible (it's then ignored, and
    /// the transition stays automatic).
    fn parse(rest: &str) -> Option<Hand> {
        let mut words = rest.split_whitespace();
        let kind = crate::autodj::Kind::from_word(words.next()?)?;
        let length: f64 = words.next()?.parse().ok().filter(|l: &f64| l.is_finite() && *l >= 0.0)?;
        let at = match (words.next(), words.next()) {
            (Some("at"), Some(v)) => Some(v.parse::<f64>().ok().filter(|a| a.is_finite() && *a >= 0.0)?),
            (None, _) => None,
            _ => return None,
        };
        Some(Hand { kind, length, at })
    }
}

/// The person's rating of one transition, from 1 to 5 stars, kept in the outgoing track's by-hand part as a line like
/// `rated 3f2a…9c 4 crossfade 190.0 12.5 16.0`: the incoming track (by the SHA-256 that names its data file, so the
/// rating holds whatever the files are called and wherever they are in a list), the stars, and the transition rated
/// (its kind, where it starts in the outgoing track, where the incoming one comes in, and how long they're heard
/// together). A pair can have several, one for each way of going from one to the other that was heard and rated.
#[derive(Clone, Debug, PartialEq)]
pub struct Rating {
    pub into: String,
    pub stars: u8,
    pub kind: crate::autodj::Kind,
    pub mix_at: f64,
    pub in_start: f64,
    pub length: f64,
}

/// How far apart two transitions' times may be and still be the same transition, in seconds: what's rated is the
/// same candidate the chooser makes again, which lands on the same bars, so this only has to cover rounding.
const SAME_WITHIN: f64 = 0.75;
/// The most ratings kept for one pair (the oldest go first).
const MOST_RATINGS: usize = 8;

impl Rating {
    /// The rating of a planned transition into the track whose hash is `into`.
    pub fn of(plan: &crate::autodj::Plan, into: &str, stars: u8) -> Rating {
        Rating { into: into.to_string(), stars: stars.clamp(1, 5), kind: plan.kind, mix_at: round(plan.mix_at, 1), in_start: round(plan.in_start, 1), length: round((plan.out_end - plan.mix_at).max(0.0), 1) }
    }

    pub fn line(&self) -> String {
        format!("rated {} {} {} {:.1} {:.1} {:.1}", self.into, self.stars, self.kind.word(), self.mix_at, self.in_start, self.length)
    }

    /// Reads what follows the word `rated`; None if it isn't sensible (it's then ignored).
    fn parse(rest: &str) -> Option<Rating> {
        let w: Vec<&str> = rest.split_whitespace().collect();
        let [into, stars, kind, mix_at, in_start, length] = w.as_slice() else { return None };
        let number = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
        let stars: u8 = stars.parse().ok().filter(|s| (1..=5).contains(s))?;
        (!into.is_empty() && into.chars().all(|c| c.is_ascii_hexdigit())).then_some(())?;
        Some(Rating { into: (*into).to_string(), stars, kind: crate::autodj::Kind::from_word(kind)?, mix_at: number(mix_at)?, in_start: number(in_start)?, length: number(length)? })
    }

    /// Whether this rating is of the transition with these times.
    pub fn is_of(&self, kind: crate::autodj::Kind, mix_at: f64, in_start: f64, length: f64) -> bool {
        self.kind == kind && (self.mix_at - mix_at).abs() <= SAME_WITHIN && (self.in_start - in_start).abs() <= SAME_WITHIN && (self.length - length).abs() <= SAME_WITHIN * 2.0
    }

    /// Whether this rating is of this plan.
    pub fn is_of_plan(&self, plan: &crate::autodj::Plan) -> bool {
        self.is_of(plan.kind, plan.mix_at, plan.in_start, (plan.out_end - plan.mix_at).max(0.0))
    }
}

/// A by-hand line that says how a join changes the incoming track's speed: that track's hash and the way. None for any
/// other line, or one that makes no sense.
fn stretch_line(line: &str) -> Option<(&str, Way)> {
    let mut words = line.strip_prefix("stretch ")?.split_whitespace();
    let (into, way) = (words.next()?, Way::from_word(words.next()?)?);
    words.next().is_none().then_some((into, way))
}

/// The parts an analyser makes, to say which need doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub loudness: bool,
    pub silence: bool,
    pub shape: bool,
    pub curve: bool,
    pub tags: bool,
    pub beats: bool,
    pub vocals: bool,
    pub keys: bool,
    pub phrases: bool,
}

impl Parts {
    pub fn any(self) -> bool {
        self.loudness || self.silence || self.shape || self.curve || self.tags || self.beats || self.vocals || self.keys || self.phrases
    }

    /// Whether any part needs the sound itself (the tags don't).
    pub fn needs_sound(self) -> bool {
        self.loudness || self.silence || self.shape || self.curve || self.beats || self.vocals || self.keys || self.phrases
    }
}

fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// The kinds of by-hand setting a DJ set carries: the transition into the next track, the level, the tempo, the
/// first downbeat and the key.
pub const SET_KINDS: [&str; 5] = ["transition", "gain", "tempo", "downbeat", "key"];

/// A track's by-hand settings of the kinds a DJ set carries, each as one tidy line (`gain -2.0 dB`), so that the same
/// setting always reads the same however it was written. Lines that make no sense are left out.
pub fn hand_lines(a: &Analysis) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(h) = a.transition_by_hand() {
        out.push(h.line());
    }
    if let Some(g) = a.by_hand("gain").and_then(|v| v.trim_end_matches("dB").trim().parse::<f64>().ok()).filter(|g| g.is_finite()) {
        out.push(format!("gain {g:.1} dB"));
    }
    if let Some(t) = a.tempo_by_hand() {
        out.push(format!("tempo {t:.3}"));
    }
    if let Some(d) = a.downbeat_by_hand() {
        out.push(format!("downbeat {d:.3}"));
    }
    if let Some(k) = a.key_by_hand() {
        out.push(format!("key {}", k.name()));
    }
    out
}

/// A line of a DJ set in its tidy form, if it is one of the kinds and makes sense; None otherwise.
pub fn tidy_line(line: &str) -> Option<String> {
    let a = Analysis { by_hand: vec![line.trim().to_string()], ..Analysis::default() };
    hand_lines(&a).into_iter().next()
}

/// The kind of a by-hand line: its first word.
pub fn line_kind(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

/// Puts a tidy by-hand line on a track in place of its own of that kind.
fn lay_line(a: &mut Analysis, line: &str) {
    let prefix = format!("{} ", line_kind(line));
    a.by_hand.retain(|l| !l.starts_with(&prefix));
    a.by_hand.push(line.to_string());
}

fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ").trim().to_string()
}

impl Analysis {
    /// The parts whose analyser is newer than what's kept.
    pub fn outdated(&self) -> Parts {
        Parts { loudness: self.loudness.version < LOUDNESS, silence: self.silence.version < SILENCE, shape: self.shape.version < SHAPE, curve: self.curve.version < CURVE, tags: self.tags.version < TAGS, beats: self.later.beats.version < BEATS, vocals: self.later.vocals.version < VOCALS, keys: self.later.keys.version < KEYS, phrases: self.later.phrases.version < PHRASES }
    }

    /// Takes in what was heard, for the parts asked for only, rounded as the file keeps them (so a file read back is
    /// the same as what was written).
    pub fn take(&mut self, m: &Measured, made: bool, parts: Parts) {
        if parts.loudness {
            self.loudness = Loudness { version: LOUDNESS, integrated: Sure::new(round(m.integrated.0, 2), m.integrated.1), blocks: m.blocks, true_peak: Sure::new(round(m.true_peak.0, 2), m.true_peak.1) };
        }
        if parts.silence {
            self.silence = Silence { version: SILENCE, length: round(m.seconds, 3), made, start: Sure::new(round(m.start.0, 3), m.start.1), end: Sure::new(round(m.end.0, 3), m.end.1) };
        }
        if parts.shape {
            self.shape = Shape { version: SHAPE, fade_in: Sure::new(round(m.fade_in.0, 3), m.fade_in.1), ending: m.ending.0, ending_at: Sure::new(round(m.ending.1, 3), m.ending.2) };
        }
        if parts.curve {
            self.curve = Curve { version: CURVE, step: 0.1, values: m.curve.clone() };
        }
    }

    /// Takes in the singing that was heard (its own part, like the rhythm).
    pub fn take_vocals(&mut self, v: &crate::autodj_vocal::Vocals) {
        self.later.vocals = Curve { version: VOCALS, step: crate::autodj_vocal::STEP, values: v.values.clone() };
        self.later.vocal_confidence = v.confidence;
    }

    /// Takes in the rhythm that was heard (its own part, so the rest of the file is as it was).
    pub fn take_beats(&mut self, b: &Beats) {
        let at = |v: &[f64]| v.iter().map(|t| round(*t, 3)).collect::<Vec<f64>>();
        self.later.beats = Times { version: BEATS, at: at(&b.beats), confidence: b.confidence };
        self.later.bars = Times { version: BEATS, at: at(&b.bars), confidence: b.bars_confidence };
        self.later.rhythm = Rhythm { bpm: b.bpm, doubt: b.doubt };
        let marks = b.sections.iter().map(|(t, bpm, c)| Mark { at: round(*t, 3), what: format!("{bpm:.2}"), confidence: *c }).collect();
        self.later.tempo = Marks { version: BEATS, marks };
    }

    /// Takes in the key that was heard (its own part).
    pub fn take_keys(&mut self, h: &crate::autodj_key::Heard) {
        self.later.keys = Marks { version: KEYS, marks: h.marks() };
    }

    /// Finds the phrases and sections from the bars and the loudness already kept and what was heard of how busy the
    /// sound was (the phrases' own part, and the sections with it).
    pub fn take_structure(&mut self, change: &[f32]) {
        let sure = self.later.bars.confidence >= BARS_SURE && self.later.bars.at.len() > 1;
        let from_beats = !sure;
        let bars: Vec<f64> = if sure {
            self.later.bars.at.clone()
        } else if self.later.beats.confidence >= crate::autodj_beats::SURE {
            self.later.beats.at.iter().step_by(4).copied().collect()
        } else {
            Vec::new()
        };
        let confidence = if sure { self.later.bars.confidence } else { self.later.beats.confidence };
        let first = if self.silence.start.confidence > 0 { self.silence.start.value } else { 0.0 };
        let (phrases, sections) = crate::autodj_phrase::analyse(&bars, confidence, from_beats, first, &self.curve, change);
        self.later.phrases = Marks { version: PHRASES, marks: phrases };
        self.later.sections = Marks { version: PHRASES, marks: sections };
    }

    /// The tempo the person has set, in beats a minute.
    pub fn tempo_by_hand(&self) -> Option<f64> {
        self.by_hand("tempo").and_then(|v| v.parse::<f64>().ok()).filter(|b| b.is_finite() && *b >= 20.0 && *b <= 400.0)
    }

    /// The time of a bar's first beat that the person has set.
    pub fn downbeat_by_hand(&self) -> Option<f64> {
        self.by_hand("downbeat").and_then(|v| v.parse::<f64>().ok()).filter(|t| t.is_finite() && *t >= 0.0)
    }

    /// Sets (or, with None, clears) one of the person's corrections of the rhythm, `tempo` or `downbeat`, keeping
    /// every other by-hand line as it was.
    pub fn set_rhythm_by_hand(&mut self, name: &str, value: Option<f64>) {
        let prefix = format!("{name} ");
        self.by_hand.retain(|line| !line.starts_with(&prefix));
        if let Some(v) = value {
            self.by_hand.push(format!("{name} {v:.3}"));
        }
    }

    /// A by-hand value, by its name: the rest of its line.
    pub(crate) fn by_hand(&self, name: &str) -> Option<&str> {
        self.by_hand.iter().rev().find_map(|line| line.strip_prefix(name).filter(|rest| rest.starts_with(' ')).map(str::trim))
    }

    /// Where the sound starts: the person's correction if there is one, else as measured.
    pub fn sound_start(&self) -> Sure {
        self.by_hand("start").and_then(|v| v.parse().ok()).map_or(self.silence.start, |v| Sure::new(v, 100))
    }

    pub fn sound_end(&self) -> Sure {
        self.by_hand("end").and_then(|v| v.parse().ok()).map_or(self.silence.end, |v| Sure::new(v, 100))
    }

    /// How it ends and where that begins, the person's correction first.
    pub fn ending(&self) -> (Ending, Sure) {
        if let Some(v) = self.by_hand("ending") {
            let mut words = v.split_whitespace();
            if let (Some(kind), Some(at)) = (words.next().and_then(Ending::from_name), words.next().and_then(|w| w.parse().ok())) {
                return (kind, Sure::new(at, 100));
            }
        }
        (self.shape.ending, self.shape.ending_at)
    }

    /// How the person has set this track's transition into the next, if they have.
    pub fn transition_by_hand(&self) -> Option<Hand> {
        self.by_hand("transition").and_then(Hand::parse)
    }

    /// Sets (or, with None, clears) the person's choice of how this track goes into the next, keeping every other
    /// by-hand line as it was.
    pub fn set_transition_by_hand(&mut self, hand: Option<Hand>) {
        self.by_hand.retain(|line| !line.starts_with("transition "));
        if let Some(hand) = hand {
            self.by_hand.push(hand.line());
        }
    }

    /// The person's ratings of transitions from this track into the one whose hash is `into`, oldest first.
    pub fn ratings_into(&self, into: &str) -> Vec<Rating> {
        if into.is_empty() {
            return Vec::new();
        }
        self.by_hand.iter().filter_map(|line| line.strip_prefix("rated ")).filter_map(Rating::parse).filter(|r| r.into == into).collect()
    }

    /// The person's rating of this plan into the track whose hash is `into`, if they've rated it.
    pub fn rating_of(&self, into: &str, plan: &crate::autodj::Plan) -> Option<u8> {
        self.ratings_into(into).iter().rev().find(|r| r.is_of_plan(plan)).map(|r| r.stars)
    }

    /// The most stars the person has given any transition from this track into that one: what the chooser can play
    /// again, so what the pair is worth to an order.
    pub fn best_stars_into(&self, into: &str) -> Option<u8> {
        self.ratings_into(into).iter().map(|r| r.stars).max()
    }

    /// Rates a plan into the track whose hash is `into` (None takes its rating away), in place of any rating of the
    /// same transition; the other transitions' ratings are kept, up to the most a pair keeps.
    pub fn set_rating(&mut self, into: &str, plan: &crate::autodj::Plan, stars: Option<u8>) {
        let same = |line: &String| line.strip_prefix("rated ").and_then(Rating::parse).is_some_and(|r| r.into == into && r.is_of_plan(plan));
        self.by_hand.retain(|line| !same(line));
        if let Some(stars) = stars {
            self.by_hand.push(Rating::of(plan, into, stars).line());
            let ours: Vec<usize> = self.by_hand.iter().enumerate().filter(|(_, l)| l.strip_prefix("rated ").and_then(Rating::parse).is_some_and(|r| r.into == into)).map(|(i, _)| i).collect();
            for &i in ours.iter().take(ours.len().saturating_sub(MOST_RATINGS)).rev() {
                self.by_hand.remove(i);
            }
        }
    }

    /// How the speed of the track whose hash is `into` is changed when it's beatmatched to this one: the person's
    /// choice for this join, kept in this track's by-hand part as a line like `stretch 3f2a…9c crisp`, or the usual way.
    pub fn way_into(&self, into: &str) -> Way {
        self.by_hand.iter().rev().filter_map(|line| stretch_line(line)).find(|(hash, _)| *hash == into).map(|(_, way)| way).unwrap_or_default()
    }

    /// Sets the way for the join into the track whose hash is `into`; the usual way needs no line.
    pub fn set_way(&mut self, into: &str, way: Way) {
        self.by_hand.retain(|line| stretch_line(line).is_none_or(|(hash, _)| hash != into));
        if way != Way::default() && !into.is_empty() {
            self.by_hand.push(format!("stretch {into} {}", way.word()));
        }
    }

    /// The person's own change of level, in dB.
    pub fn gain_by_hand(&self) -> f64 {
        self.by_hand("gain").and_then(|v| v.trim_end_matches("dB").trim().parse().ok()).unwrap_or(0.0)
    }

    /// The album this track belongs to: its tag (with the album's artist), or else its folder.
    pub fn album_key(&self) -> String {
        if self.tags.album.trim().is_empty() {
            folder_key(&self.file)
        } else {
            format!("{}\u{1}{}", self.tags.album.trim().to_lowercase(), self.tags.artist.trim().to_lowercase())
        }
    }

    pub fn to_text(&self) -> String {
        let mut out = format!("limoniter-autodj {FORMAT}\nhash {}\nfile {}\n", self.hash, one_line(&self.file));
        let sure = |name: &str, s: &Sure, places: usize| format!("{name} {:.places$} {}\n", s.value, s.confidence);
        let l = &self.loudness;
        out.push_str(&format!("[loudness {}]\n", l.version));
        out.push_str(&sure("integrated", &l.integrated, 2));
        out.push_str(&format!("blocks {}\n", l.blocks));
        out.push_str(&sure("true-peak", &l.true_peak, 2));
        let s = &self.silence;
        out.push_str(&format!("[silence {}]\nlength {:.3}\nmade {}\n", s.version, s.length, if s.made { "yes" } else { "no" }));
        out.push_str(&sure("start", &s.start, 3));
        out.push_str(&sure("end", &s.end, 3));
        let sh = &self.shape;
        out.push_str(&format!("[shape {}]\n", sh.version));
        out.push_str(&sure("fade-in", &sh.fade_in, 3));
        out.push_str(&format!("ending {} {:.3} {}\n", sh.ending.name(), sh.ending_at.value, sh.ending_at.confidence));
        curve_text(&mut out, "curve", &self.curve, 1);
        let t = &self.tags;
        out.push_str(&format!("[tags {}]\n", t.version));
        if !t.album.is_empty() {
            out.push_str(&format!("album {}\n", one_line(&t.album)));
        }
        if !t.artist.is_empty() {
            out.push_str(&format!("artist {}\n", one_line(&t.artist)));
        }
        for (name, value) in [("track-gain", &t.track_gain), ("album-gain", &t.album_gain), ("bpm", &t.bpm)] {
            if let Some(v) = value {
                out.push_str(&sure(name, v, 2));
            }
        }
        if let Some((key, c)) = &t.key {
            out.push_str(&format!("key {} {c}\n", one_line(key).replace(' ', "_")));
        }
        let later = &self.later;
        times_text(&mut out, "beats", &later.beats);
        times_text(&mut out, "bars", &later.bars);
        for (name, marks) in [("phrases", &later.phrases), ("tempo", &later.tempo), ("keys", &later.keys), ("sections", &later.sections)] {
            out.push_str(&format!("[{name} {}]\n", marks.version));
            if name == "tempo" {
                out.push_str(&format!("bpm {:.2} {}\n", later.rhythm.bpm.value, later.rhythm.bpm.confidence));
                if let Some(d) = &later.rhythm.doubt {
                    out.push_str(&format!("doubt {:.2} {}\n", d.value, d.confidence));
                }
            }
            for m in &marks.marks {
                out.push_str(&format!("at {:.3} {} {}\n", m.at, one_line(&m.what).replace(' ', "_"), m.confidence));
            }
        }
        curve_text(&mut out, "vocals", &later.vocals, 2);
        out.push_str(&format!("confidence {}\n", later.vocal_confidence));
        for part in &self.unknown {
            for line in part {
                out.push_str(line);
                out.push('\n');
            }
        }
        out.push_str("[by hand]\n");
        for line in &self.by_hand {
            out.push_str(&one_line(line));
            out.push('\n');
        }
        out
    }

    /// Reads a data file; None if it isn't one.
    pub fn from_text(text: &str) -> Option<Analysis> {
        let mut lines = text.lines();
        let head = lines.next()?;
        let _format: u32 = head.strip_prefix("limoniter-autodj ")?.trim().parse().ok()?;
        let mut a = Analysis::default();
        let mut part = String::new();
        let sure = |rest: &str| -> Sure {
            let mut w = rest.split_whitespace();
            Sure::new(w.next().and_then(|v| v.parse().ok()).unwrap_or(0.0), w.next().and_then(|v| v.parse().ok()).unwrap_or(0))
        };
        for line in lines {
            if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let (name, version) = header.rsplit_once(' ').map_or((header, 0), |(n, v)| (n, v.parse().unwrap_or(0)));
                part = if header == "by hand" { header.to_string() } else { name.to_string() };
                match part.as_str() {
                    "loudness" => a.loudness.version = version,
                    "silence" => a.silence.version = version,
                    "shape" => a.shape.version = version,
                    "curve" => a.curve.version = version,
                    "tags" => a.tags.version = version,
                    "beats" => a.later.beats.version = version,
                    "bars" => a.later.bars.version = version,
                    "phrases" => a.later.phrases.version = version,
                    "tempo" => a.later.tempo.version = version,
                    "keys" => a.later.keys.version = version,
                    "sections" => a.later.sections.version = version,
                    "vocals" => a.later.vocals.version = version,
                    "by hand" => {}
                    _ => a.unknown.push(vec![line.to_string()]),
                }
                continue;
            }
            if part == "by hand" {
                if !line.trim().is_empty() {
                    a.by_hand.push(line.to_string());
                }
                continue;
            }
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            match (part.as_str(), key) {
                ("", "hash") => a.hash = rest.trim().to_string(),
                ("", "file") => a.file = rest.to_string(),
                ("loudness", "integrated") => a.loudness.integrated = sure(rest),
                ("loudness", "blocks") => a.loudness.blocks = rest.trim().parse().unwrap_or(0),
                ("loudness", "true-peak") => a.loudness.true_peak = sure(rest),
                ("silence", "length") => a.silence.length = rest.trim().parse().unwrap_or(0.0),
                ("silence", "made") => a.silence.made = rest.trim() == "yes",
                ("silence", "start") => a.silence.start = sure(rest),
                ("silence", "end") => a.silence.end = sure(rest),
                ("shape", "fade-in") => a.shape.fade_in = sure(rest),
                ("shape", "ending") => {
                    let (kind, at) = rest.split_once(' ').unwrap_or((rest, ""));
                    a.shape.ending = Ending::from_name(kind).unwrap_or(Ending::Abrupt);
                    a.shape.ending_at = sure(at);
                }
                ("curve", _) => read_curve(&mut a.curve, key, rest),
                ("vocals", "confidence") => a.later.vocal_confidence = rest.trim().parse().unwrap_or(0),
                ("vocals", _) => read_curve(&mut a.later.vocals, key, rest),
                ("tags", "album") => a.tags.album = rest.to_string(),
                ("tags", "artist") => a.tags.artist = rest.to_string(),
                ("tags", "track-gain") => a.tags.track_gain = Some(sure(rest)),
                ("tags", "album-gain") => a.tags.album_gain = Some(sure(rest)),
                ("tags", "bpm") => a.tags.bpm = Some(sure(rest)),
                ("tags", "key") => {
                    let mut w = rest.split_whitespace();
                    if let Some(k) = w.next() {
                        a.tags.key = Some((k.replace('_', " "), w.next().and_then(|c| c.parse().ok()).unwrap_or(0)));
                    }
                }
                ("beats", "confidence") => a.later.beats.confidence = rest.trim().parse().unwrap_or(0),
                ("bars", "confidence") => a.later.bars.confidence = rest.trim().parse().unwrap_or(0),
                ("tempo", "bpm") => a.later.rhythm.bpm = sure(rest),
                ("tempo", "doubt") => a.later.rhythm.doubt = Some(sure(rest)),
                ("beats", "times") => a.later.beats.at = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect(),
                ("bars", "times") => a.later.bars.at = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect(),
                ("phrases" | "tempo" | "keys" | "sections", "at") => {
                    let mut w = rest.split_whitespace();
                    let (Some(at), Some(what)) = (w.next().and_then(|v| v.parse().ok()), w.next()) else { continue };
                    let mark = Mark { at, what: what.replace('_', " "), confidence: w.next().and_then(|c| c.parse().ok()).unwrap_or(0) };
                    let marks = match part.as_str() {
                        "phrases" => &mut a.later.phrases,
                        "tempo" => &mut a.later.tempo,
                        "keys" => &mut a.later.keys,
                        _ => &mut a.later.sections,
                    };
                    marks.marks.push(mark);
                }
                _ => {
                    if let Some(unknown) = a.unknown.last_mut().filter(|_| !matches!(part.as_str(), "" | "loudness" | "silence" | "shape" | "curve" | "tags" | "beats" | "bars" | "phrases" | "tempo" | "keys" | "sections" | "vocals")) {
                        unknown.push(line.to_string());
                    }
                }
            }
        }
        Some(a)
    }
}

fn curve_text(out: &mut String, name: &str, curve: &Curve, places: usize) {
    out.push_str(&format!("[{name} {}]\nstep {}\nvalues", curve.version, curve.step));
    for v in &curve.values {
        out.push_str(&format!(" {v:.places$}"));
    }
    out.push('\n');
}

fn read_curve(curve: &mut Curve, key: &str, rest: &str) {
    match key {
        "step" => curve.step = rest.trim().parse().unwrap_or(0.1),
        "values" => curve.values = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect(),
        _ => {}
    }
}

fn times_text(out: &mut String, name: &str, times: &Times) {
    out.push_str(&format!("[{name} {}]\nconfidence {}\ntimes", times.version, times.confidence));
    for t in &times.at {
        out.push_str(&format!(" {t:.3}"));
    }
    out.push('\n');
}

/// The folder a file is in, as the album of a track with no album tag.
pub fn folder_key(file: &str) -> String {
    Path::new(file).parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Where the data files are kept: beside the settings. Never in tests, which give their own folders.
pub fn folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("autodj"))
}

/// Writes are one at a time, whichever thread makes them.
static WRITING: Mutex<()> = Mutex::new(());

/// Writes a file whole or not at all: to a file beside it, then put in its place.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    let spare = path.with_extension("new");
    std::fs::write(&spare, text)?;
    std::fs::rename(&spare, path)
}

/// A file's size and modified time (in nanoseconds), which say it hasn't changed since it was hashed.
fn stamp(meta: &std::fs::Metadata) -> (u64, u128) {
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    (meta.len(), modified)
}

/// The tags' hints: album and artist (to know albums by), and ReplayGain, BPM and key, none of them trusted much.
fn hints(bytes: &[u8]) -> Tags {
    use crate::sound_tags::Std;
    let mut out = Tags { version: TAGS, ..Tags::default() };
    let Ok(tags) = crate::sound_tags::read(bytes) else { return out };
    out.album = one_line(&tags.get(Std::Album));
    let album_artist = one_line(&tags.get(Std::AlbumArtist));
    out.artist = if album_artist.is_empty() { one_line(&tags.get(Std::Artist)) } else { album_artist };
    let number = |text: String, sure: u8| -> Option<Sure> {
        let cleaned = text.trim().trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace()).trim().to_string();
        cleaned.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| Sure::new(round(v, 2), sure))
    };
    out.track_gain = number(tags.get(Std::TrackGain), TAG_SURE);
    out.album_gain = number(tags.get(Std::AlbumGain), TAG_SURE);
    out.bpm = number(tags.get(Std::Bpm), TEMPO_TAG_SURE).filter(|b| b.value > 0.0);
    out.key = tags.fields.iter().find(|f| ["TKEY", "INITIALKEY", "KEY", "TXXX:INITIALKEY", "TXXX:KEY"].iter().any(|id| f.id.eq_ignore_ascii_case(id)) && !f.value.trim().is_empty()).map(|f| (one_line(&f.value), TEMPO_TAG_SURE));
    out
}

/// Everything analysed and wanted, shared by LimAmp's player (which never waits for it) and the analysis thread.
pub struct Shelf {
    folder: Option<PathBuf>,
    done: Mutex<HashMap<String, Arc<Analysis>>>,
    /// Files that couldn't be analysed, not tried again.
    tried: Mutex<HashSet<String>>,
    /// The files to analyse, the most wanted first.
    wanted: Mutex<Vec<String>>,
    /// The player is short of sound: the analysis waits until it isn't.
    pub short: AtomicBool,
    /// Analysis threads running.
    alive: AtomicUsize,
    /// Tracks decoded to be measured, and data files written (for the tests).
    pub decoded: AtomicUsize,
    pub written: AtomicUsize,
    /// Each path's size, modified time and hash, read from the index when first needed.
    index: Mutex<Option<HashMap<String, (u64, u128, String)>>>,
    /// How many times the person has changed a track's by-hand part: the player looks again at what it kept when
    /// this moves.
    pub edits: AtomicUsize,
    /// The file being listened to now, and how far through it the listening is, in thousandths.
    working: Mutex<Option<String>>,
    progress: AtomicUsize,
}

/// Where a track is in being listened to, for the Auto DJ tab.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Listen {
    /// Listened to: its analysis is on the shelf.
    Done,
    /// Being listened to now, this far through (0 to 1).
    Listening(f32),
    /// Wanted, and waiting its turn.
    Waiting,
    /// It couldn't be listened to (not tried again).
    Failed,
    /// Not wanted (Auto DJ is off, or isn't listening yet).
    #[default]
    Idle,
}

impl Shelf {
    pub fn new(folder: Option<PathBuf>) -> Arc<Shelf> {
        Arc::new(Shelf { folder, done: Mutex::new(HashMap::new()), tried: Mutex::new(HashSet::new()), wanted: Mutex::new(Vec::new()), short: AtomicBool::new(false), alive: AtomicUsize::new(0), decoded: AtomicUsize::new(0), written: AtomicUsize::new(0), index: Mutex::new(None), edits: AtomicUsize::new(0), working: Mutex::new(None), progress: AtomicUsize::new(0) })
    }

    /// What's known of a file, without waiting: None when it isn't analysed yet, or when the shelf is busy this moment.
    pub fn peek(&self, file: &str) -> Option<Arc<Analysis>> {
        self.done.try_lock().ok().and_then(|done| done.get(file).cloned())
    }

    /// Where a track is in being listened to, without waiting (a busy shelf says it is waiting).
    pub fn listening(&self, file: &str) -> Listen {
        if self.done.try_lock().is_ok_and(|done| done.contains_key(file)) {
            return Listen::Done;
        }
        let (Ok(tried), Ok(working), Ok(wanted)) = (self.tried.try_lock(), self.working.try_lock(), self.wanted.try_lock()) else { return Listen::Waiting };
        if tried.contains(file) {
            Listen::Failed
        } else if working.as_deref() == Some(file) {
            Listen::Listening(self.progress.load(Ordering::Relaxed) as f32 / 1000.0)
        } else if wanted.iter().any(|f| f == file) {
            Listen::Waiting
        } else {
            Listen::Idle
        }
    }

    /// Puts an analysis on the shelf (the analysis thread does; so do the tests).
    pub fn put(&self, file: &str, analysis: Analysis) {
        lock(&self.done).insert(file.to_string(), Arc::new(analysis));
    }

    /// Sets how a track goes into the next by hand (None puts it back to automatic): in what the player will plan by
    /// from now on, and in the track's data file. False when the track hasn't been analysed yet, so there's no data
    /// file to put it in.
    pub fn set_transition(&self, file: &str, hand: Option<Hand>) -> bool {
        self.edit_by_hand(file, |a| a.set_transition_by_hand(hand))
    }

    /// Rates a transition from one track into the next (None takes the rating away), in the outgoing track's data
    /// file, where it stays for every later order and plan. False when either track hasn't been analysed yet: the
    /// incoming one is known by its hash, and the outgoing one needs a data file to keep it in.
    pub fn rate(&self, from: &str, to: &str, plan: &crate::autodj::Plan, stars: Option<u8>) -> bool {
        let Some(into) = lock(&self.done).get(to).map(|a| a.hash.clone()).filter(|h| !h.is_empty()) else { return false };
        self.edit_by_hand(from, |a| a.set_rating(&into, plan, stars))
    }

    /// Chooses how the incoming track's speed is changed in the join from one track into another, kept with the two as a
    /// rating is. False when either hasn't been analysed yet.
    pub fn set_way(&self, from: &str, to: &str, way: Way) -> bool {
        let Some(into) = lock(&self.done).get(to).map(|a| a.hash.clone()).filter(|h| !h.is_empty()) else { return false };
        self.edit_by_hand(from, |a| a.set_way(&into, way))
    }

    /// Sets the person's correction of a track's tempo or first downbeat (None for a part leaves it as it is, and
    /// Some(None) clears it, so the analysis is used again). False when the track isn't analysed yet.
    pub fn set_rhythm(&self, file: &str, tempo: Option<Option<f64>>, downbeat: Option<Option<f64>>) -> bool {
        self.edit_by_hand(file, |a| {
            if let Some(t) = tempo {
                a.set_rhythm_by_hand("tempo", t);
            }
            if let Some(d) = downbeat {
                a.set_rhythm_by_hand("downbeat", d);
            }
        })
    }

    /// Sets (or, with None, clears) the key the person says a track is in. False when the track isn't analysed yet.
    pub fn set_key(&self, file: &str, key: Option<crate::autodj_order::Camelot>) -> bool {
        self.edit_by_hand(file, |a| a.set_key_by_hand(key))
    }

    /// What the person has set by hand for a track on this computer, as the lines a DJ set carries (see
    /// `hand_lines`): from the shelf if the track is on it, else from its data file when the index knows the file as it
    /// is now. Nothing is hashed or measured here, so a track never analysed has none.
    pub fn hand_known(&self, file: &str) -> Vec<String> {
        if let Some(a) = lock(&self.done).get(file) {
            return hand_lines(a);
        }
        let (Some(folder), Ok(meta)) = (&self.folder, std::fs::metadata(file)) else { return Vec::new() };
        self.index_lookup(folder, file, stamp(&meta)).and_then(|h| read_data(folder, &h)).map(|a| hand_lines(&a)).unwrap_or_default()
    }

    /// Lays by-hand lines from a DJ set on a track (each replaces what the track had of its kind). A track on the
    /// shelf is changed there; any other has its data file made or changed, which hashes the file, so this belongs on
    /// a thread of its own. False when there was nowhere to put them.
    pub fn lay_by_hand(&self, file: &str, lines: &[String]) -> bool {
        let lay = |a: &mut Analysis| lines.iter().for_each(|l| lay_line(a, l));
        if self.edit_by_hand(file, lay) {
            return true;
        }
        let Some(folder) = &self.folder else { return false };
        let Some(meta) = std::fs::metadata(file).ok().filter(std::fs::Metadata::is_file) else { return false };
        let stamp = stamp(&meta);
        let Some(hash) = self.index_lookup(folder, file, stamp).or_else(|| hash_file(Path::new(file), meta.len(), &|| false).map(|(h, _)| h)) else { return false };
        let mut a = read_data(folder, &hash).unwrap_or_default();
        a.hash = hash.clone();
        a.file = file.to_string();
        lay(&mut a);
        self.write(&a);
        self.index_add(folder, file, stamp, &hash);
        // The track may have reached the shelf while the file was being read: it is told as well.
        self.edit_by_hand(file, lay);
        true
    }

    /// Changes a track's by-hand part, on the shelf and in its data file.
    fn edit_by_hand(&self, file: &str, change: impl FnOnce(&mut Analysis)) -> bool {
        // The shelf is held only for the change: the data file is written after, so the player's looks at the shelf
        // (which never wait for it) aren't kept out while the disk is busy.
        let changed = {
            let mut done = lock(&self.done);
            let Some(kept) = done.get(file) else { return false };
            let mut a = (**kept).clone();
            change(&mut a);
            done.insert(file.to_string(), Arc::new(a.clone()));
            self.edits.fetch_add(1, Ordering::Relaxed);
            a
        };
        self.write(&changed);
        true
    }

    /// Says which files are wanted, the most wanted first, without waiting: false when the shelf was busy.
    pub fn want(&self, files: Vec<String>) -> bool {
        match self.wanted.try_lock() {
            Ok(mut wanted) => {
                *wanted = files;
                true
            }
            Err(_) => false,
        }
    }

    /// Holds the analyses, as the analysis thread does while it puts one away (for the tests).
    #[cfg(test)]
    pub fn hold(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Analysis>>> {
        lock(&self.done)
    }

    /// How many analysis threads are running.
    #[cfg(test)]
    pub fn alive(&self) -> usize {
        self.alive.load(Ordering::Relaxed)
    }

    /// The most wanted file not analysed yet.
    pub fn next_job(&self) -> Option<String> {
        let wanted = lock(&self.wanted).clone();
        let done = lock(&self.done);
        let tried = lock(&self.tried);
        wanted.into_iter().find(|f| !done.contains_key(f) && !tried.contains(f))
    }

    /// Analyses the most wanted file not done yet; false when there's none. `stop` is asked between pieces of work.
    pub fn work_one(&self, open: &Opener, rate: u32, stop: &dyn Fn() -> bool) -> bool {
        let Some(file) = self.next_job() else { return false };
        self.progress.store(0, Ordering::Relaxed);
        *lock(&self.working) = Some(file.clone());
        match self.analyse(&file, open, rate, stop) {
            Some(a) => self.put(&file, a),
            None if !stop() => {
                lock(&self.tried).insert(file);
            }
            None => {}
        }
        // (Let go of only once it is on the shelf, so the tab never sees it between the two.)
        *lock(&self.working) = None;
        true
    }

    fn index_lookup(&self, folder: &Path, file: &str, stamp: (u64, u128)) -> Option<String> {
        let mut index = lock(&self.index);
        let index = index.get_or_insert_with(|| read_index(folder));
        index.get(file).filter(|(size, modified, _)| (*size, *modified) == stamp).map(|(_, _, hash)| hash.clone())
    }

    fn index_add(&self, folder: &Path, file: &str, stamp: (u64, u128), hash: &str) {
        let mut index = lock(&self.index);
        let index = index.get_or_insert_with(|| read_index(folder));
        if index.get(file).is_some_and(|e| e == &(stamp.0, stamp.1, hash.to_string())) {
            return;
        }
        index.insert(file.to_string(), (stamp.0, stamp.1, hash.to_string()));
        let _writing = lock(&WRITING);
        let _ = std::fs::create_dir_all(folder);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("index.txt")) {
            let _ = writeln!(f, "{hash}\t{}\t{}\t{}", stamp.0, stamp.1, one_line(file));
        }
    }

    /// What's known of a file: from its data file if that's up to date, otherwise measured (only the parts that need
    /// it) and written. None when it can't be read or the work was stopped.
    pub fn analyse(&self, file: &str, open: &Opener, rate: u32, stop: &dyn Fn() -> bool) -> Option<Analysis> {
        let path = Path::new(file);
        let meta = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
        let stamp = stamp(&meta);
        let mut known: Option<Analysis> = None;
        let mut hash = None;
        if let Some(folder) = &self.folder
            && let Some(h) = self.index_lookup(folder, file, stamp)
            && let Some(a) = read_data(folder, &h)
        {
            hash = Some(h);
            known = Some(a);
        }
        // The file's bytes, for its hash and its tags, when they're needed.
        let mut bytes: Option<Vec<u8>> = None;
        if hash.is_none() {
            let (h, b) = hash_file(path, meta.len(), stop)?;
            if let Some(folder) = &self.folder {
                known = known.or_else(|| read_data(folder, &h));
                self.index_add(folder, file, stamp, &h);
            }
            hash = Some(h);
            bytes = b;
        }
        let mut a = known.unwrap_or_default();
        let moved = a.file != file;
        a.hash = hash.unwrap_or_default();
        a.file = file.to_string();
        let parts = a.outdated();
        if !parts.any() {
            if moved {
                self.write(&a);
            }
            return Some(a);
        }
        let module = crate::theme_music::is_module(path) || crate::theme_music::is_chip(path);
        if parts.needs_sound() {
            let (measured, beats, heard, vocals, made) = self.measure(path, open, rate, stop, parts)?;
            a.take(&measured, made || module, parts);
            if parts.beats {
                a.take_beats(&beats);
            }
            if parts.vocals {
                a.take_vocals(&vocals);
            }
            if parts.keys {
                a.take_keys(&heard);
            }
            if parts.phrases {
                a.take_structure(&heard.change);
            }
        }
        if parts.tags {
            if bytes.is_none() && !module && meta.len() <= MOST_READ_WHOLE {
                bytes = std::fs::read(path).ok();
            }
            a.tags = match bytes.as_deref().filter(|_| !module) {
                Some(b) => hints(b),
                None => Tags { version: TAGS, ..Tags::default() },
            };
        }
        self.write(&a);
        Some(a)
    }

    /// Plays the track through the player's own opener, at the player's rate, into a meter. Music that would go on
    /// for ever is played as far as the player plays it (and at most a few hours), and its end said to be made.
    fn measure(&self, path: &Path, open: &Opener, rate: u32, stop: &dyn Fn() -> bool, parts: Parts) -> Option<(Measured, Beats, crate::autodj_key::Heard, crate::autodj_vocal::Vocals, bool)> {
        let (beats, tonal, vocals) = (parts.beats, parts.keys || parts.phrases, parts.vocals);
        let mut source = open(path, rate, None).ok()?;
        source.loop_by_itself(false);
        self.decoded.fetch_add(1, Ordering::Relaxed);
        let mut meter = Meter::new(rate);
        let mut beat_meter = crate::autodj_beats::BeatMeter::new(rate);
        let mut vocal_meter = crate::autodj_vocal::VocalMeter::new(rate);
        let mut key_meter = crate::autodj_key::KeyMeter::new(rate);
        let mut block = vec![0.0f32; 2048];
        let mut pieces = 0u32;
        let mut made = false;
        let length = source.about().seconds.filter(|l| *l > 0.0);
        while !source.ended() {
            if stop() {
                return None;
            }
            // Playback first: while the player is short of sound, this waits.
            while self.short.load(Ordering::Relaxed) {
                if stop() {
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            source.render(&mut block);
            meter.push(&block);
            if beats {
                beat_meter.push(&block);
            }
            if vocals {
                vocal_meter.push(&block);
            }
            if tonal {
                key_meter.push(&block);
            }
            pieces += 1;
            if pieces.is_multiple_of(16) {
                std::thread::yield_now();
                if let Some(length) = length {
                    self.progress.store(((source.place().0 / length).clamp(0.0, 1.0) * 1000.0) as usize, Ordering::Relaxed);
                }
            }
            if meter.seconds() >= MOST_SECONDS {
                made = true;
                break;
            }
        }
        let played = source.place().0;
        let mut measured = meter.finish();
        // The last block was filled out with silence: the track is as long as the player says it played.
        if played > 0.0 && played < measured.seconds {
            measured.seconds = played;
            measured.end.0 = measured.end.0.min(played);
        }
        let heard = if tonal { key_meter.finish() } else { crate::autodj_key::Heard::default() };
        let sung = if vocals { vocal_meter.finish() } else { crate::autodj_vocal::Vocals::default() };
        Some((measured, if beats { beat_meter.finish() } else { Beats::default() }, heard, sung, made))
    }

    fn write(&self, a: &Analysis) {
        let Some(folder) = &self.folder else { return };
        if a.hash.is_empty() {
            return;
        }
        let _writing = lock(&WRITING);
        let _ = std::fs::create_dir_all(folder);
        if write_whole(&folder.join(format!("{}.txt", a.hash)), &a.to_text()).is_ok() {
            self.written.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Starts the analysis thread, which works through what's wanted until it's stopped, `lane_stop` is set (LimAmp's
    /// lane has gone), or the handle is dropped.
    pub fn start(self: &Arc<Self>, open: Opener, rate: u32, lane_stop: Arc<AtomicBool>) -> Analyst {
        let stop = Arc::new(AtomicBool::new(false));
        let (shelf, stopping) = (self.clone(), stop.clone());
        shelf.alive.fetch_add(1, Ordering::Relaxed);
        let spawned = std::thread::Builder::new().name("autodj-analysis".into()).spawn(move || {
            struct Leaving(Arc<Shelf>);
            impl Drop for Leaving {
                fn drop(&mut self) {
                    self.0.alive.fetch_sub(1, Ordering::Relaxed);
                }
            }
            let leaving = Leaving(shelf);
            let stopped = || stopping.load(Ordering::Relaxed) || lane_stop.load(Ordering::Relaxed);
            while !stopped() {
                if leaving.0.short.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                }
                if !leaving.0.work_one(&open, rate, &stopped) {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        });
        if spawned.is_err() {
            // No thread, no analysis: the player mixes plainly.
            self.alive.fetch_sub(1, Ordering::Relaxed);
        }
        Analyst { stop }
    }
}

/// The analysis thread's handle: dropping it stops the thread.
pub struct Analyst {
    stop: Arc<AtomicBool>,
}

impl Drop for Analyst {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The SHA-256 of a file, with its bytes when it's small enough to keep for its tags.
fn hash_file(path: &Path, size: u64, stop: &dyn Fn() -> bool) -> Option<(String, Option<Vec<u8>>)> {
    if size <= MOST_READ_WHOLE {
        let bytes = std::fs::read(path).ok()?;
        return Some((crate::dev_hash::hex(&Sha256::digest(&bytes)), Some(bytes)));
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        if stop() {
            return None;
        }
        let n = file.read(&mut buffer).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Some((crate::dev_hash::hex(&hasher.finalize()), None))
}

fn read_data(folder: &Path, hash: &str) -> Option<Analysis> {
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let text = std::fs::read_to_string(folder.join(format!("{hash}.txt"))).ok()?;
    Analysis::from_text(&text).filter(|a| a.hash == hash)
}

/// The index: a line for each file seen (hash, size, modified time, path, between tabs), the latest for a path
/// counting. Written to a line at a time, and tidied when it has gathered many lines that no longer count.
fn read_index(folder: &Path) -> HashMap<String, (u64, u128, String)> {
    let path = folder.join("index.txt");
    let Ok(text) = std::fs::read_to_string(&path) else { return HashMap::new() };
    let mut out = HashMap::new();
    let mut lines = 0;
    for line in text.lines() {
        let mut parts = line.splitn(4, '\t');
        let (Some(hash), Some(size), Some(modified), Some(file)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
        let (Ok(size), Ok(modified)) = (size.parse(), modified.parse()) else { continue };
        lines += 1;
        out.insert(file.to_string(), (size, modified, hash.to_string()));
    }
    if lines > 64 && lines > out.len() * 2 {
        let mut tidy: Vec<_> = out.iter().collect();
        tidy.sort();
        let text: String = tidy.into_iter().map(|(file, (size, modified, hash))| format!("{hash}\t{size}\t{modified}\t{file}\n")).collect();
        let _writing = lock(&WRITING);
        let _ = write_whole(&path, &text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_audio::{Source, real_opener};

    /// A folder of the test's own, emptied first.
    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-test-data-autodj-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A WAV: two seconds of silence, a tone at a level, a fade-out, then silence.
    fn track(dir: &Path, name: &str, level: f32) -> String {
        let rate = 8000u32;
        let mut frames = Vec::new();
        for i in 0..rate * 16 {
            let t = i as f32 / rate as f32;
            let gain = if t < 2.0 {
                0.0
            } else if t < 10.0 {
                level
            } else if t < 15.0 {
                level * 10f32.powf(-12.0 * (t - 10.0) / 20.0)
            } else {
                0.0
            };
            let v = gain * (t * 440.0 * std::f32::consts::TAU).sin() * if (t * 2.0).fract() < 0.5 { 1.0 } else { 0.3 };
            frames.extend([v, v]);
        }
        let path = dir.join(name);
        std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
        path.to_string_lossy().into_owned()
    }

    /// The real opener, counting what it opens.
    fn counting(count: Arc<AtomicUsize>) -> Opener {
        Arc::new(move |path: &Path, rate: u32, at: Option<&crate::theme_music::Place>| {
            count.fetch_add(1, Ordering::Relaxed);
            crate::theme_audio::open_file(path, rate, at)
        })
    }

    fn never() -> bool {
        false
    }

    fn full() -> Analysis {
        let mut a = Analysis { hash: "ab12".into(), file: "/music/a song.flac".into(), ..Analysis::default() };
        a.loudness = Loudness { version: LOUDNESS, integrated: Sure::new(-14.21, 95), blocks: 1234, true_peak: Sure::new(-0.32, 95) };
        a.silence = Silence { version: SILENCE, length: 245.0, made: true, start: Sure::new(0.12, 90), end: Sure::new(243.5, 85) };
        a.shape = Shape { version: SHAPE, fade_in: Sure::new(3.25, 70), ending: Ending::FadeOut, ending_at: Sure::new(231.2, 85) };
        a.curve = Curve { version: CURVE, step: 0.1, values: vec![-23.1, -22.0, -70.0, -9.9] };
        a.tags = Tags { version: TAGS, album: "An Album".into(), artist: "The Band".into(), track_gain: Some(Sure::new(-6.2, 30)), album_gain: None, bpm: Some(Sure::new(128.0, 20)), key: Some(("A minor".into(), 20)) };
        a.later.beats = Times { version: 1, at: vec![0.5, 1.0, 1.5], confidence: 80 };
        a.later.bars = Times { version: 1, at: vec![0.5], confidence: 55 };
        a.later.phrases = Marks { version: 1, marks: vec![Mark { at: 0.5, what: "16".into(), confidence: 60 }] };
        a.later.tempo = Marks { version: 1, marks: vec![Mark { at: 0.0, what: "128.00".into(), confidence: 80 }] };
        a.later.rhythm = Rhythm { bpm: Sure::new(128.0, 70), doubt: Some(Sure::new(64.0, 55)) };
        a.later.keys = Marks { version: 1, marks: vec![Mark { at: 0.0, what: "8A".into(), confidence: 50 }] };
        a.later.sections = Marks { version: 1, marks: vec![Mark { at: 0.0, what: "intro".into(), confidence: 40 }, Mark { at: 30.0, what: "chorus".into(), confidence: 40 }] };
        a.later.vocals = Curve { version: 1, step: 0.5, values: vec![0.0, 0.8] };
        a.by_hand = vec!["start 0.5".into(), "# the singer comes in late".into(), "tempo 128.000".into(), "downbeat 0.500".into()];
        a.unknown = vec![vec!["[stems 2]".into(), "vocals yes".into()]];
        a
    }

    #[test]
    fn a_data_file_reads_back_the_same_with_room_for_the_later_phases() {
        let a = full();
        let text = a.to_text();
        let back = Analysis::from_text(&text).expect("it reads");
        assert_eq!(back, a);
        assert_eq!(back.to_text(), text, "written again, it's the same text");
        // An empty one has every part, at version 0, ready for what fills them.
        let empty = Analysis::default().to_text();
        for part in ["[loudness 0]", "[beats 0]", "[bars 0]", "[phrases 0]", "[tempo 0]", "[keys 0]", "[sections 0]", "[vocals 0]", "[by hand]"] {
            assert!(empty.contains(part), "{part} in {empty}");
        }
        assert!(Analysis::from_text("not a data file").is_none());
    }

    #[test]
    fn by_hand_values_come_before_what_was_measured() {
        let mut a = full();
        assert_eq!(a.sound_start(), Sure::new(0.5, 100));
        assert_eq!(a.sound_end(), Sure::new(243.5, 85));
        a.by_hand.push("ending decay 240.0".into());
        a.by_hand.push("gain -2.5 dB".into());
        assert_eq!(a.ending(), (Ending::Decay, Sure::new(240.0, 100)));
        assert_eq!(a.gain_by_hand(), -2.5);
    }

    #[test]
    fn a_track_is_analysed_written_once_and_read_back_the_same() {
        let dir = temp("once");
        let store = dir.join("autodj");
        let file = track(&dir, "song.wav", 0.5);
        let opened = Arc::new(AtomicUsize::new(0));
        let shelf = Shelf::new(Some(store.clone()));
        let a = shelf.analyse(&file, &counting(opened.clone()), 8000, &never).expect("analysed");
        assert_eq!(opened.load(Ordering::Relaxed), 1);
        assert!((a.silence.start.value - 2.0).abs() < 0.05 && (a.silence.length - 16.0).abs() < 0.05, "{:?}", a.silence);
        assert_eq!(a.shape.ending, Ending::FadeOut);
        assert!(!a.silence.made);
        let data = store.join(format!("{}.txt", a.hash));
        let written = std::fs::read_to_string(&data).unwrap();
        assert_eq!(shelf.written.load(Ordering::Relaxed), 1);
        // Another time (a new run): read from the file, not measured, not written again.
        let again = Shelf::new(Some(store.clone()));
        let b = again.analyse(&file, &counting(opened.clone()), 8000, &never).unwrap();
        assert_eq!(b, a, "read back the same");
        assert_eq!(opened.load(Ordering::Relaxed), 1, "not decoded again");
        assert_eq!(again.written.load(Ordering::Relaxed), 0, "not written again");
        assert_eq!(std::fs::read_to_string(&data).unwrap(), written);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_renamed_file_finds_its_analysis_by_its_hash() {
        let dir = temp("renamed");
        let store = dir.join("autodj");
        let file = track(&dir, "first name.wav", 0.4);
        let opened = Arc::new(AtomicUsize::new(0));
        let a = Shelf::new(Some(store.clone())).analyse(&file, &counting(opened.clone()), 8000, &never).unwrap();
        let moved = dir.join("new name.wav");
        std::fs::rename(&file, &moved).unwrap();
        let moved = moved.to_string_lossy().into_owned();
        let shelf = Shelf::new(Some(store.clone()));
        let b = shelf.analyse(&moved, &counting(opened.clone()), 8000, &never).unwrap();
        assert_eq!(opened.load(Ordering::Relaxed), 1, "found by its hash, not measured again");
        assert_eq!((b.hash.as_str(), b.loudness.clone()), (a.hash.as_str(), a.loudness.clone()));
        assert_eq!(b.file, moved, "and where it is now is noted");
        let index = std::fs::read_to_string(store.join("index.txt")).unwrap();
        assert!(index.contains("new name.wav"), "{index}");
        // The index then finds it without hashing: a third look neither measures nor writes.
        let third = Shelf::new(Some(store.clone()));
        assert_eq!(third.analyse(&moved, &counting(opened.clone()), 8000, &never).unwrap(), b);
        assert_eq!(third.written.load(Ordering::Relaxed), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_parts_with_a_newer_analyser_are_redone_and_by_hand_is_never_touched() {
        let dir = temp("parts");
        let store = dir.join("autodj");
        let file = track(&dir, "song.wav", 0.5);
        let opened = Arc::new(AtomicUsize::new(0));
        let a = Shelf::new(Some(store.clone())).analyse(&file, &counting(opened.clone()), 8000, &never).unwrap();
        // The loudness was made by an older analyser; the shape by today's, with something only it would say; and
        // the person has corrected the start.
        let mut old = a.clone();
        old.loudness = Loudness { version: 0, integrated: Sure::new(-99.0, 5), ..Loudness::default() };
        old.shape.fade_in = Sure::new(7.77, 11);
        old.by_hand = vec!["start 2.25".into(), "ending decay 12.0".into()];
        let data = store.join(format!("{}.txt", a.hash));
        std::fs::write(&data, old.to_text()).unwrap();
        let b = Shelf::new(Some(store.clone())).analyse(&file, &counting(opened.clone()), 8000, &never).unwrap();
        assert_eq!(b.loudness, a.loudness, "the old part is measured again");
        assert_eq!(b.shape.fade_in, Sure::new(7.77, 11), "today's part is kept as it was");
        assert_eq!(b.by_hand, old.by_hand, "the person's corrections are kept");
        assert_eq!(b.sound_start().value, 2.25);
        assert_eq!(Analysis::from_text(&std::fs::read_to_string(&data).unwrap()).unwrap(), b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tags_give_hints_with_little_confidence() {
        use crate::sound_tags::{Container, Std, Tags as FileTags};
        let dir = temp("tags");
        let file = track(&dir, "tagged.wav", 0.5);
        let mut tags = FileTags::empty(Container::Wav);
        tags.set(Std::Album, "Night Drive");
        tags.set(Std::Artist, "The Zesters");
        tags.set(Std::Bpm, "124");
        tags.set(Std::TrackGain, "-6.5 dB");
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&file, crate::sound_tags::write(&bytes, &tags).unwrap()).unwrap();
        let a = Shelf::new(None).analyse(&file, &real_opener(), 8000, &never).unwrap();
        assert_eq!((a.tags.album.as_str(), a.tags.artist.as_str()), ("Night Drive", "The Zesters"));
        assert_eq!(a.tags.bpm, Some(Sure::new(124.0, TEMPO_TAG_SURE)));
        assert_eq!(a.tags.track_gain, Some(Sure::new(-6.5, TAG_SURE)));
        assert!(a.tags.bpm.unwrap().confidence < 50 && a.album_key().contains("night drive"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_next_tracks_are_worked_first() {
        let shelf = Shelf::new(None);
        let files: Vec<String> = ["now", "next", "after", "later", "last"].iter().map(|s| s.to_string()).collect();
        assert!(shelf.want(files));
        assert_eq!(shelf.next_job().as_deref(), Some("now"));
        shelf.put("now", Analysis::default());
        assert_eq!(shelf.next_job().as_deref(), Some("next"));
        shelf.put("next", Analysis::default());
        shelf.put("later", Analysis::default());
        assert_eq!(shelf.next_job().as_deref(), Some("after"));
        // A file that can't be read is tried once.
        let missing = "/no/such/file.wav".to_string();
        assert!(shelf.want(vec![missing.clone(), "last".into()]));
        assert!(shelf.work_one(&real_opener(), 8000, &never));
        assert_eq!(shelf.next_job().as_deref(), Some("last"));
    }

    #[test]
    fn asking_never_waits_for_the_analysis() {
        let shelf = Shelf::new(None);
        shelf.put("a", Analysis::default());
        assert!(shelf.peek("a").is_some());
        let busy = lock(&shelf.done);
        assert!(shelf.peek("a").is_none(), "busy: nothing now rather than a wait");
        drop(busy);
        let busy = lock(&shelf.wanted);
        assert!(!shelf.want(vec!["b".into()]));
        drop(busy);
        assert!(shelf.want(vec!["b".into()]));
    }

    #[test]
    fn the_analysis_waits_while_playback_is_short_and_stops_when_told() {
        let dir = temp("thread");
        let file = track(&dir, "song.wav", 0.5);
        let shelf = Shelf::new(None);
        shelf.short.store(true, Ordering::Relaxed);
        shelf.want(vec![file.clone()]);
        let lane = Arc::new(AtomicBool::new(false));
        let analyst = shelf.start(real_opener(), 8000, lane.clone());
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(shelf.alive(), 1);
        assert!(shelf.peek(&file).is_none(), "nothing is analysed while playback is short of sound");
        shelf.short.store(false, Ordering::Relaxed);
        let began = std::time::Instant::now();
        while shelf.peek(&file).is_none() && began.elapsed() < std::time::Duration::from_secs(20) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(shelf.peek(&file).is_some(), "and then it is");
        // The lane going stops it.
        lane.store(true, Ordering::Relaxed);
        let began = std::time::Instant::now();
        while shelf.alive() > 0 && began.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(shelf.alive(), 0);
        drop(analyst);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modules_and_chip_music_end_where_the_player_ends_them_and_say_so() {
        let dir = temp("made");
        let module = dir.join("tune.mod");
        std::fs::write(&module, crate::theme_audio::tests::module()).unwrap();
        let module = module.to_string_lossy().into_owned();
        let a = Shelf::new(None).analyse(&module, &real_opener(), 8000, &never).expect("a module is analysed");
        assert!(a.silence.made, "its end is the player's");
        assert!(!a.ending().0.natural() || a.silence.made);
        let player_says = crate::theme_audio::open_file(Path::new(&module), 8000, None).unwrap().about().seconds.unwrap();
        assert!((a.silence.length - player_says).abs() < 0.2, "{} against {player_says}", a.silence.length);
        // A chip tune with no end of its own plays as the player plays it, fade and all.
        let chip = dir.join("tune.ay");
        std::fs::write(&chip, crate::chiptune::tests::ay_file(false)).unwrap();
        let chip = chip.to_string_lossy().into_owned();
        let source: Box<dyn Source> = crate::theme_audio::open_file(Path::new(&chip), 8000, None).unwrap();
        let length = source.about().seconds.expect("the tune says how long it is");
        let a = Shelf::new(None).analyse(&chip, &real_opener(), 8000, &never).expect("a chip tune is analysed");
        assert!(a.silence.made, "its end is the player's");
        // Its two seconds, and the second of fade the player adds after.
        assert!((a.silence.length - (length + 1.0)).abs() < 0.1, "{} against {length} and the fade", a.silence.length);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_transition_set_by_hand_is_a_by_hand_line_that_reads_back_and_bad_lines_are_ignored() {
        use crate::autodj::Kind;
        for hand in [Hand { kind: Kind::Crossfade, length: 6.0, at: None }, Hand { kind: Kind::Overlap, length: 2.5, at: Some(190.5) }, Hand { kind: Kind::Gapless, length: 0.0, at: Some(12.0) }] {
            let mut a = full();
            a.by_hand = vec!["gain -2 dB".into()];
            a.set_transition_by_hand(Some(hand));
            assert_eq!(a.transition_by_hand(), Some(hand), "{}", hand.line());
            let back = Analysis::from_text(&a.to_text()).unwrap();
            assert_eq!(back.transition_by_hand(), Some(hand), "kept in the data file");
            assert_eq!(back.gain_by_hand(), -2.0, "the person's other corrections stay");
        }
        for bad in ["transition", "transition wobble 3.0", "transition crossfade", "transition crossfade -1.0", "transition crossfade 3.0 at", "transition crossfade 3.0 by 4"] {
            let mut a = full();
            a.by_hand = vec![bad.to_string()];
            assert_eq!(a.transition_by_hand(), None, "{bad}: it's ignored, so the transition stays automatic");
        }
        // Setting again replaces the line rather than adding another; None takes it away.
        let mut a = full();
        a.by_hand.clear();
        a.set_transition_by_hand(Some(Hand { kind: Kind::Crossfade, length: 4.0, at: None }));
        a.set_transition_by_hand(Some(Hand { kind: Kind::Overlap, length: 1.0, at: None }));
        assert_eq!(a.by_hand.len(), 1);
        a.set_transition_by_hand(None);
        assert!(a.by_hand.is_empty() && a.transition_by_hand().is_none());
    }

    #[test]
    fn the_shelf_writes_a_transition_set_by_hand_to_the_data_file_and_takes_it_out_again() {
        use crate::autodj::Kind;
        let dir = temp("hand");
        let store = dir.join("autodj");
        let shelf = Shelf::new(Some(store.clone()));
        let mut a = full();
        a.by_hand = vec!["start 0.5".into()];
        shelf.put("/music/a song.flac", a.clone());
        let before = shelf.edits.load(Ordering::Relaxed);
        let hand = Hand { kind: Kind::Overlap, length: 3.0, at: Some(100.0) };
        assert!(shelf.set_transition("/music/a song.flac", Some(hand)));
        assert_eq!(shelf.edits.load(Ordering::Relaxed), before + 1, "the player is told to look again");
        assert_eq!(shelf.peek("/music/a song.flac").unwrap().transition_by_hand(), Some(hand));
        let on_disk = read_data(&store, &a.hash).expect("the data file was written");
        assert_eq!(on_disk.by_hand, vec!["start 0.5".to_string(), "transition overlap 3.0 at 100.0".to_string()]);
        assert_eq!(on_disk.loudness, a.loudness, "and nothing measured was touched");
        assert!(shelf.set_transition("/music/a song.flac", None));
        assert_eq!(read_data(&store, &a.hash).unwrap().by_hand, vec!["start 0.5".to_string()], "automatic again: only the line is gone");
        assert!(!shelf.set_transition("/music/not analysed.flac", Some(hand)), "a track not analysed has no data file to put it in");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A WAV of made drums at `bpm`, at the rate the tests analyse at.
    fn drum_track(dir: &Path, name: &str, bpm: f64, seconds: f64) -> String {
        let x = crate::theme_audio::tests::drums(bpm, 0.3, seconds);
        let frames: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
        let path = dir.join(name);
        std::fs::write(&path, crate::music_export::wav(&frames, 8000)).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_track_of_drums_is_analysed_for_its_tempo_beats_and_bars_and_kept() {
        let dir = temp("drums");
        let store = dir.join("autodj");
        let file = drum_track(&dir, "drums.wav", 124.0, 40.0);
        let a = Shelf::new(Some(store.clone())).analyse(&file, &real_opener(), 8000, &never).unwrap();
        assert_eq!(a.later.beats.version, BEATS);
        assert!(a.later.beats.confidence >= 80, "{}", a.later.beats.confidence);
        assert!((a.later.rhythm.bpm.value - 124.0).abs() < 0.5 && a.later.rhythm.bpm.confidence >= 60, "{:?}", a.later.rhythm);
        assert!(a.later.beats.at.len() > 60 && !a.later.bars.at.is_empty(), "{} beats, {} bars", a.later.beats.at.len(), a.later.bars.at.len());
        assert!((a.later.beats.at[0] - 0.3).abs() < 0.02, "the first beat: {}", a.later.beats.at[0]);
        // The grid is what the planner reads.
        let grid = crate::autodj_beats::Grid::of(&a).unwrap();
        assert!((grid.bpm - 124.0).abs() < 0.5 && !grid.by_hand);
        // It's in the data file, and read back the same.
        let data = store.join(format!("{}.txt", a.hash));
        assert_eq!(Analysis::from_text(&std::fs::read_to_string(&data).unwrap()).unwrap(), a);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_beats_are_heard_again_for_a_file_analysed_before_and_by_hand_is_kept() {
        let dir = temp("beats-only");
        let store = dir.join("autodj");
        let file = drum_track(&dir, "drums.wav", 110.0, 30.0);
        let opened = Arc::new(AtomicUsize::new(0));
        let a = Shelf::new(Some(store.clone())).analyse(&file, &counting(opened.clone()), 8000, &never).unwrap();
        // A file from stage 1: the beat part empty at version 0, every other part current and with something of its own.
        let mut old = a.clone();
        old.later = Later { keys: a.later.keys.clone(), phrases: a.later.phrases.clone(), sections: a.later.sections.clone(), ..Later::default() };
        old.loudness.integrated = Sure::new(-77.7, 9);
        old.by_hand = vec!["tempo 55.000".into(), "gain 1.5".into()];
        let data = store.join(format!("{}.txt", a.hash));
        std::fs::write(&data, old.to_text()).unwrap();
        assert_eq!(old.outdated(), Parts { beats: true, vocals: true, ..Parts::default() });
        let before = opened.load(Ordering::Relaxed);
        let b = Shelf::new(Some(store.clone())).analyse(&file, &counting(opened.clone()), 8000, &never).unwrap();
        assert_eq!(opened.load(Ordering::Relaxed), before + 1, "listened to once, for the beats");
        assert_eq!(b.later.beats, a.later.beats, "the beats are heard again");
        assert_eq!(b.loudness.integrated, Sure::new(-77.7, 9), "the other parts are kept as they were");
        assert_eq!(b.by_hand, old.by_hand, "and so is what the person set");
        // Their tempo is used, not the heard one, and the analysis' own is kept beside it.
        assert!((crate::autodj_beats::Grid::of(&b).unwrap().bpm - 55.0).abs() < 1e-9);
        assert!((b.later.rhythm.bpm.value - 110.0).abs() < 0.5);
        // Now up to date: nothing to hear.
        let c = Shelf::new(Some(store)).analyse(&file, &counting(opened.clone()), 8000, &never).unwrap();
        assert_eq!(opened.load(Ordering::Relaxed), before + 1);
        assert_eq!(c, b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_correction_of_the_tempo_or_first_downbeat_goes_in_the_by_hand_part_and_is_cleared_again() {
        let dir = temp("rhythm-hand");
        let store = dir.join("autodj");
        let file = drum_track(&dir, "drums.wav", 124.0, 30.0);
        let shelf = Shelf::new(Some(store.clone()));
        let a = shelf.analyse(&file, &real_opener(), 8000, &never).unwrap();
        assert!(!shelf.set_rhythm(&file, Some(Some(62.0)), None), "a track not on the shelf yet can't be corrected");
        shelf.put(&file, a.clone());
        let edits = shelf.edits.load(Ordering::Relaxed);
        assert!(shelf.set_rhythm(&file, Some(Some(62.0)), Some(Some(0.31))));
        assert_eq!(shelf.edits.load(Ordering::Relaxed), edits + 1, "the player is told to look again");
        let kept = shelf.peek(&file).unwrap();
        assert!(kept.by_hand.iter().any(|l| l == "tempo 62.000") && kept.by_hand.iter().any(|l| l == "downbeat 0.310"));
        let grid = crate::autodj_beats::Grid::of(&kept).unwrap();
        assert!(grid.by_hand && (grid.bpm - 62.0).abs() < 1e-9 && (grid.beats[0] - 0.31).abs() < 1e-9);
        // In the data file too, where a new shelf finds it, and analysis doesn't touch it.
        let again = Shelf::new(Some(store.clone())).analyse(&file, &real_opener(), 8000, &never).unwrap();
        assert_eq!(again.by_hand, kept.by_hand);
        // One part alone changes only that part; Some(None) puts it back.
        assert!(shelf.set_rhythm(&file, Some(None), None));
        let kept = shelf.peek(&file).unwrap();
        assert!(kept.tempo_by_hand().is_none() && kept.downbeat_by_hand() == Some(0.31));
        assert!(shelf.set_rhythm(&file, None, Some(None)));
        assert!(shelf.peek(&file).unwrap().by_hand.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn a_plan(mix_at: f64, in_start: f64, length: f64) -> crate::autodj::Plan {
        crate::autodj::Plan { kind: crate::autodj::Kind::Crossfade, mix_at, out_end: mix_at + length, fade_out: true, in_start, fade_in: length, confidence: 80, beat: None, why: None }
    }

    #[test]
    fn a_rating_is_a_by_hand_line_for_one_transition_into_one_track_and_reads_back() {
        let into = "ab".repeat(32);
        let (first, second) = (a_plan(190.04, 12.46, 30.0), a_plan(160.0, 0.5, 15.0));
        let mut a = full();
        a.by_hand = vec!["gain -2 dB".into()];
        a.set_rating(&into, &first, Some(4));
        a.set_rating(&into, &second, Some(2));
        assert_eq!(a.by_hand[1], format!("rated {into} 4 crossfade 190.0 12.5 30.0"));
        assert_eq!((a.rating_of(&into, &first), a.rating_of(&into, &second)), (Some(4), Some(2)));
        // The same transition made again lands on the same bars, give or take rounding; a different one isn't it.
        assert_eq!(a.rating_of(&into, &a_plan(190.3, 12.2, 30.4)), Some(4));
        assert_eq!(a.rating_of(&into, &a_plan(200.0, 12.5, 30.0)), None);
        assert_eq!(a.rating_of(&into, &crate::autodj::Plan { kind: crate::autodj::Kind::Overlap, ..first }), None);
        // Only for that incoming track.
        assert_eq!(a.rating_of(&"cd".repeat(32), &first), None);
        assert_eq!(a.best_stars_into(&into), Some(4));
        // Kept in the data file, with the person's other corrections; not a kind a DJ set carries.
        let back = Analysis::from_text(&a.to_text()).unwrap();
        assert_eq!(back.ratings_into(&into), a.ratings_into(&into));
        assert_eq!(back.gain_by_hand(), -2.0);
        assert_eq!(hand_lines(&back), vec!["gain -2.0 dB".to_string()]);
        // Rated again: in place of the old rating, not beside it; None takes it away.
        a.set_rating(&into, &first, Some(5));
        assert_eq!(a.ratings_into(&into).len(), 2);
        assert_eq!(a.rating_of(&into, &first), Some(5));
        a.set_rating(&into, &first, None);
        assert_eq!((a.rating_of(&into, &first), a.best_stars_into(&into)), (None, Some(2)));
        // A pair keeps its latest few.
        for k in 0..12 {
            a.set_rating(&into, &a_plan(10.0 * f64::from(k), 0.0, 8.0), Some(3));
        }
        assert_eq!(a.ratings_into(&into).len(), MOST_RATINGS);
        assert_eq!(a.rating_of(&into, &a_plan(110.0, 0.0, 8.0)), Some(3), "the newest stay");
        // Lines that make no sense are ignored.
        for bad in ["rated", "rated xyz 4 crossfade 1 2 3", &format!("rated {into} 6 crossfade 1 2 3"), &format!("rated {into} 4 wobble 1 2 3"), &format!("rated {into} 4 crossfade 1 2")] {
            let a = Analysis { by_hand: vec![bad.to_string()], ..Analysis::default() };
            assert!(a.ratings_into(&into).is_empty(), "{bad}");
        }
    }

    #[test]
    fn the_shelf_keeps_a_rating_only_when_both_tracks_are_analysed() {
        let shelf = Shelf::new(None);
        let plan = a_plan(100.0, 1.0, 16.0);
        assert!(!shelf.rate("/music/out.mp3", "/music/in.mp3", &plan, Some(5)), "neither is analysed");
        shelf.put("/music/out.mp3", Analysis { hash: "aa".repeat(32), ..Analysis::default() });
        assert!(!shelf.rate("/music/out.mp3", "/music/in.mp3", &plan, Some(5)), "the incoming one isn't");
        shelf.put("/music/in.mp3", Analysis { hash: "bb".repeat(32), ..Analysis::default() });
        assert!(shelf.rate("/music/out.mp3", "/music/in.mp3", &plan, Some(5)));
        assert_eq!(shelf.peek("/music/out.mp3").unwrap().rating_of(&"bb".repeat(32), &plan), Some(5));
        assert!(shelf.rate("/music/out.mp3", "/music/in.mp3", &plan, None));
        assert!(shelf.peek("/music/out.mp3").unwrap().by_hand.is_empty());
    }
    #[test]
    fn the_way_a_joins_speed_is_changed_is_kept_for_that_pair_alone() {
        let (one, two) = ("ab".repeat(32), "cd".repeat(32));
        let mut a = full();
        a.by_hand = vec!["gain -2 dB".into()];
        assert_eq!(a.way_into(&one), Way::Steady);
        a.set_way(&one, Way::Turntable);
        a.set_way(&two, Way::Crisp);
        let back = Analysis::from_text(&a.to_text()).unwrap();
        assert_eq!((back.way_into(&one), back.way_into(&two), back.way_into("ef")), (Way::Turntable, Way::Crisp, Way::Steady));
        assert_eq!(back.gain_by_hand(), -2.0);
        // Changed in place, and back to the usual way leaves no line.
        a.set_way(&one, Way::Crisp);
        a.set_way(&one, Way::Steady);
        assert_eq!(a.by_hand, vec!["gain -2 dB".to_string(), format!("stretch {two} crisp")]);
        // Lines that make no sense leave the usual way.
        for bad in ["stretch", "stretch abab", "stretch abab wobbly", "stretch abab crisp 3"] {
            let a = Analysis { by_hand: vec![bad.to_string()], ..Analysis::default() };
            assert_eq!(a.way_into("abab"), Way::Steady, "{bad}");
        }
        // Through the shelf, only when both tracks are analysed.
        let shelf = Shelf::new(None);
        shelf.put("/music/out.mp3", Analysis { hash: one.clone(), ..Analysis::default() });
        assert!(!shelf.set_way("/music/out.mp3", "/music/in.mp3", Way::Crisp));
        shelf.put("/music/in.mp3", Analysis { hash: two.clone(), ..Analysis::default() });
        assert!(shelf.set_way("/music/out.mp3", "/music/in.mp3", Way::Crisp));
        assert_eq!(shelf.peek("/music/out.mp3").unwrap().way_into(&two), Way::Crisp);
    }
}

//! LimAmp's Auto DJ: the playlist played as one continuous mix, in the playlist's own order. This is the thinking
//! part, with no sound in it: the modes, what's chosen for each playlist, and the plan for each transition from what
//! the analysis (`autodj_store`) knows of the two tracks. The mixing itself is done by LimAmp's lane in
//! `theme_audio`, which follows these plans.
//!
//! The rule over everything: a good automatic DJ knows when to leave a song alone. A natural ending is never cut by
//! a fade (DJ, Club and Crazy may beatmatch out before its last sound rings away, as a DJ does, unless songs are kept
//! whole), and when the analysis isn't sure, a clean, well-timed fade is used.

use crate::autodj_choose::{Pick, Why};
use crate::autodj_measure::Ending;
use crate::autodj_store::{Analysis, Hand};
use crate::limamp::ListRef;
use std::path::PathBuf;

/// The level each track is brought to with Level the loudness on, in LUFS.
pub const TARGET_LUFS: f64 = -16.0;
/// The most a track is turned up or down to reach it, in dB.
const MOST_UP: f64 = 10.0;
const MOST_DOWN: f64 = -24.0;
/// The ceiling of the mix's limiter with Level the loudness on, and without it (where it only stops clipping), dBTP.
pub const CEILING_LEVELLED: f64 = -1.0;
pub const CEILING_PLAIN: f64 = 0.0;
/// Measurements at least this sure are trusted.
pub const SURE: u8 = 60;
/// Radio's overlap, and the plain crossfade used when nothing is known yet, in seconds.
const RADIO_OVERLAP: f64 = 1.5;
const PLAIN: f64 = 2.0;
/// Smooth's crossfade when it isn't timed by a fade-out, and the longest it goes to.
const SMOOTH: f64 = 6.0;
const SMOOTH_SHORTEST: f64 = 3.0;
const SMOOTH_LONGEST: f64 = 12.0;
/// A beatmatched plan begun later than this after its start isn't beatmatched (it couldn't land on the beat).
const LATE: f64 = 0.1;
/// Album keeps the silence between albums, up to this long.
const ALBUM_GAP: f64 = 3.0;

/// How Auto DJ mixes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// LimAmp as it always was.
    #[default]
    Off,
    /// Silence trimmed, short clean overlaps, levels matched.
    Radio,
    /// Unobtrusive equal-power crossfades of several seconds, timed to each track's own fade-out.
    Smooth,
    /// Beatmatched transitions on a bar where both tracks' beats are sure, and Smooth's fade where they aren't.
    Dj,
    /// Longer rhythmic blends from phrase to phrase, chosen by scoring the candidates for rhythm, key, energy, sound
    /// quality and vocals; DJ's blend where none is good enough, and Smooth's fade where that isn't sure either.
    Club,
    /// Gapless, each track's ending and the album's own gaps kept, levelled as an album.
    Album,
    /// Experimental: DJ's blends with now and then a spinback, brake or scratch on a beat.
    Crazy,
}

impl Mode {
    /// The modes in the menu, in its order.
    pub const ALL: [Mode; 7] = [Mode::Off, Mode::Radio, Mode::Smooth, Mode::Dj, Mode::Club, Mode::Album, Mode::Crazy];

    /// The word the side file keeps it by.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Radio => "radio",
            Mode::Smooth => "smooth",
            Mode::Dj => "dj",
            Mode::Club => "club",
            Mode::Album => "album",
            Mode::Crazy => "crazy",
        }
    }

    pub fn from_word(word: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.word() == word)
    }

    /// Its name in the menu.
    pub fn label(self) -> String {
        match self {
            Mode::Off => crate::i18n::tr("Off").to_string(),
            Mode::Radio => crate::i18n::tr("Radio").to_string(),
            Mode::Smooth => crate::i18n::tr("Smooth").to_string(),
            Mode::Dj => crate::i18n::tr("DJ").to_string(),
            Mode::Club => crate::i18n::tr("Club").to_string(),
            Mode::Album => crate::i18n::tr("Album").to_string(),
            Mode::Crazy => crate::i18n::tr("Crazy").to_string(),
        }
    }

    /// What it does, for the menu's hover.
    pub fn about(self) -> String {
        match self {
            Mode::Off => crate::i18n::tr("Each track plays as it is, one after the other").to_string(),
            Mode::Radio => crate::i18n::tr("The silence at the ends of tracks is trimmed, and one runs into the next with a short overlap").to_string(),
            Mode::Smooth => crate::i18n::tr("Crossfades of several seconds, timed to each track's own fade-out").to_string(),
            Mode::Dj => crate::i18n::tr("Beatmatched transitions on a bar where the beats are sure, with the tempo eased back afterwards, and a plain fade where they are not").to_string(),
            Mode::Club => crate::i18n::tr("Long blends from phrase to phrase in keys that mix, chosen by scoring each way of going from one song to the next; DJ's blend or a plain fade where none sounds good").to_string(),
            Mode::Album => crate::i18n::tr("Gapless, with each track's ending and the album's own gaps kept").to_string(),
            Mode::Crazy => crate::i18n::tr("Experimental: DJ's blends, with now and then a spinback, a brake or a scratch on a beat. It may not be to everyone's taste").to_string(),
        }
    }
}

/// What's chosen for a playlist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub mode: Mode,
    /// Level the loudness: every track (or album) brought to one level, and the mix kept under -1 dBTP.
    pub level: bool,
    /// Keep songs whole: a transition overlaps only a song's own fade-out or final silence.
    pub whole: bool,
    /// Smooth's crossfade length chosen by the person, in seconds; None for automatic. (The Auto DJ tab will set it.)
    pub smooth: Option<f32>,
    /// DJ's largest change of a track's tempo to match the other's, in percent: beyond it (even with half or double
    /// time) the tracks are faded, not beatmatched.
    pub tempo: f32,
}

/// DJ's largest tempo change when none is chosen, and the choices offered.
pub const TEMPO_CHANGE: f32 = 6.0;
pub const TEMPO_CHANGES: [f32; 4] = [3.0, 6.0, 10.0, 16.0];

impl Default for Choice {
    fn default() -> Self {
        Choice { mode: Mode::Off, level: true, whole: false, smooth: None, tempo: TEMPO_CHANGE }
    }
}

/// What's chosen for each playlist, kept in a file of its own beside LimAmp's playlists, so that an older Limoniter
/// rewriting the settings can't lose it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub all: Vec<(ListRef, Choice)>,
    /// The track each playlist's mix is to start and end with, when the person has chosen. They're kept on lines of
    /// their own that start with `ends`, which an older Limoniter reading the file skips.
    pub ends: Vec<(ListRef, crate::autodj_pairs::Ends)>,
    /// The tracks kept in their places or together, and the shape of the set, on `pin`, `group`, `third` and `shape` lines.
    pub wishes: Vec<(ListRef, crate::autodj_rules::Wishes)>,
}

impl Choices {
    pub fn of(&self, list: &ListRef) -> Choice {
        self.all.iter().find(|(l, _)| l == list).map(|(_, c)| *c).unwrap_or_default()
    }

    pub fn set(&mut self, list: &ListRef, choice: Choice) {
        self.all.retain(|(l, _)| l != list);
        if choice != Choice::default() {
            self.all.push((list.clone(), choice));
        }
    }

    /// A playlist renamed: its choice goes with it.
    pub fn renamed(&mut self, old: &ListRef, new: &ListRef) {
        for (l, _) in self.all.iter_mut().filter(|(l, _)| l == old) {
            *l = new.clone();
        }
        for (l, _) in self.ends.iter_mut().filter(|(l, _)| l == old) {
            *l = new.clone();
        }
        for (l, _) in self.wishes.iter_mut().filter(|(l, _)| l == old) {
            *l = new.clone();
        }
    }

    pub fn forget(&mut self, list: &ListRef) {
        self.all.retain(|(l, _)| l != list);
        self.ends.retain(|(l, _)| l != list);
        self.wishes.retain(|(l, _)| l != list);
    }

    /// The tracks the playlist's mix starts and ends with (neither, if none were chosen).
    pub fn ends_of(&self, list: &ListRef) -> crate::autodj_pairs::Ends {
        self.ends.iter().find(|(l, _)| l == list).map(|(_, e)| e.clone()).unwrap_or_default()
    }

    pub fn wishes_of(&self, list: &ListRef) -> crate::autodj_rules::Wishes {
        self.wishes.iter().find(|(l, _)| l == list).map(|(_, w)| w.clone()).unwrap_or_default()
    }

    pub fn set_wishes(&mut self, list: &ListRef, wishes: crate::autodj_rules::Wishes) {
        self.wishes.retain(|(l, _)| l != list);
        if !wishes.is_empty() {
            self.wishes.push((list.clone(), wishes));
        }
    }

    pub fn set_ends(&mut self, list: &ListRef, ends: crate::autodj_pairs::Ends) {
        self.ends.retain(|(l, _)| l != list);
        if !ends.is_empty() {
            self.ends.push((list.clone(), ends));
        }
    }

    /// A line for each playlist: `own` or `audioscape`, its name, the mode, the two ticks and Smooth's length,
    /// between tabs.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (list, c) in &self.all {
            let (kind, name) = match list {
                ListRef::Own(n) => ("own", n),
                ListRef::Audioscape(n) => ("audioscape", n),
            };
            let yes = |b: bool| if b { "yes" } else { "no" };
            let smooth = c.smooth.map_or("auto".to_string(), |s| format!("{s:.1}"));
            out.push_str(&format!("{kind}\t{}\t{}\t{}\t{}\t{smooth}\t{:.1}\n", name.replace(['\t', '\n', '\r'], " "), c.mode.word(), yes(c.level), yes(c.whole), c.tempo));
        }
        // A line for each playlist with a start or an end track: `ends`, `own` or `audioscape`, its name, the start
        // and the end (empty if none).
        for (list, e) in &self.ends {
            let (kind, name) = match list {
                ListRef::Own(n) => ("own", n),
                ListRef::Audioscape(n) => ("audioscape", n),
            };
            let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            out.push_str(&format!("ends\t{kind}\t{}\t{}\t{}\n", clean(name), clean(e.start.as_deref().unwrap_or("")), clean(e.end.as_deref().unwrap_or(""))));
        }
        // Tracks kept in their places (`pin`, with the place), tracks kept together (`group`, with the files in
        // order) and the shape of the set (`shape`): all lines an older reader skips.
        for (list, w) in &self.wishes {
            let (kind, name) = match list {
                ListRef::Own(n) => ("own", n),
                ListRef::Audioscape(n) => ("audioscape", n),
            };
            let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            for (file, place) in &w.pins {
                out.push_str(&format!("pin\t{kind}\t{}\t{place}\t{}\n", clean(name), clean(file)));
            }
            for g in &w.groups {
                let files: Vec<String> = g.iter().map(|f| clean(f)).collect();
                out.push_str(&format!("group\t{kind}\t{}\t{}\n", clean(name), files.join("\t")));
            }
            for (file, third) in &w.thirds {
                out.push_str(&format!("third\t{kind}\t{}\t{third}\t{}\n", clean(name), clean(file)));
            }
            if w.shape != crate::autodj_rules::Shape::Steady {
                out.push_str(&format!("shape\t{kind}\t{}\t{}\n", clean(name), w.shape.word()));
            }
        }
        out
    }

    pub fn from_text(text: &str) -> Choices {
        let mut all = Vec::new();
        let mut ends = Vec::new();
        let mut wishes: Vec<(ListRef, crate::autodj_rules::Wishes)> = Vec::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 3 {
                continue;
            }
            if matches!(parts[0], "pin" | "group" | "shape" | "third") && parts.len() >= 4 {
                let list = match parts[1] {
                    "own" => ListRef::Own(parts[2].to_string()),
                    "audioscape" => ListRef::Audioscape(parts[2].to_string()),
                    _ => continue,
                };
                let at = match wishes.iter().position(|(l, _)| *l == list) {
                    Some(i) => i,
                    None => {
                        wishes.push((list, crate::autodj_rules::Wishes::default()));
                        wishes.len() - 1
                    }
                };
                let w = &mut wishes[at].1;
                match parts[0] {
                    "pin" => {
                        if let (Ok(place), Some(file)) = (parts[3].parse::<usize>(), parts.get(4).filter(|f| !f.is_empty())) {
                            w.pins.push(((*file).to_string(), place));
                        }
                    }
                    "third" => {
                        if let (Ok(third), Some(file)) = (parts[3].parse::<u8>(), parts.get(4).filter(|f| !f.is_empty()))
                            && third < 3
                        {
                            w.thirds.push(((*file).to_string(), third));
                        }
                    }
                    "group" => {
                        let files: Vec<String> = parts[3..].iter().filter(|f| !f.is_empty()).map(|f| (*f).to_string()).collect();
                        if files.len() >= 2 {
                            w.groups.push(files);
                        }
                    }
                    _ => w.shape = crate::autodj_rules::Shape::from_word(parts[3]).unwrap_or_default(),
                }
                continue;
            }
            if parts[0] == "ends" {
                let list = match parts[1] {
                    "own" => ListRef::Own(parts[2].to_string()),
                    "audioscape" => ListRef::Audioscape(parts[2].to_string()),
                    _ => continue,
                };
                let file = |i: usize| parts.get(i).filter(|f| !f.is_empty()).map(|f| (*f).to_string());
                let found = crate::autodj_pairs::Ends { start: file(3), end: file(4) };
                // A start that is also the end is nonsense (a file edited by hand): the end is dropped.
                let found = crate::autodj_pairs::Ends { end: found.end.filter(|e| Some(e) != found.start.as_ref()), ..found };
                if !found.is_empty() {
                    ends.push((list, found));
                }
                continue;
            }
            let list = match parts[0] {
                "own" => ListRef::Own(parts[1].to_string()),
                "audioscape" => ListRef::Audioscape(parts[1].to_string()),
                _ => continue,
            };
            let Some(mode) = Mode::from_word(parts[2]) else { continue };
            let defaults = Choice::default();
            let tick = |i: usize, d: bool| parts.get(i).map_or(d, |v| *v == "yes");
            let smooth = parts.get(5).and_then(|v| v.parse::<f32>().ok()).filter(|s| s.is_finite() && *s > 0.0);
            let tempo = parts.get(6).and_then(|v| v.parse::<f32>().ok()).filter(|t| t.is_finite() && *t >= 0.0 && *t <= 50.0).unwrap_or(defaults.tempo);
            all.push((list, Choice { mode, level: tick(3, defaults.level), whole: tick(4, defaults.whole), smooth, tempo }));
        }
        wishes.retain(|(_, w)| !w.is_empty());
        Choices { all, ends, wishes }
    }
}

/// Where the choices are kept: beside LimAmp's playlists. Never in tests.
pub fn choices_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("limamp-autodj.txt"))
}

/// What sort of transition a plan is, for the person to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Both tracks faded against each other, at equal power.
    Crossfade,
    /// The next starts as this one's sound dies away, this one left as it is.
    Overlap,
    /// The next starts the moment this one ends.
    Gapless,
}

impl Kind {
    /// The word the by-hand part of a data file keeps it by.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Crossfade => "crossfade",
            Kind::Overlap => "overlap",
            Kind::Gapless => "gapless",
        }
    }

    pub fn from_word(word: &str) -> Option<Kind> {
        [Kind::Crossfade, Kind::Overlap, Kind::Gapless].into_iter().find(|k| k.word() == word)
    }

    /// Its name, for the person to see.
    pub fn label(self) -> String {
        match self {
            Kind::Crossfade => crate::i18n::tr("Crossfade").to_string(),
            Kind::Overlap => crate::i18n::tr("Overlap").to_string(),
            Kind::Gapless => crate::i18n::tr("Gapless").to_string(),
        }
    }

    /// Said after the song's name in the scrolling title while the transition is coming.
    pub fn coming(self, seconds: f64) -> String {
        let n = seconds.max(0.0).ceil() as u64;
        match self {
            Kind::Crossfade => crate::i18n::tf!("Auto DJ: crossfade in {n} s"),
            Kind::Overlap => crate::i18n::tf!("Auto DJ: the next comes in as this one dies away in {n} s"),
            Kind::Gapless => crate::i18n::tf!("Auto DJ: straight into the next in {n} s"),
        }
    }
}

/// How one track goes into the next. Times in the outgoing track are seconds from its start; so are times in the
/// incoming one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub kind: Kind,
    /// Where in the outgoing track the incoming one starts.
    pub mix_at: f64,
    /// Where the outgoing track stops being heard.
    pub out_end: f64,
    /// The outgoing track fades out between `mix_at` and `out_end`; when false it's left as it is (a natural ending).
    pub fade_out: bool,
    /// Where the incoming track starts (its dead air trimmed).
    pub in_start: f64,
    /// How long the incoming track fades in for: 0 starts it at its full level.
    pub fade_in: f64,
    /// How sure the analysis behind it is.
    pub confidence: u8,
    /// Beatmatched: the incoming track is played at a speed that keeps its beats on the outgoing track's.
    pub beat: Option<Beat>,
    /// Why the chooser (Club) made it what it is, when it did.
    pub why: Option<Why>,
}

/// How a beatmatched transition is lined up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    /// How fast the incoming track plays when the transition starts (1.03 is 3% faster than its own tempo).
    pub speed: f64,
    /// Its beats are counted at this multiple to meet the other's: 1 as they are, 2 for double time (each beat is
    /// two), 0.5 for half time (every second beat).
    pub factor: f64,
    /// Lined up by bars; when false, by beats alone.
    pub bars: bool,
}

impl Plan {
    /// The outgoing track's gain at a time in it: the cosine half of an equal-power fade, or one when it isn't faded.
    pub fn out_gain(&self, at: f64) -> f32 {
        if !self.fade_out || self.out_end <= self.mix_at {
            return if at < self.out_end || !self.fade_out { 1.0 } else { 0.0 };
        }
        let p = ((at - self.mix_at) / (self.out_end - self.mix_at)).clamp(0.0, 1.0);
        (p * std::f64::consts::FRAC_PI_2).cos() as f32
    }

    /// The incoming track's gain, `into` seconds after it started: the sine half of an equal-power fade.
    pub fn in_gain(&self, into: f64) -> f32 {
        if self.fade_in <= 0.0 {
            return 1.0;
        }
        let q = (into / self.fade_in).clamp(0.0, 1.0);
        (q * std::f64::consts::FRAC_PI_2).sin() as f32
    }

    /// The same plan begun late (the analysis came in after its time, or the person sought past it): it starts now,
    /// still ending where it would, and taking at least a moment.
    pub fn from(mut self, now: f64) -> Plan {
        if now > self.mix_at + LATE {
            // Too late to land on the beat: it's a plain fade now.
            self.beat = None;
        }
        if now > self.mix_at {
            let length = self.out_end - self.mix_at;
            self.mix_at = now;
            self.out_end = self.out_end.max(now + length.min(0.5));
            if self.fade_in > 0.0 {
                self.fade_in = self.out_end - self.mix_at;
            }
        }
        self
    }
}

/// What's known of a track for planning.
#[derive(Clone, Copy, Debug, Default)]
pub struct Track<'a> {
    pub analysis: Option<&'a Analysis>,
    /// How long it plays, when the player knows.
    pub seconds: Option<f64>,
}

impl Track<'_> {
    fn length(&self) -> Option<f64> {
        self.analysis.map(|a| a.silence.length).filter(|l| *l > 0.0).or(self.seconds).filter(|l| *l > 0.0)
    }
}

/// The plan for going from `out` into `inc`, or None when there's nothing to plan by (the outgoing track's length
/// isn't known: it then runs to its end and the next follows straight on). What the person has set by hand for the
/// outgoing track is used in place of Auto DJ's own choice.
pub fn plan(choice: &Choice, out: Track, inc: Track, same_album: bool) -> Option<Plan> {
    plan_at_speed(choice, out, inc, same_album, 1.0)
}

/// The same, with the outgoing track playing at `out_speed` times its own tempo when the transition comes (it is
/// still easing back to its own after a beatmatch of its own; DJ matches the next track to what is heard).
pub fn plan_at_speed(choice: &Choice, out: Track, inc: Track, same_album: bool, out_speed: f64) -> Option<Plan> {
    let own = if matches!(choice.mode, Mode::Dj | Mode::Club | Mode::Crazy) {
        // DJ is Smooth wherever it isn't sure of the beats: the same fade, timed the same. Club tries its chooser
        // first, then DJ's blend, then the fade.
        let smooth = automatic(&Choice { mode: Mode::Smooth, ..*choice }, out, inc, same_album)?;
        match (out.analysis, inc.analysis) {
            (Some(a), Some(b)) => {
                let end = out.length()?;
                // A song that ends naturally is mixed out before its last sound rings away (unless songs are kept
                // whole); where it can't be beatmatched, it's left to end by itself as Smooth leaves it.
                let base = before_natural_end(choice, smooth, a, end).unwrap_or(smooth);
                let mut tried = None;
                if choice.mode == Mode::Club {
                    let chosen = crate::autodj_choose::choose(choice, base, a, b, end, out_speed);
                    if chosen.plan.is_some() {
                        return finish(chosen.plan, out, end);
                    }
                    tried = Some(chosen);
                }
                // What Club tried and why it didn't play any of it goes with the fall back.
                let why = |pick| tried.and_then(|t| t.turned_down).map(|w| Why { pick, bars: 0, ..w });
                let blend = match beatmatch(choice, base, a, b, end, out_speed) {
                    Some(p) => Plan { why: why(Pick::Dj), ..p },
                    None => Plan { why: why(Pick::Fade), ..smooth },
                };
                // Crazy now and then swaps the blend for a trick on a beat of the track going out.
                crate::autodj_fx::crazy_plan(choice, blend, a, b).unwrap_or(blend)
            }
            _ => smooth,
        }
    } else {
        automatic(choice, out, inc, same_album)?
    };
    finish(Some(own), out, 0.0)
}

/// A plan with what the person has set by hand for the outgoing track laid over it.
fn finish(own: Option<Plan>, out: Track, end: f64) -> Option<Plan> {
    let own = own?;
    match out.analysis.and_then(|a| a.transition_by_hand()) {
        Some(hand) => Some(by_hand(own, hand, if end > 0.0 { end } else { out.length()? })),
        None => Some(own),
    }
}

/// The longest a track is played at a changed tempo to match another, as the share of a change that's allowed.
/// A beatmatched blend is this many beats long, nearest to eight seconds: longer ones for fast tracks, and what the
/// song's own fade-out leaves when it keeps songs whole.
const BLEND_BEATS: [f64; 3] = [8.0, 16.0, 32.0];
const BLEND_SECONDS: f64 = 8.0;
/// The incoming track's first bar (or beat) is looked for no later than this far into it.
const MOST_INTRO: f64 = 60.0;

/// Why DJ's beatmatch isn't used for a transition: what stopped it, for the Auto DJ tab to say (the plan falls back to
/// Smooth's fade, with nothing else said).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoBeat {
    /// The song going out ends by itself (or isn't faded), so there is nothing to blend over.
    Ending,
    /// No beats were found in the song going out, the one coming in, or both.
    NoBeats { out: bool, inc: bool },
    /// The beats found aren't sure enough (the surenesses of the ones that aren't, in percent).
    Unsure { out: Option<u8>, inc: Option<u8> },
    /// The tempos (as heard going out, and the incoming song's own) are further apart than the largest change allows,
    /// even at half or double time.
    Tempo { out_bpm: f64, in_bpm: f64, most: f32 },
    /// No bar of the song going out leaves room for the blend (or Keep songs whole forbids it).
    NoRoom,
    /// The first bar of the incoming song, from where its sound starts, couldn't be found soon enough.
    NoIntro,
}

/// A beatmatched transition from `out` into `inc`, on a bar of the outgoing track's own, if both tracks' beats are
/// sure and one's tempo can be brought to the other's within the largest change (taking half or double time if that
/// does it); None leaves Smooth's fade (`smooth`) to be used.
fn beatmatch(choice: &Choice, smooth: Plan, out: &Analysis, inc: &Analysis, end: f64, out_speed: f64) -> Option<Plan> {
    try_beatmatch(choice, smooth, out, inc, end, out_speed).ok()
}

/// The reason a beatmatch isn't made for a transition from `out` into `inc` in `choice`'s mode, or None when it is
/// (or when there is nothing to say it by: a track not analysed yet, or one whose length isn't known). It is the same
/// work `plan_at_speed` does, asked what stopped it.
pub fn beatmatch_reason(choice: &Choice, out: Track, inc: Track, same_album: bool, out_speed: f64) -> Option<NoBeat> {
    let (a, b) = (out.analysis?, inc.analysis?);
    let end = out.length()?;
    let smooth = automatic(&Choice { mode: Mode::Smooth, ..*choice }, out, inc, same_album)?;
    // The same base as `plan_at_speed`: a song that dies away is tried before its natural end.
    let base = before_natural_end(choice, smooth, a, end).unwrap_or(smooth);
    try_beatmatch(choice, base, a, b, end, out_speed).err()
}

fn try_beatmatch(choice: &Choice, smooth: Plan, out: &Analysis, inc: &Analysis, end: f64, out_speed: f64) -> Result<Plan, NoBeat> {
    use crate::autodj_beats::{Grid, SURE as BEATS_SURE};
    if smooth.kind != Kind::Crossfade || !smooth.fade_out {
        return Err(NoBeat::Ending);
    }
    let (go, gi) = (Grid::of(out), Grid::of(inc));
    let (Some(go), Some(gi)) = (go, gi) else {
        return Err(NoBeat::NoBeats { out: Grid::of(out).is_none(), inc: Grid::of(inc).is_none() });
    };
    if go.confidence < BEATS_SURE || gi.confidence < BEATS_SURE {
        return Err(NoBeat::Unsure { out: (go.confidence < BEATS_SURE).then_some(go.confidence), inc: (gi.confidence < BEATS_SURE).then_some(gi.confidence) });
    }
    if !(out_speed.is_finite() && out_speed > 0.0) {
        return Err(NoBeat::NoRoom);
    }
    let most = f64::from(choice.tempo.max(0.0)) / 100.0;
    let available = if choice.whole { smooth.out_end - smooth.mix_at } else { f64::INFINITY };
    // How long the blend is, in the outgoing track's own seconds: the nearest to eight heard seconds that fits.
    let period = 60.0 / go.bpm_at((smooth.out_end - BLEND_SECONDS).max(0.0)).max(1.0);
    let wanted = BLEND_SECONDS * out_speed;
    let blend = BLEND_BEATS.iter().map(|n| n * period).filter(|l| *l <= available + 1e-6 && *l <= end / 2.0).min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs())).ok_or(NoBeat::NoRoom)?;
    // It ends where Smooth's would, and starts on the last bar (or beat) that leaves room for it.
    let mix_at = go.last_start_to(smooth.out_end - blend).ok_or(NoBeat::NoRoom)?;
    if !go.covers(mix_at) || (choice.whole && mix_at < smooth.mix_at - 1e-6) {
        return Err(NoBeat::NoRoom);
    }
    let out_end = mix_at + blend;
    // The incoming track's own start: its first bar from where its sound starts, read at the multiple of its tempo
    // that comes nearest to the outgoing tempo.
    let sound_start = Some(inc.sound_start()).filter(|s| s.confidence >= crate::autodj::SURE).map_or(0.0, |s| (s.value - 0.05).max(0.0));
    let heard_bpm = go.bpm_at(mix_at) * out_speed;
    let mut best: Option<(f64, f64)> = None;
    for factor in [1.0, 2.0, 0.5] {
        let bpm = gi.bpm_at(gi.first_start_from(sound_start).ok_or(NoBeat::NoIntro)?) * factor;
        let speed = heard_bpm / bpm;
        if speed.is_finite() && (speed - 1.0).abs() <= most + 1e-9 && best.is_none_or(|(_, s)| (speed - 1.0).abs() < (s - 1.0).abs() - 1e-9) {
            best = Some((factor, speed));
        }
    }
    let Some((factor, speed)) = best else {
        let own = gi.bpm_at(gi.first_start_from(sound_start).ok_or(NoBeat::NoIntro)?);
        return Err(NoBeat::Tempo { out_bpm: heard_bpm, in_bpm: own, most: choice.tempo });
    };
    let in_start = gi.scaled(factor).first_start_from(sound_start).filter(|t| *t <= MOST_INTRO).ok_or(NoBeat::NoIntro)?;
    let bars = !go.bars.is_empty() && !gi.bars.is_empty();
    // The incoming track's fade-in is in heard seconds.
    Ok(Plan { kind: Kind::Crossfade, mix_at, out_end, fade_out: true, in_start, fade_in: blend / out_speed, confidence: go.confidence.min(gi.confidence), beat: Some(Beat { speed, factor, bars }), why: None })
}

/// What DJ, Club and Crazy beatmatch against for a song that ends naturally (its last sound ringing away, or a
/// final silence), as a DJ mixes out before the very end: a fade that ends where the decay begins (or the sound ends).
/// None when songs are kept whole, the ending isn't a sure natural one, or there's no room.
fn before_natural_end(choice: &Choice, smooth: Plan, a: &Analysis, end: f64) -> Option<Plan> {
    if choice.whole || smooth.kind == Kind::Crossfade || a.silence.made {
        return None;
    }
    let (kind, at) = a.ending();
    if at.confidence < SURE || !kind.natural() {
        return None;
    }
    let sound_end = a.sound_end();
    let last = if sound_end.confidence >= SURE { sound_end.value.min(end) } else { end };
    let stop = if kind == Ending::Decay { at.value.min(last) } else { last };
    (stop > 2.0 * SMOOTH).then_some(Plan { kind: Kind::Crossfade, mix_at: stop - SMOOTH, out_end: stop, fade_out: true, in_start: smooth.in_start, fade_in: SMOOTH, confidence: at.confidence, beat: None, why: None })
}

/// Auto DJ's own plan, moved to what the person set: the kind and length, and where it starts if they said. The end
/// of the outgoing sound (and the incoming track's trimmed start) stay as Auto DJ found them.
fn by_hand(own: Plan, hand: Hand, end: f64) -> Plan {
    let most = end.max(0.0);
    let length = hand.length.clamp(0.0, most);
    let last = own.out_end.clamp(0.0, most);
    match hand.kind {
        Kind::Gapless => {
            let at = hand.at.map_or(last, |a| a.clamp(0.0, most));
            Plan { kind: Kind::Gapless, mix_at: at, out_end: at, fade_out: false, fade_in: 0.0, confidence: 100, beat: None, why: None, ..own }
        }
        Kind::Overlap => {
            // The next comes in while this one is left as it is, until the end of its sound.
            let from = hand.at.unwrap_or(last - length).clamp(0.0, last);
            Plan { kind: Kind::Overlap, mix_at: from, out_end: last, fade_out: false, fade_in: 0.0, confidence: 100, beat: None, why: None, ..own }
        }
        Kind::Crossfade => {
            let from = hand.at.unwrap_or(last - length).clamp(0.0, most);
            let to = (from + length).min(most).max(from);
            Plan { kind: Kind::Crossfade, mix_at: from, out_end: to, fade_out: true, fade_in: to - from, confidence: 100, beat: None, why: None, ..own }
        }
    }
}

fn automatic(choice: &Choice, out: Track, inc: Track, same_album: bool) -> Option<Plan> {
    let end = out.length()?;
    let gapless = |at: f64, confidence: u8| Plan { kind: Kind::Gapless, mix_at: at, out_end: at, fade_out: false, in_start: 0.0, fade_in: 0.0, confidence, beat: None, why: None };
    // The incoming track's dead air, trimmed in Radio and Smooth when the analysis is sure of it.
    let in_start = match (choice.mode, inc.analysis) {
        (Mode::Radio | Mode::Smooth, Some(b)) if b.sound_start().confidence >= SURE => (b.sound_start().value - 0.02).max(0.0),
        _ => 0.0,
    };
    let crossfade = |from: f64, to: f64, confidence: u8| {
        let from = from.clamp(0.0, to);
        Plan { kind: Kind::Crossfade, mix_at: from, out_end: to, fade_out: true, in_start, fade_in: to - from, confidence, beat: None, why: None }
    };
    let Some(a) = out.analysis else {
        // Nothing known yet: a plain short crossfade, or straight on when nothing may be cut.
        return Some(if choice.mode == Mode::Album || choice.whole { gapless(end, 0) } else { crossfade(end - PLAIN.min(end / 2.0), end, 0) });
    };
    let sound_end = a.sound_end();
    let sound_end_sure = sound_end.confidence >= SURE;
    let last = if sound_end_sure { sound_end.value.min(end) } else { end };
    let (kind, at) = a.ending();
    let ending_sure = at.confidence >= SURE;
    let made = a.silence.made;
    let natural = ending_sure && kind.natural() && !made;
    let fade_out_known = ending_sure && kind == Ending::FadeOut;
    if choice.mode == Mode::Album {
        // No overlap and no trimming, except a long silence after the last track of an album.
        let at = if !same_album && sound_end_sure && end - last > ALBUM_GAP { last + ALBUM_GAP } else { end };
        return Some(gapless(at, sound_end.confidence));
    }
    // The earliest a transition may start with Keep songs whole on: the song's own fade-out, or its final silence,
    // or (knowing neither) its very end.
    let earliest = if !choice.whole {
        0.0
    } else if fade_out_known {
        at.value
    } else if sound_end_sure {
        last
    } else {
        end
    };
    let mut p = if natural {
        // A natural ending is never cut: the next track starts as the sound dies away, this one left as it is.
        let dying = if kind == Ending::Decay { (last - at.value).max(0.0) } else { 0.0 };
        // (With Keep songs whole, only once it has died away: a decay isn't a fade-out.)
        let overlap = match choice.mode {
            _ if choice.whole => 0.0,
            Mode::Smooth => dying.min(SMOOTH),
            _ => dying.min(RADIO_OVERLAP),
        };
        let mix_at = (last - overlap).max(earliest.min(last));
        Plan { kind: if overlap > 0.0 { Kind::Overlap } else { Kind::Gapless }, mix_at, out_end: last, fade_out: false, in_start, fade_in: 0.0, confidence: at.confidence.min(sound_end.confidence), beat: None, why: None }
    } else if !ending_sure {
        // Not sure how it ends: a clean fade of a set length into the end of its sound.
        let length = if choice.mode == Mode::Smooth { f64::from(choice.smooth.unwrap_or(SMOOTH as f32)) } else { RADIO_OVERLAP };
        crossfade(last - length, last, at.confidence)
    } else {
        match (choice.mode, kind) {
            (Mode::Smooth, Ending::FadeOut) => {
                // Timed to the track's own fade-out: starting where it starts, ending where its sound does.
                let length = choice.smooth.map_or_else(|| (last - at.value).clamp(SMOOTH_SHORTEST, SMOOTH_LONGEST), f64::from);
                crossfade((last - length).max(at.value.min(last - SMOOTH_SHORTEST)), last, at.confidence)
            }
            (Mode::Smooth, _) => crossfade(last - f64::from(choice.smooth.unwrap_or(SMOOTH as f32)), last, at.confidence),
            // Radio: a short overlap at the end of the sound, its dead air gone.
            _ => crossfade(last - RADIO_OVERLAP, last, at.confidence),
        }
    };
    if p.mix_at < earliest {
        // Keep songs whole: the transition waits for the fade-out or the final silence, and doesn't fade what's left
        // of a song that has none.
        let to = p.out_end.max(earliest);
        p.mix_at = earliest;
        p.out_end = to;
        if earliest >= last {
            p = Plan { mix_at: earliest, out_end: earliest, fade_out: false, fade_in: 0.0, kind: Kind::Gapless, beat: None, ..p };
        } else {
            p.fade_in = if p.fade_out { p.out_end - p.mix_at } else { 0.0 };
        }
    }
    // A very short track gives at most half of itself to a crossfade.
    if p.fade_out && p.out_end - p.mix_at > end / 2.0 {
        p.mix_at = p.out_end - end / 2.0;
        p.fade_in = p.out_end - p.mix_at;
    }
    Some(p)
}

/// How much a track is turned up or down (dB) with Level the loudness on: to the target from its own loudness, or
/// from its album's in Album mode, plus the person's own change. Off, or with nothing known, it's left as it is.
pub fn gain_db(choice: &Choice, own: Option<&Analysis>, album: Option<f64>) -> f64 {
    let Some(a) = own else { return 0.0 };
    if !choice.level || choice.mode == Mode::Off {
        return a.gain_by_hand();
    }
    let measured = (a.loudness.integrated.confidence > 0).then_some(a.loudness.integrated.value);
    let from = if choice.mode == Mode::Album { album.or(measured) } else { measured };
    from.map_or(0.0, |l| (TARGET_LUFS - l).clamp(MOST_DOWN, MOST_UP)) + a.gain_by_hand()
}

/// An album's loudness from its tracks' (each weighed by how much of it the gates let through), as one track's would
/// be: so a quiet song on it stays quieter than a loud one.
pub fn album_loudness(tracks: &[&Analysis]) -> Option<f64> {
    let (mut energy, mut weight) = (0.0, 0.0);
    for t in tracks.iter().filter(|t| t.loudness.integrated.confidence > 0 && t.loudness.blocks > 0) {
        let w = t.loudness.blocks as f64;
        energy += w * 10f64.powf(t.loudness.integrated.value / 10.0);
        weight += w;
    }
    (weight > 0.0).then(|| 10.0 * (energy / weight).log10())
}

/// A gain in dB as a multiplier.
pub fn linear(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autodj_store::{Loudness, Shape, Silence, Sure};

    /// A track of `length` seconds whose sound ends at `sound_end`, ending as `kind` from `at`.
    fn made(length: f64, sound_end: f64, kind: Ending, at: f64, sure: u8) -> Analysis {
        Analysis {
            file: "/music/one/a.flac".into(),
            loudness: Loudness { version: 1, integrated: Sure::new(-12.0, 95), blocks: 1000, true_peak: Sure::new(-0.5, 95) },
            silence: Silence { version: 1, length, made: false, start: Sure::new(0.8, 90), end: Sure::new(sound_end, 90) },
            shape: Shape { version: 1, fade_in: Sure::new(0.0, 85), ending: kind, ending_at: Sure::new(at, sure) },
            ..Analysis::default()
        }
    }

    fn choice(mode: Mode) -> Choice {
        Choice { mode, ..Choice::default() }
    }

    fn known(a: &Analysis) -> Track<'_> {
        Track { analysis: Some(a), seconds: None }
    }

    #[test]
    fn radio_trims_the_dead_air_and_overlaps_briefly() {
        let (a, b) = (made(200.0, 196.0, Ending::FadeOut, 185.0, 85), made(180.0, 178.0, Ending::FadeOut, 170.0, 85));
        let p = plan(&choice(Mode::Radio), known(&a), known(&b), true).unwrap();
        assert_eq!(p.kind, Kind::Crossfade);
        assert!((p.out_end - 196.0).abs() < 1e-9, "the four seconds of dead air are gone: {p:?}");
        let overlap = p.out_end - p.mix_at;
        assert!((1.0..=2.0).contains(&overlap), "{overlap}");
        assert!((p.in_start - 0.78).abs() < 1e-9 && p.fade_in == overlap, "the next starts at its sound, faded at equal power: {p:?}");
    }

    #[test]
    fn smooth_starts_its_crossfade_where_the_fade_out_starts() {
        let (a, b) = (made(200.0, 198.0, Ending::FadeOut, 190.0, 85), made(180.0, 178.0, Ending::Abrupt, 178.0, 85));
        let p = plan(&choice(Mode::Smooth), known(&a), known(&b), true).unwrap();
        assert!((p.mix_at - 190.0).abs() < 1e-9 && (p.out_end - 198.0).abs() < 1e-9, "{p:?}");
        assert!(p.fade_out && (p.fade_in - 8.0).abs() < 1e-9);
        // A very long fade-out is joined part way, for a crossfade of a sensible length.
        let long = made(300.0, 298.0, Ending::FadeOut, 260.0, 85);
        let p = plan(&choice(Mode::Smooth), known(&long), known(&b), true).unwrap();
        assert!((p.out_end - p.mix_at - SMOOTH_LONGEST).abs() < 1e-9 && p.mix_at >= 260.0, "{p:?}");
        // The person's own length is kept.
        let p = plan(&Choice { smooth: Some(4.0), ..choice(Mode::Smooth) }, known(&a), known(&b), true).unwrap();
        assert!((p.out_end - p.mix_at - 4.0).abs() < 1e-6);
    }

    #[test]
    fn album_is_gapless_and_keeps_its_gaps_but_not_long_dead_air_between_albums() {
        let a = made(200.0, 194.0, Ending::FadeOut, 185.0, 85);
        let b = made(180.0, 178.0, Ending::Abrupt, 178.0, 85);
        let p = plan(&choice(Mode::Album), known(&a), known(&b), true).unwrap();
        assert_eq!((p.kind, p.mix_at, p.out_end, p.in_start, p.fade_out), (Kind::Gapless, 200.0, 200.0, 0.0, false), "nothing trimmed, nothing overlapped");
        let p = plan(&choice(Mode::Album), known(&a), known(&b), false).unwrap();
        assert!((p.mix_at - 197.0).abs() < 1e-9, "after the last track of an album, three seconds of the six are kept: {p:?}");
        // Album needs nothing measured.
        let p = plan(&choice(Mode::Album), Track { analysis: None, seconds: Some(100.0) }, Track::default(), true).unwrap();
        assert_eq!((p.kind, p.mix_at), (Kind::Gapless, 100.0));
    }

    #[test]
    fn a_natural_ending_is_never_cut_in_any_mode() {
        for ending in [Ending::Decay, Ending::Silence] {
            let a = made(200.0, 197.0, ending, 194.0, 85);
            let b = made(180.0, 178.0, Ending::FadeOut, 170.0, 85);
            for mode in [Mode::Radio, Mode::Smooth, Mode::Album] {
                for whole in [false, true] {
                    let p = plan(&Choice { whole, ..choice(mode) }, known(&a), known(&b), true).unwrap();
                    assert!(!p.fade_out, "{ending:?} {mode:?}: the outgoing track isn't faded: {p:?}");
                    assert!(p.out_end >= 197.0 - 1e-9, "{ending:?} {mode:?}: all its sound is heard: {p:?}");
                    if mode != Mode::Album && ending == Ending::Decay && !whole {
                        assert!(p.mix_at >= 194.0 && p.mix_at < 197.0, "the next comes in as it dies away: {p:?}");
                    }
                    if mode != Mode::Album && whole {
                        assert_eq!((p.kind, p.mix_at), (Kind::Gapless, 197.0), "with Keep songs whole, once it has: {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn low_confidence_gives_a_clean_fade() {
        let a = made(200.0, 196.0, Ending::Decay, 150.0, 30);
        let b = made(180.0, 178.0, Ending::FadeOut, 170.0, 85);
        let p = plan(&choice(Mode::Smooth), known(&a), known(&b), true).unwrap();
        assert_eq!(p.kind, Kind::Crossfade);
        assert!(p.fade_out && (p.out_end - 196.0).abs() < 1e-9 && (p.out_end - p.mix_at - SMOOTH).abs() < 1e-9, "{p:?}");
        let p = plan(&choice(Mode::Radio), known(&a), known(&b), true).unwrap();
        assert!((p.out_end - p.mix_at - RADIO_OVERLAP).abs() < 1e-9);
    }

    #[test]
    fn with_nothing_known_it_is_a_plain_short_crossfade_or_straight_on() {
        let a = Track { analysis: None, seconds: Some(120.0) };
        let p = plan(&choice(Mode::Smooth), a, Track::default(), true).unwrap();
        assert_eq!((p.kind, p.mix_at, p.out_end, p.confidence), (Kind::Crossfade, 118.0, 120.0, 0));
        let p = plan(&Choice { whole: true, ..choice(Mode::Radio) }, a, Track::default(), true).unwrap();
        assert_eq!((p.kind, p.mix_at), (Kind::Gapless, 120.0));
        assert!(plan(&choice(Mode::Radio), Track::default(), Track::default(), true).is_none(), "with no length, nothing is planned");
    }

    #[test]
    fn keep_songs_whole_never_starts_before_the_fade_out_or_the_final_silence() {
        let b = made(180.0, 178.0, Ending::FadeOut, 170.0, 85);
        for kind in [Ending::FadeOut, Ending::Decay, Ending::Abrupt, Ending::Silence] {
            for sure in [20, 85] {
                for (length, sound_end, at) in [(200.0, 196.0, 186.0), (200.0, 200.0, 199.5), (60.0, 59.0, 50.0), (10.0, 9.0, 2.0)] {
                    let a = made(length, sound_end, kind, at, sure);
                    for mode in [Mode::Radio, Mode::Smooth, Mode::Album] {
                        for smooth in [None, Some(20.0)] {
                            let p = plan(&Choice { whole: true, smooth, ..choice(mode) }, known(&a), known(&b), true).unwrap();
                            let allowed = if kind == Ending::FadeOut && sure >= SURE { at } else { sound_end };
                            assert!(p.mix_at >= allowed - 1e-9, "{kind:?} sure {sure} {mode:?} {length}: {p:?}");
                            assert!(p.mix_at <= p.out_end && p.out_end <= length + 1e-9);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn crossfade_gains_keep_the_power_and_start_and_end_without_a_jump() {
        let p = Plan { kind: Kind::Crossfade, mix_at: 10.0, out_end: 16.0, fade_out: true, in_start: 0.0, fade_in: 6.0, confidence: 90, beat: None, why: None };
        assert_eq!((p.out_gain(9.0), p.out_gain(10.0), p.in_gain(0.0)), (1.0, 1.0, 0.0));
        assert!(p.out_gain(16.0).abs() < 1e-6 && (p.in_gain(6.0) - 1.0).abs() < 1e-6);
        for i in 0..=60 {
            let t = 10.0 + f64::from(i) / 10.0;
            let (o, n) = (p.out_gain(t), p.in_gain(t - 10.0));
            assert!((o * o + n * n - 1.0).abs() < 1e-5, "{t}");
        }
        // Begun late, it starts now and still takes a moment.
        let late = p.from(15.9);
        assert!(late.mix_at == 15.9 && late.out_end >= 16.0 && late.fade_in > 0.0);
    }

    #[test]
    fn levelling_brings_tracks_to_one_level_and_albums_as_albums() {
        let loud = made(200.0, 199.0, Ending::FadeOut, 190.0, 85);
        let mut quiet = loud.clone();
        quiet.loudness.integrated = Sure::new(-24.0, 95);
        let c = choice(Mode::Radio);
        assert!((gain_db(&c, Some(&loud), None) - (TARGET_LUFS + 12.0)).abs() < 1e-9);
        assert!((gain_db(&c, Some(&quiet), None) - (TARGET_LUFS + 24.0)).abs() < 1e-9);
        assert_eq!(gain_db(&Choice { level: false, ..c }, Some(&loud), None), 0.0);
        assert_eq!(gain_db(&c, None, None), 0.0, "nothing known: left as it is");
        // As an album, both get the same gain, so the quiet song stays quieter.
        let album = album_loudness(&[&loud, &quiet]).unwrap();
        assert!(album < -12.0 && album > -24.0);
        let a = choice(Mode::Album);
        assert_eq!(gain_db(&a, Some(&loud), Some(album)), gain_db(&a, Some(&quiet), Some(album)));
        // The person's own change is added.
        let mut louder = loud.clone();
        louder.by_hand.push("gain 2".into());
        assert!((gain_db(&c, Some(&louder), None) - gain_db(&c, Some(&loud), None) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn choices_are_kept_for_each_playlist() {
        let mut c = Choices::default();
        let (party, album) = (ListRef::Own("Party".into()), ListRef::Audioscape("Rain\tand wind".into()));
        c.set(&party, Choice { mode: Mode::Radio, level: true, whole: true, smooth: None, tempo: 6.0 });
        c.set(&album, Choice { mode: Mode::Album, level: false, whole: false, smooth: Some(8.0), tempo: 10.0 });
        let back = Choices::from_text(&c.to_text());
        assert_eq!(back.of(&party), c.of(&party));
        assert_eq!(back.of(&ListRef::Audioscape("Rain and wind".into())).smooth, Some(8.0));
        assert_eq!(back.of(&ListRef::Own("Other".into())), Choice::default(), "Off for a list never set");
        c.renamed(&party, &ListRef::Own("Dancing".into()));
        assert_eq!(c.of(&ListRef::Own("Dancing".into())).mode, Mode::Radio);
        c.set(&ListRef::Own("Dancing".into()), Choice::default());
        assert_eq!(c.all.len(), 1, "a list set back to Off is forgotten");
    }

    #[test]
    fn what_the_person_set_by_hand_takes_the_place_of_auto_djs_own_plan() {
        let b = made(180.0, 178.0, Ending::FadeOut, 170.0, 85);
        let mut a = made(200.0, 196.0, Ending::FadeOut, 185.0, 85);
        let own = plan(&choice(Mode::Smooth), known(&a), known(&b), true).unwrap();
        assert_eq!(own.kind, Kind::Crossfade);
        let mut with = |hand: Hand| {
            a.set_transition_by_hand(Some(hand));
            plan(&choice(Mode::Smooth), known(&a), known(&b), true).unwrap()
        };
        // A crossfade of a length ends where the sound does, or runs from where the person put it.
        let p = with(Hand { kind: Kind::Crossfade, length: 4.0, at: None });
        assert_eq!((p.kind, p.mix_at, p.out_end, p.fade_out, p.fade_in, p.confidence), (Kind::Crossfade, 192.0, 196.0, true, 4.0, 100));
        assert_eq!(p.in_start, own.in_start, "the next one's trimmed start is still Auto DJ's");
        let p = with(Hand { kind: Kind::Crossfade, length: 4.0, at: Some(150.0) });
        assert_eq!((p.mix_at, p.out_end), (150.0, 154.0));
        // An overlap leaves the one going out as it is, to the end of its sound.
        let p = with(Hand { kind: Kind::Overlap, length: 2.0, at: None });
        assert_eq!((p.kind, p.mix_at, p.out_end, p.fade_out, p.fade_in), (Kind::Overlap, 194.0, 196.0, false, 0.0));
        let p = with(Hand { kind: Kind::Overlap, length: 2.0, at: Some(170.0) });
        assert_eq!((p.mix_at, p.out_end), (170.0, 196.0));
        // Gapless goes on at the end of the sound, or where the person put it (cutting the song there).
        let p = with(Hand { kind: Kind::Gapless, length: 0.0, at: None });
        assert_eq!((p.kind, p.mix_at, p.out_end, p.fade_out), (Kind::Gapless, 196.0, 196.0, false));
        let p = with(Hand { kind: Kind::Gapless, length: 0.0, at: Some(120.0) });
        assert_eq!((p.mix_at, p.out_end), (120.0, 120.0));
        // Whatever it's set to stays inside the track.
        for hand in [Hand { kind: Kind::Crossfade, length: 500.0, at: None }, Hand { kind: Kind::Crossfade, length: 30.0, at: Some(1000.0) }, Hand { kind: Kind::Overlap, length: 9.0, at: Some(1000.0) }] {
            let p = with(hand);
            assert!(0.0 <= p.mix_at && p.mix_at <= p.out_end && p.out_end <= 200.0, "{hand:?}: {p:?}");
        }
        // And in every mode, and with Keep songs whole on, the person's word is used.
        for mode in [Mode::Radio, Mode::Smooth, Mode::Album] {
            a.set_transition_by_hand(Some(Hand { kind: Kind::Crossfade, length: 3.0, at: Some(100.0) }));
            let p = plan(&Choice { whole: true, ..choice(mode) }, known(&a), known(&b), true).unwrap();
            assert_eq!((p.kind, p.mix_at), (Kind::Crossfade, 100.0), "{mode:?}");
        }
        // Set back to automatic, it's Auto DJ's own again.
        a.set_transition_by_hand(None);
        assert_eq!(plan(&choice(Mode::Smooth), known(&a), known(&b), true).unwrap(), own);
    }

    /// A track with a steady beat grid from `first`, every `60 / bpm`, with bars where `bars` says (at `bar_confidence`).
    fn beaten(mut a: Analysis, bpm: f64, first: f64, confidence: u8, bars: bool) -> Analysis {
        let period = 60.0 / bpm;
        let beats: Vec<f64> = (0..).map(|i| first + i as f64 * period).take_while(|t| *t < a.silence.length - 1.0).collect();
        a.later.bars = crate::autodj_store::Times { version: 1, at: if bars { beats.iter().step_by(4).copied().collect() } else { Vec::new() }, confidence: if bars { 90 } else { 0 } };
        a.later.beats = crate::autodj_store::Times { version: 1, at: beats, confidence };
        a.later.rhythm.bpm = Sure::new(bpm, confidence);
        a
    }

    fn dj(tempo: f32) -> Choice {
        Choice { mode: Mode::Dj, tempo, ..Choice::default() }
    }

    #[test]
    fn dj_beatmatches_on_a_bar_where_both_tracks_beats_are_sure() {
        let a = beaten(made(200.0, 198.0, Ending::FadeOut, 190.0, 85), 124.0, 0.3, 90, true);
        let b = beaten(made(180.0, 178.0, Ending::Abrupt, 178.0, 85), 120.0, 0.52, 90, true);
        let p = plan(&dj(6.0), known(&a), known(&b), true).unwrap();
        let beat = p.beat.expect("both are sure: beatmatched");
        // 120 is brought up to 124, a speed-up of a third of a percent.
        assert!((beat.speed - 124.0 / 120.0).abs() < 1e-9 && beat.factor == 1.0 && beat.bars, "{beat:?}");
        // On one of the outgoing track's bars (every four beats of 60/124 from 0.3), the incoming from its first bar.
        let bar = 4.0 * 60.0 / 124.0;
        assert!(((p.mix_at - 0.3) / bar - ((p.mix_at - 0.3) / bar).round()).abs() < 1e-6, "{p:?}");
        assert!((p.in_start - 2.52).abs() < 1e-9, "its first bar from where its sound starts (0.8 s): {p:?}");
        // It ends no later than Smooth's would, in whole beats (16 of them is about eight seconds).
        assert!(p.out_end <= 198.0 + 1e-9 && p.out_end > 198.0 - bar, "{p:?}");
        let length = p.out_end - p.mix_at;
        assert!(((length / (60.0 / 124.0)) - 16.0).abs() < 1e-6, "{length}");
        assert!(p.fade_out && (p.fade_in - length).abs() < 1e-9 && p.kind == Kind::Crossfade);
        // Its confidence is the beats'.
        assert_eq!(p.confidence, 90);
    }

    #[test]
    fn dj_fades_like_smooth_when_it_is_not_sure() {
        let smooth = |a: &Analysis, b: &Analysis| plan(&choice(Mode::Smooth), known(a), known(b), true).unwrap();
        let base_a = made(200.0, 198.0, Ending::FadeOut, 190.0, 85);
        let base_b = made(180.0, 178.0, Ending::Abrupt, 178.0, 85);
        // No beats at all.
        let p = plan(&dj(6.0), known(&base_a), known(&base_b), true).unwrap();
        assert_eq!(p, smooth(&base_a, &base_b));
        // Beats the analysis isn't sure of, on either side.
        let (a, b) = (beaten(base_a.clone(), 124.0, 0.3, 40, true), beaten(base_b.clone(), 124.0, 0.3, 90, true));
        assert_eq!(plan(&dj(6.0), known(&a), known(&b), true).unwrap(), smooth(&a, &b));
        let (a, b) = (beaten(base_a.clone(), 124.0, 0.3, 90, true), beaten(base_b.clone(), 124.0, 0.3, 59, true));
        assert_eq!(plan(&dj(6.0), known(&a), known(&b), true).unwrap(), smooth(&a, &b));
        // Sure beats, but too far apart in tempo (140 against 124 is 13%, and half and double are further).
        let (a, b) = (beaten(base_a.clone(), 124.0, 0.3, 90, true), beaten(base_b.clone(), 140.0, 0.3, 90, true));
        assert_eq!(plan(&dj(6.0), known(&a), known(&b), true).unwrap(), smooth(&a, &b));
        // ...but a larger change allowed, and it's matched.
        assert!(plan(&dj(16.0), known(&a), known(&b), true).unwrap().beat.is_some());
        // A track that ends naturally is mixed out before its last sound rings away (its decay begins at 195), as a
        // DJ does; with Keep songs whole it's left to end by itself, as Smooth leaves it.
        let natural = beaten(made(200.0, 198.0, Ending::Decay, 195.0, 90), 124.0, 0.3, 90, true);
        let b = beaten(base_b, 124.0, 0.3, 90, true);
        let p = plan(&dj(6.0), known(&natural), known(&b), true).unwrap();
        assert!(p.beat.is_some() && p.fade_out && p.out_end <= 195.0 + 1e-9 && p.out_end > 195.0 - 4.0 * 60.0 / 124.0, "{p:?}");
        let whole = Choice { whole: true, ..dj(6.0) };
        let p = plan(&whole, known(&natural), known(&b), true).unwrap();
        assert!(p.beat.is_none() && !p.fade_out, "{p:?}");
        assert_eq!(p, plan(&Choice { whole: true, ..choice(Mode::Smooth) }, known(&natural), known(&b), true).unwrap());
        // And where it can't be beatmatched (the other's beats unsure), it's left to end by itself as in Smooth.
        let unsure = beaten(made(180.0, 178.0, Ending::Abrupt, 178.0, 85), 124.0, 0.3, 40, true);
        assert_eq!(plan(&dj(6.0), known(&natural), known(&unsure), true).unwrap(), smooth(&natural, &unsure));
    }

    #[test]
    fn dj_takes_half_or_double_time_when_that_brings_the_tempos_within_the_largest_change() {
        let base_a = made(200.0, 198.0, Ending::FadeOut, 190.0, 85);
        let base_b = made(180.0, 178.0, Ending::Abrupt, 178.0, 85);
        // 128 against 64 (a half-time track): its beats are doubled, so it plays at its own speed.
        let (a, b) = (beaten(base_a.clone(), 128.0, 0.3, 90, true), beaten(base_b.clone(), 64.5, 0.2, 90, true));
        let beat = plan(&dj(6.0), known(&a), known(&b), true).unwrap().beat.expect("matched at double time");
        assert!(beat.factor == 2.0 && (beat.speed - 128.0 / 129.0).abs() < 1e-9, "{beat:?}");
        // 70 against 140: its beats are halved (every second one), sped up by 0.0%.
        let (a, b) = (beaten(base_a, 70.0, 0.3, 90, true), beaten(base_b, 140.0, 0.2, 90, true));
        let beat = plan(&dj(6.0), known(&a), known(&b), true).unwrap().beat.expect("matched at half time");
        assert!(beat.factor == 0.5 && (beat.speed - 1.0).abs() < 1e-9, "{beat:?}");
    }

    #[test]
    fn dj_matches_the_tempo_the_outgoing_track_is_playing_at_and_without_bars_starts_on_a_beat() {
        let (a, b) = (beaten(made(200.0, 198.0, Ending::FadeOut, 190.0, 85), 120.0, 0.3, 90, false), beaten(made(180.0, 178.0, Ending::Abrupt, 178.0, 85), 120.0, 0.1, 90, false));
        let p = plan_at_speed(&dj(6.0), known(&a), known(&b), true, 1.03).unwrap();
        let beat = p.beat.expect("still within 6%");
        assert!((beat.speed - 1.03).abs() < 1e-9 && !beat.bars, "{beat:?}");
        // The blend is in the outgoing track's own seconds; the fade-in is in heard ones.
        assert!(((p.out_end - p.mix_at) / 1.03 - p.fade_in).abs() < 1e-9, "{p:?}");
        // 8% over what the track plays at is beyond the largest change of 6%.
        assert!(plan_at_speed(&dj(6.0), known(&a), known(&b), true, 1.08).unwrap().beat.is_none());
    }

    #[test]
    fn dj_keeps_songs_whole_and_a_hand_set_transition_wins() {
        let a = beaten(made(200.0, 198.0, Ending::FadeOut, 185.0, 85), 124.0, 0.3, 90, true);
        let b = beaten(made(180.0, 178.0, Ending::Abrupt, 178.0, 85), 124.0, 0.5, 90, true);
        // With Keep songs whole, the blend starts no earlier than where Smooth's fade does (twelve seconds from the
        // end of a long fade-out), and fits what's left.
        let p = plan(&Choice { whole: true, ..dj(6.0) }, known(&a), known(&b), true).unwrap();
        assert!(p.beat.is_some() && p.mix_at >= 186.0 - 1e-9 && p.out_end <= 198.0 + 1e-9, "{p:?}");
        // With no bar start that fits in a short fade-out, it's Smooth's fade.
        let short = beaten(made(200.0, 198.0, Ending::FadeOut, 190.0, 85), 124.0, 0.3, 90, true);
        let p = plan(&Choice { whole: true, ..dj(6.0) }, known(&short), known(&b), true).unwrap();
        assert!(p.beat.is_none() && (p.mix_at - 190.0).abs() < 1e-9, "{p:?}");
        // The person's transition replaces all of it, and isn't beatmatched.
        let mut by_hand = a.clone();
        by_hand.set_transition_by_hand(Some(Hand { kind: Kind::Crossfade, length: 5.0, at: Some(100.0) }));
        let p = plan(&dj(6.0), known(&by_hand), known(&b), true).unwrap();
        assert!(p.beat.is_none() && (p.mix_at - 100.0).abs() < 1e-9 && (p.out_end - 105.0).abs() < 1e-9, "{p:?}");
        // A plan begun late can't land on the beat.
        let p = plan(&dj(6.0), known(&a), known(&b), true).unwrap();
        assert!(p.from(p.mix_at + 0.05).beat.is_some() && p.from(p.mix_at + 0.5).beat.is_none());
    }

    #[test]
    fn a_tempo_corrected_by_hand_is_used_in_place_of_the_heard_one() {
        use crate::autodj_beats::Grid;
        let mut a = beaten(made(200.0, 198.0, Ending::FadeOut, 190.0, 85), 62.0, 0.3, 80, false);
        let heard = Grid::of(&a).unwrap();
        assert!((heard.bpm - 62.0).abs() < 1e-6 && !heard.by_hand);
        a.set_rhythm_by_hand("tempo", Some(124.0));
        a.set_rhythm_by_hand("downbeat", Some(0.3));
        let grid = Grid::of(&a).unwrap();
        assert!(grid.by_hand && (grid.bpm - 124.0).abs() < 1e-9 && grid.confidence == 100, "{grid:?}");
        assert!((grid.beats[1] - grid.beats[0] - 60.0 / 124.0).abs() < 1e-9 && (grid.beats[0] - 0.3).abs() < 1e-9);
        assert!((grid.bars[1] - grid.bars[0] - 4.0 * 60.0 / 124.0).abs() < 1e-9 && grid.bars_confidence == 100);
        // Cleared, the analysis is back.
        a.set_rhythm_by_hand("tempo", None);
        a.set_rhythm_by_hand("downbeat", None);
        assert_eq!(Grid::of(&a).unwrap(), heard);
        // Only the downbeat: the analysed beats stay, and the bars are counted from the one nearest.
        a.set_rhythm_by_hand("downbeat", Some(0.3 + 2.0 * 60.0 / 62.0 + 0.01));
        let grid = Grid::of(&a).unwrap();
        assert!((grid.bars[0] - (0.3 + 2.0 * 60.0 / 62.0)).abs() < 1e-9 && grid.beats == heard.beats, "{:?}", &grid.bars[..2]);
    }

    /// DJ's beatmatch exactly as it was before the reasons for its fall-backs were added (BLEND_BEATS and the others
    /// are the module's own, unchanged), kept to show that what is planned has not changed.
    fn beatmatch_before(choice: &Choice, smooth: Plan, out: &Analysis, inc: &Analysis, end: f64, out_speed: f64) -> Option<Plan> {
        use crate::autodj_beats::{Grid, SURE as BEATS_SURE};
        if smooth.kind != Kind::Crossfade || !smooth.fade_out {
            return None;
        }
        let (go, gi) = (Grid::of(out)?, Grid::of(inc)?);
        if go.confidence < BEATS_SURE || gi.confidence < BEATS_SURE || !(out_speed.is_finite() && out_speed > 0.0) {
            return None;
        }
        let most = f64::from(choice.tempo.max(0.0)) / 100.0;
        let available = if choice.whole { smooth.out_end - smooth.mix_at } else { f64::INFINITY };
        // How long the blend is, in the outgoing track's own seconds: the nearest to eight heard seconds that fits.
        let period = 60.0 / go.bpm_at((smooth.out_end - BLEND_SECONDS).max(0.0)).max(1.0);
        let wanted = BLEND_SECONDS * out_speed;
        let blend = BLEND_BEATS.iter().map(|n| n * period).filter(|l| *l <= available + 1e-6 && *l <= end / 2.0).min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()))?;
        // It ends where Smooth's would, and starts on the last bar (or beat) that leaves room for it.
        let mix_at = go.last_start_to(smooth.out_end - blend)?;
        if !go.covers(mix_at) || (choice.whole && mix_at < smooth.mix_at - 1e-6) {
            return None;
        }
        let out_end = mix_at + blend;
        // The incoming track's own start: its first bar from where its sound starts, read at the multiple of its tempo
        // that comes nearest to the outgoing tempo.
        let sound_start = Some(inc.sound_start()).filter(|s| s.confidence >= crate::autodj::SURE).map_or(0.0, |s| (s.value - 0.05).max(0.0));
        let heard_bpm = go.bpm_at(mix_at) * out_speed;
        let mut best: Option<(f64, f64)> = None;
        for factor in [1.0, 2.0, 0.5] {
            let bpm = gi.bpm_at(gi.first_start_from(sound_start)?) * factor;
            let speed = heard_bpm / bpm;
            if speed.is_finite() && (speed - 1.0).abs() <= most + 1e-9 && best.is_none_or(|(_, s)| (speed - 1.0).abs() < (s - 1.0).abs() - 1e-9) {
                best = Some((factor, speed));
            }
        }
        let (factor, speed) = best?;
        let in_start = gi.scaled(factor).first_start_from(sound_start).filter(|t| *t <= MOST_INTRO)?;
        let bars = !go.bars.is_empty() && !gi.bars.is_empty();
        // The incoming track's fade-in is in heard seconds.
        Some(Plan { kind: Kind::Crossfade, mix_at, out_end, fade_out: true, in_start, fade_in: blend / out_speed, confidence: go.confidence.min(gi.confidence), beat: Some(Beat { speed, factor, bars }), why: None })
    }

    /// Over a spread of tracks, tempos, surenesses and choices, the beatmatch is what it was, and the reason for its
    /// not being made is given exactly when it isn't made.
    #[test]
    fn plans_are_exactly_what_they_were_before_the_reasons_were_added() {
        let endings = [(Ending::FadeOut, 190.0), (Ending::Abrupt, 198.0), (Ending::Decay, 195.0)];
        let mut tried = 0;
        let mut reasons = std::collections::HashSet::new();
        for (kind, at) in endings {
            for (bpm_a, bpm_b) in [(124.0, 120.0), (124.0, 140.0), (128.0, 64.5), (70.0, 140.0), (90.0, 92.0)] {
                for (conf_a, conf_b) in [(90, 90), (40, 90), (90, 59), (60, 60), (0, 0)] {
                    for bars in [true, false] {
                        let a = beaten(made(200.0, 198.0, kind, at, 85), bpm_a, 0.3, conf_a, bars);
                        let b = beaten(made(180.0, 178.0, Ending::Abrupt, 178.0, 85), bpm_b, 0.52, conf_b, bars);
                        for mode in [Mode::Dj, Mode::Club, Mode::Crazy] {
                            for whole in [false, true] {
                                for tempo in [3.0, 6.0, 16.0] {
                                    for speed in [1.0, 1.03, 1.08, 0.0] {
                                        let c = Choice { mode, whole, tempo, ..Choice::default() };
                                        let smooth = automatic(&Choice { mode: Mode::Smooth, ..c }, known(&a), known(&b), true).unwrap();
                                        // From the same base `plan_at_speed` and `beatmatch_reason` start from.
                                        let base = before_natural_end(&c, smooth, &a, 200.0).unwrap_or(smooth);
                                        let now = beatmatch(&c, base, &a, &b, 200.0, speed);
                                        assert_eq!(now, beatmatch_before(&c, base, &a, &b, 200.0, speed), "{kind:?} {bpm_a}/{bpm_b} {conf_a}/{conf_b} bars {bars} {mode:?} whole {whole} tempo {tempo} speed {speed}");
                                        let why = beatmatch_reason(&c, known(&a), known(&b), true, speed);
                                        // (With a speed that isn't one the plan can't be asked for, so the reason is a made one.)
                                        assert_eq!(now.is_none(), why.is_some(), "a reason exactly when there is no beatmatch");
                                        reasons.extend(why.map(|w| std::mem::discriminant(&w)));
                                        tried += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(tried > 5000 && reasons.len() >= 4, "{tried} tried, {} kinds of reason", reasons.len());
    }

    #[test]
    fn dj_is_a_mode_with_a_largest_tempo_change_kept_with_the_choice() {
        assert_eq!(Mode::from_word("dj"), Some(Mode::Dj));
        assert!(Mode::ALL.contains(&Mode::Dj));
        let mut c = Choices::default();
        let list = ListRef::Own("Party".into());
        c.set(&list, Choice { mode: Mode::Dj, tempo: 10.0, ..Choice::default() });
        let back = Choices::from_text(&c.to_text());
        assert_eq!(back.of(&list).mode, Mode::Dj);
        assert_eq!(back.of(&list).tempo, 10.0);
        // A file from before the setting has the usual 6%.
        let old = Choices::from_text("own\tParty\tsmooth\tyes\tno\tauto\n");
        assert_eq!(old.of(&list).tempo, TEMPO_CHANGE);
        assert_eq!(Choice::default().tempo, 6.0);
    }
}

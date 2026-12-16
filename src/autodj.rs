//! LimAmp's Auto DJ: the playlist played as one continuous mix, in the playlist's own order. This is the thinking
//! part, with no sound in it: the modes, what's chosen for each playlist, and the plan for each transition from what
//! the analysis (`autodj_store`) knows of the two tracks. The mixing itself is done by LimAmp's lane in
//! `theme_audio`, which follows these plans.
//!
//! The rule over everything: a good automatic DJ knows when to leave a song alone. A natural ending is never cut,
//! and when the analysis isn't sure, a clean, well-timed fade is used.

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
const SURE: u8 = 60;
/// Radio's overlap, and the plain crossfade used when nothing is known yet, in seconds.
const RADIO_OVERLAP: f64 = 1.5;
const PLAIN: f64 = 2.0;
/// Smooth's crossfade when it isn't timed by a fade-out, and the longest it goes to.
const SMOOTH: f64 = 6.0;
const SMOOTH_SHORTEST: f64 = 3.0;
const SMOOTH_LONGEST: f64 = 12.0;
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
    /// Gapless, each track's ending and the album's own gaps kept, levelled as an album.
    Album,
}

impl Mode {
    /// The modes in the menu, in its order.
    pub const ALL: [Mode; 4] = [Mode::Off, Mode::Radio, Mode::Smooth, Mode::Album];

    /// The word the side file keeps it by.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Radio => "radio",
            Mode::Smooth => "smooth",
            Mode::Album => "album",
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
            Mode::Album => crate::i18n::tr("Album").to_string(),
        }
    }

    /// What it does, for the menu's hover.
    pub fn about(self) -> String {
        match self {
            Mode::Off => crate::i18n::tr("Each track plays as it is, one after the other").to_string(),
            Mode::Radio => crate::i18n::tr("The silence at the ends of tracks is trimmed, and one runs into the next with a short overlap").to_string(),
            Mode::Smooth => crate::i18n::tr("Crossfades of several seconds, timed to each track's own fade-out").to_string(),
            Mode::Album => crate::i18n::tr("Gapless, with each track's ending and the album's own gaps kept").to_string(),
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
}

impl Default for Choice {
    fn default() -> Self {
        Choice { mode: Mode::Off, level: true, whole: false, smooth: None }
    }
}

/// What's chosen for each playlist, kept in a file of its own beside LimAmp's playlists, so that an older Limoniter
/// rewriting the settings can't lose it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub all: Vec<(ListRef, Choice)>,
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
    }

    pub fn forget(&mut self, list: &ListRef) {
        self.all.retain(|(l, _)| l != list);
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
            out.push_str(&format!("{kind}\t{}\t{}\t{}\t{}\t{smooth}\n", name.replace(['\t', '\n', '\r'], " "), c.mode.word(), yes(c.level), yes(c.whole)));
        }
        out
    }

    pub fn from_text(text: &str) -> Choices {
        let mut all = Vec::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 3 {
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
            all.push((list, Choice { mode, level: tick(3, defaults.level), whole: tick(4, defaults.whole), smooth }));
        }
        Choices { all }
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
    let own = automatic(choice, out, inc, same_album)?;
    match out.analysis.and_then(|a| a.transition_by_hand()) {
        Some(hand) => Some(by_hand(own, hand, out.length()?)),
        None => Some(own),
    }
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
            Plan { kind: Kind::Gapless, mix_at: at, out_end: at, fade_out: false, fade_in: 0.0, confidence: 100, ..own }
        }
        Kind::Overlap => {
            // The next comes in while this one is left as it is, until the end of its sound.
            let from = hand.at.unwrap_or(last - length).clamp(0.0, last);
            Plan { kind: Kind::Overlap, mix_at: from, out_end: last, fade_out: false, fade_in: 0.0, confidence: 100, ..own }
        }
        Kind::Crossfade => {
            let from = hand.at.unwrap_or(last - length).clamp(0.0, most);
            let to = (from + length).min(most).max(from);
            Plan { kind: Kind::Crossfade, mix_at: from, out_end: to, fade_out: true, fade_in: to - from, confidence: 100, ..own }
        }
    }
}

fn automatic(choice: &Choice, out: Track, inc: Track, same_album: bool) -> Option<Plan> {
    let end = out.length()?;
    let gapless = |at: f64, confidence: u8| Plan { kind: Kind::Gapless, mix_at: at, out_end: at, fade_out: false, in_start: 0.0, fade_in: 0.0, confidence };
    // The incoming track's dead air, trimmed in Radio and Smooth when the analysis is sure of it.
    let in_start = match (choice.mode, inc.analysis) {
        (Mode::Radio | Mode::Smooth, Some(b)) if b.sound_start().confidence >= SURE => (b.sound_start().value - 0.02).max(0.0),
        _ => 0.0,
    };
    let crossfade = |from: f64, to: f64, confidence: u8| {
        let from = from.clamp(0.0, to);
        Plan { kind: Kind::Crossfade, mix_at: from, out_end: to, fade_out: true, in_start, fade_in: to - from, confidence }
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
        Plan { kind: if overlap > 0.0 { Kind::Overlap } else { Kind::Gapless }, mix_at, out_end: last, fade_out: false, in_start, fade_in: 0.0, confidence: at.confidence.min(sound_end.confidence) }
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
            p = Plan { mix_at: earliest, out_end: earliest, fade_out: false, fade_in: 0.0, kind: Kind::Gapless, ..p };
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
        let p = Plan { kind: Kind::Crossfade, mix_at: 10.0, out_end: 16.0, fade_out: true, in_start: 0.0, fade_in: 6.0, confidence: 90 };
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
        c.set(&party, Choice { mode: Mode::Radio, level: true, whole: true, smooth: None });
        c.set(&album, Choice { mode: Mode::Album, level: false, whole: false, smooth: Some(8.0) });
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
}

//! One sound at once: the newest sound wins. The arbiter is told, each frame, which kinds of sound are being heard;
//! one that wasn't heard the frame before is new, and every other kind is to be silenced. It knows nothing of the
//! players (see `app::one_sound_host`, which asks them and does the silencing), so the rule is in one place.
//!
//! An instrument is no part of it: the synthesizer, and the MIDI keyboards in Settings, are played along with
//! whatever else is heard.

use std::time::{Duration, Instant};

/// The sorts of sound there are that can be heard from Limoniter, one each for a player or a group of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// LimAmp, the music player.
    LimAmp,
    /// An Audioscape heard from its editor.
    AudioscapePreview,
    /// A tab's music (a sound file, module, MIDI or chip song, the trackers), and the previews of the file boxes.
    TabMusic,
    /// A video's sound, in its preview.
    Video,
    /// The piano roll's song. Notes played by hand in it are an instrument's, and aren't this.
    PianoRoll,
    /// A sound editor's play.
    SoundEditor,
    /// The sound effects designer's play.
    Designer,
    /// The game kit's Play sounds and music.
    GameKit,
    /// A recording input heard through the speakers.
    Monitor,
    /// A built-in machine's speaker.
    Machine,
    /// A short preview in the sample library.
    Library,
    /// The delay measurement in Settings.
    Engine,
    /// The About box's other intro (see `about_sae`).
    AboutDemo,
}

impl Kind {
    /// Whether it plays through the theme music's mixer, which has its own way of giving way.
    pub fn in_mixer(self) -> bool {
        matches!(self, Kind::LimAmp | Kind::AudioscapePreview)
    }
}

/// What is to be done after a frame's sounds are looked at.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    /// The kinds to silence: stopped, paused or hushed, as each is.
    pub silence: Vec<Kind>,
    /// What's left being heard.
    pub heard: Vec<Kind>,
}

/// How long after the last other sound the Audioscape waits before it comes back.
pub const COMES_BACK_AFTER: Duration = Duration::from_millis(600);

#[derive(Debug)]
pub struct Arbiter {
    before: Vec<Kind>,
    front: Option<Kind>,
    /// When a sound that isn't the mixer's was last heard.
    pub last_other: Option<Instant>,
    pub grace: Duration,
}

impl Default for Arbiter {
    fn default() -> Arbiter {
        Arbiter { before: Vec::new(), front: None, last_other: None, grace: COMES_BACK_AFTER }
    }
}

impl Arbiter {
    /// Looks at what's being heard now. The kind newly heard wins (the last, if several began together); with
    /// nothing new, the one that was winning carries on.
    pub fn settle(&mut self, sounding: &[Kind]) -> Verdict {
        let fresh: Vec<Kind> = sounding.iter().copied().filter(|k| !self.before.contains(k)).collect();
        let winner = fresh.last().copied().or_else(|| self.front.filter(|f| sounding.contains(f))).or_else(|| sounding.first().copied());
        self.front = winner;
        let silence: Vec<Kind> = sounding.iter().copied().filter(|k| Some(*k) != winner).collect();
        let heard: Vec<Kind> = winner.into_iter().collect();
        self.before.clone_from(&heard);
        Verdict { silence, heard }
    }

    /// Notes what's heard after the silencing, for the Audioscape to wait on.
    pub fn note(&mut self, heard: &[Kind]) {
        if heard.iter().any(|k| !k.in_mixer()) {
            self.last_other = Some(Instant::now());
        } else if !heard.is_empty() {
            // The mixer's own sound has the speakers (LimAmp, an Audioscape preview): nothing to wait for.
            self.last_other = None;
        }
    }

    /// Whether a sound that isn't the mixer's is heard, or was a moment ago: the Audioscape stays out until it's gone.
    pub fn others_heard(&self) -> bool {
        self.last_other.is_some_and(|t| t.elapsed() < self.grace)
    }
}

#[cfg(test)]
mod tests {
    use super::Kind::*;
    use super::*;

    #[test]
    fn the_newest_kind_wins_and_the_rest_are_silenced() {
        let mut a = Arbiter::default();
        let v = a.settle(&[LimAmp]);
        assert_eq!((v.silence.is_empty(), v.heard), (true, vec![LimAmp]));
        let v = a.settle(&[LimAmp, TabMusic]);
        assert_eq!((v.silence, v.heard), (vec![LimAmp], vec![TabMusic]));
        // LimAmp has been paused: only the tab's music is left, and it carries on winning.
        let v = a.settle(&[TabMusic]);
        assert!(v.silence.is_empty());
        // The tab's music stops, and LimAmp is played again: it wins in turn.
        assert!(a.settle(&[]).heard.is_empty());
        assert_eq!(a.settle(&[LimAmp]).heard, vec![LimAmp]);
    }

    #[test]
    fn the_winner_stays_the_winner_while_nothing_new_starts() {
        let mut a = Arbiter::default();
        a.settle(&[Machine]);
        a.settle(&[Machine, SoundEditor]);
        let v = a.settle(&[SoundEditor]);
        assert!(v.silence.is_empty());
        assert_eq!(v.heard, vec![SoundEditor]);
    }

    #[test]
    fn the_wait_after_other_sound_is_the_graces_length() {
        let mut a = Arbiter::default();
        assert!(!a.others_heard());
        a.note(&[LimAmp]);
        assert!(!a.others_heard(), "the mixer's own sound isn't another's");
        a.note(&[GameKit]);
        assert!(a.others_heard());
        a.last_other = Some(Instant::now() - COMES_BACK_AFTER * 2);
        assert!(!a.others_heard());
    }
}

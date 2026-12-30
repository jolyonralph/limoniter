//! Playing a document theme's music. Each theme's music is a playlist, read by a thread of its own into a short
//! queue of sound; the speakers' callback mixes the queues of the theme in front and of the one fading out, each at a
//! level that moves smoothly, so a switch from one theme to another is an equal-power crossfade and nothing clicks.
//!
//! What's played is a [`Source`]: a track that can be started at a place, rendered into a buffer, and asked where it
//! is. Sound files and tracker modules are the two kinds there are now; a better tracker player later is only another
//! `Source`, and the theme side doesn't change.
//!
//! The mixer works on buffers and has no idea of any device, so the tests render it to memory. Nothing here runs
//! unless theme music is on and the theme in front has music.

use crate::autodj::{Choice, Mode, Plan};
use crate::autodj_deck::{Lock, Morph, Stretched};
use crate::autodj_measure::Limiter;
use crate::autodj_store::{Analysis, Analyst, Shelf};
use crate::sound::SoundPlayer;
use crate::theme_music::{Music, Place};
use crate::tracker::{Song, play::Player};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// The lane LimAmp plays in: no theme has this name, so it's never kept as a place.
pub const LIMAMP_LANE: &str = "\u{1}limamp";
/// How long LimAmp's own sound takes to come and go, in seconds: a player starts when its button is pressed.
const LIMAMP_FADE: f32 = 0.12;
/// How much of the volume is left while other sound plays.
pub const DUCKED: f32 = 0.2;
/// How long the theme music takes to stop and start when it's paused or resumed, in seconds.
const PAUSE_SECONDS: f32 = 0.4;
/// The same for LimAmp's music while Auto DJ is on: a pause fades out, and playing again fades in, the way a deck's
/// fader is pulled down and pushed up.
const DJ_PAUSE_SECONDS: f32 = 1.5;
/// How long a level takes to move to a new one when a volume is changed, in seconds: too quick to notice, too slow to click.
const LEVEL_SECONDS: f32 = 0.02;
/// How long a track that has to make way for a third takes to fade out.
const QUICK_SECONDS: f32 = 0.05;
/// How much sound a track keeps ready, in seconds, and how much one go at filling it adds, in frames.
const READY_SECONDS: f32 = 0.25;
/// Back, this far into a track or more, starts it again rather than going to the one before.
const RESTART_SECONDS: f64 = 3.0;
const CHUNK: usize = 1024;
/// The biggest module read into memory, in bytes.
const MOST_MODULE: u64 = 64 << 20;

/// What a track says about itself, for the player in the status bar.
#[derive(Clone, Debug, Default)]
pub struct About {
    pub title: String,
    pub artist: String,
    /// How long the track is, if that's known.
    pub seconds: Option<f64>,
    /// The picture in the file's tags, if it has one.
    pub cover: Option<crate::sound::Picture>,
    /// The file it is, which the picture is remembered by.
    pub file: String,
    /// The track's own sample rate in hertz and number of channels, when it says (0 when not).
    pub rate: u32,
    pub channels: u8,
    /// For chip music, the song of the file that plays (from 0).
    pub song: Option<usize>,
}

/// The track that's playing for the theme in front, and how far into it the person has heard.
#[derive(Clone, Debug)]
pub struct Now {
    pub about: About,
    pub heard: f64,
    /// Auto DJ's next transition, while it's coming: what kind, and in how many seconds.
    pub coming: Option<(crate::autodj::Kind, f64)>,
}

/// What Auto DJ is doing, for the Auto DJ tab. Times are as made, a little ahead of what is heard: `Mixer::dj_view`
/// gives them as heard.
#[derive(Clone, Debug)]
pub struct DjNow {
    /// The deck (0 for A, 1 for B) the track playing is on; in a transition, the one coming in. The decks take turns.
    pub deck: u8,
    /// The track playing (the one coming in, in a transition), how far into it, and how long it is when that's known.
    pub file: String,
    pub position: f64,
    pub length: Option<f64>,
    /// The next transition out of it: into which file, and how it's planned (not while one is going on).
    pub next: Option<(String, Plan)>,
    pub going: Option<Going>,
}

/// A transition going on: the track going out and how, and how far the one coming in has played.
#[derive(Clone, Debug)]
pub struct Going {
    pub out_file: String,
    pub out_position: f64,
    pub out_length: Option<f64>,
    pub plan: Plan,
    pub into: f64,
    /// The equaliser's moves and the effect at work, as they are now.
    pub fx: crate::autodj_fx::View,
}

/// Auto DJ as the tab shows it, in heard time.
#[derive(Clone, Debug)]
pub struct DjView {
    pub deck: u8,
    pub file: String,
    /// How far into it the sound being heard is.
    pub position: f64,
    pub length: Option<f64>,
    /// The next transition: into which file, how, and the seconds until it begins.
    pub next: Option<(String, Plan, f64)>,
    /// The transition going on: the file going out, how, and how far through it is, from 0 to 1.
    pub going: Option<(String, Plan, f32)>,
    /// How far the track going out has played, and its length.
    pub out_position: f64,
    pub out_length: Option<f64>,
    /// The crossfader: 0 is all deck A, 1 all deck B. It moves by itself through a transition.
    pub crossfader: f32,
    /// The decks' equalisers and the effect in play, in a transition.
    pub fx: crate::autodj_fx::View,
}

/// A track to play: it's rendered a buffer at a time and can say where it has got to.
pub trait Source: Send {
    /// Plays into `out`, left and right one after the other, at the rate it was opened for.
    fn render(&mut self, out: &mut [f32]);
    /// Seconds in, and (for a module) the order and row.
    fn place(&self) -> (f64, usize, usize);
    fn ended(&self) -> bool;
    fn title(&self) -> String;
    /// Who made it, how long it is and its picture, as far as it can say.
    fn about(&self) -> About {
        About { title: self.title(), ..About::default() }
    }
    /// Goes to a time, in seconds from the start. A track that can't ignores it.
    fn seek(&mut self, _seconds: f64) {}
    /// Whether the track starts again by itself when it comes to its end.
    fn loop_by_itself(&mut self, _on: bool) {}
    /// How fast it plays (1 is its own speed), for a track played through the stretcher; the others ignore it.
    fn set_speed(&mut self, _speed: f64) {}
    fn speed(&self) -> f64 {
        1.0
    }
}

struct SoundSource {
    player: SoundPlayer,
    title: String,
}

impl Source for SoundSource {
    fn render(&mut self, out: &mut [f32]) {
        self.player.render(out);
    }

    fn place(&self) -> (f64, usize, usize) {
        (self.player.time(), 0, 0)
    }

    fn ended(&self) -> bool {
        self.player.ended()
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn about(&self) -> About {
        let tag = |name: &str| self.player.info.tags.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).unwrap_or_default();
        About { title: self.title.clone(), artist: tag("Artist"), seconds: self.player.info.seconds, cover: self.player.info.cover.clone(), file: String::new(), rate: self.player.info.rate, channels: self.player.info.channels.min(255) as u8, song: None }
    }

    fn seek(&mut self, seconds: f64) {
        self.player.seek(seconds);
    }
}

struct ModuleSource {
    player: Player,
    song: Arc<Song>,
    rate: u32,
    title: String,
    /// How long the song plays once through, worked out when it was opened.
    seconds: Option<f64>,
}

impl Source for ModuleSource {
    fn render(&mut self, out: &mut [f32]) {
        // As chosen in the settings, read as each piece is mixed, so a change is heard at once.
        self.player.set_enhancements(crate::tracker::enhance::chosen());
        self.player.render(out);
    }

    fn place(&self) -> (f64, usize, usize) {
        let place = self.player.place();
        (self.player.time, place.position, place.row)
    }

    fn ended(&self) -> bool {
        self.player.ended
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn about(&self) -> About {
        About { title: self.title.clone(), seconds: self.seconds, rate: self.rate, channels: 2, ..About::default() }
    }

    fn seek(&mut self, seconds: f64) {
        // The player only goes forwards, so going back starts the song again.
        if seconds < self.player.time {
            let looping = self.player.looping;
            self.player = Player::new(self.song.clone(), self.rate);
            self.player.looping = looping;
        }
        self.player.seek(seconds);
    }

    fn loop_by_itself(&mut self, on: bool) {
        self.player.looping = on;
    }
}

/// A chip tune (SID, YM, VGM, VGZ, AY or TFMX), played by `chiptune`.
struct ChipSource {
    player: crate::chiptune::Player,
    title: String,
    author: String,
    rate: u32,
    song: usize,
}

impl Source for ChipSource {
    fn render(&mut self, out: &mut [f32]) {
        self.player.render(out);
    }

    fn place(&self) -> (f64, usize, usize) {
        (self.player.time(), 0, 0)
    }

    fn ended(&self) -> bool {
        self.player.ended()
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn about(&self) -> About {
        About { title: self.title.clone(), artist: self.author.clone(), seconds: self.player.length(), rate: self.rate, channels: 2, song: Some(self.song), ..About::default() }
    }

    fn seek(&mut self, seconds: f64) {
        self.player.seek(seconds);
    }

    fn loop_by_itself(&mut self, on: bool) {
        self.player.set_looping(on);
    }
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Opens a file to play at the speakers' rate, from a place if it's given one. A sound file is read as it plays; a
/// module (small) is read whole.
pub fn open_file(path: &Path, rate: u32, at: Option<&Place>) -> Result<Box<dyn Source>, String> {
    if crate::theme_music::is_chip(path) {
        let size = std::fs::metadata(path).map_err(|e| crate::i18n::tf!("The file couldn't be read ({e})."))?.len();
        if size > MOST_MODULE {
            return Err(crate::i18n::tr("That file is too big to play.").into());
        }
        let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("The file couldn't be read ({e})."))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        crate::chiptune::use_kept_songlengths();
        let file = crate::chiptune::open(&crate::chiptune::with_its_samples(Some(path), bytes), &name)?;
        let song = file.info.start;
        let mut player = file.player(song, rate, Default::default())?;
        if let Some(at) = at.filter(|a| a.seconds > 0.5) {
            player.seek(at.seconds);
        }
        let title = if file.info.title.is_empty() { stem(path) } else { file.info.title.clone() };
        return Ok(Box::new(ChipSource { player, title, author: file.info.author.clone(), rate, song }));
    }
    if crate::theme_music::is_module(path) {
        let size = std::fs::metadata(path).map_err(|e| crate::i18n::tf!("The file couldn't be read ({e})."))?.len();
        if size > MOST_MODULE {
            return Err(crate::i18n::tr("That module is too big to play.").into());
        }
        let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("The file couldn't be read ({e})."))?;
        let song: Arc<Song> = Arc::new(crate::tracker::load(&bytes, &path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())?);
        let mut player = Player::new(song.clone(), rate);
        if let Some(at) = at.filter(|a| a.order > 0 || a.row > 0)
            && !player.seek_place(at.order, at.row)
        {
            // The place isn't in the song (it's been changed): from the start.
            player = Player::new(song.clone(), rate);
        }
        let title = if song.title.trim().is_empty() { stem(path) } else { song.title.trim().to_string() };
        let seconds = Player::duration(&song);
        Ok(Box::new(ModuleSource { player, song, rate, title, seconds }))
    } else {
        let mut player = SoundPlayer::from_file(path, rate)?;
        if let Some(at) = at.filter(|a| a.seconds > 0.5) {
            player.seek(at.seconds);
        }
        let title = player.info.tags.iter().find(|(k, _)| k == "Title").map(|(_, v)| v.clone()).unwrap_or_else(|| stem(path));
        Ok(Box::new(SoundSource { player, title }))
    }
}

/// How a file is opened: the real one, or another in the tests.
pub type Opener = Arc<dyn Fn(&Path, u32, Option<&Place>) -> Result<Box<dyn Source>, String> + Send + Sync>;

pub fn real_opener() -> Opener {
    Arc::new(open_file)
}

/// Sound waiting to be mixed, and what its thread says about it.
#[derive(Default)]
struct Ring {
    frames: VecDeque<[f32; 2]>,
    /// Where the track was when the last of the waiting sound was made.
    at: Place,
    title: String,
    /// More about the track on, set when it's opened.
    about: About,
    /// There's nothing more to play: the list was played through, or none of it can be played.
    finished: bool,
    /// Why files were skipped, for the person to see.
    skipped: Vec<String>,
    /// Auto DJ's next transition and how far into the track (in seconds, as made) it begins.
    coming: Option<(crate::autodj::Kind, f64)>,
    /// What Auto DJ is doing, for its tab; None with Auto DJ off.
    dj: Option<DjNow>,
    /// Each deck's sound before its fader, frame for frame with `frames`, while a DJ routing wants it for cueing
    /// (empty otherwise, or when it's fallen out of step, until the next delivery puts it back).
    decks: VecDeque<[[f32; 2]; 2]>,
}

impl Ring {
    /// Lets go of the waiting sound (and the decks' with it).
    fn clear(&mut self) {
        self.frames.clear();
        self.decks.clear();
    }
}

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The settings of a running list that can change without starting it again: the person can turn shuffle or repeat
/// on or off while it plays, and the sound goes on as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Live {
    shuffle: bool,
    looping: bool,
    repeat_one: bool,
    requests: Vec<(String, String)>,
}

impl Live {
    fn of(music: &Music) -> Live {
        Live { shuffle: music.shuffle, looping: music.looping, repeat_one: music.repeat_one, requests: music.requests.clone() }
    }
}

/// Walks a playlist: which track is on, and the next when it ends.
struct Feeder {
    spec: Music,
    /// What the lane says shuffle and repeat are now, which the feeder takes up at its next step.
    live: Arc<Mutex<Live>>,
    rate: u32,
    open: Opener,
    /// The files in the order they play: the list's, or shuffled, with any replay requests put in.
    order: Vec<usize>,
    /// The entries of `order` put in for a replay request (taken out and put back as the requests change).
    asked: Vec<bool>,
    at: usize,
    source: Option<Box<dyn Source>>,
    current: String,
    /// Where to start the first track, once.
    resume: Option<Place>,
    seed: u64,
    /// Files in a row that couldn't be played, to stop when none can.
    failed_in_a_row: usize,
    /// Auto DJ: LimAmp's lane has it (whether on or off); an Audioscape's never does.
    dj: Option<Desk>,
}

impl Feeder {
    fn new(spec: Music, live: Arc<Mutex<Live>>, rate: u32, resume: Option<Place>, open: Opener, seed: u64) -> Feeder {
        let mut feeder = Feeder { spec, live, rate, open, order: Vec::new(), asked: Vec::new(), at: 0, source: None, current: String::new(), resume: None, seed: seed | 1, failed_in_a_row: 0, dj: None };
        feeder.plan();
        if let Some(place) = resume
            && let Some(index) = feeder.spec.files.iter().position(|f| *f == place.file)
            && let Some(at) = feeder.order.iter().position(|&i| i == index)
        {
            feeder.at = at;
            feeder.resume = Some(place);
        }
        feeder.place_requests();
        feeder
    }

    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// The order the files play in, shuffled if that's asked for.
    fn plan(&mut self) {
        self.order = (0..self.spec.files.len()).collect();
        if self.spec.shuffle {
            for i in (1..self.order.len()).rev() {
                let j = (self.random() % (i as u64 + 1)) as usize;
                self.order.swap(i, j);
            }
        }
        self.asked = vec![false; self.order.len()];
    }

    /// Puts the replay requests into the order still to come: each just after the next time the track it follows
    /// plays, and never last. With shuffle on there's no order to fit them into, and they wait.
    fn place_requests(&mut self) {
        if self.spec.shuffle || self.order.is_empty() {
            return;
        }
        for (file, after) in self.spec.requests.clone() {
            let position = |name: &str| self.spec.files.iter().position(|f| f == name);
            let (Some(f), Some(a)) = (position(&file), position(&after)) else { continue };
            let Some(p) = (self.at..self.order.len()).find(|&p| self.order[p] == a && !self.asked[p]) else { continue };
            // (The track playing is at `at`, the incoming one once a transition has begun, so this never cuts in.)
            if p + 1 >= self.order.len() {
                continue;
            }
            self.order.insert(p + 1, f);
            self.asked.insert(p + 1, true);
        }
    }

    /// Takes the requests still to come out of the order (the one playing, if it is one, stays).
    fn take_out_requests(&mut self) {
        let mut k = self.at + 1;
        while k < self.order.len() {
            if self.asked[k] {
                self.order.remove(k);
                self.asked.remove(k);
            } else {
                k += 1;
            }
        }
    }

    /// Takes up a change to shuffle or repeat. The track playing goes on: turning shuffle on mixes up only the tracks
    /// still to come, and turning it off carries on from this track in the list's own order.
    fn sync(&mut self) {
        let now = lock(&self.live).clone();
        if now == Live::of(&self.spec) {
            return;
        }
        self.take_out_requests();
        let shuffle_changed = now.shuffle != self.spec.shuffle;
        self.spec.shuffle = now.shuffle;
        self.spec.looping = now.looping;
        self.spec.repeat_one = now.repeat_one;
        if shuffle_changed && !self.order.is_empty() {
            if now.shuffle {
                let from = (self.at + 1).min(self.order.len());
                for i in (from + 1..self.order.len()).rev() {
                    let j = from + (self.random() % ((i - from) as u64 + 1)) as usize;
                    self.order.swap(i, j);
                }
            } else {
                self.at = self.order[self.at.min(self.order.len() - 1)];
                self.order = (0..self.spec.files.len()).collect();
                self.asked = vec![false; self.order.len()];
            }
        }
        self.spec.requests = now.requests;
        self.place_requests();
        let by_itself = self.loops_by_itself();
        if let Some(source) = self.source.as_mut() {
            source.loop_by_itself(by_itself);
        }
    }

    /// A track the source can repeat without a gap: one track on repeat, or a list of one that loops.
    fn loops_by_itself(&self) -> bool {
        self.spec.repeat_one || (self.spec.looping && self.spec.files.len() == 1)
    }

    /// Goes on to the next track; false at the end of a list that doesn't loop.
    fn advance(&mut self) -> bool {
        self.sync();
        self.source = None;
        self.at += 1;
        if self.at >= self.order.len() {
            if !self.spec.looping {
                return false;
            }
            self.at = 0;
            self.plan();
        }
        true
    }

    /// Opens the track the list is at, if none is open; false when it couldn't be (it's skipped, and the list
    /// moves on or finishes).
    fn open_current(&mut self, ring: &Mutex<Ring>) -> bool {
        if self.source.is_some() {
            return true;
        }
        let file = self.spec.files[self.order[self.at]].clone();
        let path = Path::new(&file);
        let resume = self.resume.take().filter(|p| p.file == file);
        let opened = if path.is_file() { (self.open)(path, self.rate, resume.as_ref()) } else { Err(crate::i18n::tf!("{file} is missing.")) };
        match opened {
            Ok(mut source) => {
                self.failed_in_a_row = 0;
                // A track on repeat, or a list of one that loops, is looped by the source itself, with no gap.
                source.loop_by_itself(self.loops_by_itself());
                {
                    let mut ring = lock(ring);
                    ring.title = source.title();
                    ring.about = About { file: file.clone(), ..source.about() };
                }
                self.current = file;
                self.source = Some(source);
                true
            }
            Err(_) => {
                {
                    let mut ring = lock(ring);
                    if !ring.skipped.contains(&file) {
                        ring.skipped.push(file.clone());
                    }
                }
                self.failed_in_a_row += 1;
                if self.failed_in_a_row >= self.order.len() || !self.advance() {
                    lock(ring).finished = true;
                }
                false
            }
        }
    }

    /// Makes up to `frames` more frames of sound for the queue.
    fn step(&mut self, ring: &Mutex<Ring>, frames: usize) {
        // Auto DJ mixes LimAmp's list while it's on, and until it has let go after being turned off.
        if let Some(mut desk) = self.dj.take() {
            let choice = desk.choice();
            if choice.mode == Mode::Off {
                // Nothing is analysed while Auto DJ is off.
                desk.analyst = None;
            }
            if choice.mode != Mode::Off || desk.busy() {
                self.step_mixed(&mut desk, ring, frames, choice);
                self.dj = Some(desk);
                return;
            }
            self.dj = Some(desk);
        }
        self.sync();
        if self.order.is_empty() {
            lock(ring).finished = true;
            return;
        }
        if !self.open_current(ring) {
            return;
        }
        let Some(source) = self.source.as_mut() else { return };
        let mut block = vec![0.0f32; frames * 2];
        source.render(&mut block);
        let (seconds, order, row) = source.place();
        {
            let mut ring = lock(ring);
            ring.frames.extend(block.as_chunks::<2>().0.iter().copied());
            ring.at = Place { file: self.current.clone(), seconds, order, row };
        }
        if source.ended() {
            if self.spec.repeat_one {
                // A source that can't repeat by itself is opened again, from the start.
                self.source = None;
            } else if !self.advance() {
                lock(ring).finished = true;
            }
        }
    }
}

/// What LimAmp's lane is given for Auto DJ: the choice (which the person can change as it plays) and what the
/// analysis knows.
#[derive(Clone)]
pub struct DjLink {
    pub choice: Arc<Mutex<Choice>>,
    pub shelf: Arc<Shelf>,
    /// Each deck's own sound is wanted as well as the mix (a DJ routing is playing: see `audio_bus`).
    pub taps: Arc<AtomicBool>,
}

/// How long a deck's level takes to move to a new one: quickly when the person changes something, slowly when a
/// track's analysis comes in after it has started.
const DJ_GAIN_SECONDS: f32 = 0.05;
const DJ_LATE_GAIN_SECONDS: f32 = 2.0;
/// How far ahead the title says a transition is coming.
const DJ_SAY_SECONDS: f64 = 20.0;

/// The track going out during a transition, while the next (the feeder's own `source`) comes in.
struct Outgoing {
    source: Box<dyn Source>,
    file: String,
    /// How long it is, when that's known.
    length: Option<f64>,
    gain: f32,
    plan: Plan,
    /// Seconds of the incoming track played so far.
    into: f64,
    /// The incoming track is shown as the one playing (from the transition's middle).
    shown: bool,
    /// What's shown of the incoming track once it is.
    title: String,
    about: About,
    /// How fast the outgoing track plays (held for the transition), and what keeps the incoming track's beats on its
    /// own when the transition is beatmatched.
    speed: f64,
    lock: Option<Lock>,
    /// What the decks do in this transition besides the fade: the equaliser's moves, and an effect at work (its tail
    /// rings on after the track going out has gone).
    fx: crate::autodj_fx::Fx,
    rig: Option<crate::autodj_fx::Rig>,
    /// The track going out has played its last (only an effect's tail is left).
    over: bool,
    /// The deck it was on, and the incoming track's.
    decks: [usize; 2],
}

/// Auto DJ's side of LimAmp's lane: the second deck, the limiter on the mix, the level of the track playing, and the
/// analyses it has been given (kept, so a busy shelf never changes a plan's mind).
struct Desk {
    link: DjLink,
    rate: u32,
    /// The lane's stop, for the analysis thread; None when there are no threads (the tests).
    lane_stop: Option<Arc<AtomicBool>>,
    analyst: Option<Analyst>,
    known: HashMap<String, Arc<Analysis>>,
    outgoing: Option<Outgoing>,
    limiter: Limiter,
    /// The playing track's gain, and the one it's moving to.
    gain: f32,
    gain_want: f32,
    slew: f32,
    /// What the gain was last worked out for: the track, the choice, and whether its analysis was there.
    levelled_for: Option<(String, Mode, bool, bool)>,
    /// What the shelf was last told is wanted.
    asked: Option<(usize, usize, String)>,
    /// A next track that couldn't be opened for a transition: it's left to the ordinary way on.
    failed_next: Option<String>,
    /// The track about to be opened was reached by Auto DJ (not chosen by the person): its dead air may be trimmed.
    trim_next: bool,
    /// The playing track's length as the player says, when it was opened.
    length: Option<f64>,
    /// Auto DJ is on (not just letting go after being turned off).
    on: bool,
    /// How many tracks have started on the decks (the tab's A and B take turns).
    swaps: u32,
    /// How many by-hand changes the shelf had when `known` was last kept (more, and it's let go of).
    edits_seen: usize,
    /// The playing track's tempo easing back to its own after a beatmatched transition.
    morph: Option<Morph>,
    /// Each deck's equaliser (in the sound only through a transition that moves it).
    eq: [crate::autodj_fx::Eq3; 2],
    /// The last seconds the playing track made, kept in Crazy mode for a spinback or a scratch to pull back through.
    recent: std::collections::VecDeque<[f32; 2]>,
    left: Vec<f32>,
    right: Vec<f32>,
    gains: Vec<f32>,
    /// The two tracks' gains through a transition with an effect.
    gains_out: Vec<f32>,
    gains_in: Vec<f32>,
    mixed: Vec<[f32; 2]>,
    out: Vec<[f32; 2]>,
    /// The decks' own sound for the block in `mixed`, while it's wanted, and what of it the limiter's delay holds.
    deck_taps: Vec<[[f32; 2]; 2]>,
    deck_held: VecDeque<[[f32; 2]; 2]>,
}

impl Desk {
    fn new(link: DjLink, rate: u32, lane_stop: Option<Arc<AtomicBool>>) -> Desk {
        Desk { link, rate, lane_stop, analyst: None, known: HashMap::new(), outgoing: None, limiter: Limiter::new(rate, crate::autodj::CEILING_LEVELLED), gain: 1.0, gain_want: 1.0, slew: 1.0, levelled_for: None, asked: None, failed_next: None, trim_next: false, length: None, on: false, swaps: 0, edits_seen: 0, morph: None, eq: [crate::autodj_fx::Eq3::new(rate), crate::autodj_fx::Eq3::new(rate)], recent: std::collections::VecDeque::new(), left: Vec::new(), right: Vec::new(), gains: Vec::new(), gains_out: Vec::new(), gains_in: Vec::new(), mixed: Vec::new(), out: Vec::new(), deck_taps: Vec::new(), deck_held: VecDeque::new() }
    }

    fn taps_wanted(&self) -> bool {
        self.link.taps.load(Ordering::Relaxed)
    }

    /// Notes the decks' own sound for the block about to be delivered: `left` on deck `a` and `right` on deck `b`
    /// (either may be absent), taken before Auto DJ's levels and fades.
    fn tap_decks(&mut self, frames: usize, a: Option<usize>, b: Option<usize>) {
        self.deck_taps.clear();
        if !self.taps_wanted() {
            return;
        }
        for i in 0..frames {
            let mut f = [[0.0; 2]; 2];
            if let Some(d) = a {
                f[d.min(1)] = [self.left.get(i * 2).copied().unwrap_or(0.0), self.left.get(i * 2 + 1).copied().unwrap_or(0.0)];
            }
            if let Some(d) = b {
                let r = [self.right.get(i * 2).copied().unwrap_or(0.0), self.right.get(i * 2 + 1).copied().unwrap_or(0.0)];
                f[d.min(1)] = [f[d.min(1)][0] + r[0], f[d.min(1)][1] + r[1]];
            }
            self.deck_taps.push(f);
        }
    }

    fn choice(&self) -> Choice {
        *lock(&self.link.choice)
    }

    /// The deck the track now on is on: the first track is on A, the next on B, and so on.
    fn deck(&self) -> u8 {
        (self.swaps.wrapping_sub(1) % 2) as u8
    }

    /// Still doing something after being turned off: a transition to finish, a level to bring back, sound held.
    fn busy(&self) -> bool {
        self.outgoing.is_some() || self.morph.is_some() || self.limiter.holding() > 0 || (self.gain - 1.0).abs() > 1e-6 || (self.gain_want - 1.0).abs() > 1e-6
    }

    /// What's known of a file: kept once given, asked of the shelf (without waiting) until then.
    fn analysis(&mut self, file: &str) -> Option<Arc<Analysis>> {
        // The person has changed something by hand: what was kept is looked at again.
        let edits = self.link.shelf.edits.load(Ordering::Relaxed);
        if edits != self.edits_seen {
            self.edits_seen = edits;
            self.known.clear();
            self.levelled_for = None;
        }
        if let Some(a) = self.known.get(file) {
            return Some(a.clone());
        }
        let a = self.link.shelf.peek(file)?;
        self.known.insert(file.to_string(), a.clone());
        Some(a)
    }

    /// The album a file belongs to: its tags' if analysed, else its folder.
    fn album_of(&mut self, file: &str) -> String {
        self.analysis(file).map_or_else(|| crate::autodj_store::folder_key(file), |a| a.album_key())
    }

    /// Moves the gain a block's worth towards the one wanted, keeping each frame's in `gains`.
    fn step_gains(&mut self, frames: usize) {
        self.gains.clear();
        let step = (1.0 / (self.slew * self.rate as f32).max(1.0)).min(1.0);
        for _ in 0..frames {
            self.gain += (self.gain_want - self.gain) * step;
            // Close enough to hear no difference (a thousandth of a decibel), it's there: in f32 the last
            // steps would be too small to add.
            if (self.gain - self.gain_want).abs() < 1e-4 {
                self.gain = self.gain_want;
            }
            self.gains.push(self.gain);
        }
    }

    /// Puts mixed frames through the limiter and into the queue, saying where the track shown is.
    fn deliver(&mut self, ring: &Mutex<Ring>, at: Place) {
        self.out.clear();
        let holding_before = self.limiter.holding();
        self.limiter.process(&self.mixed, &mut self.out);
        let held = self.limiter.holding() as f64 / f64::from(self.rate.max(1));
        let mut ring = lock(ring);
        if self.taps_wanted() {
            // The decks' sound is held back as long as the limiter holds the mix's, so the two stay in step.
            if self.deck_held.len() != holding_before {
                self.deck_held.clear();
                self.deck_held.resize(holding_before, [[0.0; 2]; 2]);
            }
            self.deck_taps.resize(self.mixed.len(), [[0.0; 2]; 2]);
            self.deck_held.extend(self.deck_taps.drain(..));
            // Out of step (just switched on, or the plain way delivered some), the decks start again in step, silent
            // until the sound waiting is played.
            if ring.decks.len() != ring.frames.len() {
                let len = ring.frames.len();
                ring.decks.clear();
                ring.decks.resize(len, [[0.0; 2]; 2]);
            }
            for _ in 0..self.out.len() {
                let f = self.deck_held.pop_front().unwrap_or([[0.0; 2]; 2]);
                ring.decks.push_back(f);
            }
        } else {
            self.deck_held.clear();
        }
        ring.frames.extend(self.out.iter().copied());
        ring.at = Place { seconds: (at.seconds - held).max(0.0), ..at };
        // The analysis waits while the player is short of sound (under half of what it keeps ready).
        let short = self.on && (ring.frames.len() as f32) < self.rate as f32 * READY_SECONDS / 2.0;
        self.link.shelf.short.store(short, Ordering::Relaxed);
    }

    /// Lets out what the limiter holds (the list has ended, or Auto DJ has been turned off).
    fn flush(&mut self, ring: &Mutex<Ring>) {
        self.out.clear();
        self.limiter.flush(&mut self.out);
        let mut ring = lock(ring);
        if self.taps_wanted() && ring.decks.len() == ring.frames.len() {
            for _ in 0..self.out.len() {
                let f = self.deck_held.pop_front().unwrap_or([[0.0; 2]; 2]);
                ring.decks.push_back(f);
            }
        }
        self.deck_held.clear();
        ring.frames.extend(self.out.iter().copied());
    }
}

impl Feeder {
    /// The file the list goes into next, if there's one to mix into: none at the end of a list that doesn't loop, for
    /// a track that repeats by itself, or at the end of a shuffled list that loops (its next order isn't made yet,
    /// so the next track follows straight on there).
    fn peek_next(&self) -> Option<usize> {
        if self.loops_by_itself() || self.order.is_empty() {
            return None;
        }
        if self.at + 1 < self.order.len() {
            Some(self.order[self.at + 1])
        } else if self.spec.looping && !self.spec.shuffle {
            Some(self.order[0])
        } else {
            None
        }
    }

    /// Auto DJ's step: the track playing (at its level) until the next transition, then both decks mixed as the plan
    /// says, through the limiter. The analysis is only ever asked, never waited for.
    fn step_mixed(&mut self, desk: &mut Desk, ring: &Mutex<Ring>, frames: usize, choice: Choice) {
        self.sync();
        let on = choice.mode != Mode::Off;
        desk.limiter.set_ceiling(if choice.level { crate::autodj::CEILING_LEVELLED } else { crate::autodj::CEILING_PLAIN });
        if self.order.is_empty() {
            desk.flush(ring);
            lock(ring).finished = true;
            return;
        }
        let mut fresh = false;
        if self.source.is_none() {
            let trim = std::mem::take(&mut desk.trim_next) && matches!(choice.mode, Mode::Radio | Mode::Smooth | Mode::Dj | Mode::Club | Mode::Crazy);
            if !self.open_current(ring) {
                if lock(ring).finished {
                    desk.flush(ring);
                }
                return;
            }
            fresh = true;
            desk.morph = None;
            desk.swaps = desk.swaps.wrapping_add(1);
            desk.length = self.source.as_ref().and_then(|s| s.about().seconds);
            desk.levelled_for = None;

            if trim
                && let Some(a) = desk.analysis(&self.current)
                && let Some(source) = self.source.as_mut()
            {
                let start = a.sound_start();
                if start.confidence >= 60 && start.value > 0.05 {
                    source.seek(start.value - 0.02);
                }
            }
        }
        if on
            && desk.analyst.is_none()
            && let Some(stop) = desk.lane_stop.clone()
        {
            desk.analyst = Some(desk.link.shelf.start(self.open.clone(), self.rate, stop));
        }
        if on {
            self.ask_for_analysis(desk);
        }
        desk.on = on;
        self.level(desk, &choice);
        if fresh {
            // A track starting starts at its own level.
            desk.gain = desk.gain_want;
        }
        if desk.outgoing.is_some() {
            self.mix_transition(desk, ring, frames);
            return;
        }
        let rate = f64::from(self.rate);
        let now = self.source.as_ref().map_or(0.0, |s| s.place().0);
        // A track still easing back to its own tempo after a beatmatch is played at the speed that gives.
        let speed = self.ease(desk);
        let next = if on { self.next_plan(desk, &choice, speed) } else { None };
        {
            let mut ring = lock(ring);
            ring.coming = next.as_ref().filter(|(_, p)| p.mix_at - now <= DJ_SAY_SECONDS).map(|(_, p)| (p.kind, p.mix_at));
            ring.dj = on.then(|| DjNow { deck: desk.deck(), file: self.current.clone(), position: now, length: desk.length, next: next.clone(), going: None });
        }
        let mut todo = frames;
        if let Some((file, plan)) = next {
            // The track's own seconds to go, at the speed it plays at, are that many frames.
            let until = ((plan.mix_at - now) * rate / speed).round();
            if until < 1.0 {
                if self.begin_transition(desk, ring, file, plan.from(now), &choice, speed) {
                    self.mix_transition(desk, ring, frames);
                    return;
                }
            } else {
                todo = todo.min(until as usize);
            }
        }
        // The track alone, at its level.
        let Some(source) = self.source.as_mut() else { return };
        desk.left.clear();
        desk.left.resize(todo * 2, 0.0);
        source.render(&mut desk.left);
        let (seconds, order, row) = source.place();
        let ended = source.ended();
        // A deck's equaliser, left in after a transition that moved it, is let out of the sound again, flat.
        let d = desk.deck() as usize;
        if !desk.eq[d].idle() {
            desk.eq[d].engage(false);
            desk.eq[d].run(&mut desk.left, |_| [1.0; 3]);
        }
        if choice.mode == Mode::Crazy {
            let keep = (f64::from(self.rate) * crate::autodj_fx::RECENT_SECONDS) as usize;
            desk.recent.extend(desk.left.as_chunks::<2>().0.iter().copied());
            let extra = desk.recent.len().saturating_sub(keep);
            desk.recent.drain(..extra);
        } else if !desk.recent.is_empty() {
            desk.recent.clear();
        }
        if let Some(m) = desk.morph.as_mut() {
            m.advance(todo as f64 / f64::from(self.rate));
        }
        desk.step_gains(todo);
        desk.tap_decks(todo, Some(d), None);
        desk.mixed.clear();
        desk.mixed.extend(desk.left.as_chunks::<2>().0.iter().zip(&desk.gains).map(|(f, g)| [f[0] * g, f[1] * g]));
        desk.deliver(ring, Place { file: self.current.clone(), seconds, order, row });
        if ended && !self.ended_mixed(desk, ring) {
            return;
        }
        // Turned off: once the level is back to the track's own and no transition is under way, the limiter lets go
        // and LimAmp plays on as it always did.
        if !on && desk.outgoing.is_none() && desk.gain == 1.0 && desk.gain_want == 1.0 {
            desk.flush(ring);
            let mut ring = lock(ring);
            ring.coming = None;
            ring.dj = None;
        }
    }

    /// The playing track has ended with nothing mixed into it (its length wasn't known, or there was no next to go
    /// into): on as the list goes. False when the list has finished.
    fn ended_mixed(&mut self, desk: &mut Desk, ring: &Mutex<Ring>) -> bool {
        if self.spec.repeat_one {
            self.source = None;
        } else if self.advance() {
            desk.trim_next = true;
        } else {
            desk.flush(ring);
            lock(ring).finished = true;
            return false;
        }
        true
    }

    /// Tells the shelf what's wanted when the list moves: the track playing, the next two, then the rest in the order
    /// they'll play.
    fn ask_for_analysis(&self, desk: &mut Desk) {
        let n = self.order.len();
        let key = (self.at, n, self.spec.files[self.order[(self.at + 1) % n]].clone());
        if desk.asked.as_ref() == Some(&key) {
            return;
        }
        let mut seen = std::collections::HashSet::new();
        let files: Vec<String> = (0..n).map(|k| self.spec.files[self.order[(self.at + k) % n]].clone()).filter(|f| seen.insert(f.clone())).collect();
        if desk.link.shelf.want(files) {
            desk.asked = Some(key);
        }
    }

    /// Works out the playing track's level: when it starts, and again when its analysis comes in or the choice
    /// changes (slowly when the analysis came late, so the change isn't heard as a jump).
    fn level(&self, desk: &mut Desk, choice: &Choice) {
        let known = desk.analysis(&self.current);
        let key = (self.current.clone(), choice.mode, choice.level, known.is_some());
        if desk.levelled_for.as_ref() == Some(&key) {
            return;
        }
        let late = desk.levelled_for.as_ref().is_some_and(|(f, m, l, k)| *f == key.0 && *m == key.1 && *l == key.2 && !k);
        let db = if choice.mode == Mode::Off {
            0.0
        } else {
            let album = if choice.mode == Mode::Album && choice.level { self.album_loudness(desk) } else { None };
            crate::autodj::gain_db(choice, known.as_deref(), album)
        };
        desk.gain_want = crate::autodj::linear(db);
        desk.slew = if late { DJ_LATE_GAIN_SECONDS } else { DJ_GAIN_SECONDS };
        desk.levelled_for = Some(key);
    }

    /// The loudness of the album the playing track is on: its run of tracks in the list that share its album.
    fn album_loudness(&self, desk: &mut Desk) -> Option<f64> {
        let file_at = |i: usize| self.spec.files[self.order[i]].clone();
        let key = desk.album_of(&file_at(self.at));
        let mut first = self.at;
        while first > 0 && desk.album_of(&file_at(first - 1)) == key {
            first -= 1;
        }
        let mut members = Vec::new();
        for i in first..self.order.len() {
            let file = file_at(i);
            if desk.album_of(&file) != key {
                break;
            }
            if let Some(a) = desk.analysis(&file) {
                members.push(a);
            }
        }
        crate::autodj::album_loudness(&members.iter().map(|a| a.as_ref()).collect::<Vec<_>>())
    }

    /// The next transition: into which file, and how.
    fn next_plan(&self, desk: &mut Desk, choice: &Choice, speed: f64) -> Option<(String, Plan)> {
        let next = self.peek_next()?;
        let file = self.spec.files[next].clone();
        if desk.failed_next.as_ref() == Some(&file) {
            return None;
        }
        let (a, b) = (desk.analysis(&self.current), desk.analysis(&file));
        let same_album = desk.album_of(&self.current) == desk.album_of(&file);
        let (out, inc) = (crate::autodj::Track { analysis: a.as_deref(), seconds: desk.length }, crate::autodj::Track { analysis: b.as_deref(), seconds: None });
        let mut plan = crate::autodj::plan_at_speed(choice, out, inc, same_album, speed)?;
        // The outgoing track may still be easing its tempo back: what it will be when the transition comes is what
        // the next track is matched to.
        if matches!(choice.mode, Mode::Dj | Mode::Club | Mode::Crazy)
            && let Some(m) = desk.morph
        {
            let now = self.source.as_ref().map_or(0.0, |s| s.place().0);
            let later = m.speed_after((plan.mix_at - now).max(0.0) / speed);
            if (later - speed).abs() > 0.0005 {
                plan = crate::autodj::plan_at_speed(choice, out, inc, same_album, later)?;
            }
        }
        Some((file, plan))
    }

    /// The speed the playing track plays at now, set on it: its own (1) unless it is easing back to its own tempo
    /// after a beatmatch.
    fn ease(&mut self, desk: &mut Desk) -> f64 {
        let speed = match desk.morph {
            Some(m) if !m.done() => m.speed(),
            _ => {
                desk.morph = None;
                1.0
            }
        };
        if let Some(source) = self.source.as_mut()
            && (source.speed() - speed).abs() > 1e-12
        {
            source.set_speed(speed);
        }
        speed
    }

    /// Starts the next track on the second deck: the list moves on to it, and the one playing becomes the one going
    /// out. False (and the list left as it is) when the next can't be opened.
    fn begin_transition(&mut self, desk: &mut Desk, ring: &Mutex<Ring>, file: String, plan: Plan, choice: &Choice, out_speed: f64) -> bool {
        let path = Path::new(&file);
        let opened = if path.is_file() { (self.open)(path, self.rate, None) } else { Err(crate::i18n::tf!("{file} is missing.")) };
        let mut incoming = match opened {
            Ok(source) => source,
            Err(_) => {
                let mut ring = lock(ring);
                if !ring.skipped.contains(&file) {
                    ring.skipped.push(file.clone());
                }
                desk.failed_next = Some(file);
                return false;
            }
        };
        let Some(going) = self.source.take() else { return false };
        incoming.loop_by_itself(false);
        if plan.in_start > 0.0 {
            incoming.seek(plan.in_start);
        }
        // A beatmatched transition plays the incoming track through the stretcher, at the speed that makes its beats
        // as long as the outgoing track's, and keeps them on the outgoing track's.
        let locked = plan.beat.and_then(|beat| {
            let (out_grid, in_grid) = (crate::autodj_beats::Grid::of(desk.analysis(&self.current)?.as_ref())?, crate::autodj_beats::Grid::of(desk.analysis(&file)?.as_ref())?.scaled(beat.factor));
            Some(Lock::new(out_grid, in_grid, plan.mix_at, plan.in_start))
        });
        if let (Some(beat), Some(_)) = (plan.beat, &locked) {
            let way = desk.analysis(&self.current).zip(desk.analysis(&file)).map(|(from, to)| from.way_into(&to.hash)).unwrap_or_default();
            incoming = Box::new(Stretched::new(incoming, self.rate, beat.speed, way));
        }
        // What the decks do in this transition besides the fade (only in the modes that use them).
        let fx = crate::autodj_fx::design(choice, &plan, desk.analysis(&self.current).as_deref(), desk.analysis(&file).as_deref(), out_speed);
        let rig = crate::autodj_fx::Rig::new(&fx, &plan, self.rate, out_speed, desk.recent.make_contiguous());
        let title = incoming.title();
        let about = About { file: file.clone(), ..incoming.about() };
        let going_file = std::mem::take(&mut self.current);
        let going_gain = desk.gain;
        let going_length = desk.length;
        self.advance();
        desk.swaps = desk.swaps.wrapping_add(1);
        desk.length = about.seconds;
        self.source = Some(incoming);
        self.current = file;
        self.failed_in_a_row = 0;
        desk.failed_next = None;
        desk.levelled_for = None;
        self.level(desk, choice);
        desk.gain = desk.gain_want;
        desk.morph = None;
        let decks = [(desk.deck() as usize + 1) % 2, desk.deck() as usize];
        if fx.moves.is_some() {
            // The incoming deck's equaliser starts empty and in, so that its bass is held down from its first sound;
            // the outgoing deck's comes in over half a second.
            desk.eq[decks[1]].restart();
            desk.eq[decks[0]].engage(true);
        }
        desk.outgoing = Some(Outgoing { source: going, file: going_file, length: going_length, gain: going_gain, plan, into: 0.0, shown: false, title, about, speed: out_speed, lock: locked, fx, rig, over: false, decks });
        lock(ring).coming = None;
        true
    }

    /// A piece of a transition: the outgoing track at its gain and the plan's fade, the incoming one at its level and
    /// fade-in, added, through the limiter. The incoming track is shown from the middle; the outgoing one is let go
    /// of at the plan's end (or its own).
    fn mix_transition(&mut self, desk: &mut Desk, ring: &Mutex<Ring>, frames: usize) {
        let rate = f64::from(self.rate);
        let Some(mut out) = desk.outgoing.take() else { return };
        let Some(source) = self.source.as_mut() else { return };
        let a_now = if out.over { out.plan.out_end } else { out.source.place().0 };
        // Once the track going out is over, only an effect's tail is left to play, with the track coming in.
        let n = if out.over { frames.min(out.rig.as_ref().map_or(1, |r| r.tail_left()).max(1)) } else { frames.min(((out.plan.out_end - a_now) * rate / out.speed).ceil().max(1.0) as usize) };
        // A beatmatched incoming track is played at the speed that keeps its beats on the outgoing track's.
        if let (Some(l), false) = (&out.lock, out.over) {
            let speed = l.speed(a_now, source.place().0, out.speed);
            source.set_speed(speed);
        }
        desk.left.clear();
        desk.left.resize(n * 2, 0.0);
        if !out.over {
            out.source.render(&mut desk.left);
        }
        desk.right.clear();
        desk.right.resize(n * 2, 0.0);
        source.render(&mut desk.right);
        let (seconds, order, row) = source.place();
        let incoming_ended = source.ended();
        // The decks' equalisers, moved by the plan's moves: the bass of one is let go before the other's comes in.
        let step = out.speed / rate;
        for (k, deck) in out.decks.iter().enumerate() {
            if out.over && k == 0 {
                continue;
            }
            if !desk.eq[*deck].idle() {
                let moves = out.fx.moves;
                let buf = if k == 0 { &mut desk.left } else { &mut desk.right };
                desk.eq[*deck].run(buf, |i| match moves {
                    Some(m) if k == 0 => m.out_gains(a_now + i as f64 * step, out.speed),
                    Some(m) => m.in_gains(a_now + i as f64 * step, out.speed),
                    None => [1.0; 3],
                });
            }
        }
        desk.step_gains(n);
        desk.tap_decks(n, (!out.over).then_some(out.decks[0]), Some(out.decks[1]));
        desk.mixed.clear();
        if let Some(rig) = out.rig.as_mut() {
            desk.gains_out.clear();
            desk.gains_in.clear();
            for (i, g) in desk.gains.iter().enumerate() {
                let t = i as f64 / rate;
                desk.gains_out.push(if out.over { 0.0 } else { out.plan.out_gain(a_now + t * out.speed) * out.gain });
                desk.gains_in.push(out.plan.in_gain(out.into + t) * g);
            }
            rig.mix(&desk.left, &desk.right, &desk.gains_out, &desk.gains_in, a_now, out.over, &mut desk.mixed);
        } else {
            for (i, ((a, b), g)) in desk.left.as_chunks::<2>().0.iter().zip(desk.right.as_chunks::<2>().0).zip(&desk.gains).enumerate() {
                let t = i as f64 / rate;
                let ga = out.plan.out_gain(a_now + t * out.speed) * out.gain;
                let gb = out.plan.in_gain(out.into + t) * g;
                desk.mixed.push([a[0] * ga + b[0] * gb, a[1] * ga + b[1] * gb]);
            }
        }
        out.into += n as f64 / rate;
        let a_at = if out.over { a_now } else { a_now + n as f64 / rate * out.speed };
        let done = out.over || out.source.ended() || a_at >= out.plan.out_end - 0.5 / rate;
        if !out.shown && (a_at >= (out.plan.mix_at + out.plan.out_end) / 2.0 || done) {
            out.shown = true;
            let mut ring = lock(ring);
            ring.title = std::mem::take(&mut out.title);
            ring.about = std::mem::take(&mut out.about);
        }
        let fx = crate::autodj_fx::View {
            effect: out.fx.effect,
            out: out.fx.moves.map(|_| desk.eq[out.decks[0]].gains()),
            inc: out.fx.moves.map(|_| desk.eq[out.decks[1]].gains()),
        };
        lock(ring).dj = Some(DjNow { deck: desk.deck(), file: self.current.clone(), position: seconds, length: desk.length, next: None, going: Some(Going { out_file: out.file.clone(), out_position: a_at, out_length: out.length, plan: out.plan, into: out.into, fx }) });
        let place = if out.shown {
            Place { file: self.current.clone(), seconds, order, row }
        } else {
            let (s, o, r) = out.source.place();
            Place { file: out.file.clone(), seconds: s, order: o, row: r }
        };
        desk.deliver(ring, place);
        let newly_over = done && !out.over;
        if newly_over && out.lock.is_some() {
            // The incoming track's tempo, still the outgoing's, eases back to its own.
            desk.morph = Morph::from(self.source.as_ref().map_or(1.0, |s| s.speed()));
        }
        out.over = done;
        let ringing = out.over && out.rig.as_ref().is_some_and(|r| r.tail_left() > 0);
        if !out.over || ringing {
            // An incoming track shorter than its transition plays out in silence until the one going out is done,
            // and the list moves on from it after.
            desk.outgoing = Some(out);
        } else {
            // The deck that went out lets go of its equaliser.
            desk.eq[out.decks[0]] = crate::autodj_fx::Eq3::new(self.rate);
            if incoming_ended {
                self.ended_mixed(desk, ring);
            }
        }
    }
}

/// What a mix rendered to memory says besides its sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mixed {
    /// Where each track is first heard, in seconds into the mix: the moment LimAmp's title would change to it (the
    /// middle of a transition into it).
    pub starts: Vec<(String, f64)>,
    /// Files that couldn't be opened and were left out.
    pub skipped: Vec<String>,
    /// How long the mix is.
    pub seconds: f64,
    /// It was stopped at the longest asked for, with tracks still to come.
    pub cut: bool,
}

/// Mixes a playlist as Auto DJ plays it in LimAmp's lane, but as fast as it can be made and handed to `sink` in pieces:
/// the lane's own `Feeder` is run, stepped as the lane steps it, so that what is made is what is heard (the person's
/// volume, LimAmp's equaliser and balance come after the lane, and are not in it). The shelf should already hold
/// each track's analysis, as the feeder only ever looks at the shelf and never waits for it. `stop` is asked between
/// pieces (None is returned if it says so); `progress` is told the seconds made so far. At most `most` seconds are
/// made.
#[allow(clippy::too_many_arguments)]
pub fn render_mix(files: &[String], choice: Choice, open: &Opener, shelf: &Arc<Shelf>, rate: u32, most: f64, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(f64), sink: &mut dyn FnMut(&[[f32; 2]])) -> Option<Mixed> {
    let music = Music { files: files.to_vec(), shuffle: false, looping: false, repeat_one: false, volume: 100, requests: Vec::new() };
    let mut feeder = Feeder::new(music.clone(), Arc::new(Mutex::new(Live::of(&music))), rate, None, open.clone(), 1);
    feeder.dj = Some(Desk::new(DjLink { choice: Arc::new(Mutex::new(choice)), shelf: shelf.clone(), taps: Arc::new(AtomicBool::new(false)) }, rate, None));
    let ring = Mutex::new(Ring::default());
    let mut mixed = Mixed::default();
    let mut total = 0usize;
    let mut last: Option<(String, f64)> = None;
    // Steps that made nothing, to give up on a list none of which can be played.
    let mut idle = 0;
    let rate_f = f64::from(rate.max(1));
    loop {
        if stop() {
            return None;
        }
        feeder.step(&ring, CHUNK);
        let (frames, finished, at) = {
            let mut ring = lock(&ring);
            let frames: Vec<[f32; 2]> = ring.frames.drain(..).collect();
            (frames, ring.finished, ring.at.clone())
        };
        if frames.is_empty() {
            idle += 1;
        } else {
            idle = 0;
            // A new track is heard when the place's file changes, or goes back in time (the same file twice running).
            if !at.file.is_empty() && last.as_ref().is_none_or(|(f, s)| *f != at.file || at.seconds + 1.0 < *s) {
                mixed.starts.push((at.file.clone(), total as f64 / rate_f));
            }
            last = Some((at.file, at.seconds));
            total += frames.len();
            sink(&frames);
            progress(total as f64 / rate_f);
        }
        if finished || idle > 10_000 {
            break;
        }
        if total as f64 > most * rate_f {
            mixed.cut = true;
            break;
        }
    }
    mixed.seconds = total as f64 / rate_f;
    mixed.skipped = lock(&ring).skipped.clone();
    Some(mixed)
}

/// One theme's music, playing, fading in or fading out.
struct Lane {
    name: String,
    spec: Music,
    ring: Arc<Mutex<Ring>>,
    stop: Arc<AtomicBool>,
    skip: Arc<AtomicBool>,
    back: Arc<AtomicBool>,
    /// A time to go to, in milliseconds and one more (so that 0 says there's none).
    seek: Arc<AtomicU64>,
    /// Shuffle and repeat as they are now, which the feeder follows without starting again.
    live: Arc<Mutex<Live>>,
    /// How present it is: 0 is silent, 1 is at its level. The crossfade moves this in a straight line, and the
    /// gain follows a quarter of a sine, so that the two themes' powers add up to one all the way.
    presence: f32,
    target: f32,
    /// Fading out quickly, its thread already stopped.
    quick: bool,
    /// The volume it's at now, moving to the one wanted.
    level: f32,
}

impl Lane {
    fn start(name: &str, spec: &Music, rate: u32, resume: Option<Place>, open: &Opener, level: f32, threaded: bool, dj: Option<DjLink>) -> (Lane, Option<Feeder>) {
        let ring = Arc::new(Mutex::new(Ring::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let skip = Arc::new(AtomicBool::new(false));
        let back = Arc::new(AtomicBool::new(false));
        let seek = Arc::new(AtomicU64::new(0));
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) ^ (name.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let live = Arc::new(Mutex::new(Live::of(spec)));
        let mut feeder = Feeder::new(spec.clone(), live.clone(), rate, resume, open.clone(), seed);
        feeder.dj = dj.map(|link| Desk::new(link, rate, threaded.then(|| stop.clone())));
        let lane = Lane { name: name.to_string(), spec: spec.clone(), ring, stop, skip, back, seek, live, presence: 0.0, target: 1.0, quick: false, level };
        if threaded {
            lane.spawn(feeder, rate);
            (lane, None)
        } else {
            (lane, Some(feeder))
        }
    }

    fn spawn(&self, mut feeder: Feeder, rate: u32) {
        let (ring, stop, skip, back, seek) = (self.ring.clone(), self.stop.clone(), self.skip.clone(), self.back.clone(), self.seek.clone());
        let ready = (rate as f32 * READY_SECONDS) as usize;
        // A thread that can't be made leaves the lane silent: nothing else depends on it.
        let _ = std::thread::Builder::new().name("theme-music".into()).spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if skip.swap(false, Ordering::Relaxed) {
                    feeder.skip_track();
                    lock(&ring).clear();
                }
                if back.swap(false, Ordering::Relaxed) {
                    feeder.back_track();
                    lock(&ring).clear();
                }
                let to = seek.swap(0, Ordering::Relaxed);
                if to > 0 {
                    feeder.seek_to(&ring, (to - 1) as f64 / 1000.0);
                }
                let (waiting, finished) = {
                    let ring = lock(&ring);
                    (ring.frames.len(), ring.finished)
                };
                if finished {
                    break;
                }
                if waiting < ready {
                    feeder.step(&ring, CHUNK);
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        });
    }

    /// Where it's been heard to, as nearly as the queue's length lets it be said.
    fn place(&self, rate: u32) -> Place {
        let ring = lock(&self.ring);
        let mut place = ring.at.clone();
        place.seconds = (place.seconds - ring.frames.len() as f64 / f64::from(rate.max(1))).max(0.0);
        place
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Feeder {
    /// Moves the track on now to a time, and says in the ring that that's where it is, as the waiting sound (which
    /// is cleared by the caller) no longer shows where it was.
    fn seek_to(&mut self, ring: &Mutex<Ring>, seconds: f64) {
        if let Some(desk) = self.dj.as_mut() {
            desk.limiter.reset();
            // In a transition, before its middle, the track shown is the one going out: that's the one sought in.
            if let Some(out) = desk.outgoing.take()
                && !out.shown
            {
                self.at = if self.at == 0 { self.order.len().saturating_sub(1) } else { self.at - 1 };
                self.source = Some(out.source);
                self.current = out.file;
                desk.gain = out.gain;
                desk.gain_want = out.gain;
            }
        }
        if let Some(source) = self.source.as_mut() {
            source.seek(seconds);
            let (now, order, row) = source.place();
            let mut ring = lock(ring);
            ring.clear();
            ring.at.seconds = now;
            ring.at.order = order;
            ring.at.row = row;
        }
    }

    /// Goes on to the next track at once.
    fn skip_track(&mut self) {
        if let Some(desk) = self.dj.as_mut() {
            desk.limiter.reset();
            // In a transition, before its middle, the next track is the one coming in: it starts afresh.
            if desk.outgoing.take().is_some_and(|o| !o.shown) {
                self.source = None;
                self.resume = None;
                self.failed_in_a_row = 0;
                return;
            }
        }
        if !self.advance() {
            self.at = 0;
        }
        self.resume = None;
        self.failed_in_a_row = 0;
    }

    /// Back: to the start of this track if it's a few seconds in, as a CD player does, or else to the track before
    /// (round to the last from the first).
    fn back_track(&mut self) {
        if let Some(desk) = self.dj.as_mut() {
            desk.limiter.reset();
            // In a transition, before its middle, the track shown is the one going out: back starts it again.
            if desk.outgoing.take().is_some_and(|o| !o.shown) {
                self.at = if self.at == 0 { self.order.len().saturating_sub(1) } else { self.at - 1 };
                self.source = None;
                self.resume = None;
                self.failed_in_a_row = 0;
                return;
            }
        }
        let into = self.source.as_ref().map_or(0.0, |s| s.place().0);
        if into < RESTART_SECONDS && !self.order.is_empty() {
            self.at = if self.at == 0 { self.order.len() - 1 } else { self.at - 1 };
        }
        self.source = None;
        self.resume = None;
        self.failed_in_a_row = 0;
    }
}

/// What the person has asked of the mixer as a whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Overall volume, 0 to 1.
    pub volume: f32,
    /// How long a crossfade takes, in seconds.
    pub fade: f32,
    /// Other sound is playing, so it's quieter.
    pub ducked: bool,
    pub paused: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { volume: 0.6, fade: 2.0, ducked: false, paused: false }
    }
}

pub struct Mixer {
    rate: u32,
    lanes: Vec<Lane>,
    settings: Settings,
    /// How much of the sound is let through by pausing: it fades to 0 and back, so that stopping doesn't click.
    pause_gain: f32,
    /// The theme in front, if it has music.
    front: Option<String>,
    /// Where each theme's music was left, for the ones not playing.
    places: HashMap<String, Place>,
    open: Opener,
    /// Whether each lane gets a thread; the tests turn this off and fill the queues themselves.
    threaded: bool,
    feeders: Vec<(String, Feeder)>,
    /// LimAmp's equaliser and balance, applied to what its lane plays, and the sound the visualiser looks at.
    eq: crate::limamp_eq::Equaliser,
    balance: f32,
    tap: Arc<Mutex<crate::limamp_vis::Tap>>,
    /// LimAmp's Auto DJ: what's chosen for the list playing, and what's known of its tracks.
    dj_choice: Arc<Mutex<Choice>>,
    shelf: Arc<Shelf>,
    /// Each deck's own sound is wanted (a DJ routing plays, and cues it).
    taps: Arc<AtomicBool>,
}

impl Mixer {
    pub fn new(rate: u32, open: Opener) -> Mixer {
        Mixer { rate: rate.max(8000), lanes: Vec::new(), settings: Settings::default(), pause_gain: 1.0, front: None, places: HashMap::new(), open, threaded: true, feeders: Vec::new(), eq: crate::limamp_eq::Equaliser::new(rate), balance: 0.0, tap: Arc::new(Mutex::new(crate::limamp_vis::Tap::default())), dj_choice: Arc::new(Mutex::new(Choice::default())), shelf: Shelf::new(crate::autodj_store::folder()), taps: Arc::new(AtomicBool::new(false)) }
    }

    /// LimAmp's Auto DJ, as chosen for the list it plays. Its lane follows a change at once, mid-track; no other
    /// lane ever uses it.
    pub fn set_autodj(&mut self, choice: Choice) {
        let mut now = lock(&self.dj_choice);
        if *now != choice {
            *now = choice;
        }
    }

    /// LimAmp's Auto DJ, as last told.
    #[cfg(test)]
    pub fn autodj(&self) -> Choice {
        *lock(&self.dj_choice)
    }

    /// What Auto DJ knows of the tracks.
    pub fn shelf(&self) -> Arc<Shelf> {
        self.shelf.clone()
    }

    /// A mixer for the tests, with no threads: the queues are filled by `pump`.
    #[cfg(test)]
    fn unthreaded(rate: u32, open: Opener) -> Mixer {
        Mixer { threaded: false, ..Mixer::new(rate, open) }
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.rate = rate.max(8000);
        self.eq.set_rate(self.rate);
        lock(&self.tap).rate = self.rate;
    }

    /// LimAmp's equaliser and balance (-1 left to 1 right), which its lane's sound goes through.
    pub fn set_limamp(&mut self, eq: &crate::limamp_eq::Settings, balance: f32) {
        self.eq.set(eq);
        self.balance = balance.clamp(-1.0, 1.0);
    }

    /// What the visualiser looks at.
    pub fn tap(&self) -> Arc<Mutex<crate::limamp_vis::Tap>> {
        self.tap.clone()
    }

    /// Plays the lane `name` again from `place`: the one playing (if any) leaves in a moment, a new one starts there.
    pub fn restart_at(&mut self, name: &str, place: Place) {
        if let Some(i) = self.lanes.iter().position(|l| l.name == name && !l.quick) {
            self.retire_quickly(i);
        }
        self.places.insert(name.to_string(), place);
    }

    pub fn set_places(&mut self, places: HashMap<String, Place>) {
        self.places = places;
    }

    #[cfg(test)]
    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn configure(&mut self, settings: Settings) {
        self.settings = settings;
    }

    /// Whether a long pause (Auto DJ's) is fading the sound out now: paused, but not yet silent.
    pub fn pause_fading(&self) -> bool {
        self.settings.paused && self.pause_gain > 0.0 && self.pause_is_long()
    }

    /// A pause that is fading out is finished at once: pressing Pause again while it fades.
    pub fn pause_now(&mut self) {
        if self.settings.paused {
            self.pause_gain = 0.0;
        }
    }

    /// LimAmp's music with Auto DJ on is paused and started with a long fade (the other lanes keep the short one).
    fn pause_is_long(&self) -> bool {
        self.front.as_deref() == Some(LIMAMP_LANE) && lock(&self.dj_choice).mode != Mode::Off
    }

    /// How many tracks are being decoded now.
    #[cfg(test)]
    pub fn decoding(&self) -> usize {
        self.lanes.iter().filter(|l| !l.quick && !lock(&l.ring).finished).count()
    }

    pub fn is_idle(&self) -> bool {
        self.lanes.is_empty()
    }

    /// Whether the music made for `name` is still sounding or about to: not run out, not on its way out.
    pub fn is_playing(&self, name: &str) -> bool {
        self.lanes.iter().any(|l| l.name == name && !l.quick && l.target > 0.0 && { let ring = lock(&l.ring); !(ring.finished && ring.frames.is_empty()) })
    }

    /// Lets go of where `name`'s music was left, so that it starts from its first track next time.
    pub fn forget_place(&mut self, name: &str) {
        self.places.remove(name);
    }

    /// Where every theme's music is: those not playing, and those that are, as far as they've been heard.
    pub fn places(&self) -> HashMap<String, Place> {
        let mut places = self.places.clone();
        for lane in &self.lanes {
            places.insert(lane.name.clone(), lane.place(self.rate));
        }
        places
    }

    /// The track playing for the theme in front: its name, and whether there's more to come.
    pub fn now_playing(&self) -> Option<Now> {
        let front = self.front.as_ref()?;
        let lane = self.lanes.iter().find(|l| &l.name == front && !l.quick)?;
        let ring = lock(&lane.ring);
        if ring.finished && ring.frames.is_empty() || ring.title.is_empty() {
            return None;
        }
        // As far as it's been heard: what's made, less what's still waiting.
        let heard = (ring.at.seconds - ring.frames.len() as f64 / f64::from(self.rate.max(1))).max(0.0);
        Some(Now { about: ring.about.clone(), heard, coming: ring.coming.map(|(kind, at)| (kind, (at - heard).max(0.0))) })
    }

    /// What LimAmp's Auto DJ is doing, as heard (not as made, a little ahead): None when it's off, or LimAmp isn't the
    /// theme in front.
    pub fn dj_view(&self) -> Option<DjView> {
        let front = self.front.as_ref()?;
        let lane = self.lanes.iter().find(|l| &l.name == front && !l.quick && l.name == LIMAMP_LANE)?;
        let ring = lock(&lane.ring);
        let now = ring.dj.clone()?;
        if ring.finished && ring.frames.is_empty() {
            return None;
        }
        let lag = ring.frames.len() as f64 / f64::from(self.rate.max(1));
        let heard = |made: f64| (made - lag).max(0.0);
        let position = heard(now.position);
        let next = now.next.map(|(file, plan)| (file, plan, (plan.mix_at - position).max(0.0)));
        let going = now.going.as_ref().map(|g| {
            let length = if g.plan.fade_in > 0.0 { g.plan.fade_in } else { (g.plan.out_end - g.plan.mix_at).max(0.001) };
            (g.out_file.clone(), g.plan, (((g.into - lag) / length).clamp(0.0, 1.0)) as f32)
        });
        let own = f32::from(now.deck);
        let crossfader = going.as_ref().map_or(own, |(_, _, progress)| (1.0 - own) + (own - (1.0 - own)) * progress);
        Some(DjView { deck: now.deck, file: now.file, position, length: now.length, next, out_position: now.going.as_ref().map_or(0.0, |g| heard(g.out_position)), out_length: now.going.as_ref().and_then(|g| g.out_length), going, crossfader, fx: now.going.as_ref().map(|g| g.fx).unwrap_or_default() })
    }

    /// Preview: goes to `lead` seconds before the next transition begins, to hear it. Nothing happens (false) when
    /// there's no transition to come, one is going on already, or it's nearer than that.
    pub fn preview_next(&mut self, lead: f64) -> bool {
        let Some(view) = self.dj_view() else { return false };
        let Some((_, plan, _)) = view.next else { return false };
        let to = (plan.mix_at - lead).max(0.0);
        if view.going.is_some() || to <= view.position {
            return false;
        }
        self.seek(to);
        true
    }

    /// Goes to a time in the track of the theme in front, and plays from there at once.
    pub fn seek(&mut self, seconds: f64) {
        if let Some(front) = &self.front
            && let Some(lane) = self.lanes.iter().find(|l| &l.name == front)
        {
            let seconds = seconds.max(0.0);
            lane.seek.store((seconds * 1000.0) as u64 + 1, Ordering::Relaxed);
            if !self.threaded
                && let Some((_, feeder)) = self.feeders.iter_mut().find(|(n, _)| n == front)
            {
                lane.seek.store(0, Ordering::Relaxed);
                feeder.seek_to(&lane.ring, seconds);
            }
        }
    }

    /// Files in the front theme's list that couldn't be played, for the Music section to say so.
    pub fn skipped(&self) -> Vec<String> {
        self.front.as_ref().and_then(|front| self.lanes.iter().find(|l| &l.name == front)).map(|l| lock(&l.ring).skipped.clone()).unwrap_or_default()
    }

    /// Back to the start of the track of the theme in front, or (near its start) to the track before.
    pub fn back(&mut self) {
        if let Some(front) = &self.front
            && let Some(lane) = self.lanes.iter().find(|l| &l.name == front)
        {
            lane.back.store(true, Ordering::Relaxed);
            if !self.threaded
                && let Some((_, feeder)) = self.feeders.iter_mut().find(|(n, _)| n == front)
            {
                feeder.back_track();
                lock(&lane.ring).clear();
            }
        }
    }

    /// Goes on to the next track of the theme in front.
    pub fn skip(&mut self) {
        if let Some(front) = &self.front
            && let Some(lane) = self.lanes.iter().find(|l| &l.name == front)
        {
            lane.skip.store(true, Ordering::Relaxed);
            if !self.threaded
                && let Some((_, feeder)) = self.feeders.iter_mut().find(|(n, _)| n == front)
            {
                feeder.skip_track();
            }
        }
    }

    /// Makes the theme in front the one to hear: `Some` with its name and its music (which has files), or None for
    /// one with no music. The one before fades out as this one fades in; going back to one that's still fading
    /// carries on from the level it's at.
    pub fn set_front(&mut self, front: Option<(&str, &Music)>) {
        let name = front.map(|(n, _)| n.to_string());
        // A list whose files have changed starts the theme's music again (from where it was, if that track is still there).
        if let Some((n, music)) = front
            && let Some(i) = self.lanes.iter().position(|l| l.name == n && !l.quick && (l.spec.files != music.files))
        {
            let place = self.lanes[i].place(self.rate);
            self.places.insert(n.to_string(), place);
            self.retire_quickly(i);
        }
        for lane in &mut self.lanes {
            let wanted = !lane.quick && name.as_deref() == Some(lane.name.as_str());
            lane.target = if wanted { 1.0 } else { 0.0 };
            if wanted && let Some((_, music)) = front && lane.spec != *music {
                // Shuffle and repeat are handed on to the feeder: the music goes on without a break.
                *lock(&lane.live) = Live::of(music);
                lane.spec = music.clone();
            }
        }
        if let Some((n, music)) = front
            && !self.lanes.iter().any(|l| l.name == n && !l.quick)
        {
            self.make_room();
            let resume = self.places.get(n).cloned();
            let level = if n == LIMAMP_LANE { f32::from(music.volume) / 100.0 } else { self.wanted_level(music) };
            let dj = (n == LIMAMP_LANE).then(|| DjLink { choice: self.dj_choice.clone(), shelf: self.shelf.clone(), taps: self.taps.clone() });
            let (lane, feeder) = Lane::start(n, music, self.rate, resume, &self.open, level, self.threaded, dj);
            if let Some(feeder) = feeder {
                self.feeders.push((n.to_string(), feeder));
            }
            self.lanes.push(lane);
        }
        self.front = name;
    }

    /// At most two tracks are decoded: if there are two already, the quietest that's fading out is made to leave quickly.
    fn make_room(&mut self) {
        let live: Vec<usize> = (0..self.lanes.len()).filter(|&i| !self.lanes[i].quick).collect();
        if live.len() >= 2
            && let Some(&weakest) = live.iter().filter(|&&i| self.lanes[i].target == 0.0).min_by(|&&a, &&b| self.lanes[a].presence.total_cmp(&self.lanes[b].presence))
        {
            self.retire_quickly(weakest);
        }
    }

    /// Stops a lane's thread now and lets the sound it has queued fade out in a moment.
    fn retire_quickly(&mut self, index: usize) {
        let place = self.lanes[index].place(self.rate);
        self.places.insert(self.lanes[index].name.clone(), place);
        let lane = &mut self.lanes[index];
        lane.stop();
        lane.quick = true;
        lane.target = 0.0;
    }

    fn wanted_level(&self, music: &Music) -> f32 {
        self.settings.volume * f32::from(music.volume) / 100.0 * if self.settings.ducked { DUCKED } else { 1.0 }
    }

    /// The volume a lane is to be at: LimAmp has its own volume, which the theme music's doesn't change.
    fn lane_level(&self, lane: &Lane) -> f32 {
        if lane.name == LIMAMP_LANE { f32::from(lane.spec.volume) / 100.0 } else { self.settings.volume * f32::from(lane.spec.volume) / 100.0 * if self.settings.ducked { DUCKED } else { 1.0 } }
    }

    /// Fills each queue that isn't full, as its thread does (for the tests).
    #[cfg(test)]
    fn pump(&mut self) {
        let ready = (self.rate as f32 * READY_SECONDS) as usize;
        for lane in &self.lanes {
            if let Some((_, feeder)) = self.feeders.iter_mut().find(|(n, _)| *n == lane.name) {
                while !lane.quick && lock(&lane.ring).frames.len() < ready && !lock(&lane.ring).finished {
                    feeder.step(&lane.ring, CHUNK);
                }
            }
        }
    }

    /// Mixes the next `out.len() / 2` frames, left and right one after the other.
    pub fn render(&mut self, out: &mut [f32]) {
        self.render_into(out, None);
    }

    /// Asks for each deck's own sound alongside the mix (or stops asking), for a DJ routing's cueing and deck feeds.
    pub fn want_taps(&mut self, on: bool) {
        self.taps.store(on, Ordering::Relaxed);
    }

    /// Mixes a block for the DJ buses: the mix into `block.mix`, and into its strips the sound of LimAmp's player
    /// and of Auto DJ's two decks, each before its fader (the player's before its volume and pause; a deck's before
    /// Auto DJ's level and crossfade).
    pub fn render_block(&mut self, block: &mut crate::audio_bus::Block) {
        let n = block.frames;
        let [player, a, b, ..] = &mut block.strips;
        let mut taps = Taps { player: &mut player[..n], decks: [&mut a[..n], &mut b[..n]] };
        self.render_into(block.mix[..n].as_flattened_mut(), Some(&mut taps));
    }

    fn render_into(&mut self, out: &mut [f32], mut taps: Option<&mut Taps<'_>>) {
        out.fill(0.0);
        let frames = out.len() / 2;
        let rate = self.rate as f32;
        // Paused is silence that doesn't use up the queues, so it carries on from where it stopped.
        let long = self.pause_is_long();
        let pause_step = 1.0 / (if long { DJ_PAUSE_SECONDS } else { PAUSE_SECONDS } * rate);
        let pause_target = if self.settings.paused { 0.0 } else { 1.0 };
        if self.settings.paused && self.pause_gain <= 0.0 {
            return;
        }
        let fade_step = 1.0 / (self.settings.fade.max(0.05) * rate);
        let quick_step = 1.0 / (QUICK_SECONDS * rate);
        let slew = 1.0 / (LEVEL_SECONDS * rate);
        let pause_start = self.pause_gain;
        let limamp_step = 1.0 / (LIMAMP_FADE * rate);
        let wants: Vec<f32> = self.lanes.iter().map(|l| self.lane_level(l)).collect();
        let eq_on = !self.eq.is_flat();
        let balance = self.balance;
        let (left_gain, right_gain) = ((1.0 - balance).min(1.0), (1.0 + balance).min(1.0));
        let mut heard = Vec::new();
        for (lane, want) in self.lanes.iter_mut().zip(wants) {
            let is_limamp = lane.name == LIMAMP_LANE;
            let step = if lane.quick { quick_step } else if is_limamp { limamp_step } else { fade_step };
            let mut ring = lock(&lane.ring);
            let mut pause = pause_start;
            // The decks' own sound is taken only while it's in step with the mix.
            let decks_in_step = is_limamp && taps.is_some() && ring.decks.len() == ring.frames.len() && !ring.decks.is_empty();
            if !decks_in_step {
                ring.decks.clear();
            }
            for (k, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                pause = if pause < pause_target { (pause + pause_step).min(pause_target) } else { (pause - pause_step).max(pause_target) };
                lane.presence = if lane.presence < lane.target { (lane.presence + step).min(lane.target) } else { (lane.presence - step).max(lane.target) };
                lane.level += (want - lane.level) * slew.min(1.0);
                // The long fade is equal-power (a quarter of a sine), which has no corner to click at either end.
                let shaped = if long { (pause * std::f32::consts::FRAC_PI_2).sin() } else { pause };
                let gain = (lane.presence * std::f32::consts::FRAC_PI_2).sin() * lane.level * shaped;
                let mut got = ring.frames.pop_front().unwrap_or([0.0, 0.0]);
                if is_limamp {
                    if eq_on {
                        got = self.eq.process(got);
                    }
                    got = [got[0] * left_gain, got[1] * right_gain];
                    heard.push(got);
                    if let Some(t) = taps.as_deref_mut() {
                        t.player[k] = got;
                        if decks_in_step && let Some(d) = ring.decks.pop_front() {
                            t.decks[0][k] = d[0];
                            t.decks[1][k] = d[1];
                        }
                    }
                }
                frame[0] += got[0] * gain;
                frame[1] += got[1] * gain;
            }
        }
        if !heard.is_empty() {
            let mut tap = lock(&self.tap);
            for frame in heard {
                tap.push(frame);
            }
        }
        // The pause moves the same way for every lane, so it's worked out once more for the next block.
        let moved = pause_step * frames as f32;
        self.pause_gain = if self.pause_gain < pause_target { (self.pause_gain + moved).min(pause_target) } else { (self.pause_gain - moved).max(pause_target) };
        for sample in out.iter_mut() {
            *sample = sample.clamp(-1.0, 1.0);
        }
        // What has faded out of hearing is let go of, and its place kept.
        let mut i = 0;
        while i < self.lanes.len() {
            let gone = self.lanes[i].presence <= 0.0 && self.lanes[i].target == 0.0;
            if gone {
                let lane = self.lanes.remove(i);
                if !lane.quick {
                    let place = lane.place(self.rate);
                    self.places.insert(lane.name.clone(), place);
                }
                self.feeders.retain(|(n, _)| *n != lane.name);
            } else {
                i += 1;
            }
        }
    }
}

/// Where the strips' own sound goes while a block is mixed for the DJ buses.
struct Taps<'a> {
    player: &'a mut [[f32; 2]],
    decks: [&'a mut [[f32; 2]]; 2],
}

/// The speakers theme music plays through, and the stream into them.
pub struct Engine {
    pub mixer: Arc<Mutex<Mixer>>,
    stream: Option<cpal::Stream>,
    /// There's no way to play: not tried again until asked for.
    pub failed: bool,
    /// A stream made for the tests, which plays nowhere.
    open_for_tests: bool,
    /// With a DJ routing chosen, the buses' own thread plays instead of `stream` (see `audio_bus`), and the setup it
    /// was started with.
    buses: Option<crate::audio_bus::engine::Running>,
    setup_seen: u64,
    underruns_said: u64,
    underruns_when: Option<std::time::Instant>,
}

impl Default for Engine {
    fn default() -> Self {
        Engine { mixer: Arc::new(Mutex::new(Mixer::new(44_100, real_opener()))), stream: None, failed: false, open_for_tests: false, buses: None, setup_seen: 0, underruns_said: 0, underruns_when: None }
    }
}

/// LimAmp's mixer as the DJ buses' program.
struct MixerProgram(Arc<Mutex<Mixer>>);

impl crate::audio_bus::Program for MixerProgram {
    fn render(&mut self, block: &mut crate::audio_bus::Block) {
        lock(&self.0).render_block(block);
    }

    fn set_rate(&mut self, rate: u32) {
        lock(&self.0).set_rate(rate);
    }
}

impl Engine {
    pub fn is_open(&self) -> bool {
        self.stream.is_some() || self.open_for_tests || self.buses.is_some()
    }

    /// Follows a change of DJ routing made since the last look: from one DJ routing to another the buses are told
    /// (and check it themselves); to or from ordinary playback the speakers are let go of, to be opened again the new
    /// way. Also says new underruns, once a second at most, in the Output panel's words. Called each frame.
    pub fn follow_setup(&mut self) -> Option<String> {
        let (setup, generation) = crate::audio_bus::setup::current();
        if generation != self.setup_seen && !self.is_open() {
            // Another routing may open where the last wouldn't.
            self.setup_seen = generation;
            self.failed = false;
        }
        if generation != self.setup_seen && self.is_open() {
            self.setup_seen = generation;
            match (&self.buses, setup.live()) {
                (Some(b), true) => b.send(crate::audio_bus::engine::Command::Route(Box::new(setup.routing.clone()), setup.buffer_ms)),
                (None, false) => {}
                _ => {
                    self.close();
                    self.failed = false;
                }
            }
        }
        let b = self.buses.as_ref()?;
        let total = b.shared.underruns.load(Ordering::Relaxed);
        if self.underruns_when.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(10)) {
            return None;
        }
        (total > self.underruns_said).then(|| {
            self.underruns_when = Some(std::time::Instant::now());
            let new = total - self.underruns_said;
            self.underruns_said = total;
            crate::i18n::tf!("DJ audio: {count} underruns (a device ran short of sound and played a moment of silence). A bigger buffer under Settings, Sound, DJ routing helps.", count = new)
        })
    }

    /// Opens the speakers, if they aren't; the reason if they can't be. Under test, nothing is opened.
    pub fn open(&mut self) -> Result<(), String> {
        if self.is_open() {
            return Ok(());
        }
        if cfg!(test) {
            self.open_for_tests = true;
            return Ok(());
        }
        let (setup, generation) = crate::audio_bus::setup::current();
        self.setup_seen = generation;
        if setup.live() {
            // A DJ routing: the buses' thread mixes and plays, the decks' own sound fed to it for cueing.
            lock(&self.mixer).want_taps(true);
            let program = Box::new(MixerProgram(self.mixer.clone()));
            return match crate::audio_bus::engine::Running::start(Box::new(crate::audio_bus::cpal_backend::CpalBackend), program, crate::audio_bus::controls(), setup.routing, setup.buffer_ms) {
                Ok(running) => {
                    self.underruns_said = 0;
                    self.buses = Some(running);
                    Ok(())
                }
                Err(why) => {
                    lock(&self.mixer).want_taps(false);
                    Err(crate::i18n::tf!("The DJ routing couldn't start, so LimAmp is silent: {why} Choose Standard playback or other devices under Settings, Sound, DJ routing.", why = why))
                }
            };
        }
        use cpal::traits::{DeviceTrait, StreamTrait};
        use cpal::{SampleFormat, SizedSample};
        let (device, supported) = crate::sound_device::speakers(crate::i18n::tr("There's no sound device to play theme music through."))?;
        let config = supported.config();
        lock(&self.mixer).set_rate(config.sample_rate);
        let mixer = self.mixer.clone();
        fn build<T: SizedSample + cpal::FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, mixer: Arc<Mutex<Mixer>>) -> Result<cpal::Stream, String> {
            let channels = usize::from(config.channels).max(1);
            let mut scratch: Vec<f32> = Vec::new();
            device
                .build_output_stream::<T, _, _>(
                    *config,
                    move |data: &mut [T], _| {
                        scratch.resize(data.len() / channels * 2, 0.0);
                        lock(&mixer).render(&mut scratch);
                        for (frame, sample) in data.chunks_mut(channels).zip(scratch.as_chunks::<2>().0.iter()) {
                            for (channel, out) in frame.iter_mut().enumerate() {
                                *out = T::from_sample(if channel % 2 == 0 { sample[0] } else { sample[1] });
                            }
                        }
                    },
                    |_| {},
                    None,
                )
                .map_err(|e| crate::i18n::tf!("The sound device wouldn't play ({e})."))
        }
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, &config, mixer),
            SampleFormat::I16 => build::<i16>(&device, &config, mixer),
            SampleFormat::U16 => build::<u16>(&device, &config, mixer),
            SampleFormat::I32 => build::<i32>(&device, &config, mixer),
            other => Err(crate::i18n::tf!("The sound device wants samples as {other}, which Limoniter doesn't make.")),
        }?;
        stream.play().map_err(|e| crate::i18n::tf!("The sound device wouldn't start ({e})."))?;
        self.stream = Some(stream);
        Ok(())
    }

    /// Lets go of the speakers (the mixer and the places it holds stay).
    pub fn close(&mut self) {
        self.stream = None;
        self.open_for_tests = false;
        if self.buses.take().is_some() {
            lock(&self.mixer).want_taps(false);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A track of one level all through, which says where it is by the frames it's made.
    struct Steady {
        level: f32,
        frames: u64,
        length: Option<u64>,
        rate: u32,
        name: String,
    }

    impl Source for Steady {
        fn render(&mut self, out: &mut [f32]) {
            for frame in out.as_chunks_mut::<2>().0 {
                let live = self.length.is_none_or(|l| self.frames < l);
                let value = if live { self.level } else { 0.0 };
                frame[0] = value;
                frame[1] = value;
                self.frames += 1;
            }
        }

        fn place(&self) -> (f64, usize, usize) {
            (self.frames as f64 / f64::from(self.rate), (self.frames / 1000) as usize, (self.frames % 1000) as usize)
        }

        fn ended(&self) -> bool {
            self.length.is_some_and(|l| self.frames >= l)
        }

        fn title(&self) -> String {
            self.name.clone()
        }

        fn about(&self) -> About {
            About { title: self.name.clone(), artist: "Some Band".into(), seconds: Some(120.0), ..About::default() }
        }

        fn seek(&mut self, seconds: f64) {
            self.frames = (seconds * f64::from(self.rate)) as u64;
        }
    }

    const RATE: u32 = 8000;

    /// An opener whose tracks are steady at a level that depends on the file name's first letter (a is 0.5, b is
    /// 0.25...), and that notes what it's asked to open.
    fn fake(opened: Arc<Mutex<Vec<(String, f64)>>>) -> Opener {
        Arc::new(move |path: &Path, rate: u32, at: Option<&Place>| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            lock(&opened).push((name.clone(), at.map_or(0.0, |p| p.seconds)));
            let level = 0.5 / f32::from(1 + name.as_bytes()[0] - b'a');
            let frames = at.map_or(0, |p| (p.seconds * f64::from(rate)) as u64);
            Ok(Box::new(Steady { level, frames, length: (name.starts_with('s') || name.starts_with('t')).then_some(u64::from(rate) / 2), rate, name }) as Box<dyn Source>)
        })
    }

    fn files(names: &[&str]) -> Music {
        let dir = std::env::temp_dir().join(format!("limoniter-theme-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Music { files: names.iter().map(|n| {
            let path = dir.join(n);
            std::fs::write(&path, b"x").unwrap();
            path.to_string_lossy().into_owned()
        }).collect(), volume: 100, ..Music::default() }
    }

    fn mixer(opened: &Arc<Mutex<Vec<(String, f64)>>>) -> Mixer {
        let mut mixer = Mixer::unthreaded(RATE, fake(opened.clone()));
        mixer.configure(Settings { volume: 1.0, fade: 2.0, ducked: false, paused: false });
        mixer
    }

    /// Renders some seconds and gives the last frame's level.
    fn run(mixer: &mut Mixer, seconds: f32) -> f32 {
        let mut last = 0.0;
        let mut left = (seconds * RATE as f32).round() as usize;
        while left > 0 {
            let now = left.min(256);
            mixer.pump();
            let mut out = vec![0.0; now * 2];
            mixer.render(&mut out);
            last = out[out.len() - 2];
            left -= now;
        }
        last
    }

    #[test]
    fn music_fades_in_to_its_level_and_nothing_decodes_with_none() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        assert_eq!(mixer.decoding(), 0, "nothing is decoded before a theme has music");
        mixer.set_front(None);
        run(&mut mixer, 1.0);
        assert!(mixer.is_idle() && lock(&opened).is_empty(), "a theme without music opens no file");
        let music = files(&["a.mp3"]);
        mixer.set_front(Some(("Rainy", &music)));
        assert_eq!(mixer.decoding(), 1);
        assert!(run(&mut mixer, 0.01).abs() < 0.01, "it starts from silence");
        assert!((run(&mut mixer, 2.5) - 0.5).abs() < 0.001, "and arrives at the track's level");
    }

    #[test]
    fn a_crossfade_keeps_the_power_the_same_throughout() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let (a, b) = (files(&["a.mp3"]), files(&["a.ogg"]));
        mixer.set_front(Some(("One", &a)));
        run(&mut mixer, 3.0);
        mixer.set_front(Some(("Two", &b)));
        // At the start of the fade only the old one is heard: in the first frames, all of it.
        let start = run(&mut mixer, 0.002);
        assert!((start - 0.5).abs() < 0.01, "{start}");
        // At half the time each is at about 0.7071 of its level (equal power): 0.5 * 0.7071 twice.
        run(&mut mixer, 0.998);
        let half = run(&mut mixer, 0.0005);
        assert!((half - 2.0 * 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "{half}");
        assert_eq!(mixer.decoding(), 2, "two tracks are decoded during the crossfade, and no more");
        run(&mut mixer, 1.0);
        assert!((run(&mut mixer, 0.01) - 0.5).abs() < 0.01, "only the new one at the end");
        assert_eq!(mixer.lanes.len(), 1, "the old one is let go of once it's silent");
        assert!(mixer.places().contains_key("One"), "and where it was is kept");
    }

    #[test]
    fn the_gains_of_a_fade_are_equal_power_at_every_point() {
        for step in 0..=20 {
            let p = step as f32 / 20.0;
            let (rising, falling) = ((p * std::f32::consts::FRAC_PI_2).sin(), ((1.0 - p) * std::f32::consts::FRAC_PI_2).sin());
            assert!((rising * rising + falling * falling - 1.0).abs() < 1e-5, "at {p}");
        }
    }

    #[test]
    fn a_switch_part_way_through_a_fade_carries_on_from_the_levels() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let (a, b) = (files(&["a.mp3"]), files(&["a.ogg"]));
        mixer.set_front(Some(("One", &a)));
        run(&mut mixer, 3.0);
        mixer.set_front(Some(("Two", &b)));
        run(&mut mixer, 0.5);
        let presence_one = mixer.lanes.iter().find(|l| l.name == "One").unwrap().presence;
        let before = run(&mut mixer, 0.0005);
        // Back to the first, which was on its way out: it climbs from where it was, and the sound doesn't jump.
        mixer.set_front(Some(("One", &a)));
        let after = run(&mut mixer, 0.0005);
        assert!((before - after).abs() < 0.02, "no jump: {before} then {after}");
        let one = mixer.lanes.iter().find(|l| l.name == "One").unwrap();
        assert!(one.presence >= presence_one - 0.01 && one.target == 1.0);
        assert_eq!(mixer.lanes.iter().filter(|l| l.name == "One").count(), 1, "the same track goes on, it isn't started again");
        assert_eq!(lock(&opened).iter().filter(|(n, _)| n == "a.mp3").count(), 1);
    }

    #[test]
    fn never_more_than_two_tracks_decode_even_with_quick_switching() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let (a, b, c) = (files(&["a.mp3"]), files(&["a.ogg"]), files(&["a.flac"]));
        mixer.set_front(Some(("One", &a)));
        run(&mut mixer, 3.0);
        mixer.set_front(Some(("Two", &b)));
        run(&mut mixer, 0.2);
        mixer.set_front(Some(("Three", &c)));
        assert!(mixer.decoding() <= 2, "{}", mixer.decoding());
        let mut last = run(&mut mixer, 0.0005);
        for _ in 0..40 {
            let before = last;
            last = run(&mut mixer, 0.005);
            assert!((last - before).abs() < 0.2, "no click: {before} to {last}");
        }
        run(&mut mixer, 4.0);
        assert_eq!(mixer.lanes.len(), 1);
    }

    #[test]
    fn music_goes_quiet_for_a_theme_with_none_and_comes_back_from_where_it_stopped() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = files(&["a.mp3"]);
        mixer.set_front(Some(("Rainy", &music)));
        run(&mut mixer, 5.0);
        mixer.set_front(None);
        run(&mut mixer, 2.5);
        assert!(mixer.is_idle(), "nothing plays any more");
        let kept = mixer.places()["Rainy"].clone();
        assert!(kept.seconds > 4.0 && kept.seconds < 8.0, "{kept:?}: left a little over five seconds in, with the fade");
        mixer.set_front(Some(("Rainy", &music)));
        mixer.pump();
        let (_, from) = lock(&opened).last().cloned().unwrap();
        assert!((from - kept.seconds).abs() < 0.01, "it starts again at {from}, where it was left ({})", kept.seconds);
    }

    #[test]
    fn each_theme_remembers_its_own_place_and_a_restart_carries_on() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let (a, b) = (files(&["a.mp3"]), files(&["b.mp3"]));
        mixer.set_front(Some(("One", &a)));
        run(&mut mixer, 4.0);
        mixer.set_front(Some(("Two", &b)));
        run(&mut mixer, 8.0);
        let places = mixer.places();
        assert!(places["Two"].seconds > places["One"].seconds, "{places:?}");
        // The text the places are kept in carries them to a new run.
        let text = crate::theme_music::places_to_text(&places);
        let mut fresh = self::mixer(&opened);
        fresh.set_places(crate::theme_music::places_from_text(&text));
        fresh.set_front(Some(("One", &a)));
        fresh.pump();
        let (name, seconds) = lock(&opened).last().cloned().unwrap();
        assert_eq!(name, "a.mp3");
        assert!((seconds - places["One"].seconds).abs() < 0.01, "{seconds} against {}", places["One"].seconds);
    }

    /// A ProTracker module of two patterns, a looping square wave played every eighth row on the first channel.
    pub(crate) fn module() -> Vec<u8> {
        let mut m = vec![0u8; 20];
        for i in 0..31 {
            let mut header = [0u8; 30];
            if i == 0 {
                header[22..24].copy_from_slice(&64u16.to_be_bytes());
                header[25] = 64;
                header[28..30].copy_from_slice(&64u16.to_be_bytes());
            } else {
                header[29] = 1;
            }
            m.extend_from_slice(&header);
        }
        m.extend_from_slice(&[2, 127]);
        let mut orders = [0u8; 128];
        orders[1] = 1;
        m.extend_from_slice(&orders);
        m.extend_from_slice(b"M.K.");
        for _pattern in 0..2 {
            for row in 0..64 {
                for channel in 0..4 {
                    let cell: u32 = if channel == 0 && row % 8 == 0 { (428 << 16) | (1 << 12) } else { 0 };
                    m.extend_from_slice(&cell.to_be_bytes());
                }
            }
        }
        m.extend((0..128).map(|i| if i % 2 == 0 { 100u8 } else { 156u8 }));
        m
    }

    #[test]
    fn a_module_is_played_by_the_tracker_and_kept_at_its_order_and_row() {
        let dir = std::env::temp_dir().join(format!("limoniter-theme-audio-mod-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tune.mod");
        std::fs::write(&path, module()).unwrap();
        let mut source = open_file(&path, 22_050, None).unwrap();
        let mut out = vec![0.0f32; 22_050 * 2];
        source.render(&mut out);
        assert!(out.iter().any(|s| s.abs() > 0.05), "the module sounds");
        let (seconds, order, row) = source.place();
        assert!(seconds > 0.9 && order == 0 && (6..10).contains(&row), "a second in: {seconds} {order} {row}");
        // Opened at an order and row, it's there and sounding.
        let mut again = open_file(&path, 22_050, Some(&Place { file: String::new(), seconds: 0.0, order: 1, row: 10 })).unwrap();
        assert_eq!((again.place().1, again.place().2), (1, 10));
        let mut out = vec![0.0f32; 22_050 * 2];
        again.render(&mut out);
        assert!(out.iter().any(|s| s.abs() > 0.05));
        assert!(again.place().1 == 1 && again.place().2 > 10, "and it goes on from there");
        // A place that isn't in the song starts it from the top.
        let lost = open_file(&path, 22_050, Some(&Place { file: String::new(), seconds: 0.0, order: 9, row: 3 })).unwrap();
        assert_eq!((lost.place().1, lost.place().2), (0, 0));
        // A module in a list of one that loops goes round by itself.
        let music = Music { files: vec![path.to_string_lossy().into_owned()], ..Music::default() };
        let mut mixer = Mixer::unthreaded(22_050, real_opener());
        mixer.configure(Settings { volume: 1.0, fade: 0.1, ducked: false, paused: false });
        mixer.set_front(Some(("Tracked", &music)));
        for _ in 0..4 {
            mixer.pump();
            let mut out = vec![0.0; 22_050 * 2 / 4];
            mixer.render(&mut out);
        }
        let place = mixer.places()["Tracked"].clone();
        assert!(place.file.ends_with("tune.mod") && place.row > 0, "{place:?}");
    }

    #[test]
    fn volumes_change_smoothly_and_the_themes_own_volume_counts() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let mut music = files(&["a.mp3"]);
        music.volume = 50;
        mixer.set_front(Some(("Rainy", &music)));
        assert!((run(&mut mixer, 3.0) - 0.25).abs() < 0.001, "half of the track's 0.5");
        mixer.configure(Settings { ducked: true, ..mixer.settings() });
        let mut worst: f32 = 0.0;
        let mut last = 0.25;
        for _ in 0..200 {
            let now = run(&mut mixer, 0.001);
            worst = worst.max((now - last).abs());
            last = now;
        }
        assert!(worst < 0.02, "the drop is a ramp: biggest step {worst}");
        assert!((last - 0.25 * DUCKED).abs() < 0.001, "ducked to a fifth: {last}");
        mixer.configure(Settings { ducked: false, ..mixer.settings() });
        assert!((run(&mut mixer, 0.5) - 0.25).abs() < 0.001, "and back");
    }

    #[test]
    fn pausing_fades_to_silence_and_keeps_the_place() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = files(&["a.mp3"]);
        mixer.set_front(Some(("Rainy", &music)));
        run(&mut mixer, 3.0);
        mixer.configure(Settings { paused: true, ..mixer.settings() });
        run(&mut mixer, 1.0);
        let still = mixer.places()["Rainy"].seconds;
        assert_eq!(run(&mut mixer, 0.1), 0.0, "silent");
        run(&mut mixer, 2.0);
        assert!((mixer.places()["Rainy"].seconds - still).abs() < 0.01, "it hasn't moved on while paused");
        mixer.configure(Settings { paused: false, ..mixer.settings() });
        run(&mut mixer, 1.0);
        assert!(run(&mut mixer, 0.01) > 0.4, "and it comes back");
    }

    #[test]
    fn a_missing_file_is_skipped_and_said() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let mut music = files(&["a.mp3", "b.mp3"]);
        let gone = std::env::temp_dir().join("limoniter-theme-audio-missing.mp3").to_string_lossy().into_owned();
        music.files.insert(0, gone.clone());
        mixer.set_front(Some(("Rainy", &music)));
        run(&mut mixer, 3.0);
        assert_eq!(mixer.skipped(), [gone]);
        assert_eq!(lock(&opened).first().map(|(n, _)| n.as_str()), Some("a.mp3"), "the first that's there is played");
        assert!(mixer.now_playing().is_some());
        // With nothing playable, it's silent, and finished.
        let mut nothing = Music::default();
        nothing.files.push(std::env::temp_dir().join("limoniter-theme-audio-missing2.mp3").to_string_lossy().into_owned());
        mixer.set_front(Some(("Empty", &nothing)));
        run(&mut mixer, 3.0);
        assert!(mixer.now_playing().is_none());
    }

    #[test]
    fn a_list_goes_through_its_tracks_and_loops_or_ends() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = files(&["s1.mp3", "s2.mp3"]);
        mixer.set_front(Some(("Short", &music)));
        run(&mut mixer, 3.0);
        let names: Vec<String> = lock(&opened).iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(&names[..4], ["s1.mp3", "s2.mp3", "s1.mp3", "s2.mp3"], "in order, and round again");
        let mut once = files(&["t1.mp3", "t2.mp3"]);
        once.looping = false;
        mixer.set_front(Some(("Once", &once)));
        run(&mut mixer, 4.0);
        assert_eq!(lock(&opened).iter().filter(|(n, _)| n.starts_with('t')).count(), 2, "played through once and stopped");
    }

    #[test]
    fn skipping_goes_to_the_next_track() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = files(&["a.mp3", "b.mp3", "c.mp3"]);
        mixer.set_front(Some(("Three", &music)));
        run(&mut mixer, 0.5);
        mixer.skip();
        run(&mut mixer, 0.5);
        let names: Vec<String> = lock(&opened).iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(names, ["a.mp3", "b.mp3"]);
    }

    #[test]
    fn now_playing_gives_the_title_maker_length_and_place() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        assert!(mixer.now_playing().is_none());
        mixer.set_front(Some(("One", &files(&["a.mp3"]))));
        run(&mut mixer, 2.0);
        let now = mixer.now_playing().expect("something is playing");
        assert_eq!((now.about.title.as_str(), now.about.artist.as_str(), now.about.seconds), ("a.mp3", "Some Band", Some(120.0)));
        assert!(now.about.file.ends_with("a.mp3"));
        // Heard: 2 seconds were played, less the sound still waiting in the queue.
        assert!((1.7..=2.0).contains(&now.heard), "{}", now.heard);
    }

    #[test]
    fn seeking_moves_the_place_and_clears_the_waiting_sound() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        mixer.set_front(Some(("One", &files(&["a.mp3"]))));
        run(&mut mixer, 1.0);
        let queued = lock(&mixer.lanes[0].ring).frames.len();
        assert!(queued > 0, "there is sound waiting to be cleared");
        mixer.seek(60.0);
        assert_eq!(lock(&mixer.lanes[0].ring).frames.len(), 0, "the jump is heard at once");
        let heard = mixer.now_playing().unwrap().heard;
        assert!((heard - 60.0).abs() < 0.01, "{heard}");
        run(&mut mixer, 0.5);
        let heard = mixer.now_playing().unwrap().heard;
        assert!((60.2..=60.5).contains(&heard), "it plays on from there: {heard}");
        // A time before the start is the start.
        mixer.seek(-5.0);
        assert!(mixer.now_playing().unwrap().heard < 0.01);
    }

    #[test]
    fn a_tagged_mp3_plays_with_its_title_artist_and_cover_through_the_real_opener() {
        let png = crate::cover_art::tests::png_of(4, 4);
        let dir = std::env::temp_dir().join(format!("limoniter-theme-audio-tags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bells.mp3");
        std::fs::write(&path, crate::sound::tests::tagged_mp3("Bells", "The Ringers", Some(("image/png", &png)))).unwrap();
        let source = open_file(&path, 44_100, None).unwrap();
        let about = source.about();
        assert_eq!((about.title.as_str(), about.artist.as_str()), ("Bells", "The Ringers"));
        assert_eq!(about.cover.map(|c| c.bytes.len()), Some(png.len()));
        // Without tags, the file's name is the title and there's no maker.
        std::fs::write(dir.join("untagged.wav"), crate::music_export::wav(&[0.0; 16000], 8000)).unwrap();
        let about = open_file(&dir.join("untagged.wav"), 8000, None).unwrap().about();
        assert_eq!((about.title.as_str(), about.artist.as_str()), ("untagged", ""));
        assert!(about.cover.is_none());
        assert!((about.seconds.unwrap() - 1.0).abs() < 0.1, "{:?}", about.seconds);
    }

    #[test]
    fn a_module_has_its_title_a_length_and_goes_back_and_forward_when_sought() {
        // A folder of its own: another test writes a tune.mod at the same time.
        let dir = std::env::temp_dir().join(format!("limoniter-theme-audio-mod-seek-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tune.mod");
        std::fs::write(&path, module()).unwrap();
        let mut source = open_file(&path, 8000, None).unwrap();
        let about = source.about();
        assert!(about.artist.is_empty() && about.cover.is_none());
        let length = about.seconds.expect("a module that ends has a length");
        assert!(length > 0.0);
        let mut out = vec![0.0f32; 2000];
        source.seek(length / 2.0);
        source.render(&mut out);
        assert!(source.place().0 >= length / 2.0);
        source.seek(0.0);
        assert!(source.place().0 < 0.01, "back to the start: {}", source.place().0);
    }

    #[test]
    fn back_starts_the_track_again_or_near_its_start_goes_to_the_one_before() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = files(&["a.mp3", "b.mp3", "c.mp3"]);
        mixer.set_front(Some(("Three", &music)));
        run(&mut mixer, 0.5);
        // Half a second in: the track before, which from the first is the last.
        mixer.back();
        run(&mut mixer, 0.5);
        mixer.skip();
        run(&mut mixer, 4.0);
        // Four seconds in: the same track from its start.
        mixer.back();
        run(&mut mixer, 0.5);
        let names: Vec<String> = lock(&opened).iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(names, ["a.mp3", "c.mp3", "a.mp3", "a.mp3"]);
    }

    #[test]
    fn shuffle_plays_every_track_once_before_any_again() {
        let music = Music { shuffle: true, ..files(&["a.mp3", "b.mp3", "c.mp3", "d.mp3", "e.mp3"]) };
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut feeder = Feeder::new(music.clone(), Arc::new(Mutex::new(Live::of(&music))), RATE, None, fake(opened), 12345);
        let mut seen = feeder.order.clone();
        seen.sort_unstable();
        assert_eq!(seen, [0, 1, 2, 3, 4]);
        assert_ne!(feeder.order, [0, 1, 2, 3, 4], "this seed gives a different order");
        let before = feeder.order.clone();
        feeder.at = 4;
        feeder.advance();
        assert_eq!((feeder.at, feeder.order.len()), (0, 5), "the list starts again, in an order of its own");
        let _ = before;
    }

    fn opened_names(opened: &Arc<Mutex<Vec<(String, f64)>>>) -> Vec<String> {
        lock(opened).iter().map(|(n, _)| n.clone()).collect()
    }

    #[test]
    fn repeat_one_plays_the_same_track_again_when_it_ends() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = Music { repeat_one: true, ..files(&["s1.mp3", "t2.mp3"]) };
        mixer.set_front(Some(("Rainy", &music)));
        run(&mut mixer, 2.0);
        let names = opened_names(&opened);
        assert!(names.len() >= 3 && names.iter().all(|n| n == "s1.mp3"), "{names:?}");
        // The next button still goes on to the next track.
        mixer.skip();
        run(&mut mixer, 0.2);
        assert_eq!(opened_names(&opened).last().unwrap(), "t2.mp3");
    }

    /// A replay request: the track asked for plays once more after the one it follows, the list then goes on as it
    /// was, nothing starts again, and the playlist itself is left alone.
    #[test]
    fn a_replay_request_plays_once_where_it_was_put_and_the_list_goes_on() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = Music { looping: false, ..files(&["s1.mp3", "s2.mp3", "s3.mp3", "s4.mp3"]) };
        mixer.set_front(Some(("LimAmp", &music)));
        run(&mut mixer, 0.6);
        assert_eq!(opened_names(&opened), ["s1.mp3", "s2.mp3"]);
        // s1 has played: asked for again after s3.
        let asked = Music { requests: vec![(music.files[0].clone(), music.files[2].clone())], ..music.clone() };
        mixer.set_front(Some(("LimAmp", &asked)));
        run(&mut mixer, 0.1);
        assert!(mixer.lanes.iter().all(|l| !l.quick) && mixer.lanes.len() == 1, "the music goes on, not started again");
        run(&mut mixer, 2.5);
        assert_eq!(opened_names(&opened), ["s1.mp3", "s2.mp3", "s3.mp3", "s1.mp3", "s4.mp3"]);
    }

    #[test]
    fn a_replay_request_is_never_put_last_and_one_taken_back_doesnt_play() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut first = mixer(&opened);
        let music = Music { looping: false, ..files(&["s1.mp3", "s2.mp3", "s3.mp3"]) };
        first.set_front(Some(("LimAmp", &music)));
        run(&mut first, 0.6);
        // After the last track: refused.
        first.set_front(Some(("LimAmp", &Music { requests: vec![(music.files[0].clone(), music.files[2].clone())], ..music.clone() })));
        run(&mut first, 0.1);
        // After s3, then taken back before it comes.
        let opened2 = Arc::new(Mutex::new(Vec::new()));
        let mut second = mixer(&opened2);
        let longer = Music { looping: false, ..files(&["s1.mp3", "s2.mp3", "s3.mp3", "s4.mp3"]) };
        second.set_front(Some(("LimAmp", &longer)));
        run(&mut second, 0.6);
        second.set_front(Some(("LimAmp", &Music { requests: vec![(longer.files[0].clone(), longer.files[2].clone())], ..longer.clone() })));
        run(&mut second, 0.1);
        second.set_front(Some(("LimAmp", &longer)));
        run(&mut second, 2.5);
        run(&mut first, 2.0);
        assert_eq!(opened_names(&opened), ["s1.mp3", "s2.mp3", "s3.mp3"], "never after the last track");
        assert_eq!(opened_names(&opened2), ["s1.mp3", "s2.mp3", "s3.mp3", "s4.mp3"], "taken back, it doesn't play");
    }

    #[test]
    fn requests_are_never_written_with_the_audioscape() {
        let music = Music { requests: vec![("a.mp3".into(), "b.mp3".into())], ..files(&["a.mp3", "b.mp3"]) };
        assert!(!music.to_text().contains("request"), "{}", music.to_text());
    }

    #[test]
    fn repeat_can_be_turned_on_while_a_track_plays() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = Music { looping: false, ..files(&["s1.mp3", "t2.mp3"]) };
        mixer.set_front(Some(("Rainy", &music)));
        run(&mut mixer, 0.1);
        mixer.set_front(Some(("Rainy", &Music { repeat_one: true, ..music.clone() })));
        run(&mut mixer, 1.5);
        let names = opened_names(&opened);
        assert!(names.len() >= 3 && names.iter().all(|n| n == "s1.mp3"), "{names:?}");
    }

    #[test]
    fn changing_shuffle_or_repeat_keeps_the_music_going_but_changing_files_starts_it_again() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        let music = files(&["a.mp3", "b.mp3", "c.mp3", "d.mp3", "e.mp3", "f.mp3"]);
        mixer.set_front(Some(("Rainy", &music)));
        run(&mut mixer, 0.3);
        for changed in [Music { shuffle: true, ..music.clone() }, Music { looping: false, ..music.clone() }, Music { repeat_one: true, ..music.clone() }, music.clone()] {
            mixer.set_front(Some(("Rainy", &changed)));
            run(&mut mixer, 0.1);
            assert_eq!(mixer.lanes.len(), 1, "no second lane for the crossfade");
            assert!(mixer.lanes.iter().all(|l| !l.quick), "and none retired");
        }
        assert_eq!(opened_names(&opened), ["a.mp3"], "the track went on, without being opened again");
        mixer.set_front(Some(("Rainy", &files(&["a.mp3", "b.mp3"]))));
        assert!(mixer.lanes.iter().any(|l| l.quick), "other files start it again");
    }

    #[test]
    fn shuffle_switched_on_mixes_only_what_is_still_to_come_and_off_goes_on_in_list_order() {
        let music = files(&["a.mp3", "b.mp3", "c.mp3", "d.mp3", "e.mp3", "f.mp3", "g.mp3", "h.mp3"]);
        let live = Arc::new(Mutex::new(Live::of(&music)));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut feeder = Feeder::new(music.clone(), live.clone(), RATE, None, fake(opened), 777);
        feeder.at = 2;
        *lock(&live) = Live { shuffle: true, ..Live::of(&music) };
        feeder.sync();
        assert_eq!(feeder.order[..3], [0, 1, 2], "the ones played and the one playing stay put");
        let mut rest = feeder.order[3..].to_vec();
        assert_ne!(rest, [3, 4, 5, 6, 7], "this seed mixes the rest up");
        rest.sort_unstable();
        assert_eq!(rest, [3, 4, 5, 6, 7], "every track still to come is there once");
        // Off again, from the track that's playing.
        feeder.at = 4;
        let playing = feeder.order[4];
        *lock(&live) = Live::of(&music);
        feeder.sync();
        assert_eq!((feeder.at, feeder.order.clone()), (playing, (0..8).collect::<Vec<_>>()));
    }

    #[test]
    fn real_files_play_streamed_from_disk_through_the_real_opener() {
        let dir = std::env::temp_dir().join(format!("limoniter-theme-audio-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let frames: Vec<f32> = (0..RATE * 2).flat_map(|i| {
            let v = (i as f32 * 440.0 / RATE as f32 * std::f32::consts::TAU).sin() * 0.5;
            [v, v]
        }).collect();
        let path = dir.join("tone.wav");
        std::fs::write(&path, crate::music_export::wav(&frames, RATE)).unwrap();
        let music = Music { files: vec![path.to_string_lossy().into_owned()], looping: false, ..Music::default() };
        let mut mixer = Mixer::unthreaded(RATE, real_opener());
        mixer.configure(Settings { volume: 1.0, fade: 0.1, ducked: false, paused: false });
        mixer.set_front(Some(("Tone", &music)));
        let mut loudest: f32 = 0.0;
        for _ in 0..10 {
            mixer.pump();
            let mut out = vec![0.0; 800 * 2];
            mixer.render(&mut out);
            loudest = out.iter().fold(loudest, |a, b| a.max(b.abs()));
        }
        assert!(loudest > 0.3, "the file's sound is mixed: {loudest}");
        let place = mixer.places()["Tone"].clone();
        assert!(place.seconds > 0.2 && place.seconds < 1.5, "{place:?}");
        // Opened again from that place, it starts there.
        mixer.set_front(None);
        run(&mut mixer, 1.0);
        let source = open_file(&path, RATE, Some(&Place { file: String::new(), seconds: 1.5, order: 0, row: 0 })).unwrap();
        assert!(source.place().0 > 1.0, "seeked: {:?}", source.place());
    }

    #[test]
    fn an_engine_opens_without_a_device_under_test_and_shuts() {
        let mut engine = Engine::default();
        assert!(!engine.is_open());
        assert!(engine.open().is_ok() && engine.is_open());
        engine.close();
        assert!(!engine.is_open());
    }

    // Auto DJ, in LimAmp's lane.

    use crate::autodj::Kind;
    use crate::autodj_measure::Ending;
    use crate::autodj_store::{Loudness, Shape, Silence, Sure, Tags};

    /// A track made for Auto DJ's tests: a level that follows `envelope` through time, steady or as noise, on the
    /// left, the right or both; silent after its length.
    struct Made {
        rate: u32,
        frames: u64,
        length: u64,
        envelope: Arc<dyn Fn(f64) -> f32 + Send + Sync>,
        noise: bool,
        side: [f32; 2],
        seed: u32,
        name: String,
    }

    impl Source for Made {
        fn render(&mut self, out: &mut [f32]) {
            for frame in out.as_chunks_mut::<2>().0 {
                let t = self.frames as f64 / f64::from(self.rate);
                let mut v = if self.frames < self.length { (self.envelope)(t) } else { 0.0 };
                if self.noise {
                    self.seed ^= self.seed << 13;
                    self.seed ^= self.seed >> 17;
                    self.seed ^= self.seed << 5;
                    v *= (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
                }
                frame[0] = v * self.side[0];
                frame[1] = v * self.side[1];
                self.frames += 1;
            }
        }

        fn place(&self) -> (f64, usize, usize) {
            (self.frames as f64 / f64::from(self.rate), 0, 0)
        }

        fn ended(&self) -> bool {
            self.frames >= self.length
        }

        fn title(&self) -> String {
            self.name.clone()
        }

        fn about(&self) -> About {
            About { title: self.name.clone(), seconds: Some(self.length as f64 / f64::from(self.rate)), ..About::default() }
        }

        fn seek(&mut self, seconds: f64) {
            self.frames = (seconds * f64::from(self.rate)).round() as u64;
        }
    }

    #[derive(Clone)]
    struct Recipe {
        seconds: f64,
        side: [f32; 2],
        noise: bool,
        envelope: Arc<dyn Fn(f64) -> f32 + Send + Sync>,
    }

    fn recipe(seconds: f64, side: [f32; 2], noise: bool, envelope: impl Fn(f64) -> f32 + Send + Sync + 'static) -> Recipe {
        Recipe { seconds, side, noise, envelope: Arc::new(envelope) }
    }

    const LEFT: [f32; 2] = [1.0, 0.0];
    const RIGHT: [f32; 2] = [0.0, 1.0];
    const BOTH: [f32; 2] = [1.0, 1.0];

    /// An opener of made tracks, found by their file names.
    fn made_opener(recipes: Vec<(&str, Recipe)>) -> Opener {
        let book: HashMap<String, Recipe> = recipes.into_iter().map(|(n, r)| (n.to_string(), r)).collect();
        Arc::new(move |path: &Path, rate: u32, _at: Option<&Place>| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let r = book.get(&name).ok_or_else(|| "not made".to_string())?;
            let seed = 0x9E37_79B9 ^ (name.len() as u32 * 7919) ^ u32::from(name.as_bytes()[0]);
            Ok(Box::new(Made { rate, frames: 0, length: (r.seconds * f64::from(rate)).round() as u64, envelope: r.envelope.clone(), noise: r.noise, side: r.side, seed, name }) as Box<dyn Source>)
        })
    }

    /// A list played once through.
    fn dj_list(names: &[&str]) -> Music {
        Music { looping: false, ..files(names) }
    }

    fn dj_feeder(music: &Music, open: Opener, choice: Choice, shelf: Arc<Shelf>) -> (Feeder, Arc<Mutex<Choice>>) {
        let mut feeder = Feeder::new(music.clone(), Arc::new(Mutex::new(Live::of(music))), RATE, None, open, 99);
        let chosen = Arc::new(Mutex::new(choice));
        feeder.dj = Some(Desk::new(DjLink { choice: chosen.clone(), shelf, taps: Arc::new(AtomicBool::new(false)) }, RATE, None));
        (feeder, chosen)
    }

    fn mode(mode: Mode, level: bool) -> Choice {
        Choice { mode, level, ..Choice::default() }
    }

    /// Everything a feeder makes until its list ends (or `most` seconds of it).
    fn feed_all(feeder: &mut Feeder, most: f64) -> Vec<[f32; 2]> {
        let ring = Mutex::new(Ring::default());
        while !lock(&ring).finished && (lock(&ring).frames.len() as f64) < most * f64::from(RATE) {
            feeder.step(&ring, CHUNK);
        }
        lock(&ring).frames.iter().copied().collect()
    }

    fn seconds_of(frame: usize) -> f64 {
        frame as f64 / f64::from(RATE)
    }

    fn frame_at(seconds: f64) -> usize {
        (seconds * f64::from(RATE)).round() as usize
    }

    /// Where a side is first and last heard.
    fn heard_from(out: &[[f32; 2]], side: usize) -> f64 {
        seconds_of(out.iter().position(|f| f[side].abs() > 1e-4).expect("heard"))
    }

    fn heard_until(out: &[[f32; 2]], side: usize) -> f64 {
        seconds_of(out.iter().rposition(|f| f[side].abs() > 1e-4).expect("heard") + 1)
    }

    /// The biggest step from one frame to the next: a click is a big one.
    fn biggest_step(out: &[[f32; 2]]) -> f32 {
        out.windows(2).map(|w| (w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs())).fold(0.0, f32::max)
    }

    /// An analysis as the analyser would make it: a track `length` long whose sound is from `start` to `end`, ending
    /// as `ending` from `from`, at `lufs`.
    fn known(file: &str, length: f64, start: f64, end: f64, ending: Ending, from: f64, lufs: f64) -> Analysis {
        Analysis {
            file: file.to_string(),
            loudness: Loudness { version: 1, integrated: Sure::new(lufs, 95), blocks: 100, true_peak: Sure::new(-1.0, 95) },
            silence: Silence { version: 1, length, made: false, start: Sure::new(start, 90), end: Sure::new(end, 90) },
            shape: Shape { version: 1, fade_in: Sure::new(0.0, 85), ending, ending_at: Sure::new(from, 85) },
            ..Analysis::default()
        }
    }

    #[test]
    fn auto_dj_off_plays_lim_amps_list_sample_for_sample_as_before() {
        let open = made_opener(vec![("a.wav", recipe(1.3, BOTH, true, |_| 0.4)), ("b.wav", recipe(0.7, [1.0, 0.5], true, |t| (t as f32).min(0.5))), ("c.wav", recipe(2.05, [0.3, 1.0], true, |_| 0.2))]);
        let music = dj_list(&["a.wav", "b.wav", "c.wav"]);
        // A lane with no Auto DJ at all (an Audioscape's), and LimAmp's with it there but off.
        let mut plain = Feeder::new(music.clone(), Arc::new(Mutex::new(Live::of(&music))), RATE, None, open.clone(), 99);
        let (mut off, _) = dj_feeder(&music, open.clone(), Choice { level: true, whole: true, ..Choice::default() }, Shelf::new(None));
        let (p, o) = (feed_all(&mut plain, 60.0), feed_all(&mut off, 60.0));
        assert!(p == o, "the same, sample for sample");
        // Which is each track as its source makes it, a block at a time, one after another.
        let mut expected = Vec::new();
        for name in ["a.wav", "b.wav", "c.wav"] {
            let mut source = open(Path::new(name), RATE, None).unwrap();
            while !source.ended() {
                let mut block = vec![0.0; CHUNK * 2];
                source.render(&mut block);
                expected.extend(block.as_chunks::<2>().0.iter().copied());
            }
        }
        assert!(o == expected);
        // Through the whole mixer, with LimAmp's equaliser and balance, it's the same as a mixer never told of Auto DJ.
        let render = |told: bool| {
            let mut mixer = Mixer::unthreaded(RATE, open.clone());
            mixer.configure(Settings { volume: 1.0, fade: 2.0, ducked: false, paused: false });
            let mut eq = crate::limamp_eq::Settings::default();
            eq.gains[3] = 6.0;
            mixer.set_limamp(&eq, 0.3);
            if told {
                mixer.set_autodj(Choice { level: false, ..Choice::default() });
            }
            mixer.set_front(Some((LIMAMP_LANE, &music)));
            let mut all = Vec::new();
            for _ in 0..80 {
                mixer.pump();
                let mut out = vec![0.0; 512];
                mixer.render(&mut out);
                all.extend(out);
            }
            all
        };
        assert!(render(false) == render(true));
    }

    #[test]
    fn audioscape_lanes_never_use_auto_dj() {
        let open = made_opener(vec![("a.wav", recipe(1.0, LEFT, false, |_| 0.3)), ("b.wav", recipe(1.0, RIGHT, false, |_| 0.3))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let render = |dj: Option<Choice>| {
            let mut mixer = Mixer::unthreaded(RATE, open.clone());
            mixer.configure(Settings { volume: 1.0, fade: 0.5, ducked: false, paused: false });
            if let Some(c) = dj {
                mixer.set_autodj(c);
            }
            mixer.set_front(Some(("Rainy", &music)));
            assert!(mixer.feeders.iter().all(|(_, f)| f.dj.is_none()), "an Audioscape's lane has no Auto DJ");
            let mut all = Vec::new();
            for _ in 0..40 {
                mixer.pump();
                let mut out = vec![0.0; 512];
                mixer.render(&mut out);
                all.extend(out);
            }
            all
        };
        assert!(render(None) == render(Some(mode(Mode::Radio, true))), "turning Auto DJ on changes nothing for an Audioscape");
        let mut mixer = Mixer::unthreaded(RATE, open.clone());
        mixer.set_front(Some((LIMAMP_LANE, &music)));
        assert!(mixer.feeders.iter().all(|(n, f)| f.dj.is_some() == (n == LIMAMP_LANE)), "LimAmp's lane is the one that has it");
    }

    #[test]
    fn radio_trims_the_dead_air_and_overlaps_briefly_at_equal_power() {
        // a: steady on the left until 6 s, then three seconds of silence. b: a second of silence, then steady on the right.
        let open = made_opener(vec![("a.wav", recipe(9.0, LEFT, false, |t| if t < 6.0 { 0.3 } else { 0.0 })), ("b.wav", recipe(8.0, RIGHT, false, |t| if t < 1.0 { 0.0 } else { 0.3 }))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let shelf = Shelf::new(None);
        shelf.put(&music.files[0], known(&music.files[0], 9.0, 0.0, 6.0, Ending::FadeOut, 5.0, -14.0));
        shelf.put(&music.files[1], known(&music.files[1], 8.0, 1.0, 8.0, Ending::Abrupt, 8.0, -14.0));
        let (mut feeder, _) = dj_feeder(&music, open, mode(Mode::Radio, false), shelf);
        let out = feed_all(&mut feeder, 60.0);
        // b comes in a second and a half before a's sound ends, from just before its own sound...
        assert!((heard_from(&out, 1) - 4.52).abs() < 0.01, "{}", heard_from(&out, 1));
        assert!((heard_until(&out, 0) - 6.0).abs() < 0.01, "{}", heard_until(&out, 0));
        // ...and the dead air at both ends is gone: 6 seconds of a, then the rest of b from its second 2.48.
        assert!((seconds_of(out.len()) - (6.0 + 8.0 - 2.48)).abs() < 0.2, "{}", seconds_of(out.len()));
        // As one goes the other comes, and the sum of their powers stays the same.
        for f in &out[frame_at(4.6)..frame_at(5.95)] {
            assert!((f[0] * f[0] + f[1] * f[1] - 0.09).abs() < 0.001, "{f:?}");
        }
        let around = &out[frame_at(4.0)..frame_at(7.0)];
        assert!(biggest_step(around) < 0.01, "no click at either end: {}", biggest_step(around));
    }

    #[test]
    fn smooth_crossfades_from_where_the_fade_out_starts() {
        let open = made_opener(vec![("a.wav", recipe(30.0, LEFT, false, |t| if t < 20.0 { 0.3 } else { (0.3 * (1.0 - (t - 20.0) / 8.0)).max(0.0) as f32 })), ("b.wav", recipe(20.0, RIGHT, false, |_| 0.3))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let shelf = Shelf::new(None);
        shelf.put(&music.files[0], known(&music.files[0], 30.0, 0.0, 28.0, Ending::FadeOut, 20.0, -14.0));
        shelf.put(&music.files[1], known(&music.files[1], 20.0, 0.0, 20.0, Ending::Abrupt, 20.0, -14.0));
        let (mut feeder, _) = dj_feeder(&music, open, mode(Mode::Smooth, false), shelf);
        let out = feed_all(&mut feeder, 80.0);
        assert!((heard_from(&out, 1) - 20.0).abs() < 0.01, "{}", heard_from(&out, 1));
        // a fades by its own fade and the crossfade's together, so it's all but gone a little before 28 s, and gone at it.
        assert!(heard_until(&out, 0) > 27.5 && out[frame_at(28.0)..].iter().all(|f| f[0] == 0.0), "{}", heard_until(&out, 0));
        // Half way, b is at the sine of a quarter turn's half.
        let middle = out[frame_at(24.0)];
        assert!((middle[1] - 0.3 * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.002, "{middle:?}");
        assert!(biggest_step(&out[frame_at(19.0)..frame_at(29.0)]) < 0.01);
    }

    #[test]
    fn a_rendered_mix_is_sample_for_sample_what_the_lane_makes() {
        let open = made_opener(vec![("a.wav", recipe(12.0, LEFT, true, |t| if t < 8.0 { 0.5 } else { (0.5 * (1.0 - (t - 8.0) / 3.0)).max(0.0) as f32 })), ("b.wav", recipe(10.0, RIGHT, true, |_| 0.3)), ("c.wav", recipe(7.0, BOTH, true, |_| 0.9))]);
        let music = dj_list(&["a.wav", "b.wav", "c.wav"]);
        let shelf = Shelf::new(None);
        shelf.put(&music.files[0], known(&music.files[0], 12.0, 0.0, 11.0, Ending::FadeOut, 8.0, -12.0));
        shelf.put(&music.files[1], known(&music.files[1], 10.0, 0.0, 10.0, Ending::Abrupt, 10.0, -18.0));
        shelf.put(&music.files[2], known(&music.files[2], 7.0, 0.0, 7.0, Ending::Abrupt, 7.0, -8.0));
        for choice in [mode(Mode::Smooth, true), mode(Mode::Radio, true), mode(Mode::Album, false), mode(Mode::Off, false)] {
            let (mut feeder, _) = dj_feeder(&music, open.clone(), choice, shelf.clone());
            let heard = feed_all(&mut feeder, 120.0);
            let mut made: Vec<[f32; 2]> = Vec::new();
            let mut last = 0.0;
            let mixed = render_mix(&music.files, choice, &open, &shelf, RATE, 120.0, &|| false, &mut |s| last = s, &mut |chunk| made.extend_from_slice(chunk)).expect("not stopped");
            assert_eq!(made, heard, "{:?}", choice.mode);
            assert!((last - seconds_of(made.len())).abs() < 1e-9 && (mixed.seconds - last).abs() < 1e-9);
            assert!(!mixed.cut && mixed.skipped.is_empty());
            // Each track is first heard in order, the first at the very start.
            let files: Vec<&str> = mixed.starts.iter().map(|(f, _)| f.as_str()).collect();
            assert_eq!(files, music.files.iter().map(String::as_str).collect::<Vec<_>>(), "{:?}", choice.mode);
            assert_eq!(mixed.starts[0].1, 0.0);
            assert!(mixed.starts.windows(2).all(|w| w[0].1 < w[1].1));
        }
    }

    #[test]
    fn a_rendered_mix_can_be_stopped_and_cut_short() {
        let open = made_opener(vec![("a.wav", recipe(30.0, BOTH, false, |_| 0.3))]);
        let music = dj_list(&["a.wav"]);
        let shelf = Shelf::new(None);
        let pieces = std::cell::Cell::new(0);
        let stopped = render_mix(&music.files, mode(Mode::Smooth, true), &open, &shelf, RATE, 120.0, &|| pieces.get() > 20, &mut |_| {}, &mut |_| pieces.set(pieces.get() + 1));
        assert!(stopped.is_none() && pieces.get() > 0);
        let cut = render_mix(&music.files, mode(Mode::Smooth, true), &open, &shelf, RATE, 5.0, &|| false, &mut |_| {}, &mut |_| {}).expect("made");
        assert!(cut.cut && cut.seconds >= 5.0 && cut.seconds < 6.0, "{}", cut.seconds);
    }

    #[test]
    fn album_is_gapless_levelled_as_an_album_and_keeps_only_a_little_dead_air_between_albums() {
        let open = made_opener(vec![("a.wav", recipe(9.0, LEFT, false, |t| if t < 6.0 { 0.3 } else { 0.0 })), ("b.wav", recipe(5.0, RIGHT, false, |_| 0.3)), ("c.wav", recipe(12.0, LEFT, false, |t| if t < 6.0 { 0.3 } else { 0.0 }))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let shelf = Shelf::new(None);
        let tagged = |mut a: Analysis, album: &str| {
            a.tags = Tags { version: 1, album: album.into(), ..Tags::default() };
            a
        };
        shelf.put(&music.files[0], tagged(known(&music.files[0], 9.0, 0.0, 6.0, Ending::Silence, 6.0, -10.0), "One"));
        shelf.put(&music.files[1], tagged(known(&music.files[1], 5.0, 0.0, 5.0, Ending::Abrupt, 5.0, -22.0), "One"));
        let (mut feeder, _) = dj_feeder(&music, open.clone(), mode(Mode::Album, true), shelf.clone());
        let out = feed_all(&mut feeder, 60.0);
        // Gapless: b's first frame follows a's last (silence and all), to the frame.
        let b_from = out.iter().position(|f| f[1] != 0.0).unwrap();
        assert_eq!(b_from, frame_at(9.0));
        // Levelled as an album: both turned down alike, so the quieter song stays quieter (here both were 0.3).
        let (a_level, b_level) = (out[frame_at(3.0)][0], out[frame_at(10.0)][1]);
        assert!((a_level - b_level).abs() < 1e-4 && a_level < 0.3, "{a_level} {b_level}");
        // Radio levels track by track instead: a down by 6 dB, b up by 6.
        let (mut feeder, _) = dj_feeder(&music, open.clone(), mode(Mode::Radio, true), shelf.clone());
        let out = feed_all(&mut feeder, 60.0);
        let (a_level, b_level) = (out[frame_at(3.0)][0], out[frame_at(9.0)][1]);
        assert!((a_level / 0.3 - crate::autodj::linear(-6.0)).abs() < 1e-3 && (b_level / 0.3 - crate::autodj::linear(6.0)).abs() < 1e-3, "{a_level} {b_level}");
        // Between albums, six seconds of dead air become three.
        let music = dj_list(&["c.wav", "b.wav"]);
        shelf.put(&music.files[0], tagged(known(&music.files[0], 12.0, 0.0, 6.0, Ending::Silence, 6.0, -10.0), "Two"));
        let (mut feeder, _) = dj_feeder(&music, open, mode(Mode::Album, false), shelf);
        let out = feed_all(&mut feeder, 60.0);
        assert_eq!(out.iter().position(|f| f[1] != 0.0).unwrap(), frame_at(9.0));
    }

    #[test]
    fn keep_songs_whole_waits_for_the_end_of_a_song_without_a_fade() {
        let open = made_opener(vec![("a.wav", recipe(10.0, LEFT, false, |_| 0.3)), ("b.wav", recipe(5.0, RIGHT, false, |_| 0.3))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let shelf = Shelf::new(None);
        shelf.put(&music.files[0], known(&music.files[0], 10.0, 0.0, 10.0, Ending::Abrupt, 10.0, -14.0));
        shelf.put(&music.files[1], known(&music.files[1], 5.0, 0.0, 5.0, Ending::Abrupt, 5.0, -14.0));
        let (mut feeder, _) = dj_feeder(&music, open.clone(), Choice { whole: true, ..mode(Mode::Radio, false) }, shelf.clone());
        let out = feed_all(&mut feeder, 60.0);
        assert_eq!(out.iter().position(|f| f[1] != 0.0).unwrap(), frame_at(10.0), "b waits for a's end");
        assert!(out[..frame_at(10.0)].iter().all(|f| f[0] == 0.3), "and a is heard whole, at its own level");
        let (mut feeder, _) = dj_feeder(&music, open, mode(Mode::Radio, false), shelf);
        let out = feed_all(&mut feeder, 60.0);
        assert!((heard_from(&out, 1) - 8.5).abs() < 0.01, "without it, Radio overlaps the end: {}", heard_from(&out, 1));
    }

    #[test]
    fn a_natural_ending_is_left_alone_as_the_next_comes_in() {
        let decay = |t: f64| if t < 10.0 { 0.3 } else { (0.3 * (-(t - 10.0) / 0.3).exp()) as f32 };
        let open = made_opener(vec![("a.wav", recipe(13.0, LEFT, false, decay)), ("b.wav", recipe(5.0, RIGHT, false, |_| 0.3))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let shelf = Shelf::new(None);
        shelf.put(&music.files[0], known(&music.files[0], 13.0, 0.0, 11.7, Ending::Decay, 10.0, -14.0));
        shelf.put(&music.files[1], known(&music.files[1], 5.0, 0.0, 5.0, Ending::Abrupt, 5.0, -14.0));
        for m in [Mode::Radio, Mode::Smooth] {
            let (mut feeder, _) = dj_feeder(&music, open.clone(), mode(m, false), shelf.clone());
            let out = feed_all(&mut feeder, 60.0);
            let b_from = heard_from(&out, 1);
            assert!((10.0..11.7).contains(&b_from), "{m:?}: b comes in as a dies away: {b_from}");
            // Every sample of a is as it made it, until its sound has gone.
            for (i, f) in out[..frame_at(11.7)].iter().enumerate() {
                assert!((f[0] - decay(seconds_of(i))).abs() < 1e-6, "{m:?}: a is untouched at {}", seconds_of(i));
            }
        }
    }

    #[test]
    fn with_no_analysis_yet_it_is_a_plain_short_crossfade_and_never_waits() {
        let open = made_opener(vec![("a.wav", recipe(6.0, LEFT, false, |_| 0.3)), ("b.wav", recipe(5.0, RIGHT, false, |_| 0.3))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let shelf = Shelf::new(None);
        shelf.put(&music.files[0], known(&music.files[0], 6.0, 0.0, 6.0, Ending::Abrupt, 6.0, -14.0));
        // The analysis is busy (it has the shelf) all the while: the player asks, doesn't wait, and mixes plainly.
        let held = shelf.hold();
        let (mut feeder, _) = dj_feeder(&music, open, mode(Mode::Radio, true), shelf.clone());
        let out = feed_all(&mut feeder, 60.0);
        drop(held);
        assert!((heard_from(&out, 1) - 4.0).abs() < 0.01, "a plain two-second crossfade: {}", heard_from(&out, 1));
        assert!((heard_until(&out, 0) - 6.0).abs() < 0.01);
        assert!(out[frame_at(1.0)][0] == 0.3, "and nothing levelled without knowing the loudness");
        for f in &out[frame_at(4.1)..frame_at(5.9)] {
            assert!((f[0] * f[0] + f[1] * f[1] - 0.09).abs() < 0.001, "{f:?}");
        }
    }

    #[test]
    fn levelled_tracks_meet_at_one_level_and_the_mix_stays_under_minus_1_dbtp() {
        // A loud track and a quiet one, both noise, measured by the real analyser; and a quiet one with loud clicks.
        let clicks = |t: f64| if (t * 2.0).fract() < 0.004 { 0.95 } else { 0.05 };
        let open = made_opener(vec![("a.wav", recipe(8.0, BOTH, true, |_| 0.9)), ("b.wav", recipe(8.0, BOTH, true, |_| 0.1)), ("c.wav", recipe(8.0, BOTH, true, clicks))]);
        let music = dj_list(&["a.wav", "b.wav", "c.wav"]);
        let shelf = Shelf::new(None);
        shelf.want(music.files.clone());
        while shelf.work_one(&open, RATE, &|| false) {}
        assert!(music.files.iter().all(|f| shelf.peek(f).is_some()), "each track analysed");
        let (mut feeder, _) = dj_feeder(&music, open, mode(Mode::Radio, true), shelf);
        let out = feed_all(&mut feeder, 60.0);
        let rms = |from: f64, to: f64| {
            let part = &out[frame_at(from)..frame_at(to)];
            (part.iter().map(|f| f64::from(f[0]).powi(2)).sum::<f64>() / part.len() as f64).sqrt()
        };
        let (a, b) = (rms(1.0, 5.0), rms(8.0, 11.0));
        assert!((20.0 * (a / b).log10()).abs() < 0.5, "a at {a}, b at {b}");
        let flat: Vec<f32> = out.iter().flatten().copied().collect();
        let peak = 20.0 * f64::from(crate::autodj_measure::true_peak(&flat)).log10();
        assert!(peak <= -1.0 + 0.02, "true peak {peak} dBTP");
    }

    #[test]
    fn turning_auto_dj_off_mid_track_lets_go_without_losing_a_frame() {
        let open = made_opener(vec![("a.wav", recipe(10.0, LEFT, false, |_| 0.3))]);
        let music = dj_list(&["a.wav"]);
        let shelf = Shelf::new(None);
        shelf.put(&music.files[0], known(&music.files[0], 10.0, 0.0, 10.0, Ending::Abrupt, 10.0, -10.0));
        let (mut feeder, chosen) = dj_feeder(&music, open, mode(Mode::Radio, true), shelf);
        let ring = Mutex::new(Ring::default());
        while lock(&ring).frames.len() < frame_at(5.0) {
            feeder.step(&ring, CHUNK);
        }
        assert!((lock(&ring).frames[frame_at(2.0)][0] - 0.3 * crate::autodj::linear(-6.0)).abs() < 1e-4, "levelled while on");
        *lock(&chosen) = Choice::default();
        while !lock(&ring).finished {
            feeder.step(&ring, CHUNK);
        }
        assert!(!feeder.dj.as_ref().unwrap().busy(), "it has let go");
        let out: Vec<[f32; 2]> = lock(&ring).frames.iter().copied().collect();
        assert_eq!(out.iter().filter(|f| f[0] != 0.0).count(), frame_at(10.0), "every frame of the track, once");
        assert!(out[frame_at(9.0)][0] == 0.3, "back at its own level");
        assert!(biggest_step(&out[..frame_at(9.9)]) < 0.01, "and no jump on the way");
    }

    #[test]
    fn the_title_says_a_transition_is_coming_and_shows_the_next_from_its_middle() {
        let open = made_opener(vec![("a.wav", recipe(30.0, LEFT, false, |_| 0.3)), ("b.wav", recipe(20.0, RIGHT, false, |_| 0.3))]);
        let music = dj_list(&["a.wav", "b.wav"]);
        let mut mixer = Mixer::unthreaded(RATE, open);
        mixer.configure(Settings { volume: 1.0, fade: 2.0, ducked: false, paused: false });
        let shelf = mixer.shelf();
        shelf.put(&music.files[0], known(&music.files[0], 30.0, 0.0, 28.0, Ending::FadeOut, 22.0, -14.0));
        shelf.put(&music.files[1], known(&music.files[1], 20.0, 0.0, 20.0, Ending::Abrupt, 20.0, -14.0));
        mixer.set_autodj(mode(Mode::Smooth, false));
        mixer.set_front(Some((LIMAMP_LANE, &music)));
        run(&mut mixer, 1.0);
        assert!(mixer.now_playing().unwrap().coming.is_none(), "not yet: it's over twenty seconds away");
        run(&mut mixer, 5.0);
        let now = mixer.now_playing().unwrap();
        let (kind, seconds) = now.coming.expect("coming");
        assert_eq!(kind, Kind::Crossfade);
        assert!((seconds - (22.0 - now.heard)).abs() < 0.3, "{seconds} with {} heard", now.heard);
        // a until the crossfade's middle (25 s), b after.
        run(&mut mixer, 18.5);
        assert_eq!(mixer.now_playing().unwrap().about.title, "a.wav");
        run(&mut mixer, 1.0);
        let now = mixer.now_playing().unwrap();
        assert_eq!(now.about.title, "b.wav");
        assert!(now.heard > 2.5 && now.heard < 4.0, "{}", now.heard);
    }

    #[test]
    fn skipping_or_going_back_in_a_transition_follows_the_track_shown() {
        let open = made_opener(vec![("a.wav", recipe(10.0, LEFT, false, |_| 0.3)), ("b.wav", recipe(10.0, RIGHT, false, |_| 0.3)), ("c.wav", recipe(10.0, BOTH, false, |_| 0.1))]);
        let music = dj_list(&["a.wav", "b.wav", "c.wav"]);
        let into_transition = |seconds: f64| {
            let (mut feeder, _) = dj_feeder(&music, open.clone(), mode(Mode::Smooth, false), Shelf::new(None));
            let ring = Mutex::new(Ring::default());
            while lock(&ring).frames.len() < frame_at(seconds) {
                feeder.step(&ring, 256);
            }
            assert!(feeder.dj.as_ref().unwrap().outgoing.is_some());
            (feeder, ring)
        };
        // Early in a's crossfade into b (a plain 2 s one, from 8 s): Next starts b afresh; Back starts a again.
        let (mut feeder, ring) = into_transition(8.5);
        feeder.skip_track();
        feeder.step(&ring, 256);
        assert_eq!(feeder.current, music.files[1]);
        assert!(feeder.source.as_ref().unwrap().place().0 < 0.1);
        let (mut feeder, ring) = into_transition(8.5);
        feeder.back_track();
        feeder.step(&ring, 256);
        assert_eq!(feeder.current, music.files[0]);
        // Late in it, b is the track shown: Next goes on to c.
        let (mut feeder, ring) = into_transition(9.5);
        feeder.skip_track();
        feeder.step(&ring, 256);
        assert_eq!(feeder.current, music.files[2]);
        // And seeking early in it seeks in a.
        let (mut feeder, ring) = into_transition(8.5);
        feeder.seek_to(&ring, 3.0);
        assert_eq!(feeder.current, music.files[0]);
        assert!((feeder.source.as_ref().unwrap().place().0 - 3.0).abs() < 0.01);
    }

    #[test]
    fn the_analysis_asks_for_the_tracks_in_the_order_they_play_and_runs_only_with_lim_amps_lane() {
        let open = made_opener(vec![("a.wav", recipe(30.0, BOTH, true, |_| 0.2)), ("b.wav", recipe(3.0, BOTH, true, |_| 0.2)), ("c.wav", recipe(3.0, BOTH, true, |_| 0.2)), ("d.wav", recipe(3.0, BOTH, true, |_| 0.2))]);
        let music = dj_list(&["a.wav", "b.wav", "c.wav", "d.wav"]);
        // What's wanted: the track playing, the next two, then the rest.
        let shelf = Shelf::new(None);
        let (mut feeder, _) = dj_feeder(&music, open.clone(), mode(Mode::Radio, true), shelf.clone());
        feeder.step(&Mutex::new(Ring::default()), CHUNK);
        let mut order = Vec::new();
        while let Some(next) = shelf.next_job() {
            order.push(next.clone());
            shelf.put(&next, Analysis::default());
        }
        assert_eq!(order, music.files);
        // With threads: the analysis starts with LimAmp's lane, and stops when it goes.
        let mut mixer = Mixer::new(RATE, open);
        mixer.configure(Settings { volume: 1.0, fade: 0.2, ducked: false, paused: false });
        mixer.set_autodj(mode(Mode::Smooth, true));
        mixer.set_front(Some((LIMAMP_LANE, &music)));
        let shelf = mixer.shelf();
        let began = std::time::Instant::now();
        while (shelf.alive() == 0 || shelf.peek(&music.files[0]).is_none()) && began.elapsed() < std::time::Duration::from_secs(10) {
            let mut out = vec![0.0; 512];
            mixer.render(&mut out);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(shelf.alive(), 1, "one analysis thread");
        assert!(shelf.peek(&music.files[0]).is_some(), "the track playing is analysed");
        mixer.set_front(None);
        let began = std::time::Instant::now();
        while (!mixer.is_idle() || shelf.alive() > 0) && began.elapsed() < std::time::Duration::from_secs(10) {
            let mut out = vec![0.0; 512];
            mixer.render(&mut out);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(mixer.is_idle());
        assert_eq!(shelf.alive(), 0, "the analysis stops with the lane");
    }

    // The Auto DJ tab's view of the mix.

    /// A mixer (no threads) with two tracks of Auto DJ's made ready: a 30-second one with a fade-out from 22 s, then a
    /// 20-second one, in Smooth mode.
    fn dj_pair() -> (Mixer, Music) {
        let open = made_opener(vec![("a.wav", recipe(30.0, LEFT, false, |t| if t < 22.0 { 0.3 } else { (0.3 * (1.0 - (t - 22.0) / 6.0)).max(0.0) as f32 })), ("b.wav", recipe(20.0, RIGHT, false, |_| 0.3)), ("c.wav", recipe(20.0, BOTH, false, |_| 0.3))]);
        let music = dj_list(&["a.wav", "b.wav", "c.wav"]);
        let mut mixer = Mixer::unthreaded(RATE, open);
        mixer.configure(Settings { volume: 1.0, fade: 2.0, ducked: false, paused: false });
        let shelf = mixer.shelf();
        shelf.put(&music.files[0], known(&music.files[0], 30.0, 0.0, 28.0, Ending::FadeOut, 22.0, -14.0));
        shelf.put(&music.files[1], known(&music.files[1], 20.0, 0.0, 20.0, Ending::Abrupt, 20.0, -14.0));
        shelf.put(&music.files[2], known(&music.files[2], 20.0, 0.0, 20.0, Ending::Abrupt, 20.0, -14.0));
        mixer.set_autodj(mode(Mode::Smooth, false));
        mixer.set_front(Some((LIMAMP_LANE, &music)));
        (mixer, music)
    }

    #[test]
    fn the_crossfader_follows_the_transition_and_the_decks_take_turns() {
        let (mut mixer, music) = dj_pair();
        run(&mut mixer, 1.0);
        let view = mixer.dj_view().expect("Auto DJ is on");
        assert_eq!((view.deck, view.crossfader), (0, 0.0), "the first track is on deck A, the fader all the way to it");
        assert_eq!(view.file, music.files[0]);
        let (file, plan, seconds) = view.next.clone().expect("the next transition is planned from the start");
        assert_eq!(file, music.files[1]);
        assert!((plan.mix_at - 22.0).abs() < 1e-6 && plan.kind == Kind::Crossfade, "{plan:?}");
        assert!((seconds - (22.0 - view.position)).abs() < 1e-6 && seconds > 20.0, "the countdown is the time left to its start, as heard: {seconds}");
        // Through the transition (22 to 28 s) the fader moves from A to B, steadily and by itself.
        let mut seen = Vec::new();
        for _ in 0..160 {
            run(&mut mixer, 0.25);
            let v = mixer.dj_view().unwrap();
            seen.push((v.position, v.deck, v.crossfader, v.going.clone().map(|(_, _, p)| p)));
            if v.deck == 1 && v.going.is_none() {
                break;
            }
        }
        let during: Vec<f32> = seen.iter().filter(|s| s.3.is_some()).map(|s| s.2).collect();
        assert!(during.len() >= 16, "about six seconds of it, a quarter second at a time: {}", during.len());
        assert!(during.windows(2).all(|w| w[1] >= w[0] - 1e-6), "never back: {during:?}");
        assert!(during.first().unwrap() < &0.2 && during.last().unwrap() > &0.8, "from A to B: {during:?}");
        assert!(seen.iter().filter(|s| s.3.is_some()).all(|s| (s.2 - s.3.unwrap()).abs() < 1e-6), "the fader is the transition's progress");
        let after = seen.last().unwrap();
        assert_eq!((after.1, after.2, after.3), (1, 1.0, None), "after it, b is on deck B and the fader rests there");
        // The next track is on the other deck again: c from b is B to A.
        let v = mixer.dj_view().unwrap();
        assert_eq!(v.file, music.files[1]);
        assert_eq!(v.next.unwrap().0, music.files[2]);
        // Off, there's nothing to show.
        mixer.set_autodj(Choice::default());
        run(&mut mixer, 1.0);
        assert!(mixer.dj_view().is_none());
    }

    /// Renders blocks for the DJ buses: each frame's mix, and the player's, deck A's and deck B's own sound.
    fn heard_with_taps(mixer: &mut Mixer, seconds: f32) -> Vec<[[f32; 2]; 4]> {
        let mut all = Vec::new();
        let mut left = (seconds * RATE as f32).round() as usize;
        let mut block = crate::audio_bus::Block::with_room(256);
        while left > 0 {
            let now = left.min(256);
            mixer.pump();
            block.clear(now);
            mixer.render_block(&mut block);
            for i in 0..now {
                all.push([block.mix[i], block.strips[0][i], block.strips[1][i], block.strips[2][i]]);
            }
            left -= now;
        }
        all
    }

    #[test]
    fn the_dj_buses_get_each_decks_own_sound_before_its_fader_in_step_with_the_mix() {
        let (mut plain, _) = dj_pair();
        let (mut mixer, _) = dj_pair();
        mixer.want_taps(true);
        let taps = heard_with_taps(&mut mixer, 32.0);
        let mix_only = heard(&mut plain, 32.0);
        assert!(taps.iter().zip(&mix_only).all(|(t, m)| t[0] == *m), "asking for the decks' sound changes nothing in the mix");
        // Before the transition: a (on the left) is on deck A, deck B is silent, and the player is the mix.
        let at = |s: f64| &taps[frame_at(s)];
        let f = at(10.0);
        assert!((f[2][0] - 0.3).abs() < 1e-3 && f[2][1] == 0.0 && f[3] == [0.0, 0.0], "{f:?}");
        assert!((f[1][0] - f[0][0]).abs() < 1e-6, "the player's own sound is the mix before its volume: {f:?}");
        // b (on the right) comes in on deck B from 22 s: its own sound is there at full level while its fader still
        // lets little of it into the mix, which is what cueing hears.
        let first_b = taps.iter().position(|f| f[3][1] > 1e-4).expect("deck B plays in the transition");
        let first_mix = taps.iter().position(|f| f[0][1] > 1e-6).expect("b is mixed in");
        assert!(first_b.abs_diff(first_mix) <= 1, "deck B's sound is in step with the mix: {first_b} and {first_mix}");
        assert!((seconds_of(first_b) - 22.0).abs() < 0.1, "{}", seconds_of(first_b));
        let early = &taps[first_b + frame_at(0.3)];
        assert!(early[3][1] > 0.25 && early[0][1] < early[3][1] * 0.5, "before its fader: {early:?}");
        // After it, b is alone on deck B and deck A is silent.
        let f = at(31.0);
        assert!(f[2] == [0.0, 0.0] && (f[3][1] - 0.3).abs() < 1e-3, "{f:?}");
    }

    #[test]
    fn preview_goes_to_a_few_seconds_before_the_next_transition() {
        let (mut mixer, music) = dj_pair();
        run(&mut mixer, 1.0);
        assert!(mixer.preview_next(6.0));
        run(&mut mixer, 0.2);
        let v = mixer.dj_view().unwrap();
        assert_eq!(v.file, music.files[0]);
        assert!((v.position - 16.0).abs() < 0.5, "six seconds before 22 s: {}", v.position);
        let (_, _, seconds) = v.next.unwrap();
        assert!((seconds - 6.0).abs() < 0.5, "{seconds}");
        // Nearer than that already, it stays where it is; and with a transition going on, it does nothing.
        let before = v.position;
        assert!(!mixer.preview_next(60.0), "already nearer than a minute: no jump back");
        run(&mut mixer, 0.1);
        assert!(mixer.dj_view().unwrap().position >= before);
        run(&mut mixer, 7.0);
        assert!(mixer.dj_view().unwrap().going.is_some());
        assert!(!mixer.preview_next(6.0));
        // Nothing to preview with Auto DJ off.
        mixer.set_autodj(Choice::default());
        run(&mut mixer, 1.0);
        assert!(!mixer.preview_next(6.0));
    }

    #[test]
    fn a_transition_set_by_hand_is_the_engines_next_plan_and_setting_it_back_clears_it() {
        use crate::autodj_store::Hand;
        let (mut mixer, music) = dj_pair();
        let shelf = mixer.shelf();
        run(&mut mixer, 1.0);
        let own = mixer.dj_view().unwrap().next.unwrap().1;
        assert!((own.mix_at - 22.0).abs() < 1e-6);
        // The person sets it: an overlap, 4 seconds, from 18 s in.
        let hand = Hand { kind: Kind::Overlap, length: 4.0, at: Some(18.0) };
        assert!(shelf.set_transition(&music.files[0], Some(hand)));
        run(&mut mixer, 0.5);
        let plan = mixer.dj_view().unwrap().next.unwrap().1;
        assert_eq!((plan.kind, plan.mix_at, plan.fade_out), (Kind::Overlap, 18.0, false), "the engine plans by it: {plan:?}");
        assert!(shelf.peek(&music.files[0]).unwrap().by_hand.iter().any(|l| l == "transition overlap 4.0 at 18.0"));
        // Set back to automatic: the line goes, and the plan is Auto DJ's own again.
        assert!(shelf.set_transition(&music.files[0], None));
        assert!(shelf.peek(&music.files[0]).unwrap().by_hand.is_empty());
        run(&mut mixer, 0.5);
        let plan = mixer.dj_view().unwrap().next.unwrap().1;
        assert_eq!((plan.kind, plan.mix_at), (own.kind, own.mix_at), "automatic again: {plan:?}");
        // A track the shelf doesn't know can't be set.
        assert!(!shelf.set_transition("/nowhere/else.wav", Some(hand)));
        // Set again, it's what happens: b comes in at 18 s while a plays on as it is.
        assert!(shelf.set_transition(&music.files[0], Some(hand)));
        let mut came_in = None;
        for _ in 0..100 {
            run(&mut mixer, 0.25);
            if let Some(v) = mixer.dj_view().filter(|v| v.going.is_some()) {
                came_in = Some(v);
                break;
            }
        }
        let v = came_in.expect("the transition began");
        assert!((v.out_position - 18.0).abs() < 1.5, "at about 18 s into a: {}", v.out_position);
        assert_eq!(v.going.unwrap().1.kind, Kind::Overlap);
    }

    // ---- Pausing with Auto DJ on fades out and in ----

    /// Everything the mixer plays for `seconds`, frame by frame.
    fn heard(mixer: &mut Mixer, seconds: f32) -> Vec<[f32; 2]> {
        let mut all = Vec::new();
        let mut left = (seconds * RATE as f32).round() as usize;
        while left > 0 {
            let now = left.min(256);
            mixer.pump();
            let mut out = vec![0.0; now * 2];
            mixer.render(&mut out);
            all.extend(out.as_chunks::<2>().0.iter().copied());
            left -= now;
        }
        all
    }

    fn pause(mixer: &mut Mixer, on: bool) {
        mixer.configure(Settings { paused: on, ..mixer.settings() });
    }

    #[test]
    fn with_auto_dj_on_a_pause_fades_out_and_stops_where_it_was_and_play_fades_in_from_there() {
        let (mut mixer, _) = dj_pair();
        let level = heard(&mut mixer, 2.0).last().unwrap()[0];
        assert!(level > 0.25, "the first track is heard: {level}");
        let before = mixer.dj_view().unwrap();
        // Pause: about a second and a half, equal power, no click, silent at the end.
        pause(&mut mixer, true);
        let out = heard(&mut mixer, 2.5);
        assert!(biggest_step(&out) < 1e-3, "no click: {}", biggest_step(&out));
        assert!((out[0][0] - level).abs() < 0.01, "it starts from the level it was at: {}", out[0][0]);
        let half = out[frame_at(0.75)][0] / level;
        assert!((half - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.03, "half way down is equal power: {half}");
        assert!(out[frame_at(1.0)][0] > 0.0 && out[frame_at(1.0)][0] < out[frame_at(0.5)][0], "going down through the second");
        assert!(out[frame_at(1.5) + 8..].iter().all(|f| *f == [0.0, 0.0]), "silent from 1.5 s");
        // The place is held, however long it waits.
        let held = mixer.dj_view().unwrap().position;
        assert!(held > before.position + 1.0, "it played on through the fade: {held}");
        assert_eq!(heard(&mut mixer, 3.0).iter().map(|f| f[0].abs()).fold(0.0, f32::max), 0.0);
        assert!((mixer.dj_view().unwrap().position - held).abs() < 0.3, "it stayed put (but for what was ready in the queue)");
        // Play: a fade in from nothing, to the same level, with no click, and on from where it stopped.
        pause(&mut mixer, false);
        let out = heard(&mut mixer, 2.5);
        assert!(out[0][0].abs() < 0.01, "from nothing: {}", out[0][0]);
        assert!(biggest_step(&out) < 1e-3, "no click: {}", biggest_step(&out));
        assert!(out[frame_at(0.5)][0] > out[frame_at(0.2)][0] && out[frame_at(1.0)][0] > out[frame_at(0.5)][0], "coming up");
        assert!((out[frame_at(2.0)][0] - level).abs() < 0.01, "back to its own level: {}", out[frame_at(2.0)][0]);
        assert!(mixer.dj_view().unwrap().position > held + 1.5, "on from where it stopped");
    }

    #[test]
    fn pause_pressed_again_while_it_fades_pauses_at_once_and_play_while_it_fades_comes_back_from_the_level_reached() {
        let (mut mixer, _) = dj_pair();
        let level = heard(&mut mixer, 2.0).last().unwrap()[0];
        // Pause again: silent at once.
        pause(&mut mixer, true);
        heard(&mut mixer, 0.5);
        assert!(mixer.pause_fading(), "it is fading out");
        mixer.pause_now();
        assert!(!mixer.pause_fading());
        assert!(heard(&mut mixer, 0.2).iter().all(|f| *f == [0.0, 0.0]), "silent at once");
        pause(&mut mixer, false);
        assert!(heard(&mut mixer, 0.1)[0][0].abs() < 0.01, "and Play fades in from nothing");
        heard(&mut mixer, 2.0);
        // Play while it fades out: from the level reached, not from nothing, and not with a jump.
        pause(&mut mixer, true);
        let down = heard(&mut mixer, 0.75);
        let reached = down.last().unwrap()[0];
        assert!(reached < level * 0.8 && reached > level * 0.5, "partway down: {reached} of {level}");
        pause(&mut mixer, false);
        let up = heard(&mut mixer, 1.0);
        assert!((up[0][0] - reached).abs() < 0.01, "it comes back from {reached}: {}", up[0][0]);
        assert!(biggest_step(&up) < 1e-3, "with no click: {}", biggest_step(&up));
        assert!((up.last().unwrap()[0] - level).abs() < 0.01, "to the level it had");
        assert!(up.windows(2).all(|w| w[1][0] >= w[0][0] - 1e-6), "never down on the way up");
    }

    #[test]
    fn a_pause_in_the_middle_of_a_transition_leaves_it_where_it_was_and_the_plan_unchanged() {
        let (mut mixer, music) = dj_pair();
        heard(&mut mixer, 24.0);
        let view = mixer.dj_view().unwrap();
        let progress = view.going.as_ref().map(|g| g.2).expect("a is going out into b");
        let plan = view.going.as_ref().map(|g| g.1).unwrap();
        pause(&mut mixer, true);
        heard(&mut mixer, 2.0);
        let held = mixer.dj_view().unwrap().going.as_ref().map(|g| g.2).unwrap();
        assert!(held > progress, "it went on while the sound faded out: {held} from {progress}");
        heard(&mut mixer, 4.0);
        let still = mixer.dj_view().unwrap();
        assert!((still.going.as_ref().unwrap().2 - held).abs() < 0.05, "and then stood still");
        pause(&mut mixer, false);
        heard(&mut mixer, 8.0);
        let after = mixer.dj_view().unwrap();
        assert_eq!((after.file.as_str(), after.deck), (music.files[1].as_str(), 1), "b is on, as it would have been");
        assert_eq!(after.next.map(|n| n.0), Some(music.files[2].clone()), "and c is next");
        assert_eq!(plan.kind, Kind::Crossfade, "the plan was Smooth's fade throughout: {plan:?}");
    }

    #[test]
    fn with_auto_dj_off_a_pause_is_the_short_fade_it_always_was() {
        let off = |paused: bool| {
            let (mut mixer, _) = dj_pair();
            mixer.set_autodj(Choice::default());
            let mut out = heard(&mut mixer, 2.0);
            pause(&mut mixer, paused);
            assert!(!mixer.pause_fading(), "with Auto DJ off there is nothing to finish early");
            out.extend(heard(&mut mixer, 1.0));
            out
        };
        let (paused, playing) = (off(true), off(false));
        let from = frame_at(2.0);
        assert_eq!(paused[..from], playing[..from], "the same up to the pause");
        for n in 0..frame_at(1.0) {
            // A straight fall to nothing in 0.4 s, sample for sample.
            let gain = (1.0 - (n + 1) as f32 / (0.4 * RATE as f32)).max(0.0);
            let (a, b) = (paused[from + n], playing[from + n]);
            assert!((a[0] - b[0] * gain).abs() < 1e-3 && (a[1] - b[1] * gain).abs() < 1e-3, "frame {n}: {a:?} against {b:?} at {gain}");
        }
    }

    #[test]
    fn another_lane_keeps_its_short_pause_even_with_auto_dj_on() {
        // An Audioscape (not LimAmp's lane) pauses in 0.4 s whatever Auto DJ is doing for LimAmp.
        let opened = Arc::new(Mutex::new(Vec::new()));
        let mut mixer = mixer(&opened);
        mixer.set_autodj(mode(Mode::Smooth, false));
        let music = files(&["a.mp3"]);
        mixer.set_front(Some(("Rainy", &music)));
        run(&mut mixer, 3.0);
        mixer.configure(Settings { paused: true, ..mixer.settings() });
        assert!(!mixer.pause_fading());
        run(&mut mixer, 0.6);
        assert_eq!(run(&mut mixer, 0.1), 0.0, "silent after 0.4 s");
    }

    // ---- Auto DJ's beatmatching (phase 2) ----

    /// A made track of kicks (louder every fourth), at `bpm` from `first`, `seconds` long, at the tests' rate.
    pub(crate) fn drums(bpm: f64, first: f64, seconds: f64) -> Vec<f32> {
        let rate = f64::from(RATE);
        let mut x = vec![0.0f32; (seconds * rate) as usize];
        let period = 60.0 / bpm;
        let mut i = 0;
        loop {
            let at = first + i as f64 * period;
            if at > seconds - 0.2 {
                break;
            }
            let start = (at * rate) as usize;
            let level = if i % 4 == 0 { 0.9 } else { 0.5 };
            for k in 0..(0.12 * rate) as usize {
                let t = k as f64 / rate;
                let hz = 50.0 + 90.0 * (-t * 40.0).exp();
                if let Some(v) = x.get_mut(start + k) {
                    *v += (level * (-t * 25.0).exp() * (std::f64::consts::TAU * hz * t).sin()) as f32;
                }
            }
            i += 1;
        }
        x
    }

    /// A made track that plays a sound on one side (or both) and knows its length.
    struct Played {
        x: Arc<Vec<f32>>,
        side: [f32; 2],
        at: usize,
        name: String,
    }

    impl Source for Played {
        fn render(&mut self, out: &mut [f32]) {
            for f in out.as_chunks_mut::<2>().0 {
                let v = self.x.get(self.at).copied().unwrap_or(0.0);
                f[0] = v * self.side[0];
                f[1] = v * self.side[1];
                self.at += 1;
            }
        }
        fn place(&self) -> (f64, usize, usize) {
            (self.at as f64 / f64::from(RATE), 0, 0)
        }
        fn ended(&self) -> bool {
            self.at >= self.x.len()
        }
        fn title(&self) -> String {
            self.name.clone()
        }
        fn about(&self) -> About {
            About { title: self.name.clone(), seconds: Some(self.x.len() as f64 / f64::from(RATE)), ..About::default() }
        }
        fn seek(&mut self, seconds: f64) {
            self.at = (seconds * f64::from(RATE)).round() as usize;
        }
    }

    /// An opener of made sounds by file name, with the side each is heard on.
    fn played_opener(tracks: Vec<(&str, Vec<f32>, [f32; 2])>) -> Opener {
        let book: HashMap<String, (Arc<Vec<f32>>, [f32; 2])> = tracks.into_iter().map(|(n, x, s)| (n.to_string(), (Arc::new(x), s))).collect();
        Arc::new(move |path: &Path, _rate: u32, _at: Option<&Place>| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let (x, side) = book.get(&name).ok_or_else(|| "not made".to_string())?;
            Ok(Box::new(Played { x: x.clone(), side: *side, at: 0, name }) as Box<dyn Source>)
        })
    }

    /// An analysis of a made drum track as the real analyser would make it: the beats are heard by it.
    fn heard_drums(file: &str, x: &[f32]) -> Analysis {
        let length = x.len() as f64 / f64::from(RATE);
        let mut a = known(file, length, 0.0, length - 1.0, Ending::FadeOut, length - 12.0, -14.0);
        let mut meter = crate::autodj_beats::BeatMeter::new(RATE);
        let stereo: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
        for block in stereo.chunks(4096) {
            meter.push(block);
        }
        a.take_beats(&meter.finish());
        a
    }

    /// The times a drum starts in a sound: where it first rises above `threshold` after a quiet stretch.
    fn kick_times(x: impl Iterator<Item = f32>, threshold: f32) -> Vec<f64> {
        let mut out = Vec::new();
        let mut quiet = 0usize;
        for (i, v) in x.enumerate() {
            if v.abs() > threshold {
                if quiet >= frame_at(0.2) || out.is_empty() {
                    out.push(seconds_of(i));
                }
                quiet = 0;
            } else {
                quiet += 1;
            }
        }
        out
    }

    /// Writes a mix as a 16-bit WAV file into the folder the tests are told of (if they are): for listening to.
    fn keep_wav(name: &str, out: &[[f32; 2]]) {
        let Some(dir) = std::env::var_os("LIMONITER_TEST_WAV_DIR") else { return };
        let mut bytes = Vec::new();
        let data = out.len() as u32 * 4;
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&RATE.to_le_bytes());
        bytes.extend_from_slice(&(RATE * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for f in out {
            for v in f {
                bytes.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
            }
        }
        let _ = std::fs::write(std::path::Path::new(&dir).join(name), bytes);
    }

    #[test]
    fn dj_blends_two_tracks_with_their_beats_on_each_other_and_eases_the_tempo_back() {
        let (a_bpm, b_bpm) = (124.0, 118.0);
        let (xa, xb) = (drums(a_bpm, 0.3, 75.0), drums(b_bpm, 0.45, 90.0));
        let music = dj_list(&["a.wav", "b.wav"]);
        let open = played_opener(vec![("a.wav", xa.clone(), LEFT), ("b.wav", xb.clone(), RIGHT)]);
        let shelf = Shelf::new(None);
        let (a, b) = (heard_drums(&music.files[0], &xa), heard_drums(&music.files[1], &xb));
        assert!(a.later.beats.confidence >= 60 && b.later.beats.confidence >= 60, "the made drums are heard: {} {}", a.later.beats.confidence, b.later.beats.confidence);
        assert!(!a.later.bars.at.is_empty() && !b.later.bars.at.is_empty(), "and their bars");
        shelf.put(&music.files[0], a.clone());
        shelf.put(&music.files[1], b.clone());
        let choice = Choice { mode: Mode::Dj, level: false, ..Choice::default() };
        let plan = crate::autodj::plan(&choice, crate::autodj::Track { analysis: Some(&a), seconds: None }, crate::autodj::Track { analysis: Some(&b), seconds: None }, true).unwrap();
        let beat = plan.beat.expect("both are sure, so it is beatmatched");
        // The incoming track's bass is held down until the bass swap, so its kicks are first heard there.
        let swap = crate::autodj_fx::design(&choice, &plan, Some(&a), Some(&b), 1.0).moves.expect("the bass is swapped").swap;
        let (mut feeder, _) = dj_feeder(&music, open, choice, shelf);
        let out = feed_all(&mut feeder, 200.0);
        keep_wav("dj-blend.wav", &out);
        // Where the drums of each are heard, a on the left and b on the right.
        let ka = kick_times(out.iter().map(|f| f[0]), 0.02);
        let kb = kick_times(out.iter().map(|f| f[1]), 0.02);
        // b is heard from the transition's start, at the speed that matches a's tempo.
        assert!(kb[0] >= plan.mix_at - 0.05 && kb[0] < swap + 1.5, "b first heard at {} for a plan from {} with the bass swap at {swap}", kb[0], plan.mix_at);
        assert!((beat.speed - a_bpm / b_bpm).abs() < 0.01);
        // In the first stretch of the blend, every drum of b falls within 25 ms of one of a's.
        let (from, to) = (swap + 0.3, plan.mix_at + 0.8 * (plan.out_end - plan.mix_at));
        let (mut together, mut apart) = (0, Vec::new());
        for t in kb.iter().filter(|t| **t >= from && **t <= to) {
            let nearest = ka.iter().map(|k| (k - t).abs()).fold(f64::MAX, f64::min);
            if nearest <= 0.025 {
                together += 1;
            } else {
                apart.push((*t, nearest));
            }
        }
        assert!(together >= 4 && apart.is_empty(), "{together} together; not within 25 ms: {apart:?}");
        // And the same later, towards the end of the blend (where the fades have gone far).
        let late: Vec<f64> = kb.iter().copied().filter(|t| *t > plan.mix_at + 0.8 * (plan.out_end - plan.mix_at) && *t < plan.out_end - 0.5).collect();
        let off = late.iter().filter(|t| ka.iter().map(|k| (k - **t).abs()).fold(f64::MAX, f64::min) > 0.03).count();
        assert!(off <= 1, "{off} of {} drums late in the blend off the beat", late.len());
        // The tempo of b over the blend is a's; some seconds after it, b is easing back; after the morph it's b's own.
        let tempo_near = |t0: f64| {
            let near: Vec<f64> = kb.iter().copied().filter(|t| *t >= t0 && *t < t0 + 6.0).collect();
            60.0 * (near.len() as f64 - 1.0) / (near[near.len() - 1] - near[0])
        };
        let during = tempo_near(plan.mix_at + 0.2);
        assert!((during - a_bpm).abs() < 1.0, "b during the blend: {during}");
        let after = tempo_near(plan.out_end + 6.0);
        assert!(after < a_bpm - 0.3 && after > b_bpm, "b easing back: {after}");
        let end_of_b = kb[kb.len() - 1];
        let last = tempo_near(end_of_b - 7.0);
        assert!((last - b_bpm).abs() < 1.0, "b at its own tempo by the end: {last}");
        // Nothing is missing: no silence of more than a second in the whole mix, no click at the joins.
        let audible: Vec<f64> = ka.iter().chain(&kb).copied().collect();
        let mut sorted = audible.clone();
        sorted.sort_by(f64::total_cmp);
        assert!(sorted.windows(2).all(|w| w[1] - w[0] < 1.0), "a gap in the mix");
        assert!(biggest_step(&out[frame_at(plan.mix_at - 1.0)..frame_at(plan.out_end + 1.0)]) < 0.6, "no click through the blend");
    }

    #[test]
    fn dj_does_not_beatmatch_what_it_is_not_sure_of_and_it_fades_as_smooth_does() {
        // A track with beats and one with none (a steady tone).
        let xa = drums(124.0, 0.3, 75.0);
        let tone: Vec<f32> = (0..(80 * RATE) as usize).map(|i| 0.3 * (i as f32 * 0.07).sin()).collect();
        let music = dj_list(&["a.wav", "t.wav"]);
        let open = played_opener(vec![("a.wav", xa.clone(), LEFT), ("t.wav", tone.clone(), RIGHT)]);
        let shelf = Shelf::new(None);
        // (A track that ends by dying away is left alone in every mode; one that is cut or faded would get a filter sweep in DJ.)
        let mut a = heard_drums(&music.files[0], &xa);
        a.shape = Shape { version: 1, fade_in: Sure::new(0.0, 85), ending: Ending::Decay, ending_at: Sure::new(a.silence.length - 3.0, 85) };
        shelf.put(&music.files[0], a);
        shelf.put(&music.files[1], heard_drums(&music.files[1], &tone));
        assert!(shelf.peek(&music.files[1]).unwrap().later.beats.confidence < 40, "a steady tone has no beat");
        let dj = Choice { mode: Mode::Dj, level: false, ..Choice::default() };
        let smooth = Choice { mode: Mode::Smooth, ..dj };
        let (mut f1, _) = dj_feeder(&music, open.clone(), dj, shelf.clone());
        let (mut f2, _) = dj_feeder(&music, open, smooth, shelf);
        assert!(feed_all(&mut f1, 200.0) == feed_all(&mut f2, 200.0), "the same as Smooth, sample for sample");
    }

    // ---- Auto DJ's equaliser and effects (phase 4) ----

    /// A made track of kicks like `drums`, but each on one steady pitch, so that its bass can be told from another's.
    fn bass_drums(bpm: f64, first: f64, seconds: f64, hz: f64) -> Vec<f32> {
        let rate = f64::from(RATE);
        let mut x = vec![0.0f32; (seconds * rate) as usize];
        let period = 60.0 / bpm;
        for i in 0.. {
            let at = first + i as f64 * period;
            if at > seconds - 0.2 {
                break;
            }
            let start = (at * rate) as usize;
            let level = if i % 4 == 0 { 0.9 } else { 0.5 };
            for k in 0..(0.12 * rate) as usize {
                let t = k as f64 / rate;
                if let Some(v) = x.get_mut(start + k) {
                    *v += (level * (-t * 25.0).exp() * (std::f64::consts::TAU * hz * t).sin()) as f32;
                }
            }
        }
        x
    }

    /// How big a tone is in a stretch of sound.
    fn tone_size(x: impl Iterator<Item = f32>, hz: f64) -> f64 {
        let x: Vec<f32> = x.collect();
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate() {
            let ph = std::f64::consts::TAU * hz * i as f64 / f64::from(RATE);
            re += f64::from(*v) * ph.cos();
            im += f64::from(*v) * ph.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len().max(1) as f64
    }

    /// Steps a feeder to its end, keeping the sound and what the decks said of the transition each step.
    fn feed_watching(feeder: &mut Feeder, most: f64) -> (Vec<[f32; 2]>, Vec<(f64, crate::autodj_fx::View)>) {
        let ring = Mutex::new(Ring::default());
        let mut views = Vec::new();
        while !lock(&ring).finished && (lock(&ring).frames.len() as f64) < most * f64::from(RATE) {
            feeder.step(&ring, CHUNK);
            if let Some(g) = lock(&ring).dj.as_ref().and_then(|d| d.going.as_ref()) {
                views.push((g.out_position, g.fx));
            }
        }
        let out = lock(&ring).frames.iter().copied().collect();
        (out, views)
    }

    #[test]
    fn the_bass_swap_hands_the_bass_from_one_deck_to_the_other_and_never_has_both() {
        let (xa, xb) = (bass_drums(124.0, 0.3, 75.0, 55.0), bass_drums(118.0, 0.45, 90.0, 85.0));
        let music = dj_list(&["a.wav", "b.wav"]);
        let open = played_opener(vec![("a.wav", xa.clone(), LEFT), ("b.wav", xb.clone(), RIGHT)]);
        let shelf = Shelf::new(None);
        let (a, b) = (heard_drums(&music.files[0], &xa), heard_drums(&music.files[1], &xb));
        shelf.put(&music.files[0], a.clone());
        shelf.put(&music.files[1], b.clone());
        let choice = Choice { mode: Mode::Dj, level: false, ..Choice::default() };
        let plan = crate::autodj::plan(&choice, crate::autodj::Track { analysis: Some(&a), seconds: None }, crate::autodj::Track { analysis: Some(&b), seconds: None }, true).unwrap();
        assert!(plan.beat.is_some());
        let fx = crate::autodj_fx::design(&choice, &plan, Some(&a), Some(&b), 1.0);
        let swap = fx.moves.expect("the bass is to be swapped").swap;
        let (mut feeder, _) = dj_feeder(&music, open, choice, shelf);
        let (out, views) = feed_watching(&mut feeder, 200.0);
        keep_wav("dj-bass-swap.wav", &out);
        // Beat by beat through the blend: the size of a's bass on its side and of b's on its, each against its fade.
        let period = 60.0 / 124.0;
        let beats: Vec<f64> = (0..).map(|i| 0.3 + i as f64 * period).skip_while(|t| *t < plan.mix_at - 1e-6).take_while(|t| *t < plan.out_end - 0.3).collect();
        let size = |side: usize, hz: f64, t: f64| tone_size(out[frame_at(t)..frame_at(t + 0.17)].iter().map(|f| f[side]), hz);
        let rows: Vec<(f64, f64, f64)> = beats.iter().map(|t| (*t, size(0, 55.0, *t) / f64::from(plan.out_gain(*t)).max(0.2), size(1, 85.0, *t) / f64::from(plan.in_gain(*t - plan.mix_at)).max(0.2))).collect();
        let a_before = rows.iter().filter(|r| r.0 < swap - 0.1).map(|r| r.1).fold(0.0, f64::max);
        let b_after = rows.iter().filter(|r| r.0 > swap + 0.1).map(|r| r.2).fold(0.0, f64::max);
        assert!(a_before > 0.05 && b_after > 0.05, "both basses are heard in their turn: {a_before} {b_after}");
        for (t, a_bass, b_bass) in &rows {
            let (a_share, b_share) = (a_bass / a_before, b_bass / b_after);
            assert!(a_share.min(b_share) < 0.2, "both basses at {t}: a {a_share:.2}, b {b_share:.2} (swap at {swap})");
            if *t < swap - 0.1 {
                assert!(b_share < 0.2, "b's bass is held down until the swap: {b_share:.2} at {t}");
            }
            if *t > swap + 0.1 {
                assert!(a_share < 0.2, "a's bass is gone after the swap: {a_share:.2} at {t}");
            }
        }
        assert!(rows.iter().any(|r| r.0 < swap - 0.1) && rows.iter().any(|r| r.0 > swap + 0.1));
        // The decks say so: the equalisers' lows, as the tab shows them.
        let (early, late) = (views.first().expect("watched"), views.last().unwrap());
        assert!(early.1.effect.is_none());
        let (o, i) = (early.1.out.unwrap(), early.1.inc.unwrap());
        assert!(o[0] > 0.99 && i[0] < 0.01, "at first a's bass is in and b's is out: {o:?} {i:?}");
        let (o, i) = (late.1.out.unwrap(), late.1.inc.unwrap());
        assert!(o[0] < 0.01 && i[0] > 0.99, "at the end the other way: {o:?} {i:?}");
        assert!(views.iter().all(|v| v.1.out.unwrap()[0].min(v.1.inc.unwrap()[0]) < 0.5));
        // The mix goes through no click, and is never over the ceiling.
        assert!(biggest_step(&out[frame_at(plan.mix_at - 1.0)..frame_at(plan.out_end + 2.0)]) < 0.6, "no click through the swap");
        assert!(out.iter().all(|f| f[0].abs() <= 1.0001 && f[1].abs() <= 1.0001), "the limiter holds");
        // Once the transition is over the incoming track is left as it is: its deck's equaliser has let go.
        assert!(feeder.dj.as_ref().unwrap().eq.iter().all(|e| e.idle()));
    }

    #[test]
    fn a_track_ending_abruptly_that_cannot_be_matched_echoes_its_last_bar_on_the_beat() {
        let (bpm, first) = (124.0, 0.3);
        let (xa, xb) = (bass_drums(bpm, first, 75.0, 55.0), bass_drums(80.0, 0.45, 60.0, 85.0));
        let music = dj_list(&["a.wav", "b.wav"]);
        let open = played_opener(vec![("a.wav", xa.clone(), LEFT), ("b.wav", xb.clone(), RIGHT)]);
        let shelf = Shelf::new(None);
        let mut a = heard_drums(&music.files[0], &xa);
        a.shape = Shape { version: 1, fade_in: Sure::new(0.0, 85), ending: Ending::Abrupt, ending_at: Sure::new(a.silence.length - 0.2, 85) };
        let b = heard_drums(&music.files[1], &xb);
        shelf.put(&music.files[0], a.clone());
        shelf.put(&music.files[1], b.clone());
        let choice = Choice { mode: Mode::Dj, level: false, ..Choice::default() };
        let plan = crate::autodj::plan(&choice, crate::autodj::Track { analysis: Some(&a), seconds: None }, crate::autodj::Track { analysis: Some(&b), seconds: None }, true).unwrap();
        assert!(plan.beat.is_none(), "124 and 80 are too far apart");
        let fx = crate::autodj_fx::design(&choice, &plan, Some(&a), Some(&b), 1.0);
        assert_eq!(fx.effect, Some(crate::autodj_fx::Effect::Echo));
        let (mut feeder, _) = dj_feeder(&music, open, choice, shelf);
        let (out, views) = feed_watching(&mut feeder, 200.0);
        keep_wav("dj-echo-out.wav", &out);
        assert!(views.iter().any(|v| v.1.effect == Some(crate::autodj_fx::Effect::Echo)), "the tab is told");
        // a is on the left. Its kicks are on its beats; after it has gone, what is heard on the left is the echo, and
        // each repeat is a beat on.
        let left: Vec<f32> = out.iter().map(|f| f[0]).collect();
        let echoes: Vec<f64> = kick_times(left.iter().copied().skip(frame_at(plan.out_end + 0.3)), 0.02).into_iter().map(|t| t + plan.out_end + 0.3).collect();
        assert!(echoes.len() >= 3, "repeats heard after a has gone: {echoes:?}");
        for t in &echoes {
            let beats = (t - first) / (60.0 / bpm);
            let off = (beats - beats.round()).abs() * 60.0 / bpm;
            assert!(off < 0.012, "a repeat at {t} is {off} s off a's beat");
        }
        assert!(echoes.len() <= 12, "and it dies away: {}", echoes.len());
        assert!(out.iter().all(|f| f[0].abs() <= 1.0001 && f[1].abs() <= 1.0001), "the limiter holds");
        assert!(biggest_step(&out[frame_at(plan.mix_at - 1.0)..]) < 0.9, "no click");
    }

    #[test]
    fn crazy_stops_the_track_going_out_on_a_bar_and_brings_the_next_in_on_it() {
        for trick in [crate::autodj_fx::Trick::Spinback, crate::autodj_fx::Trick::Brake, crate::autodj_fx::Trick::Scratch] {
            let (xa, xb) = (drums(124.0, 0.3, 75.0), drums(120.0, 0.45, 90.0));
            let choice = Choice { mode: Mode::Crazy, level: false, ..Choice::default() };
            let (music, a, b) = (0..2000)
                .find_map(|n| {
                    let first = format!("a{n}.wav");
                    let music = dj_list(&[first.as_str(), "b.wav"]);
                    let (a, b) = (heard_drums(&music.files[0], &xa), heard_drums(&music.files[1], &xb));
                    (crate::autodj_fx::trick_for(&a, &b) == Some(trick)).then_some((music, a, b))
                })
                .expect("a pair with this trick");
            let first = Path::new(&music.files[0]).file_name().unwrap().to_string_lossy().into_owned();
            let open = played_opener(vec![(first.as_str(), xa.clone(), LEFT), ("b.wav", xb.clone(), RIGHT)]);
            let shelf = Shelf::new(None);
            shelf.put(&music.files[0], a.clone());
            shelf.put(&music.files[1], b.clone());
            let plan = crate::autodj::plan(&choice, crate::autodj::Track { analysis: Some(&a), seconds: None }, crate::autodj::Track { analysis: Some(&b), seconds: None }, true).unwrap();
            assert_eq!(plan.kind, Kind::Overlap, "{trick:?}");
            let (mut feeder, _) = dj_feeder(&music, open, choice, shelf);
            let (out, views) = feed_watching(&mut feeder, 200.0);
            keep_wav(&format!("crazy-{trick:?}.wav").to_lowercase(), &out);
            assert!(views.iter().any(|v| v.1.effect == Some(crate::autodj_fx::Effect::Trick(trick))));
            // The new track is heard from the beat the trick starts on, at full.
            let kb = kick_times(out.iter().map(|f| f[1]), 0.02);
            assert!(kb[0] >= plan.mix_at - 0.05 && kb[0] < plan.mix_at + 0.3, "{trick:?}: b from {} for a plan from {}", kb[0], plan.mix_at);
            // The old one is silent from the trick's end, and until then louder than nothing.
            let until = heard_until(&out, 0);
            assert!(until < plan.out_end + 0.15, "{trick:?}: a is heard until {until}, the trick ends at {}", plan.out_end);
            assert!(out[frame_at(plan.mix_at)..frame_at(plan.out_end)].iter().any(|f| f[0].abs() > 0.05));
            assert!(biggest_step(&out[frame_at(plan.mix_at - 0.5)..frame_at(plan.out_end + 1.0)]) < 0.9, "{trick:?}: no click");
            assert!(out.iter().all(|f| f[0].abs() <= 1.0001 && f[1].abs() <= 1.0001), "the limiter holds");
        }
    }

    #[test]
    fn dj_without_a_reason_to_use_the_decks_leaves_the_tracks_exactly_as_smooth_does_and_smooth_radio_album_never_touch_them() {
        let (xa, xb) = (drums(124.0, 0.3, 60.0), drums(80.0, 0.45, 60.0));
        let music = dj_list(&["a.wav", "b.wav"]);
        let open = played_opener(vec![("a.wav", xa.clone(), LEFT), ("b.wav", xb.clone(), RIGHT)]);
        let shelf = Shelf::new(None);
        let mut a = heard_drums(&music.files[0], &xa);
        // A natural ending: never worked on.
        a.shape = Shape { version: 1, fade_in: Sure::new(0.0, 85), ending: Ending::Decay, ending_at: Sure::new(a.silence.length - 3.0, 85) };
        shelf.put(&music.files[0], a);
        shelf.put(&music.files[1], heard_drums(&music.files[1], &xb));
        for crazy in [Mode::Dj, Mode::Crazy] {
            let (mut f1, _) = dj_feeder(&music, open.clone(), Choice { mode: crazy, level: false, ..Choice::default() }, shelf.clone());
            let (mut f2, _) = dj_feeder(&music, open.clone(), Choice { mode: Mode::Smooth, level: false, ..Choice::default() }, shelf.clone());
            assert!(feed_all(&mut f1, 200.0) == feed_all(&mut f2, 200.0), "{crazy:?} on a natural ending is Smooth, sample for sample");
        }
    }
}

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

/// A chip tune (SID, YM, VGM, VGZ or AY), played by `chiptune`.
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
        let file = crate::chiptune::open(&bytes, &name)?;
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
}

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The settings of a running list that can change without starting it again: the person can turn shuffle or repeat
/// on or off while it plays, and the sound goes on as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Live {
    shuffle: bool,
    looping: bool,
    repeat_one: bool,
}

impl Live {
    fn of(music: &Music) -> Live {
        Live { shuffle: music.shuffle, looping: music.looping, repeat_one: music.repeat_one }
    }
}

/// Walks a playlist: which track is on, and the next when it ends.
struct Feeder {
    spec: Music,
    /// What the lane says shuffle and repeat are now, which the feeder takes up at its next step.
    live: Arc<Mutex<Live>>,
    rate: u32,
    open: Opener,
    /// The files in the order they play: the list's, or shuffled.
    order: Vec<usize>,
    at: usize,
    source: Option<Box<dyn Source>>,
    current: String,
    /// Where to start the first track, once.
    resume: Option<Place>,
    seed: u64,
    /// Files in a row that couldn't be played, to stop when none can.
    failed_in_a_row: usize,
}

impl Feeder {
    fn new(spec: Music, live: Arc<Mutex<Live>>, rate: u32, resume: Option<Place>, open: Opener, seed: u64) -> Feeder {
        let mut feeder = Feeder { spec, live, rate, open, order: Vec::new(), at: 0, source: None, current: String::new(), resume: None, seed: seed | 1, failed_in_a_row: 0 };
        feeder.plan();
        if let Some(place) = resume
            && let Some(index) = feeder.spec.files.iter().position(|f| *f == place.file)
            && let Some(at) = feeder.order.iter().position(|&i| i == index)
        {
            feeder.at = at;
            feeder.resume = Some(place);
        }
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
    }

    /// Takes up a change to shuffle or repeat. The track playing goes on: turning shuffle on mixes up only the tracks
    /// still to come, and turning it off carries on from this track in the list's own order.
    fn sync(&mut self) {
        let now = *lock(&self.live);
        if now == Live::of(&self.spec) {
            return;
        }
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
            }
        }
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

    /// Makes up to `frames` more frames of sound for the queue.
    fn step(&mut self, ring: &Mutex<Ring>, frames: usize) {
        self.sync();
        if self.order.is_empty() {
            lock(ring).finished = true;
            return;
        }
        if self.source.is_none() {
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
                    return;
                }
            }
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
    fn start(name: &str, spec: &Music, rate: u32, resume: Option<Place>, open: &Opener, level: f32, threaded: bool) -> (Lane, Option<Feeder>) {
        let ring = Arc::new(Mutex::new(Ring::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let skip = Arc::new(AtomicBool::new(false));
        let back = Arc::new(AtomicBool::new(false));
        let seek = Arc::new(AtomicU64::new(0));
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) ^ (name.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let live = Arc::new(Mutex::new(Live::of(spec)));
        let feeder = Feeder::new(spec.clone(), live.clone(), rate, resume, open.clone(), seed);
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
                    lock(&ring).frames.clear();
                }
                if back.swap(false, Ordering::Relaxed) {
                    feeder.back_track();
                    lock(&ring).frames.clear();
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
        if let Some(source) = self.source.as_mut() {
            source.seek(seconds);
            let (now, order, row) = source.place();
            let mut ring = lock(ring);
            ring.frames.clear();
            ring.at.seconds = now;
            ring.at.order = order;
            ring.at.row = row;
        }
    }

    /// Goes on to the next track at once.
    fn skip_track(&mut self) {
        if !self.advance() {
            self.at = 0;
        }
        self.resume = None;
        self.failed_in_a_row = 0;
    }

    /// Back: to the start of this track if it's a few seconds in, as a CD player does, or else to the track before
    /// (round to the last from the first).
    fn back_track(&mut self) {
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
}

impl Mixer {
    pub fn new(rate: u32, open: Opener) -> Mixer {
        Mixer { rate: rate.max(8000), lanes: Vec::new(), settings: Settings::default(), pause_gain: 1.0, front: None, places: HashMap::new(), open, threaded: true, feeders: Vec::new(), eq: crate::limamp_eq::Equaliser::new(rate), balance: 0.0, tap: Arc::new(Mutex::new(crate::limamp_vis::Tap::default())) }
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
        Some(Now { about: ring.about.clone(), heard })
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
                lock(&lane.ring).frames.clear();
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
            let (lane, feeder) = Lane::start(n, music, self.rate, resume, &self.open, level, self.threaded);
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
        out.fill(0.0);
        let frames = out.len() / 2;
        let rate = self.rate as f32;
        // Paused is silence that doesn't use up the queues, so it carries on from where it stopped.
        let pause_step = 1.0 / (PAUSE_SECONDS * rate);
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
            for frame in out.as_chunks_mut::<2>().0 {
                pause = if pause < pause_target { (pause + pause_step).min(pause_target) } else { (pause - pause_step).max(pause_target) };
                lane.presence = if lane.presence < lane.target { (lane.presence + step).min(lane.target) } else { (lane.presence - step).max(lane.target) };
                lane.level += (want - lane.level) * slew.min(1.0);
                let gain = (lane.presence * std::f32::consts::FRAC_PI_2).sin() * lane.level * pause;
                let mut got = ring.frames.pop_front().unwrap_or([0.0, 0.0]);
                if is_limamp {
                    if eq_on {
                        got = self.eq.process(got);
                    }
                    got = [got[0] * left_gain, got[1] * right_gain];
                    heard.push(got);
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

/// The speakers theme music plays through, and the stream into them.
pub struct Engine {
    pub mixer: Arc<Mutex<Mixer>>,
    stream: Option<cpal::Stream>,
    /// There's no way to play: not tried again until asked for.
    pub failed: bool,
    /// A stream made for the tests, which plays nowhere.
    open_for_tests: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Engine { mixer: Arc::new(Mutex::new(Mixer::new(44_100, real_opener()))), stream: None, failed: false, open_for_tests: false }
    }
}

impl Engine {
    pub fn is_open(&self) -> bool {
        self.stream.is_some() || self.open_for_tests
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
    }
}

#[cfg(test)]
mod tests {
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
    fn module() -> Vec<u8> {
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
}

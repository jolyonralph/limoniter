//! The preview's player for music and sound: tracker modules (ProTracker, Scream Tracker 3, FastTracker 2 and
//! Impulse Tracker) played by Limoniter's own player, and sound files (MP3, WAV, FLAC, Ogg, AIFF, 8SVX, VOC, AU).
//! Play and pause, stop, loop, and a slider to move through it; for a module, the pattern as it plays, with each
//! channel's number to switch it off and on. It goes on playing while other files are worked on, until it's
//! stopped, another is played, or its file is closed. Save as WAV saves it as it plays (without the channels
//! switched off), and a module's samples can be saved as 8SVX sounds.

use super::{Limoniter, theme};
use crate::sound::{SoundPlayer, clock};
use crate::tracker::{Song, play::Player};
use cpal::traits::{DeviceTrait, StreamTrait};
use crate::chiptune;
use cpal::{FromSample, SampleFormat, SizedSample};
use eframe::egui::{self, Button, RichText, Ui};
use std::sync::{Arc, Mutex, PoisonError};

enum Source {
    Tracker(Box<Player>),
    Sound(Box<SoundPlayer>),
    /// Sound files one after another, round and round.
    Queue(Box<crate::sound_queue::SoundQueue>),
    /// A chip song from the tracker, streamed through its chip.
    ChipSong(Box<crate::chiptrack::export::ChipPlayer>),
    Chip(Box<chiptune::Player>),
}

impl Source {
    fn render(&mut self, out: &mut [f32]) {
        match self {
            Source::Tracker(player) => {
                // Enhanced as chosen in the settings (shared with the Audioscape), read as each piece is mixed.
                player.set_enhancements(crate::tracker::enhance::chosen());
                player.render(out);
            }
            Source::Sound(player) => player.render(out),
            Source::Queue(queue) => queue.render(out),
            Source::ChipSong(player) => player.render(out),
            Source::Chip(player) => player.render(out),
        }
    }

    fn time(&self) -> f64 {
        match self {
            Source::Tracker(player) => player.time,
            Source::Sound(player) => player.time(),
            Source::Queue(queue) => queue.time(),
            Source::ChipSong(player) => player.time,
            Source::Chip(player) => player.time(),
        }
    }

    fn ended(&self) -> bool {
        match self {
            Source::Tracker(player) => player.ended,
            Source::Sound(player) => player.ended(),
            Source::Queue(_) => false,
            Source::ChipSong(player) => player.ended,
            Source::Chip(player) => player.ended(),
        }
    }
}

/// What the speakers' thread and the window share.
struct Shared {
    source: Source,
    paused: bool,
    looping: bool,
    /// The last of the mixed sound, for the display over music that isn't a module.
    tap: crate::limamp_vis::Tap,
    /// How loud it plays: the preview's volume.
    level: Level,
    /// The 1970s deck: its keys, the tape winding, and its clunks.
    tape: Tape,
}

/// The 1970s deck's part of the player: its keys' latches, the tape winding (with its cue and review sound), the
/// clunks still to be heard, and where to go when a winding ends on music that can't be read while it winds.
#[derive(Default)]
struct Tape {
    keys: crate::decade_display::deck::Keys,
    cue: Option<crate::tape_cue::Cue>,
    effects: crate::tape_cue::Effects,
    parked: Option<f64>,
    seed: u32,
}

/// The preview's volume as the speakers' thread plays it, and the knob's detent clicks still to be heard.
struct Level {
    gain: f32,
    muted: bool,
    /// Clicks owed, and how far into the one sounding.
    clicks: u32,
    click_at: usize,
}

impl Default for Level {
    fn default() -> Self {
        Level { gain: preview_gain(), muted: false, clicks: 0, click_at: 0 }
    }
}

/// A detent's click: a few milliseconds of a high, quickly fading tone, quiet.
const CLICK_SECONDS: f32 = 0.004;

/// The preview's volume as last chosen (the gain's bits), so music starts at it before the window has drawn a frame.
static PREVIEW_GAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);

fn preview_gain() -> f32 {
    // Tests run side by side, so each starts at full volume rather than whatever another chose.
    if cfg!(test) { 1.0 } else { f32::from_bits(PREVIEW_GAIN.load(std::sync::atomic::Ordering::Relaxed)) }
}

/// Keeps the preview's volume for music started from now on.
pub(super) fn choose_preview_volume(volume: u8) {
    PREVIEW_GAIN.store(crate::decade_display::gain(volume, false).to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// The "document" a preview plays for: none.
pub(super) const PREVIEW: u64 = u64::MAX;

/// What the player knows of a chip tune file: for its song list and the SID's choices.
struct ChipUi {
    file: Arc<chiptune::ChipFile>,
    song: usize,
    options: chiptune::Options,
}

pub struct Music {
    /// The document it's playing, and the version of it.
    pub(super) doc: u64,
    shared: Arc<Mutex<Shared>>,
    /// None for a picture or a test, which has no speakers: the window then mixes the sound itself.
    _stream: Option<cpal::Stream>,
    rate: u32,
    length: Option<f64>,
    song: Option<Arc<Song>>,
    /// Channels switched off, for a module.
    silenced: Vec<bool>,
    /// Where the slider was let go, to seek to once it's let go of.
    dragging: Option<f64>,
    /// Set for chip music (SID, YM, VGM and AY): its songs and options.
    chip: Option<ChipUi>,
    /// The text spectrum's levels, smoothed: one for each channel of a module, and one for the whole sound.
    channel_levels: Vec<crate::text_spectrum::Smoothed>,
    whole_levels: crate::text_spectrum::Smoothed,
    /// The right channel's, and whether the sound is shown split in two (a stereo one), not across the whole width.
    right_levels: crate::text_spectrum::Smoothed,
    split: bool,
    /// How many characters wide the spectrum over other music is: as wide as the position bar, as last drawn.
    columns: usize,
    /// The latest sound, left and right, for the Decade slider's looks (the scope, the waveform, the meters).
    recent: [Vec<f32>; 2],
    /// What those looks keep from frame to frame (see `decade_display`).
    looks: crate::decade_display::State,
    /// The player it is: the preview's, or the tracker's (which plays a song being edited).
    pub(super) who: crate::play_link::Who,
    /// What plays is a whole file, so that it is one playback with the same file in another player (not a pattern, or
    /// a note heard as it's entered).
    pub(super) whole: bool,
    /// The file it plays, as it was when it started: set by what started it, when the document had no changes. (The
    /// tracker's is worked out from its document as it goes, as the song there changes.)
    pub(super) file: Option<crate::play_link::FileId>,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The speakers, and the rate they play at.
fn speakers() -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    crate::sound_device::speakers(crate::i18n::tr("There's no sound device to play through."))
}

/// Mixes the next sound into `scratch` (stereo, interleaved), and keeps what the display over it looks at (before
/// the volume, so the looks show the music however loud it's played).
fn fill(shared: &mut Shared, scratch: &mut [f32], rate: u32) {
    if let Source::Tracker(player) = &mut shared.source {
        player.tapping = true;
    }
    if let Some(cue) = &mut shared.tape.cue {
        // Winding: the cue and review sound, from fragments of the music around the moving tape.
        let source = &mut shared.source;
        cue.render(scratch, &mut |start, frames| read_at(source, start, frames));
        for frame in scratch.as_chunks::<2>().0 {
            shared.tap.push(*frame);
        }
        if cue.finished() {
            // Wound down: on from where the tape got to (a sound file goes there at once; other music when the
            // window next looks, as getting there may take a while).
            let at = cue.position;
            match &mut shared.source {
                Source::Sound(player) => player.seek(at),
                _ => shared.tape.parked = Some(at),
            }
            shared.tape.cue = None;
        }
    } else if shared.paused {
        scratch.fill(0.0);
    } else {
        shared.source.render(scratch);
        if !matches!(shared.source, Source::Tracker(_)) {
            for frame in scratch.as_chunks::<2>().0 {
                shared.tap.push(*frame);
            }
        }
        // A sound file that's to loop starts again as it ends; a module loops by itself.
        if shared.looping
            && let Source::Sound(player) = &mut shared.source
            && player.ended()
        {
            player.seek(0.0);
        }
    }
    let level = &mut shared.level;
    let gain = if level.muted { 0.0 } else { level.gain };
    if gain != 1.0 {
        scratch.iter_mut().for_each(|s| *s *= gain);
    }
    // The knob's clicks, one after another, heard whatever the volume, as a knob's are.
    let length = ((rate as f32 * CLICK_SECONDS) as usize).max(1);
    for frame in scratch.as_chunks_mut::<2>().0 {
        if level.click_at == 0 && level.clicks == 0 {
            break;
        }
        if level.click_at == 0 {
            level.clicks -= 1;
        }
        let t = level.click_at as f32 / rate as f32;
        let click = (t * 2600.0 * std::f32::consts::TAU).sin() * (-t / (CLICK_SECONDS / 4.0)).exp() * 0.08;
        frame[0] += click;
        frame[1] += click;
        level.click_at = (level.click_at + 1) % length;
    }
    // The deck's clunks, heard whatever the volume and whether or not anything plays.
    shared.tape.effects.mix(scratch);
}

/// `frames` frames of the music from `start` seconds in, for the cue and review sound: a sound file goes there and
/// plays them; other music (chip tunes, whose players would take a while to get anywhere) is silent while winding.
fn read_at(source: &mut Source, start: f64, frames: usize) -> Vec<[f32; 2]> {
    match source {
        Source::Sound(player) => {
            player.seek(start);
            let mut out = vec![0.0; frames * 2];
            player.render(&mut out);
            out.as_chunks::<2>().0.to_vec()
        }
        _ => vec![[0.0; 2]; frames],
    }
}

fn stream<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Shared>>) -> Result<cpal::Stream, String> {
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate.max(1);
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _| {
                let frames = data.len() / channels;
                scratch.resize(frames * 2, 0.0);
                fill(&mut lock(&shared), &mut scratch, rate);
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

/// What a file is to be played as: a module, or a sound file.
pub fn playable(head: &[u8], name: &str) -> bool {
    crate::midi_file::looks_like(head) || crate::midi_file::named_as_midi(name) || crate::tracker::pc_format(head).is_some() || crate::protracker::has_module_tag(head) || crate::protracker::named_as_module(name) || crate::sound::recognised(head, name) || crate::chiptune::recognised(head, name) || crate::chiptune::is_vgm_or_ay(head, name) || crate::chiptune::is_sndh(name)
}

impl Music {
    /// Whether it's playing this document's file.
    pub(super) fn is_for(&self, doc: u64) -> bool {
        self.doc == doc
    }

    /// Whether it's making sound now: not paused, and not at its end.
    pub(super) fn is_sounding(&self) -> bool {
        let shared = lock(&self.shared);
        !shared.paused && !shared.source.ended()
    }

    pub(super) fn start(doc: u64, bytes: Vec<u8>, name: &str) -> Result<Music, String> {
        if chiptune::is_sndh(name) {
            return Err(chiptune::sndh_says());
        }
        let chip_file = if chiptune::recognised(&bytes[..bytes.len().min(0x80)], name) || chiptune::is_vgm_or_ay(&bytes[..bytes.len().min(0x80)], name) {
            chiptune::use_kept_songlengths();
            Some(Arc::new(chiptune::open(&bytes, name)?))
        } else {
            None
        };
        let (device, config) = speakers()?;
        Self::start_on(doc, bytes, name, Some((device, config)), chip_file)
    }

    /// Starts a file with no speakers, for a picture: the window mixes what it shows, as the sound would be.
    pub(super) fn start_silent(doc: u64, bytes: Vec<u8>, name: &str) -> Result<Music, String> {
        let chip_file = if chiptune::recognised(&bytes[..bytes.len().min(0x80)], name) || chiptune::is_vgm_or_ay(&bytes[..bytes.len().min(0x80)], name) { Some(Arc::new(chiptune::open(&bytes, name)?)) } else { None };
        Self::start_on(doc, bytes, name, None, chip_file)
    }

    fn start_on(doc: u64, bytes: Vec<u8>, name: &str, speakers: Option<(cpal::Device, cpal::SupportedStreamConfig)>, chip_file: Option<Arc<chiptune::ChipFile>>) -> Result<Music, String> {
        let rate = speakers.as_ref().map_or(44_100, |(_, config)| config.sample_rate());
        let tracker = chip_file.is_none() && crate::music_export::is_module(&bytes, name);
        let mut chip = None;
        let mut cover = None;
        let mut track = crate::decade_display::Track::default();
        let mut overview = None;
        let (source, length, song) = if let Some(file) = chip_file {
            track = crate::decade_display::Track { title: file.info.title.clone(), artist: file.info.author.clone(), tagged: !file.info.title.is_empty() || !file.info.author.is_empty() };
            let (song, options) = (file.info.start, chiptune::Options::default());
            let player = file.player(song, rate, options)?;
            let length = player.length();
            chip = Some(ChipUi { file, song, options });
            (Source::Chip(Box::new(player)), length, None)
        } else if tracker {
            let song = Arc::new(crate::tracker::load(&bytes, name)?);
            let length = Player::duration(&song);
            (Source::Tracker(Box::new(Player::new(song.clone(), rate))), length, Some(song))
        } else {
            // The bytes are kept (shared) for the 2010s look's waveform, worked out if it's shown.
            let kept: Arc<[u8]> = Arc::from(&bytes[..]);
            let player = SoundPlayer::new(bytes, name, rate)?;
            let length = player.info.seconds;
            // Its cover and tags, read with it, are the 2010s look's.
            cover = player.info.cover.clone();
            let tag = |label: &str| player.info.tags.iter().find(|(l, _)| l == label).map(|(_, v)| v.clone()).unwrap_or_default();
            let title = tag("Title");
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            let artist = tag("Artist");
            let tagged = !title.is_empty() || !artist.is_empty();
            track = crate::decade_display::Track { title: if title.is_empty() { stem.to_string() } else { title }, artist, tagged };
            overview = length.map(|seconds| (kept, seconds));
            (Source::Sound(Box::new(player)), length, None)
        };
        let channels = song.as_ref().map_or(0, |s| s.channels);
        let shared = Arc::new(Mutex::new(Shared { source, paused: false, looping: false, tap: Default::default(), level: Default::default(), tape: Default::default() }));
        let stream = match speakers {
            Some((device, config)) => {
                let format = config.sample_format();
                let config: cpal::StreamConfig = config.config();
                let stream = match format {
                    SampleFormat::F32 => stream::<f32>(&device, &config, shared.clone()),
                    SampleFormat::I16 => stream::<i16>(&device, &config, shared.clone()),
                    SampleFormat::U16 => stream::<u16>(&device, &config, shared.clone()),
                    SampleFormat::I32 => stream::<i32>(&device, &config, shared.clone()),
                    other => Err(crate::i18n::tf!("The sound device wants samples as {other}, which Limoniter doesn't make.")),
                }?;
                stream.play().map_err(|e| crate::i18n::tf!("The sound device wouldn't start ({e})."))?;
                Some(stream)
            }
            None => None,
        };
        let mut music = Music { doc, shared, _stream: stream, rate, length, song, silenced: vec![false; channels], dragging: None, chip, channel_levels: Vec::new(), whole_levels: Default::default(), right_levels: Default::default(), split: false, columns: crate::text_spectrum::WIDE_BANDS, recent: Default::default(), looks: Default::default(), who: crate::play_link::Who::Preview, whole: true, file: None };
        music.looks.set_cover(cover);
        music.looks.set_track(track);
        if let Some((bytes, seconds)) = overview {
            music.looks.keep_for_overview(bytes, name, seconds);
        }
        Ok(music)
    }

    /// Starts several sound files playing one after another, round and round, with no gap between them, but for `gap` seconds of silence after the last (and with
    /// no speakers when `silent`, for a picture or a test, which then plays only as the window advances it).
    pub(super) fn start_queue(doc: u64, songs: &[(&[u8], &str)], gap: f64, silent: bool) -> Result<Music, String> {
        let speakers = if silent { None } else { Some(speakers()?) };
        let rate = speakers.as_ref().map_or(44_100, |(_, config)| config.sample_rate());
        let source = Source::Queue(Box::new(crate::sound_queue::SoundQueue::new(songs, gap, rate)?));
        let mut music = match speakers {
            Some((device, config)) => Self::open_stream(doc, device, config, source, rate)?,
            None => {
                let shared = Arc::new(Mutex::new(Shared { source, paused: false, looping: false, tap: Default::default(), level: Default::default(), tape: Default::default() }));
                Music { doc, shared, _stream: None, rate, length: None, song: None, silenced: Vec::new(), dragging: None, chip: None, channel_levels: Vec::new(), whole_levels: Default::default(), right_levels: Default::default(), split: false, columns: crate::text_spectrum::WIDE_BANDS, recent: Default::default(), looks: Default::default(), who: crate::play_link::Who::Preview, whole: true, file: None }
            }
        };
        music.who = crate::play_link::Who::Preview;
        music.whole = true;
        Ok(music)
    }

    /// For sound files playing one after another: goes to a song (counting those finished, round and round) and a time in it.
    pub(super) fn seek_queue(&mut self, finished: u64, seconds: f64) {
        if let Source::Queue(queue) = &mut lock(&self.shared).source {
            queue.seek(finished, seconds);
        }
    }

    /// For sound files playing one after another: how many have finished so far.
    pub(super) fn songs_finished(&self) -> u64 {
        match &lock(&self.shared).source {
            Source::Queue(queue) => queue.finished(),
            _ => 0,
        }
    }

    /// Starts a song being edited playing, at a position and row, through the speakers.
    pub(super) fn start_song(doc: u64, song: Arc<Song>, at: (usize, usize), silenced: &[bool], looping: bool) -> Result<Music, String> {
        let (device, config) = speakers()?;
        let rate = config.sample_rate();
        let mut music = Self::open_stream(doc, device, config, Source::Tracker(Box::new(Player::new(song.clone(), rate))), rate)?;
        music.song = Some(song.clone());
        music.set_song(song, at, silenced, looping);
        Ok(music)
    }

    /// Starts a chip song being edited playing, at a position and row, through the speakers.
    pub(super) fn start_chip(doc: u64, song: &crate::chiptrack::ChipSong, at: (usize, usize), muted: &[bool], looping: bool) -> Result<Music, String> {
        let (device, config) = speakers()?;
        let rate = config.sample_rate();
        let mut player = crate::chiptrack::export::ChipPlayer::new(song, rate);
        player.replayer.seek(at.0, at.1);
        player.replayer.muted = muted.to_vec();
        player.replayer.muted.resize(song.tracks(), false);
        player.looping = looping;
        Self::open_stream(doc, device, config, Source::ChipSong(Box::new(player)), rate)
    }

    /// Plays another version of a chip song from where this one is.
    pub(super) fn set_chip_song(&mut self, song: &crate::chiptrack::ChipSong, muted: &[bool]) {
        if let Source::ChipSong(player) = &mut lock(&self.shared).source {
            player.set_song(song);
            player.replayer.muted = muted.to_vec();
            player.replayer.muted.resize(song.tracks(), false);
        }
    }

    /// Where a chip song is, its tracks' levels and the last stretch of its sound.
    pub(super) fn chip_state(&self) -> Option<((usize, usize), Vec<f32>, Vec<f32>)> {
        match &lock(&self.shared).source {
            Source::ChipSong(player) => Some((player.place(), player.replayer.levels(), player.scope.clone())),
            _ => None,
        }
    }

    /// Plays another version of the song from where this one is (or a place, for a first start).
    pub(super) fn set_song(&mut self, song: Arc<Song>, at: (usize, usize), silenced: &[bool], looping: bool) {
        let mut fresh = Player::new(song.clone(), self.rate);
        fresh.looping = looping;
        fresh.silenced = silenced.to_vec();
        fresh.silenced.resize(song.channels, false);
        // A place the song can't reach is played from the start.
        if !fresh.seek_place(at.0, at.1) {
            fresh = Player::new(song.clone(), self.rate);
            fresh.looping = looping;
            fresh.silenced = silenced.to_vec();
            fresh.silenced.resize(song.channels, false);
        }
        self.song = Some(song);
        lock(&self.shared).source = Source::Tracker(Box::new(fresh));
    }

    /// Channels switched off, for a song being edited.
    pub(super) fn set_silenced(&mut self, silenced: &[bool]) {
        if let Source::Tracker(player) = &mut lock(&self.shared).source {
            player.silenced = silenced.to_vec();
            player.silenced.resize(player.song.channels, false);
        }
    }

    /// Whether it's still making sound.
    pub(super) fn sounding(&self) -> bool {
        self.is_sounding()
    }

    /// Where the song is, if it's a module.
    pub(super) fn place(&self) -> Option<crate::tracker::play::Place> {
        match &lock(&self.shared).source {
            Source::Tracker(player) => Some(player.place()),
            Source::Sound(_) | Source::Queue(_) | Source::ChipSong(_) | Source::Chip(_) => None,
        }
    }

    pub(super) fn belongs_to(&self, doc: u64) -> bool {
        self.doc == doc
    }

    /// Plays on by `seconds` with no speakers, as the window's drawing does for a picture.
    #[cfg(test)]
    pub(super) fn advance(&mut self, seconds: f64) {
        let mut scratch = vec![0.0; (f64::from(self.rate) * seconds) as usize * 2];
        fill(&mut lock(&self.shared), &mut scratch, self.rate);
    }

    /// Held where it is, or going on.
    pub(super) fn set_paused(&mut self, on: bool) {
        lock(&self.shared).paused = on;
    }

    /// Seconds in, whether it's held, whether it has run out, and (for chip music) the song and (for a module) the
    /// order and row: what a view of the same file in another player shows.
    pub(super) fn state(&self) -> (f64, bool, bool, Option<crate::tracker::play::Place>) {
        let shared = lock(&self.shared);
        let place = match &shared.source {
            Source::Tracker(player) => Some(player.place()),
            _ => None,
        };
        (shared.source.time(), shared.paused, shared.source.ended(), place)
    }

    pub(super) fn length(&self) -> Option<f64> {
        self.length
    }

    /// The song of a chip tune being played (from 0).
    pub(super) fn chip_song(&self) -> Option<usize> {
        self.chip.as_ref().map(|c| c.song)
    }

    /// A module played again from an order and row, as it was held or going.
    pub(super) fn seek_place(&mut self, order: usize, row: usize) {
        let mut shared = lock(&self.shared);
        let looping = shared.looping;
        if let Source::Tracker(player) = &mut shared.source {
            let mut fresh = Player::new(player.song.clone(), self.rate);
            fresh.looping = looping;
            fresh.silenced = self.silenced.clone();
            if fresh.seek_place(order, row) {
                **player = fresh;
            }
        }
    }

    /// The last stretch of the sound, for LimAmp's visualiser when it follows this: none for a module (its levels
    /// aren't mixed into one tap).
    pub(super) fn tap_samples(&self) -> Option<(Vec<f32>, u32)> {
        let shared = lock(&self.shared);
        if matches!(shared.source, Source::Tracker(_)) {
            return None;
        }
        Some((shared.tap.latest(1024), self.rate))
    }

    fn open_stream(doc: u64, device: cpal::Device, config: cpal::SupportedStreamConfig, source: Source, rate: u32) -> Result<Music, String> {
        let shared = Arc::new(Mutex::new(Shared { source, paused: false, looping: false, tap: Default::default(), level: Default::default(), tape: Default::default() }));
        let sample_format = config.sample_format();
        let config: cpal::StreamConfig = config.config();
        let stream = match sample_format {
            SampleFormat::F32 => stream::<f32>(&device, &config, shared.clone()),
            SampleFormat::I16 => stream::<i16>(&device, &config, shared.clone()),
            SampleFormat::U16 => stream::<u16>(&device, &config, shared.clone()),
            SampleFormat::I32 => stream::<i32>(&device, &config, shared.clone()),
            other => Err(crate::i18n::tf!("The sound device wants samples as {other}, which Limoniter doesn't make.")),
        }?;
        stream.play().map_err(|e| crate::i18n::tf!("The sound device wouldn't start ({e})."))?;
        Ok(Music { doc, shared, _stream: Some(stream), rate, length: None, song: None, silenced: Vec::new(), dragging: None, chip: None, channel_levels: Vec::new(), whole_levels: Default::default(), right_levels: Default::default(), split: false, columns: crate::text_spectrum::WIDE_BANDS, recent: Default::default(), looks: Default::default(), who: crate::play_link::Who::Tracker, whole: false, file: None })
    }

    /// Goes to a time: a module is played again from the start without a sound up to it.
    pub(super) fn seek(&mut self, seconds: f64) {
        let mut shared = lock(&self.shared);
        let looping = shared.looping;
        match &mut shared.source {
            Source::Tracker(player) => {
                let mut fresh = Player::new(player.song.clone(), self.rate);
                fresh.looping = looping;
                fresh.silenced = self.silenced.clone();
                fresh.seek(seconds);
                **player = fresh;
            }
            Source::Sound(player) => player.seek(seconds),
            Source::Queue(_) | Source::ChipSong(_) => {}
            Source::Chip(player) => player.seek(seconds),
        }
    }

    /// Plays another song of a chip tune, or the same with other options, from its start.
    fn chip_change(&mut self, song: usize, options: chiptune::Options) -> Result<(), String> {
        let Some(ui) = &mut self.chip else { return Ok(()) };
        let mut player = ui.file.player(song, self.rate, options)?;
        let mut shared = lock(&self.shared);
        player.set_looping(shared.looping);
        self.length = player.length();
        shared.source = Source::Chip(Box::new(player));
        shared.paused = false;
        (ui.song, ui.options) = (song, options);
        self.dragging = None;
        Ok(())
    }
}

impl Limoniter {
    /// Stops the music when its file is closed.
    pub(super) fn music_housekeeping(&mut self) {
        if let Some(music) = &self.music
            && music.doc != PREVIEW
            && !self.docs.iter().any(|d| d.id == music.doc)
        {
            self.music = None;
        }
    }

    /// Plays a file at once, with no tab of its own (a track heard before it's chosen). Anything playing stops.
    pub(super) fn preview_sound(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("The file couldn't be read ({e})."))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.music = None;
        self.theme_music.preview = None;
        let mut music = Music::start(PREVIEW, bytes, &name)?;
        music.file = crate::play_link::FileId::now(path);
        self.music = Some(music);
        Ok(())
    }

    /// Whether a preview is still playing.
    pub(super) fn previewing(&self) -> bool {
        self.music.as_ref().is_some_and(|m| m.doc == PREVIEW && m.is_sounding())
    }

    /// Stops a preview, leaving a tab's music alone.
    pub(super) fn stop_preview(&mut self) {
        if self.music.as_ref().is_some_and(|m| m.doc == PREVIEW) {
            self.music = None;
        }
    }

    /// Makes the music give way to a newer sound: a preview stops, a tab's music pauses where it is.
    pub(super) fn silence_music(&mut self) {
        match &self.music {
            Some(m) if m.doc == PREVIEW => self.music = None,
            Some(m) => lock(&m.shared).paused = true,
            None => {}
        }
    }

    /// For a picture: the file in front playing with no speakers, from a time, as it would be a little way in.
    pub(super) fn play_silent_at(&mut self, seconds: f64) {
        let bytes = self.front_bytes();
        let doc = &self.docs[self.active];
        match Music::start_silent(doc.id, bytes, &doc.name()) {
            Ok(mut music) => {
                music.seek(seconds);
                self.music = Some(music);
            }
            Err(why) => self.music_note = Some(why),
        }
    }

    /// For a picture: the display over music in a decade's look ("1970s" to "2020s"), over a made-up piece of music
    /// played with no speakers in a tab of its own. "+scope" has the 1990s look show oscilloscopes; "+dolphin" has the
    /// 2000s look's dolphin leap at once, "+colour3" lights its display in the third colour and "+faceplate" has its
    /// faceplate off, "+name" shows the time and the scrolling name; "+width=360" draws the strip no wider than that; "+nocover" plays the music without its cover. For
    /// the 1970s deck, "+pause", "+wind" and "+rewind" press those keys, and "+counter=98.8" sets the counter to read
    /// that. For the 2020s look, "+pointer=0.3/0.6" holds the
    /// pointer at that place (fractions across and down), "+turn=0.5/0.2" holds the field turned as if mid-drag (yaw
    /// and pitch, in radians), and "+head", "+immersive", "+adaptive", "+aurora", "+calm" and "+energetic" choose its
    /// options.
    pub(super) fn decade_screenshot_step(&mut self, value: &str) {
        let mut parts = value.split('+');
        let Some(decade) = parts.next().and_then(crate::decade_display::Decade::from_id) else { return };
        let extras: Vec<&str> = parts.collect();
        let prefs = &mut self.prefs.theme_music;
        prefs.decade = decade;
        prefs.decade_scope = extras.contains(&"scope");
        // The 1980s look's screen, for pictures of it: green or amber.
        prefs.crt = if extras.contains(&"green") { 1 } else if extras.contains(&"amber") { 2 } else { 0 };
        prefs.car_name |= extras.contains(&"name");
        if let Some(colour) = extras.iter().find_map(|e| e.strip_prefix("colour")).and_then(|n| n.parse::<u8>().ok()) {
            prefs.car_colour = colour.saturating_sub(1).min(crate::decade_display::CAR_COLOURS as u8 - 1);
        }
        let spatial = &mut prefs.spatial;
        spatial.head_tracking |= extras.contains(&"head");
        spatial.immersive |= extras.contains(&"immersive");
        spatial.adaptive |= extras.contains(&"adaptive");
        spatial.aurora |= extras.contains(&"aurora");
        if extras.contains(&"calm") {
            spatial.energy = crate::decade_display::Energy::Calm;
        } else if extras.contains(&"energetic") {
            spatial.energy = crate::decade_display::Energy::Energetic;
        }
        let pair = |name: &str| {
            extras.iter().find_map(|e| e.strip_prefix(name)).and_then(|v| v.split_once('/')).and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))
        };
        let (pointer, turn) = (pair("pointer="), pair("turn="));
        if !self.music.as_ref().is_some_and(|m| m.doc == self.docs[self.active].id) {
            let sound = if extras.contains(&"nocover") {
                crate::decade_display::demo::sound_without_cover()
            } else if extras.contains(&"wind") || extras.contains(&"rewind") {
                // Two minutes, so there's tape to wind through while the picture is taken.
                crate::decade_display::demo::sound_lasting(120.0)
            } else {
                crate::decade_display::demo::sound()
            };
            self.open_bytes_as_new("Decades.wav", sound);
            // From a little way in, where every part is playing (a minute in, for rewinding).
            self.play_silent_at(if extras.contains(&"rewind") { 60.0 } else { 2.0 });
        }
        if let Some(music) = &mut self.music {
            // The 1970s deck: a key pressed, and the counter set to a reading.
            let time = lock(&music.shared).source.time();
            for (word, key) in [("pause", crate::decade_display::deck::Key::Pause), ("wind", crate::decade_display::deck::Key::FFwd), ("rewind", crate::decade_display::deck::Key::Rew)] {
                if extras.contains(&word) {
                    music.press(key, time);
                }
            }
            if let Some(reading) = extras.iter().find_map(|e| e.strip_prefix("counter=")).and_then(|v| v.parse::<f64>().ok()) {
                music.looks.counter_reads(reading, time);
            }
            if extras.contains(&"dolphin") {
                music.looks.leap_now();
            }
            if extras.contains(&"faceplate") {
                music.looks.faceplate_off();
            }
            if let Some((across, down)) = pointer {
                music.looks.pointer_at(across, down);
            }
            if let Some((yaw, pitch)) = turn {
                music.looks.turned(yaw, pitch);
            }
        }
        if let Some(width) = extras.iter().find_map(|e| e.strip_prefix("width=")).and_then(|v| v.parse::<f32>().ok())
            && let Some(ctx) = self.waker.as_ref()
        {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique(STRIP_WIDTH), width));
        }
    }

    /// Starts the file in front playing, paused at a time: for pictures of the player.
    pub(super) fn play_music_at(&mut self, seconds: f64) {
        let doc = &self.docs[self.active];
        let bytes = if doc.hex_mode { doc.hex.read(0, doc.hex.len()) } else { doc.text.encode(&doc.text.format, crate::codec::Lossy::Omit).unwrap_or_default() };
        match Music::start(doc.id, bytes, &doc.name()) {
            Ok(mut music) => {
                music.seek(seconds);
                lock(&music.shared).paused = true;
                self.music = Some(music);
            }
            Err(why) => self.music_note = Some(why),
        }
    }

    /// The bytes of the file in front.
    pub(super) fn front_bytes(&self) -> Vec<u8> {
        let doc = &self.docs[self.active];
        if doc.hex_mode { doc.hex.read(0, doc.hex.len()) } else { doc.text.encode(&doc.text.format, crate::codec::Lossy::Omit).unwrap_or_default() }
    }

    /// Save as audio and Convert to audio (one box for both), and for a module Restore, Edit in the tracker and Save
    /// the samples: what's said when any is done goes where the player's notes go.
    pub(super) fn music_save_buttons(&mut self, ui: &mut Ui, silenced: Vec<bool>) {
        let name = self.docs[self.active].name();
        let doc_id = self.docs[self.active].id;
        let chip_choice = self.music.as_ref().filter(|m| m.doc == doc_id).and_then(|m| m.chip.as_ref().map(|c| (c.song, c.options)));
        if ui.button(crate::i18n::tr("Save as audio…")).on_hover_text(crate::i18n::tr("Save it as a WAV, AIFF, FLAC, MP3, Ogg Vorbis, 8SVX or other sound file, with a choice of old machines' rates and bits")).clicked() {
            self.open_audio_out(false, silenced.clone(), chip_choice);
        }
        if ui.button(crate::i18n::tr("Convert to audio…")).on_hover_text(crate::i18n::tr("The same choices, but the sound opens as a new tab instead of being saved")).clicked() {
            self.open_audio_out(true, silenced, chip_choice);
        }
        let doc = &self.docs[self.active];
        let version = doc.text.version();
        let module = match self.music_is_module {
            Some((id, v, module)) if id == doc.id && v == version => module,
            _ => {
                let module = crate::music_export::is_module(&self.front_bytes(), &name);
                self.music_is_module = Some((self.docs[self.active].id, version, module));
                module
            }
        };
        if module && ui.button(crate::i18n::tr("Restore its samples…")).on_hover_text(crate::i18n::tr("Restore the module's 8-bit samples to 16 bits, listen to them before and after, and save them")).clicked() {
            let bytes = self.front_bytes();
            if crate::protracker::read(&bytes, &name).is_ok() {
                self.open_restore_samples(Some((name.clone(), bytes)));
            } else {
                self.music_note = Some(crate::i18n::tr("Only ProTracker modules, with 8-bit samples, can be restored.").into());
            }
        }
        if module && ui.button(crate::i18n::tr("Edit in the tracker")).on_hover_text(crate::i18n::tr("Open it in Limoniter's tracker to change it and save it")).clicked() {
            self.pending_command = Some(super::Command::Tracker(super::tracker_host::TrackerCmd::EditThis));
        }
        let sound_file = !module && chip_choice.is_none() && std::path::Path::new(&name).extension().is_some_and(|e| crate::sound::ENDINGS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()));
        if sound_file && ui.button(crate::i18n::tr("Edit in the sound editor")).on_hover_text(crate::i18n::tr("Open it in Limoniter's sound editor to cut, change, convert and save it")).clicked() {
            self.pending_command = Some(super::Command::Sound(super::sound_edit_host::SoundCmd::OpenThis));
        }
        if module
            && ui.button(crate::i18n::tr("Save the samples…")).on_hover_text(crate::i18n::tr("Save each of the module's samples as an IFF 8SVX sound, with its loop, in a folder")).clicked()
            && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Where to put the samples")).pick_folder()
        {
            self.music_note = Some(match crate::music_export::samples(&self.front_bytes(), &name) {
                Ok(files) => {
                    let mut failed = None;
                    for (file, bytes) in &files {
                        if let Err(e) = std::fs::write(folder.join(file), bytes) {
                            failed = Some(crate::i18n::tf!("Couldn't save {file}: {e}"));
                            break;
                        }
                    }
                    failed.unwrap_or_else(|| if files.len() == 1 { crate::i18n::tf!("Saved 1 sample in {}.", folder.display()) } else { crate::i18n::tf!("Saved {} samples in {}.", files.len(), folder.display()) })
                }
                Err(why) => why,
            });
        }
    }

    /// The player above a module's or sound file's preview.
    pub(super) fn music_bar(&mut self, ui: &mut Ui) {
        // The file is playing in another player (LimAmp, the tracker): this is a view of that one playback.
        if let Some(p) = self.link_for_doc(self.active, crate::play_link::Who::Preview) {
            self.linked_music_bar(ui, &p);
            return;
        }
        let file_id = self.doc_file_id(self.active);
        let doc = &self.docs[self.active];
        let (id, name) = (doc.id, doc.name());
        let ours = self.music.as_ref().is_some_and(|m| m.doc == id);
        if !ours {
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("\u{25B6} Play")).on_hover_text(crate::i18n::tr("Play it through the computer's speakers")).clicked() {
                    let bytes = self.front_bytes();
                    match Music::start(id, bytes, &name) {
                        Ok(mut music) => {
                            music.file = file_id;
                            self.music = Some(music);
                            self.music_note = None;
                        }
                        Err(why) => self.music_note = Some(why),
                    }
                }
                self.midi_options_button(ui);
                self.tape_read_button(ui);
                self.music_save_buttons(ui, Vec::new());
                if let Some(note) = &self.music_note {
                    ui.label(RichText::new(note).color(theme::text_faint()));
                } else if self.music.is_some() {
                    ui.label(RichText::new(crate::i18n::tr("Another file is playing; this stops it.")).color(theme::text_faint()));
                }
            });
            ui.add_space(4.0);
            return;
        }
        let Some(music) = &mut self.music else { return };
        // Music that can't be read while the tape winds goes to where it wound to now.
        let parked = lock(&music.shared).tape.parked.take();
        if let Some(at) = parked {
            music.seek(at);
        }
        let (paused, looping, time, ended, winding) = {
            let mut shared = lock(&music.shared);
            reconcile_keys(&mut shared);
            let winding = shared.tape.cue.as_ref().map(|c| c.position);
            (shared.paused, shared.looping, winding.unwrap_or_else(|| shared.source.time()), shared.source.ended() && winding.is_none(), winding.is_some())
        };
        let mut stop = false;
        let mut enhancements_changed = false;
        let mut settings_changed = false;
        let is_module = matches!(lock(&music.shared).source, Source::Tracker(_));
        ui.horizontal(|ui| {
            let (label, hint) = if paused || ended { ("\u{25B6} Play", "Carry on playing") } else { ("\u{23F8} Pause", "Pause, to carry on from here") };
            if ui.button(crate::i18n::tr(label)).on_hover_text(crate::i18n::tr(hint)).clicked() {
                if ended {
                    music.seek(0.0);
                }
                let mut shared = lock(&music.shared);
                shared.paused = !(paused || ended);
            }
            if ui.button(crate::i18n::tr("\u{25A0} Stop")).on_hover_text(crate::i18n::tr("Stop playing")).clicked() {
                stop = true;
            }
            let mut looped = looping;
            if ui.checkbox(&mut looped, crate::i18n::tr("Loop")).on_hover_text(crate::i18n::tr("Start again from where the song loops back to, or from the start, when it ends")).changed() {
                music.set_looping(looped);
            }
            {
                let volume = &mut self.prefs.theme_music.preview_volume;
                let modules = &mut self.prefs.theme_music.modules;
                let shared = &music.shared;
                crate::fit::menu_button_kept_open(ui, crate::i18n::tr("Sound"), |ui| {
                    // The preview's volume (the 2000s look's knob turns it too), and muting it.
                    settings_changed |= ui.add(egui::Slider::new(volume, 0..=100).suffix("%").text(crate::i18n::tr("Volume"))).changed();
                    let mut muted = lock(shared).level.muted;
                    if ui.checkbox(&mut muted, crate::i18n::tr("Mute")).changed() {
                        lock(shared).level.muted = muted;
                    }
                    if !is_module {
                        return;
                    }
                    ui.separator();
                    for (on, label) in [(&mut modules.smooth, "Smoother samples"), (&mut modules.narrow, "Stereo brought in"), (&mut modules.soften, "Soften 8-bit hiss"), (&mut modules.room, "A small room")] {
                        enhancements_changed |= ui.checkbox(on, crate::i18n::tr(label)).changed();
                    }
                    ui.separator();
                    let all = modules.any();
                    if ui.button(crate::i18n::tr(if all { "As the tracker played it" } else { "All four on" })).on_hover_text(crate::i18n::tr("The same choices are used by Audioscapes, and are in Settings, Sound")).clicked() {
                        *modules = if all { crate::tracker::enhance::Options::NONE } else { crate::tracker::enhance::Options::ALL };
                        enhancements_changed = true;
                    }
                }).response.on_hover_text(if is_module { crate::i18n::tr("The volume, and how the module is played: as the original hardware did, or smoother and easier on headphones") } else { crate::i18n::tr("The volume") });
            }
            // The Decade slider in plain view, for any sound with the display over it.
            if !is_module {
                ui.separator();
                ui.label(crate::i18n::tr("Decade")).on_hover_text(crate::i18n::tr("How the display over the music looks: the 1980s is the text spectrum"));
                settings_changed |= crate::decade_display::slider(ui, &mut self.prefs.theme_music.decade).changed();
            }
            let shown = music.dragging.unwrap_or(time);
            let total = music.length.map_or_else(|| "?".to_string(), clock);
            ui.label(RichText::new(crate::i18n::tf!("{} / {total}", clock(shown))).monospace());
        });
        if enhancements_changed {
            crate::tracker::enhance::choose(self.prefs.theme_music.modules);
        }
        if enhancements_changed || settings_changed {
            self.save_settings_if_changed();
        }
        let prefs = self.prefs.theme_music;
        let decade = prefs.decade;
        choose_preview_volume(prefs.preview_volume);
        let Some(music) = &mut self.music else { return };
        let muted = {
            let mut shared = lock(&music.shared);
            shared.level.gain = crate::decade_display::gain(prefs.preview_volume, false);
            shared.level.muted
        };
        // While the tape winds, the looks are shown the cue and review sound, as heard.
        let moving = (!paused && !ended) || winding;
        let (keys, clunking) = {
            let shared = lock(&music.shared);
            (shared.tape.keys, shared.tape.effects.busy())
        };
        let controls = crate::decade_display::Controls { time, length: music.length, paused: paused || ended, looping, volume: prefs.preview_volume, muted, scope: prefs.decade_scope, car_colour: prefs.car_colour, spatial: prefs.spatial, keys, car_name: prefs.car_name, remaining: prefs.decade_remaining };
        // With no speakers (a picture), the window mixes a frame's worth of sound itself.
        if music._stream.is_none() && (moving || clunking) {
            let mut scratch = vec![0.0; (music.rate as usize / 30) * 2];
            fill(&mut lock(&music.shared), &mut scratch, music.rate);
        }
        music.update_spectra(moving, decade, &controls);
        let silenced = music.silenced.clone();
        ui.horizontal(|ui| {
            self.midi_options_button(ui);
            self.tape_read_button(ui);
            self.music_save_buttons(ui, silenced);
            if let Some(note) = &self.music_note {
                ui.label(RichText::new(note).color(theme::text_faint()));
            }
        });
        // Chip music: what the file says, the song to play, and a SID's chip and speed.
        let mut pick_lengths = false;
        let mut chip_note = None;
        if let Some(music) = &mut self.music
            && let Some((song, options, file)) = music.chip.as_ref().map(|c| (c.song, c.options, c.file.clone()))
        {
            let info = &file.info;
            let mut line = vec![info.format.clone()];
            line.extend([info.title.clone(), info.author.clone()].into_iter().filter(|s| !s.is_empty()));
            ui.label(RichText::new(line.join(" \u{B7} ")).color(theme::text_dim()));
            let rows: Vec<String> = info.rows.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}: {v}")).collect();
            if !rows.is_empty() {
                ui.label(RichText::new(rows.join(" \u{B7} ")).color(theme::text_faint()).size(12.5));
            }
            for note in &info.notes {
                ui.label(RichText::new(note).color(theme::text_faint()).size(12.5));
            }
            let mut picked = None;
            ui.horizontal_wrapped(|ui| {
                let label = |i: usize| {
                    let s = &info.songs[i];
                    format!("{} {}{}", i + 1, s.name, s.seconds.map(|t| format!("  ({})", clock(t))).unwrap_or_default())
                };
                if info.songs.len() > 1 {
                    egui::ComboBox::from_id_salt("chip-song").width(260.0).selected_text(label(song.min(info.songs.len() - 1))).show_ui(ui, |ui| {
                        for i in 0..info.songs.len() {
                            if ui.selectable_label(i == song, label(i)).clicked() {
                                picked = Some((i, options));
                            }
                        }
                    });
                }
                if info.is_sid {
                    let model = match options.sid_8580 {
                        None => crate::i18n::tr("Chip: as the file says"),
                        Some(false) => "6581",
                        Some(true) => "8580",
                    };
                    egui::ComboBox::from_id_salt("chip-model").selected_text(model).show_ui(ui, |ui| {
                        for (value, name) in [(None, crate::i18n::tr("As the file says")), (Some(false), "6581"), (Some(true), "8580")] {
                            if ui.selectable_label(options.sid_8580 == value, name).clicked() {
                                picked = Some((song, chiptune::Options { sid_8580: value, ..options }));
                            }
                        }
                    });
                    let speed = match options.ntsc {
                        None => crate::i18n::tr("Speed: as the file says"),
                        Some(false) => crate::i18n::tr("PAL, 50 Hz"),
                        Some(true) => crate::i18n::tr("NTSC, 60 Hz"),
                    };
                    egui::ComboBox::from_id_salt("chip-speed").selected_text(speed).show_ui(ui, |ui| {
                        for (value, name) in [(None, crate::i18n::tr("As the file says")), (Some(false), crate::i18n::tr("PAL, 50 Hz")), (Some(true), crate::i18n::tr("NTSC, 60 Hz"))] {
                            if ui.selectable_label(options.ntsc == value, name).clicked() {
                                picked = Some((song, chiptune::Options { ntsc: value, ..options }));
                            }
                        }
                    });
                    if ui.button(crate::i18n::tr("Song lengths\u{2026}")).on_hover_text(crate::i18n::tr("Choose the HVSC Songlengths.md5 file, so each song plays for the time it has there (3 minutes, then a fade, otherwise)")).clicked() {
                        pick_lengths = true;
                    }
                }
            });
            if let Some((s, o)) = picked
                && let Err(why) = music.chip_change(s, o)
            {
                chip_note = Some(why);
            }
        }
        if pick_lengths
            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Songlengths.md5")).add_filter(crate::i18n::tr("Song lengths"), &["md5", "txt"]).pick_file()
        {
            match chiptune::songlengths::choose(Some(&path)) {
                Ok(n) => {
                    if let Some(kept) = chiptune::songlengths_kept() {
                        chiptune::songlengths::keep(&kept, Some(&path));
                    }
                    let (bytes, name) = (self.front_bytes(), self.docs[self.active].name());
                    if let Some(music) = &mut self.music
                        && let Some(ui) = &mut music.chip
                        && let Ok(file) = chiptune::open(&bytes, &name)
                    {
                        let (song, options) = (ui.song, ui.options);
                        ui.file = Arc::new(file);
                        chip_note = Some(match music.chip_change(song, options) {
                            Ok(()) => crate::i18n::tf!("Song lengths read for {n} tunes."),
                            Err(why) => why,
                        });
                    }
                }
                Err(why) => chip_note = Some(why),
            }
        }
        if chip_note.is_some() {
            self.music_note = chip_note;
        }
        let Some(music) = &mut self.music else { return };
        if let Some(length) = music.length.filter(|l| *l > 0.0) {
            let mut at = music.dragging.unwrap_or(time).min(length);
            let width = ui.available_width();
            ui.spacing_mut().slider_width = (width - 16.0).max(80.0);
            let response = ui.add(egui::Slider::new(&mut at, 0.0..=length).show_value(false));
            if response.dragged() || response.changed() {
                music.dragging = Some(at);
            }
            if response.drag_stopped() || (response.changed() && !response.dragged()) {
                music.dragging = None;
                music.seek(at);
            }
        }
        let mut actions = Vec::new();
        let mut eighties: Option<Eighties> = None;
        if let Some(song) = music.song.clone() {
            let place = match &lock(&music.shared).source {
                Source::Tracker(player) => player.place(),
                Source::Sound(_) | Source::Queue(_) | Source::ChipSong(_) | Source::Chip(_) => Default::default(),
            };
            let lines: Vec<([String; crate::text_spectrum::ROWS], bool)> = music.channel_levels.iter().map(|l| (crate::text_spectrum::rows(&l.levels, &l.peaks), l.is_still())).collect();
            pattern_view(ui, &song, place, &mut music.silenced, &music.shared, &lines);
        } else {
            let font = egui::FontId::monospace(12.0);
            // As wide as the position bar above it, in characters: the bands are worked out for that width whichever
            // decade it's drawn as, so every look is drawn from the same sound.
            let char_width = ui.ctx().fonts_mut(|f| f.glyph_width(&font, '#')).max(1.0);
            // (A picture can ask for a narrower strip, to show a look as it is in a narrow preview.)
            let narrowest = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::unique(STRIP_WIDTH)));
            let width = (ui.available_width() - 16.0).max(80.0).min(narrowest.unwrap_or(f32::MAX));
            music.columns = (width / char_width).floor() as usize;
            if decade == crate::decade_display::Decade::Eighties {
                let (rows, still) = if music.split {
                    (crate::text_spectrum::stereo_rows(&music.whole_levels, &music.right_levels), music.whole_levels.is_still() && music.right_levels.is_still())
                } else {
                    (crate::text_spectrum::rows(&music.whole_levels.levels, &music.whole_levels.peaks), music.whole_levels.is_still())
                };
                let hover = if music.split { crate::i18n::tr("The sound's spectrum: the left channel, then the right") } else { crate::i18n::tr("The sound's spectrum") };
                let crt = self.prefs.theme_music.crt;
                // A green or amber screen is a monochrome one: black glass, the phosphor's own colour, and the orange
                // and red bands in darker shades of it.
                let phosphor = |row: usize, still: bool| -> egui::Color32 {
                    let shades = match crt {
                        1 => [egui::Color32::from_rgb(0x1f, 0x8a, 0x34), egui::Color32::from_rgb(0x2c, 0xba, 0x48), egui::Color32::from_rgb(0x46, 0xff, 0x6a)],
                        _ => [egui::Color32::from_rgb(0x8f, 0x5c, 0x00), egui::Color32::from_rgb(0xc4, 0x80, 0x00), egui::Color32::from_rgb(0xff, 0xb3, 0x1a)],
                    };
                    if still {
                        return shades[0];
                    }
                    // ROW_COLOURS from the top: red, orange, green, green.
                    match crate::text_spectrum::ROW_COLOURS[row] {
                        0 => shades[0],
                        1 => shades[1],
                        _ => shades[2],
                    }
                };
                // Every screen is the same black glass, so changing it doesn't move anything: the colour one keeps
                // the bands' own colours (a quiet grey at silence) and white links.
                let text_colour = |row: usize, still: bool| if crt == 0 { if still { egui::Color32::from_gray(0x5a) } else { [egui::Color32::from_rgb(0xff, 0x45, 0x3a), egui::Color32::from_rgb(0xff, 0xa2, 0x1f), egui::Color32::from_rgb(0x45, 0xe0, 0x5f)][(crate::text_spectrum::ROW_COLOURS[row] as usize).min(2)] } } else { phosphor(row, still) };
                let link_colour = if crt == 0 { egui::Color32::from_gray(0xf2) } else { phosphor(3, false) };
                let glass = egui::Color32::from_rgb(0x06, 0x08, 0x06);
                egui::Frame::new().fill(glass).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (row, text) in rows.into_iter().enumerate() {
                        ui.label(RichText::new(text).font(font.clone()).color(text_colour(row, still))).on_hover_text(hover);
                    }
                    // Text-mode links under the bands, as a 1980s screen's menu line was.
                    ui.add_space(4.0);
                    // Stopped is paused back at the start (what STOP does), or the end reached; paused is held
                    // anywhere else, where PAUSE carries on from.
                    let stopped = ended || (paused && time < 0.05);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let link = |ui: &mut Ui, word: &str, lit: bool, tip: &str| -> bool {
                            let label = format!("[ {word} ]");
                            // Lit (inverse video) while it's the state it names, as PAUSE is while paused.
                            let text = if lit { RichText::new(label).font(font.clone()).color(egui::Color32::BLACK).background_color(link_colour) } else { RichText::new(label).font(font.clone()).color(link_colour) };
                            ui.add(egui::Label::new(text).selectable(false).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::tr(tip)).clicked()
                        };
                        if link(ui, "RESTART", false, "Play from the start") {
                            eighties = Some(Eighties::Restart);
                        }
                        if !stopped {
                            if link(ui, "STOP", false, "Stop, back at the start") {
                                eighties = Some(Eighties::Stop);
                            }
                        } else if link(ui, "PLAY", false, "Play from the start") {
                            eighties = Some(Eighties::Play);
                        }
                        // Stopped, there's nothing to pause.
                        if link(ui, "PAUSE", paused && !stopped, "Pause where it is, and again to carry on from there") && !stopped {
                            eighties = Some(Eighties::Pause);
                        }
                        let screen = ["COLOUR CRT", "GREEN CRT", "AMBER CRT"][crt.min(2) as usize];
                        if link(ui, screen, false, "The screen: colour, green or amber") {
                            eighties = Some(Eighties::Screen);
                        }
                    });
                });
            } else {
                // The same strip the text's four rows take.
                // (The 1970s look's whole deck makes it taller, when there's room.)
                let usual = (ui.ctx().fonts_mut(|f| f.row_height(&font)) * crate::text_spectrum::ROWS as f32).max(56.0);
                let height = crate::decade_display::strip_height(decade, width, usual, ui.available_height());
                let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(DECADE_STRIP), rect));
                let inputs = decade_inputs(&music.whole_levels, &music.right_levels, music.split, &music.recent, music.rate, moving);
                let shown = music.looks.show(ui, rect, decade, &inputs, &controls);
                // The strip's own tooltip, unless the pointer is on one of the look's controls, which have their own.
                if !shown.over_control {
                    response.on_hover_text(decade.hover(prefs.decade_scope));
                }
                actions = shown.actions;
            }
        }
        if moving || clunking || !(music.whole_levels.is_still() && music.channel_levels.iter().all(|l| l.is_still())) || (music.song.is_none() && music.looks.settling(decade)) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
        // The 1980s look's links.
        if let Some(asked) = eighties {
            match asked {
                Eighties::Screen => {
                    self.prefs.theme_music.crt = (self.prefs.theme_music.crt + 1) % 3;
                    self.save_settings_if_changed();
                }
                asked => {
                    if let Some(music) = self.music.as_mut() {
                        if matches!(asked, Eighties::Restart | Eighties::Stop) || (asked == Eighties::Play && ended) {
                            music.seek(0.0);
                        }
                        let mut shared = lock(&music.shared);
                        shared.paused = match asked {
                            Eighties::Stop => true,
                            Eighties::Pause => !shared.paused,
                            _ => false,
                        };
                    }
                }
            }
        }
        if stop {
            self.music = None;
        }
        self.decade_actions(actions, &controls);
        ui.add_space(4.0);
    }

    /// Does what the display's controls asked: the 1990s look's scope, the 2010s look's seeking, playing and
    /// repeating, and the 2000s look's volume, muting and colour.
    fn decade_actions(&mut self, actions: Vec<crate::decade_display::Action>, controls: &crate::decade_display::Controls) {
        use crate::decade_display::Action;
        let mut changed = false;
        for action in actions {
            let music = self.music.as_mut();
            match action {
                Action::Scope => {
                    self.prefs.theme_music.decade_scope = !self.prefs.theme_music.decade_scope;
                    changed = true;
                }
                Action::Spatial(options) => {
                    self.prefs.theme_music.spatial = options;
                    changed = true;
                }
                Action::CarColour(colour) => {
                    self.prefs.theme_music.car_colour = colour.min(crate::decade_display::CAR_COLOURS as u8 - 1);
                    changed = true;
                }
                Action::Volume(volume) => {
                    let steps = (i32::from(volume) - i32::from(self.prefs.theme_music.preview_volume)).unsigned_abs().div_ceil(u32::from(crate::decade_display::VOLUME_STEP));
                    self.prefs.theme_music.preview_volume = volume;
                    if let Some(music) = music {
                        let mut shared = lock(&music.shared);
                        shared.level.gain = crate::decade_display::gain(volume, false);
                        shared.level.muted = false;
                        shared.level.clicks += steps.max(1);
                    }
                    changed = true;
                }
                Action::Mute => {
                    if let Some(music) = music {
                        let mut shared = lock(&music.shared);
                        shared.level.muted = !shared.level.muted;
                        shared.level.clicks += 1;
                    }
                }
                Action::Seek(seconds) => {
                    if let Some(music) = music {
                        music.seek(seconds);
                    }
                }
                Action::Tape(key) => {
                    if let Some(music) = music {
                        music.press(key, controls.time);
                    }
                }
                Action::Remaining => {
                    self.prefs.theme_music.decade_remaining = !self.prefs.theme_music.decade_remaining;
                    changed = true;
                }
                Action::Transport(button) => {
                    if let Some(music) = music {
                        music.transport(button);
                    }
                }
                Action::CarName => {
                    self.prefs.theme_music.car_name = !self.prefs.theme_music.car_name;
                    changed = true;
                }
                Action::PlayPause => {
                    if let Some(music) = music {
                        let ended = lock(&music.shared).source.ended();
                        if ended {
                            music.seek(0.0);
                        }
                        lock(&music.shared).paused = !controls.paused;
                    }
                }
                Action::Loop => {
                    if let Some(music) = music {
                        music.set_looping(!controls.looping);
                    }
                }
            }
        }
        if changed {
            self.save_settings_if_changed();
        }
    }
}

impl Music {
    /// Works the text spectrum's levels from the latest sound: for a module each channel's own, for other music the
    /// whole mix. With nothing playing they fall.
    fn update_spectra(&mut self, moving: bool, decade: crate::decade_display::Decade, controls: &crate::decade_display::Controls) {
        use crate::text_spectrum::{CHANNEL_BANDS, bands, is_mono, widths};
        let rate = self.rate;
        let (wide_bands, side_bands) = widths(self.columns);
        let loud = |samples: &[f32]| samples.iter().any(|s| s.abs() > 1e-4);
        if let Some(song) = &self.song {
            let taps: Vec<Vec<f32>> = match &lock(&self.shared).source {
                Source::Tracker(player) if moving => (0..song.channels).map(|c| player.channel_tap(c)).collect(),
                _ => Vec::new(),
            };
            self.channel_levels.resize_with(song.channels, Default::default);
            for (c, levels) in self.channel_levels.iter_mut().enumerate() {
                match taps.get(c).filter(|t| loud(t)) {
                    Some(tap) => levels.update(&bands(tap, rate, CHANNEL_BANDS), CHANNEL_BANDS),
                    None => levels.update(&[], CHANNEL_BANDS),
                }
            }
        } else {
            // The looks other than text are given more of the latest sound than the FFT's 1024 samples (the waveform
            // and the meters look further back); the FFT takes the last of it, as before.
            let (all_left, all_right) = if moving { lock(&self.shared).tap.latest_stereo(crate::limamp_vis::TAP_FRAMES) } else { Default::default() };
            let (left, right) = (&all_left[all_left.len().saturating_sub(1024)..], &all_right[all_right.len().saturating_sub(1024)..]);
            if loud(left) || loud(right) {
                self.split = !is_mono(left, right);
            }
            if self.split {
                let (l, r) = if loud(left) || loud(right) { (bands(left, rate, side_bands), bands(right, rate, side_bands)) } else { (Vec::new(), Vec::new()) };
                self.whole_levels.update(&l, side_bands);
                self.right_levels.update(&r, side_bands);
            } else {
                let mixed: Vec<f32> = left.iter().zip(right).map(|(l, r)| (l + r) * 0.5).collect();
                let now = if loud(&mixed) { bands(&mixed, rate, wide_bands) } else { Vec::new() };
                self.whole_levels.update(&now, wide_bands);
                self.right_levels.update(&[], side_bands);
            }
            self.recent = [all_left, all_right];
            let dt = self.looks.tick(self._stream.is_none());
            let inputs = decade_inputs(&self.whole_levels, &self.right_levels, self.split, &self.recent, self.rate, moving);
            self.looks.advance(decade, &inputs, controls, dt);
        }
    }

    /// A key of the 1970s deck pressed: its clunk (and a lighter one for any key it lets up), then what it does to
    /// the player: playing, pausing, stopping, or the tape winding either way.
    pub(super) fn press(&mut self, key: crate::decade_display::deck::Key, time: f64) {
        use crate::decade_display::deck::Key;
        use crate::tape_cue::{Clunk, Cue, clunk};
        let at_end = {
            let shared = lock(&self.shared);
            shared.tape.cue.is_none() && shared.source.ended()
        };
        let time = if key == Key::Play && at_end {
            // At the end of the tape, PLAY starts again from the beginning, as the Play button does.
            self.seek(0.0);
            0.0
        } else {
            time
        };
        let rate = self.rate;
        let length = self.length.unwrap_or(time + 3600.0);
        let mut shared = lock(&self.shared);
        reconcile_keys(&mut shared);
        let tape = &mut shared.tape;
        let before = tape.keys;
        let after = before.press(key);
        let variant = tape.effects.next;
        tape.effects.next = tape.effects.next.wrapping_add(1);
        tape.effects.play(clunk(Clunk::Engage, variant, rate), 0);
        if key == Key::Stop || before.released_by(after) {
            tape.effects.play(clunk(Clunk::Release, variant, rate), (rate as f32 * 0.09) as usize);
        }
        match (before.wind, after.wind) {
            (0, 0) => {}
            (_, 0) => {
                if let Some(cue) = &mut tape.cue {
                    cue.release();
                }
            }
            (_, way) => match &mut tape.cue {
                Some(cue) => cue.engage(way),
                None => {
                    tape.seed = tape.seed.wrapping_add(0x9E37_79B9);
                    tape.cue = Some(Cue::new(way, time, length, rate, tape.seed));
                }
            },
        }
        tape.keys = after;
        shared.paused = !after.playing();
    }

    /// One of the 1990s look's LimAmp buttons: previous goes back to the start (playing on if it was), play plays
    /// (from the start if it had ended), pause holds it or lets it carry on, stop stops at the start, and next goes to
    /// the end (round to the start again, playing, if it loops).
    pub(super) fn transport(&mut self, button: crate::decade_display::chunky::Button) {
        use crate::decade_display::chunky::Button;
        let (paused, ended, looping) = {
            let shared = lock(&self.shared);
            (shared.paused, shared.source.ended(), shared.looping)
        };
        match button {
            Button::Previous => self.seek(0.0),
            Button::Play => {
                if ended {
                    self.seek(0.0);
                }
                lock(&self.shared).paused = false;
            }
            Button::Pause => {
                if !ended {
                    lock(&self.shared).paused = !paused;
                }
            }
            Button::Stop => {
                lock(&self.shared).paused = true;
                self.seek(0.0);
            }
            Button::Next => {
                let Some(length) = self.length else { return };
                if looping {
                    self.seek(0.0);
                    lock(&self.shared).paused = false;
                } else {
                    self.seek(length);
                }
            }
        }
    }

    /// Starts again at the end, or doesn't.
    fn set_looping(&mut self, on: bool) {
        let mut shared = lock(&self.shared);
        shared.looping = on;
        match &mut shared.source {
            Source::Tracker(player) => player.looping = on,
            Source::ChipSong(player) => player.looping = on,
            Source::Chip(player) => player.set_looping(on),
            Source::Sound(_) | Source::Queue(_) => {}
        }
    }
}

/// What the Decade slider's looks are given: each channel's bands (the whole sound's for both, when it's mono), the
/// latest sound, and whether it's playing. (Made from the player's fields, so its looks can be borrowed beside it.)
fn decade_inputs<'a>(whole: &'a crate::text_spectrum::Smoothed, right: &'a crate::text_spectrum::Smoothed, split: bool, recent: &'a [Vec<f32>; 2], rate: u32, moving: bool) -> crate::decade_display::Inputs<'a> {
    crate::decade_display::Inputs { bands: [whole, if split { right } else { whole }], samples: [&recent[0], &recent[1]], rate, playing: moving }
}

/// Keeps the deck's keys in step with the player, whatever moved it (the control row's buttons, another player, the
/// end of the music, the tape winding to its end): playing has PLAY down and PAUSE up; paused with PLAY down shows
/// PAUSE latched; the end lets PLAY up; the winding keys are down while the tape winds; and Play from the control
/// row while it winds stops the winding.
fn reconcile_keys(shared: &mut Shared) {
    let engaged = shared.tape.cue.as_ref().filter(|c| c.engaged).map(|c| c.direction);
    if !shared.paused && engaged.is_some() {
        if let Some(cue) = &mut shared.tape.cue {
            cue.release();
        }
        shared.tape.keys = crate::decade_display::deck::Keys { play: true, held: false, wind: 0 };
        return;
    }
    let keys = &mut shared.tape.keys;
    keys.wind = engaged.unwrap_or(0);
    let winding = shared.tape.cue.is_some();
    if !shared.paused && !winding {
        keys.play = true;
        keys.held = false;
    } else if shared.paused && keys.playing() && !winding {
        keys.held = true;
    }
    if shared.source.ended() && !winding {
        keys.play = false;
        keys.held = false;
    }
}

/// How wide a picture has asked the strip to be at most (`+width=` on the `decade:` step).
const STRIP_WIDTH: &str = "decade-strip-narrowest";

/// Where the Decade look's strip was last drawn, for the tests to click on.
pub(super) const DECADE_STRIP: &str = "test-decade-strip";

/// The rows around the one playing, with the channels' numbers to switch them off and on.
fn pattern_view(ui: &mut Ui, song: &Song, place: crate::tracker::play::Place, silenced: &mut [bool], shared: &Mutex<Shared>, spectra: &[([String; crate::text_spectrum::ROWS], bool)]) {
    let Some(pattern) = song.pattern(place.pattern) else { return };
    let playing = song.orders.iter().filter(|&&p| p < 254).count();
    ui.label(RichText::new(crate::i18n::tf!("Position {} of {playing} \u{B7} pattern {} \u{B7} row {}", place.position + 1, place.pattern, place.row)).color(theme::text_dim()).size(12.5));
    const AROUND: usize = 6;
    let font = egui::FontId::monospace(12.0);
    egui::ScrollArea::horizontal().id_salt("music-pattern").show(ui, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            // Each channel's number sits over its column: the cells are all the same number of characters.
            let char_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
            let cell = song.cell_text(&Default::default()).chars().count() + 1;
            let line_height = ui.text_style_height(&egui::TextStyle::Monospace);
            let height = line_height + 2.0;
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.add_space(char_width * 3.0);
                for (c, off) in silenced.iter_mut().enumerate() {
                    let label = format!("{:^width$}", c + 1, width = cell - 1);
                    let text = if *off { RichText::new(label).font(font.clone()).color(theme::text_faint()).strikethrough() } else { RichText::new(label).font(font.clone()).color(theme::text_dim()) };
                    let button = Button::new(text).frame(false);
                    if ui.add_sized([char_width * cell as f32, height], button).on_hover_text(if *off { crate::i18n::tr("Switch this channel back on") } else { crate::i18n::tr("Switch this channel off") }).clicked() {
                        *off = !*off;
                        changed = true;
                    }
                }
            });
            // Under each number, its channel's sound as four rows of eight characters, faint when it's switched off or silent.
            if !spectra.is_empty() {
                for row in 0..crate::text_spectrum::ROWS {
                    ui.horizontal(|ui| {
                        ui.add_space(char_width * 3.0);
                        for (c, (rows, still)) in spectra.iter().enumerate() {
                            let flat = silenced.get(c).copied().unwrap_or(false) || *still;
                            let color = if flat { theme::text_faint() } else { theme::tag_colour(crate::text_spectrum::ROW_COLOURS[row]) };
                            let label = format!("{:^width$}", rows[row], width = cell - 1);
                            ui.add_sized([char_width * cell as f32, line_height], egui::Label::new(RichText::new(label).font(font.clone()).color(color)));
                        }
                    });
                }
            }
            if changed && let Source::Tracker(player) = &mut lock(shared).source {
                player.silenced = silenced.to_vec();
            }
            // Always as many lines: past the pattern's start or end, empty rows with no number, so the playing row
            // stays where it is and nothing below the view moves as the pattern nears its end.
            let empty = vec![song.cell_text(&Default::default()); song.channels].join(" ");
            for offset in 0..=2 * AROUND {
                let Some(row) = (place.row + offset).checked_sub(AROUND).filter(|&r| r < pattern.rows) else {
                    ui.add(egui::Label::new(RichText::new(format!("   {empty}")).font(font.clone()).color(theme::text_faint())).extend());
                    continue;
                };
                let cells: Vec<String> = (0..song.channels).map(|c| song.cell_text(&song.cell(pattern, row, c))).collect();
                let line = format!("{row:02X} {}", cells.join(" "));
                let text = RichText::new(line).font(font.clone());
                let text = if row == place.row { text.background_color(theme::selection()).color(theme::text()) } else { text.color(theme::text_dim()) };
                ui.add(egui::Label::new(text).extend());
            }
        });
    });
    ui.add_space(4.0);
}

#[cfg(test)]
#[path = "music_host_tests.rs"]
mod tests;

/// What the 1980s look's text links ask for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Eighties {
    Restart,
    Stop,
    Play,
    Pause,
    Screen,
}

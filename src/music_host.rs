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
    /// Whether the text spectrum is shown, so the sound for it is kept.
    spectrum_on: bool,
    /// The last of the mixed sound, for the text spectrum over music that isn't a module.
    tap: crate::limamp_vis::Tap,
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

/// Mixes the next sound into `scratch` (stereo, interleaved), and keeps what the text spectrum looks at.
fn fill(shared: &mut Shared, scratch: &mut [f32]) {
    let wanted = shared.spectrum_on;
    if let Source::Tracker(player) = &mut shared.source {
        player.tapping = wanted;
    }
    if shared.paused {
        scratch.fill(0.0);
    } else {
        shared.source.render(scratch);
        if wanted && !matches!(shared.source, Source::Tracker(_)) {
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
}

fn stream<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Shared>>) -> Result<cpal::Stream, String> {
    let channels = usize::from(config.channels).max(1);
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _| {
                let frames = data.len() / channels;
                scratch.resize(frames * 2, 0.0);
                fill(&mut lock(&shared), &mut scratch);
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
        let (source, length, song) = if let Some(file) = chip_file {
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
            let player = SoundPlayer::new(bytes, name, rate)?;
            let length = player.info.seconds;
            // Its cover, read with its tags, tints the 2010s look's glass.
            cover = player.info.cover.clone();
            (Source::Sound(Box::new(player)), length, None)
        };
        let channels = song.as_ref().map_or(0, |s| s.channels);
        let shared = Arc::new(Mutex::new(Shared { source, paused: false, looping: false, spectrum_on: true, tap: Default::default() }));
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
                let shared = Arc::new(Mutex::new(Shared { source, paused: false, looping: false, spectrum_on: true, tap: Default::default() }));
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
        fill(&mut lock(&self.shared), &mut scratch);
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
        let shared = Arc::new(Mutex::new(Shared { source, paused: false, looping: false, spectrum_on: true, tap: Default::default() }));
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
    /// played with no speakers in a tab of its own. "+scope" has the 1990s look show oscilloscopes, and "+dolphin"
    /// has the 2000s look's dolphin leap at once.
    pub(super) fn decade_screenshot_step(&mut self, value: &str) {
        let mut parts = value.split('+');
        let Some(decade) = parts.next().and_then(crate::decade_display::Decade::from_id) else { return };
        let extras: Vec<&str> = parts.collect();
        let prefs = &mut self.prefs.theme_music;
        prefs.text_spectrum = true;
        prefs.decade = decade;
        prefs.decade_scope = extras.contains(&"scope");
        if !self.music.as_ref().is_some_and(|m| m.doc == self.docs[self.active].id) {
            self.open_bytes_as_new("Decades.wav", crate::decade_display::demo::sound());
            // From a little way in, where every part is playing.
            self.play_silent_at(2.0);
        }
        if extras.contains(&"dolphin")
            && let Some(music) = &mut self.music
        {
            music.looks.leap_now();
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
        let (paused, looping, time, ended) = {
            let shared = lock(&music.shared);
            (shared.paused, shared.looping, shared.source.time(), shared.source.ended())
        };
        let mut stop = false;
        let mut enhancements_changed = false;
        let mut spectrum_changed = false;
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
                let mut shared = lock(&music.shared);
                shared.looping = looped;
                match &mut shared.source {
                    Source::Tracker(player) => player.looping = looped,
                    Source::ChipSong(player) => player.looping = looped,
                    Source::Chip(player) => player.set_looping(looped),
                    Source::Sound(_) | Source::Queue(_) => {}
                }
            }
            {
                let text_spectrum = &mut self.prefs.theme_music.text_spectrum;
                let decade = &mut self.prefs.theme_music.decade;
                let modules = &mut self.prefs.theme_music.modules;
                crate::fit::menu_button_kept_open(ui, crate::i18n::tr("Sound"), |ui| {
                    spectrum_changed |= ui.checkbox(text_spectrum, crate::i18n::tr("Text spectrum")).on_hover_text(crate::i18n::tr("Four rows of characters that rise and fall with the sound, split left and right for a stereo one, under each channel's number for a module")).changed();
                    if !is_module {
                        // How that display looks, by decade. A module's spectra under its channels stay as text.
                        ui.add_enabled_ui(*text_spectrum, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(crate::i18n::tr("Decade")).on_hover_text(crate::i18n::tr("How the display over the music looks: the 1980s is the text spectrum"));
                                spectrum_changed |= crate::decade_display::slider(ui, decade).changed();
                            });
                        });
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
                }).response.on_hover_text(crate::i18n::tr("How the module is played: as the original hardware did, or smoother and easier on headphones"));
            }
            let shown = music.dragging.unwrap_or(time);
            let total = music.length.map_or_else(|| "?".to_string(), clock);
            ui.label(RichText::new(crate::i18n::tf!("{} / {total}", clock(shown))).monospace());
        });
        if enhancements_changed {
            crate::tracker::enhance::choose(self.prefs.theme_music.modules);
        }
        if enhancements_changed || spectrum_changed {
            self.save_settings_if_changed();
        }
        let show_spectrum = self.prefs.theme_music.text_spectrum;
        let (decade, scope) = (self.prefs.theme_music.decade, self.prefs.theme_music.decade_scope);
        let mut toggle_scope = false;
        let Some(music) = &mut self.music else { return };
        lock(&music.shared).spectrum_on = show_spectrum;
        let moving = !paused && !ended;
        // With no speakers (a picture), the window mixes a frame's worth of sound itself.
        if music._stream.is_none() && moving {
            let mut scratch = vec![0.0; (music.rate as usize / 30) * 2];
            fill(&mut lock(&music.shared), &mut scratch);
        }
        if show_spectrum {
            music.update_spectra(moving, decade);
        }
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
        if let Some(song) = music.song.clone() {
            let place = match &lock(&music.shared).source {
                Source::Tracker(player) => player.place(),
                Source::Sound(_) | Source::Queue(_) | Source::ChipSong(_) | Source::Chip(_) => Default::default(),
            };
            let lines: Vec<([String; crate::text_spectrum::ROWS], bool)> = if show_spectrum { music.channel_levels.iter().map(|l| (crate::text_spectrum::rows(&l.levels, &l.peaks), l.is_still())).collect() } else { Vec::new() };
            pattern_view(ui, &song, place, &mut music.silenced, &music.shared, &lines);
        } else if show_spectrum {
            let font = egui::FontId::monospace(12.0);
            // As wide as the position bar above it, in characters: the bands are worked out for that width whichever
            // decade it's drawn as, so every look is drawn from the same sound.
            let char_width = ui.ctx().fonts_mut(|f| f.glyph_width(&font, '#')).max(1.0);
            let width = (ui.available_width() - 16.0).max(80.0);
            music.columns = (width / char_width).floor() as usize;
            if decade == crate::decade_display::Decade::Eighties {
                let (rows, still) = if music.split {
                    (crate::text_spectrum::stereo_rows(&music.whole_levels, &music.right_levels), music.whole_levels.is_still() && music.right_levels.is_still())
                } else {
                    (crate::text_spectrum::rows(&music.whole_levels.levels, &music.whole_levels.peaks), music.whole_levels.is_still())
                };
                let hover = if music.split { crate::i18n::tr("The sound's spectrum: the left channel, then the right") } else { crate::i18n::tr("The sound's spectrum") };
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (row, text) in rows.into_iter().enumerate() {
                        let colour = if still { theme::text_faint() } else { theme::tag_colour(crate::text_spectrum::ROW_COLOURS[row]) };
                        ui.label(RichText::new(text).font(font.clone()).color(colour)).on_hover_text(hover);
                    }
                });
            } else {
                // The same strip the text's four rows take.
                let height = (ui.ctx().fonts_mut(|f| f.row_height(&font)) * crate::text_spectrum::ROWS as f32).max(56.0);
                let sense = if decade == crate::decade_display::Decade::Nineties { egui::Sense::click() } else { egui::Sense::hover() };
                let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(DECADE_STRIP), rect));
                let inputs = decade_inputs(&music.whole_levels, &music.right_levels, music.split, &music.recent, music.rate, moving);
                music.looks.paint(ui, rect, decade, &inputs, scope);
                let response = response.on_hover_text(decade.hover(scope));
                // In the 1990s look a click swaps spectra and oscilloscopes; elsewhere a click does nothing, as before.
                toggle_scope = decade == crate::decade_display::Decade::Nineties && response.clicked();
            }
        }
        if moving || (show_spectrum && (!(music.whole_levels.is_still() && music.channel_levels.iter().all(|l| l.is_still())) || (music.song.is_none() && music.looks.settling(decade)))) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
        if stop {
            self.music = None;
        }
        if toggle_scope {
            self.prefs.theme_music.decade_scope = !scope;
            self.save_settings_if_changed();
        }
        ui.add_space(4.0);
    }
}

impl Music {
    /// Works the text spectrum's levels from the latest sound: for a module each channel's own, for other music the
    /// whole mix. With nothing playing they fall.
    fn update_spectra(&mut self, moving: bool, decade: crate::decade_display::Decade) {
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
            self.looks.advance(decade, &inputs, dt);
        }
    }
}

/// What the Decade slider's looks are given: each channel's bands (the whole sound's for both, when it's mono), the
/// latest sound, and whether it's playing. (Made from the player's fields, so its looks can be borrowed beside it.)
fn decade_inputs<'a>(whole: &'a crate::text_spectrum::Smoothed, right: &'a crate::text_spectrum::Smoothed, split: bool, recent: &'a [Vec<f32>; 2], rate: u32, moving: bool) -> crate::decade_display::Inputs<'a> {
    crate::decade_display::Inputs { bands: [whole, if split { right } else { whole }], samples: [&recent[0], &recent[1]], rate, playing: moving }
}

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

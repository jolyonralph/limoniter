//! Chip music played in Limoniter: C64 SID tunes, Atari ST and Amstrad YM files, VGM and VGZ logs and ZX Spectrum
//! (and Amstrad CPC) `.ay` files, each run by a player of Limoniter's own through the chips in `chips/`. Written
//! from the formats' public documentation.
//!
//! A tune is an `Engine`: it says, stretch by stretch (a video frame for most), which chip registers were written
//! when. The `Player` runs the stretches as the speakers ask for sound, rendering each chip up to every write, so
//! writes land in the sample they were made in. It can be used as a `Source` for previews, Save as WAV and the
//! Audioscape/LimAmp player (see `theme_audio`).
//!
//! SNDH is not played: it needs a 68000 core Limoniter doesn't have yet.

use crate::chips::SoundChip;
use std::sync::Arc;

mod c64;
mod sid_play;
pub mod tfmx;
pub mod songlengths;
mod vgm;
mod ym_play;
mod zxay;

#[cfg(test)]
pub(crate) mod tests;

/// A write to a chip's register at a time (seconds from the start of the stretch it comes in).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Write {
    pub at: f64,
    pub chip: usize,
    pub reg: u16,
    pub val: u8,
}

/// What plays a tune: each call is the next stretch of it.
pub trait Engine: Send {
    /// Runs the next stretch: pushes its writes on `out` and says how long it is (seconds); `None` when the tune is
    /// over (an engine that's been told to loop never ends).
    fn tick(&mut self, out: &mut Vec<Write>) -> Option<f64>;
    /// Starts again from the very beginning.
    fn restart(&mut self);
    /// Whether to go back to the loop point (or the start) at the end instead of ending, for those tunes that end.
    fn set_looping(&mut self, _on: bool) {}
}

/// How the player takes it: chips and where they sit in the stereo field.
pub struct Setup {
    pub chips: Vec<Box<dyn SoundChip>>,
    /// Left and right gain for each chip, 1.0 for a chip that places its own voices.
    pub pans: Vec<(f32, f32)>,
    pub engine: Box<dyn Engine>,
    /// Where it stops by itself and the fade after: for tunes that don't end.
    pub limit: Option<(f64, f64)>,
    /// How long it plays once through, if that's known.
    pub length: Option<f64>,
}

/// Options for playing: the SID's model and speed can be chosen against what the file says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// `Some(true)` for the 8580, `Some(false)` for the 6581.
    pub sid_8580: Option<bool>,
    /// `Some(true)` for NTSC (60 Hz), `Some(false)` for PAL (50 Hz).
    pub ntsc: Option<bool>,
}

pub struct Player {
    chips: Vec<Box<dyn SoundChip>>,
    pans: Vec<(f32, f32)>,
    engine: Box<dyn Engine>,
    rate: u32,
    limit: Option<(f64, f64)>,
    length: Option<f64>,
    looping: bool,
    queue: Vec<f32>,
    at: usize,
    /// Seconds at the start of the stretch to run next, and the frames made so far.
    stretch: f64,
    made: u64,
    delivered: u64,
    over: bool,
    ended: bool,
    writes: Vec<Write>,
    scratch: Vec<f32>,
    gain: f32,
}

/// The longest a tune that never ends is played before a fade, when nothing says how long it is.
pub const DEFAULT_LENGTH: f64 = 180.0;
/// The fade at the end of a tune that has no end of its own.
pub const FADE: f64 = 6.0;

impl Player {
    pub fn new(setup: Setup, rate: u32) -> Player {
        let gain = if setup.chips.len() > 1 { 0.7 } else { 1.0 };
        Player { chips: setup.chips, pans: setup.pans, engine: setup.engine, rate: rate.max(8000), limit: setup.limit, length: setup.length, looping: false, queue: Vec::new(), at: 0, stretch: 0.0, made: 0, delivered: 0, over: false, ended: false, writes: Vec::new(), scratch: Vec::new(), gain }
    }

    /// Seconds played so far.
    pub fn time(&self) -> f64 {
        self.delivered as f64 / f64::from(self.rate)
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    /// How long it plays once through, if known.
    pub fn length(&self) -> Option<f64> {
        self.length
    }

    pub fn set_looping(&mut self, on: bool) {
        self.looping = on;
        self.engine.set_looping(on);
    }

    /// Chip sound for `frames` frames, added to the end of the queue.
    fn make(&mut self, frames: usize) {
        if frames == 0 {
            return;
        }
        let start = self.queue.len();
        self.queue.resize(start + frames * 2, 0.0);
        for (i, chip) in self.chips.iter_mut().enumerate() {
            let (l, r) = self.pans.get(i).copied().unwrap_or((1.0, 1.0));
            if l == 1.0 && r == 1.0 {
                chip.render(&mut self.queue[start..], self.rate);
            } else {
                self.scratch.clear();
                self.scratch.resize(frames * 2, 0.0);
                chip.render(&mut self.scratch, self.rate);
                for (out, s) in self.queue[start..].chunks_mut(2).zip(self.scratch.chunks(2)) {
                    // A chip's two channels are the same for a mono chip; the pan weighs its mix.
                    let mid = (s[0] + s[1]) * 0.5;
                    out[0] += mid * l;
                    out[1] += mid * r;
                }
            }
        }
        self.made += frames as u64;
    }

    /// Runs the engine's next stretch, rendering the chips up to each write. False when the tune is over.
    fn next_stretch(&mut self) -> bool {
        self.writes.clear();
        let Some(length) = self.engine.tick(&mut self.writes) else { return false };
        let rate = f64::from(self.rate);
        let end = ((self.stretch + length.max(0.0)) * rate).round() as u64;
        let writes = std::mem::take(&mut self.writes);
        for w in &writes {
            let at = (((self.stretch + w.at.max(0.0)) * rate).round() as u64).clamp(self.made, end.max(self.made));
            self.make((at - self.made) as usize);
            if let Some(chip) = self.chips.get_mut(w.chip) {
                chip.write(w.reg, w.val);
            }
        }
        self.writes = writes;
        self.make(end.saturating_sub(self.made) as usize);
        self.stretch += length.max(0.0);
        true
    }

    /// Starts again from the beginning.
    pub fn restart(&mut self) {
        self.engine.restart();
        for chip in &mut self.chips {
            chip.reset();
        }
        self.queue.clear();
        self.at = 0;
        self.stretch = 0.0;
        self.made = 0;
        self.delivered = 0;
        self.over = false;
        self.ended = false;
    }

    /// Plays into `out` (left, right, one after the other); what's left over is silence.
    pub fn render(&mut self, out: &mut [f32]) {
        let rate = f64::from(self.rate);
        for frame in out.chunks_mut(2) {
            if self.at + 1 >= self.queue.len() {
                loop {
                    if self.ended || self.over || !self.next_stretch() {
                        self.over = true;
                        self.ended = true;
                        break;
                    }
                    if self.queue.len() >= 2 {
                        break;
                    }
                }
                if self.ended {
                    frame.fill(0.0);
                    continue;
                }
            }
            let mut gain = self.gain;
            if let Some((stop, fade)) = self.limit {
                let t = self.delivered as f64 / rate;
                if t >= stop {
                    let left = 1.0 - (t - stop) / fade.max(0.001);
                    if left <= 0.0 {
                        if self.looping {
                            self.restart();
                            frame.fill(0.0);
                        } else {
                            self.ended = true;
                            frame.fill(0.0);
                        }
                        continue;
                    }
                    gain *= left as f32;
                }
            }
            frame[0] = self.queue[self.at] * gain;
            if frame.len() > 1 {
                frame[1] = self.queue[self.at + 1] * gain;
            }
            self.at += 2;
            self.delivered += 1;
            if self.at >= self.queue.len() {
                self.queue.clear();
                self.at = 0;
            }
        }
    }

    /// Goes to a time (seconds): from the start again if it's behind, with the sound up to it made and dropped.
    pub fn seek(&mut self, seconds: f64) {
        if seconds < self.time() {
            self.restart();
        }
        let mut block = vec![0f32; 2 * 2048];
        while !self.ended && self.time() < seconds {
            let want = (((seconds - self.time()) * f64::from(self.rate)) as usize).clamp(1, 2048);
            self.render(&mut block[..want * 2]);
        }
    }
}

/// One song in a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongInfo {
    pub name: String,
    pub seconds: Option<f64>,
}

/// What a file says about itself, as the music preview shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// "SID tune", "YM file", "VGM", "ZX Spectrum AY".
    pub format: String,
    pub title: String,
    pub author: String,
    /// Other lines (game, system, released, chips), label and text.
    pub rows: Vec<(String, String)>,
    pub songs: Vec<SongInfo>,
    /// The song to start with (from 0).
    pub start: usize,
    /// Anything it can't do for this file, said plainly.
    pub notes: Vec<String>,
    pub is_sid: bool,
}

enum Kind {
    Sid(Arc<sid_play::SidFile>),
    Ym(Arc<ym_play::YmFile>),
    Vgm(Arc<vgm::VgmFile>),
    Ay(Arc<zxay::AyFile>),
    Tfmx(Arc<tfmx::TfmxFile>),
}

/// A chip tune file read, ready to be played a song at a time.
pub struct ChipFile {
    kind: Kind,
    pub info: Info,
}

/// Whether a file's name or first bytes say it's chip music this player plays: SID, YM, VGM, VGZ, AY or TFMX.
pub fn recognised(head: &[u8], name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    crate::sid::looks_like(head)
        || [".sid", ".ym", ".vgm", ".vgz", ".ay"].iter().any(|e| lower.ends_with(e))
        || head.starts_with(b"Vgm ")
        || head.starts_with(b"ZXAY")
        || (crate::st_music::is_ym(head) && head.starts_with(b"YM"))
        || tfmx::recognised(head)
        || tfmx::named_as_music(name)
}

/// Whether the bytes (and name) are SNDH, which needs a 68000 core that Limoniter doesn't have yet.
pub fn is_sndh(name: &str) -> bool {
    crate::st_music::named_as_sndh(name)
}

/// A file's bytes with what's kept in another file beside it, for the music that comes in two: TFMX's samples.
pub fn with_its_samples(path: Option<&std::path::Path>, bytes: Vec<u8>) -> Vec<u8> {
    path.and_then(|path| tfmx::with_samples(path, &bytes)).unwrap_or(bytes)
}

/// Reads a file.
pub fn open(bytes: &[u8], name: &str) -> Result<ChipFile, String> {
    let lower = name.to_ascii_lowercase();
    if crate::sid::looks_like(bytes) || lower.ends_with(".sid") {
        let file = sid_play::SidFile::read(bytes)?;
        let info = file.info();
        return Ok(ChipFile { kind: Kind::Sid(Arc::new(file)), info });
    }
    if bytes.starts_with(b"ZXAY") || lower.ends_with(".ay") {
        let file = zxay::AyFile::read(bytes)?;
        let info = file.info();
        return Ok(ChipFile { kind: Kind::Ay(Arc::new(file)), info });
    }
    if bytes.starts_with(b"Vgm ") || bytes.starts_with(&[0x1F, 0x8B]) || lower.ends_with(".vgm") || lower.ends_with(".vgz") {
        let file = vgm::VgmFile::read(bytes)?;
        let info = file.info();
        return Ok(ChipFile { kind: Kind::Vgm(Arc::new(file)), info });
    }
    if tfmx::is_whole(bytes) || tfmx::is_music(bytes) || tfmx::named_as_music(&lower) {
        let file = Arc::new(tfmx::TfmxFile::read(bytes)?);
        let info = file.info();
        return Ok(ChipFile { kind: Kind::Tfmx(file), info });
    }
    if lower.ends_with(".ym") || bytes.starts_with(b"YM") || bytes.starts_with(b"MIX1") || (bytes.len() > 7 && &bytes[2..5] == b"-lh") {
        let file = ym_play::YmFile::read(bytes)?;
        let info = file.info();
        return Ok(ChipFile { kind: Kind::Ym(Arc::new(file)), info });
    }
    Err(crate::i18n::tr("This isn't chip music Limoniter plays (SID, YM, VGM, VGZ, AY or TFMX).").into())
}

impl ChipFile {
    /// A player for a song (from 0), at the speakers' rate.
    pub fn player(&self, song: usize, rate: u32, options: Options) -> Result<Player, String> {
        let setup = match &self.kind {
            Kind::Sid(file) => file.setup(song, options)?,
            Kind::Ym(file) => file.setup()?,
            Kind::Vgm(file) => file.setup()?,
            Kind::Ay(file) => file.setup(song)?,
            Kind::Tfmx(file) => file.setup(song)?,
        };
        Ok(Player::new(setup, rate))
    }
}

/// A file played once through (as far as it goes, 60 minutes at most) as stereo frames at `rate`: a song of it
/// (the one it starts with if none is given) with the options.
pub fn render_whole(bytes: &[u8], name: &str, song: Option<usize>, options: Options, rate: u32) -> Result<Vec<f32>, String> {
    if is_sndh(name) {
        return Err(sndh_says());
    }
    let file = open(bytes, name)?;
    let mut player = file.player(song.unwrap_or(file.info.start), rate, options)?;
    let mut out = Vec::new();
    let mut block = vec![0f32; 2 * 4096];
    while !player.ended() && player.time() < 3600.0 {
        player.render(&mut block);
        out.extend_from_slice(&block);
    }
    out.truncate(((player.time() * f64::from(rate)).round() as usize * 2).min(out.len()));
    Ok(out)
}

/// What's said for an SNDH file, which can't be played yet.
pub fn sndh_says() -> String {
    crate::i18n::tr("Playing SNDH needs a 68000 core (coming).").to_string()
}

/// Whether the bytes or name are a VGM, VGZ or AY file (the kinds the previews don't already show).
pub fn is_vgm_ay_or_tfmx(head: &[u8], name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    head.starts_with(b"Vgm ") || head.starts_with(b"ZXAY") || [".vgm", ".vgz", ".ay"].iter().any(|e| lower.ends_with(e)) || tfmx::recognised(head) || tfmx::named_as_music(name)
}

/// The small file beside the settings that keeps where the Songlengths database is.
pub fn songlengths_kept() -> Option<std::path::PathBuf> {
    crate::app::settings_folder().map(|folder| folder.join("songlengths.path"))
}

/// Takes up the Songlengths database the person chose before, if there is one.
pub fn use_kept_songlengths() {
    if let Some(kept) = songlengths_kept() {
        songlengths::load_kept(&kept);
    }
}

fn clock_text(seconds: f64) -> String {
    let whole = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

impl Info {
    /// Rows for File properties.
    pub fn sections(&self) -> Vec<crate::media::InfoSection> {
        let mut first = vec![(crate::i18n::tr("Title").to_string(), self.title.clone()), (crate::i18n::tr("Author").to_string(), self.author.clone())];
        first.extend(self.rows.iter().cloned());
        first.retain(|(_, v)| !v.is_empty());
        first.extend(self.notes.iter().map(|n| (String::new(), n.clone())));
        let songs: Vec<(String, String)> = self.songs.iter().enumerate().map(|(i, s)| (format!("{} {}", i + 1, s.name).trim().to_string(), s.seconds.map(clock_text).unwrap_or_default())).collect();
        let mut out = vec![crate::media::InfoSection { title: self.format.clone(), rows: first }];
        if songs.len() > 1 {
            out.push(crate::media::InfoSection { title: crate::i18n::tr("Songs").to_string(), rows: songs });
        }
        out
    }

    /// The preview.
    pub fn blocks(&self) -> Vec<crate::preview::Block> {
        use crate::preview::{Block, BlockKind, Span};
        let block = |kind: BlockKind, spans: Vec<Span>| Block { kind, spans, indent: 0, quote: 0, marker: None };
        let plain = |text: String| Span { text, ..Span::default() };
        let strong = |text: String| Span { text, strong: true, ..Span::default() };
        let title = if self.title.is_empty() { self.format.clone() } else { self.title.clone() };
        let mut blocks = vec![block(BlockKind::Heading(2), vec![plain(title)])];
        let mut pairs = vec![(crate::i18n::tr("Author").to_string(), self.author.clone())];
        pairs.extend(self.rows.iter().cloned());
        for (label, value) in pairs.into_iter().filter(|(_, v)| !v.is_empty()) {
            blocks.push(block(BlockKind::Paragraph, vec![strong(format!("{label}: ")), plain(value)]));
        }
        for note in &self.notes {
            blocks.push(block(BlockKind::Paragraph, vec![Span { text: note.clone(), italic: true, ..Span::default() }]));
        }
        if self.songs.len() > 1 {
            blocks.push(block(BlockKind::Heading(3), vec![plain(crate::i18n::tr("Songs").to_string())]));
            let mut rows = vec![[crate::i18n::tr("#"), crate::i18n::tr("Name"), crate::i18n::tr("Length")].map(|h| vec![strong(h.to_string())]).to_vec()];
            for (i, s) in self.songs.iter().enumerate() {
                rows.push(vec![vec![plain((i + 1).to_string())], vec![plain(s.name.clone())], vec![plain(s.seconds.map(clock_text).unwrap_or_default())]]);
            }
            blocks.push(block(BlockKind::Table(rows), Vec::new()));
        }
        blocks
    }
}

/// A line of text from a file, for showing: control characters and runs of blanks tidied.
pub(crate) fn tidy(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

//! TFMX, Chris Hülsbeck's music system for the Amiga: a song in two files, `mdat.` with its music and `smpl.` with its
//! samples, or the two in one file that starts with `TFHD`. Written from Jonathan H. Pickard's description of the
//! format, and set right by what the original routines tell the sound chip, tick by tick.
//!
//! A song has up to eight tracks, each going through patterns, whose notes name a voice and a **macro**: a small program
//! that sets the voice's sample, pitch and volume and changes them as it plays. On the Amiga the fourth channel is four
//! more, mixed by the processor, in songs for seven voices; here they're all channels.

use super::{Engine, Setup, SongInfo, Write};
use crate::chips::SoundChip;
use std::sync::Arc;

#[path = "tfmx_convert.rs"]
pub mod convert;

pub const VOICES: usize = 8;
/// The Amiga's clock for sound, PAL.
const CLOCK: f64 = 3_546_895.0;
/// Ticks a second for each beat a minute: a beat is 24 ticks by an NTSC machine's clock, so slightly under on a PAL one.
const PER_BEAT: f64 = 709_379.0 / 1_790_456.0;
const PLAIN_BEATS: u16 = 125;
/// Where a voice's sample is until its macro says: past any samples there are, so there's nothing to hear.
const NOWHERE: u32 = 0x80_0000;
/// The longest a song is followed to find how long it is, in ticks: ten minutes.
const LONGEST: usize = 30_000;

/// The Amiga's periods, from the lowest note (F sharp) on.
const PERIODS: [u16; 64] = [
    1710, 1614, 1524, 1438, 1357, 1281, 1209, 1141, 1077, 1017, 960, 908, //
    856, 810, 764, 720, 680, 642, 606, 571, 539, 509, 480, 454, //
    428, 404, 381, 360, 340, 320, 303, 286, 270, 254, 240, 227, //
    214, 202, 191, 180, 170, 160, 151, 143, 135, 127, 120, 113, //
    214, 202, 191, 180, 170, 160, 151, 143, 135, 127, 120, 113, //
    214, 202, 191, 180,
];

pub struct TfmxFile {
    music: Arc<[u8]>,
    samples: Arc<[u8]>,
    steps: usize,
    patterns: usize,
    macros: usize,
    /// Start, end and tempo of each song there is.
    songs: Vec<(u16, u16, u16)>,
    /// Of the first kind, before TFMX Pro.
    first_kind: bool,
}

fn word(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..at + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
}

fn long(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Whether it's the music half, by its first bytes: once unpacked, if it's been packed.
pub fn is_music(head: &[u8]) -> bool {
    head.starts_with(b"TFMX-SONG") || head.starts_with(b"TFMX_SONG") || head.starts_with(b"TFMXSONG") || head.starts_with(b"tfmxsong")
}

/// Whether it's the two in one file.
pub fn is_whole(head: &[u8]) -> bool {
    head.starts_with(b"TFHD")
}

/// Whether it's either.
pub fn recognised(head: &[u8]) -> bool {
    is_music(head) || is_whole(head)
}

/// Whether a file's name is that of a TFMX song's music half; one that was packed has its packer's name before it.
pub fn named_as_music(name: &str) -> bool {
    let lower = name.rsplit('\u{203A}').next().unwrap_or(name).trim_start().to_ascii_lowercase();
    lower.starts_with("mdat.") || [".mdat", ".tfx", ".tfmx"].iter().any(|ending| lower.ends_with(ending))
}

/// The names the samples may have, beside music of this name.
fn sample_names(name: &str) -> Vec<String> {
    let lower = name.to_ascii_lowercase();
    let mut names = Vec::new();
    if lower.starts_with("mdat.") {
        names.push(format!("smpl.{}", &name[5..]));
    }
    for (music, samples) in [(".mdat", ".smpl"), (".tfx", ".sam"), (".tfx", ".smpl"), (".tfm", ".sam"), (".tfm", ".smpl")] {
        if lower.ends_with(music) {
            names.push(format!("{}{samples}", &name[..name.len() - music.len()]));
        }
    }
    // One of the two may have been packed, and say so in its name.
    for name in names.clone() {
        match name.to_ascii_lowercase().strip_suffix(".pp") {
            Some(bare) => names.push(name[..bare.len()].to_string()),
            None => names.push(format!("{name}.pp")),
        }
    }
    names
}

/// The samples that go with the music at this path: the file beside it, whatever its letters' case.
fn beside(path: &std::path::Path) -> Option<Vec<u8>> {
    const MOST: u64 = 16 << 20;
    let wanted = sample_names(&path.file_name()?.to_string_lossy());
    let there: Vec<std::path::PathBuf> = std::fs::read_dir(path.parent()?).ok()?.flatten().map(|entry| entry.path()).collect();
    wanted.iter().find_map(|name| there.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)) && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= MOST)))
        .and_then(|p| std::fs::read(p).ok())
}

/// A song's two halves as one file.
pub fn joined(music: &[u8], samples: &[u8]) -> Vec<u8> {
    let mut out = b"TFHD".to_vec();
    out.extend_from_slice(&18u32.to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&(music.len() as u32).to_be_bytes());
    out.extend_from_slice(&(samples.len() as u32).to_be_bytes());
    out.extend_from_slice(music);
    out.extend_from_slice(samples);
    out
}

/// The music at a path with the samples beside it, as one file; `None` if it isn't the half of such a song, or there
/// are none.
pub fn with_samples(path: &std::path::Path, bytes: &[u8]) -> Option<Vec<u8>> {
    if !(is_music(bytes) || path.file_name().is_some_and(|n| named_as_music(&n.to_string_lossy()))) {
        return None;
    }
    let music = crate::amiga_crunch::contents(bytes);
    is_music(&music).then_some(())?;
    let samples = beside(path)?;
    Some(joined(&music, &crate::amiga_crunch::contents(&samples)))
}

impl TfmxFile {
    pub fn read(bytes: &[u8]) -> Result<TfmxFile, String> {
        let bytes = crate::amiga_crunch::contents(bytes);
        if is_music(&bytes) {
            // Enough to say what's in it; it can't be played.
            return Self::read(&joined(&bytes, &[]));
        }
        if !is_whole(&bytes) {
            return Err(crate::i18n::tr("This isn't a TFMX song.").into());
        }
        let cut = || crate::i18n::tr("This TFMX song is cut short.").to_string();
        let music_at = long(&bytes, 4) as usize;
        let samples_at = music_at.checked_add(long(&bytes, 10) as usize).ok_or_else(cut)?;
        let end = samples_at.saturating_add(long(&bytes, 14) as usize).min(bytes.len());
        let music: Arc<[u8]> = bytes.get(music_at..samples_at).ok_or_else(cut)?.into();
        let mut samples = bytes.get(samples_at..end).ok_or_else(cut)?.to_vec();
        // The original clears these as it starts: a voice with nothing to play goes round the first two.
        samples.iter_mut().take(4).for_each(|byte| *byte = 0);
        let samples: Arc<[u8]> = samples.into();
        if music.len() < 0x200 || !is_music(&music) {
            return Err(cut());
        }
        let place = |at: usize, usual: usize| match long(&music, at) as usize {
            0 => usual,
            given => given,
        };
        let (steps, patterns, macros) = (place(0x1D0, 0x800), place(0x1D4, 0x400), place(0x1D8, 0x600));
        if steps >= music.len() || patterns >= music.len() || macros >= music.len() {
            return Err(cut());
        }
        let mut file = TfmxFile { music, samples, steps, patterns, macros, songs: Vec::new(), first_kind: false };
        for song in 0..32 {
            let [start, end, tempo] = [0x100, 0x140, 0x180].map(|at| word(&file.music, at + song * 2));
            // What isn't used is 0 to 0, or $1FF to $1FF, or the same as one before.
            if start <= end && end < 0x1FF && (song == 0 || end > 0) && file.steps + usize::from(start) * 16 < file.music.len() && !file.songs.contains(&(start, end, tempo)) {
                file.songs.push((start, end, tempo));
            }
        }
        if file.songs.is_empty() {
            return Err(crate::i18n::tr("This TFMX file has no songs in it.").into());
        }
        file.first_kind = long(&file.music, 0x1D0) == 0 && !file.seven_voices();
        Ok(file)
    }

    /// Whether any of its songs has the fourth channel shared by four voices, which a command among its steps turns on.
    fn seven_voices(&self) -> bool {
        self.songs.iter().any(|&(start, end, _)| (start..=end).any(|step| {
            let at = self.steps + usize::from(step) * 16;
            word(&self.music, at) == 0xEFFE && word(&self.music, at + 2) == 3
        }))
    }

    pub fn info(self: &Arc<Self>) -> super::Info {
        let text: Vec<String> = (0..6).map(|row| {
            let from = 16 + row * 40;
            self.music[from..from + 40].iter().map(|&b| if (32..127).contains(&b) || b >= 160 { char::from(b) } else { ' ' }).collect::<String>().trim().to_string()
        }).filter(|line| !line.is_empty()).collect();
        let songs = (0..self.songs.len()).map(|song| SongInfo { name: String::new(), seconds: Sequencer::new(self.clone(), song).length() }).collect();
        let mut rows = vec![(crate::i18n::tr("Voices").to_string(), if self.seven_voices() { "7" } else { "4" }.to_string())];
        if !text.is_empty() {
            rows.push((crate::i18n::tr("Text").to_string(), text.join(" / ")));
        }
        let notes = if self.samples.is_empty() { vec![crate::i18n::tr("Its samples are played from the file beside it, of the same name but starting with smpl.").to_string()] } else { Vec::new() };
        super::Info { format: crate::i18n::tr("TFMX song").into(), rows, songs, notes, ..Default::default() }
    }

    pub fn setup(self: &Arc<Self>, song: usize) -> Result<Setup, String> {
        if song >= self.songs.len() {
            return Err(crate::i18n::tr("There's no such song in this file.").into());
        }
        if self.samples.is_empty() {
            return Err(crate::i18n::tr("This is the music half of a TFMX song. Its samples should be beside it, in a file of the same name that starts with smpl.").into());
        }
        let length = Sequencer::new(self.clone(), song).length();
        let limit = length.is_none().then_some((super::DEFAULT_LENGTH, super::FADE));
        let chip = Paula::new(self.samples.clone());
        Ok(Setup { chips: vec![Box::new(chip)], pans: vec![(1.0, 1.0)], engine: Box::new(Sequencer::new(self.clone(), song)), limit, length })
    }
}

/// A line of a pattern or a macro: a longword.
type Line = [u8; 4];

fn low(line: Line) -> u16 {
    u16::from_be_bytes([line[2], line[3]])
}

fn low3(line: Line) -> i32 {
    i32::from_be_bytes([line[1], line[2], line[3], 0]) >> 8
}

/// Where a pattern or a macro has got to.
#[derive(Clone, Copy, Default, PartialEq)]
struct At {
    base: usize,
    step: u16,
}

#[derive(Clone, Copy, Default)]
struct Track {
    at: Option<At>,
    /// Its pattern, as the last step gave it, for the step that keeps it on.
    transpose: i8,
    wait: u8,
    loops: Option<u8>,
    back: At,
    /// Stopped by its step where it was.
    stopped: bool,
    /// To be stopped, and this voice with it: in the first kind of TFMX, after one more row.
    ending: bool,
    stops: u8,
}

/// Paula's registers for a voice, as they're to be.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Registers {
    pub start: u32,
    pub words: u16,
    pub period: u16,
    pub volume: u8,
}

#[derive(Clone, Copy, Default)]
struct Slide {
    every: u8,
    left: u8,
    by: i32,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    at: Option<At>,
    back: At,
    wait: u16,
    loops: Option<u8>,
    key_up: bool,
    /// Waiting for the key to go up, or for the sample to have been played so often.
    for_key: bool,
    for_plays: Option<u16>,
    note: u8,
    before: u8,
    loudness: u8,
    detune: i8,
    volume: u8,
    start: u32,
    words: u16,
    /// The note's own period, and the one a slide has got to.
    period: u16,
    slid: u16,
    /// What the channel is given: one of those, with its vibrato.
    heard: u16,
    porta: Slide,
    vibrato: Slide,
    vibrato_at: i32,
    fade: Slide,
    fade_to: u8,
    sweep: Slide,
    lock: u16,
    on: bool,
    /// To be turned off as the next tick begins.
    stopping: bool,
    /// Its macro is one of the newer kind, which waits a tick for the voice to be off, and then not at each note.
    straight_on: bool,
    /// It's been on for a tick, so what goes on by itself does.
    effects_on: bool,
    shown: Registers,
    /// Just turned on; and then the bytes until it begins its sample again, with an interrupt that may not have been
    /// taken yet.
    started: bool,
    left: f64,
    pending: bool,
    /// Waits for its sample as the first kind does: a note given just as that comes is lost.
    deaf: bool,
}

pub struct Sequencer {
    file: Arc<TfmxFile>,
    song: usize,
    looping: bool,
    position: u16,
    first: u16,
    last: u16,
    speed: u16,
    until: u16,
    beats: u16,
    tracks: [Track; 8],
    voices: [Voice; VOICES],
    /// How often a jump among the steps is still to be made.
    jumps: Option<u16>,
    master: u8,
    master_to: u8,
    master_slide: Slide,
    seven: bool,
    /// How much longer a tick is than its tempo says: a seven-voice song's own setting.
    stretch: f64,
    /// The song's over, or has come round.
    over: bool,
    random: u16,
    out: Vec<Write>,
    /// It was told to end, not to go round.
    halted: bool,
    /// How many rows have been played, and what the voices were told in them, if anyone's listening.
    rows: u32,
    listening: Option<Vec<(usize, convert::Told)>>,
}

impl Sequencer {
    pub fn new(file: Arc<TfmxFile>, song: usize) -> Sequencer {
        let mut sequencer = Sequencer {
            file, song, looping: false, position: 0, first: 0, last: 0, speed: 0, until: 0, beats: PLAIN_BEATS, tracks: [Track::default(); 8], voices: [Voice { start: NOWHERE, ..Voice::default() }; VOICES], jumps: None,
            master: 64, master_to: 64, master_slide: Slide::default(), seven: false, stretch: 1.0, over: false, random: 1, out: Vec::new(), halted: false, rows: 0, listening: None,
        };
        sequencer.begin();
        sequencer
    }

    fn begin(&mut self) {
        let (start, end, tempo) = self.file.songs[self.song];
        (self.position, self.first, self.last) = (start, start, end);
        (self.speed, self.beats) = if tempo > 15 { (5, tempo) } else { (tempo, PLAIN_BEATS) };
        self.until = 0;
        self.tracks = [Track::default(); 8];
        self.voices = [Voice { start: NOWHERE, ..Voice::default() }; VOICES];
        self.jumps = None;
        (self.master, self.master_to, self.master_slide) = (64, 64, Slide::default());
        self.seven = false;
        self.stretch = 1.0;
        self.over = false;
        self.random = 1;
        self.load_step();
    }

    /// How long it is once through; `None` if it goes on without end.
    fn length(mut self) -> Option<f64> {
        let mut seconds = 0.0;
        for _ in 0..LONGEST {
            match self.tick(&mut Vec::new()) {
                Some(length) => seconds += length,
                None => return Some(seconds),
            }
        }
        None
    }

    fn line(&self, at: At) -> Option<Line> {
        let from = at.base + usize::from(at.step) * 4;
        self.file.music.get(from..from + 4).map(|b| [b[0], b[1], b[2], b[3]])
    }

    fn pattern(&self, number: u8, step: u16) -> At {
        At { base: long(&self.file.music, self.file.patterns + usize::from(number) * 4) as usize, step }
    }

    fn macro_at(&self, number: u8, step: u16) -> At {
        At { base: long(&self.file.music, self.file.macros + usize::from(number & 0x7F) * 4) as usize, step }
    }

    fn voice_of(&self, number: u8) -> usize {
        usize::from(number & if self.seven { 7 } else { 3 })
    }

    /// Takes the tracks' patterns from the step the song's at, and does the commands on the way to it.
    fn load_step(&mut self) {
        // No more than all the steps there can be, should they jump to each other for ever.
        let first_kind = self.file.first_kind;
        for _ in 0..1024 {
            let at = self.file.steps + usize::from(self.position) * 16;
            let words: [u16; 8] = std::array::from_fn(|n| word(&self.file.music, at + n * 2));
            if at + 16 > self.file.music.len() {
                self.over = true;
                return;
            }
            if words[0] != 0xEFFE {
                for (track, word) in self.tracks.iter_mut().zip(words) {
                    let [number, transpose] = word.to_be_bytes();
                    match number {
                        0x80..=0xFD => {
                            track.transpose = transpose as i8;
                            track.stopped = false;
                        }
                        0xFE => {
                            track.ending = true;
                            track.stopped = !first_kind;
                            track.stops = transpose & 7;
                            track.transpose = transpose as i8;
                            if first_kind {
                                self.voices[usize::from(track.stops)].silence();
                            }
                        }
                        0xFF => track.stopped = true,
                        _ => *track = Track { at: Some(At { base: long(&self.file.music, self.file.patterns + usize::from(number) * 4) as usize, step: 0 }), transpose: transpose as i8, ..Track::default() },
                    }
                }
                return;
            }
            match words[1] {
                0 => {
                    (self.over, self.halted) = (true, true);
                    return;
                }
                1 => match self.jumps {
                    Some(0) => {
                        self.jumps = None;
                        self.position += 1;
                    }
                    Some(left) => {
                        self.jumps = Some(left - 1);
                        self.position = words[2];
                    }
                    None => {
                        if words[3] == 0 {
                            // For ever: once is the song.
                            self.over = true;
                        } else {
                            self.jumps = Some(words[3] - 1);
                        }
                        self.position = words[2];
                    }
                },
                2 => {
                    self.speed = words[2];
                    if words[3] & 0x8000 == 0 && words[3] & 0x1FF > 15 {
                        self.beats = words[3] & 0x1FF;
                    }
                    self.position += 1;
                }
                3 => {
                    self.seven = true;
                    self.stretch = f64::from(100 + i32::from(words[3] as i8).max(-32)) / 100.0;
                    self.position += 1;
                }
                4 => {
                    self.fade_master(words[2] as u8, words[3] as u8);
                    self.position += 1;
                }
                _ => self.position += 1,
            }
        }
        self.over = true;
    }

    fn fade_master(&mut self, every: u8, to: u8) {
        self.master_to = to.min(64);
        if every == 0 {
            self.master = self.master_to;
            self.master_slide = Slide::default();
        } else {
            self.master_slide = Slide { every, left: every, by: if self.master_to > self.master { 1 } else { -1 } };
        }
    }

    /// The song's own volume on its way: counted once for each voice, so a step takes a quarter of its number in ticks.
    fn slide_master(&mut self) {
        if self.master_slide.every == 0 {
            return;
        }
        self.master_slide.left -= 1;
        if self.master_slide.left == 0 {
            self.master_slide.left = self.master_slide.every;
            self.master = self.master.saturating_add_signed(self.master_slide.by as i8);
            if self.master == self.master_to {
                self.master_slide.every = 0;
            }
        }
    }

    fn next_step(&mut self) {
        if self.position >= self.last {
            self.position = self.first;
            self.over = true;
        } else {
            self.position += 1;
        }
        self.load_step();
    }

    fn play_tracks(&mut self) {
        if self.until > 0 {
            self.until -= 1;
            return;
        }
        self.rows += 1;
        // A pattern's end takes them all to the next step, from the first of them.
        for _ in 0..64 {
            let played = (0..8).all(|track| {
                let ended = self.play_track(track);
                if std::mem::take(&mut self.tracks[track].ending) {
                    // The later ones stop the voice only now, after what the tracks before this one have told it.
                    self.tell(self.tracks[track].stops.into(), convert::Told::Silence);
                    if !self.file.first_kind {
                        self.voices[usize::from(self.tracks[track].stops)].silence();
                    }
                    self.tracks[track].stopped = true;
                }
                !ended
            });
            if played {
                break;
            }
            self.next_step();
        }
        // By now the step may have changed it.
        self.until = self.speed;
    }

    /// One track's lines until it waits. True if its pattern came to its end.
    fn play_track(&mut self, number: usize) -> bool {
        let Some(mut at) = self.tracks[number].at else { return false };
        if self.tracks[number].stopped {
            return false;
        }
        if self.tracks[number].wait > 0 {
            self.tracks[number].wait -= 1;
            return false;
        }
        let first_kind = self.file.first_kind;
        for _ in 0..2048 {
            let Some(line) = self.line(at) else {
                self.tracks[number].at = None;
                return false;
            };
            at.step = at.step.wrapping_add(1);
            self.tracks[number].at = Some(at);
            let [command, a, b, c] = line;
            let transpose = self.tracks[number].transpose;
            match command {
                0..0xF0 => {
                    let note = command.wrapping_add(transpose as u8) & 0x3F;
                    if command >= 0xC0 {
                        self.slide_to(note, a, b, c);
                    } else {
                        let waits = command >= 0x80;
                        self.note(note, a, b, if waits { 0 } else { c as i8 });
                        if waits {
                            self.tracks[number].wait = c;
                            return false;
                        }
                    }
                }
                0xF0 => {
                    self.tracks[number].at = None;
                    return true;
                }
                0xF1 => match self.tracks[number].loops {
                    Some(0) => self.tracks[number].loops = None,
                    Some(left) => {
                        self.tracks[number].loops = Some(left - 1);
                        at.step = low(line);
                    }
                    None => {
                        // None at all is for ever.
                        self.tracks[number].loops = a.checked_sub(1);
                        at.step = low(line);
                    }
                },
                0xF2 | 0xF8 => {
                    if command == 0xF8 {
                        self.tracks[number].back = at;
                    }
                    at = self.pattern(a, low(line));
                }
                0xF3 => {
                    self.tracks[number].wait = a;
                    return false;
                }
                0xF4 | 0xFE => {
                    self.tracks[number].at = None;
                    return false;
                }
                0xF5 | 0xF6 | 0xF7 | 0xFC | 0xFD => self.tell_voice(line),
                0xF9 => at = self.tracks[number].back,
                // The later ones take no notice of it here.
                0xFA if first_kind => self.fade_master(a, c),
                0xFA => {}
                0xFB => {
                    let track = usize::from(b & 7);
                    self.tracks[track] = Track { at: Some(self.pattern(a, 0)), transpose: c as i8, ..Track::default() };
                    if track == number {
                        at = self.pattern(a, 0);
                    }
                }
                0xFF => {}
            }
        }
        false
    }

    fn tell(&mut self, voice: usize, told: convert::Told) {
        if let Some(listening) = &mut self.listening {
            listening.push((voice, told));
        }
    }

    fn note(&mut self, note: u8, number: u8, b: u8, detune: i8) {
        let voice = self.voice_of(b);
        if self.voices[voice].lock == 0 {
            self.tell(voice, convert::Told::Note { note, number, loudness: b >> 4, detune });
        }
        let at = self.macro_at(number, 0);
        let voice = &mut self.voices[voice];
        if voice.lock > 0 || voice.deaf && voice.for_plays == Some(0) {
            return;
        }
        voice.before = voice.note;
        voice.note = note;
        voice.loudness = b >> 4;
        voice.detune = detune;
        voice.at = Some(at);
        voice.wait = 0;
        voice.effects_on = false;
        voice.loops = None;
        voice.key_up = false;
        voice.for_key = false;
        voice.for_plays = None;
    }

    fn slide_to(&mut self, note: u8, every: u8, b: u8, by: u8) {
        let voice = self.voice_of(b);
        if self.voices[voice].lock == 0 {
            self.tell(voice, convert::Told::SlideTo { note, every, by });
        }
        let voice = &mut self.voices[voice];
        if voice.lock > 0 {
            return;
        }
        voice.before = voice.note;
        voice.note = note;
        if voice.porta.by == 0 {
            voice.slid = voice.period;
        }
        voice.porta = Slide { every, left: 1, by: by.into() };
        voice.period = period(note, 0);
    }

    fn tell_voice(&mut self, [command, a, b, c]: Line) {
        let voice = self.voice_of(b);
        match command {
            0xF5 => self.tell(voice, convert::Told::KeyUp),
            0xF6 => self.tell(voice, convert::Told::Vibrato { half: a & 0xFE, by: c as i8 }),
            0xF7 => self.tell(voice, convert::Told::Fade { every: (b >> 4) + 2, by: a, to: c }),
            0xFC => self.tell(voice, convert::Told::Slide { every: a, by: c as i8 }),
            _ => {}
        }
        let voice = &mut self.voices[voice];
        match command {
            0xF5 => voice.key_up = true,
            0xF6 => voice.start_vibrato(a & 0xFE, c as i8),
            0xF7 => {
                voice.fade = Slide { every: (b >> 4) + 2, left: (b >> 4) + 2, by: a.into() };
                voice.fade_to = c;
            }
            0xFC => {
                if voice.porta.by == 0 {
                    voice.slid = voice.period;
                }
                voice.porta = Slide { every: a, left: 1, by: (c as i8).into() };
            }
            _ => voice.lock = c.into(),
        }
    }

    /// One voice's macro until it waits.
    fn play_macro(&mut self, number: usize) {
        let Some(mut at) = self.voices[number].at else { return };
        {
            let voice = &mut self.voices[number];
            if voice.wait > 0 {
                voice.wait -= 1;
                return;
            }
            if voice.for_key && !voice.key_up {
                return;
            }
            if voice.for_plays.is_some_and(|plays| plays > 0) {
                return;
            }
            (voice.for_key, voice.for_plays, voice.deaf) = (false, None, false);
        }
        let first_kind = self.file.first_kind;
        for _ in 0..1024 {
            let Some(line) = self.line(at) else {
                self.voices[number].at = None;
                return;
            };
            at.step = at.step.wrapping_add(1);
            self.voices[number].at = Some(at);
            let [command, a, b, c] = line;
            let voice = &mut self.voices[number];
            match command & 0x3F {
                0x00 => {
                    voice.still();
                    if voice.stop(a, first_kind) {
                        return;
                    }
                }
                0x01 => {
                    // An interrupt from before this no longer counts.
                    voice.pending = false;
                    voice.started = !voice.on || voice.stopping;
                    voice.on = true;
                    voice.effects_on = a != 0 || first_kind;
                    voice.straight_on = false;
                }
                0x02 => {
                    voice.sweep = Slide::default();
                    voice.start = low3(line) as u32;
                }
                0x03 => voice.words = low(line),
                0x04 => {
                    // Setting a voice up straight on, the first kind takes no notice of a wait; the later ones go on in
                    // this tick, wait afterwards, and are back to one thing a tick.
                    if !(first_kind && voice.straight_on) {
                        voice.wait = low(line);
                        if !std::mem::take(&mut voice.straight_on) {
                            return;
                        }
                    }
                }
                0x05 | 0x10 => {
                    if command & 0x3F == 0x10 && voice.key_up {
                        voice.loops = None;
                        continue;
                    }
                    match voice.loops {
                        Some(0) => voice.loops = None,
                        Some(left) => {
                            voice.loops = Some(left - 1);
                            at.step = low(line);
                        }
                        None => {
                            voice.loops = a.checked_sub(1);
                            at.step = low(line);
                        }
                    }
                }
                0x06 | 0x15 => {
                    if command & 0x3F == 0x15 {
                        voice.back = at;
                    }
                    voice.loops = None;
                    at = self.macro_at(a, low(line));
                    self.voices[number].at = Some(at);
                }
                0x07 => {
                    voice.at = None;
                    return;
                }
                0x08 | 0x09 | 0x1F => {
                    let note = match command & 0x3F {
                        0x08 => voice.note.wrapping_add(a),
                        0x1F => voice.before.wrapping_add(a),
                        _ => a,
                    };
                    voice.pitch(period(note & 0x3F, i32::from(voice.detune) + i32::from(low(line) as i16)));
                    if !voice.straight_on {
                        return;
                    }
                }
                0x0A => voice.still(),
                0x0B => {
                    if voice.porta.by == 0 {
                        voice.slid = voice.period;
                    }
                    voice.porta = Slide { every: a, left: 1, by: (low(line) as i16).into() };
                }
                0x0C => {
                    voice.start_vibrato(a, c as i8);
                    if first_kind {
                        voice.heard = voice.period;
                    }
                }
                0x0D => voice.volume = (voice.loudness * 3).wrapping_add(c),
                0x0E => voice.volume = c,
                0x0F => {
                    voice.fade = Slide { every: b.saturating_add(1), left: b.saturating_add(1), by: a.into() };
                    voice.fade_to = c;
                }
                0x11 => {
                    let by = i32::from(low(line) as i16);
                    voice.start = voice.start.wrapping_add_signed(by) & 0xFF_FFFF;
                    // The first kind goes there and stays.
                    voice.sweep = Slide { every: if first_kind { 0 } else { a }, left: a, by };
                }
                0x12 => voice.words = voice.words.wrapping_add(low(line)),
                0x13 => {
                    if voice.stop(a, first_kind) {
                        return;
                    }
                }
                0x14 => {
                    if voice.key_up {
                        continue;
                    }
                    if c == 0 {
                        voice.for_key = true;
                    } else {
                        voice.loops = match voice.loops {
                            Some(0) => None,
                            Some(left) => Some(left - 1),
                            None => Some(c - 1),
                        };
                        if voice.loops.is_none() {
                            continue;
                        }
                        // Here again on the next tick.
                        at.step -= 1;
                        voice.at = Some(at);
                    }
                    return;
                }
                0x16 => {
                    at = voice.back;
                    voice.at = Some(at);
                }
                0x17 => {
                    voice.pitch(low(line));
                    if !voice.straight_on {
                        return;
                    }
                }
                0x18 => {
                    let on = low3(line);
                    voice.start = voice.start.wrapping_add_signed(on) & 0xFF_FFFF;
                    voice.words = voice.words.wrapping_sub((on >> 1) as u16);
                }
                0x19 => {
                    voice.sweep = Slide::default();
                    (voice.start, voice.words) = (0, 1);
                }
                0x1A => {
                    // The first kind waits for just one, whatever it's told, and a note is lost if that comes before the next tick.
                    voice.for_plays = Some(if first_kind { 1 } else { low(line).saturating_add(1) });
                    voice.deaf = first_kind;
                    voice.count_interrupt();
                    return;
                }
                0x1B => {
                    self.random = self.random.wrapping_mul(0x6255).wrapping_add(0x3619);
                    let note = (self.random >> 8) as u8 & 0x0F;
                    voice.pitch(period(voice.note.wrapping_add(note) & 0x3F, voice.detune.into()));
                    return;
                }
                0x1C => {
                    if voice.note > a {
                        at.step = low(line);
                    }
                }
                0x1D => {
                    if voice.volume > a {
                        at.step = low(line);
                    }
                }
                0x1E => {
                    voice.volume = (voice.loudness * 3).wrapping_add(c);
                    voice.pitch(period(voice.note.wrapping_add(a) & 0x3F, voice.detune.into()));
                    if !voice.straight_on {
                        return;
                    }
                }
                0x21 => {
                    let (note, loudness) = (voice.note, voice.loudness);
                    self.note(note, a, (b & 0x0F) | loudness << 4, c as i8);
                }
                // A signal to the program it plays for, and what later versions do to the samples themselves.
                _ => {}
            }
        }
    }

    /// Each voice's registers and whether it's on.
    pub fn registers(&self) -> [(Registers, bool); VOICES] {
        self.voices.map(|voice| (voice.shown, voice.on))
    }
}

fn period(note: u8, detune: i32) -> u16 {
    let plain = i32::from(PERIODS[usize::from(note & 0x3F)]);
    if detune == 0 { plain as u16 } else { ((plain * (256 + detune)) >> 8) as u16 }
}

impl Voice {
    fn silence(&mut self) {
        self.at = None;
        self.on = false;
    }

    fn still(&mut self) {
        self.porta = Slide::default();
        self.vibrato = Slide::default();
        self.vibrato_at = 0;
        self.fade = Slide::default();
        self.sweep = Slide::default();
    }

    /// Turns the voice off: now, or for a macro of the newer kind as the next tick begins. True if it waits for that,
    /// which the first kind of TFMX doesn't: there it's on again before the chip has noticed.
    fn stop(&mut self, newer: u8, first_kind: bool) -> bool {
        self.straight_on = newer != 0;
        self.stopping = self.straight_on && !first_kind;
        self.on &= self.straight_on;
        self.stopping
    }

    fn start_vibrato(&mut self, half: u8, by: i8) {
        self.vibrato = Slide { every: half, left: half / 2, by: by.into() };
        self.vibrato_at = 0;
    }

    fn pitch(&mut self, period: u16) {
        self.period = period;
        if self.porta.by == 0 {
            self.slid = period;
            self.heard = period;
        }
    }

    /// The channel's interrupts for a tick, one as each time through the sample begins.
    fn clock(&mut self, length: f64) {
        if !self.on {
            return;
        }
        let each = |voice: &Voice| f64::from(if voice.shown.words == 0 { 0x1_0000 } else { u32::from(voice.shown.words) }) * 2.0;
        if self.started {
            self.started = false;
            self.left = each(self);
            self.interrupt();
        }
        self.left -= length * CLOCK / f64::from(self.shown.period.max(113));
        while self.left <= 0.0 {
            self.left += each(self);
            self.interrupt();
        }
    }

    fn interrupt(&mut self) {
        self.pending = true;
        self.count_interrupt();
    }

    /// One waited for has come, if any has since the last: they don't add up while nobody waits.
    fn count_interrupt(&mut self) {
        if self.pending && let Some(plays) = self.for_plays && plays > 0 {
            self.pending = false;
            self.for_plays = Some(plays - 1);
        }
    }

    /// What goes on by itself, a tick of it.
    fn effects(&mut self) {
        if self.sweep.every > 0 {
            self.start = self.start.wrapping_add_signed(self.sweep.by) & 0xFF_FFFF;
            self.sweep.left -= 1;
            if self.sweep.left == 0 {
                self.sweep.left = self.sweep.every;
                self.sweep.by = -self.sweep.by;
            }
        }
        let mut shown = self.period;
        if self.vibrato.every > 0 {
            self.vibrato_at += self.vibrato.by;
            shown = ((i32::from(self.period) * (2048 + self.vibrato_at)) >> 11) as u16;
            self.vibrato.left = self.vibrato.left.wrapping_sub(1);
            if self.vibrato.left == 0 {
                self.vibrato.left = self.vibrato.every;
                self.vibrato.by = -self.vibrato.by;
            }
        }
        if self.porta.by != 0 {
            self.porta.left = self.porta.left.saturating_sub(1);
            if self.porta.left == 0 {
                self.porta.left = self.porta.every;
                let (from, to) = (i32::from(self.slid), i32::from(self.period));
                let step = |by: i32| ((from as u32 * u32::from((256 + by) as u16)) >> 8 & 0x7FF) as i32;
                let next = if from > to { step(-self.porta.by).max(to) } else { step(self.porta.by).min(to) };
                self.slid = next as u16;
                if next == to {
                    self.porta.by = 0;
                }
            }
            shown = self.slid;
        }
        if self.fade.every > 1 {
            self.fade.left = self.fade.left.saturating_sub(1);
            if self.fade.left == 0 {
                self.fade.left = self.fade.every;
                let (now, by, to) = (i32::from(self.volume), self.fade.by, i32::from(self.fade_to));
                self.volume = if now > to { (now - by).max(to) } else { (now + by).min(to) } as u8;
                if self.volume == self.fade_to {
                    self.fade.every = 0;
                }
            }
        }
        self.heard = shown;
    }
}

impl Engine for Sequencer {
    fn tick(&mut self, out: &mut Vec<Write>) -> Option<f64> {
        if self.over {
            if !self.looping {
                return None;
            }
            self.over = false;
        }
        let length = self.stretch / (f64::from(self.beats) * PER_BEAT);
        self.out.clear();
        for number in 0..VOICES {
            let counted = number < if self.seven { VOICES } else { 4 };
            if counted && !self.file.first_kind {
                self.slide_master();
            }
            let was = self.voices[number];
            let stopped = self.voices[number].stopping;
            if std::mem::take(&mut self.voices[number].stopping) {
                self.voices[number].on = false;
            }
            // In the first kind of TFMX what goes on by itself comes first, and the volume with it; in the later ones after
            // the macro, but not while the voice is being set up, nor in the tick that turns it on.
            let master = u32::from(self.master);
            let loud = |voice: &Voice| (u32::from(voice.volume) * master / 64) as u8;
            let mut volume = 0;
            if self.file.first_kind {
                let on = self.voices[number].effects_on;
                if on {
                    self.voices[number].effects();
                }
                volume = if on { loud(&self.voices[number]) } else { was.shown.volume };
                if counted && on {
                    self.slide_master();
                }
            }
            self.play_macro(number);
            let voice = &mut self.voices[number];
            if !self.file.first_kind {
                if voice.effects_on {
                    voice.effects();
                }
                volume = loud(voice);
            }
            voice.lock = voice.lock.saturating_sub(1);
            voice.effects_on = true;
            voice.shown = Registers { start: voice.start, words: voice.words, period: voice.heard, volume };
            let restarted = voice.started && stopped;
            voice.clock(length);
            let reg = (number as u16) << 4;
            let mut write = |n: u16, val: u8| out.push(Write { at: 0.0, chip: 0, reg: reg + n, val });
            // Off comes first, so that one started again starts from its beginning.
            if was.on && (!voice.on || restarted) {
                write(8, 0);
            }
            if voice.shown != was.shown {
                let [_, high, mid, low] = voice.shown.start.to_be_bytes();
                let ([words, words_low], [period, period_low]) = (voice.shown.words.to_be_bytes(), voice.shown.period.to_be_bytes());
                for (n, val) in [high, mid, low, words, words_low, period, period_low, voice.shown.volume].into_iter().enumerate() {
                    write(n as u16, val);
                }
            }
            if voice.on && (!was.on || restarted) {
                write(8, 1);
            }
        }
        self.play_tracks();
        Some(length)
    }

    fn restart(&mut self) {
        self.begin();
    }

    fn set_looping(&mut self, on: bool) {
        self.looping = on;
    }
}

/// The Amiga's sound channels, eight of them: each goes over the samples again and again, taking its place and length
/// afresh each time round.
struct Paula {
    samples: Arc<[u8]>,
    channels: [Channel; VOICES],
}

#[derive(Clone, Copy, Default)]
struct Channel {
    bytes: [u8; 8],
    set: Registers,
    on: bool,
    /// Where it is now, how many bytes are left, and how far into this one it is.
    at: u32,
    left: u32,
    into: f64,
    level: f32,
}

impl Channel {
    fn again(&mut self) {
        self.at = self.set.start;
        self.left = if self.set.words == 0 { 0x2_0000 } else { u32::from(self.set.words) * 2 };
    }
}

impl Paula {
    fn new(samples: Arc<[u8]>) -> Paula {
        Paula { samples, channels: [Channel::default(); VOICES] }
    }
}

impl SoundChip for Paula {
    fn name(&self) -> &'static str {
        "Paula"
    }

    fn reset(&mut self) {
        self.channels = [Channel::default(); VOICES];
    }

    fn write(&mut self, register: u16, value: u8) {
        let Some(channel) = self.channels.get_mut(usize::from(register >> 4)) else { return };
        match register & 15 {
            n @ 0..=7 => {
                channel.bytes[usize::from(n)] = value;
                let [a, b, c, d, e, f, g, volume] = channel.bytes;
                // The last of them brings them all in.
                if n == 7 {
                    channel.set = Registers { start: u32::from_be_bytes([0, a, b, c]), words: u16::from_be_bytes([d, e]), period: u16::from_be_bytes([f, g]), volume };
                }
            }
            8 => {
                if value != 0 && !channel.on {
                    channel.again();
                    channel.into = 0.0;
                }
                channel.on = value != 0;
            }
            _ => {}
        }
    }

    fn render(&mut self, out: &mut [f32], rate: u32) {
        for (number, channel) in self.channels.iter_mut().enumerate() {
            channel.level = 0.0;
            if !channel.on || channel.set.period == 0 {
                continue;
            }
            // The outer two on the left, the inner two on the right, and what's mixed into the fourth on its side.
            let side = usize::from(number == 1 || number == 2);
            let gain = f32::from(channel.set.volume.min(64)) / 64.0 / 128.0 * 0.4;
            let step = CLOCK / f64::from(channel.set.period.max(113)) / f64::from(rate);
            for frame in out.as_chunks_mut::<2>().0 {
                // Each frame is what the channel gave during it, a byte at a time for as long as it lasted.
                let (mut left, mut sum) = (step, 0.0f64);
                while left > 0.0 {
                    let byte = f64::from(self.samples.get(channel.at as usize).copied().unwrap_or(0) as i8);
                    let part = left.min(1.0 - channel.into);
                    sum += byte * part;
                    left -= part;
                    channel.into += part;
                    if channel.into >= 1.0 - 1e-9 {
                        channel.into = 0.0;
                        channel.at += 1;
                        channel.left -= 1;
                        if channel.left == 0 {
                            channel.again();
                        }
                    }
                }
                let value = (sum / step) as f32 * gain;
                channel.level = channel.level.max(value.abs() / 0.4);
                frame[side] += value;
            }
        }
    }

    fn levels(&self) -> Vec<f32> {
        self.channels.iter().map(|channel| channel.level).collect()
    }
}

#[cfg(test)]
#[path = "tfmx_tests.rs"]
mod tests;

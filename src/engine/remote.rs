//! The window's end of the engine: it sends orders, songs and instruments, and reads how things are going. `render`
//! runs the same engine with no speakers, for an export.

use super::command::Command;
use super::handover::{Giver, handover};
use super::instrument::{Control, Part};
use super::lately::Lately;
use super::live::{Lines, lines};
use super::player::{Ends, Engine, Rack};
use super::ring::{Receiver, Sender, Words, ring};
use super::song::{Song, SongData, Tick};
use super::{MAX_BLOCK, MAX_PARTS};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// What the sound thread says of itself, for the window to read whenever it likes. Each is right on its own; they
/// aren't all from the same moment.
#[derive(Default)]
pub struct Status {
    tick: AtomicU64,
    playing: AtomicBool,
    voices: AtomicUsize,
    peak: AtomicU32,
    lately: Lately,
}

impl Status {
    /// What's just been made, for a window to draw.
    pub(super) fn made(&self, left: &[f32], right: &[f32]) {
        self.lately.add(left, right);
    }

    pub(super) fn tell(&self, tick: f64, playing: bool, voices: usize, peak: f32) {
        self.tick.store(tick.to_bits(), Ordering::Relaxed);
        self.playing.store(playing, Ordering::Relaxed);
        self.voices.store(voices, Ordering::Relaxed);
        self.peak.store(peak.to_bits(), Ordering::Relaxed);
    }
}

/// What the song's doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Going {
    #[default]
    Stopped,
    CountIn,
    Playing,
}

/// Where the song is at a moment, told at the start of each block from the speakers and wherever it jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// When that part of it is heard, by `live::now`.
    pub heard: u64,
    /// The sample of the song, or in a count-in, the samples left of it.
    pub at: u64,
    /// The tick, or where it'll begin.
    pub tick: f64,
    pub going: Going,
    /// It doesn't follow on from the last: it's begun, stopped, gone round its loop or been moved.
    pub jumped: bool,
}

impl Place {
    pub(super) fn pack(self) -> Words {
        [self.heard << 8 | self.going as u64 | u64::from(self.jumped) << 2, self.at, self.tick.to_bits()]
    }

    fn unpack([first, at, tick]: Words) -> Place {
        let going = [Going::Stopped, Going::CountIn, Going::Playing][(first & 3).min(2) as usize];
        Place { heard: first >> 8, at, tick: f64::from_bits(tick), going, jumped: first & 4 != 0 }
    }
}

/// How long one measured key took, in billionths of a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Answer {
    /// Who played it: 0 is the window, and a MIDI keyboard has its `Live::number`.
    pub from: u8,
    /// The stamp it was sent with.
    pub stamp: u64,
    /// From the key to the system asking for the block that holds its note.
    pub wait: u64,
    /// From then until it's heard, as the system reports it.
    pub delay: u64,
}

/// An answer's delay shares its place in the ring with who played the note, in the top byte.
pub(super) const MOST_DELAY: u64 = (1 << 56) - 1;

pub struct Remote {
    lines: Lines,
    commands: Sender,
    answers: Receiver,
    places: Receiver,
    songs: Giver<Song>,
    racks: Giver<Rack>,
    status: Arc<Status>,
    rate: u32,
}

fn rack(mut parts: Vec<Part>, rate: u32) -> Rack {
    parts.truncate(MAX_PARTS);
    for part in &mut parts {
        part.instrument.set_rate(f64::from(rate));
    }
    Rack(parts)
}

/// An engine with these instruments and no song yet, and its remote.
pub fn engine(parts: Vec<Part>, rate: u32) -> (Engine, Remote) {
    let rate = rate.max(1);
    let (commands, to_obey) = ring(1024);
    let (to_answer, answers) = ring(256);
    // Half a minute of the usual blocks, for a window that's been held up.
    let (to_place, places) = ring(4096);
    let (songs, songs_in) = handover();
    let (racks, racks_in) = handover();
    let status = Arc::new(Status::default());
    let (lines, keyboards) = lines();
    let ends = Ends { commands: to_obey, keyboards, answers: to_answer, places: to_place, songs: songs_in, racks: racks_in, status: status.clone() };
    let engine = Engine::new(Song::new(&SongData::default(), rate), rack(parts, rate), rate, ends);
    (engine, Remote { lines, commands, answers, places, songs, racks, status, rate })
}

/// The orders say whether there was room to send them: there always is while the speakers are running.
impl Remote {
    /// Plays this song from now on. If one's playing, it carries on from the same place, so an edit can be heard
    /// at once; to begin another song, `seek` after this.
    pub fn set_song(&self, song: &SongData) {
        self.songs.give(Box::new(Song::new(song, self.rate)));
    }

    /// Changes the instruments. Notes sounding fade out.
    pub fn set_parts(&self, parts: Vec<Part>) {
        self.racks.give(Box::new(rack(parts, self.rate)));
    }

    /// Either or both of these at once, all made before any is handed over, so that they're taken together.
    pub fn set_both(&self, parts: Option<Vec<Part>>, song: Option<&SongData>) {
        let rack = parts.map(|parts| Box::new(rack(parts, self.rate)));
        let song = song.map(|song| Box::new(Song::new(song, self.rate)));
        if let Some(rack) = rack {
            self.racks.give(rack);
        }
        if let Some(song) = song {
            self.songs.give(song);
        }
    }

    /// Frees songs and instruments the engine has done with. To be called each frame while it plays.
    pub fn tidy(&self) {
        self.songs.tidy();
        self.racks.tidy();
    }

    /// Where a MIDI keyboard gets its own road to the engine.
    pub fn lines(&self) -> Lines {
        self.lines.clone()
    }

    fn send(&mut self, command: Command) -> bool {
        self.commands.push(command.pack())
    }

    pub fn play(&mut self) -> bool {
        self.send(Command::Play)
    }

    /// Counts in, and then plays: see `Command::CountIn`.
    pub fn count_in(&mut self, part: u8, (bar, beat): (u8, u8), whole: u64, each: u32, first: u32) -> bool {
        self.send(Command::CountIn { part, bar, beat, whole, each, first })
    }

    pub fn stop(&mut self) -> bool {
        self.send(Command::Stop)
    }

    pub fn seek(&mut self, tick: Tick) -> bool {
        self.send(Command::Seek(tick))
    }

    pub fn set_loop(&mut self, between: Option<(Tick, Tick)>) -> bool {
        self.send(between.map_or(Command::NoLoop, |(from, to)| Command::Loop(from, to)))
    }

    pub fn note_on(&mut self, part: u8, key: u8, velocity: u8) -> bool {
        self.send(Command::NoteOn { part, key, velocity, stamp: 0 })
    }

    /// A live note whose delay is wanted: it comes back from `answer`. `stamp` is now, on the speakers' clock.
    pub fn note_on_measured(&mut self, part: u8, key: u8, velocity: u8, stamp: u64) -> bool {
        self.send(Command::NoteOn { part, key, velocity, stamp: stamp.max(1) })
    }

    pub fn note_off(&mut self, part: u8, key: u8) -> bool {
        self.send(Command::NoteOff { part, key })
    }

    pub fn control(&mut self, part: u8, control: Control) -> bool {
        self.send(Command::Control { part, control })
    }

    pub fn level(&mut self, part: u8, level: f32) -> bool {
        self.send(Command::Level(part, level))
    }

    pub fn pan(&mut self, part: u8, pan: f32) -> bool {
        self.send(Command::Pan(part, pan))
    }

    pub fn mute(&mut self, part: u8, on: bool) -> bool {
        self.send(Command::Mute(part, on))
    }

    pub fn master_level(&mut self, level: f32) -> bool {
        self.send(Command::MasterLevel(level))
    }

    /// Stops the song, fades out every note at once, and lets every pedal go.
    pub fn panic(&mut self) -> bool {
        self.send(Command::Panic)
    }

    /// The next measured key's answer, if there is one.
    pub fn answer(&mut self) -> Option<Answer> {
        self.answers.pop().map(|[stamp, wait, delay]| Answer { from: (delay >> 56) as u8, stamp, wait, delay: delay & MOST_DELAY })
    }

    /// The next of the places the song has been told to be at, if there is one.
    pub fn place(&mut self) -> Option<Place> {
        self.places.pop().map(Place::unpack)
    }

    /// The speakers' samples in a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Where the song has got to, in ticks.
    pub fn position(&self) -> f64 {
        f64::from_bits(self.status.tick.load(Ordering::Relaxed))
    }

    pub fn playing(&self) -> bool {
        self.status.playing.load(Ordering::Relaxed)
    }

    pub fn voices(&self) -> usize {
        self.status.voices.load(Ordering::Relaxed)
    }

    /// The loudest sample of the last block, 0 to 1.
    pub fn peak(&self) -> f32 {
        f32::from_bits(self.status.peak.load(Ordering::Relaxed))
    }

    /// The newest samples made, both sides together, to draw: up to `lately::KEPT`, with silence before them.
    pub fn lately(&self, out: &mut [f32]) {
        self.status.lately.read(out);
    }
}

/// The longest a song's last notes are waited for when it's written out.
const LONGEST_TAIL: u64 = 10;

/// A whole song as sound (left and right), with its last notes left to die away: what's heard, for a file.
pub fn render(song: &SongData, parts: Vec<Part>, rate: u32) -> (Vec<f32>, Vec<f32>) {
    render_in_blocks(song, parts, rate, MAX_BLOCK)
}

pub(super) fn render_in_blocks(song: &SongData, parts: Vec<Part>, rate: u32, block: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut engine, mut remote) = engine(parts, rate);
    remote.set_song(song);
    remote.play();
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut tail = 0;
    loop {
        let from = left.len();
        left.resize(from + block, 0.0);
        right.resize(from + block, 0.0);
        engine.render(&mut left[from..], &mut right[from..]);
        if !engine.playing() {
            tail += block as u64;
            if engine.silent() || tail > LONGEST_TAIL * u64::from(rate) {
                break;
            }
        }
    }
    // The silence at the end of the last block isn't the song's, though a rest at the song's own end is.
    let end = Song::new(song, rate).end as usize;
    let sounds = left.iter().zip(&right).rposition(|(l, r)| *l != 0.0 || *r != 0.0).map_or(0, |i| i + 1);
    left.truncate(sounds.max(end));
    right.truncate(sounds.max(end));
    (left, right)
}

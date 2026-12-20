//! A MIDI song played by the sound engine just as it's written: each note at its exact time and for its exact length,
//! not moved to a module's rows or left out for want of tracks. The instruments are the chosen SoundFont's, played
//! whole, or the ones Limoniter makes (`midi_play::sounds`).
//!
//! The engine has a part for each MIDI channel, since controllers belong to channels. Tracks are switched off by
//! leaving their notes out, so a channel two tracks share keeps the volume and the sound either of them set.

use crate::audio_out::Length;
use crate::engine::instrument::{Control, Part};
use crate::engine::player::Engine;
use crate::engine::remote::{self, Remote};
use crate::engine::song::{ControlData, NoteData, Song, SongData, TempoMap, Tick, USUAL_TEMPO};
use crate::engine::MAX_PARTS;
use crate::midi_doc::{MidiSong, What, meta};
use crate::midi_file::Division;
use crate::midi_song::Choices;
use std::sync::{Arc, Mutex, PoisonError};

pub mod sounds;
pub mod studio;

/// Something to switch off or hear alone: a track, or for a song that's all in one track, a channel of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub track: usize,
    pub channel: Option<u8>,
    pub name: String,
    pub mute: bool,
    pub solo: bool,
}

/// The rows of a song: the tracks with notes, or the channels if that's only one.
pub fn rows(song: &MidiSong) -> Vec<Row> {
    use crate::i18n::{tf, tr};
    let with_notes: Vec<usize> = (0..song.tracks.len()).filter(|&t| !song.tracks[t].notes.is_empty()).collect();
    let row = |track, channel, name| Row { track, channel, name, mute: false, solo: false };
    if let [only] = with_notes[..] {
        let channels = song.tracks[only].notes.iter().fold(0u16, |all, n| all | 1 << n.channel);
        return (0..16u8)
            .filter(|c| channels & 1 << c != 0)
            .map(|c| row(only, Some(c), if c == DRUMS { tr("Channel 10 (drums)").to_string() } else { tf!("Channel {}", c + 1) }))
            .collect();
    }
    with_notes
        .into_iter()
        .map(|t| {
            let name = song.tracks[t].name();
            row(t, None, if name.is_empty() { tf!("Track {}", t + 1) } else { name })
        })
        .collect()
}

/// Whether each row is silent: it's off, or others are to be heard alone.
pub fn silent(rows: &[Row]) -> Vec<bool> {
    let alone = rows.iter().any(|r| r.solo);
    rows.iter().map(|r| r.mute || (alone && !r.solo)).collect()
}

/// The channel General MIDI keeps for drums, counting from 0.
const DRUMS: u8 = 9;

/// The engine's part for a track's channel. A song for more than one port has sixteen channels on each, and the engine
/// has room for four ports; more share them.
struct Ports {
    /// For each track.
    first: Vec<u8>,
}

impl Ports {
    fn new(song: &MidiSong) -> Ports {
        let mut seen: Vec<u8> = Vec::new();
        let first = song
            .tracks
            .iter()
            .map(|track| {
                let port = track.others.iter().find_map(|r| meta(&r.bytes).filter(|(kind, data)| *kind == 0x21 && !data.is_empty())).map_or(0, |(_, data)| data[0]);
                let i = seen.iter().position(|p| *p == port).unwrap_or_else(|| {
                    seen.push(port);
                    seen.len() - 1
                });
                (i % (MAX_PARTS / 16)) as u8 * 16
            })
            .collect();
        Ports { first }
    }

    fn part(&self, track: usize, channel: u8) -> u8 {
        self.first[track] + channel
    }
}

fn tick(at: u64) -> Tick {
    Tick::try_from(at).unwrap_or(Tick::MAX)
}

/// A song as the engine takes it, with the notes of the tracks and channels that are to be heard.
pub fn song_data(song: &MidiSong, heard: impl Fn(usize, u8) -> bool) -> SongData {
    let (mut data, _) = everything(song);
    let mut from = 0;
    for (t, track) in song.tracks.iter().enumerate() {
        // The notes went in track by track: the ones not to be heard go now that every end is known.
        for n in &track.notes {
            if !heard(t, n.channel) {
                data.notes[from].velocity = 0;
            }
            from += 1;
        }
    }
    data.notes.retain(|n| n.velocity > 0);
    data
}

/// How far into the whole each track begins: only a type 2 file's, whose tracks are songs of their own, aren't all 0.
pub fn offsets(song: &MidiSong) -> Vec<u64> {
    let mut at = 0;
    song.tracks
        .iter()
        .map(|track| {
            let begins = at;
            if song.format == 2 {
                at += track.last_tick();
            }
            begins
        })
        .collect()
}

/// The ticks in a beat as the engine counts them, and the tempo if the file's own tempos don't count.
pub fn beat_of(song: &MidiSong) -> (u32, Option<u32>) {
    match song.division() {
        Division::Ticks(beat) => (u32::from(beat), None),
        // Timed in film frames: a "beat" of a second, whatever tempo the file gives. 29.97 is 30 frames in 1.001 s.
        Division::Smpte { fps, ticks } => {
            let frames = fps.round() as u32;
            (frames * u32::from(ticks), Some(if fps.fract() > 0.0 { 1_001_000 } else { 1_000_000 }))
        }
    }
}

/// Where each tick of a song falls, with so many samples to the second.
pub fn tempo_map(song: &MidiSong, rate: u32) -> TempoMap {
    let (beat, _) = beat_of(song);
    TempoMap::new(beat, &tempos(song), rate)
}

fn tempos(song: &MidiSong) -> Vec<(Tick, u32)> {
    if let (_, Some(fixed)) = beat_of(song) {
        return vec![(0, fixed)];
    }
    let mut all = Vec::new();
    for (track, offset) in song.tracks.iter().zip(offsets(song)) {
        // A type 2 file's tracks are songs of their own, played one after another, each with its own tempo.
        if song.format == 2 {
            all.push((tick(offset), USUAL_TEMPO));
        }
        all.extend(track.points.iter().filter_map(|p| match p.what {
            What::Tempo(beat) if beat > 0 => Some((tick(offset + p.at.tick), beat)),
            _ => None,
        }));
    }
    all
}

/// A song with all its notes, track by track in the order the tracks have them, and then their controllers likewise.
fn everything(song: &MidiSong) -> (SongData, Ports) {
    let ports = Ports::new(song);
    let mut data = SongData { beat: beat_of(song).0, tempos: tempos(song), ..SongData::default() };
    let mut unended = Vec::new();
    for ((t, track), offset) in song.tracks.iter().enumerate().zip(offsets(song)) {
        for p in &track.points {
            if let What::Control { channel, control } = p.what {
                data.controls.push(ControlData { part: ports.part(t, channel), tick: tick(offset + p.at.tick), control });
            }
        }
        for n in &track.notes {
            let start = tick(offset + n.start.tick);
            let length = n.end.map(|e| tick(e.at.tick - n.start.tick).min(Tick::MAX - start));
            if length.is_none() {
                unended.push((data.notes.len(), t));
            }
            data.notes.push(NoteData { part: ports.part(t, n.channel), key: n.key, velocity: n.velocity, start, length: length.unwrap_or(0) });
        }
        data.end = data.end.max(tick(offset + track.last_tick()));
    }
    if !unended.is_empty() {
        end_the_unended(song, &ports, &mut data, &unended);
    }
    (data, ports)
}

/// A note its track never ends stops at whatever would stop it on a synthesizer: its key struck again or let go by
/// another track, or all the channel's notes told to stop. Failing that, it's held to the end of the song.
fn end_the_unended(song: &MidiSong, ports: &Ports, data: &mut SongData, unended: &[(usize, usize)]) {
    let mut strikes: Vec<(u8, u8, Tick)> = data.notes.iter().map(|n| (n.part, n.key, n.start)).collect();
    let mut offset = 0;
    for (t, track) in song.tracks.iter().enumerate() {
        for r in &track.others {
            if let [status @ 0x80..=0x9F, key, _] = r.bytes[..] {
                strikes.push((ports.part(t, status & 15), key, tick(offset + r.at.tick)));
            }
        }
        if song.format == 2 {
            offset += track.last_tick();
        }
    }
    strikes.sort_unstable();
    let mut stops: Vec<(u8, Tick)> = data.controls.iter().filter(|c| matches!(c.control, Control::Controller(120 | 123..=127, _))).map(|c| (c.part, c.tick)).collect();
    stops.sort_unstable();
    let end = data.end;
    for &(i, _) in unended {
        let n = &mut data.notes[i];
        let strike = strikes.get(strikes.partition_point(|s| *s <= (n.part, n.key, n.start))).filter(|s| (s.0, s.1) == (n.part, n.key)).map(|s| s.2);
        let stop = stops.get(stops.partition_point(|s| *s <= (n.part, n.start))).filter(|s| s.0 == n.part).map(|s| s.1);
        n.length = strike.into_iter().chain(stop).min().unwrap_or(end).saturating_sub(n.start);
    }
}

/// A song playing, or being written to a file.
pub struct Player {
    engine: Engine,
    remote: Remote,
    song: MidiSong,
    /// The channels chosen in Import options, a bit for each.
    channels: u16,
    rows: Vec<Row>,
    /// The instruments of a SoundFont that's still being read. Until it has been, Limoniter's own play.
    late: Option<Arc<Mutex<Option<Vec<Part>>>>>,
    tempo: TempoMap,
    rate: u32,
    end_tick: Tick,
    /// In samples.
    end: u64,
    /// Where it's to play from, asked for and not yet begun.
    asked: Option<u64>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Player {
    /// With `live`, a big SoundFont isn't waited for: the song plays meanwhile, and its sounds come in when it's ready.
    pub fn new(song: MidiSong, choices: &Choices, rate: u32, live: bool) -> Result<Player, String> {
        let channels = choices.options.channels;
        let data = song_data(&song, |_, c| channels & 1 << c != 0);
        if data.notes.is_empty() {
            return Err(crate::i18n::tr("There are no notes to play in this MIDI file with these choices.").into());
        }
        let made = Song::new(&data, rate);
        let reading = choices.soundfont.as_ref().map(|p| crate::midi_song::load_apart(p));
        let (mut font, mut late) = (None, None);
        if let Some(reading) = reading {
            if live && reading.get().is_none() {
                let put = Arc::new(Mutex::new(None));
                late = Some(put.clone());
                let data = data.clone();
                std::thread::spawn(move || {
                    if let Ok(bank) = reading.wait() {
                        let parts = sounds::parts(&Song::new(&data, rate), Some(bank), DRUMS);
                        *put.lock().unwrap_or_else(PoisonError::into_inner) = Some(parts);
                    }
                });
            } else {
                font = reading.wait().clone().ok();
            }
        }
        let parts: Vec<Part> = sounds::parts(&made, font.as_ref(), DRUMS);
        let (engine, mut remote) = remote::engine(parts, rate);
        remote.set_song(&data);
        remote.play();
        let end_tick = data.notes.iter().map(|n| n.start.saturating_add(n.length)).fold(data.end, Tick::max);
        let rows = rows(&song);
        Ok(Player { engine, remote, song, channels, rows, late, tempo: made.tempo, rate, end_tick, end: made.end, asked: Some(0), left: Vec::new(), right: Vec::new() })
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Switches rows on and off as it plays.
    pub fn set_rows(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.heard_again();
    }

    /// The same, from what `silent` gave.
    pub fn set_silent(&mut self, silent: &[bool]) {
        for (row, &off) in self.rows.iter_mut().zip(silent) {
            (row.mute, row.solo) = (off, false);
        }
        self.heard_again();
    }

    fn heard_again(&mut self) {
        let off: Vec<(usize, Option<u8>)> = self.rows.iter().zip(silent(&self.rows)).filter(|(_, off)| *off).map(|(r, _)| (r.track, r.channel)).collect();
        let channels = self.channels;
        let data = song_data(&self.song, |t, c| channels & 1 << c != 0 && !off.iter().any(|(track, channel)| *track == t && channel.is_none_or(|only| only == c)));
        self.remote.set_song(&data);
    }

    /// Stereo, left and right one after the other.
    pub fn render(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        if frames == 0 {
            return;
        }
        // This is the sound's own thread, so it never waits.
        if let Some(parts) = self.late.as_ref().and_then(|late| late.try_lock().ok()?.take()) {
            self.remote.set_parts(parts);
            self.late = None;
        }
        self.left.resize(frames, 0.0);
        self.right.resize(frames, 0.0);
        self.engine.render(&mut self.left, &mut self.right);
        self.asked = None;
        for ((frame, l), r) in out.as_chunks_mut::<2>().0.iter_mut().zip(&self.left).zip(&self.right) {
            *frame = [*l, *r];
        }
    }

    /// Seconds into the song.
    pub fn time(&self) -> f64 {
        self.asked.unwrap_or(self.engine.at()).min(self.end) as f64 / f64::from(self.rate)
    }

    pub fn seconds(&self) -> f64 {
        self.end as f64 / f64::from(self.rate)
    }

    /// Whether it's over, its last note's dying away included.
    pub fn ended(&self) -> bool {
        self.asked.is_none() && !self.engine.playing() && self.engine.silent()
    }

    /// Plays from a time.
    pub fn seek(&mut self, seconds: f64) {
        let tick = self.tempo.tick_begun((seconds.max(0.0) * f64::from(self.rate)) as u64).min(self.end_tick);
        self.asked = Some(self.tempo.sample(tick));
        self.remote.seek(tick);
        self.remote.play();
    }

    pub fn set_looping(&mut self, on: bool) {
        self.remote.set_loop(on.then_some((0, self.end_tick)));
    }
}

/// Whether these bytes are a MIDI file that's to be played as written, and not as the module it's made into.
pub fn plays(bytes: &[u8]) -> bool {
    crate::midi_file::looks_like(bytes) && !crate::midi_song::chosen().as_module
}

/// `live` is for one that's to be heard now: see `Player::new`.
pub fn open(bytes: &[u8], rate: u32, live: bool) -> Result<Player, String> {
    Player::new(MidiSong::read(bytes)?, &crate::midi_song::chosen(), rate, live)
}

/// The whole song as sound, for a file: once, a number of times, or for some seconds, and never longer than `longest`.
pub fn render(mut player: Player, silent: &[bool], length: Length, longest: f64) -> Vec<f32> {
    if silent.contains(&true) {
        player.set_silent(silent);
    }
    let frames = |seconds: f64| (seconds * f64::from(player.rate)).round() as usize;
    let most = frames(match length {
        Length::Seconds(t) => t.clamp(0.1, longest),
        _ => longest,
    });
    // Looping stops just after its last turn, so the last time round ends as the song does, its notes dying away.
    let turns = match length {
        Length::Loops(n) => n.max(1) as usize - 1,
        Length::Seconds(_) => usize::MAX,
        Length::Once => 0,
    };
    let mut looping = turns > 0 && player.end > 0;
    player.set_looping(looping);
    let last_turn = turns.saturating_mul(player.tempo.sample(player.end_tick) as usize);
    let mut out: Vec<f32> = Vec::new();
    while out.len() / 2 < most && !player.ended() {
        let done = out.len() / 2;
        if looping && done > last_turn {
            looping = false;
            player.set_looping(false);
        }
        let until = if looping && last_turn < done + BLOCK { last_turn + 1 - done } else { BLOCK };
        out.resize((done + until.min(most - done)) * 2, 0.0);
        player.render(&mut out[done * 2..]);
    }
    // The silence at the end of the last block isn't the song's, though a rest at its own end is.
    let whole = (last_turn.saturating_add(player.end as usize)).min(most);
    let sounds = out.iter().rposition(|s| *s != 0.0).map_or(0, |i| i / 2 + 1);
    if length == Length::Once || matches!(length, Length::Loops(_)) {
        out.truncate(sounds.max(whole) * 2);
    }
    out
}

const BLOCK: usize = 4096;

#[cfg(test)]
mod tests;

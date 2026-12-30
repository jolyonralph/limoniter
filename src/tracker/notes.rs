//! A module's notes as the piano roll has them: the player goes through the song with no sound made, and what each of
//! its channels does is written down as notes, volumes, pans and bends. Each instrument has a track, and another where
//! two of its notes sound together and only one of them slides, since MIDI's controllers are a whole channel's. The
//! instruments go along (`midi_doc::sampled`), so that it sounds as the module does.
//!
//! An arpeggio and a sample begun part of the way in have nothing in MIDI that they could be, and are told of.

use super::{Channel, Player, TICK_SECONDS};
use crate::i18n::{tf, tr};
use crate::midi_doc::MidiSong;
use crate::midi_doc::sampled::{SHIFT, Sampled};
use crate::midi_doc::setup::Instrument;
use crate::tracker::doc::Module;
use crate::tracker::{Format, Fx, Loop, Song};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Ticks to a crotchet: the steps of every common speed are whole numbers of them.
const BEAT: u32 = 960;
/// A song that goes on for longer than this many rows is one that never ends.
const MOST_ROWS: usize = 1 << 17;
/// The most tracks made: the engine has this many parts, and one for pads.
const MOST_TRACKS: usize = 62;

/// Something that changes while a note sounds, with when, in rows from the beginning.
type Changes<T> = Vec<(f64, T)>;

#[derive(Debug)]
struct Note {
    channel: usize,
    /// From 1.
    instrument: usize,
    key: u8,
    start: f64,
    /// When it's let go, and when its sound is over.
    end: f64,
    gone: f64,
    /// It has an envelope that would go on after its end, but it's stopped there.
    stopped: bool,
    /// How loud it is, as an amplitude from 0 to 1.
    volume: Changes<f32>,
    /// 0 to 255.
    pan: Changes<u8>,
    /// Semitones from the key.
    bend: Changes<f64>,
}

impl Note {
    fn peak(&self) -> f32 {
        self.volume.iter().fold(0.0, |a, (_, v)| a.max(*v))
    }

    /// Whether nothing about it changes but its end, so that others may sound on the same channel.
    fn is_plain(&self) -> bool {
        !self.stopped && self.volume.len() == 1 && self.pan.len() == 1 && self.bend.len() == 1
    }
}

/// What can't be had, or is had another way.
#[derive(Debug, Default)]
struct Told {
    arpeggios: usize,
    offsets: usize,
    again: usize,
    /// Notes whose envelopes run at another tempo than the song has there.
    tempo: bool,
    crowded: usize,
    endless: bool,
}

/// What went on in one tick, for `Player::trigger` to say.
#[derive(Clone, Copy)]
pub(super) struct Struck {
    pub channel: usize,
    pub part_way: bool,
    pub again: bool,
}

struct Gone {
    notes: Vec<Note>,
    /// When, and the speed and the tempo from then on.
    tempos: Changes<(u32, u32)>,
    rows: f64,
    told: Told,
}

/// Adds a change, if it's one.
fn change<T: PartialEq + Copy>(all: &mut Changes<T>, at: f64, value: T) {
    match all.last_mut() {
        Some((_, last)) if *last == value => {}
        Some((when, last)) if *when == at => *last = value,
        _ => all.push((at, value)),
    }
}

/// How far a channel's pitch is from its note's, in semitones.
fn bent(song: &Song, channel: &Channel) -> f64 {
    let own = song.period_rate(song.note_period(channel.note, channel.sample, None), channel.sample);
    let now = song.period_rate(channel.period + channel.vibrato_now, channel.sample);
    if own > 0.0 && now > 0.0 { ((now / own).log2() * 12.0 * 1000.0).round() / 1000.0 } else { 0.0 }
}

/// Goes through the song once.
fn through(song: &Arc<Song>) -> Gone {
    let mut player = Player::new(song.clone(), 48_000);
    player.struck = Some(Vec::new());
    let mut gone = Gone { notes: Vec::new(), tempos: Vec::new(), rows: 0.0, told: Told::default() };
    let mut open: Vec<Option<Note>> = (0..song.channels).map(|_| None).collect();
    let mut at = 0.0;
    let mut rows = 0;
    while !player.ended {
        if player.tick == 0 {
            rows += 1;
            if rows > MOST_ROWS {
                gone.told.endless = true;
                break;
            }
        }
        player.process_tick();
        change(&mut gone.tempos, at, (player.speed, player.tempo.round() as u32));
        let seconds = TICK_SECONDS / player.tempo;
        for struck in std::mem::take(player.struck.get_or_insert_default()) {
            let c = struck.channel;
            if let Some(mut old) = open[c].take() {
                // A note that isn't let go of before the next is stopped by it, and so is one that's still dying away.
                let envelope = song.instruments.get(old.instrument - 1).is_some_and(|i| i.volume.on);
                (old.end, old.gone, old.stopped) = (old.end.min(at), at, envelope);
                gone.notes.push(old);
            }
            let channel = &player.channels[c];
            if channel.muted || channel.instrument == 0 {
                continue;
            }
            gone.told.offsets += usize::from(struck.part_way);
            gone.told.again += usize::from(struck.again);
            let key = (i16::from(channel.note) - SHIFT).clamp(0, 127) as u8;
            open[c] = Some(Note { channel: c, instrument: channel.instrument, key, start: at, end: f64::MAX, gone: f64::MAX, stopped: false, volume: Vec::new(), pan: Vec::new(), bend: Vec::new() });
        }
        for (c, place) in open.iter_mut().enumerate() {
            let channel = &player.channels[c];
            let Some(note) = place else { continue };
            let over = channel.voice.is_none_or(|v| {
                let voice = &mut player.voices[v];
                if voice.vanishing {
                    let envelope = song.instruments.get(note.instrument - 1).is_some_and(|i| i.volume.on);
                    // Cut, and not faded to its end.
                    note.stopped = envelope && voice.fade > 0.0;
                    return true;
                }
                if voice.released {
                    note.end = note.end.min(at);
                } else {
                    note.end = f64::MAX;
                }
                false
            });
            if over {
                (note.end, note.gone) = (note.end.min(at), at);
                gone.notes.extend(place.take());
                continue;
            }
            if player.tick == 1 && matches!(channel.cell.fx, Fx::Arpeggio(p) if p > 0) {
                gone.told.arpeggios += 1;
            }
            let volume = if channel.tremor_off { 0 } else { (channel.volume + channel.tremolo_now).clamp(0, 64) };
            let loud = volume as f32 / 64.0 * channel.channel_volume as f32 / 64.0 * player.global_volume as f32 / 128.0;
            change(&mut note.volume, at, loud);
            change(&mut note.pan, at, channel.pan.clamp(0, 255) as u8);
            change(&mut note.bend, at, bent(song, channel));
            // A sample that comes to its end is over, wherever in the tick that is.
            let (Some(v), Some(sample)) = (channel.voice, song.samples.get(channel.sample)) else { continue };
            let voice = &mut player.voices[v];
            if sample.loop_kind == Loop::None {
                let left = (sample.data.len() as f64 - voice.position).max(0.0) / voice.rate.max(1.0);
                voice.position += voice.rate * seconds;
                if left < seconds {
                    voice.on = false;
                    let then = at + left / seconds / f64::from(player.speed);
                    (note.end, note.gone) = (note.end.min(then), then);
                    gone.notes.extend(place.take());
                }
            }
        }
        // What the mixer would do with those it's told to stop.
        for voice in player.voices.iter_mut().filter(|v| v.vanishing) {
            voice.on = false;
        }
        at += 1.0 / f64::from(player.speed);
        // Whole rows are whole numbers, however a speed divides them.
        if player.tick == 0 {
            at = at.round();
        }
    }
    for mut note in open.into_iter().flatten() {
        (note.end, note.gone) = (note.end.min(at), at);
        gone.notes.push(note);
    }
    gone.rows = at;
    for note in &mut gone.notes {
        // Turned down to nothing and never up again: it's over then, if nothing else of it would be heard.
        if let Some((when, level)) = note.volume.last().copied()
            && level <= 0.0
            && when > note.start
        {
            note.end = note.end.min(when);
            if song.instruments.get(note.instrument - 1).is_none_or(|i| !i.volume.on) {
                note.volume.pop();
                note.gone = when;
            }
        }
    }
    gone.notes.retain(|n| n.peak() > 0.0 && n.gone > n.start);
    gone.notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.channel.cmp(&b.channel)));
    gone
}

/// The instrument's number and the notes of one track.
struct Lane {
    instrument: usize,
    notes: Vec<Note>,
}

impl Lane {
    /// Whether a note can go here: nothing here sounds as it begins, or nothing that shares its channel would mind.
    fn takes(&self, note: &Note) -> bool {
        let mut sounding = self.notes.iter().filter(|n| n.gone > note.start + 1e-9).peekable();
        if sounding.peek().is_none() {
            return true;
        }
        let same = |n: &Note| n.is_plain() && n.key != note.key && n.pan[0].1 == note.pan[0].1 && n.bend[0].1 == note.bend[0].1;
        note.is_plain() && sounding.all(same)
    }
}

fn lanes(notes: Vec<Note>, told: &mut Told) -> Vec<Lane> {
    let mut lanes: Vec<Lane> = Vec::new();
    for note in notes {
        let own = |l: &Lane| l.instrument == note.instrument;
        let found = (0..lanes.len()).filter(|i| own(&lanes[*i]) && lanes[*i].takes(&note)).max_by_key(|i| {
            // The one its tracker's channel had last, and otherwise the first.
            (lanes[*i].notes.last().is_some_and(|n| n.channel == note.channel), std::cmp::Reverse(*i))
        });
        let place = match found {
            Some(place) => place,
            None if lanes.len() < MOST_TRACKS || !lanes.iter().any(own) => {
                lanes.push(Lane { instrument: note.instrument, notes: Vec::new() });
                lanes.len() - 1
            }
            None => {
                told.crowded += 1;
                lanes.iter().rposition(own).unwrap_or(0)
            }
        };
        lanes[place].notes.push(note);
    }
    lanes
}

/// Bytes for a MIDI file's track: each event with when it is, and what it comes after at one tick.
#[derive(Default)]
struct Events(Vec<(u64, u8, Vec<u8>)>);

impl Events {
    fn add(&mut self, at: u64, order: u8, bytes: &[u8]) {
        self.0.push((at, order, bytes.to_vec()));
    }

    fn named(name: &str) -> Events {
        let mut events = Events::default();
        let name: String = name.chars().take(60).collect();
        events.add(0, 0, &[&[0xFF, 3, name.len() as u8], name.as_bytes()].concat());
        events
    }

    fn track(mut self, end: u64) -> Vec<u8> {
        self.0.sort_by_key(|(at, order, _)| (*at, *order));
        let mut out = Vec::new();
        let mut last = 0;
        for (at, _, bytes) in self.0.iter().chain([&(end.max(self.0.last().map_or(0, |e| e.0)), 9, vec![0xFF, 0x2F, 0])]) {
            let wait = (at - last).min(0x0FFF_FFFF) as u32;
            for shift in [21, 14, 7] {
                if wait >> shift != 0 {
                    out.push((wait >> shift) as u8 | 0x80);
                }
            }
            out.push(wait as u8 & 127);
            out.extend(bytes);
            last = *at;
        }
        [&b"MTrk"[..], &(out.len() as u32).to_be_bytes(), &out].concat()
    }
}

/// The controllers as they were last set on a channel.
struct Set {
    expression: u8,
    pan: u8,
    bend: i32,
}

impl Lane {
    fn events(&self, name: &str, channel: u8, port: u8, tick: &dyn Fn(f64) -> u64) -> Events {
        let mut events = Events::named(name);
        if port > 0 {
            events.add(0, 1, &[0xFF, 0x21, 1, port]);
        }
        let control = |number: u8, value: u8| [0xB0 | channel, number, value];
        let furthest = self.notes.iter().flat_map(|n| &n.bend).fold(0.0f64, |m, (_, b)| m.max(b.abs()));
        let range = furthest.ceil().clamp(2.0, 96.0);
        if range > 2.0 {
            for (number, value) in [(101, 0), (100, 0), (6, range as u8)] {
                events.add(0, 2, &control(number, value));
            }
        }
        let mut set = Set { expression: 127, pan: 64, bend: 0 };
        for (i, note) in self.notes.iter().enumerate() {
            let peak = note.peak();
            let start = tick(note.start);
            // Where the next note begins, the controllers are its own.
            let until = self.notes.get(i + 1).map_or(u64::MAX, |n| tick(n.start));
            let mut changes: Vec<(u64, u8, i32)> = Vec::new();
            changes.extend(note.volume.iter().map(|(at, v)| (tick(*at), 0, ((v / peak).sqrt() * 127.0).round() as i32)));
            changes.extend(note.pan.iter().map(|(at, p)| (tick(*at), 1, (64.0 + (f64::from(*p) / 255.0 - 0.5) * 126.0).round() as i32)));
            changes.extend(note.bend.iter().map(|(at, b)| (tick(*at), 2, (b / range * 8192.0).round().clamp(-8192.0, 8191.0) as i32)));
            changes.sort_by_key(|c| c.0);
            for (at, which, value) in changes {
                if at >= until && at > start {
                    continue;
                }
                match which {
                    0 if i32::from(set.expression) != value => {
                        set.expression = value as u8;
                        events.add(at, 3, &control(11, set.expression));
                    }
                    1 if i32::from(set.pan) != value => {
                        set.pan = value as u8;
                        events.add(at, 3, &control(10, set.pan));
                    }
                    2 if set.bend != value => {
                        set.bend = value;
                        let bend = (value + 8192) as u16;
                        events.add(at, 3, &[0xE0 | channel, bend as u8 & 127, (bend >> 7) as u8]);
                    }
                    _ => {}
                }
            }
            let hard = (127.0 * peak.sqrt()).round().clamp(1.0, 127.0) as u8;
            let end = tick(note.end).max(start + 1);
            events.add(start, 4, &[0x90 | channel, note.key, hard]);
            events.add(end, 0, &[0x80 | channel, note.key, 64]);
            if note.stopped {
                events.add(tick(note.gone).max(start + 1), 1, &control(120, 0));
            }
        }
        events
    }
}

/// The module's notes as a song for the piano roll, and what's to be said of it.
pub fn to_roll(module: &Module, name: &str) -> Result<(MidiSong, Vec<String>), String> {
    let song = Arc::new(module.to_song()?);
    let mut gone = through(&song);
    if gone.notes.is_empty() {
        return Err(tr("There are no notes in this module.").to_string());
    }

    // How long the song is at each speed and tempo.
    let mut spent: BTreeMap<(u32, u32), f64> = BTreeMap::new();
    for (i, (at, set)) in gone.tempos.iter().enumerate() {
        let until = gone.tempos.get(i + 1).map_or(gone.rows, |t| t.0);
        *spent.entry(*set).or_default() += (until - at) * f64::from(set.0) / f64::from(set.1);
    }
    let usual = spent.iter().max_by(|a, b| a.1.total_cmp(b.1)).map_or((6, 125), |(set, _)| *set);
    gone.told.tempo = spent.keys().any(|set| set.1 != usual.1) && module.instruments.iter().any(|i| i.header.get(233).is_some_and(|on| on & 1 != 0));
    // Four rows to a crotchet, as most songs have it, or as many as make it a tempo that music has.
    let bpm = |rows: f64| f64::from(usual.1) * 24.0 / f64::from(usual.0) / rows;
    let per_beat = if bpm(4.0) > 190.0 { 8.0 } else if bpm(4.0) < 45.0 { 2.0 } else { 4.0 };
    let tick = |rows: f64| (rows * f64::from(BEAT) / per_beat).round() as u64;

    let lanes = lanes(gone.notes, &mut gone.told);
    let end = tick(gone.rows);
    let title = module.title_text();
    let mut first = Events::named(if title.trim().is_empty() { name } else { title.trim() });
    first.add(0, 1, &[0xFF, 0x58, 4, 4, 2, 24, 8]);
    for (at, (speed, tempo)) in &gone.tempos {
        let beat = (per_beat * f64::from(*speed) * TICK_SECONDS / f64::from(*tempo) * 1e6).round().min(f64::from(0xFF_FFFF)) as u32;
        let [_, a, b, c] = beat.to_be_bytes();
        first.add(tick(*at), 2, &[0xFF, 0x51, 3, a, b, c]);
    }
    let mut tracks = vec![first.track(end)];

    // The instruments as they are, but that the notes say how loud they are and where.
    let mut plain = module.clone();
    plain.tempo = usual.1.clamp(32, 255) as u8;
    plain.slots.iter_mut().for_each(|s| s.volume = 64);
    plain.instruments.iter_mut().flat_map(|i| &mut i.samples).for_each(|s| (s.volume, s.pan) = (64, 128));
    let mut sounds: BTreeMap<usize, Arc<Sampled>> = BTreeMap::new();
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    let mut setups = Vec::new();
    for (i, lane) in lanes.iter().enumerate() {
        let sound = match sounds.get(&lane.instrument) {
            Some(sound) => sound.clone(),
            None => {
                let sound = Arc::new(Sampled::of_module(&plain, lane.instrument, &tf!("Instrument {}", lane.instrument), true)?);
                sounds.insert(lane.instrument, sound.clone());
                sound
            }
        };
        let count = counts.entry(lane.instrument).or_default();
        *count += 1;
        let name = if *count > 1 { format!("{} {count}", sound.name) } else { sound.name.clone() };
        // Fifteen channels to a port: the tenth is for drums, which these aren't as MIDI has them.
        let channel = (i % 15) as u8;
        let channel = channel + u8::from(channel >= 9);
        tracks.push(lane.events(&name, channel, (i / 15) as u8, &tick).track(end));
        setups.push(Instrument::Sampled(sound));
    }
    let head = [&b"MThd\0\0\0\x06\0\x01"[..], &(tracks.len() as u16).to_be_bytes(), &(BEAT as u16).to_be_bytes()].concat();
    let mut made = MidiSong::read(&[head, tracks.concat()].concat())?;
    for (track, instrument) in made.tracks.iter_mut().skip(1).zip(setups) {
        track.setup.instrument = instrument;
    }
    Ok((made, gone.told.words(&song)))
}

impl Told {
    fn words(&self, song: &Song) -> Vec<String> {
        let mut words = Vec::new();
        let mut say = |some: bool, what: String| {
            if some {
                words.push(what);
            }
        };
        say(self.arpeggios > 0, tf!("Arpeggios are left out: {} rows.", self.arpeggios));
        say(self.offsets > 0, tf!("Notes that begin part of the way into a sample begin at its start here: {}.", self.offsets));
        say(self.again > 0, tf!("Notes struck again by an effect are notes of their own: {}.", self.again));
        say(self.tempo && song.format == Format::Xm, tr("The song's tempo changes, and the instruments' envelopes go at its usual one.").to_string());
        say(self.crowded > 0, tf!("There are more sounds at once than tracks: the slides of {} notes may be heard on others.", self.crowded));
        say(self.endless, tr("The song never ends, so only the beginning is here.").to_string());
        words
    }
}

#[cfg(test)]
#[path = "notes_tests.rs"]
pub mod tests;

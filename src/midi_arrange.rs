//! A MIDI file's events arranged for a tracker: the notes found (with the sustain pedal, note-offs and channel
//! controllers worked out), put on a grid of rows (a rows-per-beat chosen, with a quantising strength), and spread over
//! a limited number of tracks, dropping inner voices before melody and bass. `midi_song` turns the result into a
//! tracker song with instruments.

use crate::midi_file::{Division, Kind, MidiFile, merged};

/// Where the song is meant to play, which sets how many tracks there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Amiga4,
    Amiga8,
    Pc8,
    Pc16,
    Pc32,
}

impl Target {
    pub const ALL: [Target; 5] = [Target::Amiga4, Target::Amiga8, Target::Pc8, Target::Pc16, Target::Pc32];

    pub fn tracks(self) -> usize {
        match self {
            Target::Amiga4 => 4,
            Target::Amiga8 | Target::Pc8 => 8,
            Target::Pc16 => 16,
            Target::Pc32 => 32,
        }
    }

    pub fn amiga(self) -> bool {
        matches!(self, Target::Amiga4 | Target::Amiga8)
    }

    pub fn label(self) -> &'static str {
        match self {
            Target::Amiga4 => "Amiga, 4 tracks (MOD)",
            Target::Amiga8 => "Amiga, 8 tracks (MOD)",
            Target::Pc8 => "PC, 8 tracks (XM)",
            Target::Pc16 => "PC, 16 tracks (XM)",
            Target::Pc32 => "PC, 32 tracks (XM)",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Target::Amiga4 => "amiga4",
            Target::Amiga8 => "amiga8",
            Target::Pc8 => "pc8",
            Target::Pc16 => "pc16",
            Target::Pc32 => "pc32",
        }
    }

    pub fn from_key(key: &str) -> Option<Target> {
        Target::ALL.into_iter().find(|t| t.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub target: Target,
    /// Rows to a quarter note; 0 chooses by the music (4 unless it needs finer).
    pub rows_per_beat: u8,
    /// 0 to 1: how far notes are moved to the rows. Less than 1 keeps some of the playing with note delays.
    pub quantise: f32,
    /// The MIDI channels taken, one bit each (bit 0 is channel 1).
    pub channels: u16,
}

impl Default for Options {
    fn default() -> Options {
        Options { target: Target::Pc16, rows_per_beat: 0, quantise: 1.0, channels: 0xFFFF }
    }
}

/// What plays each of a song's parts, which has the number that's given as its channel. A MIDI file's are its sixteen
/// channels. The piano roll's song has one for each of its tracks, and there may be more of those.
pub struct Parts {
    /// Which have a drum to each key.
    pub drums: Vec<bool>,
    /// How loud each is, and where: -1 (left) to 1 (right).
    pub mix: Vec<(f32, f32)>,
    /// Loudness goes by the square of how hard a note's struck and of the controllers, as Limoniter's own instruments
    /// have it.
    pub squared: bool,
}

impl Parts {
    pub fn channels() -> Parts {
        Parts { drums: (0..16).map(|c| c == 9).collect(), mix: vec![(1.0, 0.0); 16], squared: false }
    }

    /// How loud something is with a level, or struck so hard.
    fn loud(&self, level: f32) -> f32 {
        if self.squared { level * level } else { level }
    }
}

/// What a note plays as the file asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Melodic { bank: u16, program: u8 },
    Drum { key: u8 },
}

/// A note put on a track.
#[derive(Clone, Debug)]
pub struct Placed {
    pub track: usize,
    pub row: usize,
    pub end_row: usize,
    /// The MIDI key it came from.
    pub key: u8,
    /// The tracker's note, 1 to 120, with a held pitch bend in it.
    pub note: u8,
    /// An index into `Arrangement::sounds`.
    pub sound: usize,
    /// 1 to 64.
    pub volume: u8,
    /// 0 to 255.
    pub pan: u8,
    /// How far into the row the note starts, 0 to under 1 (with a quantising strength under 1).
    pub delay: f32,
    /// The part it's of, and how loud it is, 1 being 64.
    pub part: u8,
    pub loud: f32,
}

/// The pitch of a playing note changed by the pitch bend wheel.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    pub track: usize,
    /// Which of the notes it is, by its place in the list.
    pub of: usize,
    /// The note it moves from.
    pub from: u8,
    pub row: usize,
    pub note: u8,
    /// Rows until the wheel moves again.
    pub rows: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct VolumeChange {
    pub track: usize,
    pub of: usize,
    pub row: usize,
    pub volume: u8,
    pub loud: f32,
}

/// What the arrangement left out or changed, to be told.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub notes: usize,
    pub placed: usize,
    /// Notes not played, their place taken by melody or bass.
    pub dropped: usize,
    /// Notes cut short to make room.
    pub shortened: usize,
    /// MIDI channels (1 to 16) left out by the choice, and channels that lost every note.
    pub left_out: Vec<u8>,
    pub lost: Vec<u8>,
    /// Most notes sounding at once.
    pub polyphony: usize,
    pub tempo_changes: usize,
    pub glides: usize,
    pub bends_skipped: usize,
    /// Rows or patterns cut off the end.
    pub truncated: bool,
    pub time_signature: Option<(u8, u32)>,
    pub key_signature: Option<(i8, bool)>,
}

#[derive(Clone, Debug)]
pub struct Arrangement {
    pub rows_per_beat: u8,
    pub total_rows: usize,
    pub tracks_used: usize,
    pub notes: Vec<Placed>,
    pub sounds: Vec<Sound>,
    pub glides: Vec<Glide>,
    pub volumes: Vec<VolumeChange>,
    /// (row, beats a minute): the first is at row 0.
    pub tempos: Vec<(usize, f64)>,
    pub title: String,
    pub message: String,
    pub report: Report,
}

/// The most rows a song holds: 254 patterns of 64.
pub const MOST_ROWS: usize = 254 * 64;

/// A note as the file plays it, before it's on the grid.
#[derive(Clone, Debug)]
struct Raw {
    ch: u8,
    key: u8,
    vel: u8,
    start: u64,
    end: u64,
    sound: Sound,
    volume: f32,
    pan: u8,
    bend: f32,
}

#[derive(Clone, Copy)]
struct ChannelState {
    program: u8,
    bank: u16,
    volume: f32,
    expression: f32,
    pan: u8,
    bend: f32,
    range: f32,
    pedal: bool,
    rpn: (u8, u8),
}

impl ChannelState {
    fn new() -> ChannelState {
        ChannelState { program: 0, bank: 0, volume: 100.0 / 127.0, expression: 1.0, pan: 128, bend: 0.0, range: 2.0, pedal: false, rpn: (127, 127) }
    }
    /// 100 is the volume that leaves one of Limoniter's own instruments as it is.
    fn level(&self, parts: &Parts, ch: u8) -> f32 {
        let whole = if parts.squared { 127.0 / 100.0 } else { 1.0 };
        parts.loud(self.volume * whole * self.expression) * parts.mix[usize::from(ch)].0
    }

    fn place(&self, parts: &Parts, ch: u8) -> u8 {
        (f32::from(self.pan) + parts.mix[usize::from(ch)].1 * 127.0).round().clamp(0.0, 255.0) as u8
    }
}

struct Found {
    notes: Vec<Raw>,
    /// (tick, channel, level) of each volume or expression change.
    levels: Vec<(u64, u8, f32)>,
    /// (tick, channel, semitones) of each pitch bend.
    bends: Vec<(u64, u8, f32)>,
    /// (tick, beats a minute).
    tempos: Vec<(u64, f64)>,
    last_tick: u64,
    title: String,
    message: String,
    time_signature: Option<(u8, u32)>,
    key_signature: Option<(i8, bool)>,
}

fn find(file: &MidiFile, include: u16, parts: &Parts) -> Found {
    let smpte = matches!(file.division, Division::Smpte { .. });
    let count = parts.drums.len();
    let mut states = vec![ChannelState::new(); count];
    let mut notes: Vec<Raw> = Vec::new();
    // For each channel and key, the notes begun and not yet let go of, and those held on by the pedal.
    let mut sounding: Vec<Vec<usize>> = vec![Vec::new(); count * 128];
    let mut pedal_held: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut found = Found { notes: Vec::new(), levels: Vec::new(), bends: Vec::new(), tempos: Vec::new(), last_tick: 0, title: String::new(), message: String::new(), time_signature: None, key_signature: None };
    let mut texts: Vec<String> = Vec::new();
    for (tick, track, kind) in merged(file) {
        found.last_tick = found.last_tick.max(tick);
        match kind {
            Kind::NoteOn { ch, key, vel } => {
                let s = &states[usize::from(*ch)];
                let slot = usize::from(*ch) * 128 + usize::from(*key);
                // The same key struck again ends the one still sounding.
                for n in sounding[slot].drain(..) {
                    notes[n].end = tick;
                }
                pedal_held[usize::from(*ch)].retain(|&n| {
                    if notes[n].key == *key {
                        notes[n].end = tick;
                        false
                    } else {
                        true
                    }
                });
                let drum = parts.drums[usize::from(*ch)];
                sounding[slot].push(notes.len());
                notes.push(Raw {
                    ch: *ch,
                    key: *key,
                    vel: *vel,
                    start: tick,
                    end: u64::MAX,
                    sound: if drum { Sound::Drum { key: *key } } else { Sound::Melodic { bank: s.bank, program: s.program } },
                    volume: s.level(parts, *ch),
                    pan: s.place(parts, *ch),
                    bend: s.bend * s.range,
                });
            }
            Kind::NoteOff { ch, key, .. } => {
                let slot = usize::from(*ch) * 128 + usize::from(*key);
                if !sounding[slot].is_empty() {
                    let n = sounding[slot].remove(0);
                    if states[usize::from(*ch)].pedal && !parts.drums[usize::from(*ch)] {
                        pedal_held[usize::from(*ch)].push(n);
                    } else {
                        notes[n].end = tick;
                    }
                }
            }
            Kind::Program { ch, program } => states[usize::from(*ch)].program = *program,
            Kind::PitchBend { ch, value } => {
                let s = &mut states[usize::from(*ch)];
                s.bend = f32::from(*value) / 8192.0;
                found.bends.push((tick, *ch, s.bend * s.range));
            }
            Kind::Controller { ch, controller, value } => {
                let c = usize::from(*ch);
                let v = *value;
                let s = &mut states[c];
                match controller {
                    0 => s.bank = u16::from(v),
                    7 => {
                        s.volume = f32::from(v) / 127.0;
                        found.levels.push((tick, *ch, s.level(parts, *ch)));
                    }
                    11 => {
                        s.expression = f32::from(v) / 127.0;
                        found.levels.push((tick, *ch, s.level(parts, *ch)));
                    }
                    10 => s.pan = (u16::from(v) * 255 / 127) as u8,
                    64 => {
                        let down = v >= 64;
                        if s.pedal && !down {
                            for n in pedal_held[c].drain(..) {
                                notes[n].end = tick;
                            }
                        }
                        s.pedal = down;
                    }
                    101 => s.rpn.0 = v,
                    100 => s.rpn.1 = v,
                    6 if s.rpn == (0, 0) => s.range = f32::from(v).clamp(0.0, 96.0),
                    38 if s.rpn == (0, 0) => s.range = s.range.trunc() + f32::from(v) / 100.0,
                    120 | 123 => {
                        for key in 0..128 {
                            for n in sounding[c * 128 + key].drain(..) {
                                notes[n].end = tick;
                            }
                        }
                        for n in pedal_held[c].drain(..) {
                            notes[n].end = tick;
                        }
                    }
                    121 => {
                        s.expression = 1.0;
                        s.bend = 0.0;
                        found.levels.push((tick, *ch, s.level(parts, *ch)));
                        found.bends.push((tick, *ch, 0.0));
                        s.pedal = false;
                        for n in pedal_held[c].drain(..) {
                            notes[n].end = tick;
                        }
                    }
                    _ => {}
                }
            }
            Kind::Tempo(us) if !smpte && *us > 0 => found.tempos.push((tick, 60_000_000.0 / f64::from(*us))),
            Kind::TimeSignature { numerator, denominator } => {
                found.time_signature.get_or_insert((*numerator, *denominator));
            }
            Kind::KeySignature { sharps, minor } => {
                found.key_signature.get_or_insert((*sharps, *minor));
            }
            Kind::Text { kind, text } if !text.is_empty() => {
                if *kind == 3 && track == 0 && found.title.is_empty() && file.format != 2 {
                    found.title.clone_from(text);
                } else if let Some(t) = text.strip_prefix("@T") {
                    if found.title.is_empty() {
                        found.title = t.trim().to_string();
                    }
                } else if matches!(kind, 2..=4) && !texts.contains(text) {
                    texts.push(text.clone());
                }
            }
            _ => {}
        }
    }
    for n in &mut notes {
        if n.end == u64::MAX {
            n.end = found.last_tick.max(n.start + 1);
        }
    }
    found.notes = notes.into_iter().filter(|n| n.ch > 15 || include & (1 << n.ch) != 0).collect();
    found.message = texts.join("\n");
    found
}

fn ticks_per_beat(file: &MidiFile) -> f64 {
    match file.division {
        Division::Ticks(n) => f64::from(n),
        Division::Smpte { fps, ticks } => fps * f64::from(ticks) / 2.0,
    }
}

/// The rows to a beat that fit the notes best: the least rows needed to put them near the grid.
fn choose_rows_per_beat(starts: &[u64], ppq: f64, last: u64) -> u8 {
    let mut best = (f64::MAX, 4u8);
    for rpb in [4u8, 8, 6, 12, 16, 24] {
        let per_row = ppq / f64::from(rpb);
        if (last as f64 / per_row) as usize > MOST_ROWS {
            continue;
        }
        let err = if starts.is_empty() { 0.0 } else { starts.iter().map(|&t| (t as f64 / per_row - (t as f64 / per_row).round()).abs()).sum::<f64>() / starts.len() as f64 };
        if err < 0.04 {
            return rpb;
        }
        if err < best.0 {
            best = (err, rpb);
        }
    }
    best.1
}

pub fn arrange(file: &MidiFile, options: &Options) -> Arrangement {
    arrange_parts(file, options, &Parts::channels())
}

pub fn arrange_parts(file: &MidiFile, options: &Options, parts: &Parts) -> Arrangement {
    let is_drums = |ch: u8| parts.drums[usize::from(ch)];
    let found = find(file, options.channels, parts);
    let ppq = ticks_per_beat(file).max(1.0);
    let mut report = Report { notes: found.notes.len(), time_signature: found.time_signature, key_signature: found.key_signature, ..Report::default() };
    report.left_out = (0..16u8).filter(|c| options.channels & (1 << c) == 0).map(|c| c + 1).collect();
    let starts: Vec<u64> = found.notes.iter().map(|n| n.start).collect();
    let rpb = if options.rows_per_beat > 0 { options.rows_per_beat.min(48) } else { choose_rows_per_beat(&starts, ppq, found.last_tick) };
    let per_row = ppq / f64::from(rpb);
    let q = f64::from(options.quantise.clamp(0.0, 1.0));
    let track_count = options.target.tracks();

    // Sounds, in order of first use.
    let mut sounds: Vec<Sound> = Vec::new();
    let mut sound_of = |s: Sound| match sounds.iter().position(|&x| x == s) {
        Some(i) => i,
        None => {
            sounds.push(s);
            sounds.len() - 1
        }
    };

    // Each note's place on the grid.
    struct Candidate {
        raw: usize,
        row: usize,
        end: usize,
        delay: f32,
        sound: usize,
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    for (i, n) in found.notes.iter().enumerate() {
        let p = n.start as f64 / per_row;
        let r = p.round();
        let at = r + (1.0 - q) * (p - r);
        let row = at.floor().max(0.0) as usize;
        let delay = (at - at.floor()).clamp(0.0, 0.99) as f32;
        let mut end = (n.end as f64 / per_row).round() as usize;
        let drum = matches!(n.sound, Sound::Drum { .. });
        end = if drum { row + 1 } else { end.max(row + 1) };
        if row >= MOST_ROWS {
            report.truncated = true;
            continue;
        }
        candidates.push(Candidate { raw: i, row, end: end.min(MOST_ROWS), delay, sound: sound_of(n.sound) });
    }
    candidates.sort_by_key(|c| (c.row, found.notes[c.raw].start));

    // Spread over the tracks, row by row.
    struct Slot {
        cand: Option<usize>,
        last_channel: Option<u8>,
    }
    let mut slots: Vec<Slot> = (0..track_count).map(|_| Slot { cand: None, last_channel: None }).collect();
    let mut placed_end: Vec<usize> = candidates.iter().map(|c| c.end).collect();
    let mut placed_track: Vec<Option<usize>> = vec![None; candidates.len()];
    let mut dropped_note: Vec<bool> = vec![false; candidates.len()];
    let mut next = 0;
    let mut row = 0usize;
    let mut most_at_once = 0usize;
    while next < candidates.len() {
        row = row.max(candidates[next].row);
        for s in &mut slots {
            if let Some(c) = s.cand
                && placed_end[c] <= row
            {
                s.cand = None;
            }
        }
        while next < candidates.len() && candidates[next].row == row {
            let c = next;
            next += 1;
            let raw = &found.notes[candidates[c].raw];
            // A track free, preferring one this channel last used.
            let free = slots.iter().position(|s| s.cand.is_none() && s.last_channel == Some(raw.ch)).or_else(|| slots.iter().position(|s| s.cand.is_none()));
            let take = if let Some(t) = free {
                Some(t)
            } else {
                // Who's worth least: inner voices, then drums, then melody and bass; the oldest of the least.
                let tier = |ci: usize, extra: Option<usize>| -> u8 {
                    let r = &found.notes[candidates[ci].raw];
                    if is_drums(r.ch) {
                        return 2;
                    }
                    let mut keys: Vec<u8> = slots.iter().filter_map(|s| s.cand).map(|x| &found.notes[candidates[x].raw]).filter(|o| o.ch == r.ch).map(|o| o.key).collect();
                    if let Some(e) = extra {
                        keys.push(found.notes[candidates[e].raw].key);
                    }
                    let (hi, lo) = (keys.iter().copied().max().unwrap_or(r.key), keys.iter().copied().min().unwrap_or(r.key));
                    if r.key >= hi || r.key <= lo { 3 } else { 1 }
                };
                let victim = slots.iter().enumerate().filter_map(|(t, s)| s.cand.map(|ci| (t, ci))).min_by_key(|&(_, ci)| (tier(ci, Some(c)), found.notes[candidates[ci].raw].start));
                match victim {
                    Some((t, ci)) if tier(c, None) >= tier(ci, Some(c)) => {
                        if candidates[ci].row == row {
                            dropped_note[ci] = true;
                            placed_track[ci] = None;
                            report.dropped += 1;
                        } else {
                            placed_end[ci] = row;
                            report.shortened += 1;
                        }
                        Some(t)
                    }
                    _ => None,
                }
            };
            match take {
                Some(t) => {
                    slots[t].cand = Some(c);
                    slots[t].last_channel = Some(raw.ch);
                    placed_track[c] = Some(t);
                }
                None => {
                    dropped_note[c] = true;
                    report.dropped += 1;
                }
            }
        }
        most_at_once = most_at_once.max(slots.iter().filter(|s| s.cand.is_some()).count());
    }
    report.polyphony = most_at_once;
    // Polyphony as the file has it, for the report: notes sounding together on the grid.
    {
        let mut events: Vec<(usize, i32)> = candidates.iter().flat_map(|c| [(c.row, 1), (c.end, -1)]).collect();
        events.sort_by_key(|&(r, d)| (r, d));
        let (mut now, mut top) = (0i32, 0i32);
        for (_, d) in events {
            now += d;
            top = top.max(now);
        }
        report.polyphony = top.max(0) as usize;
    }

    // The notes placed.
    let mut notes = Vec::new();
    let mut tracks_used = 0;
    let mut kept_per_channel = vec![0usize; parts.drums.len()];
    let mut seen_per_channel = vec![0usize; parts.drums.len()];
    let mut by_track: Vec<Vec<usize>> = vec![Vec::new(); track_count];
    for (i, c) in candidates.iter().enumerate() {
        let raw = &found.notes[c.raw];
        seen_per_channel[usize::from(raw.ch)] += 1;
        let Some(track) = placed_track[i].filter(|_| !dropped_note[i]) else { continue };
        kept_per_channel[usize::from(raw.ch)] += 1;
        let semis = if raw.bend.abs() >= 0.5 { raw.bend.round() as i32 } else { 0 };
        let mut note = i32::from(raw.key) - 11 + semis;
        while note < 1 {
            note += 12;
        }
        while note > 120 {
            note -= 12;
        }
        let loud = parts.loud(f32::from(raw.vel) / 127.0) * raw.volume;
        let volume = (loud * 64.0).round().clamp(1.0, 64.0) as u8;
        tracks_used = tracks_used.max(track + 1);
        by_track[track].push(notes.len());
        notes.push(Placed { track, row: c.row, end_row: placed_end[i].max(c.row + 1), key: raw.key, note: note as u8, sound: c.sound, volume, pan: raw.pan, delay: c.delay, part: raw.ch, loud });
    }
    report.placed = notes.len();
    report.lost = (0..parts.drums.len() as u8).filter(|&c| seen_per_channel[usize::from(c)] > 0 && kept_per_channel[usize::from(c)] == 0).map(|c| c + 1).collect();
    // A note on a track ends where the next begins there.
    for list in &by_track {
        for w in list.windows(2) {
            let next_row = notes[w[1]].row;
            if notes[w[0]].end_row > next_row {
                notes[w[0]].end_row = next_row.max(notes[w[0]].row + 1).min(notes[w[0]].end_row);
            }
        }
    }
    let total_rows = notes.iter().map(|n| n.end_row).max().unwrap_or(1).clamp(1, MOST_ROWS);

    // Pitch bends moving a held note, and volume changes through it.
    let mut glides = Vec::new();
    let mut volumes = Vec::new();
    let row_of = |tick: u64| (tick as f64 / per_row).round() as usize;
    // Index the raw notes again by their grid place so each placed note finds its own.
    let mut raw_of: Vec<usize> = Vec::with_capacity(notes.len());
    for (i, c) in candidates.iter().enumerate() {
        if placed_track[i].is_some() && !dropped_note[i] {
            raw_of.push(c.raw);
        }
    }
    let mut bends_by_channel: Vec<Vec<(u64, f32)>> = vec![Vec::new(); parts.drums.len()];
    for &(t, ch, s) in &found.bends {
        bends_by_channel[usize::from(ch)].push((t, s));
    }
    let mut levels_by_channel: Vec<Vec<(u64, f32)>> = vec![Vec::new(); parts.drums.len()];
    for &(t, ch, s) in &found.levels {
        levels_by_channel[usize::from(ch)].push((t, s));
    }
    for (of, (placed, &ri)) in notes.iter().zip(&raw_of).enumerate() {
        let raw = &found.notes[ri];
        if is_drums(raw.ch) {
            continue;
        }
        let end_row = placed.end_row;
        // Bends: the last wheel position in each row, as a note.
        let mut current = placed.note;
        let mut last_row = placed.row;
        let events: Vec<(usize, f32)> = {
            let mut v: Vec<(usize, f32)> = Vec::new();
            for &(t, s) in bends_by_channel[usize::from(raw.ch)].iter().filter(|&&(t, _)| t > raw.start && row_of(t) < end_row) {
                let r = row_of(t).max(placed.row + 1);
                match v.last_mut() {
                    Some(last) if last.0 == r => last.1 = s,
                    _ => v.push((r, s)),
                }
                let _ = t;
            }
            v
        };
        let thin = events.len().div_ceil(24).max(1);
        for (k, &(r, s)) in events.iter().enumerate() {
            if k % thin != 0 {
                report.bends_skipped += 1;
                continue;
            }
            let mut target = i32::from(raw.key) - 11 + s.round() as i32;
            while target < 1 {
                target += 12;
            }
            while target > 120 {
                target -= 12;
            }
            if target as u8 == current {
                continue;
            }
            let rows = events.get(k + 1).map_or(end_row.saturating_sub(r), |e| e.0 - r).max(1);
            glides.push(Glide { track: placed.track, of, from: current, row: r, note: target as u8, rows });
            current = target as u8;
            last_row = r;
        }
        let _ = last_row;
        // Volume: controller 7 and 11 moves while the note sounds.
        let base = parts.loud(f32::from(raw.vel) / 127.0) * 64.0;
        let mut shown = placed.volume;
        let mut last = placed.row;
        for &(t, level) in levels_by_channel[usize::from(raw.ch)].iter().filter(|&&(t, _)| t > raw.start) {
            let r = row_of(t);
            if r <= placed.row || r >= end_row {
                if r >= end_row {
                    break;
                }
                continue;
            }
            let v = (base * level).round().clamp(1.0, 64.0) as u8;
            if v.abs_diff(shown) >= 2 {
                if r == last {
                    volumes.pop();
                }
                volumes.push(VolumeChange { track: placed.track, of, row: r, volume: v, loud: base * level / 64.0 });
                shown = v;
                last = r;
            }
        }
    }
    report.glides = glides.len();

    // The tempo map as rows.
    let mut tempos: Vec<(usize, f64)> = Vec::new();
    let mut initial = 120.0;
    for &(tick, bpm) in &found.tempos {
        let r = if tick == 0 { 0 } else { row_of(tick) };
        match tempos.last_mut() {
            Some(last) if last.0 == r => last.1 = bpm,
            _ => tempos.push((r, bpm)),
        }
    }
    if tempos.first().is_none_or(|t| t.0 != 0) {
        tempos.insert(0, (0, initial));
    } else {
        initial = tempos[0].1;
    }
    let _ = initial;
    tempos.retain(|&(r, _)| r < total_rows.max(1));
    // A later tempo equal to the one before it says nothing.
    let mut cleaned: Vec<(usize, f64)> = Vec::new();
    for t in tempos {
        if cleaned.last().is_none_or(|l| (l.1 - t.1).abs() > 0.01) {
            cleaned.push(t);
        }
    }
    report.tempo_changes = cleaned.len().saturating_sub(1);

    let truncated = report.truncated;
    let mut title = found.title.clone();
    if title.is_empty() {
        title = file.tracks.first().map(|t| t.name.clone()).unwrap_or_default();
    }
    let mut arrangement = Arrangement { rows_per_beat: rpb, total_rows, tracks_used, notes, sounds, glides, volumes, tempos: cleaned, title, message: found.message, report };
    arrangement.report.truncated = truncated || found.last_tick as f64 / per_row > MOST_ROWS as f64;
    arrangement
}

#[cfg(test)]
mod tests;

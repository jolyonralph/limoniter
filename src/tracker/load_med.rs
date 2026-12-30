//! MED, OctaMED and OctaMED SoundStudio songs (MMD0 to MMD3), from Teijo Kinnunen's own description of the first two
//! and, for the later ones and for what the players do with it all, OpenMPT's reader (BSD licence; see the
//! third-party notices). Everything in the file is found by its place from the start, big-endian: a header, the
//! song, its blocks (patterns), its instruments, and an optional part with names and what later versions added.
//!
//! Only the first song of a file with several is read. Synth sounds are played by `med_synth`.

use super::{Cell, Echo, Envelope, Format, Fx, Instrument, Loop, NOTE_CUT, Pattern, med_synth::Synth, Sample, Song, Vol, mod_shown, text, widen};

/// The most cells all the blocks may have, so that a damaged file can't ask for all the memory there is.
const MOST_CELLS: usize = 8 << 20;

/// Notes are numbered here from C-0, and MED's first note is three octaves above that.
const FIRST_NOTE: i32 = 36;

/// Whether a file begins as one of these songs does: only its first 52 bytes are looked at.
pub fn looks_like(head: &[u8]) -> bool {
    matches!(head.get(..4), Some(b"MMD0" | b"MMD1" | b"MMD2" | b"MMD3")) && head.len() >= 52 && (52..u32_be(head, 4)).contains(&u32_be(head, 8))
}

fn u8_at(bytes: &[u8], at: usize) -> u8 {
    bytes.get(at).copied().unwrap_or(0)
}

fn u16_be(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..at.saturating_add(2)).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
}

fn u32_be(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at.saturating_add(4)).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The place a long at `at` gives, if it gives one that's in the file.
fn place(bytes: &[u8], at: usize) -> Option<usize> {
    let to = u32_be(bytes, at) as usize;
    (to >= 52 && to < bytes.len()).then_some(to)
}

fn part(bytes: &[u8], at: usize, length: usize) -> &[u8] {
    &bytes[at.min(bytes.len())..at.saturating_add(length).min(bytes.len())]
}

/// How the song keeps time, which decides what a tempo comes to.
#[derive(Clone, Copy)]
struct Timing {
    /// Five to eight channels on the Amiga's four, whose tempo is how much is mixed at once.
    eight: bool,
    /// The later versions' own mixing, on the processor.
    mixed: bool,
    bpm: bool,
    rows_a_beat: u8,
}

impl Timing {
    /// Beats a minute, as the other trackers count them, in sixteenths.
    fn tempo(self, tempo: u16) -> u16 {
        // What eight channels come to was measured by the makers of OctaMED SoundStudio, for its own importing.
        const EIGHT: [f64; 10] = [179.0, 164.0, 152.0, 141.0, 131.0, 123.0, 116.0, 110.0, 104.0, 99.0];
        let t = f64::from(tempo);
        let bpm = if self.eight && tempo > 0 {
            EIGHT[usize::from(tempo.min(10)) - 1]
        } else if self.bpm {
            if tempo < 7 { 111.5 } else { t * f64::from(self.rows_a_beat) / 4.0 }
        } else if !self.mixed && (1..=10).contains(&tempo) {
            // The first ten are SoundTracker's speeds.
            6.0 * 1_773_447.0 / 14_500.0 / t
        } else if self.mixed && tempo < 8 {
            157.86
        } else {
            t / 0.264
        };
        (bpm * 16.0).round().clamp(32.0 * 16.0, 4000.0 * 16.0) as u16
    }
}

/// What a block needs to know to read its effects.
struct Rules {
    timing: Timing,
    /// Volumes are written in hexadecimal, not as two decimal digits.
    hex: bool,
    /// Volumes go to 127.
    fine_volume: bool,
    /// Ticks a row at the start, for the notes put off by a third of a row.
    speed: u8,
}

/// A command with its number, its parameter and the second one that late versions have.
fn command(number: u8, p: u8, second: u8, rules: &Rules) -> Fx {
    let (x, y) = (p >> 4, p & 15);
    match number {
        0x00 if p != 0 => Fx::Arpeggio(p),
        0x01 if p != 0 => Fx::PortaUp(p),
        0x02 if p != 0 => Fx::PortaDown(p),
        0x03 => Fx::TonePorta(p),
        0x04 => Fx::DeepVibrato(p),
        0x05 => Fx::TonePortaVolSlide(p),
        0x06 => Fx::VibratoVolSlide(p),
        0x07 => Fx::Tremolo(p),
        0x09 if (1..=0x20).contains(&p) => Fx::Speed(p),
        0x0A | 0x0D if p != 0 => Fx::VolSlide(p),
        0x0B => Fx::Jump(p),
        // From 80 up it's the instrument's own volume that's set, for the notes after.
        0x0C if !rules.hex && p < 0x99 => Fx::SetVolume((x * 10 + y).min(64)),
        0x0C if rules.hex && rules.fine_volume => Fx::SetVolume((p & 0x7F).div_ceil(2)),
        0x0C if rules.hex => Fx::SetVolume((p & 0x7F).min(64)),
        0x0E => Fx::SynthJump(p),
        0x0F => match p {
            0 => Fx::Break(0),
            // OctaMED plays these two as if they were 0x70.
            1 | 2 if !rules.timing.eight => Fx::Bpm(0x70 * 16),
            0x01..=0xF0 => Fx::Bpm(rules.timing.tempo(p.into())),
            0xF1 => Fx::Again(1 << 3),
            0xF2 => Fx::NoteDelay(3),
            0xF3 => Fx::Again(1 << 2 | 1 << 4),
            0xF4 => Fx::NoteDelay(rules.speed / 3),
            0xF5 => Fx::NoteDelay((rules.speed * 2) / 3),
            0xFD => Fx::SetPitch,
            // The song's end: back to its start, which is an end to a song played once.
            0xFE => Fx::Jump(0),
            0xFF => Fx::NoteCut(0),
            _ => Fx::None,
        },
        0x11 => Fx::FinePortaUp(p),
        0x12 => Fx::FinePortaDown(p),
        0x14 => Fx::Vibrato(p),
        0x15 => Fx::Finetune(y),
        0x16 => Fx::PatternLoop(p),
        0x18 => Fx::NoteCut(p),
        0x19 => Fx::Offset(p),
        0x1A => Fx::FineVolUp(p),
        0x1B => Fx::FineVolDown(p),
        0x1D => Fx::Break(p),
        0x1E => Fx::PatternDelay(p),
        0x1F if x > 0 => Fx::NoteDelay(x),
        0x1F if y > 0 => Fx::Retrig(y),
        0x29 if second > 0 => Fx::OffsetPart((u16::from(p) * 256 / u16::from(second)).min(255) as u8),
        // From -16 to 16, with 0 the middle.
        0x2E if p <= 0x10 || p >= 0xF0 => Fx::Pan(((i32::from(p as i8) + 16) * 8).min(255) as u8),
        _ => Fx::None,
    }
}

/// Puts a command into a cell, which has room for one, and for a volume beside it.
fn add(cell: &mut Cell, number: u8, p: u8, second: u8, rules: &Rules) {
    if number == 0 && p == 0 {
        return;
    }
    // A note in the same cell as "note off" is played.
    let fx = if (number, p) == (0x0F, 0xFF) && (1..=120).contains(&cell.note) { Fx::None } else { command(number, p, second, rules) };
    match (cell.fx, fx) {
        (Fx::None, _) => (cell.fx, cell.shown) = (fx, mod_shown(number, p)),
        (_, Fx::SetVolume(v)) if cell.vol == Vol::None => cell.vol = Vol::Set(v),
        (Fx::SetVolume(v), _) if fx != Fx::None => {
            if cell.vol == Vol::None {
                cell.vol = Vol::Set(v);
            }
            (cell.fx, cell.shown) = (fx, mod_shown(number, p));
        }
        _ => {}
    }
}

/// One block of the song: its cells, for as many channels as the song has.
struct Block {
    tracks: usize,
    rows: usize,
    /// Where its notes begin.
    notes: usize,
}

impl Block {
    fn at(bytes: &[u8], version: u8, at: usize) -> Block {
        if version == 0 {
            Block { tracks: u8_at(bytes, at).into(), rows: usize::from(u8_at(bytes, at + 1)) + 1, notes: at + 2 }
        } else {
            Block { tracks: u16_be(bytes, at).into(), rows: usize::from(u16_be(bytes, at + 2)) + 1, notes: at + 8 }
        }
    }
}

fn read_block(bytes: &[u8], version: u8, at: usize, channels: usize, transpose: i32, rules: &mut Rules) -> Pattern {
    let block = Block::at(bytes, version, at);
    let mut pattern = Pattern::empty(block.rows, channels);
    // Pages of more commands, and the commands' second parameters.
    let (mut pages, mut seconds) = (Vec::new(), None);
    if version > 0
        && let Some(info) = place(bytes, at + 4)
    {
        if let Some(table) = place(bytes, info + 12) {
            pages = (0..usize::from(u16_be(bytes, table)).min(64)).filter_map(|i| place(bytes, table + 4 + i * 4)).collect();
        }
        seconds = place(bytes, info + 16).and_then(|table| place(bytes, table));
    }
    rules.fine_volume = seconds.is_some();
    let second = |i: usize| seconds.map_or(0, |s| u8_at(bytes, s + i));
    let size = if version == 0 { 3 } else { 4 };
    for i in 0..block.rows * block.tracks {
        let (row, track) = (i / block.tracks, i % block.tracks);
        let Some(b) = bytes.get(block.notes + i * size..block.notes + (i + 1) * size) else { break };
        if track >= channels {
            continue;
        }
        let (note, instrument, number, p) = if version == 0 {
            (b[0] & 0x3F, b[1] >> 4 | (b[0] & 0x80) >> 3 | (b[0] & 0x40) >> 1, b[1] & 15, b[2])
        } else {
            (b[0], b[1] & 0x3F, b[2], b[3])
        };
        let cell = &mut pattern.cells[row * channels + track];
        cell.instrument = instrument;
        cell.note = match note & 0x7F {
            0 if note == 0x80 => NOTE_CUT,
            0 => 0,
            n => (i32::from(n) + transpose).clamp(1, 120) as u8,
        };
        add(cell, number, p, second(i), rules);
    }
    for (page, &at) in pages.iter().enumerate() {
        for i in 0..block.rows * block.tracks {
            let (row, track) = (i / block.tracks, i % block.tracks);
            let Some(b) = bytes.get(at + i * 2..at + i * 2 + 2) else { break };
            if track < channels {
                add(&mut pattern.cells[row * channels + track], b[0], b[1], second((page + 1) * block.rows * block.tracks + i), rules);
            }
        }
    }
    pattern
}

/// What the optional part says of an instrument, however much of it this file's version has.
struct Extra<'a>(&'a [u8]);

impl Extra<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }
    fn long(&self, at: usize) -> Option<usize> {
        self.0.get(at..at + 4).map(|_| u32_be(self.0, at) as usize)
    }
}

/// For an instrument with a sample for each of several octaves: which sample an octave plays, counted from the
/// highest, and how far its notes are moved.
fn octave_sample(samples: usize, octave: usize) -> (usize, i32) {
    const WHICH: [[u8; 8]; 6] = [[1, 1, 0, 0, 0, 0, 0, 0], [2, 2, 1, 1, 0, 0, 0, 0], [3, 3, 2, 2, 1, 0, 0, 0], [4, 3, 2, 1, 1, 0, 0, 0], [5, 4, 3, 2, 1, 0, 0, 0], [6, 5, 4, 3, 2, 1, 0, 0]];
    const MOVED: [[i8; 8]; 6] = [[0, 0, -1, -1, -2, -3, -4, -5], [0, 0, -1, -1, -2, -3, -4, -5], [0, 0, -1, -1, -2, -3, -4, -5], [1, 0, -1, -2, -2, -3, -4, -5], [1, 0, -1, -2, -3, -4, -4, -5], [1, 0, -1, -2, -3, -4, -5, -6]];
    let (kind, octave) = (samples.clamp(2, 7) - 2, octave.min(7));
    (WHICH[kind][octave].into(), i32::from(MOVED[kind][octave]) * 12)
}

/// One instrument's samples, out of the file: none for a synth sound or one that's packed.
fn read_samples(bytes: &[u8], at: Option<usize>) -> (i16, Vec<Vec<i16>>) {
    let Some(at) = at else { return (0, vec![Vec::new()]) };
    let (length, kind) = (u32_be(bytes, at) as usize, u16_be(bytes, at + 4) as i16);
    if kind < 0 || kind & 0x80 != 0 {
        return (kind, vec![Vec::new()]);
    }
    let (wide, stereo) = (kind & 0x10 != 0, kind & 0x20 != 0);
    let decode = |raw: &[u8]| {
        let mut data: Vec<i16> = if wide { raw.as_chunks::<2>().0.iter().map(|&b| i16::from_be_bytes(b)).collect() } else { widen(raw, true) };
        if kind & 0x40 != 0 {
            let mut last = 0i16;
            for v in &mut data {
                last = last.wrapping_add(*v);
                *v = last;
            }
        }
        data
    };
    let mut data = decode(part(bytes, at + 6, length));
    if stereo {
        // The left side whole and then the right, played here as one.
        let right = decode(part(bytes, at + 6 + length, length));
        for (l, r) in data.iter_mut().zip(right) {
            *l = ((i32::from(*l) + i32::from(r)) / 2) as i16;
        }
    }
    let octaves = [1, 5, 3, 2, 4, 6, 7].get(usize::from(kind as u16 & 15)).copied().unwrap_or(1);
    if octaves == 1 {
        return (kind, vec![data]);
    }
    // The highest octave first, each of the others twice as long as the one before.
    let shortest = data.len() / ((1 << octaves) - 1);
    let mut rest = data.as_slice();
    let samples = (0..octaves).map(|i| {
        let (this, after) = rest.split_at((shortest << i).min(rest.len()));
        rest = after;
        this.to_vec()
    }).collect();
    (kind, samples)
}

/// A synth or hybrid sound at `at`: its programs, and its waveforms for the song's samples. A hybrid's first waveform
/// is a whole sample.
fn read_synth(bytes: &[u8], at: usize, header: &[u8], extra: &Extra, name: &str, song: &mut Song) -> Option<Synth> {
    let hybrid = u16_be(bytes, at + 4) as i16 == -2;
    let (volumes, waves) = (usize::from(u16_be(bytes, at + 14)), usize::from(u16_be(bytes, at + 16)));
    let count = usize::from(u16_be(bytes, at + 20));
    if volumes > 128 || waves > 128 {
        return None;
    }
    let first = song.samples.len();
    for i in 0..if count <= 64 { count } else { 0 } {
        let to = u32_be(bytes, at + 278 + i * 4) as usize;
        let mut sample = Sample { name: name.into(), volume: header[6].min(64), global_volume: 64, base_rate: 8363.0, finetune: finetune(extra), bits: 8, ..Sample::default() };
        if to >= 278 {
            let to = at + to;
            if hybrid && i == 0 {
                sample.data = widen(part(bytes, to + 6, u32_be(bytes, to) as usize), true);
                let (start, length) = (usize::from(u16_be(header, 0)) * 2, usize::from(u16_be(header, 2)) * 2);
                if length > 2 {
                    sample.loop_kind = Loop::Forward;
                    (sample.loop_start, sample.loop_end) = (start.min(sample.data.len()), (start + length).min(sample.data.len()));
                }
            } else {
                sample.data = widen(part(bytes, to + 2, usize::from(u16_be(bytes, to)) * 2), true);
                (sample.loop_kind, sample.loop_end) = (Loop::Forward, sample.data.len());
            }
        }
        song.samples.push(sample);
    }
    let byte = |i: usize| extra.byte(i).unwrap_or(0);
    Some(Synth {
        volume: part(bytes, at + 22, volumes).to_vec(),
        waves: part(bytes, at + 150, waves).to_vec(),
        volume_speed: u8_at(bytes, at + 18),
        wave_speed: u8_at(bytes, at + 19),
        first,
        count: song.samples.len() - first,
        hold: byte(0),
        decay: byte(1),
    })
}

/// In 128ths of a semitone, from the file's eighths.
fn finetune(extra: &Extra) -> i16 {
    i16::from((extra.byte(3).unwrap_or(0) as i8).clamp(-8, 7)) * 16
}

/// What each note plays: the note it's played as and its sample, the first of which is `sample` (none, if 0).
fn keymap(transpose: i32, mixed: bool, count: usize, sample: usize) -> Vec<(u8, u16)> {
    // The Amiga's four channels only go up to B-3; higher notes are played in the octave below that.
    let highest = FIRST_NOTE + if mixed { 48 } else { 36 };
    (0..120).map(|key: i32| {
        let note = key + transpose;
        let (which, note) = if count > 1 {
            let note = if note < 0 { -note % 12 } else { note };
            let (which, moved) = octave_sample(count, (note / 12 - 3).max(0) as usize);
            (which, note + moved)
        } else {
            (0, note)
        };
        let note = if note >= highest { highest - 12 + (note - highest) % 12 } else { note };
        ((note + 1).clamp(1, 120) as u8, if sample > 0 { (sample + which) as u16 } else { 0 })
    }).collect()
}

fn read_instrument(bytes: &[u8], header: &[u8], at: Option<usize>, extra: &Extra, name: &str, mixed: bool, song: &mut Song) {
    if let Some(at) = at.filter(|&at| matches!(u16_be(bytes, at + 4) as i16, -1 | -2)) {
        // Up to OctaMED 6 a synth sound's notes are two octaves lower than a sample's.
        let lower = if u16_be(bytes, at + 4) as i16 == -1 && bytes[3] < b'3' { 24 } else { 0 };
        let synth = read_synth(bytes, at, header, extra, name, song);
        let sample = synth.as_ref().filter(|s| s.count > 0).map_or(0, |s| s.first + 1);
        song.instruments.push(Instrument { name: name.into(), keymap: keymap(i32::from(header[7] as i8) - lower, mixed, 1, sample), global_volume: 128, synth, ..Instrument::default() });
        return;
    }
    let (kind, samples) = read_samples(bytes, at);
    let first = song.samples.len();
    let count = samples.len();
    let transpose = i32::from(header[7] as i8) - if kind & 15 == 7 && kind > 0 { 24 } else { 0 };
    let (mut start, mut length) = (usize::from(u16_be(header, 0)) * 2, usize::from(u16_be(header, 2)) * 2);
    let mut looped = if length > 2 { Loop::Forward } else { Loop::None };
    if let (Some(s), Some(l)) = (extra.long(10), extra.long(14)) {
        (start, length) = (s, l);
    }
    let flags = extra.byte(5);
    if let Some(flags) = flags {
        looped = match flags {
            f if f & 1 == 0 => Loop::None,
            f if f & 8 != 0 => Loop::PingPong,
            _ => Loop::Forward,
        };
    }
    let loudness = if flags.is_some_and(|f| f & 4 != 0) { 0 } else { extra.byte(18).map_or(64, |v| v.min(127).div_ceil(2)) };
    for (i, data) in samples.into_iter().enumerate() {
        let (from, to) = ((start << i).min(data.len()), (start.saturating_add(length) << i).min(data.len()));
        song.samples.push(Sample {
            name: name.into(),
            loop_kind: if to > from { looped } else { Loop::None },
            loop_start: from,
            loop_end: to,
            volume: header[6].min(64),
            global_volume: loudness,
            base_rate: 8363.0,
            finetune: finetune(extra),
            bits: if kind > 0 && kind & 0x10 != 0 { 16 } else { 8 },
            data,
            ..Sample::default()
        });
    }
    let mut instrument = Instrument { name: name.into(), keymap: keymap(transpose, mixed, count, first + 1), global_volume: 128, ..Instrument::default() };
    // A note held for so many ticks and then let fall by so much a tick.
    if let (Some(hold @ 1..), Some(decay)) = (extra.byte(0), extra.byte(1)) {
        let hold = u16::from(hold);
        let gone = hold + if decay > 0 { 64 / u16::from(decay) } else { 0 };
        instrument.volume = Envelope { points: if hold > 1 { vec![(0, 64), (hold - 1, 64), (gone, 0)] } else { vec![(0, 64), (gone, 0)] }, on: true, ..Envelope::default() };
    }
    song.instruments.push(instrument);
}

/// The order of an MMD2 or MMD3 song: sections, each one a list of blocks with its own stops and jumps.
fn sections(bytes: &[u8], song_at: usize, count: usize) -> Vec<u16> {
    const STOP: u16 = u16::MAX;
    let mut orders = Vec::new();
    let (Some(lists), Some(table)) = (place(bytes, song_at + 508), place(bytes, song_at + 512)) else { return orders };
    let known = u16_be(bytes, song_at + 522);
    for i in 0..count {
        let section = u16_be(bytes, table + i * 2);
        let Some(at) = Some(section).filter(|&s| s < known).and_then(|s| place(bytes, lists + usize::from(s) * 4)) else { continue };
        let length = usize::from(u16_be(bytes, at + 40));
        let mut list: Vec<Option<u16>> = part(bytes, at + 42, length * 2).as_chunks::<2>().0.iter().map(|&b| Some(u16::from_be_bytes(b)).filter(|&p| p < 0x8000)).collect();
        if let Some(mut c) = place(bytes, at + 32) {
            while let Some(b) = bytes.get(c..c + 4) {
                let (position, what, more) = (usize::from(u16_be(b, 0)), b[2], usize::from(b[3]));
                if position >= list.len() {
                    break;
                }
                let to = usize::from(u16_be(bytes, c + 4));
                match what {
                    1 => list[position] = Some(STOP),
                    // Back is the end of a song that's played once; on leaves out what's between.
                    2 if to <= position => list[position] = Some(STOP),
                    2 => {
                        let to = to.min(list.len());
                        list[position..to].fill(None);
                    }
                    _ => {}
                }
                c += 4 + more;
            }
        }
        orders.extend(list.into_iter().flatten());
        if orders.contains(&STOP) {
            break;
        }
    }
    orders.into_iter().take_while(|&p| p != STOP).collect()
}

/// Reads a song of any of the four versions, to play.
pub fn load(bytes: &[u8]) -> Result<Song, String> {
    if !looks_like(bytes) {
        return Err(crate::i18n::tr("This isn't an OctaMED song: it doesn't begin with MMD0 to MMD3.").into());
    }
    let version = bytes[3] - b'0';
    let song_at = u32_be(bytes, 8) as usize;
    let Some(info) = bytes.get(song_at + 504..song_at + 788) else {
        return Err(crate::i18n::tr("The song is cut short.").into());
    };
    let blocks = usize::from(u16_be(info, 0));
    let length = usize::from(u16_be(info, 2));
    let (flags, flags2) = (info[263], info[264]);
    let samples = usize::from(info[283]).min(63);
    let timing = Timing { eight: flags & 0x40 != 0, mixed: flags2 & 0x80 != 0, bpm: flags2 & 0x20 != 0, rows_a_beat: (flags2 & 0x1F) + 1 };
    let mixed = version >= 2 && timing.mixed;

    // The blocks the song plays, numbered again if there are more than a song here can have.
    let mut orders = if version >= 2 { sections(bytes, song_at, length) } else { info[4..4 + length.min(256)].iter().map(|&p| p.into()).collect() };
    orders.retain(|&p| usize::from(p) < blocks);
    let mut kept: Vec<usize> = (0..blocks).collect();
    if blocks > 254 {
        kept.retain(|&p| orders.iter().any(|&o| usize::from(o) == p));
        if kept.len() > 254 {
            return Err(crate::i18n::tr("The song plays more than 254 different blocks, which is more than can be read.").into());
        }
        for order in &mut orders {
            *order = kept.iter().position(|&p| p == usize::from(*order)).unwrap_or(0) as u16;
        }
    }
    let places = u32_be(bytes, 16) as usize;
    let places: Vec<Option<usize>> = kept.iter().map(|&p| place(bytes, places.saturating_add(p * 4))).collect();
    let shapes: Vec<Block> = places.iter().flatten().map(|&at| Block::at(bytes, version, at)).collect();
    let channels = shapes.iter().map(|b| b.tracks).max().unwrap_or(4).max(4);
    if channels > 64 {
        return Err(crate::i18n::tf!("The song has {channels} tracks, and no song has more than 64: the file is damaged."));
    }
    if shapes.iter().map(|b| b.rows * channels).sum::<usize>() > MOST_CELLS {
        return Err(crate::i18n::tr("The song's blocks are bigger than any song's could be: the file is damaged.").into());
    }

    let mut song = Song::new(Format::Med, channels);
    song.tracker = format!("{} (MMD{version})", if version >= 3 { "OctaMED SoundStudio" } else if version >= 1 { "OctaMED" } else { "MED" });
    song.orders = orders.iter().map(|&p| p as u8).collect();
    song.speed = info[265].clamp(1, 32);
    let tempo = timing.tempo(u16_be(info, 260));
    song.tempo_16ths = Some(tempo);
    song.tempo = (tempo / 16).clamp(32, 255) as u8;
    song.fast_slides = flags & 0x20 == 0;
    song.least_period = if mixed { 55.0 * 4.0 } else { 113.0 * 4.0 };
    song.octave_shift = if version >= 3 { 0 } else { 2 };
    if info[282] > 0 {
        song.global_volume = info[282].min(64) * 2;
    }
    // The Amiga's channels are left, right, right, left.
    song.pans = (0..channels).map(|c| if matches!(c % 4, 0 | 3) { 64 } else { 192 }).collect();
    if version < 2 {
        for (volume, &v) in song.channel_volumes.iter_mut().zip(&info[266..282]) {
            *volume = v.min(64);
        }
    } else {
        if let Some(at) = place(bytes, song_at + 516) {
            for (c, volume) in song.channel_volumes.iter_mut().enumerate() {
                *volume = u8_at(bytes, at + c).min(64);
            }
        }
        let free = mixed && u32_be(bytes, song_at + 528) & 2 != 0;
        if (free || version > 2) && let Some(at) = place(bytes, song_at + 524) {
            for (c, pan) in song.pans.iter_mut().enumerate() {
                *pan = ((i32::from(u8_at(bytes, at + c) as i8).clamp(-16, 16) + 16) * 8).min(255) as u8;
            }
        }
        let louder = u16_be(bytes, song_at + 532).min(800);
        // Of a level that leaves room for the song to ask for more.
        song.loudness = 0.67 * if louder > 0 { f32::from(louder) / 100.0 } else { 1.0 } * if free { 0.5 } else { 1.0 };
    }

    if mixed && let Some(kind @ 1..=2) = info.get(4 + 28) {
        song.echo = Some(Echo { crossed: *kind == 2, halvings: info[4 + 29].clamp(1, 6), milliseconds: u16_be(info, 4 + 30).clamp(1, 2000) });
    }

    // The optional part: what later versions say of the instruments, their names, the song's name and its message.
    let more = place(bytes, 32);
    let table = |at: usize| more.and_then(|m| Some((place(bytes, m + at)?, usize::from(u16_be(bytes, m + at + 4)), usize::from(u16_be(bytes, m + at + 6)))));
    let row = |table: Option<(usize, usize, usize)>, i: usize| table.filter(|t| i < t.1).map_or(&[][..], |(at, _, size)| part(bytes, at + i * size, size));
    let (extras, names) = (table(4), table(20));
    let list = place(bytes, 24);
    for i in 0..samples {
        let at = list.and_then(|l| place(bytes, l + i * 4));
        read_instrument(bytes, &bytes[song_at + i * 8..song_at + i * 8 + 8], at, &Extra(row(extras, i)), &text(row(names, i)), mixed, &mut song);
    }
    if let Some(more) = more {
        let words = |at: usize| place(bytes, more + at).map_or(&[][..], |to| part(bytes, to, u32_be(bytes, more + at + 4) as usize));
        song.title = text(words(44));
        let mut message = vec![words(12)];
        if let Some(about) = place(bytes, more + 56).filter(|&at| u16_be(bytes, at + 6) == 1) {
            message.push(part(bytes, about + 12, u32_be(bytes, about + 8) as usize));
        }
        song.message = message.iter().map(|m| m.split(|&b| b == b'\n').map(text).collect::<Vec<_>>().join("\n")).filter(|m| !m.trim().is_empty()).collect::<Vec<_>>().join("\n\n");
    }

    let transpose = FIRST_NOTE + i32::from(info[262] as i8) - if version > 2 { 24 } else { 0 };
    let mut rules = Rules { timing, hex: flags & 0x10 != 0, fine_volume: false, speed: song.speed };
    song.patterns = places.iter().map(|at| at.map_or_else(|| Pattern::empty(64, channels), |at| read_block(bytes, version, at, channels, transpose, &mut rules))).collect();
    if song.patterns.is_empty() || song.orders.is_empty() {
        return Err(crate::i18n::tr("The song has nothing in it to play.").into());
    }
    Ok(song)
}

/// The song as the other trackers can hold it: an instrument for each sample with its notes as they're played,
/// slides that make up for being played on one tick fewer, each channel's side beside its notes, no pattern over 256
/// rows and no tempo over 255.
pub fn plain(song: &Song) -> Song {
    let mut out = short_patterns(song);
    let song = &out.clone();
    let quick = |cell: &Cell| matches!(cell.fx, Fx::Bpm(t) if t > 255 * 16);
    let half = song.tempo_16ths.is_some_and(|t| t > 255 * 16) || song.patterns.iter().flat_map(|p| &p.cells).any(quick);
    let speed = |s: u8| if half { s.div_ceil(2).max(1) } else { s };
    let tempo = |t: u16| (f64::from(t) / if half { 32.0 } else { 16.0 }).round().clamp(32.0, 255.0) as u8;
    out.speed = speed(song.speed);
    out.tempo = song.tempo_16ths.map_or(song.tempo, tempo);
    out.tempo_16ths = None;
    out.echo = None;
    let ticks = |s: u8| f64::from(if song.fast_slides { s } else { s.saturating_sub(1).max(1) });
    let more = ticks(song.speed) / f64::from(out.speed.saturating_sub(1).max(1));
    let slide = |p: u8, most: f64| if p == 0 { 0 } else { (f64::from(p) * more).round().clamp(1.0, most) as u8 };
    let slides = |p: u8| slide(p >> 4, 15.0) << 4 | slide(p & 15, 15.0);
    // Which of the new instruments an instrument's sample is: the first keeps the instrument's number.
    let mut slots: Vec<(usize, usize)> = Vec::new();
    // Nothing but the sample itself can say how loud it always is.
    let sample = |number: usize| {
        let mut sample = number.checked_sub(1).and_then(|s| song.samples.get(s)).cloned().unwrap_or_default();
        if sample.global_volume < 64 {
            for v in &mut sample.data {
                *v = (i32::from(*v) * i32::from(sample.global_volume) / 64) as i16;
            }
        }
        sample
    };
    out.samples.clear();
    for (i, instrument) in song.instruments.iter().enumerate() {
        let used = instrument.keymap.get(FIRST_NOTE as usize + 12).map_or(0, |k| usize::from(k.1));
        slots.push((i, used));
        out.samples.push(match &instrument.synth {
            Some(synth) => super::med_synth::recorded(synth, &song.samples, 2.5 / song.tempo_16ths.map_or(f64::from(song.tempo), |t| f64::from(t) / 16.0)),
            None => sample(used),
        });
    }
    let mut playing = vec![(0usize, 0usize); song.channels];
    let mut done = vec![false; song.patterns.len()];
    for &order in &song.orders {
        let Some(pattern) = out.patterns.get_mut(usize::from(order)) else { continue };
        if std::mem::replace(&mut done[usize::from(order)], true) {
            continue;
        }
        for (i, cell) in pattern.cells.iter_mut().enumerate() {
            let now = &mut playing[i % song.channels];
            if cell.instrument > 0 {
                *now = (usize::from(cell.instrument), usize::from(cell.instrument));
            }
            if (1..=120).contains(&cell.note)
                && let Some(&(note, number)) = now.0.checked_sub(1).and_then(|n| song.instruments.get(n)).and_then(|n| n.keymap.get(usize::from(cell.note) - 1))
            {
                let wanted = (now.0 - 1, usize::from(number));
                let slot = slots.iter().position(|&s| s == wanted).unwrap_or_else(|| {
                    slots.push(wanted);
                    out.samples.push(sample(wanted.1));
                    slots.len() - 1
                });
                cell.note = note;
                if slot + 1 != now.1 && slot < 128 {
                    cell.instrument = slot as u8 + 1;
                    now.1 = slot + 1;
                }
            }
            let pan = song.pans[i % song.channels];
            if cell.instrument > 0 && pan != 128 && cell.vol == Vol::None {
                cell.vol = Vol::Pan(pan);
            }
            cell.fx = match cell.fx {
                Fx::Bpm(t) => Fx::Tempo(tempo(t)),
                Fx::Speed(s) => Fx::Speed(speed(s)),
                Fx::DeepVibrato(p) => Fx::Vibrato(p & 0xF0 | ((p & 15) * 2).min(15)),
                Fx::PortaUp(p) => Fx::PortaUp(slide(p, 255.0)),
                Fx::PortaDown(p) => Fx::PortaDown(slide(p, 255.0)),
                Fx::TonePorta(p) => Fx::TonePorta(slide(p, 255.0)),
                Fx::VolSlide(p) => Fx::VolSlide(slides(p)),
                Fx::TonePortaVolSlide(p) => Fx::TonePortaVolSlide(slides(p)),
                Fx::VibratoVolSlide(p) => Fx::VibratoVolSlide(slides(p)),
                other => other,
            };
        }
    }
    out.instruments.clear();
    out
}

/// The song with every pattern of more than 256 rows in as many as it takes.
fn short_patterns(song: &Song) -> Song {
    const MOST: usize = 256;
    let parts = |p: u8| song.patterns.get(usize::from(p)).map_or(1, |p| p.rows.div_ceil(MOST).max(1));
    let total: usize = song.patterns.iter().map(|p| p.rows.div_ceil(MOST).max(1)).sum();
    let mut out = song.clone();
    if total == song.patterns.len() || total > 254 {
        return out;
    }
    // Where each pattern's parts begin, and where each place in the order goes.
    let firsts: Vec<usize> = song.patterns.iter().scan(0, |at, p| Some(std::mem::replace(at, *at + p.rows.div_ceil(MOST).max(1)))).collect();
    let mut places = Vec::new();
    out.orders.clear();
    for &p in &song.orders {
        places.push(out.orders.len());
        match firsts.get(usize::from(p)) {
            Some(&first) => out.orders.extend((first..first + parts(p)).map(|p| p as u8)),
            None => out.orders.push(p),
        }
    }
    out.restart = places.get(song.restart).copied().unwrap_or(0);
    out.patterns = song.patterns.iter().flat_map(|p| p.cells.chunks((MOST * song.channels).max(1)).map(|cells| Pattern { rows: cells.len() / song.channels, cells: cells.to_vec() })).collect();
    for cell in out.patterns.iter_mut().flat_map(|p| &mut p.cells) {
        if let Fx::Jump(to) = cell.fx {
            cell.fx = Fx::Jump(places.get(usize::from(to)).map_or(255, |&p| p.min(255)) as u8);
        }
    }
    out
}

//! A MIDI file made into a tracker song (`tracker::Song`): the arrangement of `midi_arrange` put in patterns, with
//! instruments from a SoundFont the person has chosen, or made by Limoniter in code (`midi_made`). The song plays in
//! the module player, saves as WAV and opens in the tracker like any module. The choices (the target, rows to a beat,
//! quantising, which channels, the SoundFont) are remembered in a side file.

use crate::midi_arrange::{Arrangement, Options, Placed, Sound, Target, arrange};
use crate::midi_file::{self, MidiFile};
use crate::midi_made::{self, Made};
use crate::soundfont::player::Bank;
use crate::soundfont::{Picked, SoundFont};
use crate::tracker::{Cell, Envelope, Fx, Format, Instrument, Loop, NOTE_CUT, NOTE_OFF, Pattern, Sample, Song, Vol, effect};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Everything chosen for an import.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub options: Options,
    pub soundfont: Option<PathBuf>,
    /// Play plays the module made, and not the song as it's written.
    pub as_module: bool,
}

/// A song made, whose message says what was done and left out.
pub struct Imported {
    pub song: Song,
}

/// Where an instrument's sound comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    Font { bank: u16, program: u8 },
    Family(u8),
    FontDrum(u8),
    MadeDrum(u8),
}

impl Source {
    fn is_drum(self) -> bool {
        matches!(self, Source::FontDrum(_) | Source::MadeDrum(_))
    }
    fn family(self) -> Option<u8> {
        match self {
            Source::Font { program, .. } => Some(midi_made::family_of(program)),
            Source::Family(f) => Some(f),
            _ => None,
        }
    }
}

/// What one instrument is in the song.
struct Built {
    name: String,
    /// Song sample numbers (from 1) for each tracker note 1 to 120, for the PC; the one sample for the Amiga.
    keymap: Vec<u16>,
    /// A drum plays at one note.
    fixed_note: Option<u8>,
    sustained: bool,
    envelope: Option<crate::soundfont::Envelope>,
    attack: f32,
}

/// A tracker speed and tempo that make a row last a beat over `rows_per_beat` at these beats a minute.
pub fn speed_and_tempo(bpm: f64, rows_per_beat: u8) -> (u8, u8) {
    let mut best: Option<(i64, i32, u8, u8)> = None;
    for speed in 1..=31u8 {
        let exact = f64::from(speed) * bpm * f64::from(rows_per_beat) / 24.0;
        let tempo = exact.round();
        if !(32.0..=255.0).contains(&tempo) {
            continue;
        }
        let error = ((tempo - exact).abs() / exact * 1000.0).round() as i64;
        let key = (error, (i32::from(speed) - 6).abs(), speed, tempo as u8);
        if best.is_none_or(|b| (key.0, key.1) < (b.0, b.1)) {
            best = Some(key);
        }
    }
    match best {
        Some((_, _, s, t)) => (s, t),
        None => (6, (6.0 * bpm * f64::from(rows_per_beat) / 24.0).round().clamp(32.0, 255.0) as u8),
    }
}

fn resample(data: &[i16], from: f32, to: f32) -> Vec<i16> {
    if (from - to).abs() < 1.0 || data.is_empty() {
        return data.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    let length = (data.len() as f64 / ratio).floor().max(1.0) as usize;
    (0..length)
        .map(|i| {
            let at = i as f64 * ratio;
            let k = at as usize;
            let f = at - k as f64;
            let (a, b) = (f64::from(data[k.min(data.len() - 1)]), f64::from(data[(k + 1).min(data.len() - 1)]));
            (a + (b - a) * f) as i16
        })
        .collect()
}

/// 8-bit with a little noise to hide the steps, kept in a 16-bit sample.
fn dither8(data: &[i16]) -> Vec<i16> {
    let mut seed = 0x1234_5678u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f32::from((seed >> 8) as u16 & 0xFF) / 255.0
    };
    data.iter().map(|&s| {
        let x = f32::from(s) / 256.0 + rand() - rand();
        (x.round().clamp(-128.0, 127.0) as i16) << 8
    }).collect()
}

struct Raw<'a> {
    name: String,
    data: &'a [i16],
    rate: f32,
    root: u8,
    cents: i32,
    looped: Option<(usize, usize)>,
    volume: f32,
    pan: Option<f32>,
}

fn sample_of(raw: Raw, amiga: bool) -> Sample {
    let semis = (raw.cents as f32 / 100.0).round() as i32;
    let rest = raw.cents - semis * 100;
    let mut relative = 60 - i32::from(raw.root) + semis;
    let (mut data, mut rate, mut looped) = (raw.data.to_vec(), raw.rate, raw.looped);
    let mut bits = 16;
    if amiga {
        // The Amiga's table plays a sample at about 8287 Hz at its middle note: bring the sample to that, or an octave
        // or two above, and say so in the note it's played as.
        let k = (raw.rate / 8287.0).log2().floor().clamp(0.0, 2.0) as i32;
        let target = 8287.0 * 2f32.powi(k);
        data = resample(&data, raw.rate, target);
        looped = looped.map(|(a, b)| ((a as f32 * target / raw.rate) as usize, (b as f32 * target / raw.rate) as usize));
        rate = target;
        relative += 12 * k;
        data.truncate(131_070);
        data = dither8(&data);
        bits = 8;
    }
    let loop_kind = match looped {
        Some((a, b)) if b > a + 1 && b <= data.len() => Loop::Forward,
        _ => Loop::None,
    };
    let (loop_start, loop_end) = match (loop_kind, looped) {
        (Loop::Forward, Some((a, b))) => (a, b.min(data.len())),
        _ => (0, 0),
    };
    let _ = rate;
    Sample {
        name: raw.name.chars().take(22).collect(),
        loop_kind,
        loop_start,
        loop_end,
        volume: (64.0 * raw.volume).round().clamp(1.0, 64.0) as u8,
        global_volume: 64,
        pan: if amiga { None } else { Some((128.0 + raw.pan.unwrap_or(0.0) * 127.0).round().clamp(0.0, 255.0) as u8) },
        base_rate: if amiga { 8363.0 } else { rate },
        relative: relative.clamp(-128, 127) as i8,
        finetune: (rest as f32 * 1.28).round() as i16,
        bits,
        data,
        ..Sample::default()
    }
}

/// Reading and remembering a SoundFont: the last one read stays.
fn font_cache() -> &'static Mutex<Option<(PathBuf, u64, Arc<SoundFont>)>> {
    static CACHE: Mutex<Option<(PathBuf, u64, Arc<SoundFont>)>> = Mutex::new(None);
    &CACHE
}

pub fn load_font(path: &std::path::Path) -> Result<Arc<SoundFont>, String> {
    let meta = std::fs::metadata(path).map_err(|e| crate::i18n::tf!("The SoundFont couldn't be read ({e})."))?;
    let stamp = meta.len() ^ meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    {
        let cache = font_cache().lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((p, s, f)) = cache.as_ref()
            && p == path
            && *s == stamp
        {
            return Ok(f.clone());
        }
    }
    let mut file = std::fs::File::open(path).map_err(|e| crate::i18n::tf!("The SoundFont couldn't be read ({e})."))?;
    let font = Arc::new(SoundFont::read_from(&mut file)?);
    *font_cache().lock().unwrap_or_else(PoisonError::into_inner) = Some((path.to_path_buf(), stamp, font.clone()));
    Ok(font)
}

/// A SoundFont being read on a thread of its own, as a big one takes seconds. Nothing, until it's been read.
pub type Reading = Arc<OnceLock<Result<Arc<Bank>, String>>>;

/// One that's small is read before this, so that nothing's said of it, nor another sound heard in its place.
const AT_ONCE: std::time::Duration = std::time::Duration::from_millis(60);

/// Reads a SoundFont on another thread, and makes it ready to play.
pub fn read_apart(read: impl FnOnce() -> Result<Arc<Bank>, String> + Send + 'static) -> Reading {
    let reading = Reading::default();
    let done = reading.clone();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Whatever's in the file, nobody's to be left waiting for ever.
        let bank = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read));
        _ = done.set(bank.unwrap_or_else(|_| Err(crate::i18n::tr("The SoundFont is damaged.").to_string())));
        _ = send.send(());
    });
    _ = receive.recv_timeout(AT_ONCE);
    reading
}

/// The same for a file.
pub fn load_apart(path: &std::path::Path) -> Reading {
    let path = path.to_path_buf();
    read_apart(move || load_font(&path).map(crate::soundfont::player::ready))
}

fn source_of(sound: Sound, font: Option<&SoundFont>) -> Source {
    match (sound, font) {
        (Sound::Melodic { bank, program }, Some(f)) if f.has(bank, program) => Source::Font { bank, program },
        (Sound::Melodic { program, .. }, _) => Source::Family(midi_made::family_of(program)),
        (Sound::Drum { key }, Some(f)) if f.has(128, 0) && f.pick(128, 0, key, 100).is_some() => Source::FontDrum(key),
        (Sound::Drum { key }, _) => Source::MadeDrum(key),
    }
}

/// Builds the instrument for a source: its samples go in the song, and what plays them is returned.
fn build(source: Source, notes: &[&Placed], font: Option<&SoundFont>, song: &mut Song, amiga: bool, number: usize) -> Built {
    let add = |song: &mut Song, s: Sample| {
        song.samples.push(s);
        song.samples.len() as u16
    };
    let made = |m: &Made, name: &str| Raw { name: name.to_string(), data: &[], rate: m.rate, root: 60, cents: 0, looped: m.looped, volume: 0.9, pan: None };
    let _ = number;
    let (mut built, keys): (Built, Vec<u8>) = match source {
        Source::Family(f) => {
            let m = midi_made::melodic(f);
            let mut r = made(&m, &m.name);
            r.data = &m.data;
            let n = add(song, sample_of(r, amiga));
            (Built { name: m.name.clone(), keymap: vec![n; 120], fixed_note: None, sustained: m.sustained, envelope: None, attack: m.attack }, Vec::new())
        }
        Source::MadeDrum(key) => {
            let m = midi_made::drum(key);
            let mut r = made(&m, midi_made::drum_name(key));
            r.data = &m.data;
            r.name = format!("{} {key}", midi_made::drum_name(key));
            let n = add(song, sample_of(r, amiga));
            (Built { name: format!("{} {key}", midi_made::drum_name(key)), keymap: vec![n; 120], fixed_note: Some(49), sustained: false, envelope: None, attack: 0.0 }, Vec::new())
        }
        Source::FontDrum(key) => {
            let p = font.and_then(|f| f.pick(128, 0, key, 100)).expect("the drum was found before");
            let n = add(song, sample_of(picked_raw(&p), amiga));
            let note = (i32::from(p.root_key) - 11).clamp(1, 120) as u8;
            (Built { name: p.name.clone(), keymap: vec![n; 120], fixed_note: Some(note), sustained: false, envelope: None, attack: 0.0 }, Vec::new())
        }
        Source::Font { bank, program } => {
            let f = font.expect("a font source has a font");
            let mut used: Vec<u8> = notes.iter().map(|n| n.key).collect();
            used.sort_unstable();
            used.dedup();
            (Built { name: String::new(), keymap: vec![0; 120], fixed_note: None, sustained: true, envelope: None, attack: 0.0 }, {
                let _ = (bank, program, f);
                used
            })
        }
    };
    if let Source::Font { bank, program } = source {
        let f = font.expect("a font source has a font");
        // One sample for each key's zone, shared where keys land on the same one; the Amiga has one only: the middle key.
        let keys: Vec<u8> = if amiga { vec![keys[keys.len() / 2]] } else { keys };
        let mut by_key: Vec<(u8, u16)> = Vec::new();
        let mut known: Vec<(String, usize, u8, i32, bool, u16)> = Vec::new();
        for &key in &keys {
            let (pick, sample_number) = match f.pick(bank, program, key, 100) {
                Some(p) => {
                    let id = (p.name.clone(), p.data.len(), p.root_key, p.tune_cents, p.looped.is_some());
                    if let Some(k) = known.iter().find(|k| (k.0.clone(), k.1, k.2, k.3, k.4) == id) {
                        (Some(p), k.5)
                    } else {
                        let n = add(song, sample_of(picked_raw(&p), amiga));
                        known.push((id.0, id.1, id.2, id.3, id.4, n));
                        (Some(p), n)
                    }
                }
                None => {
                    let m = midi_made::melodic(midi_made::family_of(program));
                    let mut r = made(&m, &m.name);
                    r.data = &m.data;
                    (None, add(song, sample_of(r, amiga)))
                }
            };
            if let Some(p) = pick
                && built.name.is_empty()
            {
                built.name = p.preset.clone();
                built.envelope = Some(p.envelope);
                built.sustained = p.looped.is_some();
            }
            by_key.push((key, sample_number));
        }
        if built.name.is_empty() {
            built.name = midi_made::family_name(midi_made::family_of(program)).to_string();
        }
        for note in 1..=120usize {
            let key = note as i32 + 11;
            if let Some(&(_, n)) = by_key.iter().min_by_key(|(k, _)| (i32::from(*k) - key).abs()) {
                built.keymap[note - 1] = n;
            }
        }
    }
    built
}

fn picked_raw(p: &Picked) -> Raw<'_> {
    Raw { name: p.name.clone(), data: &p.data, rate: p.rate as f32, root: p.root_key, cents: p.tune_cents, looped: p.looped, volume: p.volume, pan: Some(p.pan) }
}

/// What a note of an arrangement is in a song's patterns.
pub(crate) struct Played {
    pub instrument: u8,
    pub note: u8,
    /// How far from its own notes a bend's notes are, where the sample isn't tuned as the rest are.
    pub bends: i8,
    /// It's left to end by itself.
    pub rings: bool,
    /// Where its sample is, if its notes are to be moved from there.
    pub pan: Option<u8>,
}

/// An arrangement put in patterns of 64 rows: the notes and their ends, volumes, bends and tempos. The song begins at
/// the speed and tempo of its first (`speed_and_tempo`).
pub(crate) fn lay_out(a: &Arrangement, channels: usize, amiga: bool, played: &dyn Fn(&Placed) -> Played) -> Vec<Pattern> {
    let total = a.total_rows;
    let speed0 = speed_and_tempo(a.tempos.first().map_or(120.0, |t| t.1), a.rows_per_beat).0;
    let patterns = total.div_ceil(64).max(1);
    let mut cells = vec![Cell::default(); patterns * 64 * channels];
    let xm = !amiga;
    let at = |row: usize, track: usize| row * channels + track;
    // Speed at each row, for note delays.
    let mut speeds: Vec<u8> = vec![speed0; total + 1];
    let mut tempo_cells: Vec<(usize, u8, u8, bool)> = Vec::new();
    {
        let mut now = speed0;
        let mut from = 0;
        for &(row, bpm) in a.tempos.iter().skip(1) {
            let (s, t) = speed_and_tempo(bpm, a.rows_per_beat);
            for sp in speeds.iter_mut().take(row.min(total) + 1).skip(from) {
                *sp = now;
            }
            from = row.min(total);
            tempo_cells.push((row, s, t, s != now));
            now = s;
        }
        for sp in speeds.iter_mut().skip(from) {
            *sp = now;
        }
    }
    let set_fx = |cells: &mut Vec<Cell>, row: usize, track: usize, number: u8, param: u8| -> bool {
        let c = &mut cells[at(row, track)];
        if c.fx != Fx::None {
            return false;
        }
        (c.fx, c.shown) = effect(number, param, xm);
        c.fx != Fx::None
    };
    let mut last_pan = vec![128u8; channels];
    let mut order_notes: Vec<&Placed> = a.notes.iter().collect();
    order_notes.sort_by_key(|n| (n.row, n.track));
    for n in &order_notes {
        if n.row >= total || n.track >= channels {
            continue;
        }
        let by = played(n);
        let c = &mut cells[at(n.row, n.track)];
        (c.note, c.instrument) = (by.note, by.instrument);
        if xm {
            c.vol = Vol::Set(n.volume);
        } else if n.volume < 64 {
            (c.fx, c.shown) = effect(0xC, n.volume, false);
        }
        if let Some(own) = by.pan {
            // An instrument's number puts the track where its sample is.
            if xm && n.pan.abs_diff(own) > 8 {
                set_fx(&mut cells, n.row, n.track, 8, n.pan);
            }
        } else if xm && n.pan.abs_diff(last_pan[n.track]) > 12 && set_fx(&mut cells, n.row, n.track, 8, n.pan) {
            last_pan[n.track] = n.pan;
        }
        let ticks = (n.delay * f32::from(speeds[n.row])).round() as u8;
        if ticks >= 1 && ticks < speeds[n.row] {
            set_fx(&mut cells, n.row, n.track, 0xE, 0xD0 | ticks.min(15));
        }
    }
    // Where a note ends: let go of (so the instrument's envelope releases) or cut.
    for n in &a.notes {
        if played(n).rings || n.end_row >= total || n.track >= channels {
            continue;
        }
        let c = &mut cells[at(n.end_row, n.track)];
        if c.note == 0 {
            c.note = if xm { NOTE_OFF } else { NOTE_CUT };
        }
    }
    // Volume moves.
    for v in &a.volumes {
        if v.row >= total || v.track >= channels {
            continue;
        }
        let c = &mut cells[at(v.row, v.track)];
        if c.note != 0 {
            continue;
        }
        if xm {
            if c.vol == Vol::None {
                c.vol = Vol::Set(v.volume);
            }
        } else {
            set_fx(&mut cells, v.row, v.track, 0xC, v.volume);
        }
    }
    // Pitch bends as portamento to the note the wheel makes.
    for g in &a.glides {
        if g.row >= total || g.track >= channels {
            continue;
        }
        let up = played(&a.notes[g.of]).bends;
        let c = &cells[at(g.row, g.track)];
        if c.note != 0 || c.fx != Fx::None {
            continue;
        }
        let ticks = (g.rows.min(2) as f64 * (f64::from(speeds[g.row]) - 1.0)).max(1.0);
        let steps = f64::from((i32::from(g.note) - i32::from(g.from)).abs());
        let param = if xm {
            (steps * 16.0 / ticks).ceil()
        } else {
            let period = 428.0 * 2f64.powf(-(f64::from(g.from) + f64::from(up) - 49.0) / 12.0);
            (steps * period * 0.06 / ticks).ceil()
        };
        let param = param.clamp(1.0, 255.0) as u8;
        if set_fx(&mut cells, g.row, g.track, 3, param) {
            cells[at(g.row, g.track)].note = (i16::from(g.note) + i16::from(up)).clamp(1, 120) as u8;
        }
    }
    // The tempo changes, each on a track whose effect is free.
    for &(row, s, t, speed_changes) in &tempo_cells {
        if row >= total {
            continue;
        }
        let place = |cells: &mut Vec<Cell>, number: u8, param: u8| {
            let track = (0..channels).find(|&c| cells[at(row, c)].fx == Fx::None).unwrap_or(0);
            let cell = &mut cells[at(row, track)];
            (cell.fx, cell.shown) = effect(number, param, xm);
        };
        if speed_changes {
            place(&mut cells, 0xF, s);
        }
        place(&mut cells, 0xF, t);
    }
    let pattern = |p: usize| {
        let rows = if amiga { 64 } else { (total - p * 64).min(64) };
        Pattern { rows, cells: cells[p * 64 * channels..(p * 64 + rows) * channels].to_vec() }
    };
    (0..patterns).map(pattern).collect()
}

/// A volume envelope in a song's ticks, for a SoundFont's or for a plain sound: its points, the one it holds at, and
/// the seconds it takes to go when it's let go.
pub(crate) fn envelope_of(font: Option<crate::soundfont::Envelope>, attack: f32, sustained: bool, ticks_per_second: f64) -> (Vec<(u16, u8)>, usize, f32) {
    let t = |s: f32| ((f64::from(s) * ticks_per_second).round() as u16).max(1);
    let Some(e) = font else {
        return if sustained { (vec![(0, 0), (t(attack), 64)], 1, 0.15) } else { (vec![(0, 64), (1, 64)], 1, 0.5) };
    };
    let a1 = t(e.attack);
    let mut pts = vec![(0u16, 0u8), (a1, 64)];
    let mut at = a1;
    if e.hold > 0.01 {
        at += t(e.hold);
        pts.push((at, 64));
    }
    let mut sus = pts.len() - 1;
    if e.sustain < 0.97 {
        at += t(e.decay.min(8.0));
        pts.push((at, (64.0 * e.sustain).round().max(1.0) as u8));
        sus = pts.len() - 1;
    }
    (pts, sus, e.release)
}

/// Makes a song from a MIDI file read.
pub fn make(file: &MidiFile, name: &str, choices: &Choices, font: Option<&SoundFont>) -> Result<Imported, String> {
    let amiga = choices.options.target.amiga();
    let arrangement = arrange(file, &choices.options);
    if arrangement.notes.is_empty() {
        return Err(crate::i18n::tr("There are no notes to play in this MIDI file with these choices.").into());
    }
    song_of(file, name, choices, font, &arrangement, amiga)
}

fn song_of(file: &MidiFile, name: &str, choices: &Choices, font: Option<&SoundFont>, a: &Arrangement, amiga: bool) -> Result<Imported, String> {
    let target = choices.options.target;
    let mut song = Song::new(if amiga { Format::Mod } else { Format::Xm }, if amiga { target.tracks() } else { a.tracks_used.max(2) });
    let channels = song.channels;
    song.title = {
        let t = if a.title.is_empty() { std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { a.title.clone() };
        t.chars().take(20).collect()
    };
    song.tracker = crate::i18n::tr("Limoniter MIDI import").to_string();
    if amiga {
        song.pans = (0..channels).map(|c| if matches!(c % 4, 0 | 3) { 64 } else { 192 }).collect();
        song.octave_shift = 2;
    } else {
        song.linear = true;
    }
    let (speed0, tempo0) = speed_and_tempo(a.tempos.first().map_or(120.0, |t| t.1), a.rows_per_beat);
    song.speed = speed0;
    song.tempo = tempo0;
    let ticks_per_second = f64::from(tempo0) * 0.4;

    // Which sources, most used first when there are more than a song holds.
    let mut sources: Vec<Source> = Vec::new();
    let mut counts: Vec<usize> = Vec::new();
    let mut source_of_sound: Vec<usize> = Vec::new();
    for s in &a.sounds {
        let src = source_of(*s, font);
        let i = sources.iter().position(|&x| x == src).unwrap_or_else(|| {
            sources.push(src);
            counts.push(0);
            sources.len() - 1
        });
        source_of_sound.push(i);
    }
    for n in &a.notes {
        counts[source_of_sound[n.sound]] += 1;
    }
    let limit = if amiga { 31 } else { 128 };
    let mut order: Vec<usize> = (0..sources.len()).filter(|&i| counts[i] > 0).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(counts[i]));
    let mut kept: Vec<usize> = order.iter().copied().take(limit).collect();
    kept.sort_unstable();
    let mut remapped = 0usize;
    let mut final_of: Vec<Option<usize>> = vec![None; sources.len()];
    for &k in &kept {
        final_of[k] = Some(k);
    }
    for &i in order.iter().skip(limit) {
        let want = sources[i];
        let target_source = kept.iter().copied().filter(|&k| sources[k].is_drum() == want.is_drum()).max_by_key(|&k| (want.family().is_some() && sources[k].family() == want.family(), counts[k])).or_else(|| kept.first().copied());
        final_of[i] = target_source;
        remapped += counts[i];
    }
    // The instruments, in the order the sources were first used.
    let mut instrument_of: Vec<usize> = vec![0; sources.len()];
    let mut builts: Vec<Built> = Vec::new();
    for &k in &kept {
        let notes: Vec<&Placed> = a.notes.iter().filter(|n| source_of_sound[n.sound] == k || (final_of[source_of_sound[n.sound]] == Some(k) && kept.iter().all(|&o| o != source_of_sound[n.sound]))).collect();
        instrument_of[k] = builts.len();
        let built = build(sources[k], &notes, font, &mut song, amiga, builts.len());
        builts.push(built);
    }
    for i in 0..sources.len() {
        if let Some(f) = final_of[i]
            && !kept.contains(&i)
        {
            instrument_of[i] = instrument_of[f];
        }
    }
    if !amiga {
        for b in &builts {
            let drum = b.fixed_note.is_some();
            let mut inst = Instrument { name: b.name.chars().take(22).collect(), keymap: (0..120).map(|n| (n as u8 + 1, b.keymap[n])).collect(), global_volume: 128, ..Instrument::default() };
            if !drum {
                let (points, sustain, release) = envelope_of(b.envelope, b.attack, b.sustained, ticks_per_second);
                inst.volume = Envelope { points, on: true, sustain: Some((sustain, sustain)), looped: None };
                inst.fadeout = (1.0 / (f64::from(release.max(0.02)) * ticks_per_second)).min(1.0) as f32;
            }
            song.instruments.push(inst);
        }
    }

    song.patterns = lay_out(a, channels, amiga, &|n| {
        let inst = instrument_of[source_of_sound[n.sound]];
        let b = &builts[inst];
        Played { instrument: if amiga { b.keymap[0] as u8 } else { inst as u8 + 1 }, note: b.fixed_note.unwrap_or(n.note), bends: 0, rings: b.fixed_note.is_some(), pan: None }
    });
    song.orders = (0..song.patterns.len()).map(|p| p as u8).collect();

    // The report.
    let r = &a.report;
    let mut lines: Vec<String> = Vec::new();
    lines.push(crate::i18n::tf!("MIDI file of type {} with {} tracks, {} notes; made into {}.", file.format, file.tracks.len(), r.notes, crate::i18n::tr(target.label())));
    lines.push(crate::i18n::tf!("{} rows to a beat, notes moved to the rows {}%.", a.rows_per_beat, (choices.options.quantise * 100.0).round()));
    if let Some((n, d)) = r.time_signature {
        lines.push(crate::i18n::tf!("Time signature {}/{}.", n, d));
    }
    if let Some((sharps, minor)) = r.key_signature {
        lines.push(crate::i18n::tf!("Key signature: {} {}.", sharps.abs(), crate::i18n::tr(if sharps < 0 { if minor { "flats, minor" } else { "flats, major" } } else if minor { "sharps, minor" } else { "sharps, major" })));
    }
    lines.push(crate::i18n::tf!("{} notes placed on {} tracks; most at once in the file: {}.", r.placed, a.tracks_used, r.polyphony));
    if r.dropped > 0 || r.shortened > 0 {
        lines.push(crate::i18n::tf!("Left out to fit {} tracks: {} notes dropped and {} cut short (inner voices go before melody and bass).", target.tracks(), r.dropped, r.shortened));
    }
    if !r.lost.is_empty() {
        lines.push(crate::i18n::tf!("No notes left of MIDI channels: {}.", r.lost.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")));
    }
    if !r.left_out.is_empty() {
        lines.push(crate::i18n::tf!("MIDI channels not taken: {}.", r.left_out.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")));
    }
    if r.tempo_changes > 0 {
        lines.push(crate::i18n::tf!("{} tempo changes written as speed and tempo effects.", r.tempo_changes));
    }
    if r.glides > 0 {
        lines.push(crate::i18n::tf!("{} pitch bends written as portamento.", r.glides));
    }
    if remapped > 0 {
        lines.push(crate::i18n::tf!("More instruments than {} fit: {} notes use a similar one.", limit, remapped));
    }
    if r.truncated {
        lines.push(crate::i18n::tr("The music is longer than a module holds; the end was cut off.").to_string());
    }
    match (font, &choices.soundfont) {
        (Some(f), _) => lines.push(crate::i18n::tf!("Instruments from the SoundFont {}.", if f.name.is_empty() { crate::i18n::tr("(unnamed)").to_string() } else { f.name.clone() })),
        (None, Some(p)) => lines.push(crate::i18n::tf!("The SoundFont {} couldn't be used; instruments were made by Limoniter.", p.display())),
        (None, None) => lines.push(crate::i18n::tr("No SoundFont chosen: instruments were made by Limoniter, one for each General MIDI family.").to_string()),
    }
    if amiga {
        lines.push(crate::i18n::tr("Samples are 8-bit with dither, as a module's are.").to_string());
    }
    for p in &file.problems {
        lines.push(p.clone());
    }
    song.message = lines.join("\n");
    if !a.message.is_empty() {
        song.message = format!("{}\n\n{}", a.message, song.message);
    }
    Ok(Imported { song })
}

/// Reads a MIDI file's bytes and makes a song with the choices given.
pub fn import(bytes: &[u8], name: &str, choices: &Choices) -> Result<Imported, String> {
    let file = midi_file::read(bytes)?;
    let font = choices.soundfont.as_ref().and_then(|p| load_font(p).ok());
    make(&file, name, choices, font.as_deref())
}

pub fn import_chosen(bytes: &[u8], name: &str) -> Result<crate::tracker::Song, String> {
    import(bytes, name, &chosen()).map(|i| i.song)
}

fn choices_cell() -> &'static Mutex<Option<Choices>> {
    static CHOICES: Mutex<Option<Choices>> = Mutex::new(None);
    &CHOICES
}

fn side_file() -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|d| d.join("midi-import.txt")) }
}

fn to_text(c: &Choices) -> String {
    format!(
        "target={}\nrows={}\nquantise={}\nchannels={}\nplay={}\nsoundfont={}\n",
        c.options.target.key(),
        c.options.rows_per_beat,
        c.options.quantise,
        c.options.channels,
        if c.as_module { "module" } else { "written" },
        c.soundfont.as_ref().map_or(String::new(), |p| p.to_string_lossy().into_owned())
    )
}

pub fn from_text(text: &str) -> Choices {
    let mut c = Choices::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k {
            "target" => c.options.target = Target::from_key(v).unwrap_or(c.options.target),
            "rows" => c.options.rows_per_beat = v.parse().unwrap_or(0),
            "quantise" => c.options.quantise = v.parse().map_or(1.0, |q: f32| q.clamp(0.0, 1.0)),
            "channels" => c.options.channels = v.parse().unwrap_or(0xFFFF),
            "play" => c.as_module = v == "module",
            "soundfont" if !v.is_empty() => c.soundfont = Some(PathBuf::from(v)),
            _ => {}
        }
    }
    c
}

/// The choices made, remembered between runs.
pub fn chosen() -> Choices {
    let mut cell = choices_cell().lock().unwrap_or_else(PoisonError::into_inner);
    cell.get_or_insert_with(|| side_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| from_text(&t)).unwrap_or_default()).clone()
}

pub fn choose(c: Choices) {
    if let Some(p) = side_file() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, to_text(&c));
    }
    *choices_cell().lock().unwrap_or_else(PoisonError::into_inner) = Some(c);
}

/// How a file's channels are used, for the options: (MIDI channel 1 to 16, notes, first program name).
pub fn channel_summary(bytes: &[u8]) -> Vec<(u8, usize)> {
    let Ok(file) = midi_file::read(bytes) else { return Vec::new() };
    let mut counts = [0usize; 16];
    for t in &file.tracks {
        for e in &t.events {
            if let midi_file::Kind::NoteOn { ch, .. } = e.kind {
                counts[usize::from(ch)] += 1;
            }
        }
    }
    (0..16u8).filter(|&c| counts[usize::from(c)] > 0).map(|c| (c + 1, counts[usize::from(c)])).collect()
}

#[cfg(test)]
mod tests;

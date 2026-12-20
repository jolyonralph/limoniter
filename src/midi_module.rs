//! A song of the piano roll's made into a module, with each track's own instrument in it: the synthesizer's sounds are
//! sampled (`synth::sampler`), a SoundFont's and the sample ones are their samples, and what the song only asks for by
//! its General MIDI number comes from the SoundFont chosen or is made by Limoniter, as `midi_song` has it. The notes
//! are put in rows by `midi_arrange`. What a module can't hold is told first (`Look`), before anything's made.

use crate::engine::remote::engine;
use crate::engine::instrument::{Control, Part};
use crate::engine::song::SongData;
use crate::i18n::{tf, tr};
use crate::instrument_library::{InsLoop, Instrument as Sound};
use crate::instrument_slots::{AMIGA_MOST, Fit, to_slot};
use crate::midi_arrange::{Arrangement, Options, Parts, Placed, Sound as Asked, arrange, arrange_parts};
use crate::midi_doc::sampled::Sampled;
use crate::midi_doc::setup::{FmSound, Instrument};
use crate::midi_doc::{MidiSong, What};
use crate::midi_file::{Division, Event, Kind, MidiFile, Track};
use crate::midi_made::{self, Made};
use crate::midi_play::sounds;
use crate::midi_play::studio::{self, Fonts, Layout, Seat};
use crate::midi_song::{Played, envelope_of, lay_out, speed_and_tempo};
use crate::soundfont::player::Bank;
use crate::soundfont::{Picked, SoundFont};
use crate::synth::sampler::{self, How, Shape};
use crate::tracker::doc::{Instr, KEY_OFF, Module, Pattern, Slot, Step, Target};
use crate::tracker::{Format, NOTE_CUT, NOTE_OFF, Song, convert};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The most patterns an Amiga module has.
const AMIGA_PATTERNS: usize = 100;
const RATE: u32 = 48_000;

/// Where one of the module's instruments comes from.
#[derive(Clone, PartialEq)]
enum Origin {
    Fm(Arc<FmSound>),
    Sampled(Arc<Sampled>),
    Font { path: PathBuf, bank: u16, program: u8 },
    /// One drum of a kit.
    FontDrum { path: PathBuf, kit: u8, key: u8 },
    Made(u8),
    MadeDrum(u8),
}

impl Origin {
    fn is_drum(&self) -> bool {
        matches!(self, Origin::FontDrum { .. } | Origin::MadeDrum(_))
    }
}

/// One of the module's instruments, before it's made.
struct Wanted {
    from: Origin,
    /// The keys it plays, in order.
    keys: Vec<u8>,
    /// The seat of one track that has it, and the General MIDI sound that asks for.
    seat: Seat,
    asked: Asked,
}

impl Wanted {
    fn middle(&self) -> u8 {
        self.keys[self.keys.len() / 2]
    }
}

/// A song looked at for what a module of it would be, and would leave out.
pub struct Look {
    pub options: Options,
    arrangement: Arrangement,
    wanted: Vec<Wanted>,
    /// Which of the instruments each part's sounds have, by the part and the sound.
    plays: Vec<((u8, usize), usize)>,
    title: String,
    read: Read,
    /// The SoundFont that plays the song's own programs, if there's one.
    chosen: Option<PathBuf>,
    /// What's lost, to be told.
    pub lost: Vec<String>,
    /// What it comes to.
    pub tracks: usize,
    pub patterns: usize,
}

/// Each track's notes and controllers as the engine would be given them, as a file whose channels are the parts.
fn as_file(data: &SongData) -> MidiFile {
    // Ends come before anything else at their tick, and the controllers before the notes that are to hear them.
    let mut all: Vec<(u32, u8, Kind)> = Vec::new();
    all.extend(data.tempos.iter().map(|(tick, beat)| (*tick, 0, Kind::Tempo(*beat))));
    for c in &data.controls {
        let ch = c.part;
        let kind = match c.control {
            Control::Controller(controller, value) => Kind::Controller { ch, controller, value },
            Control::Bend(value) => Kind::PitchBend { ch, value },
            Control::Program(program) => Kind::Program { ch, program },
            _ => continue,
        };
        all.push((c.tick, 1, kind));
    }
    for n in &data.notes {
        all.push((n.start, 2, Kind::NoteOn { ch: n.part, key: n.key, vel: n.velocity }));
        all.push((n.start.saturating_add(n.length.max(1)), 0, Kind::NoteOff { ch: n.part, key: n.key, vel: 64 }));
    }
    all.sort_by_key(|(tick, order, _)| (*tick, *order));
    let events = all.into_iter().map(|(tick, _, kind)| Event { tick: tick.into(), kind }).collect();
    MidiFile { format: 1, division: Division::Ticks(data.beat.clamp(1, 0x7FFF) as u16), tracks: vec![Track { events, ..Track::default() }], problems: Vec::new() }
}

/// The SoundFonts a song has, each read once. Nothing for one that can't be.
#[derive(Default)]
struct Read(Vec<(PathBuf, Option<Arc<Bank>>)>);

impl Read {
    fn get(&mut self, path: &Path, fonts: &mut Fonts, beside: Option<&Path>) -> Option<Arc<Bank>> {
        if let Some((_, font)) = self.0.iter().find(|(p, _)| p == path) {
            return font.clone();
        }
        let font = fonts.wait(path, beside).ok();
        self.0.push((path.to_path_buf(), font.clone()));
        font
    }

    fn bank(&self, path: &Path) -> Option<&Arc<Bank>> {
        self.0.iter().find(|(p, _)| p == path).and_then(|(_, f)| f.as_ref())
    }

    fn had(&self, path: &Path) -> Result<&SoundFont, String> {
        self.bank(path).map(|b| &*b.font).ok_or_else(|| tf!("{} can't be read.", path.display()))
    }
}

/// What a part's note is played with.
fn from_of(seat: &Seat, asked: Asked, fonts: &mut Fonts, beside: Option<&Path>, chosen: Option<&Path>, read: &mut Read) -> Origin {
    let made = || match asked {
        Asked::Drum { key } => Origin::MadeDrum(key),
        Asked::Melodic { program, .. } => Origin::Made(midi_made::family_of(program)),
    };
    let mut font = |path: PathBuf, bank: u16, program: u8| -> Option<Origin> {
        let font = read.get(&path, fonts, beside)?.font.clone();
        match asked {
            Asked::Drum { key } => font.pick(128, program, key, 100).is_some().then_some(Origin::FontDrum { path, kit: program, key }),
            Asked::Melodic { .. } => font.has(bank, program).then_some(Origin::Font { path, bank, program }),
        }
    };
    match &seat.instrument {
        Instrument::Fm(sound) => Origin::Fm(sound.clone()),
        Instrument::Sampled(sound) => Origin::Sampled(sound.clone()),
        Instrument::Made(program) => Origin::Made(midi_made::family_of(*program)),
        Instrument::MadeDrums => made(),
        Instrument::Font(sound) => font(sound.path.clone(), sound.bank, sound.program).unwrap_or_else(|| match asked {
            Asked::Drum { key } => Origin::MadeDrum(key),
            Asked::Melodic { .. } => Origin::Made(midi_made::family_of(sound.program)),
        }),
        Instrument::Song => {
            let (bank, program) = match asked {
                Asked::Melodic { bank, program } => (bank, program),
                Asked::Drum { .. } => (128, 0),
            };
            chosen.and_then(|path| font(path.to_path_buf(), bank, program)).unwrap_or_else(made)
        }
    }
}

/// The song's lowest and highest notes as the player has them.
fn range(amiga: bool) -> (i32, i32) {
    if amiga { (37, 72) } else { (1, 96) }
}

/// A note moved by octaves until the module has it.
fn folded(mut note: i32, amiga: bool) -> i32 {
    let (low, high) = range(amiga);
    while note < low {
        note += 12;
    }
    while note > high {
        note -= 12;
    }
    note
}

/// How many octaves up an Amiga's one sample can be, so that it's as bright as may be and every key's there.
fn octaves(keys: &[u8]) -> i32 {
    let highest = keys.last().map_or(60, |k| i32::from(*k));
    (83 - highest).div_euclid(12)
}

impl Look {
    pub fn new(song: &MidiSong, options: &Options, fonts: &mut Fonts, beside: Option<&Path>) -> Look {
        let amiga = options.target.amiga();
        let layout = Layout::new(song);
        let data = layout.data(song, &|_| false);
        let file = as_file(&data);
        let mix = layout.tracks.iter().map(|t| (song.tracks[*t].setup.level, song.tracks[*t].setup.pan)).collect();
        let parts = Parts { drums: layout.seats.iter().map(studio::is_drums).collect(), mix, squared: true };
        let mut a = if layout.seats.is_empty() { arrange(&file, options) } else { arrange_parts(&file, options, &parts) };
        let mut lost = Vec::new();
        let most = if amiga { AMIGA_PATTERNS * 64 } else { usize::MAX };
        if a.total_rows > most {
            a.total_rows = most;
            a.report.truncated = true;
        }

        // Its instruments, in the order they're first heard.
        let (chosen, mut read) = (fonts.for_programs(), Read::default());
        let mut wanted: Vec<Wanted> = Vec::new();
        let mut counts: Vec<usize> = Vec::new();
        let mut plays: Vec<((u8, usize), usize)> = Vec::new();
        for n in &a.notes {
            let id = (n.part, n.sound);
            let at = plays.iter().find(|(i, _)| *i == id).map(|(_, at)| *at).unwrap_or_else(|| {
                let (seat, asked) = (&layout.seats[usize::from(n.part)], a.sounds[n.sound]);
                let from = from_of(seat, asked, fonts, beside, chosen.as_deref(), &mut read);
                let at = wanted.iter().position(|w| w.from == from).unwrap_or_else(|| {
                    wanted.push(Wanted { from, keys: Vec::new(), seat: seat.clone(), asked });
                    counts.push(0);
                    wanted.len() - 1
                });
                plays.push((id, at));
                at
            });
            counts[at] += 1;
            wanted[at].keys.push(n.key);
        }
        for w in &mut wanted {
            w.keys.sort_unstable();
            w.keys.dedup();
        }
        // More than a module holds: the ones with the fewest notes are played by others of their kind.
        let limit = if amiga { 31 } else { 128 };
        let mut moved = 0;
        while wanted.len() > limit {
            let least = (0..wanted.len()).min_by_key(|i| counts[*i]).unwrap_or(0);
            let drum = wanted[least].from.is_drum();
            let to = (0..wanted.len()).filter(|i| *i != least).max_by_key(|i| (wanted[*i].from.is_drum() == drum, counts[*i])).unwrap_or(0);
            moved += counts[least];
            counts[to] += counts[least];
            let keys = std::mem::take(&mut wanted[least].keys);
            wanted[to].keys.extend(keys);
            wanted[to].keys.sort_unstable();
            wanted[to].keys.dedup();
            let after = |at: usize| at - usize::from(at > least);
            plays.iter_mut().for_each(|(_, at)| *at = after(if *at == least { to } else { *at }));
            wanted.remove(least);
            counts.remove(least);
        }

        let title = song.tracks.iter().map(|t| t.name()).find(|n| !n.trim().is_empty()).unwrap_or_default();
        let patterns = a.total_rows.div_ceil(64);
        let mut look = Look { options: options.clone(), tracks: if amiga { options.target.tracks() } else { a.tracks_used.max(2) }, patterns, arrangement: a, wanted, plays, title, read, chosen, lost: Vec::new() };
        look.losses(song, &layout, &data, moved, &mut lost);
        look.lost = lost;
        look
    }

    pub fn is_empty(&self) -> bool {
        self.arrangement.notes.is_empty()
    }

    pub fn rows_per_beat(&self) -> u8 {
        self.arrangement.rows_per_beat
    }

    pub fn instruments(&self) -> usize {
        self.wanted.len()
    }

    fn at(&self, n: &Placed) -> usize {
        self.plays.iter().find(|(id, _)| *id == (n.part, n.sound)).map_or(0, |(_, at)| *at)
    }

    fn losses(&self, song: &MidiSong, layout: &Layout, data: &SongData, moved: usize, lost: &mut Vec<String>) {
        let (a, r) = (&self.arrangement, &self.arrangement.report);
        let amiga = self.options.target.amiga();
        let mut say = |some: bool, words: String| {
            if some {
                lost.push(words);
            }
        };
        let alone = song.tracks.iter().any(|t| t.solo);
        let silent = song.tracks.iter().filter(|t| !t.notes.is_empty() && if alone { !t.solo } else { t.mute }).count();
        say(silent > 0, tf!("Tracks that are muted, or aren't among those with S: {}. They're left out.", silent));
        say(r.dropped > 0, tf!("{} notes don't fit on {} tracks and are left out: inner voices go before melody and bass.", r.dropped, self.options.target.tracks()));
        say(r.shortened > 0, tf!("{} notes are cut short to make room for others.", r.shortened));
        let gone: Vec<String> = r.lost.iter().filter_map(|part| layout.tracks.get(usize::from(*part) - 1)).map(|t| song.tracks[*t].name()).filter(|n| !n.is_empty()).collect();
        say(!gone.is_empty(), tf!("Tracks with no notes left: {}.", gone.join(", ")));
        say(r.truncated, tr("The song is longer than a module holds, so its end is cut off.").to_string());
        let row = f64::from(data.beat) / f64::from(a.rows_per_beat);
        let off = data.notes.iter().filter(|n| { let at = f64::from(n.start) / row; (at - at.round()).abs() > 0.02 }).count();
        let exact = self.options.quantise < 1.0;
        say(off > 0, if exact { tf!("{} notes aren't at the start of a row. They're moved part of the way, and the rest is written as note delays, in steps of a tick.", off) } else { tf!("{} notes aren't at the start of a row, and are moved to the nearest.", off) });
        say(moved > 0, tf!("{} notes are played by another instrument: a module for this has {} at most.", moved, if amiga { 31 } else { 128 }));
        let odd = a.notes.iter().filter(|n| !self.wanted[self.at(n)].from.is_drum() && self.note_of(self.at(n), n) != i32::from(n.note) + self.up(self.at(n))).count();
        say(odd > 0, tf!("{} notes are too high or too low for the module, and are moved by octaves.", odd));
        let wheel = data.controls.iter().filter(|c| matches!(c.control, Control::Bend(_))).count();
        say(wheel > 0, tf!("Bends are written as slides between semitones: {} of them. Smaller ones, such as a vibrato played on the wheel, are left out.", r.glides));
        let fm = self.wanted.iter().filter(|w| matches!(w.from, Origin::Fm(_))).count();
        say(fm > 0, tf!("Sounds of the synthesizer that are sampled, as they are when a note's struck fairly hard: {}. They no longer change with the touch, and a module has no knobs to turn.", fm));
        let fonts = self.wanted.iter().any(|w| matches!(w.from, Origin::Font { .. } | Origin::FontDrum { .. }));
        say(fonts, tr("SoundFont sounds are their samples and how they grow and die away: their filters, their vibrato, and other samples for harder notes are left out.").to_string());
        let mut others = [0usize; 3];
        for p in song.tracks.iter().flat_map(|t| &t.points) {
            let What::Control { control, .. } = p.what else { continue };
            match control {
                Control::Controller(1, _) | Control::Pressure(_) | Control::KeyPressure(..) => others[0] += 1,
                Control::Controller(91 | 93, v) if v > 0 => others[1] += 1,
                Control::Controller(0 | 6 | 7 | 10 | 11 | 32 | 38 | 64 | 91 | 93 | 98..=101 | 120..=127, _) | Control::Bend(_) | Control::Program(_) | Control::Setting(..) => {}
                Control::Controller(..) => others[2] += 1,
            }
        }
        say(others[0] > 0, tr("The modulation wheel, and how hard keys are held, are left out.").to_string());
        say(others[1] > 0, tr("The reverb and the chorus are left out.").to_string());
        say(others[2] > 0, tr("Other controllers the song has are left out.").to_string());
        say(a.tempos.iter().any(|(_, bpm)| { let (s, t) = speed_and_tempo(*bpm, a.rows_per_beat); (f64::from(t) * 24.0 / f64::from(s) / f64::from(a.rows_per_beat) / bpm - 1.0).abs() > 0.004 }), tr("The tempo is the nearest a module has.").to_string());
        if amiga {
            say(true, tr("Each instrument is one sample in 8 bits, and a note that's let go stops at once.").to_string());
            say(a.notes.iter().any(|n| n.pan.abs_diff(128) > 8), tr("Where the tracks are, left to right: an Amiga's tracks have their own places.").to_string());
        }
        let words = |t: &crate::midi_doc::Track| t.others.iter().any(|o| matches!(crate::midi_doc::meta(&o.bytes), Some((1 | 2 | 5 | 6 | 7, _))));
        say(song.tracks.iter().any(words), tr("Words, lyrics and markers in the song are left out.").to_string());
    }

    /// How far above its usual place an instrument's notes are written. An Amiga has one sample to an instrument, so
    /// it's made at the rate of a high note, to be as bright as it can.
    fn up(&self, at: usize) -> i32 {
        let w = &self.wanted[at];
        match &w.from {
            _ if !self.options.target.amiga() || w.from.is_drum() => 0,
            // An Amiga's own is as it was, if its notes are.
            Origin::Sampled(s) if s.module().target.is_amiga() && w.keys.iter().all(|k| (48..=83).contains(k)) => 0,
            _ => octaves(&w.keys) * 12,
        }
    }

    /// The player's number for the note that's written.
    fn note_of(&self, at: usize, n: &Placed) -> i32 {
        folded(i32::from(n.note) + self.up(at), self.options.target.amiga())
    }

    /// Makes the module. None if it's told to stop.
    pub fn make(&self, name: &str, stop: &AtomicBool) -> Result<Option<Module>, String> {
        let amiga = self.options.target.amiga();
        let mut a = self.arrangement.clone();
        if a.notes.is_empty() {
            return Err(tr("There are no notes to put in a module.").to_string());
        }
        let (speed, tempo) = speed_and_tempo(a.tempos.first().map_or(120.0, |t| t.1), a.rows_per_beat);
        let target = if amiga { Target::Amiga(self.tracks) } else { Target::Pc(self.tracks) };

        let mut built = Vec::new();
        for (at, w) in self.wanted.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let pans = || a.notes.iter().filter(|n| self.at(n) == at).map(|n| n.pan);
            // Where most of its notes are.
            let pan = pans().max_by_key(|p| pans().filter(|q| q == p).count()).unwrap_or(128);
            let Some(mut b) = self.build(at, w, tempo, stop)? else { return Ok(None) };
            b.slots().for_each(|s| (s.volume, s.pan) = (64, if amiga { 128 } else { pan }));
            b.pan = pan;
            b.loudness = self.loudness(w, &b, target);
            built.push(b);
        }

        // As loud beside each other as they are in the song, with the loudest note as loud as a module has it.
        let loud: Vec<f32> = a.notes.iter().map(|n| n.loud * built[self.at(n)].loudness).collect();
        let most = loud.iter().fold(1e-6f32, |a, b| a.max(*b));
        for (at, b) in built.iter_mut().enumerate() {
            let own = a.notes.iter().zip(&loud).filter(|(n, _)| self.at(n) == at).fold(0.0f32, |m, (_, l)| m.max(*l)) / most;
            // A quiet instrument's volumes would have few steps between them, so its samples are made quieter.
            let share = if amiga || own > 0.3 { 1.0 } else { own.max(1e-3) };
            if share < 1.0 {
                b.slots().flat_map(|s| &mut s.data).for_each(|s| *s = (f32::from(*s) * share).round() as i16);
            }
            b.loudness /= most * share;
        }
        let of: Vec<usize> = a.notes.iter().map(|n| self.at(n)).collect();
        let volume = |loud: f32, at: usize| (loud * built[at].loudness * 64.0).round().clamp(1.0, 64.0) as u8;
        for v in &mut a.volumes {
            v.volume = volume(v.loud, of[v.of]);
        }
        for (n, at) in a.notes.iter_mut().zip(&of) {
            n.volume = volume(n.loud, *at);
        }

        let patterns = lay_out(&a, self.tracks, amiga, &|n| {
            let at = self.at(n);
            let b = &built[at];
            let note = b.fixed.map_or_else(|| self.note_of(at, n), i32::from);
            Played { instrument: at as u8 + 1, note: note as u8, bends: (note - i32::from(n.note)).clamp(-96, 96) as i8, rings: b.rings, pan: Some(b.pan) }
        });
        let mut song = Song::new(if amiga { Format::Mod } else { Format::Xm }, self.tracks);
        (song.speed, song.tempo, song.linear) = (speed, tempo, !amiga);
        song.title = if self.title.trim().is_empty() { name.to_string() } else { self.title.trim().to_string() };
        song.orders = (0..patterns.len()).map(|p| p as u8).collect();
        song.patterns = patterns;
        let mut m = if amiga { amiga_patterns(&song, target) } else { convert::from_song(&song) };
        if amiga {
            for (place, b) in m.slots.iter_mut().zip(built) {
                if let Kept::Amiga(slot) = b.kept {
                    *place = slot;
                }
            }
        } else {
            m.instruments = built.into_iter().filter_map(|b| if let Kept::Pc(i) = b.kept { Some(i) } else { None }).collect();
        }
        Ok(Some(m))
    }

    /// Makes one instrument. None if it's told to stop.
    fn build(&self, at: usize, w: &Wanted, tempo: u8, stop: &AtomicBool) -> Result<Option<Built>, String> {
        let amiga = self.options.target.amiga();
        let per_second = f64::from(tempo) * 0.4;
        Ok(Some(match &w.from {
            Origin::Fm(sound) => {
                let how = if amiga {
                    let up = octaves(&w.keys) * 12;
                    let middle = (60 - up).clamp(0, 127) as u8;
                    // The note that's sampled is one of those played, and not one so low that it's dull.
                    let low = i32::from(w.middle()).clamp(i32::from(middle), i32::from(middle) + 21);
                    How { middle, low: low as u8, high: low as u8, ..How::usual(Shape::Amiga) }
                } else {
                    let (low, high) = (w.keys[0].clamp(12, 107), w.keys[w.keys.len() - 1].clamp(12, 107));
                    How { low, high: low + (high - low).div_ceil(12) * 12, ..How::usual(Shape::Pc) }
                };
                let Some(made) = sampler::make(&sound.patch, &sound.name, &how, stop) else { return Ok(None) };
                let kept = if amiga { made.slot().map(Kept::Amiga) } else { made.instrument(tempo).map(Kept::Pc) };
                Built::new(kept.ok_or_else(|| tf!("No samples could be made of {}.", sound.name))?)
            }
            Origin::Sampled(sound) => {
                let m = sound.module();
                let rings = |looped: bool, envelope: bool| !looped && !envelope && !sound.cuts;
                match (m.target.is_amiga(), amiga) {
                    (true, true) if self.up(at) == 0 => {
                        let slot = m.slots[0].clone();
                        Built { rings: rings(slot.loops(true), false), ..Built::new(Kept::Amiga(slot)) }
                    }
                    (false, false) => {
                        let instr = m.instruments[0].clone();
                        let envelope = instr.header.get(233).is_some_and(|on| on & 1 != 0);
                        Built { rings: rings(instr.samples.iter().any(|s| s.loops(false)), envelope), ..Built::new(Kept::Pc(instr)) }
                    }
                    (own, _) => {
                        let slot = if own { &m.slots[0] } else { let i = &m.instruments[0]; &i.samples[i.sample_for((i32::from(w.middle()) - 11).clamp(1, 96) as u8).min(i.samples.len() - 1)] };
                        let zone = Zone::of_slot(slot, own, &sound.name);
                        let rings = rings(zone.looped.is_some(), false);
                        Built { rings, ..zone.built(amiga, octaves(&w.keys)) }
                    }
                }
            }
            Origin::Made(family) => {
                let made = midi_made::melodic(*family);
                let zone = Zone::of_made(&made, &made.name);
                if amiga {
                    zone.built(true, octaves(&w.keys))
                } else {
                    pc(&made.name, &[(60, zone)], envelope_of(None, made.attack, made.sustained, per_second), per_second)
                }
            }
            Origin::MadeDrum(key) => Zone::of_made(&midi_made::drum(*key), midi_made::drum_name(*key)).drum(amiga),
            Origin::FontDrum { path, kit, key } => {
                let font = self.read.had(path)?;
                let picked = font.pick(128, *kit, *key, 100).ok_or_else(|| tf!("{} has no sound for that.", path.display()))?;
                Zone::of_picked(&picked).drum(amiga)
            }
            Origin::Font { path, bank, program } => {
                let font = self.read.had(path)?;
                let pick = |key: u8| font.pick(*bank, *program, key, 100);
                if amiga {
                    let picked = nearest(font, *bank, *program, w.middle()).ok_or_else(|| tf!("{} has no sound for that.", path.display()))?;
                    let mut b = Zone::of_picked(&picked).built(true, octaves(&w.keys));
                    b.slots().for_each(|s| s.set_name(&picked.preset));
                    b
                } else {
                    let mut zones: Vec<(u8, Zone)> = Vec::new();
                    let mut first: Option<Picked> = None;
                    for key in &w.keys {
                        let Some(picked) = pick(*key) else { continue };
                        zones.push((*key, Zone::of_picked(&picked)));
                        first.get_or_insert(picked);
                    }
                    let first = first.ok_or_else(|| tf!("{} has no sound for that.", path.display()))?;
                    let envelope = envelope_of(Some(first.envelope), 0.0, true, per_second);
                    pc(&first.preset, &zones, envelope, per_second)
                }
            }
        }))
    }
}

/// The sound of a SoundFont's program for the key nearest to one that has any.
fn nearest(font: &SoundFont, bank: u16, program: u8, key: u8) -> Option<Picked> {
    let mut keys: Vec<u8> = (0..128).collect();
    keys.sort_by_key(|k| k.abs_diff(key));
    keys.into_iter().find_map(|k| font.pick(bank, program, k, 100))
}

enum Kept {
    Pc(Instr),
    Amiga(Slot),
}

/// One of the module's instruments, made.
struct Built {
    kept: Kept,
    /// The player's note for something that's always the same one.
    fixed: Option<u8>,
    rings: bool,
    pan: u8,
    /// What makes a note of it at full volume as loud as the same one struck hard in the song.
    loudness: f32,
}

impl Built {
    fn new(kept: Kept) -> Built {
        Built { kept, fixed: None, rings: false, pan: 128, loudness: 1.0 }
    }

    fn slots(&mut self) -> impl Iterator<Item = &mut Slot> {
        match &mut self.kept {
            Kept::Pc(i) => i.samples.iter_mut(),
            Kept::Amiga(s) => std::slice::from_mut(s).iter_mut(),
        }
    }
}

/// A sample and what it needs to be in tune.
#[derive(Clone, PartialEq)]
struct Zone {
    name: String,
    data: Vec<i16>,
    rate: f64,
    /// The key it sounds as at its own rate.
    root: f64,
    looped: Option<InsLoop>,
}

impl Zone {
    fn of_picked(p: &Picked) -> Zone {
        Zone { name: p.name.clone(), data: p.data.clone(), rate: p.rate.into(), root: f64::from(p.root_key) - f64::from(p.tune_cents) / 100.0, looped: p.looped.filter(|(a, b)| b > a).map(|(start, end)| InsLoop { pingpong: false, start, end }) }
    }

    fn of_made(m: &Made, name: &str) -> Zone {
        Zone { name: tr(name).to_string(), data: m.data.clone(), rate: m.rate.into(), root: 60.0, looped: m.looped.map(|(start, end)| InsLoop { pingpong: false, start, end }) }
    }

    fn of_slot(s: &Slot, amiga: bool, name: &str) -> Zone {
        let (rate, up) = if amiga { (8287.0, f64::from(s.finetune) / 8.0) } else { (8363.0, f64::from(s.relative) + f64::from(s.finetune) / 128.0) };
        let looped = s.loops(amiga).then(|| InsLoop { pingpong: !amiga && s.kind & 3 > 1, start: s.loop_start, end: (s.loop_start + s.loop_len).min(s.data.len()) });
        Zone { name: name.to_string(), data: s.data.clone(), rate: rate * (up / 12.0).exp2(), root: 60.0, looped }
    }

    fn slot(&self, amiga: bool, up: i32) -> Slot {
        // To the library's instruments a rate's a whole number: the rest of it is in the note.
        let rate = self.rate.round().max(1.0);
        let root = self.root + 12.0 * (rate / self.rate).log2();
        let sound = Sound { name: self.name.clone(), rate: rate as u32, bits: 16, data: self.data.clone(), note: Some(root + f64::from(up * 12)), looped: self.looped, ..Sound::default() };
        to_slot(&sound, amiga, Fit::default()).slot
    }

    /// An instrument that's this alone, with no envelope.
    fn built(&self, amiga: bool, up: i32) -> Built {
        Built::new(if amiga { Kept::Amiga(self.slot(true, up)) } else { Kept::Pc(Instr::with_sample(self.slot(false, 0))) })
    }

    /// A drum, at the one note it's played at: its own.
    fn drum(&self, amiga: bool) -> Built {
        let own = self.root.round() as i32;
        // An Amiga's is brought down to a rate that it has, and to a length it holds.
        let best = (12.0 * (self.rate / 8287.0).log2()).floor().clamp(0.0, 21.0);
        let room = (12.0 * (AMIGA_MOST as f64 * self.rate / self.data.len().max(1) as f64 / 8287.0).log2()).floor();
        let up = if amiga { best.min(room).clamp(-12.0, 21.0) as i32 } else { 0 };
        let zone = Zone { root: self.root - f64::from(own) + 60.0 + f64::from(up), ..self.clone() };
        Built { fixed: Some((49 + up) as u8), rings: true, ..if amiga { Built::new(Kept::Amiga(zone.slot(true, 0))) } else { zone.built(false, 0) } }
    }
}

/// A PC instrument whose keys each play the zone for the nearest of these, with a volume envelope.
fn pc(name: &str, zones: &[(u8, Zone)], (points, sustain, release): (Vec<(u16, u8)>, usize, f32), per_second: f64) -> Built {
    let mut own: Vec<&Zone> = Vec::new();
    let of: Vec<(u8, usize)> = zones
        .iter()
        .map(|(key, zone)| {
            let at = own.iter().position(|z| *z == zone).unwrap_or_else(|| {
                // FastTracker has sixteen at most.
                if own.len() < 16 {
                    own.push(zone);
                }
                own.len() - 1
            });
            (*key, at)
        })
        .collect();
    let slots: Vec<Slot> = own.iter().map(|z| z.slot(false, 0)).collect();
    let mut instr = Instr::with_sample(slots.first().cloned().unwrap_or_else(Slot::empty));
    instr.set_name(name);
    instr.header[27] = slots.len().max(1) as u8;
    for note in 0..96u8 {
        let nearest = of.iter().min_by_key(|(key, _)| key.abs_diff(note + 12)).map_or(0, |(_, at)| *at);
        instr.header[33 + usize::from(note)] = nearest as u8;
    }
    if !slots.is_empty() {
        instr.samples = slots;
    }
    let fade = (32768.0 / (f64::from(release.max(0.02)) * per_second)).round().clamp(1.0, 4095.0) as u16;
    instr.set_volume_envelope(&points, sustain as u8, fade);
    Built::new(Kept::Pc(instr))
}

impl Look {
    /// How much louder than the made instrument at its loudest the song's own is when it's struck as hard as can be.
    fn loudness(&self, w: &Wanted, b: &Built, target: Target) -> f32 {
        let key = w.middle();
        let mut own = {
            let bank = |path: &Path| self.read.bank(path);
            let parts = match (&w.seat.instrument, self.chosen.as_deref()) {
                (Instrument::Font(sound), _) => vec![sounds::one(bank(&sound.path), sound.bank, sound.program)],
                (Instrument::Song, chosen) => vec![sounds::as_asked(chosen.and_then(bank), w.seat.drums)],
                _ => {
                    let mut parts = studio::parts(std::slice::from_ref(&w.seat), &mut Fonts::default(), None).0;
                    parts.truncate(1);
                    parts
                }
            };
            let mut controls = Vec::new();
            if let Asked::Melodic { bank, program } = w.asked {
                controls.extend([Control::Controller(0, bank.min(127) as u8), Control::Program(program)]);
            }
            rms(parts, &controls, key, 100)
        };
        // Struck at 100, and loudness goes by the square.
        own *= (127.0f32 / 100.0).powi(2);
        let mut m = Module::new(target);
        let note = match &b.kept {
            Kept::Pc(i) => {
                m.instruments = vec![i.clone()];
                b.fixed.map_or_else(|| folded(i32::from(key) - 11, false), i32::from)
            }
            Kept::Amiga(s) => {
                m.slots[0] = s.clone();
                // Any octave's as loud as another.
                b.fixed.map_or_else(|| folded(i32::from(key) - 11, true), i32::from)
            }
        };
        let Ok(sampled) = Sampled::of_module(&m, 1, "", false) else { return 1.0 };
        let made = rms(vec![sampled.part()], &[], (note + 11).clamp(0, 127) as u8, 127);
        if own > 1e-7 && made > 1e-7 { (own / made).clamp(1e-3, 1e3) } else { 1.0 }
    }
}

/// How loud a note is over its first half second.
fn rms(parts: Vec<Part>, controls: &[Control], key: u8, velocity: u8) -> f32 {
    let (mut engine, mut remote) = engine(parts, RATE);
    controls.iter().for_each(|c| _ = remote.control(0, *c));
    remote.note_on(0, key, velocity);
    let (mut left, mut right) = (vec![0.0; RATE as usize / 2], vec![0.0; RATE as usize / 2]);
    engine.render(&mut left, &mut right);
    (left.iter().chain(&right).map(|s| s * s).sum::<f32>() / left.len() as f32).sqrt()
}

/// The patterns as an Amiga's, with no samples yet.
fn amiga_patterns(song: &Song, target: Target) -> Module {
    let mut m = Module::new(target);
    m.set_title(&song.title);
    (m.speed, m.tempo) = (song.speed, song.tempo);
    let channels = m.channels();
    m.patterns = song
        .patterns
        .iter()
        .map(|p| {
            let mut out = Pattern::new(64, channels);
            for (step, cell) in out.steps.iter_mut().zip(&p.cells) {
                let (effect, param) = convert::fx_to_xm(cell.fx);
                *step = match cell.note {
                    // An Amiga's note ends by having no volume.
                    KEY_OFF | NOTE_OFF | NOTE_CUT if effect == 0 && param == 0 => Step { effect: 0xC, ..Step::default() },
                    note => Step { note: if (37..=72).contains(&note) { note - 36 } else { 0 }, sample: cell.instrument, effect, param, ..Step::default() },
                };
            }
            out
        })
        .collect();
    m.length = m.patterns.len().clamp(1, 128);
    (0..m.length).for_each(|i| m.order[i] = i as u8);
    if m.patterns.len() > 64 && m.tag == *b"M.K." {
        m.tag = *b"M!K!";
    }
    m
}

#[cfg(test)]
#[path = "midi_module_tests.rs"]
mod tests;

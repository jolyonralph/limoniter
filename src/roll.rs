//! The piano roll's tab: a MIDI song with each note drawn at its time, length and pitch, to be worked on as it plays.
//!
//! The song itself is `midi_doc`'s, with its own undo, and everything that changes it goes through here, so that what's
//! drawn (`ui`) and what's heard (`playing`) are made again from it. Nothing is kept in two places.

pub mod index;
pub mod instruments;
mod keeping;
mod keys;
pub mod playing;
mod record;
pub mod samples;
pub mod time;
mod ui;

#[cfg(test)]
mod tests;

use crate::engine::song::TempoMap;
use crate::i18n::{tf, tr};
use crate::midi_doc::edit::{Edit, NewNote};
use crate::midi_doc::setup::{Instrument, Setup};
use crate::midi_doc::tracks::DRUMS;
use crate::midi_doc::{Id, MidiSong, Note, What, text};
use crate::midi_play::studio::{self, Layout};
use crate::synth::Held;
use index::Index;
use playing::Playing;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use time::{Bars, Snap, View};

/// Nudges that come sooner after each other than this are undone as one.
const NUDGED: Duration = Duration::from_millis(900);

/// What the tab asks the program to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Save,
    /// As a .limsong, so that nothing's left out.
    SaveAsSong,
    /// As the MIDI file it is, with the instruments left out.
    SaveAnyway,
    /// Settings, at MIDI keyboards.
    Settings,
    ChooseFont,
    OpenSound,
    /// A SoundFont that came in the song, by its place among them, as a file of its own.
    SaveFont(usize),
    /// Saves the song where it was going, with the SoundFonts that are nowhere else kept in it.
    KeepFonts,
    /// A module, or a sound file, for the sounds in it.
    OpenSamples,
    /// The box that makes a module of it.
    MakeModule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Draw,
}

/// Made from the song each time it changes, for drawing and playing.
#[derive(Default)]
struct Shown {
    version: Option<u64>,
    tracks: Vec<Index>,
    /// Where each track begins: all at 0 but in a file whose tracks are songs of their own.
    offsets: Vec<u64>,
    layout: Layout,
    end: u64,
    /// For telling the time, in millionths of a second.
    tempo: Option<TempoMap>,
}

pub struct RollTab {
    song: MidiSong,
    path: Option<PathBuf>,
    /// What it's called until it has a file.
    untitled: String,
    /// Counts the changes to what's drawn and heard.
    version: u64,
    shown: Shown,
    bars: Bars,

    /// The track being worked on, and the notes of it that are chosen.
    track: usize,
    picked: HashSet<Id>,
    /// Where the song's played from, and pasted at.
    place: u64,
    /// The stretch that's gone round, if one's been marked, and whether it is.
    marked: Option<(u64, u64)>,
    looping: bool,
    pub tool: Tool,
    pub snap: Snap,
    /// How hard a new note's struck, and how long it is if that's been changed by hand.
    velocity: u8,
    length: Option<u64>,
    view: Option<View>,
    nudged: Option<Instant>,

    pub playing: Playing,
    /// The C that the computer's Z key plays, as octaves of MIDI's.
    pub octave: u8,
    /// The keys down: what's holding each, and the part of the engine it plays.
    held: BTreeSet<(Held, u8, u8)>,
    library: crate::synth::library::Library,
    /// The SoundFont last picked here, whose sounds are listed.
    pub font_chosen: Option<PathBuf>,
    /// The sounds of the sample library, and the module last opened here, whose instruments are listed.
    pub samples: samples::Samples,
    pub acts: Vec<Act>,
    /// The last thing to tell the person, and whether it's bad news.
    pub said: Option<(String, bool)>,
    /// What a MIDI file would leave out, when it's being asked whether to save one all the same.
    pub asks: Option<String>,
    /// The file it was being saved to then.
    pub save_to: Option<PathBuf>,
    keeping: keeping::Keeping,
    /// A SoundFont that's been picked and is being read, and the track that's to have it, if that's still there.
    font_coming: Option<(PathBuf, Option<usize>)>,
    record: record::State,
    ui: ui::State,
}

impl RollTab {
    pub fn new(song: MidiSong, path: Option<PathBuf>, untitled: String) -> RollTab {
        // The first track with notes, or the first there is.
        let with_notes = song.tracks.iter().position(|t| !t.notes.is_empty());
        let track = with_notes.or_else(|| (0..song.tracks.len()).find(|t| !song.is_conductor(*t))).unwrap_or(0);
        let said = if !song.damage.is_empty() {
            Some((tf!("Only part of this file could be read, so it has to be saved under another name. {}", song.damage.join(" ")), true))
        } else if song.unknown_lines() > 0 {
            Some((tf!("Lines in this song's file that Limoniter doesn't understand: {}. They're kept in the file.", song.unknown_lines()), true))
        } else {
            None
        };
        let mut tab = RollTab {
            bars: Bars::new(&song),
            song,
            path,
            untitled,
            version: 0,
            shown: Shown::default(),
            track,
            picked: HashSet::new(),
            place: 0,
            marked: None,
            looping: false,
            tool: Tool::Select,
            snap: Snap::Note(16, false),
            velocity: 96,
            length: None,
            view: None,
            nudged: None,
            playing: Playing::default(),
            octave: 4,
            held: BTreeSet::new(),
            library: crate::synth::library::Library::default(),
            font_chosen: None,
            samples: samples::Samples::default(),
            acts: Vec::new(),
            said,
            asks: None,
            save_to: None,
            keeping: keeping::Keeping::default(),
            font_coming: None,
            record: record::State::default(),
            ui: ui::State::default(),
        };
        tab.look_again();
        tab
    }

    /// A song from a file, by what's in it.
    pub fn open(path: &Path) -> Result<RollTab, String> {
        let is_text = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(text::ENDING));
        if !is_text {
            return Ok(RollTab::new(MidiSong::open(path)?, Some(path.to_path_buf()), String::new()));
        }
        let opened = crate::midi_doc::inside::open(path)?;
        let midi_font = opened.song.midi_font.clone();
        let mut tab = RollTab::new(opened.song, Some(path.to_path_buf()), String::new());
        (tab.playing.fonts.inside, tab.playing.fonts.midi_font) = (opened.inside, midi_font);
        tab.keeping.filed = opened.filed;
        Ok(tab)
    }

    pub fn song(&self) -> &MidiSong {
        &self.song
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn title(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(|| self.untitled.clone(), |n| n.to_string_lossy().into_owned())
    }

    pub fn is_modified(&self) -> bool {
        !self.song.unchanged()
    }

    pub fn status_words(&self) -> String {
        let notes: usize = self.song.tracks.iter().map(|t| t.notes.len()).sum();
        tf!("{} \u{b7} tracks: {} \u{b7} notes: {} \u{b7} sounding: {}", self.title(), self.tracks_shown().len(), notes, self.playing.voices())
    }

    /// Writes it as what the file's ending says: a .limsong, or a MIDI file.
    /// With SoundFonts to go in it, that's only begun here: see `look_at_saving`.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        self.finish_recording();
        if self.saves_with_fonts(path) {
            self.save_with_fonts(path)?;
            (self.asks, self.save_to) = (None, None);
            return Ok(());
        }
        if self.is_saving() {
            return Err(tr("It's still being saved.").to_string());
        }
        if is_song_file(path) {
            self.song.save_text(path)?;
            self.keeping.saved_without();
        } else {
            self.song.save(path)?;
        }
        self.path = Some(path.to_path_buf());
        (self.asks, self.save_to) = (None, None);
        Ok(())
    }

    /// What saving to this file would leave out, in words, if anything.
    pub fn would_lose(&self, path: &Path) -> Option<String> {
        if is_song_file(path) {
            return self.would_lose_fonts();
        }
        let (instruments, levels) = self.song.left_out();
        let names = |tracks: &[usize]| tracks.iter().map(|t| self.track_name(*t)).collect::<Vec<_>>().join(", ");
        match (instruments.is_empty(), levels.is_empty()) {
            (true, true) => None,
            (false, true) => Some(tf!("A MIDI file can't hold the instruments chosen for: {}. Its notes would be saved, and the instruments left out.", names(&instruments))),
            (true, false) => Some(tf!("A MIDI file can't hold the levels and pans set for: {}. Its notes would be saved, and those left out.", names(&levels))),
            (false, false) => Some(tf!("A MIDI file can't hold the instruments chosen for: {}; nor the levels and pans set for: {}. Its notes would be saved, and those left out.", names(&instruments), names(&levels))),
        }
    }

    /// Makes what's drawn and heard again from the song, if it's changed.
    fn look_again(&mut self) {
        if self.shown.version == Some(self.version) {
            return;
        }
        self.bars = Bars::new(&self.song);
        let crotchet = self.bars.crotchet;
        let offsets = crate::midi_play::offsets(&self.song);
        let end = self.song.tracks.iter().zip(&offsets).map(|(t, from)| from + t.last_tick()).max().unwrap_or(0);
        self.shown = Shown { version: Some(self.version), tracks: self.song.tracks.iter().map(|t| Index::new(t, crotchet)).collect(), offsets, layout: Layout::new(&self.song), end, tempo: Some(crate::midi_play::tempo_map(&self.song, record::clock::MILLIONTHS)) };
        self.track = self.track.min(self.song.tracks.len() - 1);
        if self.song.is_conductor(self.track) {
            self.track = 1;
        }
    }

    /// Everything that's changed the song ends here.
    fn changed(&mut self) {
        self.version += 1;
        self.look_again();
    }

    // Tracks.

    /// The tracks that are listed: all but one that's only there for the tempo.
    pub fn tracks_shown(&self) -> Vec<usize> {
        (0..self.song.tracks.len()).filter(|t| !self.song.is_conductor(*t)).collect()
    }

    /// A track's name, or what to call it if it has none.
    pub fn track_name(&self, t: usize) -> String {
        let name = self.song.tracks[t].name();
        if !name.trim().is_empty() {
            return name;
        }
        let number = t + usize::from(!self.song.is_conductor(0));
        if self.is_drums(t) { tf!("Drums {}", number) } else { tf!("Track {}", number) }
    }

    /// Whether each key of a track is a drum.
    pub fn is_drums(&self, t: usize) -> bool {
        let track = &self.song.tracks[t];
        studio::is_drums(&studio::Seat { instrument: track.setup.instrument.clone(), drums: track.channel() == Some(DRUMS) })
    }

    pub fn choose_track(&mut self, t: usize) {
        if t != self.track && t < self.song.tracks.len() && !self.song.is_conductor(t) {
            self.finish_recording();
            self.track = t;
            self.picked.clear();
            self.ui.drag = None;
            self.look_at_track();
        }
    }

    pub fn add_track(&mut self, drums: bool) {
        let t = self.song.add_track(self.song.tracks.len(), drums);
        self.changed();
        self.choose_track(t);
    }

    pub fn remove_track(&mut self, t: usize) {
        self.finish_recording();
        self.forget_takes();
        if self.song.remove_track(t) {
            self.picked.clear();
            self.lose_track_coming();
            let before = self.track;
            if before > t {
                self.track -= 1;
            }
            self.changed();
        }
    }

    /// Moves a track up or down the list to another's place.
    pub fn move_track(&mut self, from: usize, to: usize) {
        self.finish_recording();
        self.forget_takes();
        if self.song.move_track(from, to) {
            self.lose_track_coming();
            self.track = if self.track == from {
                to
            } else {
                let without = self.track - usize::from(self.track > from);
                without + usize::from(without >= to)
            };
            self.changed();
        }
    }

    pub fn rename_track(&mut self, t: usize, name: &str) {
        if self.song.name_track(t, name.trim()) {
            self.changed();
        }
    }

    pub fn split_track(&mut self, t: usize) {
        self.finish_recording();
        self.forget_takes();
        if self.song.split_track(t) > 1 {
            self.picked.clear();
            self.changed();
        }
    }

    pub fn set_mute(&mut self, t: usize, on: bool) {
        self.song.tracks[t].mute = on;
        self.changed();
    }

    pub fn set_solo(&mut self, t: usize, on: bool) {
        self.song.tracks[t].solo = on;
        self.changed();
    }

    /// A level or a pan, which the engine's told of by itself. `more` is for a slider that's still held.
    pub fn set_mix(&mut self, t: usize, level: f32, pan: f32, more: bool) {
        let setup = Setup { level, pan, ..self.song.tracks[t].setup.clone() };
        self.song.set_up(t, setup, more);
    }

    #[cfg(test)]
    pub fn instrument(&self, t: usize) -> &Instrument {
        &self.song.tracks[t].setup.instrument
    }

    /// Gives a track an instrument, and plays it a note to hear.
    pub fn set_instrument(&mut self, t: usize, instrument: Instrument) {
        let setup = Setup { instrument, ..self.song.tracks[t].setup.clone() };
        if self.song.set_up(t, setup, false) {
            self.changed();
        }
        self.try_out(t);
    }

    /// Has the song itself ask for a General MIDI sound, which any MIDI file can hold.
    pub fn set_program(&mut self, t: usize, program: u8) {
        if self.song.set_program(t, program) {
            self.changed();
        }
        self.try_out(t);
    }

    fn try_out(&mut self, t: usize) {
        if t == self.track {
            let key = if self.is_drums(t) { 38 } else { 60 };
            self.playing.wants_trial = Some((key, self.velocity));
        }
    }

    // Notes.

    /// The notes of the chosen track, whose own times begin here.
    fn offset(&self) -> u64 {
        self.shown.offsets.get(self.track).copied().unwrap_or(0)
    }

    fn picked_notes(&self) -> Vec<Note> {
        if self.picked.is_empty() { Vec::new() } else { self.song.tracks[self.track].notes.iter().filter(|n| self.picked.contains(&n.id)).copied().collect() }
    }

    /// Does all of these as one step, joined to the last if it's more of the same.
    fn edit(&mut self, edits: &[Edit], more: bool) -> Option<Vec<Id>> {
        let done = if more { self.song.edit_more(edits) } else { self.song.edit(edits) };
        if done.is_some() {
            self.changed();
        }
        self.nudged = None;
        done
    }

    /// The channel new notes of this track are on.
    fn channel(&self) -> u8 {
        self.song.tracks[self.track].channel().unwrap_or_else(|| self.song.free_channel())
    }

    /// Puts notes in the chosen track, and chooses them.
    fn add_notes(&mut self, notes: &[NewNote]) {
        let edits: Vec<Edit> = notes.iter().map(|n| Edit::AddNote(self.track, *n)).collect();
        if let Some(ids) = self.edit(&edits, false) {
            self.picked = ids.into_iter().collect();
        }
    }

    fn change_notes(&mut self, notes: &[(Id, NewNote)], more: bool) {
        let edits: Vec<Edit> = notes.iter().map(|(id, n)| Edit::ChangeNote(self.track, *id, *n)).collect();
        if !edits.is_empty() {
            self.edit(&edits, more);
        }
    }

    pub fn can_undo(&self) -> bool {
        self.song.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.song.can_redo()
    }

    /// While it's recording, that's ended, and the last of it undone.
    pub fn undo(&mut self) {
        self.finish_recording();
        self.ui.drag = None;
        if self.song.undo() {
            self.after_undo();
        }
    }

    pub fn redo(&mut self) {
        self.finish_recording();
        self.ui.drag = None;
        if self.song.redo() {
            self.after_undo();
        }
    }

    fn after_undo(&mut self) {
        self.nudged = None;
        self.lose_track_coming();
        self.changed();
        if !self.picked.is_empty() {
            let there: HashSet<Id> = self.picked_notes().iter().map(|n| n.id).collect();
            self.picked = there;
        }
    }

    pub fn has_picked(&self) -> bool {
        !self.picked.is_empty()
    }

    pub fn pick_all(&mut self) {
        self.picked = self.song.tracks[self.track].notes.iter().map(|n| n.id).collect();
    }

    pub fn delete(&mut self) {
        let edits: Vec<Edit> = self.picked_notes().iter().map(|n| Edit::RemoveNote(self.track, n.id)).collect();
        if !edits.is_empty() && self.edit(&edits, false).is_some() {
            self.picked.clear();
        }
    }

    /// The notes chosen, as text for the clipboard.
    pub fn copy(&self) -> Option<String> {
        let notes: Vec<NewNote> = self.picked_notes().iter().map(NewNote::from).collect();
        (!notes.is_empty()).then(|| text::notes_text(&notes, self.bars.crotchet as u32))
    }

    pub fn cut(&mut self) -> Option<String> {
        let copied = self.copy();
        self.delete();
        copied
    }

    /// Puts the clipboard's notes where the song's played from, and that place after them, so the next go there.
    pub fn paste(&mut self, clip: &str) -> bool {
        let Some((beat, notes)) = text::notes_of(clip) else {
            self.said = Some((tr("The clipboard has no notes to paste.").to_string(), false));
            return false;
        };
        let channel = self.channel();
        let scaled = |ticks: u64| (ticks as f64 * self.bars.crotchet as f64 / f64::from(beat)).round() as u64;
        let at = self.position().round() as u64;
        let from = if self.is_playing() { self.snap.nearest(&self.bars, at as f64) } else { at }.saturating_sub(self.offset());
        let notes: Vec<NewNote> = notes.iter().map(|n| NewNote { channel, start: from + scaled(n.start), length: n.length.map(|l| scaled(l).max(1)), ..*n }).collect();
        let end = notes.iter().map(|n| n.start + n.length.unwrap_or(0)).max().unwrap_or(from) + self.offset();
        self.add_notes(&notes);
        if !self.is_playing() {
            let unit = self.snap.unit(&self.bars, end);
            let next = self.snap.before(&self.bars, end as f64);
            self.go_to(if next < end { (next as f64 + unit).round() as u64 } else { next });
        }
        true
    }

    /// Moves the notes chosen by steps of the snap and by semitones, or with none chosen, the place.
    pub fn nudge(&mut self, across: i64, up: i32) {
        let notes = self.picked_notes();
        if notes.is_empty() {
            if across != 0 {
                let unit = self.snap.unit(&self.bars, self.place);
                let here = self.place as f64;
                let to = if across > 0 { self.snap.before(&self.bars, here) as f64 + unit } else { (here - 1.0).max(0.0) };
                let to = self.snap.before(&self.bars, to + 0.5);
                self.go_to(to);
            }
            return;
        }
        let first = notes.iter().map(|n| n.start.tick).min().unwrap_or(0);
        let by = (self.snap.unit(&self.bars, first).round() as i64 * across).max(-(first as i64));
        let (low, high) = span(&notes);
        let up = up.clamp(-i32::from(low), 127 - i32::from(high));
        if (by, up) == (0, 0) {
            return;
        }
        let moved: Vec<(Id, NewNote)> = notes.iter().map(|n| (n.id, moved(n, by, up))).collect();
        let more = self.nudged.is_some_and(|at| at.elapsed() < NUDGED);
        self.change_notes(&moved, more);
        self.nudged = Some(Instant::now());
        if up != 0 {
            self.sound(moved[0].1.key, moved[0].1.velocity);
        }
    }

    /// Moves the beginnings of the notes chosen to the snap, with their lengths as they are.
    pub fn quantise(&mut self) {
        let offset = self.offset();
        let moved = |n: &Note| NewNote { start: self.snap.nearest(&self.bars, (n.start.tick + offset) as f64).saturating_sub(offset), ..NewNote::from(n) };
        let all: Vec<(Id, NewNote)> = self.picked_notes().iter().map(|n| (n.id, moved(n))).collect();
        self.change_notes(&all, false);
    }

    /// The tempo in force at the place, in beats a minute, and whether there's a tempo to change.
    pub fn tempo(&self) -> (f64, bool) {
        let fixed = crate::midi_play::beat_of(&self.song).1.is_some();
        let beat = self.song.tempo_at(self.position() as u64).map_or(crate::engine::song::USUAL_TEMPO, |t| t.3);
        (60e6 / f64::from(beat.max(1)), !fixed)
    }

    pub fn set_tempo(&mut self, bpm: f64, more: bool) {
        let what = What::Tempo((60e6 / bpm.clamp(5.0, 999.0)).round() as u32);
        let edit = match self.song.tempo_at(self.position() as u64) {
            Some((t, id, tick, _)) => Edit::ChangePoint(t, id, tick, what),
            None => Edit::AddPoint(0, 0, what),
        };
        self.edit(&[edit], more);
    }

    pub fn set_signature(&mut self, count: u8, note: u32) {
        self.song.set_signature(self.position() as u64, count, note);
        self.changed();
    }
}

fn is_song_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(text::ENDING))
}

/// A note so far across and up. It's for the caller to have kept it on the keys.
fn moved(note: &Note, across: i64, up: i32) -> NewNote {
    let new = NewNote::from(note);
    NewNote { start: new.start.saturating_add_signed(across), key: (i32::from(new.key) + up).clamp(0, 127) as u8, ..new }
}

/// The lowest and highest keys of some notes.
fn span(notes: &[Note]) -> (u8, u8) {
    notes.iter().fold((127, 0), |(low, high), n| (low.min(n.key), high.max(n.key)))
}

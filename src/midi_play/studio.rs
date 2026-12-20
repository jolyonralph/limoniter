//! A song that's being worked on, as the engine takes it. Where a file that's only played has a part for each channel,
//! here each track has its own, so that it can have its own instrument, level and pan. The controllers of a channel go
//! to every track that's on it, as they would on a synthesizer.

use super::{Ports, everything, sounds};
use crate::engine::MAX_PARTS;
use crate::engine::drums::Drums;
use crate::engine::instrument::Part;
use crate::engine::song::{ControlData, SongData};
use crate::fm::{Fm, Quality};
use crate::i18n::tf;
use crate::midi_doc::inside::{self, Inside};
use crate::midi_doc::setup::Instrument;
use crate::midi_doc::tracks::DRUMS;
use crate::midi_doc::{Id, MidiSong, What};
use crate::midi_song::{Reading, load_apart, read_apart};
use crate::soundfont::packed::{Print, Sounds};
use crate::soundfont::player::Bank;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What one part of the engine plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Seat {
    pub instrument: Instrument,
    /// Where the song chooses, it chooses among drum kits.
    pub drums: bool,
}

/// Which part of the engine each track's channels have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub seats: Vec<Seat>,
    places: HashMap<(usize, u8), u8>,
    /// The track each seat is for: the first, where more tracks than there's room for share one.
    pub tracks: Vec<usize>,
}

impl Layout {
    pub fn new(song: &MidiSong) -> Layout {
        let mut layout = Layout::default();
        for (t, track) in song.tracks.iter().enumerate() {
            let channels = track.channels() | track.channel().map_or(0, |c| 1 << c);
            for channel in (0..16u8).filter(|c| channels & 1 << c != 0) {
                let seat = Seat { instrument: track.setup.instrument.clone(), drums: channel == DRUMS };
                // One's left for pads where no track has drums, and one for the metronome.
                let place = if layout.seats.len() < MAX_PARTS - 2 {
                    layout.seats.push(seat);
                    layout.tracks.push(t);
                    layout.seats.len() - 1
                } else {
                    layout.seats.iter().rposition(|s| *s == seat).unwrap_or(layout.seats.len() - 1)
                };
                layout.places.insert((t, channel), place as u8);
            }
        }
        layout
    }

    /// The part a track is played by on a channel, or on its own.
    pub fn part(&self, song: &MidiSong, t: usize) -> Option<u8> {
        self.places.get(&(t, song.tracks.get(t)?.channel()?)).copied()
    }

    /// The part the pads of a keyboard play: the first track of drums, or one that's there for them.
    pub fn drums(&self) -> u8 {
        self.seats.iter().position(is_drums).unwrap_or(self.seats.len()) as u8
    }

    /// The song with its notes and controllers given to these parts. Tracks that are muted, or not among those to be
    /// heard alone, are left out, and so are any notes and controllers that are to be hushed.
    pub fn data(&self, song: &MidiSong, hushed: &dyn Fn(Id) -> bool) -> SongData {
        let alone = song.tracks.iter().any(|t| t.solo);
        self.data_of(song, |t| if alone { song.tracks[t].solo } else { !song.tracks[t].mute }, hushed)
    }

    fn data_of(&self, song: &MidiSong, heard: impl Fn(usize) -> bool, hushed: &dyn Fn(Id) -> bool) -> SongData {
        let (mut data, ports) = everything(song);
        let mut notes = data.notes.iter_mut();
        for (t, track) in song.tracks.iter().enumerate() {
            let on = heard(t);
            for (n, note) in track.notes.iter().zip(&mut notes) {
                note.part = self.places.get(&(t, n.channel)).copied().unwrap_or(0);
                if !on || hushed(n.id) {
                    note.velocity = 0;
                }
            }
        }
        data.notes.retain(|n| n.velocity > 0);
        data.controls = self.controls(song, &ports, &data.controls, hushed);
        data
    }

    fn controls(&self, song: &MidiSong, ports: &Ports, controls: &[ControlData], hushed: &dyn Fn(Id) -> bool) -> Vec<ControlData> {
        // The parts that hear each channel of each port.
        let mut hear: [Vec<u8>; MAX_PARTS] = std::array::from_fn(|_| Vec::new());
        for (&(t, channel), &place) in &self.places {
            let heard = &mut hear[usize::from(ports.part(t, channel))];
            if !heard.contains(&place) {
                heard.push(place);
            }
        }
        let places = song.tracks.iter().enumerate().flat_map(|(t, track)| {
            track.points.iter().filter_map(move |p| match p.what {
                What::Control { channel, .. } => Some((t, channel, p.id)),
                What::Tempo(_) => None,
            })
        });
        controls.iter().zip(places).filter(|(_, (.., id))| !hushed(*id)).flat_map(|(c, (t, channel, _))| hear[usize::from(ports.part(t, channel))].iter().map(|&part| ControlData { part, ..*c })).collect()
    }
}

/// Whether a track with this has a drum to each key.
pub fn is_drums(seat: &Seat) -> bool {
    match &seat.instrument {
        Instrument::Song => seat.drums,
        Instrument::MadeDrums => true,
        Instrument::Font(font) => font.bank == 128,
        Instrument::Made(_) | Instrument::Fm(_) | Instrument::Sampled(_) => false,
    }
}

/// Where a song's SoundFont is read from.
#[derive(Clone, Debug, PartialEq)]
enum Where {
    File(PathBuf),
    /// The song's own file, by what it calls it there.
    Song(PathBuf),
}

struct Slot {
    /// What the song calls it by.
    path: PathBuf,
    from: Where,
    read: Reading,
    /// It's been seen to be ready.
    seen: bool,
}

/// The SoundFonts a song has wanted, each read once, on a thread of its own as a big one takes seconds.
pub struct Fonts {
    read: Vec<Slot>,
    /// Those that came in the song's file.
    pub inside: Inside,
    /// Which of those is for what the song's own programs ask for.
    pub midi_font: Option<PathBuf>,
    /// The one chosen for MIDI files.
    pub chosen: fn() -> Option<PathBuf>,
    /// The one whose sounds are being chosen from, which is kept though no track may have it yet.
    looked_at: Option<PathBuf>,
    /// How many have become ready since they were first asked for, for telling when to ask again.
    pub arrived: u64,
}

impl Default for Fonts {
    fn default() -> Fonts {
        Fonts { read: Vec::new(), inside: Inside::default(), midi_font: None, looked_at: None, chosen: || crate::midi_song::chosen().soundfont, arrived: 0 }
    }
}

impl Fonts {
    /// The sounds of the one that a song calls by this path, why they can't be had, or nothing if it's still being read.
    pub fn get(&mut self, path: &Path, beside: Option<&Path>) -> Option<Result<Arc<Bank>, String>> {
        self.looked_at = Some(path.to_path_buf());
        if let Some(slot) = self.read.iter().find(|s| s.path == path) {
            return slot.read.get().cloned();
        }
        let from = self.source(path, beside);
        self.read(path, from)
    }

    fn read(&mut self, path: &Path, from: Where) -> Option<Result<Arc<Bank>, String>> {
        if let Some(slot) = self.read.iter().find(|s| s.from == from && s.path == path) {
            return slot.read.get().cloned();
        }
        let read = match &from {
            Where::File(file) => load_apart(file),
            Where::Song(path) => {
                let kept = self.inside.find(path).cloned()?;
                read_apart(move || inside::bank(&kept))
            }
        };
        let now = read.get().cloned();
        self.read.push(Slot { path: path.to_path_buf(), from, read, seen: now.is_some() });
        now
    }

    /// The same, waiting for it: for work that has a thread of its own.
    pub fn wait(&mut self, path: &Path, beside: Option<&Path>) -> Result<Arc<Bank>, String> {
        loop {
            if let Some(read) = self.get(path, beside) {
                return read;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// For other work on the same song: where these are to be had, with none read yet.
    pub fn afresh(&self) -> Fonts {
        Fonts { inside: self.inside.clone(), midi_font: self.midi_font.clone(), chosen: self.chosen, ..Fonts::default() }
    }

    /// Sees whether any has become ready.
    pub fn look(&mut self) {
        for slot in self.read.iter_mut().filter(|s| !s.seen && s.read.get().is_some()) {
            slot.seen = true;
            self.arrived += 1;
        }
    }

    /// Whether it's still being read.
    pub fn is_reading(&self, path: &Path) -> bool {
        self.read.iter().any(|s| s.path == path && s.read.get().is_none())
    }

    /// One that has been read, as it's wanted for playing.
    pub fn ready(&self, path: &Path) -> Option<Arc<Bank>> {
        self.read.iter().find(|s| s.path == path)?.read.get()?.as_ref().ok().cloned()
    }

    /// Those that couldn't be had may be there by now, so they're to be tried again.
    pub fn forget_failures(&mut self) {
        self.read.retain(|s| !matches!(s.read.get(), Some(Err(_))));
    }

    /// What plays a song's own programs.
    pub fn for_programs(&self) -> Option<PathBuf> {
        self.midi_font.clone().filter(|p| self.inside.find(p).is_some()).or_else(self.chosen)
    }

    /// The one in the song's file comes first, as that's the one it was made with. But a part of one gives way to the
    /// whole of it, if that's here.
    fn source(&self, path: &Path, beside: Option<&Path>) -> Where {
        let Some(kept) = self.inside.find(path) else { return Where::File(self.file(path, beside)) };
        if kept.about.sounds.is_some() {
            let file = self.file(path, beside);
            if Print::of(&file) == Some(kept.about.print) {
                return Where::File(file);
            }
        }
        Where::Song(path.to_path_buf())
    }

    /// Where a SoundFont's file is now: where it was, or beside the song, or the one chosen for MIDI files if that has
    /// the same name.
    pub fn file(&self, path: &Path, beside: Option<&Path>) -> PathBuf {
        let name = inside::file_name(path);
        if name.is_empty() {
            return path.to_path_buf();
        }
        let near = beside.map(|folder| folder.join(&name));
        let chosen = (self.chosen)().filter(|c| c.file_name().is_some_and(|n| n == &name[..]));
        [Some(path.to_path_buf()), near, chosen].into_iter().flatten().find(|p| p.is_file()).unwrap_or_else(|| path.to_path_buf())
    }

    /// Forgets those no longer wanted, which may be big.
    fn keep(&mut self, wanted: &[Where]) {
        let looked_at = self.looked_at.clone();
        self.read.retain(|s| wanted.contains(&s.from) || Some(&s.path) == looked_at.as_ref());
    }
}

/// The instruments for some seats, with one more for pads, and what's to be said of those that can't be had. Until one
/// has been read, Limoniter's own sounds play in its place.
pub fn parts(seats: &[Seat], fonts: &mut Fonts, beside: Option<&Path>) -> (Vec<Part>, Option<String>) {
    let mut trouble = None;
    let mut wanted = Vec::new();
    let for_programs = fonts.for_programs();
    let mut get = |path: &Path| {
        let from = fonts.source(path, beside);
        let bank = fonts.read(path, from.clone());
        wanted.push(from);
        bank?.map_err(|why| trouble = Some(tf!("{}: {} Limoniter's own sounds play in its place.", inside::file_name(path), why))).ok()
    };
    let chosen = if seats.iter().any(|s| s.instrument == Instrument::Song) { for_programs.as_deref().and_then(&mut get) } else { None };
    let mut all: Vec<Part> = seats
        .iter()
        .map(|seat| match &seat.instrument {
            Instrument::Song => sounds::as_asked(chosen.as_ref(), seat.drums),
            Instrument::Made(program) => sounds::one(None, 0, *program),
            Instrument::MadeDrums => sounds::one(None, 128, 0),
            Instrument::Font(font) => sounds::one(get(&font.path).as_ref(), font.bank, font.program),
            Instrument::Fm(sound) => Part::new(Fm::new([sound.patch.clone()].into(), Quality::Live)),
            Instrument::Sampled(sound) => sound.part(),
        })
        .collect();
    all.push(Part::new(Drums::new()));
    fonts.keep(&wanted);
    (all, trouble)
}

/// The SoundFonts a song plays, by what it calls them, and the sounds it asks of each. `for_programs` is the one for
/// what its own programs ask for.
pub fn asked(song: &MidiSong, layout: &Layout, for_programs: Option<&Path>) -> Vec<(PathBuf, Sounds)> {
    let mut all: Vec<(PathBuf, Sounds)> = Vec::new();
    let mut add = |path: &Path, sounds: &mut dyn Iterator<Item = (u16, u8)>| {
        let at = all.iter().position(|(p, _)| p == path).unwrap_or_else(|| {
            all.push((path.to_path_buf(), Sounds::new()));
            all.len() - 1
        });
        all[at].1.extend(sounds);
    };
    for track in &song.tracks {
        if let Instrument::Font(font) = &track.setup.instrument {
            add(&font.path, &mut std::iter::once((font.bank, font.program)));
        }
    }
    if let Some(path) = for_programs
        && layout.seats.iter().any(|s| s.instrument == Instrument::Song)
    {
        // With every track, as one that's muted now may not be later.
        let song = crate::engine::song::Song::new(&layout.data_of(song, |_| true, &|_| false), 48_000);
        let drums: Vec<bool> = layout.seats.iter().map(|s| s.drums).collect();
        for (seat, sounds) in layout.seats.iter().zip(sounds::asked(&song, &drums)) {
            if seat.instrument == Instrument::Song && !sounds.is_empty() {
                add(path, &mut sounds.into_iter());
            }
        }
    }
    all
}

#[cfg(test)]
#[path = "studio_tests.rs"]
mod tests;

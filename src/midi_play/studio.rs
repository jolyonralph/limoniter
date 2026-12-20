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
use crate::midi_doc::setup::Instrument;
use crate::midi_doc::tracks::DRUMS;
use crate::midi_doc::{MidiSong, What};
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
                // One's left for pads where no track has drums.
                let place = if layout.seats.len() < MAX_PARTS - 1 {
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
    /// heard alone, are left out.
    pub fn data(&self, song: &MidiSong) -> SongData {
        let (mut data, ports) = everything(song);
        let alone = song.tracks.iter().any(|t| t.solo);
        let heard = |t: usize| if alone { song.tracks[t].solo } else { !song.tracks[t].mute };
        let mut notes = data.notes.iter_mut();
        for (t, track) in song.tracks.iter().enumerate() {
            let on = heard(t);
            for (n, note) in track.notes.iter().zip(&mut notes) {
                note.part = self.places.get(&(t, n.channel)).copied().unwrap_or(0);
                if !on {
                    note.velocity = 0;
                }
            }
        }
        data.notes.retain(|n| n.velocity > 0);
        data.controls = self.controls(song, &ports, &data.controls);
        data
    }

    fn controls(&self, song: &MidiSong, ports: &Ports, controls: &[ControlData]) -> Vec<ControlData> {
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
                What::Control { channel, .. } => Some((t, channel)),
                What::Tempo(_) => None,
            })
        });
        controls.iter().zip(places).flat_map(|(c, (t, channel))| hear[usize::from(ports.part(t, channel))].iter().map(|&part| ControlData { part, ..*c })).collect()
    }
}

/// Whether a track with this has a drum to each key.
pub fn is_drums(seat: &Seat) -> bool {
    match &seat.instrument {
        Instrument::Song => seat.drums,
        Instrument::MadeDrums => true,
        Instrument::Font(font) => font.bank == 128,
        Instrument::Made(_) | Instrument::Fm(_) => false,
    }
}

/// The SoundFonts a song has wanted, each read once, or why it couldn't be.
pub struct Fonts {
    read: Vec<(PathBuf, Result<Arc<Bank>, String>)>,
    /// The one chosen for MIDI files.
    pub chosen: fn() -> Option<PathBuf>,
}

impl Default for Fonts {
    fn default() -> Fonts {
        Fonts { read: Vec::new(), chosen: || crate::midi_song::chosen().soundfont }
    }
}

impl Fonts {
    pub fn get(&mut self, path: &Path) -> Result<Arc<Bank>, String> {
        if let Some((_, bank)) = self.read.iter().find(|(p, bank)| p == path && bank.is_ok()) {
            return bank.clone();
        }
        let bank = crate::midi_song::load_font(path).map(crate::soundfont::player::ready);
        self.read.retain(|(p, _)| p != path);
        self.read.push((path.to_path_buf(), bank.clone()));
        bank
    }

    /// Where a song's SoundFont is now: where it was, or beside the song, or the one chosen for MIDI files if that has
    /// the same name.
    fn find(&self, path: &Path, beside: Option<&Path>) -> PathBuf {
        let Some(name) = path.file_name() else { return path.to_path_buf() };
        let near = beside.map(|folder| folder.join(name));
        let chosen = (self.chosen)().filter(|c| c.file_name() == Some(name));
        [Some(path.to_path_buf()), near, chosen].into_iter().flatten().find(|p| p.is_file()).unwrap_or_else(|| path.to_path_buf())
    }

    /// Forgets those no longer wanted, which may be big.
    fn keep(&mut self, wanted: &[PathBuf]) {
        self.read.retain(|(path, _)| wanted.contains(path));
    }
}

/// The instruments for some seats, with one more for pads, and what's to be said of those that can't be had.
pub fn parts(seats: &[Seat], fonts: &mut Fonts, beside: Option<&Path>) -> (Vec<Part>, Option<String>) {
    let mut trouble = None;
    let mut wanted = Vec::new();
    let chosen_at = (fonts.chosen)();
    let found: Vec<Option<PathBuf>> = seats
        .iter()
        .map(|seat| match &seat.instrument {
            Instrument::Font(font) => Some(fonts.find(&font.path, beside)),
            _ => None,
        })
        .collect();
    let mut get = |path: PathBuf| {
        let bank = fonts.get(&path);
        wanted.push(path.clone());
        bank.map_err(|why| {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            trouble = Some(tf!("{}: {} Limoniter's own sounds play in its place.", name, why));
        })
        .ok()
    };
    let chosen = if seats.iter().any(|s| s.instrument == Instrument::Song) { chosen_at.and_then(&mut get) } else { None };
    let mut all: Vec<Part> = seats
        .iter()
        .zip(found)
        .map(|(seat, found)| match &seat.instrument {
            Instrument::Song => sounds::as_asked(chosen.as_ref(), seat.drums),
            Instrument::Made(program) => sounds::one(None, 0, *program),
            Instrument::MadeDrums => sounds::one(None, 128, 0),
            Instrument::Font(font) => sounds::one(found.and_then(&mut get).as_ref(), font.bank, font.program),
            Instrument::Fm(sound) => Part::new(Fm::new([sound.patch.clone()].into(), Quality::Live)),
        })
        .collect();
    all.push(Part::new(Drums::new()));
    fonts.keep(&wanted);
    (all, trouble)
}

#[cfg(test)]
#[path = "studio_tests.rs"]
mod tests;

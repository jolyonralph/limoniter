//! What a MIDI keyboard does in each of the trackers: notes written in the pattern, and knobs that move the tab's
//! own numbers. Where a note goes, and everything about the keyboards themselves, is `tracker_midi`.

use super::chip_screen::ChipTab;
use super::tracker_midi::{Did, INSTRUMENT, Kind, STEP, Song, Struck, VOLUME};
use super::tracker_screen::TrackerTab;
use super::*;
use crate::chiptrack::{ChipSong, MAX_NOTE, NOTE_OFF};
use crate::engine::instrument::Part;
use crate::i18n::tr;
use crate::midi_learn::Control;
use crate::tracker::doc::{KEY_OFF, Target};
use crate::tracker::ops::Editor;
use crate::tracker::play::Heard;
use crate::tracker::sounder::{Plan, Sounder, touch};
use std::sync::Arc;

/// Where one of `count` steps from `low` is, from 0 to 1, and back.
fn at(value: usize, low: usize, count: usize) -> f64 {
    value.saturating_sub(low) as f64 / count.saturating_sub(1).max(1) as f64
}

fn step_at(place: f64, low: usize, count: usize) -> usize {
    low + (place.clamp(0.0, 1.0) * count.saturating_sub(1) as f64).round() as usize
}

fn octaves(editor: &Editor) -> (usize, usize) {
    let (low, high) = editor.octave_range();
    (low.into(), usize::from(high - low) + 1)
}

const CHIP_OCTAVES: usize = 8;

fn place_in_tracker(editor: &Editor, control: &Control) -> f64 {
    match control.id {
        id if id == INSTRUMENT.id => at(editor.sample.max(1), 1, editor.module.slot_count()),
        id if id == VOLUME.id => VOLUME.place(editor.module.slot(editor.sample).map_or(0.0, |s| s.volume.into())),
        id if id == STEP.id => STEP.place(editor.step as f64),
        _ => {
            let (low, count) = octaves(editor);
            at(editor.octave.into(), low, count)
        }
    }
}

fn place_in_chip(tab: &ChipTab, control: &Control) -> f64 {
    let e = &tab.editor;
    match control.id {
        id if id == INSTRUMENT.id => at(e.instrument, 1, e.song.instruments.len()),
        id if id == STEP.id => STEP.place(e.step as f64),
        _ => at(e.octave.into(), 0, CHIP_OCTAVES),
    }
}

fn tracker_song<'a>(editor: &Editor, parts: &'a dyn Fn(Plan, Plan) -> Result<Vec<Part>, String>) -> Song<'a> {
    Song {
        kind: if editor.module.target.is_amiga() { Kind::Amiga } else { Kind::Pc },
        instrument: if editor.sample > 0 { editor.sample } else { editor.current().sample.into() },
        instruments: editor.module.slot_count(),
        middle: (editor.octave - editor.octave_range().0) * 12 + 1,
        highest: editor.caps().max_note,
        volumes: editor.module.volumes(),
        smooth: crate::tracker::enhance::chosen().smooth,
        sounds: editor.sounds,
        parts,
    }
}

fn chip_song<'a>(tab: &ChipTab, parts: &'a dyn Fn(Plan, Plan) -> Result<Vec<Part>, String>) -> Song<'a> {
    Song { kind: Kind::Chip, instrument: tab.editor.instrument, instruments: tab.editor.song.instruments.len(), middle: tab.editor.octave * 12 + 1, highest: MAX_NOTE, volumes: Vec::new(), smooth: false, sounds: tab.sounds.0, parts }
}

impl Limoniter {
    /// At the start of each frame, for every tracker: those not in front give up the keyboards.
    pub(super) fn trackers_before_frame(&mut self) {
        for doc in &mut self.docs {
            if let Some(tab) = &mut doc.tracker {
                tab.midi.before_frame();
            }
            if let Some(tab) = &mut doc.chip {
                tab.midi.before_frame();
            }
        }
    }

    /// Whether the keyboards are to be had: Settings has a page that wants them too, and may teach them something.
    fn keyboards_had(&self) -> bool {
        !matches!(self.dialog, Dialog::Settings(_))
    }

    fn midi_settings(&mut self) {
        self.dialog = Dialog::Settings(settings::WindowState { find: tr("MIDI keyboards").to_string(), focus: true, ..settings::WindowState::default() });
    }

    /// The tracker in front and a MIDI keyboard. `blocked` is with a box open over it: it's heard, and nothing's written.
    pub(super) fn tracker_midi(&mut self, tab: &mut TrackerTab, ctx: &egui::Context, blocked: bool) {
        if !self.keyboards_had() {
            return tab.midi.let_go();
        }
        if self.screenshot.is_some() {
            tab.midi.silent();
        }
        let module = &tab.editor.module;
        let parts = |keys: Plan, pads: Plan| {
            let song = Arc::new(module.sounds()?);
            Ok(vec![Part::new(Sounder::new(song.clone(), keys)), Part::new(Sounder::new(song, pads))])
        };
        let song = tracker_song(&tab.editor, &parts);
        let did = tab.midi.in_front(&song, ctx.input(|i| i.pointer.any_down()), |c| place_in_tracker(&tab.editor, c));
        let names = |n: usize| tab.editor.module.slot_name(n);
        let settings = tab.midi.window(ctx, &song, &names, |c| place_in_tracker(&tab.editor, c));
        for one in did {
            self.tracker_heard(tab, one, !blocked);
        }
        if settings {
            self.midi_settings();
        }
        keep_looking(ctx, tab.midi.words().is_some());
    }

    /// The row that was being heard at a moment, while the tab plays.
    fn row_heard(&self, playing: bool, at: std::time::Instant) -> Option<Heard> {
        let music = self.music.as_ref().filter(|_| playing)?;
        let only = |(position, row)| Heard { position, row, since: 0.0, length: 0.0 };
        music.place_at(at).or_else(|| music.place().map(|p| only((p.position, p.row)))).or_else(|| music.chip_state().map(|(place, _, _)| only(place)))
    }

    fn tracker_heard(&mut self, tab: &mut TrackerTab, did: Did, write: bool) {
        match did {
            Did::Struck(struck) => {
                let heard = self.row_heard(tab.playing.is_some(), struck.at).map(|h| tab.midi.row_for(&h, tab.row_after()));
                tab.said.clear();
                let track = if write && tab.editor.edit_mode { tab.write_struck(&struck, heard) } else { None };
                tab.heard(track.unwrap_or(tab.editor.channel), struck.instrument.into());
            }
            Did::LetGo { by, at } => {
                let heard = self.row_heard(tab.playing.is_some(), at);
                let after = tab.row_after();
                let e = &mut tab.editor;
                if let Some(place) = tab.midi.off_place(&by, at, heard, (e.position, e.row), after)
                    && write
                    && e.edit_mode
                    && !e.module.target.is_amiga()
                {
                    let pattern = e.module.pattern_at(place.position);
                    if e.module.step(pattern, place.row, place.track).note == 0 {
                        e.write((pattern, place.row, place.track), place.with, |s| s.note = KEY_OFF);
                    }
                }
            }
            Did::Turned(control, to, with) => {
                let e = &mut tab.editor;
                match control.id {
                    id if id == INSTRUMENT.id => e.select_sample(step_at(to, 1, e.module.slot_count()) as i32 - e.sample as i32),
                    id if id == VOLUME.id => e.turn_volume(VOLUME.value(to).round() as u8, with),
                    id if id == STEP.id => e.step = STEP.value(to).round() as usize,
                    _ => {
                        let (low, count) = octaves(e);
                        e.octave = step_at(to, low, count) as u8;
                    }
                }
            }
            Did::Said(what) => tab.said = what,
        }
    }

    /// The same for the chip tracker.
    pub(super) fn chip_midi(&mut self, tab: &mut ChipTab, ctx: &egui::Context, blocked: bool) {
        if !self.keyboards_had() {
            return tab.midi.let_go();
        }
        if self.screenshot.is_some() {
            tab.midi.silent();
        }
        tab.count_sounds();
        let parts = |keys: Plan, pads: Plan| {
            // Only its instruments are wanted: the chip of each part is its own.
            let song = ChipSong { order: vec![0], patterns: vec![crate::chiptrack::Pattern::new(1, tab.editor.song.tracks())], restart: 0, ..tab.editor.song.clone() };
            Ok(vec![Part::new(crate::chiptrack::sounder::Sounder::new(&song, keys)), Part::new(crate::chiptrack::sounder::Sounder::new(&song, pads))])
        };
        let song = chip_song(tab, &parts);
        // Taken out, as its song is what's to be played.
        let mut midi = std::mem::take(&mut tab.midi);
        let did = midi.in_front(&song, ctx.input(|i| i.pointer.any_down()), |c| place_in_chip(tab, c));
        let names = |n: usize| n.checked_sub(1).and_then(|i| tab.editor.song.instruments.get(i)).map(|i| i.name.clone()).unwrap_or_default();
        let settings = midi.window(ctx, &song, &names, |c| place_in_chip(tab, c));
        tab.midi = midi;
        for one in did {
            self.chip_heard(tab, one, !blocked);
        }
        if settings {
            self.midi_settings();
        }
        keep_looking(ctx, tab.midi.words().is_some());
    }

    fn chip_heard(&mut self, tab: &mut ChipTab, did: Did, write: bool) {
        match did {
            Did::Struck(struck) => {
                let heard = self.row_heard(tab.playing.is_some(), struck.at).map(|h| tab.midi.row_for(&h, tab.row_after()));
                tab.said.clear();
                let track = if write && tab.editor.edit_mode { tab.write_struck(&struck, heard) } else { None };
                tab.heard(track.unwrap_or(tab.editor.track));
            }
            Did::LetGo { by, at } => {
                let heard = self.row_heard(tab.playing.is_some(), at);
                let after = tab.row_after();
                let e = &mut tab.editor;
                if let Some(place) = tab.midi.off_place(&by, at, heard, (e.position, e.row), after)
                    && write
                    && e.edit_mode
                {
                    let pattern = e.song.pattern_at(place.position);
                    if e.song.cell(pattern, place.row, place.track).note == 0 {
                        e.write((pattern, place.row, place.track), place.with, |c| c.note = NOTE_OFF);
                    }
                }
            }
            Did::Turned(control, to, _) => {
                let e = &mut tab.editor;
                match control.id {
                    id if id == INSTRUMENT.id => e.instrument = step_at(to, 1, e.song.instruments.len()),
                    id if id == STEP.id => e.step = STEP.value(to).round() as usize,
                    _ => e.octave = step_at(to, 0, CHIP_OCTAVES) as u8,
                }
            }
            Did::Said(what) => tab.said = what,
        }
    }
}

impl Limoniter {
    /// For a picture: a keyboard that isn't there plays a chord and a pad, with its window open if that's asked for, or
    /// with another program having it.
    pub(super) fn tracker_midi_screenshot_step(&mut self, value: &str) {
        let keyboard = crate::midi_in::MadeUp::default();
        keyboard.plug("1", "SMK-25 II");
        keyboard.take("1", value.contains("taken"));
        let inputs = crate::midi_in::Inputs::made_up(&keyboard);
        let doc = &mut self.docs[self.active];
        let midi = match (&mut doc.tracker, &mut doc.chip) {
            (Some(tab), _) => &mut tab.midi,
            (_, Some(tab)) => &mut tab.midi,
            _ => return,
        };
        midi.made_up(inputs);
        midi.open = value.contains("window");
        midi.play_for_picture(keyboard);
    }
}

/// Nothing else wakes the window for a keyboard: its notes sound at once whatever the window's doing, and this is how
/// soon they're seen, and how soon one that's plugged in is.
fn keep_looking(ctx: &egui::Context, ready: bool) {
    ctx.request_repaint_after(std::time::Duration::from_millis(if ready { 30 } else { 1000 }));
}

/// The row that's played after one, with so many rows at each position of the order: in the next pattern if it was the
/// last, or for a pattern that goes `round`, at its beginning.
fn next_row(rows: Vec<usize>, round: bool) -> impl Fn(usize, usize) -> (usize, usize) {
    move |position, row| {
        if row + 1 < rows.get(position).copied().unwrap_or(1) {
            (position, row + 1)
        } else if round {
            (position, 0)
        } else {
            ((position + 1) % rows.len().max(1), 0)
        }
    }
}

impl TrackerTab {
    fn row_after(&self) -> impl Fn(usize, usize) -> (usize, usize) + use<> {
        let m = &self.editor.module;
        let rows = (0..m.length.max(1)).map(|position| m.patterns.get(m.pattern_at(position)).map_or(1, |p| p.rows)).collect();
        next_row(rows, self.playing == Some(tracker_screen::PlayKind::Pattern))
    }

    /// Writes a note that's been struck, and says in which track.
    fn write_struck(&mut self, struck: &Struck, heard: Option<(usize, usize)>) -> Option<usize> {
        let e = &mut self.editor;
        let Some(place) = self.midi.place(struck, heard, (e.position, e.row, e.channel), e.module.channels()) else {
            self.said = tr("The chord has more notes than the song has tracks.").to_string();
            return None;
        };
        let volume = self.midi.choices.volume.then(|| touch(volume_of(&e.module, struck.instrument, struck.note), struck.velocity));
        let amiga = e.module.target.is_amiga();
        e.write((e.module.pattern_at(place.position), place.row, place.track), place.with, |s| {
            (s.note, s.period) = (struck.note, 0);
            if struck.instrument > 0 {
                s.sample = struck.instrument;
            }
            match volume {
                Some(volume) if !amiga => s.volume = 0x10 + volume,
                // ProTracker's C, set volume: only where there's no other effect to lose.
                Some(volume) if s.effect == 0xC || (s.effect, s.param) == (0, 0) => (s.effect, s.param) = (0xC, volume),
                _ => {}
            }
        });
        if place.moves_on {
            e.advance();
        }
        Some(place.track)
    }
}

/// The volume of the sample an instrument plays a note with.
fn volume_of(module: &crate::tracker::doc::Module, instrument: u8, note: u8) -> u8 {
    let one = usize::from(instrument).checked_sub(1);
    let slot = match module.target {
        Target::Amiga(_) => one.and_then(|i| module.slots.get(i)),
        Target::Pc(_) | Target::Aaa => one.and_then(|i| module.instruments.get(i)).and_then(|i| i.samples.get(i.sample_for(note)).or(i.samples.first())),
    };
    slot.map_or(64, |s| s.volume.min(64))
}

impl ChipTab {
    fn row_after(&self) -> impl Fn(usize, usize) -> (usize, usize) + use<> {
        let song = &self.editor.song;
        let rows = (0..song.order.len().max(1)).map(|position| song.patterns.get(song.pattern_at(position)).map_or(1, |p| p.rows)).collect();
        next_row(rows, self.playing == Some(tracker_screen::PlayKind::Pattern))
    }

    /// Sees whether the instruments sound otherwise than they did.
    fn count_sounds(&mut self) {
        if self.sounds.1 != Some(self.editor.revision) {
            self.sounds.1 = Some(self.editor.revision);
            let now = (self.editor.song.machine, self.editor.song.hz, &self.editor.song.instruments);
            if self.sounds.2.as_ref().is_none_or(|(machine, hz, instruments)| (*machine, *hz, instruments) != now) {
                self.sounds.0 += 1;
                self.sounds.2 = Some((now.0, now.1, now.2.clone()));
            }
        }
    }

    fn write_struck(&mut self, struck: &Struck, heard: Option<(usize, usize)>) -> Option<usize> {
        let e = &mut self.editor;
        let Some(place) = self.midi.place(struck, heard, (e.position, e.row, e.track), e.song.machine.tuned_tracks()) else {
            self.said = tr("The chord has more notes than the chip has tracks.").to_string();
            return None;
        };
        let volume = self.midi.choices.volume.then(|| crate::chiptrack::sounder::touch(struck.velocity));
        e.write((e.song.pattern_at(place.position), place.row, place.track), place.with, |c| {
            (c.note, c.instrument) = (struck.note, struck.instrument);
            if let Some(volume) = volume {
                c.volume = volume;
            }
        });
        if place.moves_on {
            e.advance();
        }
        Some(place.track)
    }
}

#[cfg(test)]
#[path = "tracker_midi_tests.rs"]
mod tests;

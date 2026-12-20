//! The chip tracker as a tab: making and opening chip songs, its keys (only while it has the focus), playing through
//! the shared output with what is edited heard at once, and saving the song and its WAV and VGM exports. What it
//! looks like is `chip_screen`; what editing does is `chiptrack::edit`.

use super::chip_screen::{ChipAct, ChipTab, Naming};
use super::tracker_screen::PlayKind;
use super::*;
use crate::chiptrack::edit::{CField, ChipEditor};
use crate::chiptrack::{ChipSong, Machine, export, file};
use crate::i18n::{tf, tr};
use crate::tracker::ops::piano_semitone;

impl Limoniter {
    pub(super) fn chip_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.chip.is_some())
    }

    pub(super) fn chip_new(&mut self, machine: Machine) {
        self.open_chip(ChipEditor::new(ChipSong::new(machine)), None);
    }

    /// Opens a song in a tab of its own.
    pub(super) fn open_chip(&mut self, editor: ChipEditor, path: Option<PathBuf>) {
        if self.no_file() {
            self.docs.clear();
        }
        let n = self.docs.iter().filter(|d| d.chip.is_some() && d.path.is_none()).count() + 1;
        let title = match &path {
            Some(p) => p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            None => tf!("Chip song {n}.lcs"),
        };
        let mut doc = Document::new(title);
        doc.text.read_only = true;
        doc.disk_stamp = path.as_deref().and_then(super::file_stamp);
        doc.path = path;
        doc.chip = Some(Box::new(ChipTab::new(editor)));
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// A chip song file's bytes opened in the tracker.
    pub(super) fn open_chip_bytes(&mut self, bytes: &[u8], path: Option<PathBuf>) -> Result<(), String> {
        let song = file::read(bytes)?;
        self.open_chip(ChipEditor::new(song), path);
        Ok(())
    }

    /// A demo tune for the machine numbered `value` opened for a picture; a trailing `i` shows the instrument editor.
    pub(super) fn chip_screenshot_step(&mut self, value: &str) {
        let machine = value.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u8>().ok().and_then(Machine::from_id).unwrap_or(Machine::Spectrum128);
        self.open_chip(ChipEditor::new(crate::chiptrack::demo_song(machine)), None);
        if let Some(tab) = self.chip_tab() {
            tab.instruments_view = value.ends_with('i');
            tab.hold = true;
            tab.editor.goto(0, 6, 0, CField::Note);
            tab.vu = vec![0.8, 0.5, 0.3, 0.6, 0.2, 0.4, 0.1, 0.3, 0.5].into_iter().take(tab.editor.song.tracks()).collect();
            tab.scope = (0..512).map(|i| (i as f32 * 0.12).sin().signum() * 0.4 * (1.0 - (i % 128) as f32 / 160.0)).collect();
        }
    }

    pub(super) fn chip_tab(&mut self) -> Option<&mut ChipTab> {
        self.docs.get_mut(self.active).and_then(|d| d.chip.as_deref_mut())
    }

    // ---------- Drawing ----------

    pub(super) fn chip_view(&mut self, ui: &mut Ui, input_on: bool) {
        let index = self.active;
        let Some(mut tab) = self.docs[index].chip.take() else { return };
        let id = self.docs[index].id;
        let blocked = !matches!(self.dialog, Dialog::None);
        let state = self.music.as_ref().filter(|m| m.belongs_to(id) && m.sounding()).and_then(|m| m.chip_state());
        if tab.playing.is_some() && state.is_none() {
            tab.playing = None;
        }
        if let (Some(kind), Some((place, _, _))) = (tab.playing, &state) {
            {
                if kind == PlayKind::Pattern && place.0 != tab.play_start {
                    let start = tab.play_start;
                    self.chip_play_at(&mut tab, id, (start, 0));
                } else {
                    tab.editor.position = place.0.min(tab.editor.song.order.len() - 1);
                    tab.editor.row = place.1.min(tab.editor.rows() - 1);
                }
                // What's changed is heard at once.
                if tab.editor.revision != tab.played_revision {
                    tab.played_revision = tab.editor.revision;
                    let (song, muted) = (tab.editor.song.clone(), tab.editor.muted.clone());
                    if let Some(m) = self.music.as_mut() {
                        m.set_chip_song(&song, &muted);
                    }
                }
            }
        }
        match state {
            Some((_, levels, scope)) => {
                tab.scope = scope;
                tab.tick_meters(Some(&levels));
            }
            None if tab.hold => {}
            None => {
                tab.scope.clear();
                tab.tick_meters(None);
            }
        }
        self.chip_midi(&mut tab, ui.ctx(), blocked);
        tab.draw(ui, input_on && !blocked);
        let acts = std::mem::take(&mut tab.acts);
        self.docs[index].chip = Some(tab);
        for act in acts {
            self.chip_act(index, act);
        }
    }

    fn chip_play_at(&mut self, tab: &mut ChipTab, id: u64, at: (usize, usize)) {
        if cfg!(test) {
            return;
        }
        match super::music_host::Music::start_chip(id, &tab.editor.song, at, &tab.editor.muted, true) {
            Ok(music) => {
                self.music = Some(music);
                tab.played_revision = tab.editor.revision;
            }
            Err(why) => tab.said = why,
        }
    }

    fn chip_play(&mut self, index: usize, kind: Option<PlayKind>, from_row: bool) {
        if cfg!(test) && kind.is_some() {
            return;
        }
        let id = self.docs[index].id;
        let Some(mut tab) = self.docs[index].chip.take() else { return };
        match kind {
            None => {
                tab.playing = None;
                if self.music.as_ref().is_some_and(|m| m.belongs_to(id)) {
                    self.music = None;
                }
            }
            Some(kind) => {
                let at = match (kind, from_row) {
                    (_, true) => (tab.editor.position, tab.editor.row),
                    (PlayKind::Pattern, _) => (tab.editor.position, 0),
                    (PlayKind::Song, _) => (0, 0),
                };
                self.theme_music.preview = None;
                match super::music_host::Music::start_chip(id, &tab.editor.song, at, &tab.editor.muted, true) {
                    Ok(music) => {
                        self.music = Some(music);
                        tab.playing = Some(kind);
                        tab.play_start = tab.editor.position;
                        tab.played_revision = tab.editor.revision;
                        tab.said.clear();
                    }
                    Err(why) => tab.said = why,
                }
            }
        }
        self.docs[index].chip = Some(tab);
    }

    /// A note heard as it's entered, through the same replayer and chip as the song.
    fn chip_audition(&mut self, index: usize, track: usize, note: u8, instrument: u8) {
        if cfg!(test) {
            return;
        }
        let id = self.docs[index].id;
        let Some(tab) = self.docs[index].chip.as_mut() else { return };
        if tab.playing.is_some() {
            return;
        }
        let song = export::audition(&tab.editor.song, track, note, instrument);
        match super::music_host::Music::start_chip(id, &song, (0, 0), &[], false) {
            Ok(music) => self.music = Some(music),
            Err(why) => tab.said = why,
        }
        tab.heard(track);
    }

    fn chip_act(&mut self, index: usize, act: ChipAct) {
        match act {
            ChipAct::PlaySong => self.chip_play(index, Some(PlayKind::Song), false),
            ChipAct::PlayPattern => self.chip_play(index, Some(PlayKind::Pattern), false),
            ChipAct::PlayRow => self.chip_play(index, Some(PlayKind::Song), true),
            ChipAct::Stop => self.chip_play(index, None, false),
            ChipAct::Audition(track, note, instrument) => self.chip_audition(index, track, note, instrument),
            ChipAct::Save => {
                self.chip_save(index);
            }
            ChipAct::Wav => self.open_audio_out_song(index),
            ChipAct::Vgm => self.chip_export(index, true),
        }
    }

    // ---------- Saving ----------

    pub(super) fn chip_save(&mut self, index: usize) -> bool {
        match self.docs[index].path.clone() {
            Some(path) => self.chip_write(index, &path),
            None => self.chip_save_as(index),
        }
    }

    fn stem(&self, index: usize) -> String {
        std::path::Path::new(&self.docs[index].name()).file_stem().map_or_else(|| "song".to_string(), |s| s.to_string_lossy().into_owned())
    }

    pub(super) fn chip_save_as(&mut self, index: usize) -> bool {
        if self.docs[index].chip.is_none() {
            return false;
        }
        let stem = self.stem(index);
        let ay = self.docs[index].chip.as_ref().is_some_and(|t| t.editor.song.machine.family() == crate::chiptrack::Family::Ay);
        let mut dialog = crate::sys_dialogs::file_dialog().set_title(tr("Save song")).set_file_name(format!("{stem}.lcs")).add_filter(tr("Limoniter chip song"), &["lcs"]);
        if ay {
            dialog = dialog.add_filter(tr("ZX Spectrum 128 program (a tape that plays the song)"), &["tap"]);
        }
        let Some(path) = dialog.save_file() else { return false };
        if ay && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tap")) {
            self.chip_write_tape(index, &path);
            return false;
        }
        let path = if path.extension().is_none() { path.with_extension("lcs") } else { path };
        self.chip_write(index, &path)
    }

    /// The song as a Spectrum 128 program: the tape that plays it, and its source beside it.
    pub(super) fn chip_write_tape(&mut self, index: usize, path: &std::path::Path) {
        let stem = self.stem(index);
        let Some(tab) = self.docs[index].chip.as_mut() else { return };
        tab.said = match crate::chiptrack::z80::tape(&tab.editor.song, &stem) {
            Ok((tap, source, notes)) => match std::fs::write(path, tap).and_then(|()| std::fs::write(path.with_extension("asm"), source)) {
                Ok(()) if notes.is_empty() => tf!("Saved {} and its source.", path.display()),
                Ok(()) => tf!("Saved {} and its source. {}", path.display(), notes.join(" ")),
                Err(e) => tf!("Couldn't save {}: {e}", path.display()),
            },
            Err(why) => why,
        };
    }

    /// What F9 runs for a chip song of an AY machine: a Spectrum 128 tape that plays it (made now), on the built-in 128K.
    pub(super) fn chip_runnable(&mut self, report: bool) -> Option<Result<crate::running::Runnable, String>> {
        let stem = self.stem(self.active);
        let tab = self.docs.get_mut(self.active)?.chip.as_mut()?;
        if tab.editor.song.machine.family() != crate::chiptrack::Family::Ay {
            return None;
        }
        let tape = |bytes: Vec<u8>| crate::running::Runnable { machine: crate::running::Machine::Spectrum128, format: crate::running::Format::Tap, name: format!("{stem}.tap"), bytes: std::sync::Arc::new(bytes) };
        if !report {
            return Some(Ok(tape(Vec::new())));
        }
        Some(crate::chiptrack::z80::tape(&tab.editor.song, &stem).map(|(bytes, _, _)| tape(bytes)))
    }

    pub(super) fn chip_write(&mut self, index: usize, path: &std::path::Path) -> bool {
        let Some(tab) = self.docs[index].chip.as_mut() else { return false };
        match std::fs::write(path, file::write(&tab.editor.song)) {
            Ok(()) => {
                tab.editor.mark_saved();
                tab.said = tf!("Saved {}.", path.display());
                self.docs[index].path = Some(path.to_path_buf());
                self.docs[index].disk_stamp = super::file_stamp(path);
                true
            }
            Err(e) => {
                tab.said = tf!("Couldn't save {}: {e}", path.display());
                false
            }
        }
    }

    /// WAV or VGM, asked for a place.
    fn chip_export(&mut self, index: usize, vgm: bool) {
        let stem = self.stem(index);
        let (ext, label) = if vgm { ("vgm", "VGM") } else { ("wav", "WAV") };
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(if vgm { tr("Export as VGM") } else { tr("Export as WAV") }).set_file_name(format!("{stem}.{ext}")).add_filter(label, &[ext]).save_file() else { return };
        self.chip_export_to(index, &path, vgm);
    }

    pub(super) fn chip_export_to(&mut self, index: usize, path: &std::path::Path, vgm: bool) {
        let Some(tab) = self.docs[index].chip.as_mut() else { return };
        let song = &tab.editor.song;
        let made = if vgm { export::vgm(song).map(|(b, notes)| (b, notes.join(" "))) } else { Ok((export::wav(song, 44100), String::new())) };
        tab.said = match made {
            Ok((bytes, notes)) => match std::fs::write(path, bytes) {
                Ok(()) if notes.is_empty() => tf!("Saved {}.", path.display()),
                Ok(()) => tf!("Saved {}. {notes}", path.display()),
                Err(e) => tf!("Couldn't save {}: {e}", path.display()),
            },
            Err(why) => why,
        };
    }

    // ---------- Keys ----------

    pub(super) fn chip_keys(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        if !self.chip_front() || !matches!(self.dialog, Dialog::None) || self.pending.is_some() {
            return;
        }
        let index = self.active;
        let naming = self.docs[index].chip.as_ref().is_some_and(|t| t.naming.is_some());
        if ctx.text_edit_focused() && !naming {
            return;
        }
        let Some(tab) = self.docs[index].chip.as_deref_mut() else { return };
        let mut acts = Vec::new();
        ctx.input_mut(|i| {
            let events = std::mem::take(&mut i.events);
            let mut keep = Vec::with_capacity(events.len());
            for event in events {
                if !tab.key_event(&event, &mut acts) {
                    keep.push(event);
                }
            }
            i.events = keep;
        });
        tab.acts.extend(acts);
        ctx.request_repaint();
    }
}

impl ChipTab {
    /// One input event with the chip tracker in front; whether it was used.
    pub fn key_event(&mut self, event: &egui::Event, acts: &mut Vec<ChipAct>) -> bool {
        use egui::{Event, Key};
        if let Some((target, text)) = &mut self.naming {
            let target = *target;
            match event {
                Event::Text(t) => text.extend(t.chars().filter(|c| !c.is_control()).take(32)),
                Event::Key { key: Key::Backspace, pressed: true, .. } => {
                    text.pop();
                }
                Event::Key { key: Key::Enter, pressed: true, .. } => {
                    let text = text.clone();
                    match target {
                        Naming::Song => self.editor.set_title(&text),
                        Naming::Instrument => self.editor.set_instrument_name(&text),
                    }
                    self.naming = None;
                }
                Event::Key { key: Key::Escape, pressed: true, .. } => self.naming = None,
                Event::Key { pressed: true, .. } => {}
                _ => return false,
            }
            return true;
        }
        let view = self.instruments_view;
        let e = &mut self.editor;
        match event {
            Event::Text(t) => {
                for c in t.chars() {
                    if c == ' ' {
                        e.edit_mode = !e.edit_mode;
                    } else if view && (c == '[' || c == ']' || c == '+' || c == '-') {
                        instrument_char(e, c);
                    } else if (view || e.field == CField::Note)
                        && let Some(s) = piano_semitone(c)
                    {
                        let was = e.edit_mode;
                        e.edit_mode = was && !view;
                        let heard = e.piano(s);
                        e.edit_mode = was;
                        if let Some((note, instrument)) = heard {
                            acts.push(ChipAct::Audition(e.track, note, instrument));
                        }
                    } else if !view {
                        e.type_digit(c);
                    }
                }
                true
            }
            Event::Copy => {
                e.copy();
                true
            }
            Event::Cut => {
                e.cut();
                true
            }
            Event::Paste(_) => {
                e.paste();
                true
            }
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                let (ctrl, shift, alt) = (m.command, m.shift, m.alt);
                match key {
                    Key::ArrowUp if ctrl => e.transpose(if shift { 12 } else { 1 }),
                    Key::ArrowDown if ctrl => e.transpose(if shift { -12 } else { -1 }),
                    Key::ArrowUp if alt => e.select_instrument(-1),
                    Key::ArrowDown if alt => e.select_instrument(1),
                    Key::PageUp if alt => e.set_pattern_rows(e.rows().saturating_sub(16)),
                    Key::PageDown if alt => e.set_pattern_rows(e.rows() + 16),
                    Key::I if alt => self.instruments_view = !view,
                    Key::ArrowUp if view => table_value(e, 1),
                    Key::ArrowDown if view => table_value(e, -1),
                    Key::ArrowLeft if view => e.table_at = e.table_at.saturating_sub(1),
                    Key::ArrowRight if view => e.table_at = (e.table_at + 1).min(crate::chiptrack::TABLE_LEN - 1),
                    Key::Tab if view => {
                        let family = e.song.machine.family();
                        let shown = super::chip_screen::tables_shown(family);
                        let at = shown.iter().position(|&k| k == e.table).unwrap_or(0);
                        e.table = shown[(at + 1) % shown.len()];
                    }
                    Key::PageUp if view => e.select_instrument(-1),
                    Key::PageDown if view => e.select_instrument(1),
                    Key::Delete if view => {
                        let (k, at) = (e.table, e.table_at);
                        e.set_table_len(k, at);
                    }
                    Key::ArrowUp => e.move_rows(-1),
                    Key::ArrowDown => e.move_rows(1),
                    Key::ArrowLeft if ctrl => e.move_tracks(-1),
                    Key::ArrowRight if ctrl => e.move_tracks(1),
                    Key::Tab if !shift => e.move_tracks(1),
                    Key::Tab => e.move_tracks(-1),
                    Key::ArrowLeft => e.move_fields(-1),
                    Key::ArrowRight => e.move_fields(1),
                    Key::PageUp if ctrl => e.goto(e.position.saturating_sub(1), 0, e.track, e.field),
                    Key::PageDown if ctrl => e.goto(e.position + 1, 0, e.track, e.field),
                    Key::PageUp => e.move_rows(-16),
                    Key::PageDown => e.move_rows(16),
                    Key::Home => e.row = 0,
                    Key::End => e.row = e.rows() - 1,
                    Key::Delete => e.clear_cell(),
                    Key::Backspace => e.delete_row(),
                    Key::Insert => e.insert_row(),
                    Key::Enter if ctrl && shift => acts.push(ChipAct::PlayRow),
                    Key::Enter if ctrl => acts.push(ChipAct::PlaySong),
                    Key::Enter if shift => acts.push(ChipAct::PlayPattern),
                    Key::Escape => {
                        if self.playing.is_some() {
                            acts.push(ChipAct::Stop);
                        }
                    }
                    Key::F1 => e.change_octave(-1),
                    Key::F2 => e.change_octave(1),
                    Key::F3 => e.step_pattern_number(-1),
                    Key::F4 => e.step_pattern_number(1),
                    Key::Z if ctrl && shift => {
                        e.redo();
                    }
                    Key::Z if ctrl => {
                        e.undo();
                    }
                    Key::Y if ctrl => {
                        e.redo();
                    }
                    Key::Num1 if alt => e.key_off(),
                    Key::N if alt => e.new_pattern(),
                    Key::D if alt => e.clone_pattern(),
                    Key::A if alt => e.add_instrument(),
                    Key::R if alt => e.set_restart(e.position),
                    _ => return false,
                }
                true
            }
            _ => false,
        }
    }
}

/// The instrument editor's characters: `[` and `]` set the table's loop at the cursor, `+` and `-` the step's value.
fn instrument_char(e: &mut ChipEditor, c: char) {
    let (kind, at) = (e.table, e.table_at);
    let table = e.current_instrument().map(|i| i.table(kind).clone()).unwrap_or_default();
    match c {
        '[' => e.set_table_loop(kind, at, table.loop_end.max(at + 1)),
        ']' => e.set_table_loop(kind, table.loop_start.min(at), at + 1),
        '+' => table_value(e, 1),
        _ => table_value(e, -1),
    }
}

fn table_value(e: &mut ChipEditor, by: i16) {
    let (kind, at) = (e.table, e.table_at);
    let now = e.current_instrument().map_or(0, |i| i.table(kind).at(at, kind.default_value(e.song.machine.family())));
    e.set_table_step(kind, at, now + by);
}

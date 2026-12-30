//! The tracker as a tab: opening and making songs, its keys (only while it has the focus), saving, playing
//! through the shared output with what is edited heard at once, loading samples, and Convert. What it looks like
//! is `tracker_screen`; what editing does is `tracker::ops`.

use super::tracker_screen::{Act, PlayKind, TrackerTab};
use super::*;
use crate::i18n::{tf, tr};
use crate::tracker::convert::Convert;
use crate::tracker::doc::{Module, Slot, Target};
use crate::tracker::ops::{Editor, Field, piano_semitone};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerCmd {
    /// A new song for a machine.
    New(Target),
    /// The module in front (in the preview) opened to edit.
    EditThis,
    /// A new chip song for a machine.
    NewChip(crate::chiptrack::Machine),
}

impl TrackerCmd {
    pub fn works_without_file(self) -> bool {
        matches!(self, TrackerCmd::New(_) | TrackerCmd::NewChip(_))
    }
}

/// The Convert box: where to, and how, with what doesn't fit said first.
pub struct ConvertBox {
    pub doc: u64,
    pub target: Target,
    pub how: Convert,
    pub report: Vec<String>,
    pub stale: bool,
}

impl Limoniter {
    pub(super) fn tracker_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.tracker.is_some())
    }

    pub(super) fn tracker_command(&mut self, cmd: TrackerCmd) {
        match cmd {
            TrackerCmd::New(target) => self.open_tracker(Editor::new(Module::new(target)), None, None, None),
            TrackerCmd::NewChip(machine) => self.chip_new(machine),
            TrackerCmd::EditThis => {
                let bytes = self.front_bytes();
                let (name, path) = (self.docs[self.active].name(), self.docs[self.active].path.clone());
                match Module::open(&bytes, &name) {
                    Ok((module, said)) => {
                        let converted = said.is_some();
                        self.open_tracker(Editor::new(module), if converted { None } else { path }, Some(name), said);
                    }
                    Err(why) => self.music_note = Some(why),
                }
            }
        }
    }

    /// Opens a song in a tab of its own.
    pub(super) fn open_tracker(&mut self, editor: Editor, path: Option<PathBuf>, name: Option<String>, said: Option<String>) {
        if self.no_file() {
            self.docs.clear();
        }
        let n = self.docs.iter().filter(|d| d.tracker.is_some() && d.path.is_none()).count() + 1;
        let ext = editor.caps().extension;
        let title = match (&path, &name) {
            (None, Some(name)) => std::path::Path::new(name).file_stem().map_or_else(|| name.clone(), |s| format!("{}.{ext}", s.to_string_lossy())),
            _ => tf!("Song {n}.{ext}"),
        };
        let mut doc = Document::new(title);
        doc.text.read_only = true;
        doc.disk_stamp = path.as_deref().and_then(super::file_stamp);
        doc.path = path;
        let mut tab = TrackerTab::new(editor);
        if let Some(said) = said {
            tab.said = said;
        }
        doc.tracker = Some(Box::new(tab));
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// A module at a path opened in the tracker for a picture, with the cursor on a row.
    pub(super) fn tracker_screenshot_step(&mut self, path: &std::path::Path, row: usize) {
        let Ok(bytes) = std::fs::read(path) else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Ok((module, said)) = Module::open(&bytes, &name) {
            self.open_tracker(Editor::new(module), None, Some(name), said);
            if let Some(tab) = self.tracker_tab() {
                tab.editor.sample = 1;
                tab.editor.goto(0, row, 0, Field::Note);
            }
        }
    }

    pub(super) fn tracker_tab(&mut self) -> Option<&mut TrackerTab> {
        self.docs.get_mut(self.active).and_then(|d| d.tracker.as_deref_mut())
    }

    // ---------- Drawing ----------

    pub(super) fn tracker_view(&mut self, ui: &mut Ui, input_on: bool) {
        let index = self.active;
        let Some(mut tab) = self.docs[index].tracker.take() else { return };
        let id = self.docs[index].id;
        let blocked = !matches!(self.dialog, Dialog::None) || self.tracker_convert.is_some() || self.sample_maker.is_some();
        // What's playing: where it is now, for the meters and the edit row to follow.
        let place = self.music.as_ref().filter(|m| m.belongs_to(id) && m.sounding()).and_then(|m| m.place());
        self.tracker_midi(&mut tab, ui.ctx(), blocked);
        // The song is playing in another player (LimAmp, the preview): the markers follow that, and edits end it.
        let linked = if place.is_none() { self.link_for_doc(index, crate::play_link::Who::Tracker).filter(|p| p.module) } else { None };
        tab.following = linked.as_ref().map(|p| super::play_link_host::where_text(p.who));
        if let Some(p) = &linked {
            tab.editor.position = p.order.min(tab.editor.module.length.saturating_sub(1));
            tab.editor.row = p.row.min(tab.editor.rows().saturating_sub(1));
            tab.playing = p.sounding.then_some(PlayKind::Song);
            tab.tick_meters(p.sounding.then_some((tab.editor.position, tab.editor.row)));
            if p.sounding {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
            }
        }
        // A song of its own that was held by another view and goes on: the tab takes it up again.
        if linked.is_none() && tab.playing.is_none() && place.is_some() && self.music.as_ref().is_some_and(|m| m.belongs_to(id) && m.whole && m.who == crate::play_link::Who::Tracker) {
            tab.playing = Some(PlayKind::Song);
            tab.play_start = tab.editor.position;
            (tab.played_revision, tab.played_settings) = (tab.editor.revision, tab.editor.settings);
        }
        if linked.is_none() && tab.playing.is_some() && place.is_none() && !tab.hold {
            tab.playing = None;
        }
        if let (Some(kind), Some(place)) = (tab.playing, place.filter(|_| linked.is_none())) {
            if kind == PlayKind::Pattern && place.position != tab.play_start {
                let start = tab.play_start;
                self.tracker_replay(&mut tab, id, (start, 0));
            } else {
                tab.editor.position = place.position.min(tab.editor.module.length.saturating_sub(1));
                tab.editor.row = place.row.min(tab.editor.rows().saturating_sub(1));
            }
            // What's changed is heard at once.
            if tab.editor.revision != tab.played_revision {
                // Notes written as it plays mustn't make a break in it: only what's in the patterns is swapped.
                let swapped = tab.editor.settings == tab.played_settings && tab.editor.module.to_song().is_ok_and(|song| self.music.as_mut().is_some_and(|m| m.belongs_to(id) && m.swap_song(Arc::new(song))));
                if swapped {
                    tab.played_revision = tab.editor.revision;
                } else {
                    self.tracker_replay(&mut tab, id, (place.position, place.row));
                }
            }
            if let Some(m) = &mut self.music {
                m.set_silenced(&tab.editor.muted);
            }
        }
        if linked.is_none() {
            tab.tick_meters(if tab.playing.is_some() { place.map(|p| (p.position, p.row)) } else { None });
        }
        tab.draw(ui, input_on && !blocked);
        let acts = std::mem::take(&mut tab.acts);
        self.docs[index].tracker = Some(tab);
        for act in acts {
            self.tracker_act(index, act);
        }
        self.convert_box(ui.ctx());
        self.aaa_box(ui.ctx());
        self.program_box(ui.ctx());
    }

    fn tracker_replay(&mut self, tab: &mut TrackerTab, id: u64, at: (usize, usize)) {
        match tab.editor.module.to_song() {
            Ok(song) => {
                (tab.played_revision, tab.played_settings) = (tab.editor.revision, tab.editor.settings);
                if let Some(m) = self.music.as_mut().filter(|m| m.belongs_to(id)) {
                    m.set_song(Arc::new(song), at, &tab.editor.muted, true);
                }
            }
            Err(why) => tab.said = why,
        }
    }

    pub(super) fn tracker_play(&mut self, index: usize, kind: Option<PlayKind>, from_row: bool) {
        // The song is playing in another player: Play song, Play from the row and Stop work that one playback.
        // (Play pattern is the tab's own, and takes the speakers.)
        if matches!(kind, None | Some(PlayKind::Song))
            && let Some(p) = self.link_for_doc(index, crate::play_link::Who::Tracker).filter(|p| p.module)
        {
            let here = self.docs[index].tracker.as_ref().map(|t| (t.editor.position, t.editor.row));
            match (kind, here) {
                (None, _) => self.link_do(&p, crate::play_link::Ctl::Stop),
                (Some(_), Some((position, row))) if from_row => {
                    self.link_do(&p, crate::play_link::Ctl::SeekPlace(position, row));
                    self.link_do(&p, crate::play_link::Ctl::Resume);
                }
                (Some(_), _) if p.paused => self.link_do(&p, crate::play_link::Ctl::Resume),
                (Some(_), _) => self.link_do(&p, crate::play_link::Ctl::SeekPlace(0, 0)),
            }
            return;
        }
        // The tab's own song held by another view's Pause: Play song carries on rather than starting again.
        if kind == Some(PlayKind::Song) && !from_row {
            let id = self.docs[index].id;
            if let Some(m) = self.music.as_mut().filter(|m| m.belongs_to(id) && m.whole && m.who == crate::play_link::Who::Tracker && m.state().1) {
                m.set_paused(false);
                return;
            }
        }
        if cfg!(test) && kind.is_some() {
            return;
        }
        let id = self.docs[index].id;
        let Some(mut tab) = self.docs[index].tracker.take() else { return };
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
                match tab.editor.module.to_song() {
                    Ok(song) => {
                        self.theme_music.preview = None;
                        // What was playing lets go of the speakers before the song takes them.
                        self.music = None;
                        match super::music_host::Music::start_song(id, Arc::new(song), at, &tab.editor.muted, true) {
                            Ok(mut music) => {
                                music.whole = kind == PlayKind::Song;
                                self.music = Some(music);
                                tab.playing = Some(kind);
                                tab.play_start = tab.editor.position;
                                (tab.played_revision, tab.played_settings) = (tab.editor.revision, tab.editor.settings);
                                tab.said.clear();
                            }
                            Err(why) => tab.said = why,
                        }
                    }
                    Err(why) => tab.said = why,
                }
            }
        }
        self.docs[index].tracker = Some(tab);
    }

    /// A note heard as it's entered, when the song isn't playing.
    fn tracker_audition(&mut self, index: usize, note: u8, sample: usize) {
        // Tests never open a sound device.
        if cfg!(test) {
            return;
        }
        let id = self.docs[index].id;
        let Some(tab) = self.docs[index].tracker.as_mut() else { return };
        if tab.playing.is_some() {
            return;
        }
        let e = &tab.editor;
        let mut m = Module::new(e.module.target);
        if let Some(slot) = e.module.slot(sample).cloned() {
            m.put_slot(1, slot);
        }
        m.tempo = 125;
        m.patterns[0].steps[0] = crate::tracker::doc::Step { note, sample: 1, ..Default::default() };
        if let Some(program) = e.module.instruments.get(sample.wrapping_sub(1)).map(|i| &i.program).filter(|program| !program.is_empty()) {
            // It may play the others' samples, goes by the song's ticks, and may have something for when the key's let go.
            m.instruments.clone_from(&e.module.instruments);
            m.tempo = e.module.tempo;
            m.patterns[0].steps[0].sample = sample as u8;
            if crate::tracker::program::hears_letting_go(program) {
                let channels = m.channels();
                m.patterns[0].steps[12 * channels].note = crate::tracker::doc::KEY_OFF;
            }
        }
        let channel = e.channel;
        match m.to_song() {
            Ok(song) => {
                // What was playing lets go of the speakers before the note takes them.
                self.music = None;
                match super::music_host::Music::start_song(id, Arc::new(song), (0, 0), &[], false) {
                    Ok(music) => self.music = Some(music),
                    Err(why) => tab.said = why,
                }
            }
            Err(why) => tab.said = why,
        }
        tab.heard(channel, sample);
    }

    pub(super) fn tracker_act(&mut self, index: usize, act: Act) {
        match act {
            Act::PlaySong => self.tracker_play(index, Some(PlayKind::Song), false),
            Act::PlayPattern => self.tracker_play(index, Some(PlayKind::Pattern), false),
            Act::PlayRow => self.tracker_play(index, Some(PlayKind::Song), true),
            Act::Stop => self.tracker_play(index, None, false),
            Act::Audition(note, sample) => self.tracker_audition(index, note, sample),
            Act::Save => {
                self.tracker_save(index);
            }
            Act::SaveAs => {
                self.tracker_save_as(index);
            }
            Act::Convert => self.open_convert_box(index),
            Act::Aaa => self.open_aaa_box(index),
            Act::Program => self.open_program_box(index),
            Act::PianoRoll => self.pending_command = Some(super::Command::EditInRoll),
            Act::LoadSample => self.tracker_load_sample(index),
            Act::FromSynth => self.sample_from_synth(index),
            Act::RestoreSample => {
                if let Some(tab) = self.docs[index].tracker.as_mut() {
                    tab.restore_sample();
                }
            }
            Act::ClearSample => {
                if let Some(tab) = self.docs[index].tracker.as_mut() {
                    tab.editor.clear_sample();
                }
            }
            Act::SaveSampleWav => self.tracker_save_sample_wav(index),
            Act::LibraryDrop(n, rel) => self.tracker_library_drop(index, n, &rel),
            Act::Sound(cmd) => match cmd {
                super::sound_edit_host::SoundCmd::Library | super::sound_edit_host::SoundCmd::TrackerFromLibrary | super::sound_edit_host::SoundCmd::TrackerToLibrary | super::sound_edit_host::SoundCmd::TrackerAllToLibrary => self.library_command_at(cmd, index),
                _ => self.tracker_to_sound(index, cmd),
            },
        }
    }

    // ---------- Samples ----------

    fn tracker_load_sample(&mut self, index: usize) {
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Load a sample")).add_filter(tr("Sample files (WAV, IFF 8SVX, raw)"), &["wav", "8svx", "iff", "raw", "sam", "pcm", "bin", "smp"]).pick_file() else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // A file of bare samples goes through the Open raw sound box, 8-bit signed to begin with.
        if crate::raw_sound::is_raw_name(&name) && !std::fs::read(&path).is_ok_and(|b| b.starts_with(b"RIFF") || b.starts_with(b"FORM")) {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let doc = self.docs[index].id;
                    self.raw_box_open(bytes, name, super::raw_sound_host::Target::Tracker(doc), String::new());
                }
                Err(e) => {
                    if let Some(tab) = self.docs[index].tracker.as_mut() {
                        tab.said = tf!("The file couldn't be read ({e}).");
                    }
                }
            }
            return;
        }
        let Some(tab) = self.docs[index].tracker.as_mut() else { return };
        tab.said = match std::fs::read(&path).map_err(|e| tf!("The file couldn't be read ({e}).")).and_then(|b| crate::tracker::import::slot_from_file(&b, &name, tab.editor.module.target.is_amiga())) {
            Ok(slot) => {
                tab.editor.load_sample(slot);
                tf!("Loaded {name}.")
            }
            Err(why) => why,
        };
    }

    fn tracker_save_sample_wav(&mut self, index: usize) {
        let Some(tab) = self.docs[index].tracker.as_mut() else { return };
        let Some(slot) = tab.editor.module.slot(tab.editor.sample).cloned().filter(|s| !s.data.is_empty()) else {
            tab.said = tr("There's no sample in this slot.").to_string();
            return;
        };
        let stem = slot.name_text();
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the sample as WAV")).set_file_name(format!("{}.wav", if stem.is_empty() { "sample" } else { &stem })).add_filter("WAV", &["wav"]).save_file() else { return };
        tab.said = match std::fs::write(&path, crate::tracker::import::wav_of(&slot, 8363)) {
            Ok(()) => tf!("Saved {}.", path.display()),
            Err(e) => tf!("Couldn't save {}: {e}", path.display()),
        };
    }

    // ---------- Saving ----------

    pub(super) fn tracker_save(&mut self, index: usize) -> bool {
        match self.docs[index].path.clone() {
            Some(path) => self.tracker_write(index, &path),
            None => self.tracker_save_as(index),
        }
    }

    pub(super) fn tracker_save_as(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs[index].tracker.as_ref() else { return false };
        let ext = tab.editor.caps().extension;
        let stem = std::path::Path::new(&self.docs[index].name()).file_stem().map_or_else(|| "song".to_string(), |s| s.to_string_lossy().into_owned());
        let label = if ext == "mod" { tr("ProTracker module") } else if ext == "a8m" { tr("AAA Amiga song") } else { tr("FastTracker 2 module") };
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save song")).set_file_name(format!("{stem}.{ext}")).add_filter(label, &[ext]).save_file() else { return false };
        let path = if path.extension().is_none() { path.with_extension(ext) } else { path };
        self.tracker_write(index, &path)
    }

    #[cfg(test)]
    pub(super) fn tracker_write_for_test(&mut self, index: usize, path: &std::path::Path) -> bool {
        self.tracker_write(index, path)
    }

    fn tracker_write(&mut self, index: usize, path: &std::path::Path) -> bool {
        let Some(tab) = self.docs[index].tracker.as_mut() else { return false };
        let bytes = tab.editor.module.to_bytes();
        match std::fs::write(path, bytes) {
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

    // ---------- Convert ----------

    fn open_convert_box(&mut self, index: usize) {
        let Some(tab) = self.docs[index].tracker.as_ref() else { return };
        let from = tab.editor.module.target;
        let target = Target::CHOICES.iter().copied().find(|&t| t != from).unwrap_or(Target::Pc(8));
        self.tracker_convert = Some(Box::new(ConvertBox { doc: self.docs[index].id, target, how: Convert::default(), report: Vec::new(), stale: true }));
    }

    fn convert_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.tracker_convert.take() else { return };
        let Some(index) = self.docs.iter().position(|d| d.id == b.doc && d.tracker.is_some()) else { return };
        let from = self.docs[index].tracker.as_ref().map(|t| t.editor.module.clone());
        let Some(from) = from else { return };
        if b.stale {
            b.report = crate::tracker::convert::convert(&from, b.target, &b.how).report;
            b.stale = false;
        }
        let (mut go, mut cancel) = (false, false);
        crate::fit::Dialog::new(tr("Convert the song")).collapsible(false).resizable(true).default_width(460.0).show(ctx, |ui| {
            ui.label(tf!("From {} to:", from.target.label()));
            let before = (b.target, b.how);
            for t in Target::CHOICES {
                ui.radio_value(&mut b.target, t, t.label());
            }
            ui.separator();
            if !b.target.is_amiga() {
                ui.checkbox(&mut b.how.restore, tr("Restore each 8-bit sample to 16 bits"));
                ui.add_enabled_ui(b.how.restore, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("Upsample"));
                        for n in [1u32, 2, 4] {
                            ui.radio_value(&mut b.how.options.upsample, n, format!("{n}x"));
                        }
                    });
                    ui.checkbox(&mut b.how.options.dequantise, tr("Smooth the 8-bit steps"));
                    ui.add(egui::Slider::new(&mut b.how.options.denoise, 0.0..=1.0).text(tr("Take out hiss")));
                    ui.checkbox(&mut b.how.options.normalise, tr("Bring each sample up to full volume"));
                });
                if from.target.is_amiga() {
                    ui.add(egui::Slider::new(&mut b.how.width, 0..=100).text(tr("Stereo width (100 is the Amiga's hard left and right)")));
                }
            }
            if before != (b.target, b.how) {
                b.stale = true;
            }
            ui.separator();
            ui.label(egui::RichText::new(tr("What changes and what doesn't fit")).strong());
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                if b.report.is_empty() {
                    ui.label(tr("Everything fits."));
                }
                for line in &b.report {
                    ui.label(format!("\u{2022} {line}"));
                }
            });
            ui.label(tr("The converted song opens in a new tab; this one is left as it is."));
            ui.horizontal(|ui| {
                go = ui.button(tr("Convert")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if go {
            let made = crate::tracker::convert::convert(&from, b.target, &b.how);
            let name = self.docs[index].name();
            let stem = std::path::Path::new(&name).file_stem().map_or_else(|| "song".to_string(), |s| s.to_string_lossy().into_owned());
            self.open_tracker(Editor::new(made.module), None, Some(format!("{stem}.x")), Some(tr("Converted; it keeps the old song's name until it's saved.").to_string()));
        } else if !cancel {
            self.tracker_convert = Some(b);
        }
    }

    // ---------- Keys ----------

    pub(super) fn tracker_keys(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        if !self.tracker_front() || !matches!(self.dialog, Dialog::None) || self.tracker_convert.is_some() || self.sample_maker.is_some() || self.pending.is_some() {
            return;
        }
        let index = self.active;
        let naming = self.docs[index].tracker.as_ref().is_some_and(|t| t.naming.is_some());
        // A Tab the tracker used to go from channel to channel also moved egui's keyboard focus to some widget, which
        // would then take every key: in the frame after, that focus is let go. Any other focus (a box's field, a
        // button reached from the keyboard) is the person's own and keeps the keys.
        if let Some(tab) = self.docs[index].tracker.as_deref_mut()
            && std::mem::take(&mut tab.took_tab)
            && let Some(id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        if ctx.egui_wants_keyboard_input() && !naming {
            return;
        }
        let mut acts = Vec::new();
        let Some(tab) = self.docs[index].tracker.as_deref_mut() else { return };
        let mut took_tab = false;
        ctx.input_mut(|i| {
            let events = std::mem::take(&mut i.events);
            let mut keep = Vec::with_capacity(events.len());
            for event in events {
                if tab.key_event(&event, &mut acts) {
                    took_tab |= matches!(event, egui::Event::Key { key: egui::Key::Tab, pressed: true, .. });
                } else {
                    keep.push(event);
                }
            }
            i.events = keep;
        });
        tab.took_tab |= took_tab;
        self.docs[index].tracker.as_mut().expect("it was there").acts.extend(acts);
        // Acts from keys wait for the next frame's drawing.
        ctx.request_repaint();
    }
}

impl TrackerTab {
    /// One input event with the tracker in front; whether it was used.
    pub fn key_event(&mut self, event: &egui::Event, acts: &mut Vec<Act>) -> bool {
        use egui::{Event, Key};
        if let Some((target, text)) = &mut self.naming {
            let target = *target;
            match event {
                Event::Text(t) => text.extend(t.chars().filter(|c| !c.is_control()).take(22)),
                Event::Key { key: Key::Backspace, pressed: true, .. } => {
                    text.pop();
                }
                Event::Key { key: Key::Enter, pressed: true, .. } => {
                    let text = text.clone();
                    match target {
                        super::tracker_screen::Naming::Song => self.editor.set_title(&text),
                        super::tracker_screen::Naming::Sample => self.editor.set_sample_name(&text),
                    }
                    self.naming = None;
                }
                Event::Key { key: Key::Escape, pressed: true, .. } => self.naming = None,
                Event::Key { pressed: true, .. } => {}
                _ => return false,
            }
            return true;
        }
        let modern = self.prefs.modern;
        let mut bank = 0;
        let mut panel = false;
        let e = &mut self.editor;
        let used = match event {
            Event::Text(t) => {
                for c in t.chars() {
                    if c == ' ' {
                        e.edit_mode = !e.edit_mode;
                    } else if e.field == Field::Note {
                        if let Some(s) = piano_semitone(c)
                            && let Some((note, sample)) = e.piano(s)
                        {
                            acts.push(Act::Audition(note, sample));
                        }
                    } else {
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
                // A block grows with the cursor when Shift is held.
                let extend = |e: &mut Editor| {
                    if shift && e.anchor.is_none() {
                        e.mark();
                    } else if !shift {
                        e.unmark();
                    }
                };
                match key {
                    Key::ArrowUp if ctrl => e.transpose(if shift { 12 } else { 1 }),
                    Key::ArrowDown if ctrl => e.transpose(if shift { -12 } else { -1 }),
                    Key::ArrowUp if alt => e.select_sample(-1),
                    Key::ArrowDown if alt => e.select_sample(1),
                    Key::ArrowUp => {
                        extend(e);
                        e.move_rows(-1);
                    }
                    Key::ArrowDown => {
                        extend(e);
                        e.move_rows(1);
                    }
                    Key::ArrowLeft if ctrl => e.move_channels(-1),
                    Key::ArrowRight if ctrl => e.move_channels(1),
                    Key::Tab if modern && !shift => e.channel = (e.channel + 1).min(e.module.channels() - 1),
                    Key::Tab if modern => e.channel = e.channel.saturating_sub(1),
                    Key::Tab if !shift => e.move_channels(1),
                    Key::Tab => e.move_channels(-1),
                    Key::ArrowLeft => {
                        extend(e);
                        e.move_fields(-1);
                    }
                    Key::ArrowRight => {
                        extend(e);
                        e.move_fields(1);
                    }
                    Key::PageUp if alt && modern => bank = -1,
                    Key::PageDown if alt && modern => bank = 1,
                    Key::PageUp if ctrl => e.goto(e.position.saturating_sub(1), 0, e.channel, e.field),
                    Key::PageDown if ctrl => e.goto(e.position + 1, 0, e.channel, e.field),
                    Key::PageUp => e.move_rows(-16),
                    Key::PageDown => e.move_rows(16),
                    Key::Home => e.row = 0,
                    Key::End => e.row = e.rows() - 1,
                    Key::Delete => {
                        if e.anchor.is_some() {
                            e.clear_block();
                            e.unmark();
                        } else {
                            e.clear_step();
                        }
                    }
                    Key::Backspace => e.delete_row(),
                    Key::Insert => e.insert_row(),
                    Key::Enter if ctrl && shift => acts.push(Act::PlayRow),
                    Key::Enter if ctrl => acts.push(Act::PlaySong),
                    Key::Enter if shift => acts.push(Act::PlayPattern),
                    Key::Escape => {
                        if self.playing.is_some() {
                            acts.push(Act::Stop);
                        } else {
                            e.unmark();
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
                    // The new look's: Tab goes from channel to channel across banks and stops at the ends; Alt+Page Up and
                    // Alt+Page Down turn the bank; Ctrl+B (VS Code's sidebar key) opens and shuts the sample panel.
                    Key::B if ctrl && modern && !shift && !alt => panel = true,
                    _ => return false,
                }
                true
            }
            _ => false,
        };
        if bank != 0 {
            self.bank_step(bank);
        }
        if panel {
            self.toggle_panel();
        }
        used
    }

    /// The selected 8-bit sample made 16-bit, with the same restoring Convert gives.
    pub fn restore_sample(&mut self) {
        let e = &mut self.editor;
        if e.module.target.is_amiga() {
            self.said = tr("An Amiga module holds 8-bit samples; convert the song to a PC one to restore them to 16 bits.").to_string();
            return;
        }
        // At its own rate, as Convert does, so the song's slides stay as they were.
        let options = crate::sample_restore::Options { upsample: 1, ..crate::sample_restore::Options::default() };
        let mut said = tr("This sample is already 16-bit.").to_string();
        e.change_sample(|m, n| {
            let Some(s) = m.slot_mut(n).filter(|s| !s.wide && !s.data.is_empty()) else { return };
            let bytes: Vec<i8> = s.data.iter().map(|&v| (v >> 8) as i8).collect();
            let looped = s.loops(false).then_some((s.loop_start, s.loop_len));
            let r = crate::sample_restore::restore(&bytes, looped, &options);
            crate::tracker::convert::apply_restored(s, r);
            said = tr("The sample is restored to 16 bits.").to_string();
        });
        self.said = said;
    }
}

#[allow(dead_code)]
fn _unused(_: Slot) {}

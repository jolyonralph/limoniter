//! The box for what's been recorded from the synthesizer: where it starts and ends, whether it goes round, what it's
//! called and which note it is; and then the sample library, the sound editor, a song, or a WAV file.

use super::instrument_library_host::{Origin, SaveBox, Then};
use super::sound_edit_screen::SoundTab;
use super::*;
use crate::audio_out::{Channels, Settings};
use crate::i18n::{tf, tr};
use crate::instrument_library::{InsLoop, Instrument, Source};
use crate::instrument_slots::{self as slots, Fit};
use crate::sound_edit::{self as se, LoopKind, Wave};
use crate::sound_pitch::midi_name;
use crate::sound_play::{Playback, Player};
use crate::synth::looper;
use crate::synth::recorder::Take;
use egui::{DragValue, RichText, Sense, pos2, vec2};

/// What "as loud as it goes" makes the loudest of it: a tenth of a decibel under the most there can be.
const LOUDEST: f32 = 0.9886;
/// A loop's looked for in this much of a held note, in seconds.
const SEARCHED: usize = 8;
/// The least of a sound there can be between the handles, in samples.
const LEAST: usize = 64;
/// How many times a held note's loop is gone round when it's heard from here.
const TURNS: usize = 6;

/// A loop in what's between the handles, in samples from the first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub start: usize,
    pub end: usize,
    blend: usize,
    /// How unlike the join's two sides are, if it was looked for (`looper::Found`).
    pub cost: Option<f64>,
}

/// What's between the handles, finished.
#[derive(Clone, Debug)]
pub struct Finished {
    pub wave: Wave,
    pub round: Option<Round>,
}

pub struct TakeBox {
    /// The synthesizer's tab it came from.
    pub doc: u64,
    take: Take,
    /// The drums against the keys.
    drums_level: f32,
    wave: Wave,
    pub drums: bool,
    pub stereo: bool,
    pub normalise: bool,
    pub looped: bool,
    pub start: usize,
    pub end: usize,
    pub name: String,
    pub note: Option<u8>,
    /// The person has said which note it is, so it isn't worked out again.
    note_chosen: bool,
    /// The loop, and the handles it was found for.
    round: Option<((usize, usize, bool), Option<Round>)>,
    /// Which handle's being dragged: the end is true.
    dragging: Option<bool>,
    /// The picture's columns, and how many there are.
    picture: Vec<(f32, f32)>,
    playing: Option<Playback>,
    pub said: String,
}

impl TakeBox {
    pub fn new(doc: u64, mut take: Take, drums_level: f32, name: String) -> TakeBox {
        let said = take.said.take().unwrap_or_default();
        let drums = take.has_drums();
        let mut b = TakeBox { doc, take, drums_level, wave: Wave::new(1.0, 1, 0), drums, stereo: true, normalise: true, looped: false, start: 0, end: 0, name, note: None, note_chosen: false, round: None, dragging: None, picture: Vec::new(), playing: None, said };
        b.mix();
        b
    }

    /// Puts the keys and the drums together again, with the handles at the first and last of what's heard.
    fn mix(&mut self) {
        let chans = self.take.mix(if self.drums { self.drums_level } else { 0.0 });
        let heard = |i: &usize| chans.iter().any(|c| c[*i].abs() > 1e-4);
        let n = self.take.frames();
        (self.start, self.end) = ((0..n).find(heard).unwrap_or(0), (0..n).rev().find(heard).map_or(n, |i| i + 1));
        // The note's own first sample, which may be nothing yet.
        if self.start < self.take.rate as usize / 100 {
            self.start = 0;
        }
        self.wave = Wave { rate: self.take.rate.into(), chans: chans.into() };
        self.picture.clear();
        self.changed();
    }

    /// The handles or what's mixed have changed.
    fn changed(&mut self) {
        let n = self.wave.len();
        self.end = self.end.clamp(LEAST.min(n), n);
        self.start = self.start.min(self.end.saturating_sub(LEAST));
        if !self.note_chosen {
            self.note = self.take.key_in(self.start, self.end);
        }
        self.playing = None;
    }

    pub fn move_handles(&mut self, start: usize, end: usize) {
        (self.start, self.end) = (start, end);
        self.changed();
    }

    /// The one key that's held through it, if that's all it is.
    fn held(&self) -> Option<(u8, usize)> {
        self.take.one_held(self.start, self.end).filter(|_| !(self.drums && self.take.has_drums()))
    }

    /// Where it goes round: for one held note, where that's least heard; for anything else, the whole of it.
    pub fn find_round(&mut self) -> Option<Round> {
        if !self.looped {
            return None;
        }
        let key = (self.start, self.end, self.drums);
        if let Some((_, round)) = self.round.as_ref().filter(|(k, _)| *k == key) {
            return *round;
        }
        let round = match self.held() {
            None => Some(Round { start: 0, end: self.end - self.start, blend: 0, cost: None }),
            Some((midi, off)) => {
                let rate = self.wave.rate;
                let sound = self.wave.mixed(self.start, off.min(self.start + SEARCHED * rate as usize));
                let least = (rate / 24.0) as usize;
                let from = ((looper::settled(&sound, rate) * rate) as usize).min(sound.len().saturating_sub(least * 2));
                let hertz = 440.0 * ((f64::from(midi) - 69.0) / 12.0).exp2();
                looper::find(&sound, rate, hertz, from, least).map(|f| Round { start: f.end - (f.length.round() as usize).min(f.end), end: f.end, blend: f.blend, cost: Some(f.cost) })
            }
        };
        self.round = Some((key, round));
        round
    }

    /// What's between the handles, as it's to be kept.
    pub fn finished(&mut self, stereo: bool) -> Finished {
        let round = self.find_round();
        let end = round.map_or(self.end, |r| self.start + r.end);
        let mut chans = if stereo { self.wave.slice(self.start, end) } else { vec![self.wave.mixed(self.start, end)] };
        for chan in &mut chans {
            if let Some(r) = round {
                looper::join(chan, r.start, r.end, r.blend);
            } else {
                // Cut into where there's sound, an end would click.
                let n = chan.len();
                let fade = ((self.wave.rate * 0.004) as usize).min(n / 2);
                if self.start > 0 {
                    (0..fade).for_each(|i| chan[i] *= i as f32 / fade as f32);
                }
                if chan.last().is_some_and(|s| s.abs() > 1e-4) {
                    (0..fade).for_each(|i| chan[n - 1 - i] *= i as f32 / fade as f32);
                }
            }
        }
        let mut wave = Wave { rate: self.wave.rate, chans };
        let peak = wave.chans.iter().flatten().fold(0.0f32, |m, s| m.max(s.abs()));
        // It's the sound as it was made, which can be louder than a file can hold.
        if peak > 1e-6 && (self.normalise || peak > 1.0) {
            let gain = LOUDEST / peak;
            wave.chans.iter_mut().flatten().for_each(|s| *s *= gain);
        }
        Finished { wave, round }
    }

    /// As the sample library has it: one channel of 16 bits.
    pub fn instrument(&mut self) -> Instrument {
        let Finished { wave, round } = self.finished(false);
        Instrument {
            name: self.name.trim().to_string(),
            comment: tr("Played on Limoniter's synthesizer").to_string(),
            rate: wave.rate.round() as u32,
            bits: 16,
            data: wave.chans[0].iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect(),
            note: self.note.map(f64::from),
            looped: round.map(|r| InsLoop { pingpong: false, start: r.start, end: r.end }),
            source: Source { added: Source::today(), ..Source::default() },
        }
    }

    /// For a file: one channel as the library writes it, with its note and loop, and two in 24 bits.
    pub fn wav(&mut self) -> Result<Vec<u8>, String> {
        if !self.stereo {
            return Ok(self.instrument().to_wav());
        }
        let wave = self.finished(true).wave;
        se::encode(&wave, 0, wave.len(), &Settings { rate: wave.rate, bits: 24, channels: Channels::Stereo, ..Settings::default() }).map(|e| e.bytes)
    }

    fn is_playing(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| !p.ended())
    }

    fn hear(&mut self, aloud: bool) {
        if self.is_playing() {
            self.playing = None;
            return;
        }
        let Finished { mut wave, round } = self.finished(self.stereo);
        let whole = round.is_some_and(|r| r.start == 0);
        if let Some(r) = round.filter(|_| !whole) {
            for chan in &mut wave.chans {
                let turn = chan[r.start..r.end].to_vec();
                (0..TURNS).for_each(|_| chan.extend(&turn));
            }
        }
        let player = Player::new(&wave, 0, wave.len(), whole);
        // Tests never open a sound device, and pictures make no sound.
        match if aloud { Playback::start(player) } else { Ok(Playback::silent(player)) } {
            Ok(playing) => self.playing = Some(playing),
            Err(why) => self.said = why,
        }
    }

    fn seconds(&self, at: usize) -> f64 {
        at as f64 / self.wave.rate
    }

    /// The wave, with a handle at each end of what's kept.
    fn picture(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::click_and_drag());
        let n = self.wave.len();
        let columns = (rect.width() as usize).max(1);
        if n == 0 {
            return;
        }
        if self.picture.len() != columns {
            self.picture = (0..columns)
                .map(|x| {
                    let (a, b) = (x * n / columns, ((x + 1) * n / columns).max(x * n / columns + 1).min(n));
                    self.wave.chans.iter().flat_map(|c| &c[a..b]).fold((0.0f32, 0.0f32), |(low, high), s| (low.min(*s), high.max(*s)))
                })
                .collect();
        }
        let place = |at: usize| rect.left() + at as f32 / n as f32 * rect.width();
        if let Some(at) = response.interact_pointer_pos() {
            let sample = (((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0) * n as f32) as usize;
            let end = *self.dragging.get_or_insert_with(|| (at.x - place(self.end)).abs() < (at.x - place(self.start)).abs());
            let (start, stop) = if end { (self.start, sample.max(self.start + LEAST)) } else { (sample.min(self.end.saturating_sub(LEAST)), self.end) };
            if (start, stop) != (self.start, self.end) {
                self.move_handles(start, stop);
            }
        } else {
            self.dragging = None;
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, theme::field());
        let loudest = self.picture.iter().fold(0.05f32, |m, (low, high)| m.max(-low).max(*high));
        let (from, to) = (place(self.start), place(self.end));
        let middle = rect.center().y;
        let tall = rect.height() * 0.46 / loudest;
        for (x, (low, high)) in self.picture.iter().enumerate() {
            let x = rect.left() + x as f32 + 0.5;
            let colour = if (from..=to).contains(&x) { theme::accent() } else { theme::text_faint() };
            painter.line_segment([pos2(x, middle - high * tall - 0.5), pos2(x, middle - low * tall + 0.5)], (1.0, colour));
        }
        for (x, inward) in [(from, 1.0), (to, -1.0)] {
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], (2.0, theme::strong_text()));
            let x = x + if inward > 0.0 { 0.0 } else { -8.0 };
            painter.rect_filled(egui::Rect::from_min_size(pos2(x, rect.top()), vec2(8.0, 14.0)), 2.0, theme::strong_text());
        }
        if let Some(playing) = self.playing.as_ref().filter(|p| !p.ended()) {
            let mut at = playing.position();
            if let Some((_, Some(r))) = self.round.as_ref().filter(|_| self.looped)
                && at >= r.end
            {
                at = r.start + (at - r.start) % (r.end - r.start).max(1);
            }
            let x = place((self.start + at).min(self.end));
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], (1.0, theme::problem_mark()));
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }

    /// The same two places as numbers, for those who want them exact.
    fn places(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (mut start, mut end) = (self.seconds(self.start), self.seconds(self.end));
            let all = self.seconds(self.wave.len());
            ui.label(tr("Starts at"));
            let moved = seconds_box(ui, &mut start, all).changed();
            ui.label(tr("ends at"));
            if seconds_box(ui, &mut end, all).changed() || moved {
                self.move_handles((start * self.wave.rate).round() as usize, (end * self.wave.rate).round() as usize);
            }
            ui.label(RichText::new(tf!("{} s", format!("{:.2}", self.seconds(self.end - self.start)))).color(theme::text_dim()));
        });
    }

    fn choices(&mut self, ui: &mut Ui) {
        ui.label(tr("Name"));
        ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(280.0));
        ui.end_row();
        ui.label(tr("Note"));
        ui.horizontal(|ui| {
            let mut has = self.note.is_some();
            if ui.checkbox(&mut has, tr("it has a note")).on_hover_text(tr("The key that plays it as it was played: the first of them, if there were several")).changed() {
                (self.note_chosen, self.note) = (true, has.then(|| self.take.key_in(self.start, self.end).unwrap_or(60)));
            }
            if let Some(note) = &mut self.note {
                let number = DragValue::new(note).range(0..=127).speed(0.15).custom_formatter(|n, _| midi_name(n as i32)).custom_parser(|t| (0..128).find(|n| midi_name(*n).eq_ignore_ascii_case(t.trim())).map(f64::from));
                self.note_chosen |= ui.add(number).changed();
            }
        });
        ui.end_row();
        if self.take.has_drums() && self.take.has_keys() {
            ui.label("");
            if ui.checkbox(&mut self.drums, tr("With the pads' drums")).changed() {
                self.mix();
            }
            ui.end_row();
        }
        ui.label("");
        let mut changed = ui.checkbox(&mut self.normalise, tr("As loud as it goes")).changed();
        ui.end_row();
        ui.label("");
        changed |= ui.checkbox(&mut self.stereo, tr("In stereo")).on_hover_text(tr("For the sound editor and for a WAV file. The sample library and songs hold one channel")).changed();
        ui.end_row();
        ui.label("");
        let held = self.held().is_some();
        let tip = if held { tr("It's one held note, so a place is found where going round isn't heard") } else { tr("It goes round from the one handle to the other, exactly") };
        changed |= ui.checkbox(&mut self.looped, tr("Loop it")).on_hover_text(tip).changed();
        if changed {
            self.playing = None;
        }
        ui.end_row();
    }

    /// Whether what goes round is hardly anything beside what came before it.
    fn is_gone(&self, r: Round) -> bool {
        let loudest = |from: usize, to: usize| self.wave.mixed(from, to).iter().fold(0.0f32, |m, s| m.max(s.abs()));
        loudest(self.start + r.start, self.start + r.end) < 0.1 * loudest(self.start, self.start + r.end)
    }

    /// What there is to say about the loop, and whether it's bad news.
    fn loop_words(&mut self) -> Option<(String, bool)> {
        if !self.looped || self.dragging.is_some() {
            return None;
        }
        Some(match self.find_round() {
            None => (tr("No loop could be found: the note's too short.").to_string(), true),
            Some(Round { cost: None, .. }) => (tr("It goes round from the one handle to the other.").to_string(), false),
            Some(r) if r.cost.is_some() && self.is_gone(r) => (tr("The note has nearly died away by the place where it loops, so what goes round is very quiet.").to_string(), true),
            Some(Round { cost: Some(cost), .. }) if cost <= looper::GOOD => (tr("It loops well, and ends where the loop does.").to_string(), false),
            Some(Round { cost: Some(cost), .. }) if cost <= looper::FAIR => (tr("It loops with a blended join, which may be heard as a slight change.").to_string(), false),
            Some(_) => (tr("No good loop was found: the best there is may wobble. A longer note may do better.").to_string(), true),
        })
    }
}

/// What's been asked for in the box.
enum Ask {
    Hear,
    Library,
    Editor,
    Song(u64),
    File,
}

impl Limoniter {
    /// What's been recorded in the synthesizer's tab, put in the box.
    pub(super) fn take_recorded(&mut self, index: usize) {
        // One at a time: the last isn't to be lost to this.
        if let Some(b) = &mut self.take_box {
            b.said = tr("There's another recording, which comes when this box is closed.").to_string();
            return;
        }
        let id = self.docs[index].id;
        let Some(tab) = self.docs[index].synth.as_deref_mut() else { return };
        let Some(take) = tab.playing.recorder.taken() else { return };
        tab.takes += 1;
        let (level, name) = (tab.drums_to_keys(), tf!("{}, take {}", tab.name(), tab.takes));
        self.take_box = Some(Box::new(TakeBox::new(id, take, level, name)));
    }

    pub(super) fn take_window(&mut self, ctx: &egui::Context) {
        // The library's own boxes come over it, and it's there again after them.
        if self.inslib_save.is_some() || self.inslib_setup.is_some() {
            if let Some(b) = &mut self.take_box {
                b.playing = None;
            }
            return;
        }
        let Some(mut b) = self.take_box.take() else { return };
        let songs: Vec<(u64, String)> = self.docs.iter().rev().filter(|d| d.tracker.is_some()).map(|d| (d.id, d.name())).collect();
        let (mut open, mut ask) = (true, None);
        crate::fit::Dialog::new(tr("Keep what was played")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).default_width(560.0).show(ctx, |ui| {
            ui.set_max_width(560.0);
            b.picture(ui);
            b.places(ui);
            ui.separator();
            egui::Grid::new("take-box").num_columns(2).spacing([14.0, 7.0]).show(ui, |ui| b.choices(ui));
            if let Some((words, wrong)) = b.loop_words() {
                ui.label(if wrong { RichText::new(format!("\u{26A0} {words}")).color(theme::accent()) } else { RichText::new(words).color(theme::text_dim()) });
            }
            if !b.said.is_empty() {
                ui.label(RichText::new(&b.said).color(theme::accent()));
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button(if b.is_playing() { tr("Stop") } else { tr("Hear it") }).clicked() {
                    ask = Some(Ask::Hear);
                }
                let named = !b.name.trim().is_empty();
                let main = egui::Button::new(RichText::new(tr("Save to the sample library\u{2026}")).strong()).fill(theme::selected());
                if ui.add_enabled(named, main).clicked() {
                    ask = Some(Ask::Library);
                }
                if ui.button(tr("Open in the sound editor")).clicked() {
                    ask = Some(Ask::Editor);
                }
                match songs.as_slice() {
                    [] => {}
                    [(id, name)] => {
                        if ui.button(tr("Put in the song")).on_hover_text(name).clicked() {
                            ask = Some(Ask::Song(*id));
                        }
                    }
                    _ => {
                        crate::fit::menu_button(ui, tr("Put in a song"), |ui| {
                            for (id, name) in &songs {
                                if ui.button(name).clicked() {
                                    ask = Some(Ask::Song(*id));
                                    ui.close();
                                }
                            }
                        });
                    }
                }
                if ui.button(tr("Save as WAV\u{2026}")).clicked() {
                    ask = Some(Ask::File);
                }
            });
        });
        if b.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        let done = match ask {
            Some(Ask::Hear) => {
                b.hear(!cfg!(test) && self.screenshot.is_none());
                false
            }
            Some(Ask::Library) => {
                self.take_box = Some(b);
                self.take_to_library();
                return;
            }
            Some(Ask::Editor) => {
                self.take_to_editor(&mut b);
                true
            }
            Some(Ask::Song(id)) => match self.take_to_song(&mut b, id) {
                Ok(said) => {
                    self.take_told(b.doc, said);
                    true
                }
                Err(why) => {
                    b.said = why;
                    false
                }
            },
            Some(Ask::File) => self.take_to_file(&mut b),
            None => false,
        };
        if open && !done {
            self.take_box = Some(b);
        }
    }

    /// Said in the synthesizer's tab it came from.
    pub(super) fn take_told(&mut self, doc: u64, what: String) {
        if let Some(tab) = self.docs.iter_mut().find(|d| d.id == doc).and_then(|d| d.synth.as_deref_mut()) {
            tab.said = Some((what, false));
        }
    }

    /// The library's own box, with its folders, over this one; and before that, if the library has no place yet, the one
    /// that asks for it.
    pub(super) fn take_to_library(&mut self) {
        if self.take_box.is_none() {
            return;
        }
        if !self.library_ready() {
            self.ask_library_setup(Then::SaveTake);
            return;
        }
        let library = self.library();
        let Some(b) = &mut self.take_box else { return };
        b.playing = None;
        let instrument = b.instrument();
        self.inslib_save = Some(Box::new(SaveBox::new(library, Origin::Take(b.doc), instrument)));
    }

    fn take_to_editor(&mut self, b: &mut TakeBox) {
        let Finished { wave, round } = b.finished(b.stereo);
        let settings = Settings { rate: wave.rate, bits: 24, channels: if b.stereo { Channels::Stereo } else { Channels::Mono }, ..Settings::default() };
        let mut tab = SoundTab::new(wave, settings, tr("The synthesizer").to_string());
        if let Some(r) = round {
            (tab.sound.meta.kind, tab.sound.meta.loop_start, tab.sound.meta.loop_end) = (LoopKind::Forward, r.start, r.end);
        }
        tab.sound.mark_dirty();
        b.playing = None;
        self.music = None;
        self.open_sound_tab(tab, format!("{}.wav", file_stem(&b.name)), None);
    }

    /// Into the song's first empty instrument, or the one that's chosen. What was lost is said.
    pub(super) fn take_to_song(&mut self, b: &mut TakeBox, id: u64) -> Result<String, String> {
        let Some(tab) = self.docs.iter_mut().find(|d| d.id == id).and_then(|d| d.tracker.as_deref_mut()) else { return Err(tr("The song has been closed.").to_string()) };
        let instrument = b.instrument();
        let placed = slots::to_slot(&instrument, tab.editor.module.target.is_amiga(), Fit::default());
        tab.editor.sample = sample_maker_host::first_empty(tab);
        tab.editor.change_sample(|m, n| {
            m.put_slot(n, placed.slot);
            m.set_slot_name(n, &instrument.name);
        });
        let mut said = tf!("{} is instrument {}.", instrument.name, format!("{:02}", tab.editor.sample));
        for line in placed.report {
            said = format!("{said} {line}");
        }
        tab.said.clone_from(&said);
        Ok(said)
    }

    /// False if it was thought better of, or couldn't be.
    fn take_to_file(&mut self, b: &mut TakeBox) -> bool {
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save as WAV")).set_file_name(format!("{}.wav", file_stem(&b.name))).add_filter("WAV", &["wav"]).save_file() else { return false };
        let path = if path.extension().is_none() { path.with_extension("wav") } else { path };
        match b.wav().and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| tf!("Couldn't save {}: {}", path.display(), e))) {
            Ok(()) => {
                self.take_told(b.doc, tf!("Saved {}.", path.display()));
                true
            }
            Err(why) => {
                b.said = why;
                false
            }
        }
    }

    /// For a picture: "waiting", "recording" or "ending" for the tab's button, and otherwise the box, with "riff" or
    /// "note" in it and "loop" if that's on.
    pub(super) fn take_screenshot_step(&mut self, value: &str) {
        if !self.synth_front() {
            self.open_synth(crate::synth::SynthTab::default());
        }
        let Some(tab) = self.synth_tab() else { return };
        tab.record_for_picture(value);
        self.take_recorded(self.active);
        if let Some(b) = &mut self.take_box {
            b.looped = value.contains("loop");
        }
    }
}

fn seconds_box(ui: &mut Ui, value: &mut f64, all: f64) -> egui::Response {
    ui.add(DragValue::new(value).range(0.0..=all).speed(0.002).fixed_decimals(3).suffix(" s"))
}

/// A name with nothing in it that a file can't have.
fn file_stem(name: &str) -> String {
    crate::synth::library::file_name(name.trim()).trim_end_matches(".limfm").to_string()
}

#[cfg(test)]
#[path = "synth_record_host_tests.rs"]
mod tests;

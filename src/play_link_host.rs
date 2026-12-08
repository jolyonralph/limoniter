//! One file playing in several places is one playback, shown and controlled from each (see `play_link`). Each frame
//! this asks the players what whole files they are playing (LimAmp, the preview or the tracker's music, the sound
//! editors), so that a view of the same file in another place can follow it: its slider, its marker or its play line.
//! Controls pressed in such a view are done by the player that has the file. The players stay as they are.

use super::limamp_host::Transport;
use super::*;
use crate::i18n::{tf, tr};
use crate::play_link::{Ctl, FileId, Playing, Who, pick};
use crate::theme_audio::{LIMAMP_LANE, lock};

/// What the players were playing at the last look, and what LimAmp follows.
#[derive(Default)]
pub(super) struct Links {
    /// Every whole file being played (or held) in any player.
    pub all: Vec<Playing>,
    /// The file LimAmp's track is, as it was when the track began.
    limamp_file: Option<(String, Option<FileId>)>,
    /// What LimAmp shows, when its track is playing in another player.
    pub limamp_follow: Option<Playing>,
    /// For a picture: a file made out to be playing in LimAmp (a picture has no speakers to play it through).
    demo: Option<Playing>,
}

/// "Playing in LimAmp", for the line that says where the sound is made.
pub(super) fn where_text(who: Who) -> String {
    match who {
        Who::LimAmp => tr("Playing in LimAmp"),
        Who::Preview => tr("Playing in the preview"),
        Who::Tracker => tr("Playing in the tracker"),
        Who::SoundEditor => tr("Playing in the sound editor"),
    }
    .to_string()
}

impl Links {
    /// LimAmp has started a track again: its file is looked at afresh.
    pub fn reset_limamp_file(&mut self) {
        self.limamp_file = None;
    }
}

impl Limoniter {
    /// A picture of a file playing in LimAmp (LIMONITER_SHOT_STEPS, `link-demo:` and `seconds/order/row`, then `/edit` to
    /// change the sound in front first, and `;path` to give a song with no file the path of one): the document in front is
    /// taken as that file, and the views follow it.
    pub(super) fn link_demo_step(&mut self, value: &str) {
        let (numbers, path) = value.split_once(';').map_or((value, None), |(n, p)| (n, Some(std::path::PathBuf::from(p))));
        let mut parts = numbers.split('/');
        let seconds: f64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let order: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let row: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let edit = parts.next() == Some("edit");
        if let Some(path) = path.filter(|_| self.docs[self.active].path.is_none()) {
            self.docs[self.active].disk_stamp = file_stamp(&path);
            self.docs[self.active].path = Some(path);
        }
        if let Some(file) = self.doc_file_id(self.active) {
            self.play_link.demo = Some(Playing { file, who: Who::LimAmp, doc: None, seconds, order, row, module: self.docs[self.active].tracker.is_some(), song: None, length: Some(180.0), paused: false, sounding: true });
        }
        if edit && let Some(tab) = self.docs[self.active].sound.as_mut() {
            tab.run(super::sound_edit_host::SoundCmd::Reverse, &mut None);
        }
    }

    /// The file a document is, if it can be linked: saved, and unchanged on disk.
    pub(super) fn doc_file_id(&self, index: usize) -> Option<FileId> {
        let doc = self.docs.get(index)?;
        FileId::of_document(doc.path.as_deref(), doc.disk_stamp, doc.is_modified())
    }

    /// Each frame, after LimAmp's own tick.
    pub(super) fn play_link_tick(&mut self) {
        let mut all = Vec::new();
        self.link_limamp(&mut all);
        self.link_music(&mut all);
        self.link_sound_editors(&mut all);
        all.extend(self.play_link.demo.clone());
        let mine = all.iter().find(|p| p.who == Who::LimAmp);
        let mut follow = mine.and_then(|l| pick(&all, &l.file, Who::LimAmp, None)).cloned();
        // What LimAmp followed and that was then held (by LimAmp's own Pause): it is followed still, so that Play carries
        // that on, and the time doesn't jump back to LimAmp's own.
        if follow.is_none()
            && let (Some(before), Some(mine)) = (&self.play_link.limamp_follow, mine)
            && mine.paused
        {
            follow = all.iter().find(|p| p.who == before.who && p.doc == before.doc && p.file == mine.file && p.paused).cloned();
        }
        self.play_link.limamp_follow = follow;
        self.play_link.all = all;
    }

    fn link_limamp(&mut self, all: &mut Vec<Playing>) {
        if self.limamp.state == Transport::Stopped {
            self.play_link.limamp_file = None;
            return;
        }
        let (now, place) = {
            let mixer = lock(&self.theme_music.engine.mixer);
            (mixer.now_playing(), mixer.places().remove(LIMAMP_LANE))
        };
        let Some(now) = now.filter(|n| !n.about.file.is_empty()) else { return };
        if self.play_link.limamp_file.as_ref().is_none_or(|(f, _)| *f != now.about.file) {
            self.play_link.limamp_file = Some((now.about.file.clone(), FileId::now(std::path::Path::new(&now.about.file))));
        }
        let Some(file) = self.play_link.limamp_file.as_ref().and_then(|(_, id)| id.clone()) else { return };
        let module = crate::theme_music::is_module(std::path::Path::new(&now.about.file));
        let place = place.filter(|p| p.file == now.about.file);
        let state = self.limamp.state;
        all.push(Playing { file, who: Who::LimAmp, doc: None, seconds: now.heard, order: place.as_ref().map_or(0, |p| p.order), row: place.as_ref().map_or(0, |p| p.row), module, song: now.about.song, length: now.about.seconds, paused: state == Transport::Paused, sounding: state == Transport::Playing });
    }

    fn link_music(&self, all: &mut Vec<Playing>) {
        let Some(m) = &self.music else { return };
        let (seconds, paused, ended, place) = m.state();
        if !m.whole || ended {
            return;
        }
        let file = match m.who {
            Who::Tracker => self.docs.iter().position(|d| d.id == m.doc).and_then(|i| self.doc_file_id(i)),
            _ => m.file.clone(),
        };
        let Some(file) = file else { return };
        let doc = (m.doc != music_host::PREVIEW).then_some(m.doc);
        all.push(Playing { file, who: m.who, doc, seconds, order: place.map_or(0, |p| p.position), row: place.map_or(0, |p| p.row), module: place.is_some(), song: m.chip_song(), length: m.length(), paused, sounding: !paused });
    }

    fn link_sound_editors(&self, all: &mut Vec<Playing>) {
        for (i, doc) in self.docs.iter().enumerate() {
            let Some(tab) = doc.sound.as_ref() else { continue };
            let Some(play) = tab.playing.as_ref().filter(|p| !p.ended() && tab.play_whole && tab.play_revision == tab.sound.revision) else { continue };
            let Some(file) = self.doc_file_id(i) else { continue };
            let wave = &tab.sound.wave;
            all.push(Playing { file, who: Who::SoundEditor, doc: Some(doc.id), seconds: play.position() as f64 / wave.rate.max(1.0), order: 0, row: 0, module: false, song: None, length: Some(wave.seconds()), paused: play.paused(), sounding: !play.paused() });
        }
    }

    /// The playback in another player that the view of document `index` (whose own player is `own`) follows.
    pub(super) fn link_for_doc(&self, index: usize, own: Who) -> Option<Playing> {
        if self.play_link.all.is_empty() {
            return None;
        }
        let id = self.doc_file_id(index)?;
        pick(&self.play_link.all, &id, own, Some(self.docs[index].id)).cloned()
    }

    /// What the sound editor at `index` shows of a playback elsewhere.
    pub(super) fn sound_follow(&self, index: usize) -> Option<super::sound_edit_screen::Follow> {
        let p = self.link_for_doc(index, Who::SoundEditor)?;
        let rate = self.docs[index].sound.as_ref()?.sound.wave.rate;
        Some(super::sound_edit_screen::Follow { frame: (p.seconds * rate).max(0.0) as usize, sounding: p.sounding, says: where_text(p.who) })
    }

    /// Does what a view asked of a playback, in the player that has it.
    pub(super) fn link_do(&mut self, p: &Playing, ctl: Ctl) {
        let resumed = |paused: bool| match ctl {
            Ctl::Resume => Some(false),
            Ctl::Toggle => Some(!paused),
            _ => None,
        };
        match p.who {
            Who::LimAmp => match ctl {
                Ctl::Stop => self.limamp_stop_now(),
                Ctl::Seek(seconds) => lock(&self.theme_music.engine.mixer).seek(seconds),
                Ctl::SeekPlace(order, row) => self.limamp_restart_at(order, row),
                _ => {
                    if let Some(pause) = resumed(self.limamp.state == Transport::Paused) {
                        let state = &mut self.limamp.state;
                        match (*state, pause) {
                            (Transport::Playing, true) => *state = Transport::Paused,
                            (Transport::Paused, false) => *state = Transport::Playing,
                            _ => {}
                        }
                    }
                }
            },
            Who::Preview | Who::Tracker => {
                let doc = p.doc.unwrap_or(music_host::PREVIEW);
                match ctl {
                    Ctl::Stop => {
                        if self.music.as_ref().is_some_and(|m| m.doc == doc) {
                            self.music = None;
                        }
                    }
                    _ => {
                        if let Some(m) = self.music.as_mut().filter(|m| m.doc == doc) {
                            match ctl {
                                Ctl::Seek(seconds) => m.seek(seconds),
                                Ctl::SeekPlace(order, row) => m.seek_place(order, row),
                                _ => {
                                    if let Some(pause) = resumed(p.paused) {
                                        m.set_paused(pause);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Who::SoundEditor => {
                let Some(tab) = self.docs.iter_mut().find(|d| Some(d.id) == p.doc).and_then(|d| d.sound.as_mut()) else { return };
                match ctl {
                    Ctl::Stop => tab.stop(),
                    Ctl::Seek(seconds) => {
                        let rate = tab.sound.wave.rate;
                        if let Some(play) = &tab.playing {
                            play.seek_frame((seconds * rate).max(0.0) as usize);
                        }
                    }
                    Ctl::SeekPlace(..) => {}
                    _ => {
                        if let (Some(play), Some(pause)) = (&tab.playing, resumed(p.paused)) {
                            play.set_paused(pause);
                        }
                    }
                }
            }
        }
    }

    /// LimAmp stopped, as its Stop button does.
    fn limamp_stop_now(&mut self) {
        if let Some(now) = lock(&self.theme_music.engine.mixer).now_playing() {
            self.limamp.prefs.last = now.about.file;
        }
        self.limamp.state = Transport::Stopped;
    }

    /// LimAmp's module played again from an order and row (it stays held if it was).
    fn limamp_restart_at(&mut self, order: usize, row: usize) {
        let mut mixer = lock(&self.theme_music.engine.mixer);
        let Some(now) = mixer.now_playing() else { return };
        mixer.restart_at(LIMAMP_LANE, crate::theme_music::Place { file: now.about.file, seconds: 0.0, order, row });
        drop(mixer);
        self.limamp.grace = 4;
    }

    /// LimAmp's Play, Pause and Stop when its track is playing in another player: the one playback is worked. Whether
    /// it was taken.
    pub(super) fn limamp_follows(&mut self, act: super::limamp_host::Act) -> bool {
        use super::limamp_host::Act;
        let Some(p) = self.play_link.limamp_follow.clone() else { return false };
        match act {
            Act::Play => {
                if p.paused {
                    self.link_do(&p, Ctl::Resume);
                }
                true
            }
            Act::Pause => {
                self.link_do(&p, Ctl::Toggle);
                true
            }
            Act::Stop => {
                self.link_do(&p, Ctl::Stop);
                false
            }
            _ => false,
        }
    }
}

impl Limoniter {
    /// The preview's player when its file is playing somewhere else: Pause or Play and Stop work that, the slider
    /// moves it, and the rest of the preview's buttons stay.
    pub(super) fn linked_music_bar(&mut self, ui: &mut Ui, p: &Playing) {
        let mut ctl = None;
        ui.horizontal(|ui| {
            let (label, hint) = if p.sounding { (tr("\u{23F8} Pause"), tr("Pause, to carry on from here")) } else { (tr("\u{25B6} Play"), tr("Carry on playing")) };
            if ui.button(label).on_hover_text(hint).clicked() {
                ctl = Some(Ctl::Toggle);
            }
            if ui.button(tr("\u{25A0} Stop")).on_hover_text(tr("Stop playing")).clicked() {
                ctl = Some(Ctl::Stop);
            }
            let mut says = where_text(p.who);
            if let Some(song) = p.song {
                says = tf!("{says} \u{b7} song {}", song + 1);
            }
            ui.label(egui::RichText::new(says).color(theme::text_faint()));
            let total = p.length.map_or_else(|| "?".to_string(), crate::sound::clock);
            ui.label(egui::RichText::new(tf!("{} / {total}", crate::sound::clock(p.seconds))).monospace());
        });
        ui.horizontal(|ui| {
            self.midi_options_button(ui);
            self.tape_read_button(ui);
            self.music_save_buttons(ui, Vec::new());
            if let Some(note) = &self.music_note {
                ui.label(egui::RichText::new(note).color(theme::text_faint()));
            }
        });
        if let Some(length) = p.length.filter(|l| *l > 0.0) {
            let key = ui.make_persistent_id("linked-seek");
            let mut at = ui.data(|d| d.get_temp::<f64>(key)).unwrap_or(p.seconds).min(length);
            ui.spacing_mut().slider_width = (ui.available_width() - 16.0).max(80.0);
            let response = ui.add(egui::Slider::new(&mut at, 0.0..=length).show_value(false));
            if response.dragged() || response.changed() {
                ui.data_mut(|d| d.insert_temp(key, at));
            }
            if response.drag_stopped() || (response.changed() && !response.dragged()) {
                ui.data_mut(|d| d.remove_temp::<f64>(key));
                ctl = Some(Ctl::Seek(at));
            }
        }
        if p.sounding {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
        if let Some(ctl) = ctl {
            self.link_do(p, ctl);
        }
        ui.add_space(4.0);
    }
}

#[cfg(test)]
#[path = "play_link_host_tests.rs"]
mod tests;

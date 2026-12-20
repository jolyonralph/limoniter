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
    /// The display over the music in a preview whose file is playing in another player.
    pub(super) display: Option<LinkedDisplay>,
}

/// The display over the music shown in the preview of a document whose file plays elsewhere: the Decade slider's looks
/// as the preview's own player has them, fed from the sound the other player makes.
pub(super) struct LinkedDisplay {
    pub(super) doc: u64,
    pub(super) file: FileId,
    pub(super) display: super::music_display::Display,
    pub(super) deck: LinkedDeck,
}

/// The 1970s deck over music another player has: its keys latch as the preview's own deck's do, and REW and F.FWD wind
/// the tape (the other player paused, the counter turning) until STOP, PLAY, the same key again or the end of the
/// tape, then send the player to where the tape stopped, playing on if PLAY was pressed.
#[derive(Default)]
pub(super) struct LinkedDeck {
    /// The keys as last pressed, while the other player isn't sounding or the tape winds.
    keys: Option<crate::decade_display::deck::Keys>,
    wind: Option<Wind>,
    /// Where its counter was last set to 000.
    reset: f64,
}

/// The tape winding: as `tape_cue::Cue` winds it, without the sound (the other player makes no cue sound).
struct Wind {
    direction: i8,
    engaged: bool,
    /// The motor's speed, 0 to 1: it spins up and runs down as the deck's does.
    motor: f32,
    position: f64,
    length: f64,
    /// Where rewinding stops by itself.
    stop: f64,
    /// PLAY was pressed: the music plays on from where the tape stops.
    then_play: bool,
}

impl Wind {
    fn step(&mut self, seconds: f32) {
        use crate::tape_cue::{SPIN_DOWN, SPIN_UP, WIND_SPEED};
        let before = self.motor;
        if self.engaged {
            self.motor += (1.0 - self.motor) * (1.0 - (-seconds / SPIN_UP).exp());
        } else {
            self.motor -= self.motor * (1.0 - (-seconds / SPIN_DOWN).exp());
            if self.motor < 0.002 {
                self.motor = 0.0;
            }
        }
        self.position += f64::from(self.direction) * WIND_SPEED * f64::from((before + self.motor) / 2.0) * f64::from(seconds);
        let start = if self.direction < 0 { self.stop.clamp(0.0, self.length) } else { 0.0 };
        if self.position <= start || self.position >= self.length {
            self.position = self.position.clamp(start, self.length);
            self.engaged = false;
        }
    }

    fn finished(&self) -> bool {
        !self.engaged && self.motor <= 0.0
    }
}

impl LinkedDeck {
    /// The keys as they're down: as last pressed while the tape winds or the music is held, else PLAY down (and PAUSE
    /// latched while the other player is paused).
    pub(super) fn keys(&self, p: &Playing) -> crate::decade_display::deck::Keys {
        use crate::decade_display::deck::Keys;
        match self.keys {
            Some(keys) if self.wind.is_some() || !p.sounding => Keys { wind: self.wind.as_ref().filter(|w| w.engaged).map_or(0, |w| w.direction), ..keys },
            _ => Keys { play: true, held: !p.sounding, wind: 0 },
        }
    }

    /// Where the counter is: the tape's place while it winds, else the music's.
    pub(super) fn time(&self, p: &Playing) -> f64 {
        self.wind.as_ref().map_or(p.seconds, |w| w.position)
    }

    pub(super) fn winding(&self) -> bool {
        self.wind.is_some()
    }

    /// A key pressed: what the player that has the music is asked to do.
    pub(super) fn press(&mut self, key: crate::decade_display::deck::Key, p: &Playing) -> Vec<Ctl> {
        use crate::decade_display::deck::{Key, rewind_stop};
        let after = self.keys(p).press(key);
        let mut ctls = Vec::new();
        match (&mut self.wind, after.wind) {
            // Winding, and the winding let go (STOP, PLAY or the same key again): the motor runs down, then the
            // player goes there.
            (Some(wind), 0) => {
                wind.engaged = false;
                wind.then_play = after.playing();
            }
            (Some(wind), way) => {
                wind.direction = way;
                wind.engaged = true;
                wind.stop = rewind_stop(wind.position, self.reset);
            }
            (None, 0) => {
                if key == Key::Stop {
                    ctls.push(Ctl::Stop);
                } else if after.playing() != p.sounding {
                    ctls.push(if after.playing() { Ctl::Resume } else { Ctl::Toggle });
                }
            }
            (None, way) => {
                if p.sounding {
                    ctls.push(Ctl::Toggle);
                }
                self.wind = Some(Wind { direction: way, engaged: true, motor: 0.0, position: p.seconds, length: p.length.unwrap_or(p.seconds + 3600.0).max(0.0), stop: rewind_stop(p.seconds, self.reset), then_play: false });
            }
        }
        self.keys = Some(after);
        ctls
    }

    /// The counter has been set to 000 at `reset`: a tape that's rewinding has another place to stop.
    pub(super) fn zeroed(&mut self, reset: f64) {
        self.reset = reset;
        if let Some(wind) = &mut self.wind {
            wind.stop = crate::decade_display::deck::rewind_stop(wind.position, reset);
        }
    }

    /// A frame `seconds` long gone by: the tape winds on, and when it has stopped the player is sent there.
    pub(super) fn tick(&mut self, p: &Playing, seconds: f32) -> Vec<Ctl> {
        if p.sounding {
            // Playing (from the other player itself, while winding too): the deck follows it.
            self.wind = None;
            self.keys = None;
        }
        let Some(wind) = &mut self.wind else { return Vec::new() };
        wind.step(seconds.clamp(0.0, 0.1));
        if !wind.engaged
            && let Some(keys) = &mut self.keys
        {
            keys.wind = 0;
        }
        if !wind.finished() {
            return Vec::new();
        }
        let mut ctls = vec![Ctl::Seek(wind.position)];
        if wind.then_play {
            ctls.push(Ctl::Resume);
        }
        self.wind = None;
        ctls
    }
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
        let mut settings_changed = false;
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
            // The Decade slider, as the preview's own player has it, for any sound with the display over it.
            if !p.module {
                ui.separator();
                ui.label(tr("Decade")).on_hover_text(tr("How the display over the music looks: the 1980s is the text spectrum"));
                settings_changed |= crate::decade_display::slider(ui, &mut self.prefs.theme_music.decade).changed();
            }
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
        if settings_changed {
            self.save_settings_if_changed();
        }
        if p.sounding {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
        if let Some(ctl) = ctl {
            self.link_do(p, ctl);
        }
        // A module's pattern is the tracker's to show; any other sound has the display over it.
        if !p.module {
            self.linked_display(ui, p);
        }
        ui.add_space(4.0);
    }

    /// The display over the music (the Decade slider's looks) for a preview whose file plays in another player: fed
    /// from that player's sound, and its controls (play, pause, seek, LimAmp's volume) working that player.
    fn linked_display(&mut self, ui: &mut Ui, p: &Playing) {
        use super::music_display::Eighties;
        use crate::decade_display::{Action, Controls, chunky::Button};
        let doc = self.docs[self.active].id;
        if self.play_link.display.as_ref().is_none_or(|d| d.doc != doc || d.file != p.file) {
            let display = music_host::display_for(&self.front_bytes(), &self.docs[self.active].name());
            self.play_link.display = Some(LinkedDisplay { doc, file: p.file.clone(), display, deck: LinkedDeck::default() });
        }
        // The sound the other player is making, where it keeps it.
        let (left, right, rate) = if !p.sounding {
            (Vec::new(), Vec::new(), 44_100)
        } else if p.who == Who::LimAmp {
            let tap = lock(&self.theme_music.engine.mixer).tap();
            let tap = lock(&tap);
            let (left, right) = tap.latest_stereo(crate::limamp_vis::TAP_FRAMES);
            (left, right, tap.rate.max(8000))
        } else {
            let doc = p.doc.unwrap_or(music_host::PREVIEW);
            self.music.as_ref().filter(|m| m.doc == doc).map_or((Vec::new(), Vec::new(), 44_100), |m| m.tap_stereo())
        };
        let prefs = self.prefs.theme_music;
        let decade = prefs.decade;
        let limamp = p.who == Who::LimAmp;
        let volume = if limamp { self.limamp.prefs.volume } else { prefs.preview_volume };
        let Some(linked) = self.play_link.display.as_mut() else { return };
        // The 1970s deck: its keys as pressed, and the tape winding on.
        let mut ctls = linked.deck.tick(p, ui.input(|i| i.unstable_dt));
        let keys = linked.deck.keys(p);
        let moving = p.sounding || linked.deck.winding();
        let controls = Controls { time: linked.deck.time(p), length: p.length, paused: !p.sounding, looping: false, volume, muted: false, scope: prefs.decade_scope, car_colour: prefs.car_colour, spatial: prefs.spatial, keys, car_name: prefs.car_name, remaining: prefs.decade_remaining };
        linked.display.update(left, right, rate, moving, decade, &controls, false);
        let asked = linked.display.draw(ui, decade, rate, moving, &controls, false, prefs.crt, prefs.decade_scope);
        if moving || linked.display.settling(decade) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
        match asked.eighties {
            Some(Eighties::Screen) => {
                self.prefs.theme_music.crt = (prefs.crt + 1) % 3;
                self.save_settings_if_changed();
            }
            Some(Eighties::Restart) => ctls.extend([Ctl::Seek(0.0), Ctl::Resume]),
            Some(Eighties::Stop) => ctls.push(Ctl::Stop),
            Some(Eighties::Play) => ctls.push(Ctl::Resume),
            Some(Eighties::Pause) => ctls.push(Ctl::Toggle),
            None => {}
        }
        // The looks' own controls work the player that has the file; their settings are the preview's.
        let mut kept = Vec::new();
        for action in asked.actions {
            match action {
                Action::Seek(seconds) => ctls.push(Ctl::Seek(seconds)),
                Action::PlayPause => ctls.push(Ctl::Toggle),
                Action::Tape(key) => {
                    if let Some(linked) = self.play_link.display.as_mut() {
                        ctls.extend(linked.deck.press(key, p));
                    }
                }
                Action::TapeZero { .. } => {
                    if let Some(linked) = self.play_link.display.as_mut() {
                        let reset = linked.display.looks.deck().reset;
                        linked.deck.zeroed(reset);
                    }
                }
                Action::Transport(button) => match button {
                    Button::Previous => ctls.push(Ctl::Seek(0.0)),
                    Button::Play => ctls.push(Ctl::Resume),
                    Button::Pause => ctls.push(Ctl::Toggle),
                    Button::Stop => ctls.push(Ctl::Stop),
                    // LimAmp's own Next moves its list on.
                    Button::Next => {}
                },
                Action::Volume(v) if limamp => self.limamp.prefs.volume = v.min(100),
                // Muting and looping are the preview's player's own, when it's the one playing.
                Action::Mute | Action::Loop if !matches!(p.who, Who::Preview | Who::Tracker) => {}
                other => kept.push(other),
            }
        }
        if !kept.is_empty() {
            self.decade_actions(kept, &controls);
        }
        for ctl in ctls {
            self.link_do(p, ctl);
        }
    }
}

#[cfg(test)]
#[path = "play_link_host_tests.rs"]
mod tests;

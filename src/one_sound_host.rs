//! One sound at once, in the window: each frame asks the players what is being heard, lets `one_sound` say which is
//! newest, and silences the rest. LimAmp pauses, previews and the editors' play stop, a machine or a game is hushed
//! (it keeps running) and the Audioscape waits (see `theme_music_host`); all come back, or can be played again, by
//! themselves or by the person, once nothing newer is heard.

use super::Limoniter;
use super::run_host::SessionKind;
use crate::one_sound::Kind;

impl Limoniter {
    /// Each frame, before the music is looked after.
    pub(super) fn one_sound_tick(&mut self, ctx: &eframe::egui::Context) {
        // A picture of the window makes no sound.
        if self.screenshot.is_some() && !cfg!(test) {
            self.now_playing_tick(ctx, &[]);
            return;
        }
        let heard = self.sounds_heard();
        // Other programs' music gives way to any sound of ours.
        self.now_playing_tick(ctx, &heard);
        let verdict = self.one_sound.settle(&heard);
        for kind in verdict.silence {
            self.silence(kind);
        }
        if verdict.heard.is_empty() {
            // Nothing is heard: what was hushed for a newer sound is heard again.
            self.hush_all(false);
        }
        self.one_sound.note(&verdict.heard);
    }

    /// The kinds of sound being heard now.
    #[cfg(test)]
    pub(super) fn sounds_heard_for_test(&self) -> Vec<Kind> {
        self.sounds_heard()
    }

    fn sounds_heard(&self) -> Vec<Kind> {
        let mut heard = Vec::new();
        if self.limamp.state == super::limamp_host::Transport::Playing {
            heard.push(Kind::LimAmp);
        }
        if self.theme_music.preview.is_some() {
            heard.push(Kind::AudioscapePreview);
        }
        if self.music.as_ref().is_some_and(super::music_host::Music::is_sounding) {
            heard.push(Kind::TabMusic);
        }
        if self.videos.sounding() {
            heard.push(Kind::Video);
        }
        if self.docs.iter().any(|d| d.roll.as_ref().is_some_and(|t| t.is_playing())) {
            heard.push(Kind::PianoRoll);
        }
        if self.docs.iter().any(|d| d.sound.as_ref().is_some_and(|t| t.is_playing())) {
            heard.push(Kind::SoundEditor);
        }
        if self.sound_effects.as_ref().is_some_and(|e| e.is_playing()) {
            heard.push(Kind::Designer);
        }
        if self.docs.iter().any(|d| d.gamekit.as_ref().and_then(|g| g.play.as_ref()).is_some_and(|p| !p.paused && p.audio.sounding())) {
            heard.push(Kind::GameKit);
        }
        let recording = self.docs.iter().any(|d| d.sound.as_ref().is_some_and(|t| matches!(&t.dialog, Some(super::sound_edit_screen::Dlg::Record(rb)) if rb.monitoring())));
        if recording || self.tape_reader.as_ref().is_some_and(|t| t.monitoring()) {
            heard.push(Kind::Monitor);
        }
        if self.inslib.as_ref().is_some_and(|b| b.previewing()) {
            heard.push(Kind::Library);
        }
        if self.about_sae.music.as_ref().is_some_and(super::music_host::Music::is_sounding) {
            heard.push(Kind::AboutDemo);
        }
        if matches!(&self.dialog, super::Dialog::Settings(state) if state.delay.sounding()) {
            heard.push(Kind::Engine);
        }
        if self.machines_heard() {
            heard.push(Kind::Machine);
        }
        heard
    }

    fn machines_heard(&self) -> bool {
        self.running.sessions.iter().any(|s| match &s.kind {
            SessionKind::BuiltIn { machine, .. } => machine.heard(),
            SessionKind::Atari2600 { machine, .. } => machine.heard(),
            SessionKind::Vectrex { machine, .. } => matches!(machine.as_ref(), super::vectrex_run_host::VectrexRun::Running(m) if m.heard()),
            SessionKind::Acorn { machine, .. } => machine.heard(),
            SessionKind::Archimedes { machine, .. } => machine.heard(),
            SessionKind::Mac { machine, .. } => machine.heard(),
            SessionKind::Pc { machine, .. } => machine.heard(),
            SessionKind::Amiga { machine, .. } => machine.heard(),
            _ => false,
        })
    }

    /// Hushes, or takes up again, the sound of the machines and the games running.
    fn hush_all(&mut self, on: bool) {
        self.hush_machines(on);
        self.hush_games(on);
    }

    fn hush_machines(&self, on: bool) {
        for session in &self.running.sessions {
            match &session.kind {
                SessionKind::BuiltIn { machine, .. } => machine.hush(on),
                SessionKind::Atari2600 { machine, .. } => machine.hush(on),
                SessionKind::Vectrex { machine, .. } => {
                    if let super::vectrex_run_host::VectrexRun::Running(m) = machine.as_ref() {
                        m.hush(on);
                    }
                }
                SessionKind::Acorn { machine, .. } => machine.hush(on),
                SessionKind::Archimedes { machine, .. } => machine.hush(on),
                SessionKind::Mac { machine, .. } => machine.hush(on),
                SessionKind::Pc { machine, .. } => machine.hush(on),
                SessionKind::Amiga { machine, .. } => machine.hush(on),
                _ => {}
            }
        }
    }

    fn hush_games(&mut self, on: bool) {
        for doc in &mut self.docs {
            if let Some(play) = doc.gamekit.as_mut().and_then(|g| g.play.as_mut())
                && play.audio.hushed != on
            {
                play.audio.hush(on);
            }
        }
    }

    /// Makes one kind of sound give way: stopped, or paused, or hushed, as it can be.
    pub(super) fn silence(&mut self, kind: Kind) {
        match kind {
            Kind::LimAmp => {
                if self.limamp.state == super::limamp_host::Transport::Playing {
                    self.limamp.state = super::limamp_host::Transport::Paused;
                }
            }
            Kind::AudioscapePreview => self.stop_audioscape_preview(),
            Kind::TabMusic => self.silence_music(),
            Kind::Video => self.videos.pause(),
            Kind::PianoRoll => self.docs.iter_mut().filter_map(|d| d.roll.as_deref_mut()).for_each(crate::roll::RollTab::stop),
            Kind::SoundEditor => {
                for doc in &mut self.docs {
                    if let Some(tab) = doc.sound.as_mut() {
                        tab.stop();
                    }
                }
            }
            Kind::Designer => {
                if let Some(editor) = self.sound_effects.as_mut() {
                    editor.stop();
                }
            }
            Kind::Monitor => {
                for doc in &mut self.docs {
                    if let Some(tab) = doc.sound.as_mut()
                        && let Some(super::sound_edit_screen::Dlg::Record(rb)) = &mut tab.dialog
                    {
                        rb.stop_monitor();
                    }
                }
                if let Some(reader) = self.tape_reader.as_mut() {
                    reader.stop_monitor();
                }
            }
            Kind::Library => {
                if let Some(b) = self.inslib.as_mut() {
                    b.stop_preview();
                }
            }
            Kind::Engine => {
                if let super::Dialog::Settings(state) = &mut self.dialog {
                    state.delay.stop();
                }
            }
            // Another sound has the speakers: the intro goes back to the usual one.
            Kind::AboutDemo => self.about_sae.off(),
            Kind::GameKit => self.hush_games(true),
            Kind::Machine => self.hush_machines(true),
        }
    }
}

#[cfg(test)]
#[path = "one_sound_host_tests.rs"]
mod tests;

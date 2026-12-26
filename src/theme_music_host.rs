//! Theme music in the window: playing the music of the document theme in front (see `theme_audio`), the note in the
//! status bar, the commands, and the Audioscape section of the Themes box.

use super::audioscape_page_host::{self, NameAsk};
use super::{Dialog, Limoniter, theme_host};
use crate::theme::{self, DocumentTheme};
use crate::theme_audio::{Engine, Settings, lock};
use crate::theme_music::{Audioscapes, Music, Repeat};
use eframe::egui::{self, Context, RichText, Ui};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What can be done to theme music from the status bar, the menu and the command box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Act {
    /// Pause it, or play it again.
    #[default]
    Pause,
    Next,
    /// Back to the start of the track, or the one before.
    Previous,
    /// Go to a place in the track, in tenths of a second from its start.
    Seek(u32),
    TurnOff,
    /// Go round the front Audioscape's repeat: not at all, the list, one track.
    LoopMode,
    /// Turn the front Audioscape's shuffle on or off.
    Shuffle,
    /// Stop: paused, and back to the start of the track (the keyboard's Stop key).
    Stop,
    /// Keep playing while another program is in front, or not (Settings' "Pause when Limoniter isn't in front").
    KeepPlaying,
    /// Open the Themes box at the front theme, whose Audioscape section it is.
    OpenSection,
    /// Open Settings at the Audioscape settings.
    Settings,
}

/// Where the status bar leaves an act it was clicked for, to be done at the start of the next frame.
pub(super) const ACT_KEY: &str = "theme-music-act";

/// How often the places are written down while music plays.
const SAVE_EVERY: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Runtime {
    pub engine: Engine,
    loaded: bool,
    saved_text: String,
    last_save: Option<Instant>,
    /// The person paused it, from the status bar or the command box.
    pub paused: bool,
    /// "Pause when Limoniter isn't in front" as the player's box set it, for this session only; None follows
    /// Settings, which is what's kept.
    pub pause_behind_now: Option<bool>,
    was_on: bool,
    /// What the Output panel has been told about the speakers.
    said: bool,
    /// An Audioscape being previewed from the Themes box.
    pub preview: Option<PreviewNow>,
}

/// The lane an Audioscape's preview plays in: no theme has this name, so it's never kept as a place.
pub(super) const PREVIEW_LANE: &str = "\u{1}audioscape-preview";

/// An Audioscape being heard from its editor: which, and the track if just that one, and what is played.
#[derive(Clone, Debug)]
pub struct PreviewNow {
    pub audioscape: String,
    pub track: Option<usize>,
    pub music: Music,
}

impl Runtime {
    /// Files of the front theme's list that couldn't be played.
    pub fn skipped(&self) -> Vec<String> {
        lock(&self.engine.mixer).skipped()
    }
}

impl Limoniter {
    /// Each frame: makes the music follow the document theme in front. With theme music off, or no music in the
    /// theme, nothing is opened and nothing runs.
    pub(super) fn theme_music_tick(&mut self, ctx: &Context) {
        // Paused or playing as it was when Limoniter last closed, before anything chosen this frame.
        if !self.theme_music.loaded {
            self.theme_music.paused = self.prefs.theme_music.paused;
        }
        crate::tracker::enhance::choose(self.prefs.theme_music.modules);
        // The preview's volume, for music started before the preview's player has been drawn.
        super::music_host::choose_preview_volume(self.prefs.theme_music.preview_volume);
        if let Some(act) = ctx.data_mut(|d| d.remove_temp::<Act>(egui::Id::unique(ACT_KEY))) {
            self.theme_music_run(act);
        }
        // The keyboard's media keys, while Limoniter has the keyboard and an Audioscape is playing.
        if (self.prefs.theme_music.on || self.limamp.is_active()) && self.theme_music.engine.is_open() {
            use egui::Key;
            let pressed = ctx.input(|i| [Key::MediaPlayPause, Key::MediaTrackNext, Key::MediaTrackPrevious, Key::MediaStop].map(|k| i.key_pressed(k)));
            for (on, act) in pressed.into_iter().zip([Act::Pause, Act::Next, Act::Previous, Act::Stop]) {
                if on {
                    self.theme_music_run(act);
                }
            }
        }
        // A picture of the window (a screenshot run) stays silent; the tests' windows are made as one.
        // Paused or playing is kept from one run to the next.
        if self.theme_music.loaded && self.theme_music.paused != self.prefs.theme_music.paused {
            self.prefs.theme_music.paused = self.theme_music.paused;
            self.save_settings_if_changed();
        }
        let prefs = self.prefs.theme_music;
        if !self.theme_music.loaded {
            self.theme_music.loaded = true;
            if prefs.on && let Some(text) = crate::theme_music::places_file().and_then(|f| std::fs::read_to_string(f).ok()) {
                self.theme_music.saved_text.clone_from(&text);
                let mut places = crate::theme_music::places_from_text(&text);
                // Places kept under a theme's name, from before its music became an Audioscape, go to its new name.
                for (old, new) in &self.themes.audioscapes.moved_places {
                    if !places.contains_key(new) && let Some(place) = places.remove(old) {
                        places.insert(new.clone(), place);
                    }
                }
                lock(&self.theme_music.engine.mixer).set_places(places);
            }
        }
        if prefs.on != self.theme_music.was_on {
            self.theme_music.was_on = prefs.on;
            // Asked for again, it's tried again.
            self.theme_music.engine.failed = false;
            self.theme_music.said = false;
        }
        // A track or module heard first from the ambient tracks or modules box stops when that box goes, however
        // it goes: closed, or with the Themes box.
        if !preview_box_open(&self.dialog) {
            self.stop_preview();
        }
        // A preview lasts as long as the Themes box is open, and as long as it has something to play.
        if self.theme_music.preview.is_some() && (!matches!(self.dialog, Dialog::Themes(_)) || self.theme_music.engine.failed) {
            self.theme_music.preview = None;
        }
        let preview = self.theme_music.preview.clone();
        // LimAmp, playing, has the speakers: the theme's music gives way to it, fading.
        let limamp_music = self.limamp_music().filter(|_| preview.is_none() && (self.screenshot.is_none() || cfg!(test)));
        let theme: Rc<DocumentTheme> = self.document_theme_of(self.active);
        // The music is found through the theme's link, and kept by the Audioscape's name: two themes linked to one
        // Audioscape then share it, and it carries on playing as one gives way to the other.
        let wanted = self.themes.audioscapes.for_theme(&theme.name).filter(|(_, m)| m.files.iter().any(|f| !f.is_empty())).filter(|_| prefs.on && (self.screenshot.is_none() || cfg!(test)));
        // A preview is heard even with Audioscapes off, and the theme's own Audioscape gives way to it, fading, and
        // carries on from where it was after.
        let wanted: Option<(&str, &Music)> = match (&preview, &limamp_music) {
            (Some(p), _) => Some((PREVIEW_LANE, &p.music)),
            (None, Some(m)) => Some((crate::theme_audio::LIMAMP_LANE, m)),
            (None, None) => wanted,
        };
        // DJ routing (audio_bus): a change of routing is followed, and underruns are said.
        if let Some(line) = self.theme_music.engine.follow_setup() {
            self.script_output.push(line);
        }
        if wanted.is_some()
            && !self.theme_music.engine.is_open()
            && !self.theme_music.engine.failed
            && let Err(why) = self.theme_music.engine.open()
        {
            self.theme_music.engine.failed = true;
            // Said once, in the Output panel; the music carries on silently.
            if !self.theme_music.said {
                self.theme_music.said = true;
                self.script_output.push(why);
            }
        }
        let playing = wanted.is_some() && self.theme_music.engine.is_open();
        // Behind another program's window an Audioscape waits, as the setting says, whether LimAmp is showing it or not;
        // LimAmp playing one of its own playlists is music being listened to, and carries on as a music player does.
        let limamp_own = limamp_music.is_some() && matches!(self.limamp.prefs.list, crate::limamp::ListRef::Own(_));
        let behind = !limamp_own && self.theme_music.pause_behind_now.unwrap_or(prefs.pause_behind) && !ctx.input(|i| i.focused);
        // Paused is LimAmp's own when it's what's playing.
        let paused_now = if limamp_music.is_some() { self.limamp.state == super::limamp_host::Transport::Paused } else { self.theme_music.paused };
        // Another sound being heard (see `one_sound`) has the Audioscape pause, fading, and carry on from where it
        // was once nothing else has been heard for a moment.
        let other_preview = self.one_sound.others_heard();
        // A theme whose pictures follow the Audioscape's tracks is told which track is heard.
        if let Some(backdrop) = theme.backdrop.as_ref().filter(|b| b.turn == crate::backdrop::Turn::Tracks && !b.more.is_empty())
            && preview.is_none()
        {
            let heard = if playing { lock(&self.theme_music.engine.mixer).now_playing().map(|n| n.about.file) } else { None };
            let listed = wanted.map(|(_, m)| m.files.clone()).unwrap_or_default();
            crate::backdrop_turns::track_heard(backdrop, heard.as_deref(), &listed);
        }
        let idle = {
            let mut mixer = lock(&self.theme_music.engine.mixer);
            mixer.configure(Settings { volume: f32::from(prefs.volume) / 100.0, fade: prefs.fade_seconds(), ducked: false, paused: held(other_preview, preview.is_some(), paused_now || behind) });
            match (wanted, playing) {
                (Some((name, music)), true) => mixer.set_front(Some((name, music))),
                _ => mixer.set_front(None),
            }
            // A preview that's played through (or couldn't be played) is over.
            if preview.is_some() && !mixer.is_playing(PREVIEW_LANE) {
                drop(mixer);
                self.theme_music.preview = None;
                lock(&self.theme_music.engine.mixer).is_idle()
            } else {
                mixer.is_idle()
            }
        };
        if !playing && idle {
            if self.theme_music.engine.is_open() {
                self.theme_music_save_places();
                self.theme_music.engine.close();
            }
            return;
        }
        if self.theme_music.last_save.is_none_or(|t| t.elapsed() > SAVE_EVERY) {
            self.theme_music_save_places();
        }
        ctx.request_repaint_after(Duration::from_millis(1000));
    }

    /// Writes down where each theme's music has got to, so that it carries on after a restart.
    pub(super) fn theme_music_save_places(&mut self) {
        self.theme_music.last_save = Some(Instant::now());
        if (self.screenshot.is_some() && !cfg!(test)) || !self.prefs.theme_music.on {
            return;
        }
        let Some(file) = crate::theme_music::places_file() else { return };
        let mut places = lock(&self.theme_music.engine.mixer).places();
        places.remove(PREVIEW_LANE);
        places.remove(crate::theme_audio::LIMAMP_LANE);
        let text = crate::theme_music::places_to_text(&places);
        if text != self.theme_music.saved_text {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // A place that can't be kept is only a place lost.
            let _ = std::fs::write(file, &text);
            self.theme_music.saved_text = text;
        }
    }

    /// Hears an Audioscape from its editor: all of it from the first track, or just the track at `track`. Anything
    /// previewed before stops, and so does the sound of a preview from the ambient tracks and modules boxes.
    pub(super) fn start_audioscape_preview(&mut self, name: &str, track: Option<usize>) {
        let Some(mut music) = self.themes.audioscapes.get(name).cloned() else { return };
        if let Some(i) = track {
            let Some(file) = music.files.get(i).cloned() else { return };
            music.files = vec![file];
        }
        if !music.files.iter().any(|f| !f.is_empty()) {
            return;
        }
        self.stop_preview();
        crate::tracker::enhance::choose(self.prefs.theme_music.modules);
        self.theme_music.engine.failed = false;
        lock(&self.theme_music.engine.mixer).forget_place(PREVIEW_LANE);
        self.theme_music.preview = Some(PreviewNow { audioscape: name.to_string(), track, music });
    }

    /// Stops the Audioscape being previewed, if one is.
    pub(super) fn stop_audioscape_preview(&mut self) {
        self.theme_music.preview = None;
    }

    pub(super) fn theme_music_run(&mut self, act: Act) {
        // While LimAmp is what's playing, the status bar's player and the media keys are LimAmp's.
        if self.limamp.is_active() {
            use super::limamp_host::Act as L;
            match act {
                Act::Pause => return self.limamp_run(L::Pause),
                Act::Next => return self.limamp_run(L::Next),
                Act::Previous => return self.limamp_run(L::Previous),
                Act::Stop => return self.limamp_run(L::Stop),
                Act::LoopMode => return self.limamp_run(L::Repeat),
                Act::Shuffle => return self.limamp_run(L::Shuffle),
                Act::Seek(tenths) => return lock(&self.theme_music.engine.mixer).seek(f64::from(tenths) / 10.0),
                _ => {}
            }
        }
        match act {
            Act::Pause => self.theme_music.paused = !self.theme_music.paused,
            Act::Next => lock(&self.theme_music.engine.mixer).skip(),
            Act::Previous => lock(&self.theme_music.engine.mixer).back(),
            Act::Seek(tenths) => lock(&self.theme_music.engine.mixer).seek(f64::from(tenths) / 10.0),
            Act::Stop => {
                self.theme_music.paused = true;
                lock(&self.theme_music.engine.mixer).seek(0.0);
            }
            // The setting itself, kept: it was for the session only until 0.23, which the person found surprising.
            Act::KeepPlaying => {
                let now = self.theme_music.pause_behind_now.take().unwrap_or(self.prefs.theme_music.pause_behind);
                self.prefs.theme_music.pause_behind = !now;
                self.save_settings_if_changed();
            }
            Act::LoopMode | Act::Shuffle => {
                // They change the Audioscape in front (it's the one playing), and are kept like any change to it. The music
                // goes on: only the files starting it again.
                let theme = self.document_theme_of(self.active).name.clone();
                if let Some(name) = self.themes.audioscapes.linked(&theme).map(str::to_string)
                    && let Some(music) = self.themes.audioscapes.get_mut(&name)
                {
                    if act == Act::Shuffle {
                        music.shuffle = !music.shuffle;
                    } else {
                        music.set_repeat(music.repeat().next());
                    }
                    self.save_settings_if_changed();
                }
            }
            Act::TurnOff => {
                self.prefs.theme_music.on = false;
                self.theme_music.paused = false;
                self.save_settings_if_changed();
            }
            Act::OpenSection => self.open_theme_box(theme_host::ThemePage::Documents),
            Act::Settings => {
                let file_types = super::settings::FileTypesState::from_registered(crate::associations::registered(), crate::associations::this_program_shown());
                self.dialog = Dialog::Settings(super::settings::WindowState { focus: true, find: crate::i18n::tr("Audioscape").to_string(), file_types, ..super::settings::WindowState::default() });
            }
        }
    }

    /// The small note in the status bar while music plays: the track. A click opens the player above it: the track's
    /// picture, name and maker, a bar to move about in it with the time, back, pause or play, and next, and the way to
    /// the theme's Audioscape. The act chosen is left for the next frame.
    pub(super) fn theme_music_note(&self, ui: &mut Ui) {
        // LimAmp's own button: it shows or puts away the player.
        if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("LimAmp")).color(if self.limamp.prefs.open { theme::accent() } else { theme::text_faint() })).frame(false)).on_hover_text(crate::i18n::tr("Show or hide LimAmp, the music player")).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(super::limamp_host::ACT_KEY), super::limamp_host::Act::Toggle));
        }
        if (!self.prefs.theme_music.on && !self.limamp.is_active()) || !self.theme_music.engine.is_open() {
            return;
        }
        let Some(now) = lock(&self.theme_music.engine.mixer).now_playing() else { return };
        let title = now.about.title.clone();
        let paused = if self.limamp.is_active() { self.limamp.state == super::limamp_host::Transport::Paused } else { self.theme_music.paused };
        let label = if paused { crate::i18n::tf!("\u{266A} {title} (paused)") } else { format!("\u{266A} {title}") };
        let note = ui.add(egui::Button::new(RichText::new(label).color(theme::accent())).frame(false));
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-theme-music-note"), note.rect));
        let mut chosen = None;
        let (repeat, shuffle) = if self.limamp.is_active() { (self.limamp.prefs.repeat, self.limamp.prefs.shuffle) } else { self.themes.audioscapes.for_theme(&self.document_theme_of(self.active).name).map_or((Repeat::List, false), |(_, m)| (m.repeat(), m.shuffle)) };
        let keep_playing = !self.theme_music.pause_behind_now.unwrap_or(self.prefs.theme_music.pause_behind);
        crate::fit::popup_above(&note, |ui| chosen = player(ui, &now, paused, repeat, shuffle, keep_playing));
        if let Some(act) = chosen {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(ACT_KEY), act));
        }
    }

    /// Music files, or a folder of them, dropped on the Audioscape section of the Themes box go into its Audioscape.
    pub(super) fn drop_on_theme_music(&mut self, ctx: &Context, paths: &[PathBuf]) -> bool {
        let Dialog::Themes(state) = &mut self.dialog else { return false };
        if !matches!(state.page, theme_host::ThemePage::Documents | theme_host::ThemePage::Audioscapes) || paths.is_empty() {
            return false;
        }
        let over = state.music.rect.zip(ctx.input(|i| i.pointer.hover_pos())).is_some_and(|(rect, at)| rect.contains(at));
        if !over {
            return false;
        }
        let name = if state.page == theme_host::ThemePage::Audioscapes { Some(state.audioscape.chosen.clone()).filter(|n| !n.is_empty()) } else { self.themes.audioscapes.linked(&state.document).map(str::to_string) };
        let Some(name) = name else { return false };
        let added = self.themes.audioscapes.get_mut(&name).map_or(0, |m| m.add_all(paths));
        state.music.note = if added == 0 { crate::i18n::tr("None of those is music Limoniter can play.").to_string() } else { String::new() };
        self.save_settings_if_changed();
        true
    }
}

/// What the Audioscape section keeps while the Themes box is open.
#[derive(Default)]
pub(super) struct MusicEditor {
    /// Where the section is, for files dropped on it.
    pub rect: Option<egui::Rect>,
    /// What the music playing for the theme couldn't play (from the engine).
    pub skipped: Vec<String>,
    pub note: String,
    /// The row being dragged.
    dragging: Option<usize>,
    /// The Get Limoniter's ambient tracks box asked for.
    pub want_ambient: bool,
    /// The Find modules online box asked for.
    pub want_modules: bool,
    /// The Audioscape being edited, and the one the ambient tracks and modules are added to when a box asks.
    pub current: String,
    pub target: String,
    /// A name being asked for in the theme's section.
    pub ask: Option<NameAsk>,
    /// The Manage Audioscapes button was pressed: the Audioscape to show on its page.
    pub manage: Option<String>,
    /// A name being typed over the Audioscape's: the name when typing began, and the text so far. Like a theme's, it's
    /// only made the name when the box is left, so each key doesn't rename it.
    naming: Option<(String, String)>,
    /// The Audioscape waiting for Delete to be confirmed.
    deleting: Option<String>,
    /// What the list asked for this frame, done by the window once it's drawn: preview all (None) or one track, stop
    /// the preview, open a kept file in a tab, show it in the file manager.
    pub want_preview: Option<Option<usize>>,
    pub want_stop_preview: bool,
    pub want_open: Option<PathBuf>,
    pub want_show: Option<PathBuf>,
    /// The Audioscape being previewed and the track of it, if just one, for the buttons to say Stop.
    pub previewing: Option<(String, Option<usize>)>,
    /// Which files exist, looked at now and then rather than every frame.
    seen: Option<(f64, std::collections::HashMap<String, bool>)>,
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

/// The Audioscape part of the Themes box's document page: which Audioscape the theme is linked to, and, when one is,
/// its name and its list to edit. True if anything changed.
/// Whether a box that plays previews (the ambient tracks or the modules box) is open.
pub(super) fn preview_box_open(dialog: &Dialog) -> bool {
    // File, Open a module from Modland plays its previews too (0.22.0 stopped each one as it started).
    matches!(dialog, Dialog::Themes(state) if state.ambient.is_some() || state.modules.is_some()) || matches!(dialog, Dialog::ModuleOpen(_))
}

/// Whether the Audioscape is held (paused, fading): while another sound is heard (or was a moment ago), always;
/// otherwise when it's been paused or Limoniter is behind, unless an Audioscape is being previewed, which is heard
/// regardless.
pub(super) fn held(other_preview: bool, audioscape_preview: bool, paused: bool) -> bool {
    other_preview || (!audioscape_preview && paused)
}

pub(super) fn audioscape_section(ui: &mut Ui, all: &mut Audioscapes, theme: &str, state: &mut MusicEditor) -> bool {
    let mut changed = false;
    let linked = all.linked(theme).map(str::to_string);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Audioscape:"));
        let shown = linked.clone().unwrap_or_else(|| crate::i18n::tr("None").to_string());
        egui::ComboBox::from_id_salt("theme-audioscape").selected_text(shown).width(180.0).show_ui(ui, |ui| {
            if ui.selectable_label(linked.is_none(), crate::i18n::tr("None")).clicked() {
                all.unlink(theme);
                changed = true;
            }
            for name in all.names() {
                if ui.selectable_label(linked.as_deref() == Some(name.as_str()), name.as_str()).clicked() {
                    all.link(theme, &name);
                    changed = true;
                }
            }
            if ui.selectable_label(false, crate::i18n::tr("New Audioscape\u{2026}")).clicked() {
                state.ask = Some(NameAsk::new_one(all));
            }
        }).response.on_hover_text(crate::i18n::tr("The music that plays while this theme is in front. Several themes can share one Audioscape."));
    });
    if audioscape_page_host::ask_row(ui, all, &mut state.ask, Some(theme)).is_some() {
        state.note.clear();
        changed = true;
    }
    let Some(name) = all.linked(theme).map(str::to_string) else {
        state.rect = None;
        return changed;
    };
    let used = all.used_by(&name);
    let top = ui.cursor().top();
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Name:"));
        let mut typed = match &state.naming {
            Some((of, typed)) if *of == name => typed.clone(),
            _ => name.clone(),
        };
        let field = ui.add(egui::TextEdit::singleline(&mut typed).desired_width(200.0));
        if field.lost_focus() {
            state.naming = None;
            if typed.trim() != name {
                if all.rename(&name, &typed) {
                    state.note.clear();
                    changed = true;
                } else if !typed.trim().is_empty() {
                    state.note = crate::i18n::tf!("There's already an Audioscape called {name}.", name = typed.trim());
                }
            }
        } else if field.has_focus() || field.changed() {
            state.naming = Some((name.clone(), typed));
        }
        if ui.button(crate::i18n::tr("Copy\u{2026}")).on_hover_text(crate::i18n::tr("Makes a copy of this Audioscape for this theme, asking its name")).clicked() {
            state.ask = Some(NameAsk::copy_of(all, &name));
        }
        if ui.button(crate::i18n::tr("Delete\u{2026}")).clicked() {
            state.deleting = Some(name.clone());
        }
        if ui.button(crate::i18n::tr("Manage Audioscapes\u{2026}")).on_hover_text(crate::i18n::tr("Opens the list of every Audioscape, to make, copy, rename and give to themes")).clicked() {
            state.manage = Some(name.clone());
        }
    });
    if state.deleting.as_deref() == Some(name.as_str()) {
        let mut answer = None;
        egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(6, 2)).corner_radius(4.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(audioscape_page_host::delete_words(all, &name));
                if ui.button(crate::i18n::tr("Delete it")).clicked() {
                    answer = Some(true);
                }
                if ui.button(crate::i18n::tr("Keep it")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                all.delete(&name);
                state.deleting = None;
                state.rect = None;
                return true;
            }
            Some(false) => state.deleting = None,
            None => {}
        }
    }
    if used > 1 {
        ui.label(RichText::new(crate::i18n::tf!("Used by {used} themes")).color(theme::text_faint()).small());
    }
    state.current.clone_from(&name);
    if let Some(music) = all.get_mut(&name) {
        changed |= music_list(ui, music, state);
    }
    state.rect = Some(egui::Rect::from_min_max(egui::pos2(ui.min_rect().left(), top), egui::pos2(ui.min_rect().right(), ui.cursor().top())));
    changed
}

/// What right-clicking a track offers: opening the file in a tab as File, Open would, and showing it in the file manager.
fn track_menu(ui: &mut Ui, file: &str, exists: bool, state: &mut MusicEditor) {
    let missing = crate::i18n::tr("The file isn't there any more.");
    let open = ui.add_enabled(exists, egui::Button::new(crate::i18n::tr("Open")));
    if (if exists { open } else { open.on_disabled_hover_text(missing) }).clicked() {
        state.want_open = Some(PathBuf::from(file));
        ui.close();
    }
    let show = ui.add_enabled(exists, egui::Button::new(crate::i18n::tr(crate::platform::SHOW_IN_FILE_MANAGER)));
    if (if exists { show } else { show.on_disabled_hover_text(missing) }).clicked() {
        state.want_show = Some(PathBuf::from(file));
        ui.close();
    }
}

/// The Audioscape's list, with adding, and the settings. True if it changed.
pub(super) fn music_list(ui: &mut Ui, music: &mut Music, state: &mut MusicEditor) -> bool {
    let mut changed = false;
    {
        let now = ui.input(|i| i.time);
        if state.seen.as_ref().is_none_or(|(at, _)| now - at > 2.0) {
            state.seen = Some((now, music.files.iter().map(|f| (f.clone(), std::path::Path::new(f).exists())).collect()));
        }
        ui.label(RichText::new(crate::i18n::tr("Drop music files, or a folder of them, here. They stay where they are: they aren't copied.")).color(theme::text_faint()).small());
        let mut rows: Vec<egui::Rect> = Vec::new();
        let mut remove = None;
        let mut swap = None;
        let count = music.files.len();
        for (i, file) in music.files.iter().enumerate() {
            let exists = state.seen.as_ref().and_then(|(_, seen)| seen.get(file)).copied().unwrap_or(true);
            let row = ui.horizontal(|ui| {
                let handle = ui.add(egui::Label::new(RichText::new("\u{2630}").color(theme::text_faint())).sense(egui::Sense::drag())).on_hover_text(crate::i18n::tr("Drag to move it in the list"));
                if handle.drag_started() {
                    state.dragging = Some(i);
                }
                if ui.add_enabled(i > 0, egui::Button::new("\u{25B2}").small().frame(false)).on_hover_text(crate::i18n::tr("Move up")).clicked() {
                    swap = Some((i, i - 1));
                }
                if ui.add_enabled(i + 1 < count, egui::Button::new("\u{25BC}").small().frame(false)).on_hover_text(crate::i18n::tr("Move down")).clicked() {
                    swap = Some((i, i + 1));
                }
                let here = state.previewing.as_ref().is_some_and(|(of, t)| *of == state.current && *t == Some(i));
                let play = ui.add_enabled(exists, egui::Button::new(if here { "\u{25A0}" } else { "\u{25B6}" }).small().frame(false));
                let play = if exists { play.on_hover_text(crate::i18n::tr(if here { "Stops the preview" } else { "Hear this track" })) } else { play.on_disabled_hover_text(crate::i18n::tr("The file isn't there any more.")) };
                if play.clicked() {
                    if here {
                        state.want_stop_preview = true;
                    } else {
                        state.want_preview = Some(Some(i));
                    }
                }
                let name = RichText::new(file_name(file));
                let label = ui.add(egui::Label::new(if exists { name } else { name.color(theme::rainbow_mistake()).strikethrough() }).sense(egui::Sense::click())).on_hover_text(file.as_str());
                crate::fit::context_menu(&label, |ui| {
                    track_menu(ui, file, exists, state);
                });
                if !exists || state.skipped.contains(file) {
                    ui.label(RichText::new(crate::i18n::tr("missing, so it's skipped")).color(theme::rainbow_mistake()).small());
                }
                if ui.small_button("\u{2715}").on_hover_text(crate::i18n::tr("Take it out of the list")).clicked() {
                    remove = Some(i);
                }
            });
            rows.push(row.response.rect);
        }
        // A row let go of is moved to the one the pointer is over.
        if let Some(from) = state.dragging {
            if ui.input(|i| i.pointer.any_released()) {
                if let Some(at) = ui.input(|i| i.pointer.interact_pos()) {
                    let to = rows.iter().position(|r| at.y < r.bottom()).unwrap_or(rows.len().saturating_sub(1));
                    swap = Some((from, to));
                }
                state.dragging = None;
            } else if let Some(at) = ui.input(|i| i.pointer.interact_pos()) {
                let to = rows.iter().position(|r| at.y < r.bottom()).unwrap_or(rows.len().saturating_sub(1));
                if let Some(r) = rows.get(to) {
                    ui.painter().hline(r.x_range(), if to > from { r.bottom() } else { r.top() }, egui::Stroke::new(2.0, theme::accent()));
                }
            }
        }
        if let Some((from, to)) = swap {
            music.move_file(from, to);
            changed = true;
        }
        if let Some(i) = remove {
            music.files.remove(i);
            changed = true;
        }
        if music.files.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("No music yet.")).color(theme::text_dim()));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::i18n::tr("Add files\u{2026}")).clicked()
                && let Some(paths) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose music")).add_filter(crate::i18n::tr("Music"), &crate::theme_music::ENDINGS).pick_files()
            {
                changed |= music.add_all(&paths) > 0;
            }
            if ui.button(crate::i18n::tr("Add a folder\u{2026}")).on_hover_text(crate::i18n::tr("Adds the music files in it, sorted by name")).clicked()
                && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Choose a folder of music")).pick_folder()
            {
                changed |= music.add_folder(&folder) > 0;
            }
            if ui.button(crate::i18n::tr("Get Limoniter's ambient tracks\u{2026}")).on_hover_text(crate::i18n::tr("Calm tracks made for Limoniter, free to use, downloaded when you ask")).clicked() {
                state.want_ambient = true;
                state.target.clone_from(&state.current);
            }
            if ui.button(crate::i18n::tr("Find modules online\u{2026}")).on_hover_text(crate::i18n::tr("Search an archive of tracker modules, hear one, and add it")).clicked() {
                state.want_modules = true;
                state.target.clone_from(&state.current);
            }
        });
        let previewing = state.previewing.as_ref().is_some_and(|(of, t)| *of == state.current && t.is_none());
        if previewing {
            if ui.button(crate::i18n::tr("\u{25A0} Stop")).on_hover_text(crate::i18n::tr("Stops the preview")).clicked() {
                state.want_stop_preview = true;
            }
        } else if ui.add_enabled(!music.files.is_empty(), egui::Button::new(crate::i18n::tr("\u{25B6} Preview"))).on_hover_text(crate::i18n::tr("Plays this Audioscape from its first track, as it's set here, even when Audioscapes are off")).clicked() {
            state.want_preview = Some(None);
        }
        changed |= ui.checkbox(&mut music.shuffle, crate::i18n::tr("Shuffle")).on_hover_text(crate::i18n::tr("The next track is picked at random, every one before any again")).changed();
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Repeat:"));
            let words = |repeat: Repeat| match repeat {
                Repeat::None => crate::i18n::tr("Don't repeat"),
                Repeat::List => crate::i18n::tr("Repeat the list"),
                Repeat::Track => crate::i18n::tr("Repeat one track"),
            };
            let was = music.repeat();
            egui::ComboBox::from_id_salt("theme-audioscape-repeat").selected_text(words(was)).show_ui(ui, |ui| {
                for repeat in [Repeat::None, Repeat::List, Repeat::Track] {
                    if ui.selectable_label(was == repeat, words(repeat)).clicked() && was != repeat {
                        music.set_repeat(repeat);
                        changed = true;
                    }
                }
            }).response.on_hover_text(crate::i18n::tr("What happens when a track ends: the list starts again from the top, or the same track plays again"));
        });
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Volume for this Audioscape"));
            let mut volume = i32::from(music.volume);
            if ui.add(egui::Slider::new(&mut volume, 0..=100).suffix("%")).changed() {
                music.volume = volume as u8;
                changed = true;
            }
        });
        if !state.note.is_empty() {
            ui.colored_label(theme::rainbow_mistake(), &state.note);
        }
    }
    changed
}

#[cfg(test)]
#[path = "theme_music_host_tests.rs"]
mod tests;

/// How wide the player is, in points, and how big its picture is.
const PLAYER_WIDTH: f32 = 300.0;
const COVER_SIZE: f32 = 64.0;
/// How big the picture is made before it's shown (the screen may be sharper than the points).
const COVER_PIXELS: usize = 96;

/// The sizes of the buttons: the usual ones, the main one (play and pause), and the small ones for repeat and shuffle.
const BUTTON: egui::Vec2 = egui::vec2(56.0, 32.0);
const BIG_BUTTON: egui::Vec2 = egui::vec2(64.0, 36.0);
const SMALL_BUTTON: egui::Vec2 = egui::vec2(32.0, 24.0);

/// What a player button shows. They're drawn, not written in a font, so that they look the same everywhere.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Icon {
    Previous,
    Play,
    Pause,
    Next,
    Repeat(Repeat),
    Shuffle,
}

/// A solid triangle in a box, pointing left or right.
fn triangle(painter: &egui::Painter, at: egui::Rect, right: bool, colour: egui::Color32) {
    let (tip, base) = if right { (at.right(), at.left()) } else { (at.left(), at.right()) };
    painter.add(egui::Shape::convex_polygon(vec![egui::pos2(tip, at.center().y), egui::pos2(base, at.top()), egui::pos2(base, at.bottom())], colour, egui::Stroke::NONE));
}

/// The icon, drawn in the middle of `rect`.
fn paint_icon(painter: &egui::Painter, rect: egui::Rect, icon: Icon, colour: egui::Color32) {
    let c = rect.center();
    let stroke = egui::Stroke::new(1.6, colour);
    let bar = |x: f32, half_height: f32, width: f32| painter.rect_filled(egui::Rect::from_center_size(egui::pos2(x, c.y), egui::vec2(width, half_height * 2.0)), 1.0, colour);
    match icon {
        Icon::Previous => {
            bar(c.x - 7.0, 6.0, 2.5);
            triangle(painter, egui::Rect::from_center_size(egui::pos2(c.x + 1.5, c.y), egui::vec2(11.0, 12.0)), false, colour);
        }
        Icon::Next => {
            bar(c.x + 7.0, 6.0, 2.5);
            triangle(painter, egui::Rect::from_center_size(egui::pos2(c.x - 1.5, c.y), egui::vec2(11.0, 12.0)), true, colour);
        }
        Icon::Play => triangle(painter, egui::Rect::from_center_size(egui::pos2(c.x + 1.0, c.y), egui::vec2(12.0, 15.0)), true, colour),
        Icon::Pause => {
            bar(c.x - 4.0, 7.0, 4.0);
            bar(c.x + 4.0, 7.0, 4.0);
        }
        Icon::Repeat(mode) => {
            let (w, h) = (7.0, 4.0);
            // Round the loop clockwise, from the right side's top, ending in an arrowhead on the top edge.
            let path = [(w, -h + 2.0), (w, h - 2.0), (w - 2.0, h), (-w + 2.0, h), (-w, h - 2.0), (-w, -h + 2.0), (-w + 2.0, -h), (1.0, -h)];
            painter.add(egui::Shape::line(path.iter().map(|&(x, y)| egui::pos2(c.x + x, c.y + y)).collect(), stroke));
            painter.add(egui::Shape::convex_polygon(vec![egui::pos2(c.x + 1.0, c.y - h - 3.0), egui::pos2(c.x + 1.0, c.y - h + 3.0), egui::pos2(c.x + 5.0, c.y - h)], colour, egui::Stroke::NONE));
            if mode == Repeat::Track {
                // A small 1 in the middle: a stem with a flag.
                painter.line_segment([egui::pos2(c.x + 0.5, c.y - 2.0), egui::pos2(c.x + 0.5, c.y + 2.0)], stroke);
                painter.line_segment([egui::pos2(c.x - 1.5, c.y - 1.0), egui::pos2(c.x + 0.5, c.y - 2.0)], stroke);
            }
        }
        Icon::Shuffle => {
            // Two paths that cross: each runs in level, slants across the middle and runs out level to an arrowhead,
            // one from the top left to the bottom right and one from the bottom left to the top right.
            let (w, h) = (8.0, 4.5);
            let at = |x: f32, y: f32| egui::pos2(c.x + x, c.y + y);
            for from in [-h, h] {
                let to = -from;
                painter.add(egui::Shape::line(vec![at(-w, from), at(-w * 0.45, from), at(w * 0.3, to), at(w - 0.5, to)], stroke));
                // The arrowhead, a chevron pointing right.
                painter.add(egui::Shape::line(vec![at(w - 3.5, to - 3.0), at(w, to), at(w - 3.5, to + 3.0)], stroke));
            }
        }
    }
}

/// A button of a given size with a drawn icon on it. It has the theme's colours for hovering and pressing; the main
/// one is filled with the accent, and `on` shows a toggle that's on.
pub(super) fn transport_button(ui: &mut Ui, size: egui::Vec2, icon: Icon, main: bool, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = *ui.style().interact(&response);
        let (fill, stroke, colour) = if main {
            let accent = theme::accent();
            let fill = if response.is_pointer_button_down_on() { accent.gamma_multiply(0.7) } else if response.hovered() { accent.lerp_to_gamma(egui::Color32::WHITE, 0.2) } else { accent };
            (fill, egui::Stroke::NONE, theme::text())
        } else if on {
            (theme::selected(), egui::Stroke::new(1.0, theme::accent()), theme::accent())
        } else {
            let dim = matches!(icon, Icon::Repeat(Repeat::None));
            (visuals.weak_bg_fill, visuals.bg_stroke, if dim { theme::text_faint() } else { visuals.text_color() })
        };
        let fill = if on && (response.hovered() || response.is_pointer_button_down_on()) { visuals.bg_fill } else { fill };
        ui.painter().rect(rect, 6, fill, stroke, egui::StrokeKind::Inside);
        paint_icon(ui.painter(), rect, icon, colour);
    }
    response
}

/// Seconds as `1:23`, or `1:02:03` from an hour on.
pub(super) fn clock_of(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    let (h, m, s) = (whole / 3600, whole / 60 % 60, whole % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// The cover as a texture, made once for each track and kept for as long as it plays.
fn cover_texture(ctx: &Context, about: &crate::theme_audio::About) -> Option<egui::TextureHandle> {
    let picture = about.cover.as_ref()?;
    let key = egui::Id::unique("theme-music-cover");
    if let Some((file, texture)) = ctx.data(|d| d.get_temp::<(String, Option<egui::TextureHandle>)>(key))
        && file == about.file
    {
        return texture;
    }
    let texture = crate::cover_art::small(picture, COVER_PIXELS).map(|small| {
        let image = egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba);
        ctx.load_texture("theme-music-cover", image, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(key, (about.file.clone(), texture.clone())));
    texture
}

/// What's in the player: the track, where it's got to, the buttons (back, pause or play, next, with repeat and
/// shuffle either side), and the way to the Audioscape. Gives the act the person chose.
fn player(ui: &mut Ui, now: &crate::theme_audio::Now, paused: bool, repeat: Repeat, shuffle: bool, keep_playing: bool) -> Option<Act> {
    let mut chosen = None;
    let about = &now.about;
    ui.set_width(PLAYER_WIDTH);
    // The time is moving, so it's drawn again every now and then while the player is open.
    ui.ctx().request_repaint_after(Duration::from_millis(250));
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        // While the bar is dragged it shows the time it's at, and the track moves when it's let go.
        let drag = egui::Id::unique("theme-music-drag");
        let dragged: Option<f64> = ui.data(|d| d.get_temp(drag));
        let mut shown = dragged.unwrap_or(now.heard);
        if let Some(length) = about.seconds.filter(|l| *l > 0.0) {
            shown = shown.min(length);
        }
        // The cover, and beside it the title, the artist and the time, each cut short with … rather than wrapped.
        ui.horizontal_top(|ui| {
            if let Some(texture) = cover_texture(ui.ctx(), about) {
                ui.add(egui::Image::new((texture.id(), egui::vec2(COVER_SIZE, COVER_SIZE))).fit_to_exact_size(egui::vec2(COVER_SIZE, COVER_SIZE)));
            }
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(RichText::new(&about.title).strong()).truncate());
                if !about.artist.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&about.artist).color(theme::text_dim())).truncate());
                }
                let times = match about.seconds {
                    Some(length) => format!("{} / {}", clock_of(shown), clock_of(length)),
                    None => clock_of(shown),
                };
                ui.add(egui::Label::new(RichText::new(times).color(theme::text_faint()).small()).truncate());
            });
        });
        ui.add_space(4.0);
        if let Some(length) = about.seconds.filter(|l| *l > 0.0) {
            ui.spacing_mut().slider_width = ui.available_width();
            let bar = ui.add(egui::Slider::new(&mut shown, 0.0..=length).show_value(false).trailing_fill(true)).on_hover_text(crate::i18n::tr("Drag to go to another place in the track"));
            let held = bar.dragged() || bar.is_pointer_button_down_on();
            if bar.drag_stopped() || bar.clicked() || (bar.changed() && !held) {
                chosen = Some(Act::Seek((shown * 10.0).round() as u32));
                ui.data_mut(|d| d.remove::<f64>(drag));
            } else if held {
                ui.data_mut(|d| d.insert_temp(drag, shown));
            } else {
                ui.data_mut(|d| d.remove::<f64>(drag));
            }
        }
        // As tall as the biggest button from the start, so that every button is centred on the same line (a row grown
        // by its later buttons left the first one high).
        let width = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(width, BIG_BUTTON.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let sizes = [SMALL_BUTTON, BUTTON, BIG_BUTTON, BUTTON, SMALL_BUTTON];
            let row: f32 = sizes.iter().map(|s| s.x).sum::<f32>() + 4.0 * ui.spacing().item_spacing.x;
            ui.add_space(((ui.available_width() - row) / 2.0).max(0.0));
            let repeat_words = match repeat {
                Repeat::None => crate::i18n::tr("Not repeating. Click to repeat the list"),
                Repeat::List => crate::i18n::tr("Repeating the list. Click to repeat just this track"),
                Repeat::Track => crate::i18n::tr("Repeating this track. Click to stop repeating"),
            };
            let loop_button = transport_button(ui, SMALL_BUTTON, Icon::Repeat(repeat), false, false).on_hover_text(repeat_words);
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-theme-music-loop"), loop_button.rect));
            if loop_button.clicked() {
                chosen = Some(Act::LoopMode);
            }
            if transport_button(ui, BUTTON, Icon::Previous, false, false).on_hover_text(crate::i18n::tr("Back: to the start of the track, or near its start the track before")).clicked() {
                chosen = Some(Act::Previous);
            }
            let (icon, hint) = if paused { (Icon::Play, crate::i18n::tr("Play")) } else { (Icon::Pause, crate::i18n::tr("Pause")) };
            let pause = transport_button(ui, BIG_BUTTON, icon, true, false).on_hover_text(hint);
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-theme-music-pause"), pause.rect));
            if pause.clicked() {
                chosen = Some(Act::Pause);
            }
            if transport_button(ui, BUTTON, Icon::Next, false, false).on_hover_text(crate::i18n::tr("Next track")).clicked() {
                chosen = Some(Act::Next);
            }
            let shuffle_words = if shuffle { crate::i18n::tr("Shuffle is on. Click to play in the list's order") } else { crate::i18n::tr("Shuffle is off. Click to play in a random order") };
            let shuffle_button = transport_button(ui, SMALL_BUTTON, Icon::Shuffle, false, shuffle).on_hover_text(shuffle_words);
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-theme-music-shuffle"), shuffle_button.rect));
            if shuffle_button.clicked() {
                chosen = Some(Act::Shuffle);
            }
        });
        ui.add_space(4.0);
        // Settings' own switch, with its words, and kept as Settings keeps it. Changing tabs still changes the music as
        // the themes say.
        let mut pause_behind = !keep_playing;
        if ui.checkbox(&mut pause_behind, crate::i18n::tr("Pause when Limoniter isn't in front")).on_hover_text(crate::i18n::tr("The Audioscape waits, fading out, while another program's window is in front, and fades back in when you return")).changed() {
            chosen = Some(Act::KeepPlaying);
        }
        ui.separator();
        for (act, words) in [(Act::OpenSection, crate::i18n::tr("Open this theme's Audioscape")), (Act::TurnOff, crate::i18n::tr("Turn off Audioscapes"))] {
            if ui.button(words).clicked() {
                chosen = Some(act);
                ui.close();
            }
        }
    });
    chosen
}

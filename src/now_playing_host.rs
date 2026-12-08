//! Now playing, in the window: the strip at the right of the status bar showing what another program is playing, with
//! its buttons, and the courtesy that pauses that program's music while Limoniter makes a sound (see `now_playing`).

use super::Limoniter;
use super::theme_music_host::{Icon, transport_button};
use crate::now_playing::{Art, Backend, Command, Fixed, NowPlaying, POLL_EVERY, Track, clock, fake_from, system_backend};
use crate::one_sound::Kind;
use crate::theme;
use eframe::egui::{self, Context, RichText, Ui};
use std::time::{Duration, Instant};

/// A try of the strip without a program playing: "Title|Artist|Album|App".
const FAKE: &str = "LIMONITER_FAKE_NOW_PLAYING";

/// How wide the strip is with the title, with only the buttons, and what the buttons need.
const FULL_MIN: f32 = 300.0;
const BUTTONS_WIDTH: f32 = 3.0 * 24.0 + 2.0 * 6.0;
const TITLE_MAX: f32 = 280.0;
const COVER: f32 = 18.0;
/// What the status bar's own items at the right need, before the strip takes any room.
pub(super) const RESERVE: f32 = 640.0;

impl Limoniter {
    /// Each frame, with what's being heard from Limoniter: starts the polling when it's wanted, and pauses or resumes
    /// the other program's music.
    pub(super) fn now_playing_tick(&mut self, ctx: &Context, heard: &[Kind]) {
        let m = self.prefs.theme_music;
        if (m.now_playing || m.pause_others) && !self.now_playing.is_running() && !cfg!(test) {
            let wake = ctx.clone();
            let fake = std::env::var(FAKE).ok().filter(|s| !s.is_empty());
            let make = move || -> Box<dyn Backend> {
                match fake {
                    Some(setting) => Box::new(Fixed(fake_from(&setting))),
                    None => system_backend(),
                }
            };
            self.now_playing = NowPlaying::start(make, move || wake.request_repaint(), POLL_EVERY);
        }
        self.spotify_tick(ctx, heard);
        let mut other = self.now_playing.current();
        // Signed in to Spotify, its music is paused and played again through the Web API (more dependable than the
        // media session); other programs still go through the media session.
        let api_track = self.spotify.service.signed_in().then(|| self.spotify_track()).flatten();
        if self.spotify.service.signed_in() {
            if other.as_ref().is_some_and(|t| is_spotify(&t.app)) {
                other = None;
            }
            // The Audioscape that is a playlist pauses and plays by its own rule.
            let wanted = m.pause_others && !self.spotify.scape.active();
            if let Some(command) = self.spotify.courtesy.tick(Instant::now(), wanted, !heard.is_empty(), api_track.as_ref()) {
                self.spotify.service.send(match command {
                    Command::Pause => crate::spotify::Cmd::Pause,
                    _ => crate::spotify::Cmd::Resume,
                });
            }
        }
        if let Some(command) = self.courtesy.tick(Instant::now(), m.pause_others, !heard.is_empty(), other.as_ref()) {
            self.now_playing.send(command);
        }
        // While it holds the other program's music paused, the moment Limoniter falls silent has to be noticed.
        if self.courtesy.holding() || self.spotify.courtesy.holding() {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }

    /// The strip, added to a right-to-left row (so the first thing added is the farthest right): next, play or pause,
    /// back, the title and the cover. `reserve` is the room to leave for what else is in the row: with less than the
    /// full strip needs it shrinks to the buttons, then goes.
    pub(super) fn now_playing_strip(&self, ui: &mut Ui, reserve: f32) {
        let before = ui.available_width();
        self.now_playing_items(ui, reserve);
        // A gap between the strip and what's next to it.
        if ui.available_width() < before {
            ui.add_space(12.0);
        }
    }

    /// What the strip shows: Spotify's own state through the Web API when signed in (unless another program is the one
    /// playing), else the system's session. True if it's Spotify's.
    pub(super) fn strip_track(&self) -> Option<(Track, bool)> {
        let system = self.now_playing.current();
        match (self.spotify_track(), system) {
            (Some(own), Some(other)) if !is_spotify(&other.app) && other.playing && !own.playing => Some((other, false)),
            (Some(own), _) => Some((own, true)),
            (None, other) => other.map(|t| (t, false)),
        }
    }

    fn strip_send(&self, via_api: bool, command: Command) {
        if !via_api {
            self.now_playing.send(command);
            return;
        }
        self.spotify.service.send(match command {
            Command::Play => crate::spotify::Cmd::Resume,
            Command::Pause => crate::spotify::Cmd::Pause,
            Command::Next => crate::spotify::Cmd::Next,
            Command::Previous => crate::spotify::Cmd::Previous,
        });
    }

    fn now_playing_items(&self, ui: &mut Ui, reserve: f32) {
        if !self.prefs.theme_music.now_playing {
            return;
        }
        let Some((track, via_api)) = self.strip_track() else { return };
        let room = ui.available_width() - reserve;
        if room < BUTTONS_WIDTH {
            return;
        }
        let small = egui::vec2(24.0, 18.0);
        let app = if track.app.is_empty() { crate::i18n::tr("Another program").to_string() } else { track.app.clone() };
        ui.spacing_mut().item_spacing.x = 6.0;
        let next = transport_button(ui, small, Icon::Next, false, false).on_hover_text(crate::i18n::tf!("Next track in {app}"));
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-now-playing-next"), next.rect));
        if next.clicked() {
            self.strip_send(via_api, Command::Next);
        }
        let (icon, words) = if track.playing { (Icon::Pause, crate::i18n::tf!("Pause {app}")) } else { (Icon::Play, crate::i18n::tf!("Play {app}")) };
        let play = transport_button(ui, small, icon, false, false).on_hover_text(words);
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-now-playing-play"), play.rect));
        if play.clicked() {
            self.strip_send(via_api, if track.playing { Command::Pause } else { Command::Play });
        }
        let back = transport_button(ui, small, Icon::Previous, false, false).on_hover_text(crate::i18n::tf!("Previous track in {app}"));
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-now-playing-back"), back.rect));
        if back.clicked() {
            self.strip_send(via_api, Command::Previous);
        }
        if room < FULL_MIN || track.line().is_empty() {
            return;
        }
        let title_room = (room - BUTTONS_WIDTH - COVER - 24.0).clamp(40.0, TITLE_MAX);
        let line = egui::Label::new(RichText::new(track.line()).color(if track.playing { theme::text() } else { theme::text_faint() })).truncate().sense(egui::Sense::click());
        let shown = ui.scope(|ui| {
            ui.set_max_width(title_room);
            ui.add(line)
        });
        let title = shown.inner.on_hover_text(crate::i18n::tf!("Playing in {app}. Click for more")).on_hover_cursor(egui::CursorIcon::PointingHand);
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("test-now-playing-title"), title.rect));
        crate::fit::popup_above(&title, |ui| about_track(ui, &track, &app));
        if let Some(texture) = cover_texture(ui.ctx(), &track) {
            ui.add(egui::Image::new((texture.id(), egui::vec2(COVER, COVER))).fit_to_exact_size(egui::vec2(COVER, COVER)));
        }
    }
}

/// Whether a program's name is Spotify's.
pub(super) fn is_spotify(app: &str) -> bool {
    app.to_lowercase().contains("spotify")
}

/// The popup: the album and the place in the track, and whose it is.
fn about_track(ui: &mut Ui, track: &Track, app: &str) {
    // The time moves, so it's drawn again every now and then while this is open.
    ui.ctx().request_repaint_after(Duration::from_millis(500));
    ui.set_min_width(220.0);
    ui.label(RichText::new(&track.title).strong());
    if !track.artist.is_empty() {
        ui.label(RichText::new(&track.artist).color(theme::text_dim()));
    }
    if !track.album.is_empty() {
        ui.label(crate::i18n::tf!("Album: {}", track.album));
    }
    match (track.position, track.length) {
        (Some(at), Some(of)) => {
            ui.label(RichText::new(format!("{} / {}", clock(at), clock(of))).color(theme::text_faint()));
        }
        (Some(at), None) => {
            ui.label(RichText::new(clock(at)).color(theme::text_faint()));
        }
        _ => {}
    }
    ui.label(RichText::new(crate::i18n::tf!("Playing in {app}")).color(theme::text_faint()));
}

/// The cover as a texture, made once for each picture and kept for as long as it's shown.
fn cover_texture(ctx: &Context, track: &Track) -> Option<egui::TextureHandle> {
    let cover = track.cover.as_ref()?;
    let Art::Pixels([w, h], rgba) = &cover.art else { return None };
    if *w == 0 || *h == 0 || rgba.len() < w * h * 4 {
        return None;
    }
    let slot = egui::Id::unique("now-playing-cover");
    if let Some((key, texture)) = ctx.data(|d| d.get_temp::<(String, egui::TextureHandle)>(slot))
        && key == cover.key
    {
        return Some(texture);
    }
    let texture = ctx.load_texture("now-playing-cover", egui::ColorImage::from_rgba_unmultiplied([*w, *h], rgba), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(slot, (cover.key.clone(), texture.clone())));
    Some(texture)
}

#[cfg(test)]
#[path = "now_playing_host_tests.rs"]
mod tests;

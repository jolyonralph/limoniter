//! The hidden About intro in the window (see `about_sae`): S A E typed in the About box switches it on and off, with
//! its music; closing the box ends it. The music is the built-in MP3, streamed through the music player, and the
//! picture follows its play position. With no sound device the intro runs on a clock of its own.

use super::Limoniter;
use super::music_host::{Music, PREVIEW};
use crate::about_sae::{self, Levels, Trigger};
use eframe::egui::Context;

#[derive(Default)]
pub(super) struct AboutSae {
    trigger: Trigger,
    /// Whether the SAE intro is the one shown.
    pub on: bool,
    pub music: Option<Music>,
    /// When it started, by the window's clock, for when there is no music to follow.
    started: f64,
    /// When the usual intro began to fade out, after S A E; the SAE intro starts when the fade is over.
    fade_from: Option<f64>,
    /// A picture's fade, held part-way (0 to 1).
    pub frozen_fade: Option<f32>,
    /// Whether the music has no speakers (a picture, a test): its levels are then made up from the position.
    silent: bool,
    /// The equaliser's levels, and when they were last updated (by the window's clock).
    levels: Levels,
    levels_at: Option<f64>,
    /// S U N O was typed: the window opens the songs as tabs (see the "Easter egg" notes in `about_sae`).
    pub songs_asked: bool,
}

impl AboutSae {
    /// Where the intro is, in seconds since it started, counting every song: the lengths of the songs that have
    /// finished (each added as it ends, so it stays exact) plus the position in the one playing, or the clock's if
    /// there's no music.
    pub fn position(&self, now: f64) -> Option<f64> {
        self.on.then(|| match &self.music {
            Some(music) => about_sae::seconds_before(music.songs_finished()) + music.state().0,
            None => now - self.started,
        })
    }

    /// The position and the equaliser's levels for this frame. The levels are taken from the music's tap (what it has
    /// just played), rising at once and falling smoothly; with no sound to listen to they are made up from the position.
    pub fn look(&mut self, now: f64) -> Option<(f64, Levels)> {
        let position = self.position(now)?;
        let heard = self.music.as_ref().and_then(|m| m.tap_samples()).filter(|(samples, _)| samples.iter().any(|s| *s != 0.0) || !self.silent);
        match heard {
            Some((samples, rate)) => {
                let dt = self.levels_at.map_or(1.0 / 60.0, |at| (now - at).clamp(0.0, 0.1)) as f32;
                self.levels.update(&about_sae::bands(&samples, rate.max(8000)), dt);
                self.levels_at = Some(now);
            }
            None => {
                self.levels_at = None;
                return Some((position, about_sae::made_up_levels(position)));
            }
        }
        Some((position, self.levels))
    }

    /// How far the usual intro has faded to black, from 0 (not at all) to 1; None when it isn't fading.
    pub fn fade(&self, now: f64) -> Option<f32> {
        self.frozen_fade.or_else(|| self.fade_from.map(|from| (((now - from) / about_sae::FADE_OUT_SECONDS) as f32).clamp(0.0, 1.0)))
    }

    /// Each frame the box is open: when the fade is over the SAE intro and its music begin.
    pub fn advance(&mut self, now: f64, silent: bool) {
        if let Some(from) = self.fade_from
            && now - from >= about_sae::FADE_OUT_SECONDS
        {
            self.fade_from = None;
            self.start(now, silent);
        }
    }

    /// Looks for S A E typed in the About box: the usual intro starts to fade out, or the intro is switched off.
    pub fn keys(&mut self, ctx: &Context) {
        match self.trigger.feed(ctx, false) {
            Some(about_sae::Word::Sae) => {
                if self.on || self.fade_from.is_some() {
                    // Typed again: back to the usual intro, from wherever it is.
                    self.off();
                } else {
                    self.fade_from = Some(ctx.input(|i| i.time));
                }
            }
            Some(about_sae::Word::Suno) => self.songs_asked = true,
            None => {}
        }
    }

    pub fn start(&mut self, now: f64, silent: bool) {
        self.on = true;
        self.started = now;
        self.silent = cfg!(test) || silent;
        self.levels = Levels::default();
        self.levels_at = None;
        // A test has no speakers either.
        // The songs one after another and a silence, round and round, as one stream.
        let songs: Vec<(&[u8], &str)> = about_sae::SONGS.iter().map(|s| (s.bytes, s.file)).collect();
        // The intro goes on without sound, on its own clock, if there is none to be had.
        self.music = Music::start_queue(PREVIEW, &songs, about_sae::GAP_SECONDS, cfg!(test) || silent).ok();
    }

    pub fn off(&mut self) {
        self.on = false;
        self.fade_from = None;
        self.frozen_fade = None;
        self.music = None;
    }
}

impl Limoniter {
    /// Each frame: the About box being gone puts the intro and its music away.
    pub(super) fn about_sae_tick(&mut self) {
        // S U N O in the About box: the two songs as new tabs, for the person to save as they wish.
        if std::mem::take(&mut self.about_sae.songs_asked) {
            for song in &crate::about_sae::SONGS {
                self.open_bytes_as_new(&format!("{}.mp3", song.title), song.bytes.to_vec());
            }
        }
        if (self.about_sae.on || self.about_sae.fade(0.0).is_some()) && !matches!(self.dialog, super::Dialog::About { .. }) {
            self.about_sae.off();
        }
    }
}

#[cfg(test)]
#[path = "about_sae_host_tests.rs"]
mod tests;

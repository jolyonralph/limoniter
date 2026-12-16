//! The display over music in the preview: the Decade slider's looks, and the 1980s look's text spectrum. It keeps the
//! levels and what the looks carry from frame to frame, is given the latest sound each frame, and draws the strip.
//! The preview's own player has one; so does the preview of a file that is playing in another player (LimAmp, the
//! tracker, the sound editor), fed from that player's sound, so the same track looks the same wherever it plays.

use crate::decade_display::{Action, Controls, Decade, Inputs, State};
use crate::text_spectrum::Smoothed;
use eframe::egui::{self, RichText, Ui};

/// The display's levels and looks.
pub(super) struct Display {
    /// The text spectrum's levels, smoothed, for the whole sound (or its left channel, when split).
    pub(super) whole_levels: Smoothed,
    /// The right channel's, and whether the sound is shown split in two (a stereo one), not across the whole width.
    pub(super) right_levels: Smoothed,
    pub(super) split: bool,
    /// How many characters wide the spectrum is: as wide as the position bar, as last drawn.
    pub(super) columns: usize,
    /// The latest sound, left and right, for the looks (the scope, the waveform, the meters).
    pub(super) recent: [Vec<f32>; 2],
    /// What those looks keep from frame to frame (see `decade_display`).
    pub(super) looks: State,
    /// For looking at only (the Auto DJ tab): no links or controls on any look, and nothing answers the pointer.
    pub(super) display_only: bool,
}

impl Default for Display {
    fn default() -> Self {
        Display { whole_levels: Smoothed::default(), right_levels: Smoothed::default(), split: false, columns: crate::text_spectrum::WIDE_BANDS, recent: Default::default(), looks: State::default(), display_only: false }
    }
}

/// What the 1980s look's links asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Eighties {
    Restart,
    Stop,
    Play,
    Pause,
    Screen,
}

/// What a drawing of the display asked for: the looks' own controls, and the 1980s look's links.
#[derive(Default)]
pub(super) struct Asked {
    pub(super) actions: Vec<Action>,
    pub(super) eighties: Option<Eighties>,
}

impl Display {
    /// Works the levels from the latest sound (`left` and `right`, up to `limamp_vis::TAP_FRAMES` of each; empty when
    /// nothing plays, so they fall) and moves the chosen look on. `mixed_by_window`: no speakers (a picture), the
    /// window mixing a frame's worth each frame.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update(&mut self, left: Vec<f32>, right: Vec<f32>, rate: u32, moving: bool, decade: Decade, controls: &Controls, mixed_by_window: bool) {
        use crate::text_spectrum::{bands, is_mono, widths};
        let (wide_bands, side_bands) = widths(self.columns);
        let loud = |samples: &[f32]| samples.iter().any(|s| s.abs() > 1e-4);
        // The looks other than text are given more of the latest sound than the FFT's 1024 samples (the waveform and
        // the meters look further back); the FFT takes the last of it.
        let (l, r) = (&left[left.len().saturating_sub(1024)..], &right[right.len().saturating_sub(1024)..]);
        if loud(l) || loud(r) {
            self.split = !is_mono(l, r);
        }
        if self.split {
            let (lb, rb) = if loud(l) || loud(r) { (bands(l, rate, side_bands), bands(r, rate, side_bands)) } else { (Vec::new(), Vec::new()) };
            self.whole_levels.update(&lb, side_bands);
            self.right_levels.update(&rb, side_bands);
        } else {
            let mixed: Vec<f32> = l.iter().zip(r).map(|(a, b)| (a + b) * 0.5).collect();
            let now = if loud(&mixed) { bands(&mixed, rate, wide_bands) } else { Vec::new() };
            self.whole_levels.update(&now, wide_bands);
            self.right_levels.update(&[], side_bands);
        }
        self.recent = [left, right];
        let dt = self.looks.tick(mixed_by_window);
        let inputs = Inputs { bands: [&self.whole_levels, if self.split { &self.right_levels } else { &self.whole_levels }], samples: [&self.recent[0], &self.recent[1]], rate, playing: moving };
        self.looks.advance(decade, &inputs, controls, dt);
    }

    /// Whether it's still moving by itself (bars falling, a look settling), so the window should be drawn again soon.
    pub(super) fn settling(&self, decade: Decade) -> bool {
        !self.whole_levels.is_still() || !self.right_levels.is_still() || self.looks.settling(decade)
    }

    /// Draws the strip, as wide as the position bar above it. `ended`: the sound has played to its end. `crt`: the
    /// 1980s look's screen (colour, green, amber); `scope`: the 1990s look's scope rather than bars.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, ui: &mut Ui, decade: Decade, rate: u32, moving: bool, controls: &Controls, ended: bool, crt: u8, scope: bool) -> Asked {
        let mut asked = Asked::default();
        let font = egui::FontId::monospace(12.0);
        // As wide as the position bar above it, in characters: the bands are worked out for that width whichever
        // decade it's drawn as, so every look is drawn from the same sound.
        let char_width = ui.ctx().fonts_mut(|f| f.glyph_width(&font, '#')).max(1.0);
        // (A picture can ask for a narrower strip, to show a look as it is in a narrow preview.)
        let narrowest = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::unique(super::music_host::STRIP_WIDTH)));
        let width = (ui.available_width() - 16.0).max(80.0).min(narrowest.unwrap_or(f32::MAX));
        self.columns = (width / char_width).floor() as usize;
        if decade == Decade::Eighties {
            let (rows, still) = if self.split {
                (crate::text_spectrum::stereo_rows(&self.whole_levels, &self.right_levels), self.whole_levels.is_still() && self.right_levels.is_still())
            } else {
                (crate::text_spectrum::rows(&self.whole_levels.levels, &self.whole_levels.peaks), self.whole_levels.is_still())
            };
            let hover = if self.split { crate::i18n::tr("The sound's spectrum: the left channel, then the right") } else { crate::i18n::tr("The sound's spectrum") };
            // A green or amber screen is a monochrome one: black glass, the phosphor's own colour, and the orange and
            // red bands in darker shades of it.
            let phosphor = |row: usize, still: bool| -> egui::Color32 {
                let shades = match crt {
                    1 => [egui::Color32::from_rgb(0x1f, 0x8a, 0x34), egui::Color32::from_rgb(0x2c, 0xba, 0x48), egui::Color32::from_rgb(0x46, 0xff, 0x6a)],
                    _ => [egui::Color32::from_rgb(0x8f, 0x5c, 0x00), egui::Color32::from_rgb(0xc4, 0x80, 0x00), egui::Color32::from_rgb(0xff, 0xb3, 0x1a)],
                };
                if still {
                    return shades[0];
                }
                // ROW_COLOURS from the top: red, orange, green, green.
                match crate::text_spectrum::ROW_COLOURS[row] {
                    0 => shades[0],
                    1 => shades[1],
                    _ => shades[2],
                }
            };
            // Every screen is the same black glass, so changing it doesn't move anything: the colour one keeps the
            // bands' own colours (a quiet grey at silence) and white links.
            let text_colour = |row: usize, still: bool| if crt == 0 { if still { egui::Color32::from_gray(0x5a) } else { [egui::Color32::from_rgb(0xff, 0x45, 0x3a), egui::Color32::from_rgb(0xff, 0xa2, 0x1f), egui::Color32::from_rgb(0x45, 0xe0, 0x5f)][(crate::text_spectrum::ROW_COLOURS[row] as usize).min(2)] } } else { phosphor(row, still) };
            let link_colour = if crt == 0 { egui::Color32::from_gray(0xf2) } else { phosphor(3, false) };
            let glass = egui::Color32::from_rgb(0x06, 0x08, 0x06);
            egui::Frame::new().fill(glass).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (row, text) in rows.into_iter().enumerate() {
                    ui.label(RichText::new(text).font(font.clone()).color(text_colour(row, still))).on_hover_text(hover);
                }
                // Text-mode links under the bands, as a 1980s screen's menu line was (not for looking at only).
                if self.display_only {
                    return;
                }
                ui.add_space(4.0);
                // Stopped is paused back at the start (what STOP does), or the end reached; paused is held anywhere
                // else, where PAUSE carries on from.
                let stopped = ended || (controls.paused && controls.time < 0.05);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let link = |ui: &mut Ui, word: &str, lit: bool, tip: &str| -> bool {
                        let label = format!("[ {word} ]");
                        // Lit (inverse video) while it's the state it names, as PAUSE is while paused.
                        let text = if lit { RichText::new(label).font(font.clone()).color(egui::Color32::BLACK).background_color(link_colour) } else { RichText::new(label).font(font.clone()).color(link_colour) };
                        ui.add(egui::Label::new(text).selectable(false).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::tr(tip)).clicked()
                    };
                    if link(ui, "RESTART", false, "Play from the start") {
                        asked.eighties = Some(Eighties::Restart);
                    }
                    if !stopped {
                        if link(ui, "STOP", false, "Stop, back at the start") {
                            asked.eighties = Some(Eighties::Stop);
                        }
                    } else if link(ui, "PLAY", false, "Play from the start") {
                        asked.eighties = Some(Eighties::Play);
                    }
                    // Stopped, there's nothing to pause.
                    if link(ui, "PAUSE", controls.paused && !stopped, "Pause where it is, and again to carry on from there") && !stopped {
                        asked.eighties = Some(Eighties::Pause);
                    }
                    let screen = ["COLOUR CRT", "GREEN CRT", "AMBER CRT"][crt.min(2) as usize];
                    if link(ui, screen, false, "The screen: colour, green or amber") {
                        asked.eighties = Some(Eighties::Screen);
                    }
                });
            });
        } else {
            // The same strip the text's four rows take. (The 1970s look's whole deck makes it taller, when there's
            // room.)
            let usual = (ui.ctx().fonts_mut(|f| f.row_height(&font)) * crate::text_spectrum::ROWS as f32).max(56.0);
            let height = if self.display_only { crate::decade_display::display_only_height(decade, width, usual) } else { crate::decade_display::strip_height(decade, width, usual, ui.available_height()) };
            let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(super::music_host::DECADE_STRIP), rect));
            // What the looks are given: each channel's bands (the whole sound's for both, when it's mono), the latest
            // sound, and whether it's playing.
            let inputs = Inputs { bands: [&self.whole_levels, if self.split { &self.right_levels } else { &self.whole_levels }], samples: [&self.recent[0], &self.recent[1]], rate, playing: moving };
            let shown = if self.display_only { self.looks.show_display_only(ui, rect, decade, &inputs, controls) } else { self.looks.show(ui, rect, decade, &inputs, controls) };
            // The strip's own tooltip, unless the pointer is on one of the look's controls, which have their own.
            if !shown.over_control {
                response.on_hover_text(decade.hover(scope));
            }
            asked.actions = shown.actions;
        }
        asked
    }
}

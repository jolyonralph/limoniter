//! A picture that moves, played in a preview: the clock, the buttons under it, and the chequered back where it's
//! see-through. What it plays is anything that's [`Moving`]: GIFs now (`gif::Composer`), with room for animated PNG
//! and WebP.
//!
//! Frames are put together on a thread of the player's own, one ahead of the one shown, so a big animation doesn't
//! hold the window up. The window is only asked to draw again when the next frame is due, and only by a player that's
//! playing and in sight.

use crate::i18n::{tf, tr};
use eframe::egui::{self, Color32, Rect, RichText, Ui, pos2, vec2};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// An animation that can be drawn frame by frame.
pub trait Moving: Send {
    fn size(&self) -> (usize, usize);
    /// How long each frame is shown, in thousandths of a second, as it's played.
    fn times(&self) -> Vec<u32>;
    /// How many times it plays through; None goes round for ever.
    fn rounds(&self) -> Option<u32>;
    /// The whole picture at this frame: red, green, blue and alpha, row by row from the top.
    fn draw(&mut self, frame: usize) -> &[u8];
    /// What's wrong with the file, as far as has been found.
    fn trouble(&self) -> Option<String>;
}

/// The speeds it can be played at.
pub const SPEEDS: [f32; 6] = [0.1, 0.25, 0.5, 1.0, 2.0, 4.0];

/// The sizes it can be shown at; 0 is as large as fits.
pub const ZOOMS: [f32; 8] = [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];

/// A frame the thread has made.
struct Made {
    frame: usize,
    rgba: Arc<Vec<u8>>,
    trouble: Option<String>,
}

pub struct Player {
    size: (usize, usize),
    times: Vec<u32>,
    rounds: Option<u32>,
    /// The frame that's shown, or will be as soon as it's ready.
    pub frame: usize,
    /// How many times it has played through.
    round: u32,
    pub playing: bool,
    pub speed: f32,
    zoom: f32,
    /// When the next frame is due, by the window's clock; None until the one before is on the screen.
    due: Option<f64>,
    ask: Sender<usize>,
    made: Receiver<Made>,
    /// The frames asked for and not yet here.
    asked: Vec<usize>,
    /// The frame after the one shown, ready.
    ahead: Option<Made>,
    /// The frame on the graphics card, and its pixels.
    shown: Option<Made>,
    texture: egui::TextureHandle,
    texture_options: egui::TextureOptions,
    pub trouble: Option<String>,
    /// The first and last frames played, both included; None plays them all. Any frame can still be gone to.
    pub clip: Option<(usize, usize)>,
    /// Whoever shows it draws a line of its own in place of the slider.
    pub own_line: bool,
    /// Which way up it's shown.
    pub turn: crate::picture_turn::Turn,
}

pub fn options(smooth: bool) -> egui::TextureOptions {
    let magnification = if smooth { egui::TextureFilter::Linear } else { egui::TextureFilter::Nearest };
    egui::TextureOptions { magnification, minification: egui::TextureFilter::Linear, ..egui::TextureOptions::default() }
}

impl Player {
    pub fn new(ctx: &egui::Context, mut moving: Box<dyn Moving>) -> Player {
        let (size, times, rounds) = (moving.size(), moving.times(), moving.rounds());
        let (ask, asks) = channel::<usize>();
        let (send, made) = channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            while let Ok(mut frame) = asks.recv() {
                // Dragging the slider asks for many: only the last matters.
                while let Ok(later) = asks.try_recv() {
                    frame = later;
                }
                let rgba = Arc::new(moving.draw(frame).to_vec());
                if send.send(Made { frame, rgba, trouble: moving.trouble() }).is_err() {
                    return;
                }
                wake.request_repaint();
            }
        });
        let texture = ctx.load_texture("moving-picture", egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]), options(false));
        let playing = times.len() > 1;
        let mut player = Player { size, times, rounds, frame: 0, round: 0, playing, speed: 1.0, zoom: 0.0, due: None, ask, made, asked: Vec::new(), ahead: None, shown: None, texture, texture_options: options(false), trouble: None, clip: None, own_line: false, turn: Default::default() };
        player.want(0);
        player
    }

    pub fn count(&self) -> usize {
        self.times.len()
    }

    pub fn moves(&self) -> bool {
        self.count() > 1
    }

    /// The frame on the screen, and its pixels.
    pub fn pixels(&self) -> Option<(usize, Arc<Vec<u8>>)> {
        self.shown.as_ref().map(|m| (m.frame, m.rgba.clone()))
    }

    fn want(&mut self, frame: usize) {
        if self.asked.last() != Some(&frame) {
            self.asked.push(frame);
            let _ = self.ask.send(frame);
        }
    }

    /// Takes in the frames that are ready.
    fn take(&mut self, made: Made) {
        // Anything asked for before this one was passed over.
        if let Some(at) = self.asked.iter().position(|&n| n == made.frame) {
            self.asked.drain(..=at);
        }
        if made.trouble.is_some() {
            self.trouble.clone_from(&made.trouble);
        }
        self.ahead = Some(made);
    }

    /// The first and last frames played.
    fn ends(&self) -> (usize, usize) {
        self.clip.unwrap_or((0, self.count() - 1))
    }

    /// Shows another frame, and stands still there.
    pub fn go_to(&mut self, frame: usize) {
        self.playing = false;
        self.due = None;
        self.frame = frame.min(self.count() - 1);
    }

    /// Whether it has played as many times as the file says, and stopped at the end.
    pub fn finished(&self) -> bool {
        !self.playing && self.rounds.is_some_and(|rounds| self.round >= rounds) && self.frame == self.ends().1
    }

    /// Plays on from here; or, if it has come to the end, round again from the start.
    pub fn play(&mut self) {
        let (first, last) = self.ends();
        if self.finished() || !(first..=last).contains(&self.frame) || (self.frame == last && self.rounds.is_some_and(|rounds| self.round + 1 >= rounds)) {
            (self.frame, self.round) = (first, 0);
        }
        self.playing = self.moves();
        self.due = None;
    }

    fn next(&self) -> usize {
        let (first, last) = self.ends();
        if (first..last).contains(&self.frame) { self.frame + 1 } else { first }
    }

    /// Moves the clock on to `now`. Returns how long until the window needs drawing again, if it does.
    pub fn tick(&mut self, now: f64) -> Option<f64> {
        while let Ok(made) = self.made.try_recv() {
            self.take(made);
        }
        if self.playing
            && let Some(due) = self.due
            && now >= due
        {
            let last = self.frame == self.ends().1;
            if last && self.rounds.is_some_and(|rounds| self.round + 1 >= rounds) {
                // Played as often as it says: it stays on its last frame.
                self.round += 1;
                self.playing = false;
                self.due = None;
            } else if self.ahead.as_ref().is_some_and(|m| m.frame == self.next()) {
                self.round += u32::from(last);
                self.frame = self.next();
                // In time with the one before, unless it has fallen well behind (it was out of sight).
                let from = if now - due > 0.25 { now } else { due };
                self.due = Some(from + self.time());
            }
        }
        // The frame wanted goes on the graphics card once it's here.
        if self.shown.as_ref().is_none_or(|m| m.frame != self.frame) {
            match self.ahead.take() {
                Some(made) if made.frame == self.frame => {
                    let image = egui::ColorImage::from_rgba_unmultiplied([self.size.0, self.size.1], &made.rgba);
                    self.texture.set(image, self.texture_options);
                    self.shown = Some(made);
                }
                other => {
                    self.ahead = other;
                    self.want(self.frame);
                    return None;
                }
            }
        }
        if !self.playing {
            return None;
        }
        let time = self.time();
        let due = *self.due.get_or_insert(now + time);
        let next = self.next();
        if self.ahead.as_ref().is_none_or(|m| m.frame != next) {
            self.want(next);
            if now >= due {
                // Late: the thread asks for the window when it's ready.
                return None;
            }
        }
        Some((due - now).max(0.0))
    }

    /// The seconds the frame now shown is shown for.
    fn time(&self) -> f64 {
        f64::from(self.times[self.frame]) / 1000.0 / f64::from(self.speed)
    }

    /// Smooth or sharp when it's drawn larger.
    pub fn set_smooth(&mut self, smooth: bool) {
        let wanted = options(smooth);
        if wanted != self.texture_options {
            self.texture_options = wanted;
            if let Some(made) = &self.shown {
                self.texture.set(egui::ColorImage::from_rgba_unmultiplied([self.size.0, self.size.1], &made.rgba), wanted);
            }
        }
    }

    /// Draws the picture in `rect` as it is now, and sees to its being drawn again when that's needed: never when
    /// it's paused, still, or out of sight.
    pub fn paint(&mut self, ui: &Ui, rect: Rect) {
        let (now, minimised) = ui.input(|i| (i.time, i.viewport().minimized == Some(true)));
        if minimised || !ui.is_rect_visible(rect) {
            return;
        }
        if let Some(wait) = self.tick(now) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        if self.shown.is_some() {
            self.turn.paint(ui.painter(), self.texture.id(), rect);
        }
    }

    /// Play or pause, a step each way, the slider, where it is, and the speed. `zooming` adds the size it's shown at.
    pub fn controls(&mut self, ui: &mut Ui, zooming: bool) {
        if self.moves() {
            ui.horizontal(|ui| {
                let (sign, words, hint) = if self.playing {
                    ("\u{23F8}", tr("Pause"), tr("Pause the animation"))
                } else if self.finished() {
                    ("\u{21BB}", tr("Play again"), tr("It has played as many times as it says: play it again from the start"))
                } else {
                    ("\u{25B6}", tr("Play"), tr("Play the animation"))
                };
                if ui.button(format!("{sign} {words}")).on_hover_text(hint).clicked() {
                    if self.playing { self.go_to(self.frame) } else { self.play() }
                }
                if crate::access::called(ui.button("\u{23F4}"), "The frame before").on_hover_text(tr("The frame before")).clicked() {
                    self.go_to(if self.frame == 0 { self.count() - 1 } else { self.frame - 1 });
                }
                if crate::access::called(ui.button("\u{23F5}"), "The next frame").on_hover_text(tr("The next frame")).clicked() {
                    self.go_to((self.frame + 1) % self.count());
                }
                if self.own_line {
                    return;
                }
                let mut at = self.frame + 1;
                ui.spacing_mut().slider_width = (ui.available_width() - 12.0).clamp(60.0, 360.0);
                let slider = ui.add(egui::Slider::new(&mut at, 1..=self.count()).show_value(false));
                if crate::access::called(slider, "Frame").changed() {
                    self.go_to(at - 1);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if self.moves() {
                egui::ComboBox::from_id_salt("moving-speed").width(70.0).selected_text(speed_text(self.speed)).show_ui(ui, |ui| {
                    for speed in SPEEDS {
                        if ui.selectable_label(self.speed == speed, speed_text(speed)).clicked() {
                            // The frame that's on runs its time over again at the new speed.
                            (self.speed, self.due) = (speed, None);
                        }
                    }
                }).response.on_hover_text(tr("How fast it's played"));
            }
            if zooming {
                egui::ComboBox::from_id_salt("moving-zoom").width(70.0).selected_text(zoom_text(self.zoom)).show_ui(ui, |ui| {
                    for zoom in ZOOMS {
                        ui.selectable_value(&mut self.zoom, zoom, zoom_text(zoom));
                    }
                }).response.on_hover_text(tr("The size it's shown at"));
            }
            if self.moves() {
                ui.label(RichText::new(self.place()).color(crate::theme::text_dim()).size(12.5));
            }
        });
    }

    /// Where it is, in words.
    fn place(&self) -> String {
        let (frame, count, time) = (self.frame + 1, self.count(), self.times[self.frame]);
        let before: u64 = self.times[..self.frame].iter().map(|t| u64::from(*t)).sum();
        let whole: u64 = self.times.iter().map(|t| u64::from(*t)).sum();
        let seconds = |ms: u64| format!("{:.2}", ms as f64 / 1000.0);
        tf!("Frame {frame} of {count}, {time} ms \u{B7} {} of {} s", seconds(before), seconds(whole))
    }

    fn turned_size(&self) -> egui::Vec2 {
        self.turn.size(vec2(self.size.0 as f32, self.size.1 as f32))
    }

    /// How big to draw it in this much room.
    fn scale(&self, room: egui::Vec2) -> f32 {
        if self.zoom > 0.0 {
            return self.zoom;
        }
        let size = self.turned_size();
        let fit = (room.x / size.x).min(room.y / size.y);
        if fit >= 1.0 { fit.floor() } else { fit }
    }

    /// The picture as a preview shows it: on a chequered back, as large as fits in `room` or at the size chosen, with
    /// bars to move about when that's larger.
    pub fn view(&mut self, ui: &mut Ui, room: egui::Vec2) {
        let size = self.turned_size() * self.scale(room);
        let mut draw = |ui: &mut Ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            chequers(ui.painter(), rect);
            self.paint(ui, rect);
        };
        if size.x <= room.x + 0.5 && size.y <= room.y + 0.5 {
            ui.vertical_centered(draw);
        } else {
            egui::ScrollArea::both().id_salt("moving-scroll").max_width(room.x).max_height(room.y).show(ui, |ui| draw(ui));
        }
    }

    /// Waits for the thread, for tests: the frame wanted is on the screen after this.
    #[cfg(test)]
    pub fn settle(&mut self, now: f64) {
        for _ in 0..1000 {
            self.tick(now);
            if self.shown.as_ref().is_some_and(|m| m.frame == self.frame) && self.asked.is_empty() {
                self.tick(now);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the frame never came");
    }
}

pub fn speed_text(speed: f32) -> String {
    format!("{speed}\u{D7}")
}

pub fn zoom_text(zoom: f32) -> String {
    if zoom == 0.0 { tr("Fit").to_string() } else { format!("{}%", zoom * 100.0) }
}

/// The grey chequers that show through where a picture is see-through, in squares of 8.
pub fn chequers(painter: &egui::Painter, rect: Rect) {
    const SIDE: f32 = 8.0;
    let seen = rect.intersect(painter.clip_rect());
    if !seen.is_positive() {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(seen, Color32::from_gray(204));
    let place = |at: f32, from: f32| ((at - from) / SIDE).floor() as i32;
    for row in place(seen.min.y, rect.min.y)..=place(seen.max.y, rect.min.y) {
        for col in place(seen.min.x, rect.min.x)..=place(seen.max.x, rect.min.x) {
            if (row + col) % 2 != 0 {
                let square = Rect::from_min_size(pos2(rect.min.x + col as f32 * SIDE, rect.min.y + row as f32 * SIDE), vec2(SIDE, SIDE)).intersect(seen);
                if square.is_positive() {
                    mesh.add_colored_rect(square, Color32::from_gray(153));
                }
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;

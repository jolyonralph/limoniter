//! Videos in the window: MP4, QuickTime, WebM and Matroska shown playing beside their bytes, through the person's own
//! FFmpeg. What reads and plays them is in `ffmpeg` and `video_play`; this keeps a player for each video being looked
//! at, draws it with its buttons, and says what to do when FFmpeg isn't here.

use super::*;
use crate::ffmpeg;
use crate::i18n::{tf, tr};
use crate::video_play::{Opening, Player};
use std::collections::HashMap;
use std::time::Instant;

/// The video shown for a tab.
struct Shown {
    doc: u64,
    path: PathBuf,
    stamp: Option<(u64, Option<std::time::SystemTime>)>,
    /// When the file was last looked at for changes.
    checked: Instant,
    opening: Opening,
    /// The turn of the window it was last drawn in.
    drawn: u64,
}

#[derive(Default)]
pub(super) struct Videos {
    shown: Vec<Shown>,
    /// Where each was left, for when its tab comes back to the front.
    places: HashMap<u64, f64>,
    turn: u64,
    muted: bool,
    /// The installing command has been started in the Terminal panel.
    installing: bool,
    /// What choosing where FFmpeg is came to.
    said: String,
    /// What a picture of the window is to show, done when the video is ready.
    pub(super) step: Option<String>,
}

impl Videos {
    /// Whether a video is being heard.
    pub(super) fn sounding(&self) -> bool {
        self.shown.iter().any(|s| matches!(&s.opening, Opening::Ready(player) if player.sounding()))
    }

    pub(super) fn pause(&mut self) {
        self.players().for_each(Player::pause);
    }

    fn players(&mut self) -> impl Iterator<Item = &mut Player> {
        self.shown.iter_mut().filter_map(|s| s.opening.player())
    }

    pub(super) fn busy(&self) -> bool {
        self.step.is_some() || self.shown.iter().any(|s| s.opening.busy())
    }

    /// Where the video of a file has got to, if it's being shown.
    pub(super) fn place_of(&mut self, path: &Path) -> Option<f64> {
        self.shown.iter_mut().find(|s| s.path == path).and_then(|s| s.opening.player()).map(|p| p.at)
    }

    /// Shows a file's video at a time, if it's being shown.
    pub(super) fn show_at(&mut self, path: &Path, at: f64, ctx: &Context) {
        if let Some(player) = self.shown.iter_mut().find(|s| s.path == path).and_then(|s| s.opening.player()) {
            player.go_to(at, ctx);
        }
    }

    /// Lets go of every video and every FFmpeg, as Limoniter closes.
    pub(super) fn close(&mut self) {
        self.shown.clear();
        ffmpeg::tidy();
    }
}

impl Limoniter {
    /// At the start of each turn of the window: a video whose tab has closed or gone behind another is let go of, and
    /// its FFmpeg stopped.
    pub(super) fn videos_tick(&mut self, ctx: &Context) {
        let videos = &mut self.videos;
        videos.turn += 1;
        let turn = videos.turn;
        videos.shown.retain_mut(|shown| {
            let open = self.docs.iter().any(|d| d.id == shown.doc);
            if open && shown.drawn + 2 >= turn {
                return true;
            }
            if let (true, Some(player)) = (open, shown.opening.player()) {
                videos.places.insert(shown.doc, player.at);
            }
            false
        });
        if videos.shown.iter().any(|s| s.drawn + 1 < turn) {
            ctx.request_repaint();
        }
        if !videos.places.is_empty() {
            videos.places.retain(|doc, _| self.docs.iter().any(|d| d.id == *doc));
        }
    }

    /// The preview of a video: the picture, its buttons, and what it's made of.
    pub(super) fn draw_video_preview(&mut self, ui: &mut Ui) {
        let doc = &self.docs[self.active];
        let id = doc.id;
        let Some(path) = doc.path.clone() else {
            ui.label(RichText::new(tr("Save this video as a file to play it: FFmpeg, which plays it, reads files.")).color(theme::text_faint()));
            return;
        };
        let Some(tools) = ffmpeg::find() else { return self.ffmpeg_missing(ui) };
        self.videos.installing = false;
        let (turn, silent) = (self.videos.turn, self.screenshot.is_some());
        let at = self.videos.shown.iter().position(|s| s.doc == id);
        let stale = at.is_some_and(|n| {
            let shown = &mut self.videos.shown[n];
            if shown.path != path {
                return true;
            }
            if shown.checked.elapsed() < Duration::from_secs(1) {
                return false;
            }
            shown.checked = Instant::now();
            file_stamp(&path) != shown.stamp
        });
        if let Some(n) = at.filter(|_| stale) {
            self.videos.shown.remove(n);
        }
        let n = match at.filter(|_| !stale) {
            Some(n) => n,
            None => {
                let opening = Opening::start(tools, &path, ui.ctx());
                self.videos.shown.push(Shown { doc: id, stamp: file_stamp(&path), path: path.clone(), checked: Instant::now(), opening, drawn: turn });
                self.videos.shown.len() - 1
            }
        };
        let place = self.videos.places.get(&id).copied().unwrap_or(0.0);
        let shown = &mut self.videos.shown[n];
        shown.drawn = turn;
        shown.opening.poll(place);
        if matches!(shown.opening, Opening::Ready(_)) {
            self.convert_on_preview(ui, &path);
        }
        let before = (self.prefs.theme_music.preview_volume, self.videos.muted);
        let (mut volume, mut muted) = before;
        let mut started = false;
        let waiting = self.videos.shown[n].opening.waiting();
        match &mut self.videos.shown[n].opening {
            Opening::Asking(..) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(waiting);
                });
            }
            Opening::Failed(why) => {
                ui.colored_label(ui.visuals().warn_fg_color, &*why);
            }
            Opening::Ready(player) => {
                player.silent = silent;
                if !player.busy()
                    && let Some(step) = self.videos.step.take()
                {
                    Self::video_screenshot_step(player, ui.ctx(), &step);
                }
                let was = player.playing;
                egui::ScrollArea::vertical().id_salt("video-preview").auto_shrink([false, false]).show(ui, |ui| {
                    // The rest of the panel is kept for the buttons and what the video's made of.
                    let room = egui::vec2(ui.available_width(), (ui.available_height() - 230.0).max(120.0));
                    view(player, ui, room);
                    ui.add_space(4.0);
                    controls(player, ui, Some((&mut volume, &mut muted)));
                    if let Some(trouble) = &player.trouble {
                        ui.colored_label(ui.visuals().warn_fg_color, trouble);
                    }
                    ui.add_space(6.0);
                    egui::Grid::new("video-info").num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
                        for (label, value) in player.video.info.rows() {
                            ui.label(RichText::new(tr(label)).color(theme::text_dim()).size(12.5));
                            ui.add(egui::Label::new(RichText::new(value).size(12.5)).wrap());
                            ui.end_row();
                        }
                    });
                });
                player.set_gain(crate::decade_display::gain(volume, muted));
                started = player.playing && !was;
            }
        }
        if started {
            // One video at once.
            for other in self.videos.shown.iter_mut().filter(|s| s.doc != id) {
                if let Some(player) = other.opening.player() {
                    player.pause();
                }
            }
        }
        if (volume, muted) != before {
            (self.prefs.theme_music.preview_volume, self.videos.muted) = (volume, muted);
            self.save_settings_if_changed();
        }
    }

    /// The same in a box of its own, for a tool that needs FFmpeg. False once it's closed.
    pub(super) fn ffmpeg_missing_window(&mut self, ctx: &Context, title: &str) -> bool {
        let (mut open, mut close) = (true, false);
        crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_width(460.0);
                self.ffmpeg_missing(ui);
            }
            crate::fit::Part::Buttons => close = ui.button(tr("Close")).clicked(),
        });
        open && !close && !ctx.input(|i| i.key_pressed(egui::Key::Escape))
    }

    /// What's said where a video would be when FFmpeg isn't here, with how to get it.
    pub(super) fn ffmpeg_missing(&mut self, ui: &mut Ui) {
        // Looked for again every so often, so it's found as soon as it's installed.
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        ui.add(egui::Label::new(tr("Limoniter shows and converts videos with FFmpeg, a free program, which isn't installed on this computer (or isn't where Limoniter looks).")).wrap());
        ui.add_space(6.0);
        let command = ffmpeg::install_command();
        let mut install = false;
        if let Some(command) = &command {
            ui.label(tr("This installs it:"));
            ui.add(egui::Label::new(RichText::new(command).monospace()).selectable(true).wrap());
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            if command.is_some() && !self.videos.installing {
                install = ui.button(tr("Install FFmpeg")).on_hover_text(tr("Runs that command in the Terminal panel, where you can see what it does")).clicked();
            }
            if ui.button(tr("Where it is\u{2026}")).on_hover_text(tr("Choose the ffmpeg program, if it's already on this computer. ffprobe should be beside it")).clicked() {
                self.videos.said = choose_ffmpeg();
            }
            if ui.button(tr("Its website")).on_hover_text(ffmpeg::WEBSITE).clicked()
                && let Err(why) = crate::platform::open_web_page(ffmpeg::WEBSITE)
            {
                self.videos.said = why;
            }
        });
        if self.videos.installing {
            ui.label(tr("It's being installed in the Terminal panel. The video shows here as soon as that's done."));
        }
        if !self.videos.said.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.videos.said);
        }
        if let (true, Some(command)) = (install, command) {
            self.new_terminal(None);
            if let Some(terminal) = self.terminal.as_mut() {
                terminal.send(format!("{command}\r").as_bytes());
                self.videos.installing = true;
            }
        }
    }

    /// A video at a setting, for a picture of it: "at/2.5" for a time, or "play".
    fn video_screenshot_step(player: &mut Player, ctx: &Context, value: &str) {
        let (what, number) = value.split_once('/').unwrap_or((value, "0"));
        let number: f64 = number.parse().unwrap_or(0.0);
        match what {
            "at" => player.go_to(number, ctx),
            "play" => player.play(ctx),
            _ => {}
        }
    }
}

/// Asks where FFmpeg is and keeps the answer. Returns what's wrong, if anything.
pub(crate) fn choose_ffmpeg() -> String {
    let Some(file) = crate::sys_dialogs::file_dialog().set_title(tr("Choose the ffmpeg program")).pick_file() else { return String::new() };
    if ffmpeg::at(&file).is_none() {
        return tf!("There's no ffmpeg with ffprobe beside it in {}.", file.parent().unwrap_or(&file).display());
    }
    ffmpeg::set_own(Some(&file)).err().unwrap_or_default()
}

/// How big a video is drawn in this much room: as large as fits, but no larger than it is, or at the size chosen.
fn shown_at(player: &Player, room: egui::Vec2) -> egui::Vec2 {
    let (w, h) = player.video.info.picture.as_ref().map_or((0, 0), |p| p.shown_size());
    let full = egui::vec2(w.max(1) as f32, h.max(1) as f32);
    let scale = if player.zoom > 0.0 { player.zoom } else { (room.x / full.x).min(room.y / full.y).min(2.0) };
    full * scale
}

/// The picture, with bars to move about when it's larger than its room.
pub(super) fn view(player: &mut Player, ui: &mut Ui, room: egui::Vec2) {
    if player.video.info.picture.is_none() {
        ui.label(RichText::new(tr("There's no picture in this file, only sound.")).color(theme::text_dim()));
        // Its clock goes on all the same.
        player.paint(ui, egui::Rect::NOTHING);
        return;
    }
    let size = shown_at(player, room);
    let see_through = player.video.info.picture.as_ref().is_some_and(|p| p.see_through);
    let mut draw = |ui: &mut Ui| {
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        if see_through {
            crate::moving::chequers(ui.painter(), rect);
        }
        player.paint(ui, rect);
        if crate::access::called(response, "Video").clicked() {
            if player.playing { player.pause() } else { player.play(ui.ctx()) }
        }
    };
    if size.x <= room.x + 0.5 && size.y <= room.y + 0.5 {
        ui.vertical_centered(draw);
    } else {
        egui::ScrollArea::both().id_salt("video-scroll").max_width(room.x).max_height(room.y).show(ui, |ui| draw(ui));
    }
}

/// Play, pause, stop and loop, a step each way, the slider, where it is, the speed, the size, and the volume (where the
/// video is heard).
pub(super) fn controls(player: &mut Player, ui: &mut Ui, volume: Option<(&mut u8, &mut bool)>) {
    let ctx = ui.ctx().clone();
    let now = ui.input(|i| i.time);
    ui.horizontal_wrapped(|ui| {
        let (sign, words, hint) = if player.playing { ("\u{23F8}", "Pause", "Pause, to carry on from here") } else if player.finished { ("\u{21BB}", "Play again", "Play it again from the start") } else { ("\u{25B6}", "Play", "Play the video") };
        if ui.button(format!("{sign} {}", tr(words))).on_hover_text(tr(hint)).clicked() {
            if player.playing { player.pause() } else { player.play(&ctx) }
        }
        if ui.button(tr("\u{25A0} Stop")).on_hover_text(tr("Stop, and go back to the start")).clicked() {
            player.pause();
            player.go_to(player.part.map_or(0.0, |(start, _)| start), &ctx);
        }
        for (sign, name, forwards) in [("\u{23F4}", "The frame before", false), ("\u{23F5}", "The next frame", true)] {
            if crate::access::called(ui.button(sign), name).on_hover_text(tr(name)).clicked() {
                player.step(forwards, &ctx);
            }
        }
        ui.checkbox(&mut player.looping, tr("Loop")).on_hover_text(tr("Start again when it ends"));
    });
    // In a box with a clip to choose, the line for that is its slider.
    if volume.is_some() {
        ui.horizontal(|ui| {
        let (mut at, length) = (player.position(now), player.length());
        let words = format!("{} / {}", ffmpeg::time_text(at), ffmpeg::time_text(length));
        ui.spacing_mut().slider_width = (ui.available_width() - 150.0).max(60.0);
        let slider = ui.add(egui::Slider::new(&mut at, 0.0..=length.max(0.01)).show_value(false));
        let slider = crate::access::called(slider, "Time");
        let scrubbing = egui::Id::unique("video-scrubbing");
        if slider.drag_started() && player.playing {
            player.pause();
            ctx.data_mut(|d| d.insert_temp(scrubbing, true));
        }
        if slider.changed() {
            player.go_to(at, &ctx);
        }
        if slider.drag_stopped() && ctx.data_mut(|d| d.remove_temp::<bool>(scrubbing)).is_some() {
            player.play(&ctx);
        }
        ui.label(RichText::new(words).monospace().color(theme::text_dim()).size(12.5));
        });
    }
    ui.horizontal_wrapped(|ui| {
        use crate::moving::{SPEEDS, ZOOMS, speed_text, zoom_text};
        let speed = player.speed();
        egui::ComboBox::from_id_salt("video-speed").width(70.0).selected_text(speed_text(speed)).show_ui(ui, |ui| {
            for choice in SPEEDS {
                if ui.selectable_label(speed == choice, speed_text(choice)).clicked() {
                    player.set_speed(choice);
                }
            }
        }).response.on_hover_text(tr("How fast it's played"));
        let Some((volume, muted)) = volume else { return };
        egui::ComboBox::from_id_salt("video-zoom").width(70.0).selected_text(zoom_text(player.zoom)).show_ui(ui, |ui| {
            for zoom in ZOOMS.into_iter().filter(|z| *z <= 4.0) {
                ui.selectable_value(&mut player.zoom, zoom, zoom_text(zoom));
            }
        }).response.on_hover_text(tr("The size it's shown at"));
        if player.video.info.sound.is_some() {
            ui.spacing_mut().slider_width = 90.0;
            let slider = ui.add(egui::Slider::new(volume, 0..=100).suffix("%"));
            crate::access::called(slider, "Volume").on_hover_text(tr("Volume"));
            ui.checkbox(muted, tr("Mute"));
        }
    });
}

#[cfg(test)]
#[path = "video_host_tests.rs"]
mod tests;

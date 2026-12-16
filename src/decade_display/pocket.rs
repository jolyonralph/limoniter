//! 2010s, pocket player: a touch-screen music app of the time. The backdrop is frosted glass: the album's cover
//! blurred and enlarged behind everything (or a bright gradient of the period without one). On it, the cover as a
//! rounded thumbnail with a soft shadow, the title and artist in light type, thin play and repeat icons, and the
//! whole track's waveform as bars, worked out from the file in the background: those played in a warm accent, those
//! to come in grey, with a lighter reflection below. Hovering over the waveform shows the time there, and a click
//! goes to it. A hairline under it shows how far along it is.

use super::{Action, Controls, Inputs, Shown, Track};
use eframe::egui::{self, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::collections::VecDeque;
use std::sync::{Arc, mpsc};

/// Each column of the waveform heard so far (for music whose length isn't known) is this long.
pub const COLUMN_SECONDS: f32 = 1.0 / 30.0;
/// The most columns kept: more than the widest strip shows.
pub const MOST_COLUMNS: usize = 600;
/// The waveform's bars are this far apart, in points.
pub const PITCH: f32 = 3.0;
/// The whole track's waveform is worked out as this many buckets, each the loudest moment in its stretch.
pub const BUCKETS: usize = 1000;
/// The rate the track is played at to work it out: low, as only how loud it is matters.
const OVERVIEW_RATE: u32 = 11_025;
/// The longest and largest files worked out; longer ones show what's been heard as it plays.
const OVERVIEW_MOST_SECONDS: f64 = 30.0 * 60.0;
const OVERVIEW_MOST_BYTES: usize = 64 << 20;

/// The warm accent of what's been played, and the grey of what hasn't.
const PLAYED: Color32 = Color32::from_rgb(255, 112, 52);
const TO_COME: Color32 = Color32::from_rgba_premultiplied(150, 150, 150, 150);

/// The waveform's history: how loud each column was, the newest first.
#[derive(Debug, Default)]
pub struct Waveform {
    columns: VecDeque<f32>,
    /// Time played that hasn't made a whole column yet.
    owed: f32,
}

impl Waveform {
    /// Takes up the sound played in the last `dt` seconds, a column for each thirtieth of a second. Paused, nothing
    /// moves.
    pub fn advance(&mut self, samples: [&[f32]; 2], rate: u32, dt: f32, playing: bool) {
        if !playing {
            self.owed = 0.0;
            return;
        }
        self.owed += dt;
        let due = (self.owed / COLUMN_SECONDS).floor() as usize;
        self.owed -= due as f32 * COLUMN_SECONDS;
        let per = ((rate as f32 * COLUMN_SECONDS) as usize).max(1);
        let len = samples[0].len().min(samples[1].len());
        // Oldest first, each from its own stretch of the latest sound (the last stretch kept, if they go further back).
        for back in (0..due).rev() {
            let end = len.saturating_sub(back * per).max(per.min(len));
            let start = end.saturating_sub(per);
            let loudest = (start..end).map(|i| ((samples[0][i] + samples[1][i]) * 0.5).abs()).fold(0.0, f32::max);
            self.push(loudest.min(1.0));
        }
    }

    pub fn push(&mut self, level: f32) {
        self.columns.push_front(level.clamp(0.0, 1.0));
        self.columns.truncate(MOST_COLUMNS);
    }

    /// The columns that show leftwards from `right` (as far as `left`), the newest first, each with where it's
    /// drawn: the newest at `right`, each older one `PITCH` further left.
    pub fn placed(&self, right: f32, left: f32) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.columns.iter().enumerate().map(move |(age, level)| (right - age as f32 * PITCH, *level)).take_while(move |(x, _)| *x >= left)
    }
}

/// The loudness of a whole track, gathered as it's played through: each bucket the loudest sample of its stretch.
/// It's gathered finer than needed and shared out at the end over what actually played, so a track that runs a
/// little short or long of the length its file gave still fills the waveform.
#[derive(Debug)]
pub struct Summary {
    per: usize,
    fed: usize,
    loudest: f32,
    buckets: usize,
    fine: Vec<f32>,
}

impl Summary {
    /// For a track about `frames` long, in `buckets`.
    pub fn new(frames: usize, buckets: usize) -> Summary {
        let buckets = buckets.max(1);
        Summary { per: (frames / (buckets * 8)).max(1), fed: 0, loudest: 0.0, buckets, fine: Vec::new() }
    }

    /// Stereo frames, left and right interleaved.
    pub fn feed(&mut self, interleaved: &[f32]) {
        for frame in interleaved.as_chunks::<2>().0 {
            self.loudest = self.loudest.max(frame[0].abs()).max(frame[1].abs());
            self.fed += 1;
            if self.fed.is_multiple_of(self.per) {
                self.fine.push(self.loudest.min(1.0));
                self.loudest = 0.0;
            }
        }
    }

    pub fn fed(&self) -> usize {
        self.fed
    }

    pub fn finish(mut self) -> Vec<f32> {
        if !self.fed.is_multiple_of(self.per) {
            self.fine.push(self.loudest.min(1.0));
        }
        super::regroup(&self.fine, self.buckets)
    }
}

/// A sound file's whole waveform: the file played through, silently and quickly, at a low rate.
pub fn overview_of(bytes: Vec<u8>, name: &str, seconds: f64) -> Option<Vec<f32>> {
    let mut player = crate::sound::SoundPlayer::new(bytes, name, OVERVIEW_RATE).ok()?;
    let frames = (seconds * f64::from(OVERVIEW_RATE)) as usize;
    let mut summary = Summary::new(frames, BUCKETS);
    let mut chunk = vec![0.0; 8192];
    // Only what was played: the last piece stops short, and nothing past the end is counted as silence.
    while summary.fed() < frames * 2 {
        let made = player.render_part(&mut chunk);
        if made == 0 {
            break;
        }
        summary.feed(&chunk[..made * 2]);
    }
    Some(summary.finish())
}

/// The whole track's waveform: the file kept until it's wanted, worked out on a thread of its own, then kept.
#[derive(Default)]
pub struct Overview {
    kept: Option<(Arc<[u8]>, String, f64)>,
    coming: Option<mpsc::Receiver<Option<Vec<f32>>>>,
    pub peaks: Option<Arc<Vec<f32>>>,
}

impl Overview {
    pub fn keep(&mut self, bytes: Arc<[u8]>, name: &str, seconds: f64) {
        if bytes.len() <= OVERVIEW_MOST_BYTES && seconds > 0.0 && seconds <= OVERVIEW_MOST_SECONDS {
            self.kept = Some((bytes, name.to_string(), seconds));
        }
    }

    /// Starts working it out, the first time it's wanted.
    pub fn start_if_wanted(&mut self) {
        let Some((bytes, name, seconds)) = self.kept.take() else { return };
        let (send, receive) = mpsc::channel();
        let started = std::thread::Builder::new().name("waveform overview".into()).spawn(move || {
            let _ = send.send(overview_of(bytes.to_vec(), &name, seconds));
        });
        if started.is_ok() {
            self.coming = Some(receive);
        }
    }

    /// Takes it up if it's ready.
    pub fn poll(&mut self) {
        let Some(coming) = &self.coming else { return };
        match coming.try_recv() {
            Ok(peaks) => {
                self.peaks = peaks.map(Arc::new);
                self.coming = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => self.coming = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    pub fn working(&self) -> bool {
        self.coming.is_some()
    }
}

/// What the look keeps: the waveform heard (for music of unknown length), what's been heard of a track of known
/// length (shown where there's no overview), and the overview.
pub struct Pocket {
    pub waveform: Waveform,
    heard: Vec<f32>,
    pub overview: Overview,
}

impl Default for Pocket {
    fn default() -> Self {
        Pocket { waveform: Waveform::default(), heard: vec![0.0; BUCKETS], overview: Overview::default() }
    }
}

impl Pocket {
    pub fn advance(&mut self, inputs: &Inputs, controls: &Controls, dt: f32) {
        self.overview.poll();
        self.waveform.advance(inputs.samples, inputs.rate, dt, inputs.playing);
        if inputs.playing
            && let Some(length) = controls.length.filter(|l| *l > 0.0)
        {
            let at = ((controls.time / length) * BUCKETS as f64) as usize;
            if at < BUCKETS {
                let n = ((inputs.rate as f32 * dt) as usize).max(1);
                self.heard[at] = self.heard[at].max(super::peak(inputs.samples[0], n).max(super::peak(inputs.samples[1], n)));
            }
        }
    }
}

/// The seconds in at a point across the waveform.
pub fn time_at(x: f32, left: f32, width: f32, length: f64) -> f64 {
    (f64::from(((x - left) / width.max(1.0)).clamp(0.0, 1.0)) * length).clamp(0.0, length)
}

/// The cover as the look uses it: blurred for the glass, and small for the thumbnail.
pub struct Covers {
    blurred: Option<egui::TextureHandle>,
    thumb: Option<egui::TextureHandle>,
}

impl Covers {
    pub fn make(ctx: &egui::Context, cover: Option<&crate::sound::Picture>) -> Covers {
        let blurred = cover.and_then(|p| crate::cover_art::small(p, 20)).map(|small| {
            let rgba = blur(small.width, small.height, &small.rgba);
            ctx.load_texture("decade-cover-glass", egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &rgba), egui::TextureOptions::LINEAR)
        });
        let thumb = cover.and_then(|p| crate::cover_art::small(p, 96)).map(|small| ctx.load_texture("decade-cover-thumb", egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba), egui::TextureOptions::LINEAR));
        Covers { blurred, thumb }
    }
}

/// A small picture blurred (three passes of a box blur, its edges held) and its colours made a little richer, as
/// the glass of the time did.
fn blur(width: usize, height: usize, rgba: &[u8]) -> Vec<u8> {
    let mut pixels: Vec<[f32; 3]> = rgba.as_chunks::<4>().0.iter().map(|p| [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]).collect();
    let at = |x: i32, y: i32| (y.clamp(0, height as i32 - 1) as usize) * width + x.clamp(0, width as i32 - 1) as usize;
    for _ in 0..3 {
        let before = pixels.clone();
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let mut sum = [0.0; 3];
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let p = before[at(x + dx, y + dy)];
                        for (total, value) in sum.iter_mut().zip(p) {
                            *total += value / 9.0;
                        }
                    }
                }
                pixels[at(x, y)] = sum;
            }
        }
    }
    pixels
        .iter()
        .flat_map(|p| {
            let grey = (p[0] + p[1] + p[2]) / 3.0;
            let rich = |v: f32| (grey + (v - grey) * 1.35).clamp(0.0, 255.0) as u8;
            [rich(p[0]), rich(p[1]), rich(p[2]), 255]
        })
        .collect()
}

/// Where the waveform was last drawn, for the tests to click on.
pub const WAVEFORM_RECT: &str = "test-decade-waveform";
pub const PLAY_RECT: &str = "test-decade-play";
pub const REPEAT_RECT: &str = "test-decade-repeat";

#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, id: Id, rect: Rect, pocket: &Pocket, covers: &Covers, track: &Track, controls: &Controls, shown: &mut Shown, display_only: bool) {
    let painter = ui.painter_at(rect);
    let h = rect.height();
    let radius = (h * 0.2).min(12.0);
    glass(&painter, rect, radius, covers);
    let mut x = rect.left() + 8.0;
    // The thumbnail, where there's room for it.
    if rect.width() >= 260.0 {
        let size = h - 14.0;
        let thumb = Rect::from_min_size(pos2(x, rect.center().y - size / 2.0), vec2(size, size));
        thumbnail(&painter, thumb, covers);
        x = thumb.right() + 10.0;
    }
    // The title and artist in light type, cut short to fit.
    if rect.width() >= 400.0 {
        let column = (rect.width() * 0.22).min(170.0);
        let title = if track.title.is_empty() { crate::i18n::tr("Untitled") } else { track.title.as_str() };
        // Without an artist, the title alone in the middle.
        let title_y = if track.artist.is_empty() { rect.center().y } else { rect.top() + h * 0.36 };
        fitted(&painter, pos2(x, title_y), title, egui::FontId::proportional(12.5), Color32::from_rgba_unmultiplied(255, 255, 255, 240), column);
        fitted(&painter, pos2(x, rect.top() + h * 0.66), &track.artist, egui::FontId::proportional(10.5), Color32::from_rgba_unmultiplied(255, 255, 255, 170), column);
        x += column + 8.0;
    }
    // Thin play (or pause) and repeat icons, which work. For looking at only they're left off, and the waveform
    // takes their room.
    if display_only {
        x += 4.0;
    } else {
        let icon_r = (h * 0.2).clamp(8.0, 12.0);
        let play = pos2(x + icon_r, rect.center().y - h * 0.1);
        let play_rect = Rect::from_center_size(play, egui::Vec2::splat(icon_r * 2.0 + 4.0));
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique(PLAY_RECT), play_rect));
        let response = ui.interact(play_rect, id.with("play"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if controls.paused { crate::i18n::tr("Play") } else { crate::i18n::tr("Pause") });
        shown.over_control |= response.hovered();
        if response.clicked() {
            shown.actions.push(Action::PlayPause);
        }
        play_icon(&painter, play, icon_r, controls.paused, response.hovered());
        let repeat = pos2(play.x, rect.top() + h * 0.84);
        let repeat_rect = Rect::from_center_size(repeat, vec2(icon_r * 2.0, h * 0.24));
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique(REPEAT_RECT), repeat_rect));
        let response = ui.interact(repeat_rect, id.with("repeat"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Repeat: start again when it ends"));
        shown.over_control |= response.hovered();
        if response.clicked() {
            shown.actions.push(Action::Loop);
        }
        repeat_icon(&painter, repeat, icon_r * 0.7, controls.looping);
        x = play.x + icon_r + 12.0;
    }
    let area = Rect::from_min_max(pos2(x, rect.top() + 6.0), pos2(rect.right() - 12.0, rect.bottom() - 4.0));
    if area.width() >= 30.0 {
        waveform(ui, id, &painter, area, pocket, controls, shown, display_only);
    }
}

/// The frosted glass: the blurred cover enlarged behind, or the gradient, darkened a little so white reads on it.
fn glass(painter: &Painter, rect: Rect, radius: f32, covers: &Covers) {
    match &covers.blurred {
        Some(texture) => {
            // Enlarged: a band across the middle of the cover, the strip's shape.
            let across = 0.8;
            let tall = (across * rect.height() / rect.width().max(1.0)).min(1.0);
            let uv = Rect::from_center_size(pos2(0.5, 0.45), vec2(across, tall));
            painter.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), uv));
        }
        None => {
            // A bright gradient of the time: indigo through rose to apricot.
            let stops = [Color32::from_rgb(58, 28, 113), Color32::from_rgb(215, 109, 119), Color32::from_rgb(255, 175, 123)];
            let inner = rect.shrink2(vec2(radius, 0.0));
            let corner = radius.round() as u8;
            painter.rect_filled(Rect::from_min_max(rect.min, pos2(inner.left() + 1.0, rect.bottom())), egui::CornerRadius { nw: corner, sw: corner, ne: 0, se: 0 }, stops[0]);
            painter.rect_filled(Rect::from_min_max(pos2(inner.right() - 1.0, rect.top()), rect.max), egui::CornerRadius { ne: corner, se: corner, nw: 0, sw: 0 }, stops[2]);
            let mut mesh = egui::Mesh::default();
            for (i, colour) in stops.iter().enumerate() {
                let x = inner.left() + inner.width() * i as f32 / 2.0;
                mesh.colored_vertex(pos2(x, inner.top()), *colour);
                mesh.colored_vertex(pos2(x, inner.bottom()), *colour);
            }
            for i in 0..2u32 {
                mesh.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
                mesh.add_triangle(i * 2 + 1, i * 2 + 3, i * 2 + 2);
            }
            painter.add(mesh);
        }
    }
    painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(20, 20, 30, 84));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 54)), egui::StrokeKind::Inside);
}

/// The cover, rounded, on a soft shadow; without one, a frosted square with a thin note.
fn thumbnail(painter: &Painter, thumb: Rect, covers: &Covers) {
    for k in 1..=4u8 {
        let spread = f32::from(k) * 1.5;
        painter.rect_filled(thumb.translate(vec2(0.0, 2.0)).expand(spread), 5.0 + spread, Color32::from_rgba_unmultiplied(0, 0, 0, 22 - k * 4));
    }
    match &covers.thumb {
        Some(texture) => {
            painter.add(egui::epaint::RectShape::filled(thumb, 5.0, Color32::WHITE).with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
        }
        None => {
            painter.rect_filled(thumb, 5.0, Color32::from_rgba_unmultiplied(255, 255, 255, 46));
            let c = thumb.center();
            let s = thumb.width() * 0.18;
            let thin = Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 220));
            painter.circle_stroke(c + vec2(-s * 0.9, s * 1.2), s * 0.55, thin);
            painter.line_segment([c + vec2(-s * 0.35, s * 1.2), c + vec2(-s * 0.35, -s * 1.5)], thin);
            painter.line_segment([c + vec2(-s * 0.35, -s * 1.5), c + vec2(s * 1.0, -s * 1.0)], thin);
        }
    }
}

/// Text in one line, cut short with an ellipsis if it's wider than `most`.
fn fitted(painter: &Painter, at: Pos2, text: &str, font: egui::FontId, colour: Color32, most: f32) {
    let mut shown: String = text.to_string();
    loop {
        let galley = painter.layout_no_wrap(shown.clone(), font.clone(), colour);
        if galley.size().x <= most || shown.chars().count() <= 1 {
            painter.galley(pos2(at.x, at.y - galley.size().y / 2.0), galley, colour);
            return;
        }
        let mut chars: Vec<char> = shown.trim_end_matches('\u{2026}').chars().collect();
        chars.pop();
        shown = chars.into_iter().collect::<String>() + "\u{2026}";
    }
}

/// A thin circle with a play triangle or two pause bars in it.
fn play_icon(painter: &Painter, centre: Pos2, r: f32, paused: bool, hovered: bool) {
    let thin = Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, if hovered { 255 } else { 220 }));
    painter.circle_stroke(centre, r, thin);
    if paused {
        let s = r * 0.42;
        painter.add(egui::Shape::closed_line(vec![centre + vec2(-s * 0.7, -s), centre + vec2(s * 1.0, 0.0), centre + vec2(-s * 0.7, s)], thin));
    } else {
        let s = r * 0.38;
        for dx in [-s * 0.5, s * 0.5] {
            painter.line_segment([centre + vec2(dx, -s), centre + vec2(dx, s)], thin);
        }
    }
}

/// A thin repeat loop with its arrow, in the accent when it's on.
fn repeat_icon(painter: &Painter, centre: Pos2, r: f32, on: bool) {
    let colour = if on { PLAYED } else { Color32::from_rgba_unmultiplied(255, 255, 255, 150) };
    let thin = Stroke::new(1.1, colour);
    let loop_rect = Rect::from_center_size(centre, vec2(r * 2.0, r * 1.1));
    painter.rect_stroke(loop_rect, r * 0.5, thin, egui::StrokeKind::Middle);
    let tip = pos2(loop_rect.center().x + r * 0.2, loop_rect.top());
    painter.line_segment([tip, tip + vec2(-r * 0.35, -r * 0.3)], thin);
    painter.line_segment([tip, tip + vec2(-r * 0.35, r * 0.3)], thin);
}

/// The waveform as bars, the hairline under it, the times at its ends, and the place under the pointer.
#[allow(clippy::too_many_arguments)]
fn waveform(ui: &mut Ui, id: Id, painter: &Painter, area: Rect, pocket: &Pocket, controls: &Controls, shown: &mut Shown, display_only: bool) {
    let h = area.height();
    let baseline = area.top() + h * 0.54;
    let (up, down) = (h * 0.5, h * 0.2);
    let line_y = area.bottom() - h * 0.1;
    let time_font = egui::FontId::proportional(9.5);
    let faint = Color32::from_rgba_unmultiplied(255, 255, 255, 200);
    let Some(length) = controls.length.filter(|l| *l > 0.0) else {
        // How long it is isn't known: what's been heard, scrolling in from the right.
        let mut bars = egui::Mesh::default();
        for (x, level) in pocket.waveform.placed(area.right() - 2.0, area.left()) {
            let shaped = level.powf(0.7);
            bars.add_colored_rect(Rect::from_min_max(pos2(x - 1.0, baseline - (shaped * up).max(1.0)), pos2(x + 1.0, baseline)), PLAYED);
            bars.add_colored_rect(Rect::from_min_max(pos2(x - 1.0, baseline + 1.0), pos2(x + 1.0, baseline + 1.0 + (shaped * down).max(0.6))), PLAYED.gamma_multiply(0.35));
        }
        painter.add(bars);
        return;
    };
    // The times, at either end of the hairline.
    let elapsed = painter.layout_no_wrap(crate::sound::clock(controls.time), time_font.clone(), faint);
    let left_over = painter.layout_no_wrap(format!("\u{2212}{}", crate::sound::clock((length - controls.time).max(0.0))), time_font, faint);
    let line_left = area.left() + elapsed.size().x + 6.0;
    let line_right = area.right() - left_over.size().x - 6.0;
    painter.galley(pos2(area.left(), line_y - elapsed.size().y / 2.0), elapsed, faint);
    painter.galley(pos2(line_right + 6.0, line_y - left_over.size().y / 2.0), left_over, faint);
    let bars_rect = Rect::from_min_max(pos2(line_left, area.top()), pos2(line_right, baseline + down + 1.0));
    if bars_rect.width() < 10.0 {
        return;
    }
    let along = (controls.time / length).clamp(0.0, 1.0) as f32;
    let count = (bars_rect.width() / PITCH).floor().max(1.0) as usize;
    let buckets: &[f32] = pocket.overview.peaks.as_deref().map_or(&pocket.heard, |p| p.as_slice());
    let mut mesh = egui::Mesh::default();
    for (i, level) in super::regroup(buckets, count).into_iter().enumerate() {
        let x = bars_rect.left() + i as f32 * PITCH;
        let played = (i as f32 + 0.5) / count as f32 <= along;
        let colour = if played { PLAYED } else { TO_COME };
        let shaped = level.powf(0.8);
        mesh.add_colored_rect(Rect::from_min_max(pos2(x, baseline - (shaped * up).max(1.0)), pos2(x + PITCH - 1.0, baseline)), colour);
        mesh.add_colored_rect(Rect::from_min_max(pos2(x, baseline + 1.0), pos2(x + PITCH - 1.0, baseline + 1.0 + (shaped * down).max(0.5))), colour.gamma_multiply(0.38));
    }
    painter.add(mesh);
    // The hairline: played in the accent, the rest faint, a dot where it's got to.
    let now = line_left + (line_right - line_left) * along;
    painter.line_segment([pos2(line_left, line_y), pos2(now, line_y)], Stroke::new(1.0, PLAYED));
    painter.line_segment([pos2(now, line_y), pos2(line_right, line_y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 90)));
    painter.circle_filled(pos2(now, line_y), 2.5, Color32::WHITE);
    // Hovering shows the time there; a click goes to it. (Not for looking at only.)
    if display_only {
        return;
    }
    let target = Rect::from_min_max(bars_rect.min, pos2(bars_rect.right(), line_y + 4.0));
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(WAVEFORM_RECT), target));
    let response = ui.interact(target, id.with("waveform"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    shown.over_control |= response.hovered();
    if let Some(at) = response.hover_pos() {
        let seconds = time_at(at.x, bars_rect.left(), bars_rect.width(), length);
        painter.line_segment([pos2(at.x, area.top()), pos2(at.x, line_y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 170)));
        response.clone().on_hover_text_at_pointer(crate::sound::clock(seconds));
    }
    if response.clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        shown.actions.push(Action::Seek(time_at(at.x, bars_rect.left(), bars_rect.width(), length)));
    }
}

//! 1990s, a media player's visualiser of the time, enlarged to big chunky pixels: a charcoal metal panel with light
//! and dark bevels and ridged gold title-bar stripes along its top, and for each channel an inset black display with
//! its grid of dark dots on every other pixel. The analyser is LimAmp's own (19 bars of three pixels, 16 high, bars
//! that jump up and fall back, peaks that hang and drop), drawn as LimAmp draws it, in the classic colours: green at
//! the foot through yellow and orange to red at the top, row by row, with light grey peaks. A click swaps the
//! analysers for oscilloscopes, in the scope's colours (the preview remembers which). When the panel between the two
//! displays has room, it holds LimAmp's own time display and transport buttons, drawn by LimAmp's own code in this
//! look's colours, and they work the preview: previous (back to the start), play, pause, stop (stopped at the start)
//! and next (to the end); a click on the time swaps elapsed and remaining.

use super::{Action, Controls, Inputs, Shown};
use crate::limamp_skin::{self as skin, Palette, Sheet, Sprite};
use crate::limamp_vis::{self, Analyser, BARS, CLASSIC_COLOURS, HEIGHT, SCOPE_POINTS};
use eframe::egui::{self, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// The display's width in its own pixels: the bars, three wide with a gap.
const COLUMNS: usize = BARS * 4;

/// One of the classic visualiser colours (see [`CLASSIC_COLOURS`]).
pub fn colour(i: usize) -> Color32 {
    let [r, g, b] = CLASSIC_COLOURS[i.min(CLASSIC_COLOURS.len() - 1)];
    Color32::from_rgb(r, g, b)
}

/// The colour of row `row` of a bar, counted from the foot, as LimAmp has it: the foot is the last of the 16.
pub fn row_colour(row: usize) -> Color32 {
    colour(17 - row.min(15))
}

/// The two channels' analysers, LimAmp's own.
#[derive(Clone, Debug, Default)]
pub struct Analysers {
    pub channels: [Analyser; 2],
}

impl Analysers {
    /// Each takes up its channel's latest sound (the last of it, as LimAmp's does), or falls with nothing playing.
    pub fn advance(&mut self, inputs: &Inputs) {
        for (analyser, samples) in self.channels.iter_mut().zip(inputs.samples) {
            if inputs.playing {
                analyser.update(&samples[samples.len().saturating_sub(1024)..], inputs.rate);
            } else {
                analyser.fall();
            }
        }
    }

    pub fn settling(&self) -> bool {
        self.channels.iter().any(|a| !a.is_still())
    }
}

// The panel's metal and its bevels, and the title bar's gold ridges.
const METAL: Color32 = Color32::from_rgb(56, 56, 70);
const METAL_LIGHT: Color32 = Color32::from_rgb(120, 120, 140);
const METAL_DARK: Color32 = Color32::from_rgb(20, 20, 28);
const RIDGE: Color32 = Color32::from_rgb(206, 174, 82);
const RIDGE_SHADE: Color32 = Color32::from_rgb(74, 66, 44);

/// Draws the panel and the two displays; gives back the panel between the displays.
pub fn paint(painter: &Painter, rect: Rect, analysers: &Analysers, inputs: &Inputs, scope: bool) -> Rect {
    painter.rect_filled(rect, 0.0, METAL);
    // Faint texture: fine lines a shade lighter or darker, the same every frame.
    let mut y = rect.top() + 2.0;
    let mut k = 0;
    while y < rect.bottom() - 2.0 {
        let h = super::hash(k + 501);
        let alpha = 5 + (h % 9) as u8;
        let shade = if h & 0x40 == 0 { Color32::from_rgba_unmultiplied(255, 255, 255, alpha) } else { Color32::from_rgba_unmultiplied(0, 0, 0, alpha) };
        painter.line_segment([pos2(rect.left() + 2.0, y), pos2(rect.right() - 2.0, y)], Stroke::new(1.0, shade));
        y += 2.0;
        k += 1;
    }
    bevel(painter, rect, METAL_LIGHT, METAL_DARK);
    bevel(painter, rect.shrink(1.0), Color32::from_rgb(88, 88, 106), Color32::from_rgb(34, 34, 44));
    // The title bar's ridges along the top: gold lines on their shadows.
    let ridges = Rect::from_min_max(pos2(rect.left() + 5.0, rect.top() + 3.0), pos2(rect.right() - 5.0, rect.top() + 9.0));
    for n in 0..3 {
        let y = ridges.top() + n as f32 * 2.0 + 0.5;
        painter.line_segment([pos2(ridges.left(), y), pos2(ridges.right(), y)], Stroke::new(1.0, RIDGE));
        painter.line_segment([pos2(ridges.left(), y + 1.0), pos2(ridges.right(), y + 1.0)], Stroke::new(1.0, RIDGE_SHADE));
    }
    let body = Rect::from_min_max(pos2(rect.left(), ridges.bottom() + 1.0), rect.max);
    let half = body.width() / 2.0;
    // As big a pixel as lets each display fit its half, at least one screen pixel, and a whole number of the screen's
    // own pixels, so that at 125% or 150% scaling every pixel and every gap between them is the same width (a
    // fractional size left some gaps one screen pixel wide and others two, or blurred).
    let ppp = painter.ctx().pixels_per_point().max(0.5);
    let fits = ((body.height() - 8.0) / HEIGHT as f32).min((half - 16.0) / COLUMNS as f32).max(1.0);
    let screen_pixels = (fits * ppp).floor().max(1.0);
    let pixel = screen_pixels / ppp;
    // The gap between pixels: one screen pixel once they're big enough to spare it.
    let gap = if screen_pixels >= 3.0 { 1.0 / ppp } else { 0.0 };
    let snap = |v: f32| (v * ppp).round() / ppp;
    let mut mesh = egui::Mesh::default();
    let mut between = body;
    for c in 0..2 {
        let area = Rect::from_min_size(pos2(body.left() + half * c as f32, body.top()), vec2(half, body.height()));
        let well = Rect::from_center_size(area.center(), vec2(pixel * COLUMNS as f32, pixel * HEIGHT as f32));
        // Started on a screen pixel, so the whole grid falls on them.
        let well = Rect::from_min_size(pos2(snap(well.left()), snap(well.top())), well.size());
        // The panel between them, inside their bevels.
        if c == 0 {
            between.min.x = well.right() + 3.0;
        } else {
            between.max.x = well.left() - 3.0;
        }
        // Inset: dark above and to the left, light below and to the right.
        bevel(painter, well.expand(2.0), METAL_DARK, METAL_LIGHT);
        painter.rect_filled(well.expand(1.0), 0.0, colour(0));
        // A pixel at (x, row), row counted from the top as LimAmp counts it; a hair of gap shows them as pixels.
        let cell = |x: usize, row: usize| Rect::from_min_size(pos2(well.left() + x as f32 * pixel, well.top() + row as f32 * pixel), vec2(pixel - gap, pixel - gap));
        // The grid of dark dots, every other pixel of every other row.
        for row in (1..HEIGHT).step_by(2) {
            for x in (0..COLUMNS).step_by(2) {
                mesh.add_colored_rect(cell(x, row), colour(1));
            }
        }
        if scope {
            // The scope, each point joined to the last, coloured by how far it is from the middle.
            let rows = limamp_vis::scope(inputs.samples[c]);
            let mut last = rows[0] as usize;
            for (x, &row) in rows.iter().enumerate().take(SCOPE_POINTS) {
                let row = row as usize;
                for y in last.min(row)..=last.max(row) {
                    let away = ((y as i32 - 8).abs() * 4 / 8).clamp(0, 4) as usize;
                    mesh.add_colored_rect(cell(x, y), colour(18 + away));
                }
                last = row;
            }
        } else {
            let analyser = &analysers.channels[c];
            for b in 0..BARS {
                let tall = analyser.bars[b].round() as usize;
                for d in 0..tall.min(HEIGHT) {
                    for x in 0..3 {
                        mesh.add_colored_rect(cell(b * 4 + x, HEIGHT - 1 - d), row_colour(d));
                    }
                }
                let peak = analyser.peaks[b].round() as usize;
                if peak > 0 {
                    for x in 0..3 {
                        mesh.add_colored_rect(cell(b * 4 + x, HEIGHT - peak.min(HEIGHT)), colour(23));
                    }
                }
            }
        }
    }
    painter.add(mesh);
    between
}

/// The transport buttons in LimAmp's order, what each does, and its tooltip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Back to the start of the track.
    Previous,
    Play,
    Pause,
    /// Stopped, at the start.
    Stop,
    /// To the end of the track (round to the start again when it loops).
    Next,
}

pub const BUTTONS: [Button; 5] = [Button::Previous, Button::Play, Button::Pause, Button::Stop, Button::Next];

impl Button {
    fn tip(self) -> &'static str {
        match self {
            Button::Previous => crate::i18n::tr("Back to the start"),
            Button::Play => crate::i18n::tr("Play"),
            Button::Pause => crate::i18n::tr("Pause, or carry on"),
            Button::Stop => crate::i18n::tr("Stop, back at the start"),
            Button::Next => crate::i18n::tr("To the end"),
        }
    }
}

/// LimAmp's time display and buttons, in its own points: the buttons are 23 by 18 in a row of five, the time's
/// digits 9 by 13 above them, with the play indicator and the minus sign before them, as LimAmp's main window has.
const BLOCK_W: f32 = 115.0;
const BLOCK_H: f32 = 35.0;
/// The margin kept round them in the panel, in their points.
const MARGIN: f32 = 6.0;

/// How big LimAmp's points are drawn in a panel this size: as large as fits, in half steps, and never below its own
/// size, at which the digits and buttons are still clear; none if they don't fit at that.
pub fn controls_scale(panel: egui::Vec2) -> Option<f32> {
    let fits = ((panel.x / (BLOCK_W + 2.0 * MARGIN)).min(panel.y / (BLOCK_H + 2.0))).min(3.0);
    (fits >= 1.0).then(|| (fits * 2.0).floor() / 2.0)
}

/// LimAmp's sheets drawn in this look's colours: its digits, its buttons and its play indicator, as textures.
pub struct Art {
    sheets: Vec<(Sheet, egui::TextureHandle, [f32; 2])>,
}

impl Art {
    pub fn new(ctx: &egui::Context) -> Art {
        let p = palette();
        let sheets = [Sheet::Numbers, Sheet::CButtons, Sheet::PlayPaus]
            .into_iter()
            .map(|sheet| {
                let image = skin::draw_sheet(sheet, &p);
                let bytes: Vec<u8> = image.px.iter().flat_map(|px| *px).collect();
                let texture = ctx.load_texture(format!("decade-1990s-{sheet:?}"), egui::ColorImage::from_rgba_unmultiplied([image.w, image.h], &bytes), egui::TextureOptions::NEAREST);
                (sheet, texture, [image.w as f32, image.h as f32])
            })
            .collect();
        Art { sheets }
    }

    /// A sprite with its top left at `at`, each of its points `scale` across.
    fn put(&self, painter: &Painter, sprite: Sprite, at: Pos2, scale: f32) {
        let Some((_, texture, [w, h])) = self.sheets.iter().find(|(s, ..)| *s == sprite.sheet) else { return };
        let uv = Rect::from_min_max(pos2(f32::from(sprite.x) / w, f32::from(sprite.y) / h), pos2(f32::from(sprite.x + sprite.w) / w, f32::from(sprite.y + sprite.h) / h));
        painter.image(texture.id(), Rect::from_min_size(at, vec2(f32::from(sprite.w), f32::from(sprite.h)) * scale), uv, Color32::WHITE);
    }
}

/// LimAmp's own palette, its displays lit in the classic green on the visualiser's dark dots, its buttons the grey of
/// this panel's metal with dark symbols.
fn palette() -> Palette {
    let mut p = Palette::grey();
    p.lemon = CLASSIC_COLOURS[11];
    p.led_off = CLASSIC_COLOURS[1];
    p.leaf = CLASSIC_COLOURS[12];
    p.stop = CLASSIC_COLOURS[3];
    p.body_hi = [150, 150, 170];
    p.body_lo = [20, 20, 28];
    p.btn_up_top = [134, 134, 152];
    p.btn_up_bot = [88, 88, 106];
    p.btn_dn_top = [78, 78, 96];
    p.btn_dn_bot = [104, 104, 122];
    p.glyph = [26, 26, 36];
    p.glyph_down = [16, 16, 24];
    p
}

/// Where the time display and the buttons were last drawn, for the tests to press them.
pub const TIME_RECT: &str = "test-decade-1990s-time";
pub const BUTTON_RECTS: &str = "test-decade-1990s-buttons";

/// LimAmp's time display and transport buttons in the panel between the displays, if there's room for them; they
/// work the preview.
pub fn controls(ui: &mut Ui, id: Id, panel: Rect, art: &Art, controls: &Controls, shown: &mut Shown, display_only: bool) {
    let Some(scale) = controls_scale(panel.size()) else { return };
    let painter = ui.painter_at(panel);
    let origin = pos2((panel.center().x - BLOCK_W * scale / 2.0).round(), (panel.center().y - BLOCK_H * scale / 2.0).round());
    let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
    // The time, in a dark display: the play indicator, the minus sign when it's the time left, and four digits.
    let left = controls.remaining && controls.length.is_some();
    let seconds = if left { controls.length.unwrap_or(0.0) - controls.time } else { controls.time };
    let total = seconds.max(0.0) as u64;
    let (minutes, secs) = ((total / 60) % 100, total % 60);
    let (tx, ty) = (22.0, 0.0);
    let display = Rect::from_min_max(at(tx - 3.0, ty - 2.0), at(tx + 74.0, ty + 15.0));
    bevel(&painter, display.expand(1.0), METAL_DARK, METAL_LIGHT);
    painter.rect_filled(display, 0.0, colour(0));
    // Stopped is paused at the start or at the end.
    let stopped = controls.time <= 0.0 || controls.length.is_some_and(|l| controls.time >= l - 0.05);
    let indicator = if !controls.paused { skin::IND_PLAY } else if stopped { skin::IND_STOP } else { skin::IND_PAUSE };
    art.put(&painter, indicator, at(tx, ty + 2.0), scale);
    art.put(&painter, if left { skin::MINUS } else { skin::NO_MINUS }, at(tx + 10.0, ty + 6.0), scale);
    for (x, d) in [(22.0, minutes / 10), (34.0, minutes % 10), (52.0, secs / 10), (64.0, secs % 10)] {
        art.put(&painter, skin::digit(d as u16), at(tx + x, ty), scale);
    }
    for y in [3.0, 8.0] {
        painter.rect_filled(Rect::from_min_size(at(tx + 45.0, ty + y), vec2(2.0, 2.0) * scale), 0.0, colour(11));
    }
    // For looking at only: the time, and nothing to click or press.
    if display_only {
        return;
    }
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(TIME_RECT), display));
    let tip = if left { crate::i18n::tr("The time left: click for the time played") } else { crate::i18n::tr("The time played: click for the time left") };
    let time = ui.interact(display, id.with("time"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    shown.over_control |= time.hovered();
    if time.clicked() {
        shown.actions.push(Action::Remaining);
    }
    // The five buttons, pressed while the pointer is down on one. Next has nothing to go to when the length isn't
    // known, so it's left dim and does nothing.
    let mut rects = Vec::with_capacity(BUTTONS.len());
    for (i, button) in BUTTONS.into_iter().enumerate() {
        let place = Rect::from_min_size(at(23.0 * i as f32, 17.0), vec2(23.0, 18.0) * scale);
        rects.push(place);
        let usable = button != Button::Next || controls.length.is_some();
        if !usable {
            let mut dim = painter.clone();
            dim.multiply_opacity(0.4);
            art.put(&dim, skin::cbutton(i as u16, false), place.min, scale);
            continue;
        }
        let response = ui.interact(place, id.with(("transport", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(button.tip());
        shown.over_control |= response.hovered();
        art.put(&painter, skin::cbutton(i as u16, response.is_pointer_button_down_on()), place.min, scale);
        if response.clicked() {
            shown.actions.push(Action::Transport(button));
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(BUTTON_RECTS), rects));
}

/// A one-pixel bevel: `light` along the top and left, `dark` along the bottom and right.
fn bevel(painter: &Painter, rect: Rect, light: Color32, dark: Color32) {
    let r = rect.shrink(0.5);
    painter.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, light));
    painter.line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, light));
    painter.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, dark));
    painter.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, dark));
}

//! 1990s, a media player's visualiser of the time, enlarged to big chunky pixels: a black display with its grid of dark
//! dots that fills all the space there is, the left channel in its left half and the right in its right. The analyser is
//! LimAmp's (bars of three pixels that jump up and fall back, peaks that hang and drop) with as many bars as fit rather
//! than 19, and as many rows, in the classic colours: green at the foot through yellow and orange to red at the top, row
//! by row, with light grey peaks. A click swaps the analysers for oscilloscopes, in the scope's colours (the preview
//! remembers which). When there's room, LimAmp's own time display and transport buttons are in the middle, drawn by
//! LimAmp's own code in this look's colours, and they work the preview: previous (back to the start), play, pause, stop
//! (stopped at the start) and next (to the end); a click on the time swaps elapsed and remaining.

use super::{Action, Controls, Inputs, Shown};
use crate::limamp_skin::{self as skin, Palette, Sheet, Sprite};
use crate::limamp_vis::{self, BARS, CLASSIC_COLOURS, HEIGHT};
use eframe::egui::{self, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// The fewest bars a channel is given before the pixels are made smaller.
const FEWEST: usize = 12;
/// The most, however wide the space: more than any screen gives them.
const MOST: usize = 1024;

/// One of the classic visualiser colours (see [`CLASSIC_COLOURS`]).
pub fn colour(i: usize) -> Color32 {
    let [r, g, b] = CLASSIC_COLOURS[i.min(CLASSIC_COLOURS.len() - 1)];
    Color32::from_rgb(r, g, b)
}

/// The colour of row `row` of a bar, counted from the foot, as LimAmp has it: the foot is the last of the 16.
pub fn row_colour(row: usize) -> Color32 {
    colour(17 - row.min(15))
}

/// One channel's bars, moving as LimAmp's do, however many there are. Levels are 0 to 16 whatever the rows.
#[derive(Clone, Debug)]
pub struct Analyser {
    pub bars: Vec<f32>,
    pub peaks: Vec<f32>,
    hang: Vec<u8>,
}

impl Default for Analyser {
    fn default() -> Self {
        Analyser { bars: vec![0.0; BARS], peaks: vec![0.0; BARS], hang: vec![0; BARS] }
    }
}

/// The strength of each frequency up to half the rate in the last `size` samples: 0 to about 1 for a full tone.
fn strengths(samples: &[f32], size: usize) -> Vec<f32> {
    let latest = &samples[samples.len().saturating_sub(size)..];
    let mut re = vec![0.0f32; size];
    let mut im = vec![0.0f32; size];
    for (i, (r, v)) in re.iter_mut().zip(latest).enumerate() {
        *r = v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (size - 1) as f32).cos());
    }
    limamp_vis::fft(&mut re, &mut im);
    (0..size / 2).map(|k| re[k].hypot(im[k]) / (size as f32 / 4.0)).collect()
}

impl Analyser {
    /// Another number of bars, those there keeping their heights.
    fn fit(&mut self, bars: usize) {
        self.bars.resize(bars, 0.0);
        self.peaks.resize(bars, 0.0);
        self.hang.resize(bars, 0);
    }

    /// Takes up the latest sound: bars on a log scale from 50 Hz to 16 kHz. Below 600 Hz a longer stretch of it is looked
    /// at, as many bars there are nearer together than a short one can tell apart.
    fn update(&mut self, samples: &[f32], rate: u32) {
        let rate = rate.max(8000) as f32;
        let (short, long) = if samples.is_empty() { (Vec::new(), Vec::new()) } else { (strengths(samples, 1024), strengths(samples, limamp_vis::TAP_FRAMES)) };
        let (lo, hi) = (50.0f32, (16000.0f32).min(rate * 0.45));
        let n = self.bars.len();
        for b in 0..n {
            let edge = |b: usize| lo * (hi / lo).powf(b as f32 / n as f32);
            let (from, to) = (edge(b), edge(b + 1));
            let spec = if from < 600.0 { &long } else { &short };
            let bin = rate / 2.0 / spec.len().max(1) as f32;
            let first = ((from / bin) as usize).min(spec.len());
            let last = ((to / bin).ceil() as usize).max(first + 1).min(spec.len());
            let top = spec[first..last].iter().copied().fold(0.0f32, f32::max);
            // Decibels from -54 up to 0 across the height, the highs tilted up a little, as LimAmp's.
            let db = 20.0 * top.max(1e-6).log10() + 9.0 * b as f32 / n as f32;
            let height = ((db + 54.0) / 54.0 * HEIGHT as f32).clamp(0.0, HEIGHT as f32);
            self.bars[b] = if height > self.bars[b] { height } else { (self.bars[b] - 0.8).max(height) };
            if self.bars[b] >= self.peaks[b] {
                self.peaks[b] = self.bars[b];
                self.hang[b] = 12;
            } else if self.hang[b] > 0 {
                self.hang[b] -= 1;
            } else {
                self.peaks[b] = (self.peaks[b] - 0.4).max(self.bars[b]);
            }
        }
    }

    fn is_still(&self) -> bool {
        self.bars.iter().chain(&self.peaks).all(|b| *b <= 0.0)
    }
}

/// The two channels' analysers.
#[derive(Clone, Debug, Default)]
pub struct Analysers {
    pub channels: [Analyser; 2],
}

impl Analysers {
    /// Each takes up its channel's latest sound, or falls with nothing playing.
    pub fn advance(&mut self, inputs: &Inputs) {
        for (analyser, samples) in self.channels.iter_mut().zip(inputs.samples) {
            analyser.update(if inputs.playing { samples } else { &[] }, inputs.rate);
        }
    }

    pub fn settling(&self) -> bool {
        self.channels.iter().any(|a| !a.is_still())
    }
}

/// Where everything goes in a space: the display covers all of it.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// A pixel's width and height.
    pub pixel: f32,
    /// Each channel's bars.
    pub bars: usize,
    /// Rows of pixels, the top one cut by the edge when they don't go in evenly.
    pub rows: usize,
    /// Where the time and buttons go, empty when there's no room.
    pub middle: Rect,
    /// Each channel's part of the display.
    pub halves: [Rect; 2],
}

/// Lays the display out: pixels as big as let 16 rows fit the height and `FEWEST` bars fit each half, a whole number of
/// the screen's own pixels (a fractional size leaves some gaps wider than others), then bars and rows to fill it.
pub fn layout(rect: Rect, ppp: f32) -> Layout {
    let ppp = ppp.max(0.5);
    let wide = controls_scale(vec2(rect.width() * 0.4, rect.height())).map_or(0.0, |scale| (BLOCK_W + 2.0 * MARGIN) * scale + 1.0);
    let middle = Rect::from_center_size(rect.center(), vec2(wide, if wide > 0.0 { rect.height() } else { 0.0 }));
    let halves = [Rect::from_min_max(rect.min, pos2(middle.left(), rect.bottom())), Rect::from_min_max(pos2(middle.right(), rect.top()), rect.max)];
    let half = halves[0].width();
    let fits = (rect.height() / HEIGHT as f32).min(half / (FEWEST * 4) as f32);
    let pixel = (fits * ppp).floor().max(1.0) / ppp;
    let bars = (((half + pixel) / (4.0 * pixel)) as usize).clamp(1, MOST);
    Layout { pixel, bars, rows: ((rect.height() / pixel).ceil() as usize).max(1), middle, halves }
}

// The metal round the time display.
const METAL_LIGHT: Color32 = Color32::from_rgb(120, 120, 140);
const METAL_DARK: Color32 = Color32::from_rgb(20, 20, 28);

/// Draws the display over all of `rect`; gives back the middle, where the time and buttons go.
pub fn paint(painter: &Painter, rect: Rect, analysers: &mut Analysers, inputs: &Inputs, scope: bool) -> Rect {
    painter.rect_filled(rect, 0.0, colour(0));
    let ppp = painter.ctx().pixels_per_point().max(0.5);
    let Layout { pixel, bars, rows, middle, halves } = layout(rect, ppp);
    // The gap between pixels: one screen pixel once they're big enough to spare it.
    let gap = if pixel * ppp >= 3.0 { 1.0 / ppp } else { 0.0 };
    let snap = |v: f32| (v * ppp).round() / ppp;
    let mut mesh = egui::Mesh::default();
    // Rows are counted from the foot, which is on the bottom edge.
    let foot = snap(rect.bottom());
    for (c, half) in halves.into_iter().enumerate() {
        let across = (half.width() / pixel).ceil().max(1.0) as usize;
        // The left channel starts at the left edge and the right one ends at the right edge, so both edges are filled.
        let width = bars * 4 - 1;
        let start = if c == 0 { snap(half.left()) } else { snap(half.right() - width as f32 * pixel) };
        let clip = |r: Rect| r.intersect(half);
        let cell = |x: i32, row: usize| {
            let (left, top) = (start + x as f32 * pixel, foot - (row + 1) as f32 * pixel);
            clip(Rect::from_min_size(pos2(left, top), vec2(pixel - gap, pixel - gap)))
        };
        let mut put = |x: i32, row: usize, shade: Color32| {
            let r = cell(x, row);
            if r.is_positive() {
                mesh.add_colored_rect(r, shade);
            }
        };
        // The grid of dark dots, every other pixel of every other row, over the whole half.
        let from = if c == 0 { 0 } else { -(across as i32) };
        for row in (0..rows).step_by(2) {
            for x in (from..across as i32).filter(|x| x % 2 == 0) {
                put(x, row, colour(1));
            }
        }
        if scope {
            // The scope across the whole half, each point joined to the last, coloured by how far it is from the middle.
            let samples = inputs.samples[c];
            // From where the wave rises through zero, so it holds still.
            let begin = samples.windows(2).take(samples.len().saturating_sub(across * 2)).position(|w| w[0] <= 0.0 && w[1] > 0.0).unwrap_or(0);
            let first = if c == 0 { 0 } else { ((half.left() - start) / pixel).floor() as i32 };
            let mut last = None;
            for i in 0..=across {
                let v = samples.get(begin + i * 2).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
                let row = ((v + 1.0) * 0.5 * (rows - 1) as f32).round() as usize;
                let before = last.unwrap_or(row);
                for y in row.min(before)..=row.max(before) {
                    let away = (y as f32 - (rows - 1) as f32 / 2.0).abs() * 8.0 / rows as f32;
                    put(first + i as i32, y, colour(18 + (away as usize).min(4)));
                }
                last = Some(row);
            }
        } else {
            let analyser = &mut analysers.channels[c];
            analyser.fit(bars);
            let high = |level: f32| (level * rows as f32 / HEIGHT as f32).round() as usize;
            for b in 0..bars {
                for x in 0..3 {
                    let x = (b * 4 + x) as i32;
                    for row in 0..high(analyser.bars[b]).min(rows) {
                        put(x, row, row_colour(row * HEIGHT / rows));
                    }
                    let peak = high(analyser.peaks[b]).min(rows);
                    if peak > 0 {
                        put(x, peak - 1, colour(23));
                    }
                }
            }
        }
    }
    painter.add(mesh);
    middle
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

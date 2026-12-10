//! The Decade slider's looks for the display over music in the preview: the same sound shown as six decades might
//! have shown it, from a 1970s tape deck's VU meters to a 2020s ribbon of light. The 1980s look is the text spectrum
//! (`text_spectrum`), which the preview draws as it always has, and the default; the others are drawn here with
//! egui's painter, every picture made in code. Each look is given the same [`Inputs`] and keeps what it needs from
//! one frame to the next in [`State`]: the meters' needles, the dolphin's timetable, the waveform's history and the
//! ribbon's swells.

use crate::text_spectrum::Smoothed;
use eframe::egui::{self, Color32, Key, Pos2, Rect, Response, Sense, Ui, pos2, vec2};

mod car;
mod chunky;
pub mod demo;
mod pocket;
mod spatial;
mod tape;

/// The look of the display over music.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Decade {
    /// Two amber VU meters on a hi-fi's panel.
    Seventies,
    /// The text spectrum.
    #[default]
    Eighties,
    /// Two tiny spectrum analysers in big pixels, or oscilloscopes.
    Nineties,
    /// A car stereo's blue dot-matrix skyline, and its dolphin.
    Noughties,
    /// A touch-screen player's waveform on frosted glass.
    Tens,
    /// A ribbon of light in smoked glass.
    Twenties,
}

impl Decade {
    pub const ALL: [Decade; 6] = [Decade::Seventies, Decade::Eighties, Decade::Nineties, Decade::Noughties, Decade::Tens, Decade::Twenties];

    /// How it's kept in the settings.
    pub fn id(self) -> &'static str {
        match self {
            Decade::Seventies => "1970s",
            Decade::Eighties => "1980s",
            Decade::Nineties => "1990s",
            Decade::Noughties => "2000s",
            Decade::Tens => "2010s",
            Decade::Twenties => "2020s",
        }
    }

    pub fn from_id(id: &str) -> Option<Decade> {
        Decade::ALL.into_iter().find(|d| d.id() == id.trim())
    }

    /// What the slider's stop says.
    pub fn label(self) -> &'static str {
        match self {
            Decade::Seventies => crate::i18n::tr("1970s"),
            Decade::Eighties => crate::i18n::tr("1980s"),
            Decade::Nineties => crate::i18n::tr("1990s"),
            Decade::Noughties => crate::i18n::tr("2000s"),
            Decade::Tens => crate::i18n::tr("2010s"),
            Decade::Twenties => crate::i18n::tr("2020s"),
        }
    }

    /// The look's name, in the stop's tooltip.
    pub fn name(self) -> &'static str {
        match self {
            Decade::Seventies => crate::i18n::tr("Tape deck"),
            Decade::Eighties => crate::i18n::tr("Text mode"),
            Decade::Nineties => crate::i18n::tr("Winamp"),
            Decade::Noughties => crate::i18n::tr("Car stereo"),
            Decade::Tens => crate::i18n::tr("Pocket player"),
            Decade::Twenties => crate::i18n::tr("Spatial audio"),
        }
    }

    /// What hovering over the display says (the 1980s look has its own, from the preview).
    pub fn hover(self, scope: bool) -> &'static str {
        match self {
            Decade::Seventies => crate::i18n::tr("VU meters for the left and right channels"),
            Decade::Eighties => crate::i18n::tr("The sound's spectrum"),
            Decade::Nineties if scope => crate::i18n::tr("The left and right channels as oscilloscopes; click for their spectra"),
            Decade::Nineties => crate::i18n::tr("The left and right channels' spectra; click for oscilloscopes"),
            Decade::Noughties => crate::i18n::tr("The sound's spectrum as a city skyline, the left channel then the right"),
            Decade::Tens => crate::i18n::tr("The sound's waveform, scrolling away from the playhead"),
            Decade::Twenties => crate::i18n::tr("The sound as a ribbon: bass billows it, treble ripples its edges, and stereo pulls it into two strands"),
        }
    }

    fn index(self) -> usize {
        Decade::ALL.iter().position(|d| *d == self).unwrap_or(1)
    }
}

/// What every look is given, each frame.
pub struct Inputs<'a> {
    /// The left and right channels' bands, low to high, with their peaks (the text spectrum's own, so they fall as
    /// it does). For a mono sound, both are the whole sound's.
    pub bands: [&'a Smoothed; 2],
    /// The latest sound, left and right, oldest first: where the FFT takes its own.
    pub samples: [&'a [f32]; 2],
    pub rate: u32,
    /// Playing, rather than paused, stopped or at its end.
    pub playing: bool,
}

/// What the looks keep from one frame to the next.
pub struct State {
    meters: tape::Meters,
    dolphin: car::Dolphin,
    waveform: pocket::Waveform,
    ribbon: spatial::Ribbon,
    /// The file's cover picture, as stored, and made small for the 2010s glass once it's first wanted.
    cover: Option<crate::sound::Picture>,
    cover_texture: Option<egui::TextureHandle>,
    cover_read: bool,
    last_frame: Option<std::time::Instant>,
}

impl Default for State {
    fn default() -> Self {
        // The dolphin's timetable is seeded from the clock, so it differs from one playing to the next.
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        State::new(seed, None)
    }
}

impl State {
    pub fn new(seed: u64, cover: Option<crate::sound::Picture>) -> State {
        State { meters: Default::default(), dolphin: car::Dolphin::new(seed), waveform: Default::default(), ribbon: Default::default(), cover, cover_texture: None, cover_read: false, last_frame: None }
    }

    pub fn set_cover(&mut self, cover: Option<crate::sound::Picture>) {
        self.cover = cover;
        self.cover_texture = None;
        self.cover_read = false;
    }

    /// The seconds since the last frame (none at the first, and never more than a tenth, so a stall doesn't fling
    /// the needles). With no speakers (a picture) the window mixes a thirtieth of a second each frame, so that's the
    /// time that passes.
    pub fn tick(&mut self, mixed_by_window: bool) -> f32 {
        let now = std::time::Instant::now();
        let since = self.last_frame.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        self.last_frame = Some(now);
        if mixed_by_window { 1.0 / 30.0 } else { since.min(0.1) }
    }

    /// Moves the chosen look on by `dt` seconds.
    pub fn advance(&mut self, decade: Decade, inputs: &Inputs, dt: f32) {
        match decade {
            Decade::Seventies => self.meters.advance(inputs, dt),
            Decade::Noughties => {
                self.dolphin.advance(dt, inputs.playing);
            }
            Decade::Tens => self.waveform.advance(inputs.samples, inputs.rate, dt, inputs.playing),
            Decade::Twenties => self.ribbon.advance(inputs, dt),
            Decade::Eighties | Decade::Nineties => {}
        }
    }

    /// Whether the look is still moving by itself (a needle falling back, the dolphin mid-leap, the ribbon calming),
    /// so the window should be drawn again soon although nothing is playing.
    pub fn settling(&self, decade: Decade) -> bool {
        match decade {
            Decade::Seventies => self.meters.settling(),
            Decade::Noughties => self.dolphin.leaping(),
            Decade::Twenties => self.ribbon.settling(),
            Decade::Eighties | Decade::Nineties | Decade::Tens => false,
        }
    }

    #[cfg(test)]
    pub fn has_cover(&self) -> bool {
        self.cover.is_some()
    }

    /// For a picture: the dolphin leaps now.
    pub fn leap_now(&mut self) {
        self.dolphin.leap_now();
    }

    /// Draws the look in `rect`. `scope` is the 1990s look's choice of oscilloscopes over spectra.
    pub fn paint(&mut self, ui: &Ui, rect: Rect, decade: Decade, inputs: &Inputs, scope: bool) {
        let painter = ui.painter_at(rect);
        match decade {
            Decade::Seventies => tape::paint(&painter, rect, &self.meters),
            Decade::Eighties => {}
            Decade::Nineties => chunky::paint(&painter, rect, inputs, scope),
            Decade::Noughties => car::paint(&painter, rect, inputs, &self.dolphin),
            Decade::Tens => {
                self.read_cover(ui.ctx());
                pocket::paint(&painter, rect, &self.waveform, self.cover_texture.as_ref());
            }
            Decade::Twenties => spatial::paint(&painter, rect, &self.ribbon, inputs.playing),
        }
    }

    /// The cover made very small, so that stretched over the glass it's a soft wash of its colours.
    fn read_cover(&mut self, ctx: &egui::Context) {
        if !self.cover_read {
            self.cover_read = true;
            self.cover_texture = self.cover.as_ref().and_then(|p| crate::cover_art::small(p, 6)).map(|small| {
                let image = egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba);
                ctx.load_texture("decade-cover", image, egui::TextureOptions::LINEAR)
            });
        }
    }
}

/// The Decade slider: six stops, 1970s to 2020s, each with its look's name as a tooltip. Click or drag to choose;
/// the arrow keys move it when it has the focus.
pub fn slider(ui: &mut Ui, decade: &mut Decade) -> Response {
    const STOP: f32 = 46.0;
    let (rect, mut response) = ui.allocate_exact_size(vec2(STOP * Decade::ALL.len() as f32, 30.0), Sense::click_and_drag());
    let stop_at = |x: f32| (((x - rect.left()) / STOP).floor().max(0.0) as usize).min(Decade::ALL.len() - 1);
    let x_of = |i: usize| rect.left() + STOP * (i as f32 + 0.5);
    let mut chosen = decade.index();
    if (response.clicked() || response.dragged())
        && let Some(at) = response.interact_pointer_pos()
    {
        chosen = stop_at(at.x);
    }
    if response.has_focus() {
        let (back, on) = ui.input(|i| (i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
        if back {
            chosen = chosen.saturating_sub(1);
        }
        if on {
            chosen = (chosen + 1).min(Decade::ALL.len() - 1);
        }
    }
    if chosen != decade.index() {
        *decade = Decade::ALL[chosen];
        response.mark_changed();
    }
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::slider(enabled, chosen as f64, crate::i18n::tr("Decade")));
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let painter = ui.painter();
        let track_y = rect.top() + 8.0;
        // The rail, filled up to the chosen stop as egui's own sliders are.
        let rail = visuals.weak_text_color().gamma_multiply(0.45);
        let accent = if enabled { visuals.selection.bg_fill } else { visuals.weak_text_color() };
        painter.line_segment([pos2(x_of(0), track_y), pos2(x_of(Decade::ALL.len() - 1), track_y)], egui::Stroke::new(3.0, rail));
        painter.line_segment([pos2(x_of(0), track_y), pos2(x_of(chosen), track_y)], egui::Stroke::new(3.0, accent));
        for (i, d) in Decade::ALL.iter().enumerate() {
            let at = pos2(x_of(i), track_y);
            let text_colour = if i == chosen { visuals.strong_text_color() } else { visuals.weak_text_color() };
            if i == chosen {
                painter.circle(at, 6.5, accent, egui::Stroke::new(1.5, visuals.widgets.active.fg_stroke.color));
            } else {
                painter.circle_filled(at, 3.5, if i < chosen { accent } else { visuals.weak_text_color() });
            }
            painter.text(pos2(at.x, rect.bottom()), egui::Align2::CENTER_BOTTOM, d.label(), egui::FontId::proportional(11.5), text_colour);
        }
        if response.has_focus() {
            painter.rect_stroke(rect.expand(1.0), 3.0, visuals.selection.stroke, egui::StrokeKind::Outside);
        }
    }
    // The tooltip names the stop the pointer is over.
    if let Some(at) = response.hover_pos() {
        response = response.on_hover_text(Decade::ALL[stop_at(at.x)].name());
    }
    response
}

/// `values` gathered into `n`, each the loudest of those it covers (spread out when there are fewer than `n`).
pub fn regroup(values: &[f32], n: usize) -> Vec<f32> {
    if values.is_empty() {
        return vec![0.0; n];
    }
    let len = values.len();
    (0..n)
        .map(|i| {
            let from = i * len / n;
            let to = ((i + 1) * len / n).max(from + 1).min(len);
            values[from..to].iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

/// The root of the mean square of the last `n` samples.
pub fn rms(samples: &[f32], n: usize) -> f32 {
    let tail = &samples[samples.len().saturating_sub(n)..];
    if tail.is_empty() {
        return 0.0;
    }
    (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt()
}

/// The loudest of the last `n` samples.
pub fn peak(samples: &[f32], n: usize) -> f32 {
    samples[samples.len().saturating_sub(n)..].iter().fold(0.0, |m, s| m.max(s.abs()))
}

/// Eases `value` towards `target`, taking about `seconds` to go most of the way.
fn ease(value: &mut f32, target: f32, seconds: f32, dt: f32) {
    *value += (target - *value) * (1.0 - (-dt / seconds.max(1e-3)).exp());
}

/// A small, steady scramble of a number, for things that look random but are the same every frame.
fn hash(n: u32) -> u32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

/// One colour to another, `t` of the way.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(channel(a.r(), b.r()), channel(a.g(), b.g()), channel(a.b(), b.b()), channel(a.a(), b.a()))
}

/// A rectangle shaded from one colour at the top to another at the bottom.
fn gradient(mesh: &mut egui::Mesh, rect: Rect, top: Color32, bottom: Color32) {
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

/// A strip along a run of points, `top` and `bottom` edges given for each, coloured at each edge.
fn ribbon_strip(mesh: &mut egui::Mesh, edges: &[(Pos2, Pos2, Color32, Color32)]) {
    for (i, (top, bottom, top_colour, bottom_colour)) in edges.iter().enumerate() {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(*top, *top_colour);
        mesh.colored_vertex(*bottom, *bottom_colour);
        if i > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base + 1, base);
        }
    }
}

#[cfg(test)]
mod tests;

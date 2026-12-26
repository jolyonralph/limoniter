//! The Decade slider's looks for the display over music in the preview: the same sound shown as six decades might
//! have shown it, from a 1970s tape deck's VU meters to a 2020s ribbon of light. The 1980s look is the text spectrum
//! (`text_spectrum`), which the preview draws as it always has, and the default; the others are drawn here with
//! egui's painter, every picture made in code. Each look is given the same [`Inputs`] and keeps what it needs from
//! one frame to the next in [`State`]: the meters' needles, the dolphin's timetable, the waveform's history and the
//! ribbon's swells.

use crate::text_spectrum::Smoothed;
use eframe::egui::{self, Color32, Key, Pos2, Rect, Response, Sense, Ui, pos2, vec2};

pub(crate) mod car;
pub(crate) mod chunky;
pub(crate) mod deck;
pub mod demo;
mod field;
pub(crate) mod pocket;
pub(crate) mod spatial;
mod tape;

pub use spatial::{Energy, SpatialPrefs};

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
            Decade::Twenties => crate::i18n::tr("The sound as ribbons of light, one for each part of the spectrum: move the mouse over them, click, drag to turn them, scroll to push them back"),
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

/// What the looks' controls show and change: where the player is, and the choices kept for the looks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    /// Seconds played, and how long the whole is (when it's known).
    pub time: f64,
    pub length: Option<f64>,
    pub paused: bool,
    pub looping: bool,
    /// The preview's volume in percent, and whether it's muted.
    pub volume: u8,
    pub muted: bool,
    /// The 1990s look's oscilloscopes rather than spectra.
    pub scope: bool,
    /// The 2000s look's display colour, one of [`CAR_COLOURS`].
    pub car_colour: u8,
    /// The 2020s look's options.
    pub spatial: SpatialPrefs,
    /// The 1970s deck's keys, as the player has them.
    pub keys: deck::Keys,
    /// The 2000s display shows the playing time and the scrolling name rather than the skyline.
    pub car_name: bool,
    /// The 1990s look's time display shows the time left rather than the time played.
    pub remaining: bool,
}

/// What a click or a turn on a look asks the player to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Swap the 1990s look's spectra and oscilloscopes.
    Scope,
    /// Go to so many seconds in.
    Seek(f64),
    PlayPause,
    Loop,
    /// The volume, in percent, turned to; it unmutes.
    Volume(u8),
    Mute,
    /// The 2000s display's colour.
    CarColour(u8),
    /// The 2020s look's options, as a pill changed them.
    Spatial(SpatialPrefs),
    /// A key of the 1970s deck pressed.
    Tape(deck::Key),
    /// The 1970s counter set to 000 where the tape is: just now, or still held there.
    TapeZero { pressed: bool },
    /// The 2000s display swapped between the skyline and the name.
    CarName,
    /// One of the 1990s look's transport buttons.
    Transport(chunky::Button),
    /// The 1990s look's time display swapped between the time played and the time left.
    Remaining,
}

/// What showing a look gave: what its controls asked for, and whether the pointer is over one of them (so the
/// strip's own tooltip stands aside).
#[derive(Debug, Default)]
pub struct Shown {
    pub actions: Vec<Action>,
    pub over_control: bool,
}

/// How many colours the 2000s display has, on its preset buttons.
pub const CAR_COLOURS: usize = car::COLOURS.len();

/// The volume's detents: the 2000s knob turns it in steps of this many percent.
pub const VOLUME_STEP: u8 = 5;

/// The volume `steps` detents on from `volume` (back, for negative steps), landing on whole steps.
pub fn step_volume(volume: u8, steps: i32) -> u8 {
    let step = i32::from(VOLUME_STEP);
    let at = i32::from(volume.min(100));
    // From between two detents, the first step goes to the next one along.
    let base = if steps > 0 { at / step } else { (at + step - 1) / step };
    ((base + steps).clamp(0, 100 / step) * step) as u8
}

/// The gain the preview plays at for a volume: a curve, so each step sounds about as big as the last.
pub fn gain(volume: u8, muted: bool) -> f32 {
    if muted {
        return 0.0;
    }
    let v = f32::from(volume.min(100)) / 100.0;
    v * v
}

/// The track's title and artist, from its tags (or its file's name), for the 2010s look.
#[derive(Clone, Debug, Default)]
pub struct Track {
    pub title: String,
    pub artist: String,
    /// The title or the artist came from the file's tags (the title is otherwise its name).
    pub tagged: bool,
}

/// What the looks keep from one frame to the next.
pub struct State {
    meters: tape::Meters,
    /// LimAmp's digits and buttons for the 1990s look, made once it's first shown.
    limamp_art: Option<chunky::Art>,
    deck: deck::Deck,
    /// The deck's keys as last given, so it can tell whether its keys are still moving.
    deck_keys: deck::Keys,
    analysers: chunky::Analysers,
    car: car::Car,
    pocket: pocket::Pocket,
    ribbons: spatial::Ribbons,
    track: Track,
    /// The file's cover picture, as stored; made into pictures for the 2010s look once it's first wanted.
    cover: Option<crate::sound::Picture>,
    covers: Option<pocket::Covers>,
    /// The cover's dominant colours, for the 2020s look's adaptive palette, worked out once it's first wanted.
    cover_colours: Option<Vec<egui::ecolor::Hsva>>,
    last_frame: Option<std::time::Instant>,
}

impl Default for State {
    fn default() -> Self {
        // The dolphin's timetable and the sparkles are seeded from the clock, so they differ from one playing to
        // the next.
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        State::new(seed, None)
    }
}

impl State {
    pub fn new(seed: u64, cover: Option<crate::sound::Picture>) -> State {
        State { meters: Default::default(), limamp_art: None, deck: Default::default(), deck_keys: deck::Keys::default(), analysers: Default::default(), car: car::Car::new(seed), pocket: Default::default(), ribbons: spatial::Ribbons::new(seed), track: Track::default(), cover, covers: None, cover_colours: None, last_frame: None }
    }

    pub fn set_cover(&mut self, cover: Option<crate::sound::Picture>) {
        self.cover = cover;
        self.covers = None;
        self.cover_colours = None;
    }

    pub fn set_track(&mut self, track: Track) {
        self.track = track;
    }

    /// Keeps a sound file's bytes, so the 2010s look can draw its whole waveform, worked out in the background the
    /// first time it's shown.
    pub fn keep_for_overview(&mut self, bytes: std::sync::Arc<[u8]>, name: &str, seconds: f64) {
        self.pocket.overview.keep(bytes, name, seconds);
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
    pub fn advance(&mut self, decade: Decade, inputs: &Inputs, controls: &Controls, dt: f32) {
        match decade {
            Decade::Seventies => {
                self.meters.advance(inputs, dt);
                self.deck.advance(dt, controls.keys);
                self.deck_keys = controls.keys;
            }
            Decade::Nineties => self.analysers.advance(inputs),
            Decade::Noughties => self.car.advance(dt, inputs.playing, controls.car_name),
            Decade::Tens => self.pocket.advance(inputs, controls, dt),
            Decade::Twenties => self.ribbons.advance(inputs, controls.spatial, dt),
            Decade::Eighties => {}
        }
    }

    /// Whether the look is still moving by itself (a needle falling back, the dolphin mid-leap, the faceplate
    /// dropping, the ribbons calming, the waveform being worked out), so the window should be drawn again soon
    /// although nothing is playing.
    pub fn settling(&self, decade: Decade) -> bool {
        match decade {
            Decade::Seventies => self.meters.settling() || self.deck.settling(self.deck_keys),
            Decade::Nineties => self.analysers.settling(),
            Decade::Noughties => self.car.settling(),
            Decade::Tens => self.pocket.overview.working(),
            Decade::Twenties => self.ribbons.settling(),
            Decade::Eighties => false,
        }
    }

    #[cfg(test)]
    pub fn has_cover(&self) -> bool {
        self.cover.is_some()
    }

    #[cfg(test)]
    pub fn car(&mut self) -> &mut car::Car {
        &mut self.car
    }

    #[cfg(test)]
    pub fn overview(&self) -> Option<std::sync::Arc<Vec<f32>>> {
        self.pocket.overview.peaks.clone()
    }

    /// For a picture: the dolphin leaps now.
    /// For a picture: the 1970s counter set so it reads `reading` at `time`.
    pub fn counter_reads(&mut self, reading: f64, time: f64) {
        self.deck.reset = deck::reset_for(time, reading);
    }

    pub fn deck(&mut self) -> &mut deck::Deck {
        &mut self.deck
    }

    pub fn leap_now(&mut self) {
        self.car.dolphin.leap_now();
    }

    /// For a picture: the 2000s faceplate taken off, already fallen away.
    /// For a picture: the 2020s look's pointer held at a place (fractions across and down the strip).
    pub fn pointer_at(&mut self, across: f32, down: f32) {
        self.ribbons.field.pinned = Some(egui::vec2(across, down));
    }

    /// For a picture: the 2020s field held turned, as if mid-drag.
    pub fn turned(&mut self, yaw: f32, pitch: f32) {
        self.ribbons.field.held_turn = Some((yaw, pitch));
    }

    #[cfg(test)]
    pub fn ribbons(&mut self) -> &mut spatial::Ribbons {
        &mut self.ribbons
    }

    pub fn faceplate_off(&mut self) {
        self.car.detach();
        self.car.off = 1.0;
    }

    /// Draws the look in `rect`, with its controls working.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, decade: Decade, inputs: &Inputs, controls: &Controls) -> Shown {
        self.show_as(ui, rect, decade, inputs, controls, false)
    }

    /// Draws the look in `rect` for looking at only, as the Auto DJ tab does: each look leaves out its controls (the
    /// deck's keys, the car stereo's knob and buttons, the pocket player's touch icons, the glass's pills), nothing in
    /// it answers the pointer, and so it never asks for anything.
    pub fn show_display_only(&mut self, ui: &mut Ui, rect: Rect, decade: Decade, inputs: &Inputs, controls: &Controls) -> Shown {
        self.show_as(ui, rect, decade, inputs, controls, true)
    }

    fn show_as(&mut self, ui: &mut Ui, rect: Rect, decade: Decade, inputs: &Inputs, controls: &Controls, display_only: bool) -> Shown {
        let mut shown = Shown::default();
        let id = egui::Id::unique("decade-look");
        match decade {
            // The deck's meters with the counter between them, and nothing to press.
            Decade::Seventies if display_only && rect.width() >= deck::DISPLAY_ONLY_NARROWEST => deck::show_display_only(ui, rect, &self.meters, &mut self.deck, controls),
            // The whole deck when the strip was made tall enough for it, the meters alone otherwise.
            Decade::Seventies if !display_only && rect.height() >= deck::height(deck::NARROWEST) - 1.0 => deck::show(ui, id, rect, &self.meters, &mut self.deck, controls, &mut shown),
            Decade::Seventies => tape::paint(&ui.painter_at(rect), rect, &self.meters),
            Decade::Eighties => {}
            Decade::Nineties => {
                let panel = chunky::paint(&ui.painter_at(rect), rect, &mut self.analysers, inputs, controls.scope);
                if !display_only {
                    let response = ui.interact(rect, id.with("scope"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        shown.actions.push(Action::Scope);
                    }
                }
                // LimAmp's time and buttons between the displays, when there's room (made after, so they're on top).
                // For looking at only, the time alone.
                if chunky::controls_scale(panel.size()).is_some() {
                    let art = self.limamp_art.get_or_insert_with(|| chunky::Art::new(ui.ctx()));
                    chunky::controls(ui, id, panel, art, controls, &mut shown, display_only);
                }
            }
            Decade::Noughties => car::show(ui, id, rect, inputs, controls, &self.track, &mut self.car, &mut shown, display_only),
            Decade::Tens => {
                if self.covers.is_none() {
                    self.covers = Some(pocket::Covers::make(ui.ctx(), self.cover.as_ref()));
                }
                self.pocket.overview.start_if_wanted();
                let covers = self.covers.as_ref().expect("made just above");
                pocket::show(ui, id, rect, &self.pocket, covers, &self.track, controls, &mut shown, display_only);
            }
            Decade::Twenties => {
                if self.cover_colours.is_none() {
                    let small = self.cover.as_ref().and_then(|p| crate::cover_art::small(p, 32));
                    self.cover_colours = Some(small.map_or_else(Vec::new, |s| spatial::dominant_colours(&s.rgba)));
                }
                let colours = self.cover_colours.as_deref();
                spatial::show(ui, id, rect, &mut self.ribbons, controls, colours, self.cover.is_some(), inputs.playing, &mut shown, display_only);
            }
        }
        shown
    }
}

/// How tall the strip is for a look for looking at only: the usual height, or for the 1970s look the deck's upper half
/// (its meters and counter) when the strip is wide enough for it.
pub fn display_only_height(decade: Decade, width: f32, usual: f32) -> f32 {
    if decade == Decade::Seventies && width >= deck::DISPLAY_ONLY_NARROWEST { deck::display_only_height(width).max(usual) } else { usual }
}

/// How tall the strip is for a look: the text's four rows (`usual`), or, for the 1970s look, the whole tape deck when
/// the strip is wide enough and the preview has the `room` for it.
pub fn strip_height(decade: Decade, width: f32, usual: f32, room: f32) -> f32 {
    if decade == Decade::Seventies && deck::fits(width, room) { deck::height(width).max(usual) } else { usual }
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

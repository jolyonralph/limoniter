//! 2000s, car stereo: a detachable faceplate in glossy black, and a dot-matrix display where the spectrum is a city
//! skyline at night. Every so often, for reasons known only to the maker, a tiny pixel dolphin leaps across it. Its
//! controls all work: the knob turns the preview's volume (and mutes it, pressed in the middle), the six preset
//! buttons choose the display's colour, and the release button takes the faceplate off, leaving the bare chassis.

use super::{Action, Controls, Inputs, Shown, Track, gradient, hash, mix};
use eframe::egui::{self, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// How long the dolphin is in the air, in seconds.
pub const LEAP_SECONDS: f32 = 2.6;
/// The shortest and longest wait between leaps, in seconds of playing.
pub const SOONEST: f32 = 20.0;
pub const LATEST: f32 = 60.0;

/// When and where the dolphin leaps: at random, from a seeded generator, every 20 to 60 seconds of playing, from
/// anywhere in the first half of the display, over half its width.
#[derive(Clone, Debug)]
pub struct Dolphin {
    seed: u64,
    /// Seconds of playing until the next leap.
    pub until_next: f32,
    /// Seconds into the leap under way.
    pub leap: Option<f32>,
    /// Where the leap under way took off, as a share of the display's width (0 to a half).
    pub start: f32,
}

impl Dolphin {
    pub fn new(seed: u64) -> Dolphin {
        let mut dolphin = Dolphin { seed: (seed ^ 0x9E37_79B9_7F4A_7C15).max(1), until_next: 0.0, leap: None, start: 0.0 };
        dolphin.until_next = dolphin.wait();
        dolphin
    }

    /// The next number from the generator (xorshift*), as a fraction from 0 to 1.
    fn unit(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn wait(&mut self) -> f32 {
        SOONEST + (LATEST - SOONEST) * self.unit()
    }

    /// Moves on by `dt` seconds. The wait only counts down while playing; a leap under way finishes either way (a
    /// dolphin doesn't stop in mid-air). Says whether a leap began.
    pub fn advance(&mut self, dt: f32, playing: bool) -> bool {
        if let Some(t) = &mut self.leap {
            *t += dt;
            if *t >= LEAP_SECONDS {
                self.leap = None;
            }
        }
        if !playing {
            return false;
        }
        self.until_next -= dt;
        if self.until_next > 0.0 {
            return false;
        }
        self.leap = Some(-self.until_next);
        self.start = 0.5 * self.unit();
        self.until_next += self.wait();
        true
    }

    /// Where the leap under way takes off and comes down across a display `width` wide: from somewhere in its first
    /// half, half its width further on (at most its right edge).
    pub fn span(&self, width: f32) -> (f32, f32) {
        let from = self.start.clamp(0.0, 0.5) * width;
        (from, from + width / 2.0)
    }

    pub fn leaping(&self) -> bool {
        self.leap.is_some()
    }

    pub fn leap_now(&mut self) {
        self.leap = Some(0.0);
        self.start = 0.5 * self.unit();
    }
}

/// A building of the skyline, in the display's dots: where it starts, how wide and how tall it is, and how high its
/// peak light hangs (0 for none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Building {
    pub x: usize,
    pub width: usize,
    pub height: usize,
    pub light: usize,
}

/// The skyline for some bands across `columns` dots and `rows` high, low notes at the left. Each building stands on
/// the band under its middle: as many rows as that band's level of the whole height, but never lower than its own
/// few floors, so the city is still there in the quiet. Its peak shows as a light hanging above it.
pub fn skyline(levels: &[f32], peaks: &[f32], columns: usize, rows: usize, seed: u32) -> Vec<Building> {
    let mut out = Vec::new();
    let mut x = 0;
    let mut i = 0;
    while x + 2 <= columns {
        let h = hash(seed.wrapping_add(i));
        let width = (2 + (h % 3) as usize).min(columns - x);
        let floors = (1 + (h >> 8) % 3) as usize;
        let middle = (x as f32 + width as f32 / 2.0) / columns as f32;
        let band = ((middle * levels.len() as f32) as usize).min(levels.len().saturating_sub(1));
        let level = levels.get(band).copied().unwrap_or(0.0);
        let height = (level.clamp(0.0, 1.0) * rows as f32).round().max(floors.min(rows) as f32) as usize;
        let peak = (peaks.get(band).copied().unwrap_or(0.0).clamp(0.0, 1.0) * rows as f32).round() as usize;
        out.push(Building { x, width, height, light: if peak > height { peak } else { 0 } });
        x += width + 1;
        i += 1;
    }
    out
}

/// The dolphin, facing right, as the display's dots: the dorsal fin, the body and beak, the tail's flukes at the
/// left and a flipper beneath.
const DOLPHIN: [&str; 5] = ["......#.....", "....####....", "#.#########.", ".###########", "#....##....."];

/// The dolphin's dots, tilted nose up as it rises and nose down as it falls (`tilt` from -1 to 1), as (column, row
/// from the top).
fn dolphin_dots(tilt: f32) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for (r, line) in DOLPHIN.iter().enumerate() {
        for (c, ch) in line.chars().enumerate() {
            if ch == '#' {
                let lift = ((c as f32 - 5.5) * 0.35 * tilt).round() as i32;
                out.push((c as i32, r as i32 - lift));
            }
        }
    }
    out
}

/// The display's colours, on the preset buttons 1 to 6: electric blue, green, amber, red, purple and white.
pub const COLOURS: [Color32; 6] = [Color32::from_rgb(64, 186, 255), Color32::from_rgb(80, 236, 120), Color32::from_rgb(255, 176, 40), Color32::from_rgb(255, 70, 60), Color32::from_rgb(190, 110, 255), Color32::from_rgb(232, 238, 248)];

/// The colours' names, for the buttons' tooltips.
fn colour_name(i: usize) -> &'static str {
    match i {
        0 => crate::i18n::tr("Electric blue"),
        1 => crate::i18n::tr("Green"),
        2 => crate::i18n::tr("Amber"),
        3 => crate::i18n::tr("Red"),
        4 => crate::i18n::tr("Purple"),
        _ => crate::i18n::tr("White"),
    }
}

/// Everything the display draws in one illumination colour, as a car stereo's display lit in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The skyline's outlines.
    pub lit: Color32,
    /// Its windows.
    pub dim: Color32,
    /// Peak lights and the splash.
    pub light: Color32,
    /// The dolphin.
    pub sprite: Color32,
    /// The dots that are off, and behind them.
    pub unlit: Color32,
    pub background: Color32,
}

pub fn palette(colour: u8) -> Palette {
    let lit = COLOURS[usize::from(colour).min(COLOURS.len() - 1)];
    let scale = |k: f32| Color32::from_rgb((f32::from(lit.r()) * k) as u8, (f32::from(lit.g()) * k) as u8, (f32::from(lit.b()) * k) as u8);
    Palette { lit, dim: scale(0.52), light: mix(lit, Color32::WHITE, 0.62), sprite: mix(lit, Color32::WHITE, 0.82), unlit: scale(0.14), background: scale(0.035) }
}

/// The knob turns from 135° left of upright (silent) to 135° right (full), one detent a step.
const KNOB_SWEEP: f32 = 270.0;
const DETENTS: f32 = 100.0 / super::VOLUME_STEP as f32;
/// How long the volume shows on the display after it's turned, in seconds.
const FLASH: f32 = 1.5;
/// How long the faceplate takes to fall away or go back, in seconds.
const FALL: f32 = 0.45;

/// The car stereo as it stands: the dolphin, the faceplate, and the knob part-way between detents.
#[derive(Debug)]
pub struct Car {
    pub dolphin: Dolphin,
    /// Whether the faceplate has been taken off, and how far it has fallen (0 on, 1 gone).
    pub detached: bool,
    pub off: f32,
    /// Turning not yet come to a whole detent: by dragging, in degrees, and by the scroll wheel, in notches.
    spin: f32,
    wheel: f32,
    /// Seconds left of the volume on the display.
    pub flash: f32,
    /// Seconds of the anti-theft lamp's blinking.
    blink: f32,
    /// How far the name has scrolled, in the display's dots.
    pub scroll: f32,
}

/// How fast the name scrolls, in dots a second.
pub const SCROLL_SPEED: f32 = 14.0;

impl Car {
    pub fn new(seed: u64) -> Car {
        Car { dolphin: Dolphin::new(seed), detached: false, off: 0.0, spin: 0.0, wheel: 0.0, flash: 0.0, blink: 0.0, scroll: 0.0 }
    }

    /// Moves on by `dt`: the dolphin, the faceplate, the volume's moment on the display, and (while it plays) the name
    /// scrolling.
    pub fn advance(&mut self, dt: f32, playing: bool, name: bool) {
        self.dolphin.advance(dt, playing);
        if name && playing {
            self.scroll += dt * SCROLL_SPEED;
        }
        let to = if self.detached { 1.0 } else { 0.0 };
        self.off = if self.off < to { (self.off + dt / FALL).min(to) } else { (self.off - dt / FALL).max(to) };
        self.flash = (self.flash - dt).max(0.0);
        if playing {
            self.blink += dt;
        }
    }

    pub fn settling(&self) -> bool {
        self.dolphin.leaping() || self.off != if self.detached { 1.0 } else { 0.0 } || self.flash > 0.0
    }

    pub fn detach(&mut self) {
        self.detached = true;
    }

    pub fn attach(&mut self) {
        self.detached = false;
    }

    /// Turns the knob by `degrees` (clockwise, louder) or `notches` of the scroll wheel: the detents it passes, as
    /// steps of the volume. What doesn't come to a whole detent is kept for the next turn.
    pub fn turn(&mut self, degrees: f32, notches: f32) -> i32 {
        self.spin += degrees;
        self.wheel += notches;
        let per = KNOB_SWEEP / DETENTS;
        let steps = (self.spin / per).trunc() + self.wheel.trunc();
        self.spin -= (self.spin / per).trunc() * per;
        self.wheel -= self.wheel.trunc();
        if steps != 0.0 {
            self.flash = FLASH;
        }
        steps as i32
    }
}

/// Where the faceplate's parts are, for a strip.
struct Layout {
    plate: Rect,
    knob: Pos2,
    knob_r: f32,
    release: Rect,
    presets: Option<[Rect; 6]>,
    display: Rect,
}

fn layout(rect: Rect) -> Layout {
    let h = rect.height();
    let plate = rect.shrink(3.0);
    let knob_r = (h * 0.3).max(6.0);
    let knob = pos2(plate.left() + knob_r + h * 0.2, plate.center().y);
    let release = Rect::from_min_size(pos2(plate.right() - h * 0.16 - h * 0.34, plate.top() + h * 0.14), vec2(h * 0.34, h * 0.22));
    let presets_w = if rect.width() > 420.0 { h * 1.3 } else { 0.0 };
    let presets = (presets_w > 0.0).then(|| {
        let size = vec2(presets_w / 3.0 - 3.0, h * 0.22);
        std::array::from_fn(|n| Rect::from_min_size(pos2(release.left() - presets_w - 8.0 + (n % 3) as f32 * (size.x + 3.0), plate.top() + h * 0.2 + (n / 3) as f32 * (size.y + h * 0.12)), size))
    });
    let right_end = if presets_w > 0.0 { release.left() - presets_w - 16.0 } else { release.left() - 8.0 };
    let display = Rect::from_min_max(pos2(knob.x + knob_r + h * 0.24, plate.top() + h * 0.16), pos2(right_end, plate.bottom() - h * 0.16));
    Layout { plate, knob, knob_r, release, presets, display }
}

/// The knob's angle for a volume, in radians clockwise from upright.
fn knob_angle(volume: u8) -> f32 {
    (-KNOB_SWEEP / 2.0 + f32::from(volume.min(100)) / 100.0 * KNOB_SWEEP).to_radians()
}

fn around(centre: Pos2, angle: f32, radius: f32) -> Pos2 {
    centre + vec2(angle.sin(), -angle.cos()) * radius
}

/// Draws the stereo and works its controls.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, id: Id, rect: Rect, inputs: &Inputs, controls: &Controls, track: &Track, car: &mut Car, shown: &mut Shown, display_only: bool) {
    let painter = ui.painter_at(rect);
    let mut place = layout(rect);
    if display_only {
        // No knob, preset buttons or release button: the display takes their room, and nothing answers the pointer.
        place.presets = None;
        place.display = Rect::from_min_max(pos2(place.plate.left() + rect.height() * 0.2, place.plate.top() + rect.height() * 0.16), pos2(place.plate.right() - rect.height() * 0.2, place.plate.bottom() - rect.height() * 0.16));
        faceplate(&painter, rect, &place, egui::Vec2::ZERO, inputs, controls, track, car, &palette(controls.car_colour), true);
        return;
    }
    let colours = palette(controls.car_colour);
    if car.off > 0.0 {
        chassis(&painter, rect, car.blink);
    }
    if car.off < 1.0 {
        // The faceplate falls away downwards, fading as it goes.
        let mut plate_painter = painter.clone();
        plate_painter.multiply_opacity(1.0 - car.off);
        let drop = vec2(0.0, car.off * car.off * rect.height() * 0.9);
        faceplate(&plate_painter, rect, &place, drop, inputs, controls, track, car, &colours, false);
    }
    if car.detached || car.off > 0.0 {
        let back = ui.interact(rect, id.with("chassis"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Put the faceplate back"));
        shown.over_control |= back.hovered();
        if back.clicked() && car.off >= 1.0 {
            car.attach();
        }
        return;
    }
    // The display: a click swaps the skyline for the playing time and the scrolling name, and back.
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(DISPLAY_RECT), place.display));
    let tip = if controls.car_name { crate::i18n::tr("Click for the skyline") } else { crate::i18n::tr("Click for the playing time and the artist and song, scrolling") };
    let display = ui.interact(place.display, id.with("display"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    shown.over_control |= display.hovered();
    if display.clicked() {
        shown.actions.push(Action::CarName);
    }
    // The knob: dragged round, scrolled, or pressed in the middle to mute.
    let knob_rect = Rect::from_center_size(place.knob, egui::Vec2::splat(place.knob_r * 2.0 + 6.0));
    let knob = ui.interact(knob_rect, id.with("knob"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab).on_hover_text(crate::i18n::tr("Volume: drag it round or scroll; press the middle to mute"));
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(KNOB_RECT), knob_rect));
    shown.over_control |= knob.hovered();
    let mut degrees = 0.0;
    if knob.dragged()
        && let Some(now) = knob.interact_pointer_pos()
    {
        // The turn counts from where the button went down, not from where the drag was first told apart from a click.
        let before = if knob.drag_started() { ui.input(|i| i.pointer.press_origin()).unwrap_or(now - knob.drag_delta()) } else { now - knob.drag_delta() };
        let angle = |p: Pos2| (p.x - place.knob.x).atan2(-(p.y - place.knob.y));
        let mut turned = (angle(now) - angle(before)).to_degrees();
        if turned > 180.0 {
            turned -= 360.0;
        } else if turned < -180.0 {
            turned += 360.0;
        }
        degrees = turned;
    }
    let mut notches = 0.0;
    if knob.hovered() {
        ui.input_mut(|i| {
            for event in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = event {
                    notches += match unit {
                        egui::MouseWheelUnit::Point => delta.y / 40.0,
                        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y,
                    };
                }
            }
            // The wheel turns the knob, not the panel it's in.
            i.smooth_scroll_delta = egui::Vec2::ZERO;
        });
    }
    let steps = car.turn(degrees, notches);
    if steps != 0 {
        let volume = super::step_volume(controls.volume, steps);
        if volume != controls.volume || controls.muted {
            shown.actions.push(Action::Volume(volume));
        }
    }
    if knob.clicked()
        && let Some(at) = knob.interact_pointer_pos()
        && at.distance(place.knob) <= place.knob_r * 0.55
    {
        car.flash = FLASH;
        shown.actions.push(Action::Mute);
    }
    if let Some(presets) = place.presets {
        for (n, button) in presets.iter().enumerate() {
            let response = ui.interact(*button, id.with(("preset", n)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::i18n::tf!("Display colour: {}", colour_name(n)));
            shown.over_control |= response.hovered();
            if response.clicked() {
                shown.actions.push(Action::CarColour(n as u8));
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique(PRESETS_RECT), presets[0].union(presets[5])));
    }
    let release = ui.interact(place.release, id.with("release"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Take the faceplate off"));
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(RELEASE_RECT), place.release));
    shown.over_control |= release.hovered();
    if release.clicked() {
        car.detach();
    }
}

/// Where the knob, the preset buttons and the release button were last drawn, for the tests to press them.
pub const KNOB_RECT: &str = "test-decade-knob";
pub const PRESETS_RECT: &str = "test-decade-presets";
pub const RELEASE_RECT: &str = "test-decade-release";
pub const DISPLAY_RECT: &str = "test-decade-display";

/// The faceplate, moved down by `drop` as it falls away.
#[allow(clippy::too_many_arguments)]
fn faceplate(painter: &Painter, rect: Rect, place: &Layout, drop: egui::Vec2, inputs: &Inputs, controls: &Controls, track: &Track, car: &Car, colours: &Palette, display_only: bool) {
    let h = rect.height();
    let plate = place.plate.translate(drop);
    painter.rect_filled(rect.translate(drop), h * 0.18, Color32::from_rgb(8, 9, 12));
    painter.rect(plate, h * 0.15, Color32::from_rgb(18, 20, 25), Stroke::new(1.0, Color32::from_rgb(46, 50, 60)), egui::StrokeKind::Inside);
    let mut gloss = egui::Mesh::default();
    gradient(&mut gloss, Rect::from_min_max(plate.min + vec2(h * 0.15, 1.0), pos2(plate.right() - h * 0.15, plate.center().y)), Color32::from_rgba_unmultiplied(255, 255, 255, 30), Color32::from_rgba_unmultiplied(255, 255, 255, 0));
    painter.add(gloss);
    // For looking at only, the knob and the release button are left off.
    if !display_only {
        knob(painter, place.knob + drop, place.knob_r, controls, colours);
        // The release button, with its eject mark.
        let release = place.release.translate(drop);
        painter.rect_filled(release, 2.0, Color32::from_rgb(40, 44, 52));
        let (mark, s) = (release.center(), release.height() * 0.26);
        painter.add(egui::Shape::convex_polygon(vec![mark + vec2(0.0, -s * 1.2), mark + vec2(s * 1.3, s * 0.2), mark + vec2(-s * 1.3, s * 0.2)], Color32::from_rgb(150, 160, 178), Stroke::NONE));
        painter.line_segment([mark + vec2(-s * 1.3, s * 0.8), mark + vec2(s * 1.3, s * 0.8)], Stroke::new(1.0, Color32::from_rgb(150, 160, 178)));
    }
    if let Some(presets) = place.presets {
        for (n, button) in presets.iter().enumerate() {
            let button = button.translate(drop);
            let chosen = usize::from(controls.car_colour) == n;
            let edge = if chosen { colours.lit } else { colours.lit.gamma_multiply(0.25) };
            painter.rect(button, 2.0, Color32::from_rgb(30, 33, 40), Stroke::new(if chosen { 1.2 } else { 0.8 }, edge), egui::StrokeKind::Inside);
            let text = if chosen { colours.lit } else { Color32::from_rgb(130, 146, 168) };
            painter.text(button.center(), egui::Align2::CENTER_CENTER, format!("{}", n + 1), egui::FontId::proportional((h * 0.14).clamp(7.0, 9.5)), text);
        }
    }
    let display = place.display.translate(drop);
    if display.width() >= 20.0 {
        dot_matrix(painter, display, inputs, controls, track, car, colours);
    }
}

/// The volume knob: knurled, with its detents around it lit up to the volume, and its pointer.
fn knob(painter: &Painter, centre: Pos2, r: f32, controls: &Controls, colours: &Palette) {
    let volume_angle = knob_angle(controls.volume);
    for step in 0..=DETENTS as u8 {
        let a = knob_angle(step * super::VOLUME_STEP);
        let lit = !controls.muted && step * super::VOLUME_STEP <= controls.volume;
        let colour = if lit { colours.lit } else { Color32::from_rgb(52, 56, 66) };
        painter.line_segment([around(centre, a, r + 1.5), around(centre, a, r + 3.5)], Stroke::new(1.2, colour));
    }
    painter.circle(centre, r, Color32::from_rgb(34, 37, 44), Stroke::new(1.2, Color32::from_rgb(70, 76, 90)));
    // The knurling turns with the knob.
    for k in 0..24 {
        let a = volume_angle + k as f32 * std::f32::consts::TAU / 24.0;
        painter.line_segment([around(centre, a, r * 0.8), around(centre, a, r - 1.0)], Stroke::new(1.0, Color32::from_rgb(54, 58, 68)));
    }
    painter.circle(centre, r * 0.55, Color32::from_rgb(24, 26, 31), Stroke::new(0.8, Color32::from_rgb(60, 64, 76)));
    let pointer = if controls.muted { Color32::from_rgb(255, 70, 60) } else { colours.lit };
    painter.circle_filled(around(centre, volume_angle, r * 0.68), 1.7, pointer);
    painter.line(
        (0..=10).map(|k| centre + vec2((-2.2 + k as f32 * 0.14).cos(), (-2.2 + k as f32 * 0.14).sin()) * (r - 1.5)).collect(),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 50)),
    );
}

/// The chassis left in the dashboard with the faceplate off: its connector's pins, the latches, the anti-theft
/// lamp blinking while it plays, and a word on what happened.
fn chassis(painter: &Painter, rect: Rect, blink: f32) {
    let h = rect.height();
    painter.rect_filled(rect, h * 0.12, Color32::from_rgb(46, 48, 53));
    let recess = rect.shrink2(vec2(h * 0.3, h * 0.16));
    painter.rect(recess, 3.0, Color32::from_rgb(20, 21, 24), Stroke::new(1.0, Color32::from_rgb(70, 72, 78)), egui::StrokeKind::Outside);
    for x in [rect.left() + h * 0.12, rect.right() - h * 0.12 - h * 0.1] {
        painter.rect_filled(Rect::from_min_size(pos2(x, rect.center().y - h * 0.18), vec2(h * 0.1, h * 0.36)), 1.5, Color32::from_rgb(90, 92, 98));
    }
    // The connector: two rows of gold pins in a black block.
    let pins = 10;
    let pitch = (h * 0.075).max(2.5);
    let block = Rect::from_min_size(pos2(recess.left() + h * 0.5, recess.center().y - pitch * 1.6), vec2(pitch * pins as f32 + pitch, pitch * 3.2));
    painter.rect_filled(block, 1.5, Color32::from_rgb(8, 8, 9));
    for row in 0..2 {
        for k in 0..pins {
            let at = pos2(block.left() + pitch * (k as f32 + 1.0), block.top() + pitch * (1.0 + row as f32 * 1.2));
            painter.rect_filled(Rect::from_center_size(at, vec2(pitch * 0.45, pitch * 0.8)), 0.5, Color32::from_rgb(214, 172, 74));
        }
    }
    let lamp = pos2(recess.right() - h * 0.25, recess.center().y);
    let on = blink.fract() < 0.5;
    if on {
        painter.circle_filled(lamp, 5.0, Color32::from_rgba_unmultiplied(255, 40, 30, 60));
    }
    painter.circle_filled(lamp, 2.2, if on { Color32::from_rgb(255, 60, 44) } else { Color32::from_rgb(90, 20, 16) });
    painter.text(pos2(block.right() + (lamp.x - block.right()) / 2.0, recess.center().y), egui::Align2::CENTER_CENTER, crate::i18n::tr("FACEPLATE REMOVED"), egui::FontId::proportional((h * 0.14).clamp(7.0, 9.5)), Color32::from_rgb(150, 154, 162));
}

/// The display: the unlit dots, the skyline lit over them, and the dolphin if it's leaping; or, just after the knob
/// is turned, the volume.
fn dot_matrix(painter: &Painter, display: Rect, inputs: &Inputs, controls: &Controls, track: &Track, car: &Car, colours: &Palette) {
    let background = colours.background;
    painter.rect(display, 3.0, background, Stroke::new(1.0, colours.unlit), egui::StrokeKind::Outside);
    let pitch = (display.height() / 14.0).max(2.0);
    let rows = ((display.height() - 2.0) / pitch).floor().max(4.0) as usize;
    let columns = ((display.width() - 2.0) / pitch).floor().max(8.0) as usize;
    let origin = pos2(display.center().x - columns as f32 * pitch / 2.0, display.center().y + rows as f32 * pitch / 2.0);
    // The unlit dots: the dots' colour across the whole, crossed by lines of the background between them.
    let grid = Rect::from_min_max(pos2(origin.x, origin.y - rows as f32 * pitch), pos2(origin.x + columns as f32 * pitch, origin.y));
    painter.rect_filled(grid, 0.0, colours.unlit);
    let gap = (pitch * 0.25).max(0.6);
    for c in 0..=columns {
        let x = origin.x + c as f32 * pitch - gap / 2.0;
        painter.line_segment([pos2(x, grid.top()), pos2(x, grid.bottom())], Stroke::new(gap, background));
    }
    for r in 0..=rows {
        let y = origin.y - r as f32 * pitch - gap / 2.0;
        painter.line_segment([pos2(grid.left(), y), pos2(grid.right(), y)], Stroke::new(gap, background));
    }
    let dot = |c: i32, r: i32| Rect::from_min_size(pos2(origin.x + c as f32 * pitch + gap / 2.0, origin.y - (r + 1) as f32 * pitch + gap / 2.0), vec2(pitch - gap, pitch - gap));
    let mut lit = egui::Mesh::default();
    let put = |mesh: &mut egui::Mesh, col: i32, row: i32, colour: Color32| {
        if col >= 0 && (col as usize) < columns && row >= 0 && (row as usize) < rows {
            mesh.add_colored_rect(dot(col, row), colour);
        }
    };
    if car.flash > 0.0 {
        // The volume, big, as the stereo shows it while the knob turns.
        let words = if controls.muted { crate::i18n::tr("MUTE").to_string() } else { format!("{} {}", crate::i18n::tr("VOL"), controls.volume) };
        let scale = if rows >= 12 { 2 } else { 1 };
        let width = text_width(&words) as i32 * scale;
        let (x0, y0) = ((columns as i32 - width) / 2, (rows as i32 - 5 * scale) / 2);
        for (c, r) in text_dots(&words) {
            for dx in 0..scale {
                for dy in 0..scale {
                    put(&mut lit, x0 + c * scale + dx, y0 + (4 - r) * scale + dy, colours.lit);
                }
            }
        }
        painter.add(lit);
        return;
    }
    if controls.car_name {
        // The playing time fixed at the left, a gap, and the name scrolling right to left in the rest, on a loop.
        let rows_i = rows as i32;
        let base = (rows_i - 7) / 2;
        let time = head_unit_time(controls.time);
        let time_width = wide_width(&time);
        for (c, r) in wide_dots(&time) {
            put(&mut lit, 1 + c, base + 6 - r, colours.lit);
        }
        // A thin divider of dim dots between the time and the name.
        let divider = 1 + time_width + 2;
        for r in 0..7 {
            put(&mut lit, divider, base + r, colours.unlit.gamma_multiply(2.5));
        }
        let from = divider + 3;
        let text = head_unit_text(track);
        let loop_width = wide_width(&text) + 18;
        let offset = (car.scroll as i32).rem_euclid(loop_width.max(1));
        let dots = wide_dots(&text);
        // It comes in at the right and goes off at the gap; copies behind it keep the loop going.
        let mut start = columns as i32 - offset;
        while start + loop_width > from {
            for (c, r) in &dots {
                let x = start + c;
                if x >= from && x < columns as i32 {
                    put(&mut lit, x, base + 6 - r, colours.lit);
                }
            }
            start -= loop_width;
        }
    } else {
        skyline_dots(inputs, rows, columns, &mut lit, &put, &dot, pitch, colours, painter);
    }
    if controls.muted && !controls.car_name {
        for (c, r) in text_dots(crate::i18n::tr("MUTE")) {
            put(&mut lit, 1 + c, rows as i32 - 2 - r, colours.light);
        }
    }
    painter.add(lit);
    if let Some(t) = car.dolphin.leap {
        dolphin_dots_drawn(painter, t, car, rows, columns, &put, colours);
    }
    // A sheen across the display's glass.
    let mut sheen = egui::Mesh::default();
    gradient(&mut sheen, Rect::from_min_max(display.min, pos2(display.right(), display.top() + display.height() * 0.4)), Color32::from_rgba_unmultiplied(255, 255, 255, 14), Color32::from_rgba_unmultiplied(255, 255, 255, 0));
    painter.add(sheen);
}

/// The skyline, the left channel's city, a gap, and the right's, with its glow drawn straight away.
#[allow(clippy::too_many_arguments)]
fn skyline_dots(inputs: &Inputs, rows: usize, columns: usize, lit: &mut egui::Mesh, put: &dyn Fn(&mut egui::Mesh, i32, i32, Color32), dot: &dyn Fn(i32, i32) -> Rect, pitch: f32, colours: &Palette, painter: &Painter) {
    let half = columns / 2;
    let mut glow = egui::Mesh::default();
    let glow_colour = Color32::from_rgba_unmultiplied(colours.lit.r(), colours.lit.g(), colours.lit.b(), 22);
    for (c, from, width) in [(0, 0, half.saturating_sub(1)), (1, half + 1, columns - half - 1)] {
        let band = inputs.bands[c];
        for b in skyline(&band.levels, &band.peaks, width, rows - 1, c as u32 * 7919) {
            let x0 = (from + b.x) as i32;
            glow.add_colored_rect(Rect::from_min_max(dot(x0, b.height as i32 - 1).min, dot(x0 + b.width as i32 - 1, 0).max).expand(pitch * 0.7), glow_colour);
            for y in 0..b.height {
                for x in 0..b.width {
                    let edge = x == 0 || x + 1 == b.width || y + 1 == b.height;
                    let window = y % 2 == 1 && (x + y / 2 + b.x) % 2 == 1;
                    if edge {
                        put(lit, x0 + x as i32, y as i32, colours.lit);
                    } else if window {
                        put(lit, x0 + x as i32, y as i32, colours.dim);
                    }
                }
            }
            if b.light > 0 {
                put(lit, x0 + (b.width / 2) as i32, b.light as i32 - 1, colours.light);
            }
        }
    }
    painter.add(glow);
}

/// The dolphin mid-leap, over whatever the display shows.
fn dolphin_dots_drawn(painter: &Painter, t: f32, car: &Car, rows: usize, columns: usize, put: &dyn Fn(&mut egui::Mesh, i32, i32, Color32), colours: &Palette) {
    let progress = (t / LEAP_SECONDS).clamp(0.0, 1.0);
    // Over half the display, from where it took off; its middle follows the path.
    let (from, to) = car.dolphin.span(columns as f32);
    let x_at = |p: f32| from + p * (to - from);
    let x = x_at(progress) - 6.0;
    // Up from below the skyline and back into it, its fin just under the top at the height of the leap: as high
    // as ever over the shorter distance, so it's a steep, proper leap.
    let height = 4.0 * progress * (1.0 - progress) * (rows as f32 - 4.0) - 3.0;
    let tilt = ((0.5 - progress) * 2.6).clamp(-1.0, 1.0);
    let mut sprite = egui::Mesh::default();
    for (c, r) in dolphin_dots(tilt) {
        put(&mut sprite, x.round() as i32 + c, height.round() as i32 + 4 - r, colours.sprite);
    }
    // A splash where it leaves the city and where it comes back down: drops thrown up, then gone.
    for at in [0.12f32, 0.88] {
        let near = 1.0 - (progress - at).abs() / 0.1;
        if near > 0.0 {
            let (x0, rise) = (x_at(at).round() as i32, (near * 2.0).round() as i32);
            for (dx, dy) in [(-3, 0), (-2, 1), (0, 2), (2, 1), (3, 0)] {
                put(&mut sprite, x0 + dx, dy * rise / 2, colours.light);
            }
        }
    }
    painter.add(sprite);
}

/// The name as a head unit of the time showed it: `ARTIST - SONG` from the tags, each part with every character
/// outside plain printable ASCII turned to `?` (one for each) and then cut to its first 16 characters; the song alone
/// with no artist; and `TRACK 01` for a file with no tags at all, as for a file it couldn't read.
pub fn head_unit_text(track: &Track) -> String {
    let part = |text: &str| -> String { text.chars().map(|c| if (' '..='~').contains(&c) { c } else { '?' }).take(16).collect() };
    let (artist, title) = (part(track.artist.trim()), part(track.title.trim()));
    match (track.tagged, artist.is_empty(), title.is_empty()) {
        (false, ..) | (true, true, true) => "TRACK 01".to_string(),
        (true, true, false) => title,
        (true, false, true) => artist,
        (true, false, false) => format!("{artist} - {title}"),
    }
}

/// The playing time as the display shows it: minutes and seconds, `m:ss`, and `mm:ss` from ten minutes.
pub fn head_unit_time(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The display's own lettering for names: five dots wide and seven high, as character displays had, for plain ASCII
/// from space to `~`; each character five columns, the lowest bit the top row.
const WIDE: [[u8; 5]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x5F, 0x00, 0x00],
    [0x00, 0x07, 0x00, 0x07, 0x00],
    [0x14, 0x7F, 0x14, 0x7F, 0x14],
    [0x24, 0x2A, 0x7F, 0x2A, 0x12],
    [0x23, 0x13, 0x08, 0x64, 0x62],
    [0x36, 0x49, 0x55, 0x22, 0x50],
    [0x00, 0x05, 0x03, 0x00, 0x00],
    [0x00, 0x1C, 0x22, 0x41, 0x00],
    [0x00, 0x41, 0x22, 0x1C, 0x00],
    [0x08, 0x2A, 0x1C, 0x2A, 0x08],
    [0x08, 0x08, 0x3E, 0x08, 0x08],
    [0x00, 0x50, 0x30, 0x00, 0x00],
    [0x00, 0x08, 0x08, 0x08, 0x00],
    [0x00, 0x60, 0x60, 0x00, 0x00],
    [0x20, 0x10, 0x08, 0x04, 0x02],
    [0x3E, 0x51, 0x49, 0x45, 0x3E],
    [0x00, 0x42, 0x7F, 0x40, 0x00],
    [0x42, 0x61, 0x51, 0x49, 0x46],
    [0x21, 0x41, 0x45, 0x4B, 0x31],
    [0x18, 0x14, 0x12, 0x7F, 0x10],
    [0x27, 0x45, 0x45, 0x45, 0x39],
    [0x3C, 0x4A, 0x49, 0x49, 0x30],
    [0x01, 0x71, 0x09, 0x05, 0x03],
    [0x36, 0x49, 0x49, 0x49, 0x36],
    [0x06, 0x49, 0x49, 0x29, 0x1E],
    [0x00, 0x36, 0x36, 0x00, 0x00],
    [0x00, 0x56, 0x36, 0x00, 0x00],
    [0x08, 0x14, 0x22, 0x41, 0x00],
    [0x14, 0x14, 0x14, 0x14, 0x14],
    [0x00, 0x41, 0x22, 0x14, 0x08],
    [0x02, 0x01, 0x51, 0x09, 0x06],
    [0x32, 0x49, 0x79, 0x41, 0x3E],
    [0x7E, 0x11, 0x11, 0x11, 0x7E],
    [0x7F, 0x49, 0x49, 0x49, 0x36],
    [0x3E, 0x41, 0x41, 0x41, 0x22],
    [0x7F, 0x41, 0x41, 0x22, 0x1C],
    [0x7F, 0x49, 0x49, 0x49, 0x41],
    [0x7F, 0x09, 0x09, 0x09, 0x01],
    [0x3E, 0x41, 0x49, 0x49, 0x7A],
    [0x7F, 0x08, 0x08, 0x08, 0x7F],
    [0x00, 0x41, 0x7F, 0x41, 0x00],
    [0x20, 0x40, 0x41, 0x3F, 0x01],
    [0x7F, 0x08, 0x14, 0x22, 0x41],
    [0x7F, 0x40, 0x40, 0x40, 0x40],
    [0x7F, 0x02, 0x0C, 0x02, 0x7F],
    [0x7F, 0x04, 0x08, 0x10, 0x7F],
    [0x3E, 0x41, 0x41, 0x41, 0x3E],
    [0x7F, 0x09, 0x09, 0x09, 0x06],
    [0x3E, 0x41, 0x51, 0x21, 0x5E],
    [0x7F, 0x09, 0x19, 0x29, 0x46],
    [0x46, 0x49, 0x49, 0x49, 0x31],
    [0x01, 0x01, 0x7F, 0x01, 0x01],
    [0x3F, 0x40, 0x40, 0x40, 0x3F],
    [0x1F, 0x20, 0x40, 0x20, 0x1F],
    [0x3F, 0x40, 0x38, 0x40, 0x3F],
    [0x63, 0x14, 0x08, 0x14, 0x63],
    [0x07, 0x08, 0x70, 0x08, 0x07],
    [0x61, 0x51, 0x49, 0x45, 0x43],
    [0x00, 0x7F, 0x41, 0x41, 0x00],
    [0x02, 0x04, 0x08, 0x10, 0x20],
    [0x00, 0x41, 0x41, 0x7F, 0x00],
    [0x04, 0x02, 0x01, 0x02, 0x04],
    [0x40, 0x40, 0x40, 0x40, 0x40],
    [0x00, 0x01, 0x02, 0x04, 0x00],
    [0x20, 0x54, 0x54, 0x54, 0x78],
    [0x7F, 0x48, 0x44, 0x44, 0x38],
    [0x38, 0x44, 0x44, 0x44, 0x20],
    [0x38, 0x44, 0x44, 0x48, 0x7F],
    [0x38, 0x54, 0x54, 0x54, 0x18],
    [0x08, 0x7E, 0x09, 0x01, 0x02],
    [0x0C, 0x52, 0x52, 0x52, 0x3E],
    [0x7F, 0x08, 0x04, 0x04, 0x78],
    [0x00, 0x44, 0x7D, 0x40, 0x00],
    [0x20, 0x40, 0x44, 0x3D, 0x00],
    [0x7F, 0x10, 0x28, 0x44, 0x00],
    [0x00, 0x41, 0x7F, 0x40, 0x00],
    [0x7C, 0x04, 0x18, 0x04, 0x78],
    [0x7C, 0x08, 0x04, 0x04, 0x78],
    [0x38, 0x44, 0x44, 0x44, 0x38],
    [0x7C, 0x14, 0x14, 0x14, 0x08],
    [0x08, 0x14, 0x14, 0x18, 0x7C],
    [0x7C, 0x08, 0x04, 0x04, 0x08],
    [0x48, 0x54, 0x54, 0x54, 0x20],
    [0x04, 0x3F, 0x44, 0x40, 0x20],
    [0x3C, 0x40, 0x40, 0x20, 0x7C],
    [0x1C, 0x20, 0x40, 0x20, 0x1C],
    [0x3C, 0x40, 0x30, 0x40, 0x3C],
    [0x44, 0x28, 0x10, 0x28, 0x44],
    [0x0C, 0x50, 0x50, 0x50, 0x3C],
    [0x44, 0x64, 0x54, 0x4C, 0x44],
    [0x00, 0x08, 0x36, 0x41, 0x00],
    [0x00, 0x00, 0x7F, 0x00, 0x00],
    [0x00, 0x41, 0x36, 0x08, 0x00],
    [0x08, 0x04, 0x08, 0x10, 0x08],
];

/// How many dots wide some words are in the five-by-seven lettering: six a character (five and a space).
pub fn wide_width(text: &str) -> i32 {
    (text.chars().count() * 6) as i32 - 1
}

/// The dots of some words in the five-by-seven lettering: (column, row from the top); anything outside plain ASCII
/// as a `?`.
pub fn wide_dots(text: &str) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for (i, c) in text.chars().enumerate() {
        let c = if (' '..='~').contains(&c) { c } else { '?' };
        for (x, column) in WIDE[c as usize - 32].iter().enumerate() {
            for row in 0..7 {
                if column & (1 << row) != 0 {
                    out.push((i as i32 * 6 + x as i32, row));
                }
            }
        }
    }
    out
}

/// A small dot-matrix font, three dots wide and five high, as such displays had: each row's dots, left to right.
fn glyph(c: char) -> Option<[u8; 5]> {
    Some(match c.to_ascii_uppercase() {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 2, 2, 2],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'J' => [1, 1, 1, 5, 2],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [6, 5, 5, 5, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 6, 3],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'W' => [5, 5, 7, 7, 5],
        'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2],
        'Z' => [7, 1, 2, 4, 7],
        _ => return None,
    })
}

/// How many dots wide some words are in that font.
fn text_width(text: &str) -> usize {
    (text.chars().count() * 4).saturating_sub(1)
}

/// The dots of some words: (column, row from the top), a character every four columns, anything the font lacks
/// left as a space.
pub fn text_dots(text: &str) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for (i, c) in text.chars().enumerate() {
        if let Some(rows) = glyph(c) {
            for (r, bits) in rows.iter().enumerate() {
                for x in 0..3 {
                    if bits & (4 >> x) != 0 {
                        out.push((i as i32 * 4 + x, r as i32));
                    }
                }
            }
        }
    }
    out
}

//! 1970s, the whole tape deck, when the preview has room for it: the two VU meters with a tape counter between them
//! (three digit wheels, cream on black, behind glass), and below them, on brushed aluminium, five chunky piano keys in
//! a recessed well: REW, PLAY, STOP, F.FWD and PAUSE. The keys work the preview as a deck's do (see [`Keys`]), and
//! the counter counts reel turns as the tape moves. The keys' and wheels' pictures are the person's own art
//! (`data/decade-tape/`); the panel, the meters and the lettering are drawn here.

use super::{Action, Controls, Shown, tape};
use eframe::egui::{self, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// The deck's own size, in points, as its pictures were drawn; it's drawn smaller in a narrower strip.
pub const WIDTH: f32 = 1036.0;
pub const HEIGHT: f32 = 246.0;
/// Narrower than this, or with less room than this below it in the preview, the meters are shown alone, in the
/// strip's usual height.
pub const NARROWEST: f32 = 560.0;
pub const ROOM_BELOW: f32 = 160.0;

const KEYS_PNG: &[u8] = include_bytes!("../../data/decade-tape/keys.png");
const DIGITS_PNG: &[u8] = include_bytes!("../../data/decade-tape/digits.png");
const GLASS_PNG: &[u8] = include_bytes!("../../data/decade-tape/glass.png");

/// The deck's height for a strip this wide.
pub fn height(width: f32) -> f32 {
    HEIGHT * (width / WIDTH).min(1.0)
}

/// Whether the deck fits a strip this wide, with this much room in the preview.
pub fn fits(width: f32, room: f32) -> bool {
    width >= NARROWEST && room >= height(width) + ROOM_BELOW
}

/// The keys, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Rew,
    Play,
    Stop,
    FFwd,
    Pause,
}

pub const KEYS: [Key; 5] = [Key::Rew, Key::Play, Key::Stop, Key::FFwd, Key::Pause];

impl Key {
    /// The lettering above it, engraved in the panel: English capitals, like the label of the 2020s look.
    fn label(self) -> &'static str {
        match self {
            Key::Rew => "REW",
            Key::Play => "PLAY",
            Key::Stop => "STOP",
            Key::FFwd => "F.FWD",
            Key::Pause => "PAUSE",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Key::Rew => crate::i18n::tr("Rewind, hearing the tape go back (press again to let it up)"),
            Key::Play => crate::i18n::tr("Play"),
            Key::Stop => crate::i18n::tr("Stop: every key comes up"),
            Key::FFwd => crate::i18n::tr("Fast forward, hearing the tape wind on (press again to let it up)"),
            Key::Pause => crate::i18n::tr("Pause (press again to carry on)"),
        }
    }

    fn index(self) -> usize {
        KEYS.iter().position(|k| *k == self).unwrap_or(0)
    }
}

/// The keys' latches, as a deck's: PLAY latches down; PAUSE latches and a second press lets it up; REW and F.FWD
/// latch while winding (letting PLAY up), and a second press of the same lets it up; STOP lets everything up. The
/// tape moves only with PLAY down and PAUSE up, or while winding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub play: bool,
    pub held: bool,
    /// -1 rewinding, 1 winding forward, 0 neither.
    pub wind: i8,
}

impl Keys {
    pub fn press(self, key: Key) -> Keys {
        match key {
            Key::Play => Keys { play: true, wind: 0, ..self },
            Key::Pause => Keys { held: !self.held, ..self },
            Key::Stop => Keys::default(),
            Key::Rew | Key::FFwd => {
                let way = if key == Key::Rew { -1 } else { 1 };
                if self.wind == way { Keys { wind: 0, ..self } } else { Keys { wind: way, play: false, ..self } }
            }
        }
    }

    /// Whether the music plays.
    pub fn playing(self) -> bool {
        self.play && !self.held && self.wind == 0
    }

    /// Whether a key is latched down (STOP never is: it springs back up).
    pub fn down(self, key: Key) -> bool {
        match key {
            Key::Play => self.play,
            Key::Pause => self.held,
            Key::Rew => self.wind < 0,
            Key::FFwd => self.wind > 0,
            Key::Stop => false,
        }
    }

    /// The keys a press let up (for their lighter clunk).
    pub fn released_by(self, after: Keys) -> bool {
        KEYS.iter().any(|k| self.down(*k) && !after.down(*k))
    }
}

/// How the counter follows the take-up reel: `REEL_SCALE` sets its speed (halved on 10 Dec 2026, the person finding
/// it too quick), `REEL_SPAN` how much it slows as the reel fills.
const REEL_SCALE: f64 = 2491.0;
const REEL_SPAN: f64 = 2166.0;

/// The counter's turns of the take-up reel `seconds` into the tape: about one every two seconds at first, slower as the
/// reel fills (its radius grows with the square root of the tape on it): 0.575 a second at the start, 0.425 half an
/// hour in.
pub fn reel_turns(seconds: f64) -> f64 {
    const SCALE: f64 = REEL_SCALE;
    const SPAN: f64 = REEL_SPAN;
    let t = seconds.max(0.0);
    SCALE * ((1.0 + t / SPAN).sqrt() - 1.0)
}

/// Where the counter must have been set to 000 for it to read `reading` at `position`.
pub fn reset_for(position: f64, reading: f64) -> f64 {
    const SCALE: f64 = REEL_SCALE;
    const SPAN: f64 = REEL_SPAN;
    // The reset's own turns, a thousand on if need be (the counter goes round): the place the reel had turned that far.
    let turns = (reel_turns(position) - reading).rem_euclid(1000.0);
    SPAN * ((turns / SCALE + 1.0).powi(2) - 1.0)
}

/// What the counter reads at `position`, set to 000 at `reset`: the turns between, 999 wrapping round to 000 (and back
/// below 000 to 999 when rewound past the reset).
pub fn counter(position: f64, reset: f64) -> f64 {
    (reel_turns(position) - reel_turns(reset)).rem_euclid(1000.0)
}

/// Where rewinding stops by itself from `position`: the next place back where the counter reads 000, or the start of
/// the tape. Already at 000 (or near enough, as it's just stopped there), it goes on past it.
pub fn rewind_stop(position: f64, reset: f64) -> f64 {
    let set_at = reel_turns(reset);
    let rounds = ((reel_turns(position) - set_at - 0.25) / 1000.0).floor();
    let turns = set_at + rounds * 1000.0;
    if turns <= 0.0 { 0.0 } else { REEL_SPAN * ((turns / REEL_SCALE + 1.0).powi(2) - 1.0) }
}

/// The wheels on their way back to 000, as ZERO sends them: each is let go and sprung round to its 0 whichever way is
/// nearer, those with further to go landing later, with a small rebound as they land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zeroing {
    /// How far each wheel has to go, in digits: below 0 for one that goes on up through 9.
    from: [f32; 3],
    /// Seconds since they were let go.
    since: f32,
}

impl Zeroing {
    const REBOUND: f32 = 0.09;

    pub fn new(shown: [f32; 3]) -> Zeroing {
        Zeroing { from: shown.map(|w| if w > 5.0 { w - 10.0 } else { w }), since: 0.0 }
    }

    fn lands(from: f32) -> f32 {
        0.1 + 0.035 * from.abs()
    }

    /// How far from 0 each wheel still is.
    pub fn left(&self) -> [f32; 3] {
        self.from.map(|from| {
            let lands = Self::lands(from);
            if self.since < lands {
                // Faster and faster, as the spring pulls it.
                from * (1.0 - (self.since / lands).powi(2))
            } else if self.since < lands + Self::REBOUND && from.abs() > 0.05 {
                0.1 * from.signum() * (std::f32::consts::PI * (self.since - lands) / Self::REBOUND).sin()
            } else {
                0.0
            }
        })
    }

    fn done(&self) -> bool {
        self.from.iter().all(|from| self.since >= Self::lands(*from) + Self::REBOUND)
    }
}

/// Where each wheel has turned to (hundreds, tens, units; each 0 to 10, 10 being the 0 again), for a reading: the
/// units wheel turns smoothly all the time, as the reel drives it, and a wheel is dragged round by the one to its
/// right as that goes from 9 to 0: the tens turn with the units through the last count before each ten, the hundreds
/// with both through the last count before each hundred, all at the same speed, as a geared counter's do (asked
/// 10 Dec 2026).
pub fn wheels(reading: f64) -> [f32; 3] {
    let reading = reading.rem_euclid(1000.0);
    std::array::from_fn(|i| {
        let place = 10f64.powi(2 - i as i32);
        let digit = (reading / place).floor() % 10.0;
        // Through the last whole count before the wheel's next digit, it turns as the units wheel does.
        let roll = ((reading % place) - (place - 1.0)).max(0.0);
        (digit + roll) as f32
    })
}

/// The deck's pictures, as textures.
struct Art {
    keys: egui::TextureHandle,
    digits: egui::TextureHandle,
    glass: egui::TextureHandle,
}

impl Art {
    fn load(ctx: &egui::Context) -> Option<Art> {
        let texture = |name: &str, bytes: &[u8]| {
            let (w, h, rgba) = crate::zx_screen::read_png(bytes).ok()?;
            Some(ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::LINEAR))
        };
        Some(Art { keys: texture("decade-tape-keys", KEYS_PNG)?, digits: texture("decade-tape-digits", DIGITS_PNG)?, glass: texture("decade-tape-glass", GLASS_PNG)? })
    }
}

/// What the deck keeps: where the counter was set to 000, each key's travel (0 up, 1 down), and how much longer STOP
/// stays down.
#[derive(Default)]
pub struct Deck {
    pub reset: f64,
    pub travel: [f32; 5],
    stop_down: f32,
    /// The ZERO button: how far down it is, and whether it's being held there.
    zero_travel: f32,
    zero_held: bool,
    zeroing: Option<Zeroing>,
    /// The wheels as they were last drawn.
    wheels: [f32; 3],
    art: Option<Option<Art>>,
}

impl std::fmt::Debug for Deck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deck").field("reset", &self.reset).field("travel", &self.travel).finish()
    }
}

/// How long a key takes to go down or spring up, in seconds.
const TRAVEL: f32 = 0.1;
/// The same for the small ZERO button.
const ZERO_TRAVEL: f32 = 0.05;

impl Deck {
    /// The keys go down (or spring up) towards where the latches have them.
    pub fn advance(&mut self, dt: f32, keys: Keys) {
        self.stop_down = (self.stop_down - dt).max(0.0);
        self.zero_travel = if self.zero_held { (self.zero_travel + dt / ZERO_TRAVEL).min(1.0) } else { (self.zero_travel - dt / ZERO_TRAVEL).max(0.0) };
        if let Some(zeroing) = &mut self.zeroing {
            zeroing.since += dt;
            if zeroing.done() {
                self.zeroing = None;
            }
        }
        for key in KEYS {
            let down = keys.down(key) || (key == Key::Stop && self.stop_down > 0.0);
            let travel = &mut self.travel[key.index()];
            *travel = if down { (*travel + dt / TRAVEL).min(1.0) } else { (*travel - dt / TRAVEL).max(0.0) };
        }
    }

    pub fn settling(&self, keys: Keys) -> bool {
        self.stop_down > 0.0 || self.zeroing.is_some() || self.zero_held || self.zero_travel > 0.0 || KEYS.iter().any(|k| self.travel[k.index()] != if keys.down(*k) { 1.0 } else { 0.0 })
    }

    /// The counter begins again from 000 at `time`, its wheels springing back there.
    pub fn zero(&mut self, time: f64) {
        self.zeroing = Some(Zeroing::new(self.wheels));
        self.reset = time;
    }

    /// Where rewinding from `position` stops by itself.
    pub fn rewind_stop(&self, position: f64) -> f64 {
        rewind_stop(position, self.reset)
    }

    /// STOP goes down for a moment.
    pub fn stop_pressed(&mut self) {
        self.stop_down = 0.17;
    }
}

/// Where the deck's parts are, in its own points (as its pictures were drawn).
mod place {
    pub const METERS: [(f32, f32, f32, f32); 2] = [(98.0, 31.0, 353.0, 111.0), (640.0, 31.0, 895.0, 111.0)];
    pub const LAMPS: [(f32, f32); 2] = [(368.0, 45.0), (910.0, 45.0)];
    pub const COUNTER: (f32, f32, f32, f32) = (471.0, 52.0, 565.0, 98.0);
    /// Beside the counter, its lettering above it.
    pub const ZERO: (f32, f32, f32, f32) = (586.0, 61.0, 618.0, 89.0);
    pub const WHEEL: (f32, f32, f32, f32) = (480.0, 59.0, 24.0, 32.0);
    pub const WELL: (f32, f32, f32, f32) = (262.0, 148.0, 774.0, 228.0);
    pub const KEY: (f32, f32, f32, f32) = (268.0, 152.0, 100.0, 72.0);
}

/// Where the keys and the counter were last drawn, for the tests to press them.
pub const KEY_RECTS: &str = "test-decade-deck-keys";
pub const COUNTER_RECT: &str = "test-decade-deck-counter";
pub const ZERO_RECT: &str = "test-decade-deck-zero";

/// Draws the deck in `rect` and works its keys and counter.
pub fn show(ui: &mut Ui, id: Id, rect: Rect, meters: &tape::Meters, deck: &mut Deck, controls: &Controls, shown: &mut Shown) {
    let scale = (rect.width() / WIDTH).min(rect.height() / HEIGHT);
    let origin = pos2(rect.center().x - WIDTH * scale / 2.0, rect.top());
    let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
    let block = |(x0, y0, x1, y1): (f32, f32, f32, f32)| Rect::from_min_max(at(x0, y0), at(x1, y1));
    let painter = ui.painter_at(rect);
    panel(&painter, rect, scale, &at, true);
    let window = meters_and_counter(ui, &painter, scale, &at, meters, deck, controls);
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(COUNTER_RECT), window));
    let reset = ui.interact(window, id.with("counter"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Tape counter: click to set it to 000 here"));
    shown.over_control |= reset.hovered();
    let mut zero_now = reset.clicked();
    let button = block(place::ZERO);
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(ZERO_RECT), button));
    let zero = ui.interact(button.expand(3.0 * scale), id.with("zero"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Sets the counter to 000 here. Rewinding stops when it's back at 000"));
    shown.over_control |= zero.hovered();
    // As it goes down, not as it comes up. Held down, it holds the counter at 000.
    let held = zero.is_pointer_button_down_on();
    zero_now |= held && !deck.zero_held || zero.clicked() && !deck.zero_held;
    if zero_now {
        deck.zero(controls.time);
    } else if held {
        deck.reset = controls.time;
    }
    if zero_now || held {
        shown.actions.push(Action::TapeZero { pressed: zero_now });
    }
    deck.zero_held = held;
    zero_button(&painter, button, scale, deck.zero_travel);
    if zero.has_focus() {
        painter.rect_stroke(button.expand(1.0), 4.0 * scale, Stroke::new(1.5, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
    }
    let art = deck.art.as_ref().and_then(Option::as_ref);
    // The keys in their well, each with its lettering above it.
    let well = block(place::WELL);
    bevel(&painter, well, scale, [Color32::from_rgb(69, 68, 64), Color32::from_rgb(255, 255, 255)], Color32::from_rgb(19, 18, 17));
    let (kx, ky, kw, kh) = place::KEY;
    let mut rects = Vec::with_capacity(KEYS.len());
    let mut stop_pressed = false;
    let travel = deck.travel;
    for key in KEYS {
        let i = key.index();
        painter.text(at(318.0 + i as f32 * 100.0, 135.0), egui::Align2::CENTER_CENTER, key.label(), egui::FontId::proportional(11.0 * scale), Color32::from_rgb(37, 35, 34));
        let place = Rect::from_min_size(at(kx + i as f32 * 100.0, ky), vec2(kw, kh) * scale);
        let response = ui.interact(place, id.with(("key", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(key.tip());
        shown.over_control |= response.hovered();
        if response.clicked() {
            if key == Key::Stop {
                stop_pressed = true;
            }
            shown.actions.push(Action::Tape(key));
        }
        let frame = (travel[i] * 4.0).round();
        match art {
            Some(art) => {
                let uv = Rect::from_min_size(pos2(i as f32 * 100.0 / 500.0, frame * 72.0 / 360.0), vec2(100.0 / 500.0, 72.0 / 360.0));
                painter.image(art.keys.id(), place, uv, Color32::WHITE);
            }
            None => {
                let top = place.top() + frame * 3.0 * scale;
                painter.rect_filled(Rect::from_min_max(pos2(place.left() + 2.0, top), place.max - vec2(2.0, 2.0)), 4.0 * scale, Color32::from_rgb(214, 213, 209));
                painter.text(pos2(place.center().x, top + 24.0 * scale), egui::Align2::CENTER_CENTER, key.label(), egui::FontId::proportional(10.0 * scale), Color32::from_rgb(32, 31, 30));
            }
        }
        if response.has_focus() {
            painter.rect_stroke(place.shrink(1.0), 4.0 * scale, Stroke::new(1.5, ui.visuals().selection.stroke.color), egui::StrokeKind::Inside);
        }
        rects.push(place);
    }
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(KEY_RECTS), rects));
    if stop_pressed {
        deck.stop_pressed();
    }
}

/// The two meters with their lamps, and the counter's lettering, bevelled window and wheels behind glass; the window
/// is given back. Shared by the whole deck and by the display-only half of it.
fn meters_and_counter(ui: &mut Ui, painter: &Painter, scale: f32, at: &dyn Fn(f32, f32) -> Pos2, meters: &tape::Meters, deck: &mut Deck, controls: &Controls) -> Rect {
    let block = |(x0, y0, x1, y1): (f32, f32, f32, f32)| Rect::from_min_max(at(x0, y0), at(x1, y1));
    for (c, (window, lamp)) in place::METERS.iter().zip(place::LAMPS).enumerate() {
        tape::meter(painter, block(*window), meters.needles[c].at, if c == 0 { crate::i18n::tr("Left") } else { crate::i18n::tr("Right") });
        tape::led(painter, at(lamp.0, lamp.1), meters.lamp(c));
        painter.text(at(lamp.0, lamp.1 + 9.0), egui::Align2::CENTER_TOP, crate::i18n::tr("Peak"), egui::FontId::proportional(10.0 * scale), Color32::from_rgb(70, 72, 78));
    }
    if deck.art.is_none() {
        deck.art = Some(Art::load(ui.ctx()));
    }
    let art = deck.art.as_ref().and_then(Option::as_ref);
    // The counter: its lettering, its bevelled window, and three wheels behind glass.
    spaced(painter, at(518.0, 43.0), "TAPE COUNTER", 9.0 * scale, Color32::from_rgb(37, 35, 34));
    let window = block(place::COUNTER);
    bevel(painter, window, scale, [Color32::from_rgb(88, 86, 85), Color32::from_rgb(238, 238, 238)], Color32::from_rgb(9, 8, 8));
    let reading = counter(controls.time, deck.reset);
    let (wx, wy, ww, wh) = place::WHEEL;
    let left = deck.zeroing.map_or([0.0; 3], |z| z.left());
    let turned = wheels(reading);
    deck.wheels = std::array::from_fn(|i| (turned[i] + left[i]).rem_euclid(10.0));
    for (i, turned) in deck.wheels.into_iter().enumerate() {
        let wheel = Rect::from_min_size(at(wx + i as f32 * 26.0, wy), vec2(ww, wh) * scale);
        match art {
            Some(art) => {
                let top = turned * 32.0 / 352.0;
                painter.image(art.digits.id(), wheel, Rect::from_min_max(pos2(0.0, top), pos2(1.0, top + 32.0 / 352.0)), Color32::WHITE);
                painter.image(art.glass.id(), wheel, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                painter.rect_filled(wheel, 1.0, Color32::from_rgb(25, 24, 22));
                painter.text(wheel.center(), egui::Align2::CENTER_CENTER, format!("{}", turned.floor() as u32 % 10), egui::FontId::monospace(20.0 * scale), Color32::from_rgb(255, 245, 220));
            }
        }
    }
    window
}

/// The ZERO button: a small black push button in its socket, which sinks and darkens as it's pressed, with its lettering
/// above it.
fn zero_button(painter: &Painter, rect: Rect, scale: f32, travel: f32) {
    spaced(painter, pos2(rect.center().x, rect.top() - 9.0 * scale), "ZERO", 8.0 * scale, Color32::from_rgb(37, 35, 34));
    bevel(painter, rect, scale, [Color32::from_rgb(88, 86, 85), Color32::from_rgb(238, 238, 238)], Color32::from_rgb(9, 8, 8));
    let socket = rect.shrink(4.0 * scale);
    let cap = socket.shrink(0.8 * scale * travel).translate(vec2(0.0, 1.2 * scale * travel));
    let shade = |up: u8, down: u8| Color32::from_gray(egui::lerp(f32::from(up)..=f32::from(down), travel) as u8);
    painter.rect_filled(cap, 2.5 * scale, shade(58, 38));
    let mut face = egui::Mesh::default();
    super::gradient(&mut face, cap.shrink(1.5 * scale), shade(104, 52), shade(52, 40));
    painter.add(face);
    painter.line_segment([cap.left_top() + vec2(2.5, 0.8) * scale, cap.right_top() + vec2(-2.5, 0.8) * scale], Stroke::new(scale.max(0.6), shade(150, 70)));
}

/// The deck's upper half alone, as high as it is in its own points: the meters with the counter between them.
pub const DISPLAY_ONLY_HEIGHT: f32 = 125.0;
/// Narrower than this, the display-only 1970s look is the meters alone.
pub const DISPLAY_ONLY_NARROWEST: f32 = 480.0;

/// The display-only deck's height for a strip this wide.
pub fn display_only_height(width: f32) -> f32 {
    DISPLAY_ONLY_HEIGHT * (width / WIDTH).min(1.0)
}

/// Draws the meters and the counter between them, with the keys left off the deck and nothing that answers the pointer.
pub fn show_display_only(ui: &mut Ui, rect: Rect, meters: &tape::Meters, deck: &mut Deck, controls: &Controls) {
    let scale = (rect.width() / WIDTH).min(rect.height() / DISPLAY_ONLY_HEIGHT);
    let origin = pos2(rect.center().x - WIDTH * scale / 2.0, rect.top());
    let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
    let painter = ui.painter_at(rect);
    panel(&painter, rect, scale, &at, false);
    meters_and_counter(ui, &painter, scale, &at, meters, deck, controls);
}

/// The panel: dark edges top and bottom, brushed aluminium in two tones, the lower one a little lighter, with fine
/// lines across.
fn panel(painter: &Painter, rect: Rect, scale: f32, at: &dyn Fn(f32, f32) -> Pos2, with_keys: bool) {
    let dark = Color32::from_rgb(30, 26, 23);
    painter.rect_filled(rect, 0.0, dark);
    let upper = Rect::from_min_max(pos2(rect.left(), at(0.0, 25.0).y), pos2(rect.right(), at(0.0, 117.0).y));
    let lower = Rect::from_min_max(pos2(rect.left(), at(0.0, 117.0).y), pos2(rect.right(), at(0.0, 232.0).y));
    tape::aluminium(painter, upper);
    if !with_keys {
        painter.line_segment([upper.left_bottom(), upper.right_bottom()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 60)));
        return;
    }
    let mut mesh = egui::Mesh::default();
    super::gradient(&mut mesh, lower, Color32::from_rgb(200, 200, 202), Color32::from_rgb(168, 167, 170));
    painter.add(mesh);
    let mut y = lower.top() + 2.0 * scale;
    while y < lower.bottom() {
        painter.line_segment([pos2(lower.left(), y), pos2(lower.right(), y)], Stroke::new(0.6, Color32::from_rgba_unmultiplied(0, 0, 0, 10)));
        y += 3.0 * scale.max(0.5);
    }
    painter.line_segment([lower.left_top(), lower.right_top()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 140)));
    painter.line_segment([upper.left_bottom(), upper.right_bottom()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 60)));
}

/// A bevelled opening: a frame shaded from `edge[0]` at the top to `edge[1]` at the bottom, round an inside of `inside`.
fn bevel(painter: &Painter, rect: Rect, scale: f32, edge: [Color32; 2], inside: Color32) {
    let radius = 5.0 * scale;
    let mut frame = egui::Mesh::default();
    super::gradient(&mut frame, rect.shrink2(vec2(radius, 0.0)), edge[0], edge[1]);
    painter.rect_filled(rect, radius, edge[1]);
    painter.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), rect.center().y)), radius, edge[0]);
    painter.add(frame);
    painter.rect_filled(rect.shrink(2.0 * scale.max(0.5)), radius * 0.8, inside);
}

/// Lettering spaced out, centred on `at`.
fn spaced(painter: &Painter, at: Pos2, text: &str, size: f32, colour: Color32) {
    let font = egui::FontId::proportional(size);
    let galleys: Vec<_> = text.chars().map(|c| painter.layout_no_wrap(c.to_string(), font.clone(), colour)).collect();
    let gap = size * 0.45;
    let width: f32 = galleys.iter().map(|g| g.size().x + gap).sum::<f32>() - gap;
    let mut x = at.x - width / 2.0;
    for galley in galleys {
        let w = galley.size().x;
        painter.galley(pos2(x, at.y - galley.size().y / 2.0), galley, colour);
        x += w + gap;
    }
}

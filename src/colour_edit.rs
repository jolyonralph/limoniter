//! Limoniter's one colour button, and the box it opens, used everywhere a colour is chosen.
//!
//! The button is a swatch. Its box holds a square for how pale and how bright, a slider for the hue (and one for how
//! see-through, where that matters), the colour before and after, the number of each channel written as 0-255, 0-1 or
//! 00-FF, a hex box that takes whatever people paste in (`#`, `$`, `0x`, `&H`, a trailing `h`...), buttons that copy the
//! colour as code, and the last colours chosen anywhere.
//!
//! The colour is changed as it's adjusted, not when the box closes, so that whatever it colours can follow it, and
//! [`adjusting`] tells a caller who saves things that it's still being adjusted. Esc, or a click on the "before" swatch,
//! puts it back as it was.

use eframe::egui;
pub use egui::color_picker::Alpha;
use egui::{Color32, Context, Id, Pos2, Rect, Response, Sense, Stroke, Ui, vec2};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU8, Ordering};

// ----- How a channel is written -----

/// How the numbers of a colour's channels are shown and typed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// 0 to 255.
    Dec,
    /// 0 to 1, to three places.
    Unit,
    /// 00 to FF.
    Hex,
}

impl Format {
    const ALL: [Format; 3] = [Format::Dec, Format::Unit, Format::Hex];

    fn label(self) -> &'static str {
        match self {
            Format::Dec => "0-255",
            Format::Unit => "0-1",
            Format::Hex => "00-FF",
        }
    }

    fn code(self) -> u8 {
        match self {
            Format::Dec => 0,
            Format::Unit => 1,
            Format::Hex => 2,
        }
    }

    fn from_code(code: u8) -> Self {
        match code {
            1 => Format::Unit,
            2 => Format::Hex,
            _ => Format::Dec,
        }
    }
}

/// A channel's byte as the nearest of a machine's steps, for `bits` a channel (0 to 15 for 4 bits).
pub fn level_of(byte: u8, bits: u8) -> u32 {
    let most = (1u32 << bits.clamp(1, 8)) - 1;
    (u32::from(byte) * most + 127) / 255
}

/// A machine's step as a byte, spread over 0 to 255 (15 is 255, 8 is 136).
pub fn byte_of(level: u32, bits: u8) -> u8 {
    let most = (1u32 << bits.clamp(1, 8)) - 1;
    ((level.min(most) * 255 + most / 2) / most) as u8
}

/// A channel's byte as text in a format.
pub fn format_channel(byte: u8, format: Format) -> String {
    match format {
        Format::Dec => byte.to_string(),
        Format::Unit => format!("{:.3}", f32::from(byte) / 255.0),
        Format::Hex => format!("{byte:02X}"),
    }
}

/// A channel typed in a format, as a byte. Out-of-range numbers are held to the nearest end.
pub fn parse_channel(text: &str, format: Format) -> Option<u8> {
    let text = text.trim();
    match format {
        Format::Dec => {
            if let Some(digits) = hex_digits_of(text, true) {
                return u8::from_str_radix(&digits, 16).ok();
            }
            let value: f64 = text.replace(',', ".").parse().ok()?;
            value.is_finite().then(|| value.round().clamp(0.0, 255.0) as u8)
        }
        Format::Unit => {
            let value: f64 = text.replace(',', ".").parse().ok()?;
            value.is_finite().then(|| (value.clamp(0.0, 1.0) * 255.0).round() as u8)
        }
        Format::Hex => u8::from_str_radix(&hex_digits_of(text, false)?, 16).ok(),
    }
}

// ----- Hex typed or pasted -----

/// What a hex box was given: the three channels, and the alpha if there was one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Typed {
    pub rgb: [u8; 3],
    pub alpha: Option<u8>,
}

/// The hex digits left once everything a person might paste around them is taken away: `#`, `$`, `0x`, `\x`, `&H`, a
/// trailing `h`, quotes, commas, underscores and spaces. When `needs_mark` is set, text with none of those marks and
/// no hex letter isn't taken as hex (so that "128" is a decimal number, and "$80" is hex).
fn hex_digits_of(text: &str, needs_mark: bool) -> Option<String> {
    let lower: String = text.trim().to_lowercase().chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '`' | ',' | '_' | ';')).collect();
    let marked = lower.starts_with(['#', '$', '&']) || lower.contains("0x") || lower.contains("\\x") || lower.ends_with('h');
    if needs_mark && !marked {
        return None;
    }
    let mut t = lower.replace("\\x", "").replace("0x", "");
    let basic = t.starts_with('&');
    t = t.trim_start_matches(['#', '$', '&']).to_string();
    if basic {
        t = t.strip_prefix('h').unwrap_or(&t).to_string();
    }
    if let Some(rest) = t.strip_suffix('h') {
        t = rest.to_string();
    }
    (!t.is_empty() && t.chars().all(|c| c.is_ascii_hexdigit())).then_some(t)
}

/// A colour typed or pasted as hex: `RRGGBB`, `AARRGGBB`, and the short forms `RGB` and `ARGB`, with or without what
/// people paste around them. `$0RGB` (the Amiga's) is taken as red, green and blue with no alpha.
pub fn parse_hex(text: &str) -> Option<Typed> {
    let digits = hex_digits_of(text, false)?;
    let amiga = text.trim_start().starts_with('$') && digits.len() == 4 && digits.starts_with('0');
    let nibbles: Vec<u8> = digits.chars().map(|c| c.to_digit(16).unwrap_or(0) as u8).collect();
    let doubled = |n: u8| n * 17;
    let pair = |i: usize| nibbles[i] * 16 + nibbles[i + 1];
    Some(match nibbles.len() {
        3 => Typed { rgb: [doubled(nibbles[0]), doubled(nibbles[1]), doubled(nibbles[2])], alpha: None },
        4 if amiga => Typed { rgb: [doubled(nibbles[1]), doubled(nibbles[2]), doubled(nibbles[3])], alpha: None },
        4 => Typed { rgb: [doubled(nibbles[1]), doubled(nibbles[2]), doubled(nibbles[3])], alpha: Some(doubled(nibbles[0])) },
        6 => Typed { rgb: [pair(0), pair(2), pair(4)], alpha: None },
        8 => Typed { rgb: [pair(2), pair(4), pair(6)], alpha: Some(pair(0)) },
        _ => return None,
    })
}

// ----- Colours as code, to copy -----

/// The forms a colour is copied in, each with its button's label.
pub fn copy_forms(rgba: [u8; 4], alpha: bool) -> Vec<(&'static str, String)> {
    let [r, g, b, a] = rgba;
    let mut forms = Vec::new();
    forms.push(("#hex", if alpha { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}") }));
    forms.push(("rgb()", if alpha { format!("rgba({r}, {g}, {b}, {:.3})", f32::from(a) / 255.0) } else { format!("rgb({r}, {g}, {b})") }));
    forms.push(("0x", if alpha { format!("0x{a:02X}{r:02X}{g:02X}{b:02X}") } else { format!("0x{r:02X}{g:02X}{b:02X}") }));
    forms.push(("$0RGB", format!("${:X}{:X}{:X}{:X}", 0, r >> 4, g >> 4, b >> 4)));
    forms.push(("Rust", if alpha { format!("Color32::from_rgba_unmultiplied({r}, {g}, {b}, {a})") } else { format!("Color32::from_rgb({r}, {g}, {b})") }));
    forms
}

// ----- Hue, saturation and value -----

/// Hue (0-1), saturation and value of a colour's red, green and blue.
pub fn rgb_to_hsv(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    let delta = high - low;
    let hue = if delta == 0.0 {
        0.0
    } else if high == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if high == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    } / 6.0;
    [hue, if high == 0.0 { 0.0 } else { delta / high }, high]
}

pub fn hsv_to_rgb([h, s, v]: [f32; 3]) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let channel = |n: f32| {
        let k = (n + h) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [channel(5.0), channel(3.0), channel(1.0)].map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)
}

// ----- What's remembered -----

const UNLOADED: u8 = 255;
static FORMAT: AtomicU8 = AtomicU8::new(UNLOADED);
static RECENT: Mutex<Vec<[u8; 4]>> = Mutex::new(Vec::new());
const MOST_RECENT: usize = 12;

#[cfg(not(test))]
fn format_file() -> Option<std::path::PathBuf> {
    crate::settings::data_folder().map(|folder| folder.join("colour-format"))
}

/// The format of the numbers in every colour box. It's kept in a small file of its own, so it's the same next time.
pub fn format() -> Format {
    let mut code = FORMAT.load(Ordering::Relaxed);
    if code == UNLOADED {
        #[cfg(not(test))]
        let read = format_file().and_then(|file| std::fs::read_to_string(file).ok()).and_then(|text| text.trim().parse::<u8>().ok()).unwrap_or(0);
        #[cfg(test)]
        let read = 0;
        code = read;
        FORMAT.store(code, Ordering::Relaxed);
    }
    Format::from_code(code)
}

pub fn set_format(format: Format) {
    let changed = FORMAT.swap(format.code(), Ordering::Relaxed) != format.code();
    #[cfg(not(test))]
    if changed && let Some(file) = format_file() {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, format.code().to_string());
    }
    #[cfg(test)]
    let _ = changed;
}

/// The last colours chosen in any colour box, the newest first.
pub fn recent() -> Vec<[u8; 4]> {
    RECENT.lock().map(|list| list.clone()).unwrap_or_default()
}

fn remember(rgba: [u8; 4]) {
    if let Ok(mut list) = RECENT.lock() {
        list.retain(|c| *c != rgba);
        list.insert(0, rgba);
        list.truncate(MOST_RECENT);
    }
}

// ----- Whether a box is open -----

fn adjusting_key() -> Id {
    Id::unique("limoniter-colour-box-open")
}

fn closed_key() -> Id {
    Id::unique("limoniter-colour-box-closed")
}

/// Whether a colour box is open this frame. A caller that saves what a colour sets should wait until it isn't, so
/// that dragging in the box doesn't write a file at every movement.
pub fn adjusting(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(adjusting_key())) == Some(ctx.cumulative_frame_nr())
}

/// Whether a colour box was open until this frame or the one before, which is when Esc in it mustn't also close the
/// box it's in.
pub fn was_open(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(adjusting_key())).is_some_and(|frame| frame + 1 >= ctx.cumulative_frame_nr())
}

/// Whether a colour box closed this frame, which is when what it changed should be kept.
pub fn just_closed(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(closed_key())) == Some(ctx.cumulative_frame_nr())
}

static OPEN_NEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opens the next colour box drawn, for a picture, as though its button had been clicked.
pub fn open_next_box(skip: usize) {
    SKIP.store(skip, Ordering::Relaxed);
    OPEN_NEXT.store(true, Ordering::Relaxed);
}

/// How many colour buttons the one asked for by [`open_next_box`] comes after.
static SKIP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Which tab the colour boxes show (0 RGB, 1 HSV/HSL, 2 Oklch), for a picture.
pub fn show_tab(tab: u8) {
    TAB.store(tab.min(2), Ordering::Relaxed);
}

/// As [`open_next_box`], for one egui context, which a test can use while others run.
#[cfg(test)]
pub fn open_next(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("limoniter-colour-box-open-next"), true));
}

// ----- The box's own state -----

#[derive(Clone, Default)]
struct State {
    before: Color32,
    /// The colour as typed, not premultiplied, so that going through a see-through colour loses nothing.
    rgba: [u8; 4],
    hsv: [f32; 3],
    /// The colour this state last made, to see when something else has changed it.
    made: Color32,
    hex: Option<String>,
    /// The hue of the Oklch tab, kept when the colour has no chroma to say it.
    lch_hue: f32,
    /// Picking a colour from Limoniter's window, if that's going on.
    drop: Option<Dropper>,
    /// The frame this was last drawn in: a gap means a new box was opened.
    seen: u64,
}

impl State {
    fn new(colour: Color32) -> Self {
        let rgba = colour.to_srgba_unmultiplied();
        State { before: colour, rgba, hsv: rgb_to_hsv([rgba[0], rgba[1], rgba[2]]), made: colour, hex: None, lch_hue: 0.0, drop: None, seen: 0 }
    }

    /// Takes in a colour changed from outside, keeping the hue when the new colour has none.
    fn follow(&mut self, colour: Color32) {
        if self.made != colour {
            self.rgba = colour.to_srgba_unmultiplied();
            let hsv = rgb_to_hsv([self.rgba[0], self.rgba[1], self.rgba[2]]);
            self.hsv = [if hsv[1] == 0.0 || hsv[2] == 0.0 { self.hsv[0] } else { hsv[0] }, hsv[1], hsv[2]];
            self.made = colour;
        }
    }

    /// Sets the colour from channels, and returns it.
    fn set_rgba(&mut self, rgba: [u8; 4]) -> Color32 {
        self.rgba = rgba;
        let hsv = rgb_to_hsv([rgba[0], rgba[1], rgba[2]]);
        self.hsv = [if hsv[1] == 0.0 || hsv[2] == 0.0 { self.hsv[0] } else { hsv[0] }, hsv[1], hsv[2]];
        self.made = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
        self.made
    }

    fn set_hsv(&mut self, hsv: [f32; 3]) -> Color32 {
        self.hsv = hsv;
        let [r, g, b] = hsv_to_rgb(hsv);
        self.rgba = [r, g, b, self.rgba[3]];
        self.made = Color32::from_rgba_unmultiplied(r, g, b, self.rgba[3]);
        self.made
    }
}

// ----- The button -----

/// What a place asks of the colour box beyond the colour itself.
#[derive(Clone, Copy)]
pub struct Options {
    pub alpha: Alpha,
    /// For a colour that text is drawn in: the colour it's drawn on, to show how readable it is.
    pub against: Option<Color32>,
    /// For a colour a machine has to show: its palette is offered, and the colour can be held to it.
    pub machine: Option<crate::colour_picker::Machine>,
    /// Bits a channel for a machine that keeps fewer than 8 (4 for the Amiga's OCS and ECS, 3 for the Atari ST):
    /// the channels are shown and typed in its own steps (0 to 15), and every colour lands on one of them.
    pub levels: Option<u8>,
}

impl Options {
    pub fn new(alpha: Alpha) -> Self {
        Options { alpha, against: None, machine: None, levels: None }
    }

    /// The colour is text drawn on `background`.
    pub fn text_on(mut self, background: Color32) -> Self {
        self.against = Some(background);
        self
    }

    /// The colour is one of this machine's.
    pub fn machine(mut self, machine: crate::colour_picker::Machine) -> Self {
        self.machine = Some(machine);
        self
    }

    /// The machine keeps `bits` a channel; 8 or more is every colour, as without.
    pub fn levels(mut self, bits: u8) -> Self {
        self.levels = (1..8).contains(&bits).then_some(bits);
        self
    }
}

/// A swatch that opens the colour box. The colour changes as it's adjusted and the response says so each time.
pub fn colour_button(ui: &mut Ui, colour: &mut Color32, alpha: Alpha) -> Response {
    colour_button_with(ui, colour, alpha, |_| {})
}

/// As [`colour_button`], with what the place asks of the box.
pub fn colour_button_options(ui: &mut Ui, colour: &mut Color32, options: &Options) -> Response {
    colour_button_full(ui, colour, options, |_| {})
}

/// As [`colour_button_rgb`], with what the place asks of the box.
pub fn colour_button_rgb_options(ui: &mut Ui, rgb: &mut [u8; 3], options: &Options) -> Response {
    let mut colour = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let response = colour_button_full(ui, &mut colour, &Options { alpha: Alpha::Opaque, ..*options }, |_| {});
    *rgb = [colour.r(), colour.g(), colour.b()];
    response
}

/// As [`colour_button`] for a colour of three bytes.
pub fn colour_button_rgb(ui: &mut Ui, rgb: &mut [u8; 3]) -> Response {
    let mut colour = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let response = colour_button(ui, &mut colour, Alpha::Opaque);
    *rgb = [colour.r(), colour.g(), colour.b()];
    response
}

/// As [`colour_button`], calling `on_change` with the colour at every change while it's being adjusted, and when Esc or
/// the "before" swatch puts it back.
pub fn colour_button_with(ui: &mut Ui, colour: &mut Color32, alpha: Alpha, on_change: impl FnMut(Color32)) -> Response {
    colour_button_full(ui, colour, &Options::new(alpha), on_change)
}

/// As [`colour_button_with`], with what the place asks of the box.
pub fn colour_button_full(ui: &mut Ui, colour: &mut Color32, options: &Options, mut on_change: impl FnMut(Color32)) -> Response {
    let ctx = ui.ctx().clone();
    let size = ui.spacing().interact_size;
    let (rect, mut button) = ui.allocate_exact_size(size, Sense::click());
    let popup_id = egui::Popup::default_response_id(&button);
    let state_id = button.id.with("colour-box");
    if (ctx.data_mut(|d| d.remove_temp::<bool>(Id::unique("limoniter-colour-box-open-next"))).is_some() || (OPEN_NEXT.load(Ordering::Relaxed) && SKIP.load(Ordering::Relaxed) == 0 && OPEN_NEXT.swap(false, Ordering::Relaxed))) && !egui::Popup::is_id_open(&ctx, popup_id) {
        egui::Popup::open_id(&ctx, popup_id);
    }
    if OPEN_NEXT.load(Ordering::Relaxed) && SKIP.load(Ordering::Relaxed) > 0 {
        SKIP.fetch_sub(1, Ordering::Relaxed);
    }
    let open = egui::Popup::is_id_open(&ctx, popup_id);
    if ui.is_rect_visible(rect) {
        let visuals = if open { &ui.visuals().widgets.open } else { ui.style().interact(&button) };
        let rect = rect.expand(visuals.expansion);
        egui::color_picker::show_color_at(ui.painter(), *colour, rect.shrink(1.0));
        ui.painter().rect_stroke(rect, visuals.corner_radius, Stroke::new(1.0, visuals.bg_fill), egui::StrokeKind::Inside);
    }
    button = button.on_hover_text(crate::i18n::tr("Click to change this colour"));

    // The state of one open box; a closed one is forgotten.
    let was_open = ctx.data(|d| d.get_temp::<bool>(state_id.with("was-open"))).unwrap_or(false);
    ctx.data_mut(|d| d.insert_temp(state_id.with("was-open"), open));
    // A click on the swatch goes on to the popup below, which opens it; only a box that's closed and not being
    // opened returns here.
    if !open && !button.clicked() {
        if was_open {
            let frame = ctx.cumulative_frame_nr();
            ctx.data_mut(|d| d.insert_temp(closed_key(), frame));
            if let Some(state) = ctx.data(|d| d.get_temp::<State>(state_id))
                && state.before != *colour
            {
                remember(colour.to_srgba_unmultiplied());
            }
        }
        ctx.data_mut(|d| d.remove_temp::<State>(state_id));
        return button;
    }

    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(adjusting_key(), frame));
    let mut state = ctx.data(|d| d.get_temp::<State>(state_id)).unwrap_or_else(|| State::new(*colour));
    let mut changed = false;
    let wants_keys = ctx.egui_wants_keyboard_input();
    let (escape, enter, typing) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Enter), wants_keys || i.events.iter().any(|e| matches!(e, egui::Event::Text(_)))));
    let dropping = state.drop.is_some();
    if escape && dropping {
        // Esc while picking from the window only stops the picking.
        state.drop = None;
        egui::Popup::open_id(&ctx, popup_id);
        ctx.data_mut(|d| d.insert_temp(state_id, state));
    } else if escape {
        // Back to how it was, and the live preview with it.
        if *colour != state.before {
            *colour = state.before;
            on_change(*colour);
            changed = true;
        }
        egui::Popup::close_id(&ctx, popup_id);
        ctx.data_mut(|d| d.remove_temp::<State>(state_id));
    } else {
        if enter && !typing && !dropping {
            egui::Popup::close_id(&ctx, popup_id);
        }
        if let Some(picked) = eyedropper(&ctx, &mut state, frame) {
            let rgba = [picked.r(), picked.g(), picked.b(), if options.alpha == Alpha::Opaque { 255 } else { state.rgba[3] }];
            let made = state.set_rgba(rgba);
            *colour = made;
            on_change(made);
            changed = true;
        }
        crate::fit::popup_menu_kept_open(&button, |ui| {
            changed |= colour_box(ui, colour, options, &mut state, &mut on_change, true);
        });
        if dropping && !egui::Popup::is_id_open(&ctx, popup_id) {
            // The click that picked a colour was outside the box, which would close it: it stays open.
            egui::Popup::open_id(&ctx, popup_id);
        }
        ctx.data_mut(|d| d.insert_temp(state_id, state));
    }
    if changed {
        button.mark_changed();
        ctx.request_repaint();
    }
    button
}

/// The colour box itself, for a place that has its own frame for it: true if the colour changed.
pub fn colour_picker(ui: &mut Ui, colour: &mut Color32, alpha: Alpha) -> bool {
    picker_in(ui, colour, alpha, true)
}

/// As [`colour_picker`], with what the place asks of the box (a machine's levels, its palette), and limited to `pool`
/// when that isn't empty: the only colours the screen mode can show.
pub fn colour_picker_options(ui: &mut Ui, colour: &mut Color32, options: &Options, pool: &[[u8; 3]]) -> bool {
    let id = ui.scope_id().with("colour-picker");
    let now = ui.ctx().cumulative_frame_nr();
    let mut state = ui.ctx().data(|d| d.get_temp::<State>(id)).filter(|s| s.seen + 1 >= now).unwrap_or_else(|| State::new(*colour));
    let changed = colour_box_from(ui, colour, options, &mut state, &mut |_| {}, true, pool);
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    changed
}

/// Only the square and the sliders, for a place that has number boxes of its own.
pub fn colour_area(ui: &mut Ui, colour: &mut Color32, alpha: Alpha) -> bool {
    picker_in(ui, colour, alpha, false)
}

fn picker_in(ui: &mut Ui, colour: &mut Color32, alpha: Alpha, full: bool) -> bool {
    let id = ui.scope_id().with("colour-picker");
    let now = ui.ctx().cumulative_frame_nr();
    let mut state = ui.ctx().data(|d| d.get_temp::<State>(id)).filter(|s| s.seen + 1 >= now).unwrap_or_else(|| State::new(*colour));
    let changed = colour_box(ui, colour, &Options::new(alpha), &mut state, &mut |_| {}, full);
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    changed
}

// ----- Picking from the window -----

/// A pick from the window going on: the picture of the window asked for, which arrives a frame or two later.
#[derive(Clone, Default)]
struct Dropper {
    start: u64,
    slot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

/// The colour of the pixel under a point (in points) of a picture of the window.
pub fn pixel_at(image: &egui::ColorImage, point: Pos2, pixels_per_point: f32) -> Color32 {
    let x = ((point.x * pixels_per_point).max(0.0) as usize).min(image.size[0].saturating_sub(1));
    let y = ((point.y * pixels_per_point).max(0.0) as usize).min(image.size[1].saturating_sub(1));
    image[(x, y)]
}

/// Takes the pick going on a step on: the pointer is a cross and a click anywhere in the window gives the colour under
/// it once the picture of the window has arrived. Nothing outside Limoniter's window is ever looked at.
fn eyedropper(ctx: &Context, state: &mut State, frame: u64) -> Option<Color32> {
    let dropper = state.drop.clone()?;
    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    ctx.request_repaint();
    let screen = ctx.content_rect();
    // A sheet over everything, so the click isn't also a click on whatever is under it.
    let sheet = egui::Area::new(Id::unique("limoniter-eyedropper-sheet")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| ui.allocate_response(screen.size(), Sense::click())).inner;
    let image = dropper.slot.lock().ok().and_then(|held| held.clone());
    if sheet.clicked() && frame > dropper.start {
        let image = image?;
        let at = sheet.interact_pointer_pos().or_else(|| ctx.input(|i| i.pointer.latest_pos()))?;
        state.drop = None;
        return Some(pixel_at(&image, at, ctx.pixels_per_point()));
    }
    None
}

// ----- Keys and the other ways to write a colour -----

/// How far the arrow keys pressed this frame nudge a channel: right and up add one, left and down take one, and
/// with Shift it's sixteen.
fn nudge_keys(ctx: &Context) -> i32 {
    ctx.input_mut(|input| {
        let mut count = |modifiers: egui::Modifiers| {
            let up = input.count_and_consume_key(modifiers, egui::Key::ArrowUp) + input.count_and_consume_key(modifiers, egui::Key::ArrowRight);
            let down = input.count_and_consume_key(modifiers, egui::Key::ArrowDown) + input.count_and_consume_key(modifiers, egui::Key::ArrowLeft);
            up as i32 - down as i32
        };
        // Shift first: a plain arrow would also match a shifted one.
        let big = count(egui::Modifiers::SHIFT);
        count(egui::Modifiers::NONE) + 16 * big
    })
}

/// A byte moved by some steps, held between 0 and 255.
pub fn nudged(byte: u8, steps: i32) -> u8 {
    (i32::from(byte) + steps).clamp(0, 255) as u8
}

/// Hue (0-1), saturation and lightness of a colour.
pub fn rgb_to_hsl(rgb: [u8; 3]) -> [f32; 3] {
    let [h, _, v] = rgb_to_hsv(rgb);
    let low = rgb.iter().map(|c| f32::from(*c) / 255.0).fold(1.0, f32::min);
    let lightness = (v + low) / 2.0;
    let saturation = if lightness <= 0.0 || lightness >= 1.0 { 0.0 } else { (v - low) / (1.0 - (2.0 * lightness - 1.0).abs()) };
    [h, saturation.clamp(0.0, 1.0), lightness]
}

pub fn hsl_to_rgb([h, s, l]: [f32; 3]) -> [u8; 3] {
    let v = l + s * l.min(1.0 - l);
    hsv_to_rgb([h, if v <= 0.0 { 0.0 } else { 2.0 * (1.0 - l / v) }, v])
}

/// The contrast of a colour (laid over the background if it's see-through) with the background, as the ratio shown to
/// one place and the WCAG levels it reaches.
pub fn contrast_of(rgba: [u8; 4], background: Color32) -> (String, crate::colour_picker::Grades) {
    let behind = background.to_srgba_unmultiplied();
    let alpha = f32::from(rgba[3]) / 255.0;
    let over = |c: u8, b: u8| (f32::from(c) * alpha + f32::from(b) * (1.0 - alpha)).round() as u8;
    let on_top = [over(rgba[0], behind[0]), over(rgba[1], behind[1]), over(rgba[2], behind[2])];
    let ratio = crate::colour_picker::contrast(on_top, [behind[0], behind[1], behind[2]]);
    (format!("{ratio:.1}"), crate::colour_picker::grades(ratio))
}

/// The window's own colours, as swatches to take: the document's and the window's.
fn theme_colours() -> Vec<[u8; 4]> {
    let document = crate::theme::document_theme_now();
    let window = crate::theme::window_theme();
    let mut list: Vec<[u8; 4]> = Vec::new();
    for colour in [document.editor_back, document.editor_text, document.caret, document.selection, document.active_line, window.window, window.text, window.accent] {
        let rgba = colour.to_srgba_unmultiplied();
        if !list.contains(&rgba) {
            list.push(rgba);
        }
    }
    list
}

/// A row of small swatches, and the one clicked.
fn swatches(ui: &mut Ui, list: &[[u8; 4]], has_alpha: bool, hover: &str) -> Option<[u8; 4]> {
    let mut picked = None;
    for rgba in list {
        let colour = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], if has_alpha { rgba[3] } else { 255 });
        let (rect, response) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
        egui::color_picker::show_color_at(ui.painter(), colour, rect);
        ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
        if response.on_hover_text(hover).clicked() {
            picked = Some(*rgba);
        }
    }
    picked
}

static SNAP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HSL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TAB: AtomicU8 = AtomicU8::new(0);

// ----- The box -----

const SQUARE: f32 = 190.0;

/// A rectangle filled with a gradient of four colours, one for each corner, going round from top left.
fn gradient(painter: &egui::Painter, rect: Rect, corners: [Color32; 4], across: usize, down: usize) {
    let mut mesh = egui::Mesh::default();
    for y in 0..=down {
        for x in 0..=across {
            let (fx, fy) = (x as f32 / across as f32, y as f32 / down as f32);
            let mix = |a: Color32, b: Color32, t: f32| Color32::from_rgba_premultiplied(egui::lerp(f32::from(a.r())..=f32::from(b.r()), t) as u8, egui::lerp(f32::from(a.g())..=f32::from(b.g()), t) as u8, egui::lerp(f32::from(a.b())..=f32::from(b.b()), t) as u8, egui::lerp(f32::from(a.a())..=f32::from(b.a()), t) as u8);
            let top = mix(corners[0], corners[1], fx);
            let bottom = mix(corners[3], corners[2], fx);
            mesh.colored_vertex(Pos2::new(egui::lerp(rect.left()..=rect.right(), fx), egui::lerp(rect.top()..=rect.bottom(), fy)), mix(top, bottom, fy));
        }
    }
    let stride = (across + 1) as u32;
    for y in 0..down as u32 {
        for x in 0..across as u32 {
            let i = y * stride + x;
            mesh.add_triangle(i, i + 1, i + stride);
            mesh.add_triangle(i + 1, i + stride + 1, i + stride);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// A rectangle drawn as a grid of `across` by `down` cells, each the colour `at` gives for its middle (0 to 1 across
/// and down): for a machine with few colours, so the square shows only the colours it can make, in their bands.
fn banded(painter: &egui::Painter, rect: Rect, across: usize, down: usize, at: impl Fn(f32, f32) -> Color32) {
    let (w, h) = (rect.width() / across as f32, rect.height() / down as f32);
    for y in 0..down {
        for x in 0..across {
            let cell = Rect::from_min_size(Pos2::new(rect.left() + x as f32 * w, rect.top() + y as f32 * h), vec2(w + 0.5, h + 0.5)).intersect(rect);
            painter.rect_filled(cell, 0.0, at((x as f32 + 0.5) / across as f32, (y as f32 + 0.5) / down as f32));
        }
    }
}

/// The colour a machine would show for this one: the nearest of its set, or its nearest step where it keeps fewer
/// bits. None for a machine that keeps every colour.
fn as_machine_shows<'a>(options: &Options, pool: &'a [[u8; 3]]) -> Option<impl Fn([u8; 3]) -> [u8; 3] + 'a> {
    let labs: Vec<[f32; 3]> = pool.iter().map(|&c| crate::quantise::oklab(crate::quantise::as_f32(c))).collect();
    let bits = options.levels;
    (!pool.is_empty() || bits.is_some()).then_some({
        move |c: [u8; 3]| {
            if pool.is_empty() {
                let bits = bits.unwrap_or(8);
                c.map(|v| byte_of(level_of(v, bits), bits))
            } else {
                pool[crate::quantise::nearest(&labs, crate::quantise::oklab(crate::quantise::as_f32(c))).0]
            }
        }
    })
}

fn checkers(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, Color32::from_gray(200));
    let size = (rect.height() / 2.0).max(4.0);
    let mut y = 0;
    let mut top = rect.top();
    while top < rect.bottom() {
        let mut x = f32::from(y as u8 % 2) * size;
        while rect.left() + x < rect.right() {
            let cell = Rect::from_min_size(Pos2::new(rect.left() + x, top), vec2(size, size)).intersect(rect);
            painter.rect_filled(cell, 0.0, Color32::from_gray(140));
            x += size * 2.0;
        }
        top += size;
        y += 1;
    }
}

fn contrast_with(colour: Color32) -> Color32 {
    if (u32::from(colour.r()) * 299 + u32::from(colour.g()) * 587 + u32::from(colour.b()) * 114) / 1000 > 140 { Color32::BLACK } else { Color32::WHITE }
}

/// A slider along a strip drawn by `draw`, true if it moved.
fn strip(ui: &mut Ui, value: &mut f32, hint: &str, draw: impl FnOnce(&egui::Painter, Rect)) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(SQUARE, 16.0), Sense::click_and_drag());
    let mut moved = false;
    if let Some(pos) = response.interact_pointer_pos() {
        let new = egui::remap_clamp(pos.x, rect.left()..=rect.right(), 0.0..=1.0);
        moved = new != *value;
        *value = new;
    }
    draw(ui.painter(), rect);
    let x = egui::lerp(rect.left()..=rect.right(), *value);
    ui.painter().rect_stroke(Rect::from_center_size(Pos2::new(x, rect.center().y), vec2(5.0, rect.height() + 2.0)), 2.0, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Middle);
    ui.painter().rect_stroke(Rect::from_center_size(Pos2::new(x, rect.center().y), vec2(7.0, rect.height() + 4.0)), 2.0, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Middle);
    response.on_hover_text(hint);
    moved
}

/// What the box holds, drawn in `ui`: true if the colour changed.
fn colour_box(ui: &mut Ui, colour: &mut Color32, options: &Options, state: &mut State, on_change: &mut dyn FnMut(Color32), full: bool) -> bool {
    colour_box_from(ui, colour, options, state, on_change, full, &[])
}

/// As [`colour_box`], limited to `pool` when it isn't empty: the only colours a screen mode can show (the CPC's 27,
/// EGA's 64), offered as swatches, with whatever is chosen going to the nearest of them.
#[allow(clippy::too_many_arguments)]
fn colour_box_from(ui: &mut Ui, colour: &mut Color32, options: &Options, state: &mut State, on_change: &mut dyn FnMut(Color32), full: bool, pool: &[[u8; 3]]) -> bool {
    let alpha = options.alpha;
    let has_alpha = alpha != Alpha::Opaque;
    state.seen = ui.ctx().cumulative_frame_nr();
    state.follow(*colour);
    let mut new: Option<Color32> = None;
    let format = format();

    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
    ui.vertical(|ui| {
        // How pale and how bright, then the hue.
        let (square, response) = ui.allocate_exact_size(vec2(SQUARE, SQUARE * 0.75), Sense::click_and_drag());
        if let Some(pos) = response.interact_pointer_pos() {
            let s = egui::remap_clamp(pos.x, square.left()..=square.right(), 0.0..=1.0);
            let v = egui::remap_clamp(pos.y, square.bottom()..=square.top(), 0.0..=1.0);
            if [s, v] != [state.hsv[1], state.hsv[2]] {
                new = Some(state.set_hsv([state.hsv[0], s, v]));
            }
        }
        let pure = Color32::from_rgb(hsv_to_rgb([state.hsv[0], 1.0, 1.0])[0], hsv_to_rgb([state.hsv[0], 1.0, 1.0])[1], hsv_to_rgb([state.hsv[0], 1.0, 1.0])[2]);
        // A machine with few colours shows them in bands: only what it can make.
        let shows = as_machine_shows(options, pool);
        match &shows {
            Some(snap) => banded(ui.painter(), square, 64, 48, |s, v| {
                let c = snap(hsv_to_rgb([state.hsv[0], s, 1.0 - v]));
                Color32::from_rgb(c[0], c[1], c[2])
            }),
            None => gradient(ui.painter(), square, [Color32::WHITE, pure, Color32::BLACK, Color32::BLACK], 12, 12),
        }
        let at = Pos2::new(egui::lerp(square.left()..=square.right(), state.hsv[1]), egui::lerp(square.bottom()..=square.top(), state.hsv[2]));
        let rgb = hsv_to_rgb(state.hsv);
        ui.painter().circle(at, 6.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]), Stroke::new(1.5, contrast_with(Color32::from_rgb(rgb[0], rgb[1], rgb[2]))));
        response.on_hover_text(crate::i18n::tr("How pale and how bright"));

        let mut hue = state.hsv[0];
        if strip(ui, &mut hue, crate::i18n::tr("Hue"), |painter, rect| {
            if let Some(snap) = &shows {
                banded(painter, rect, 96, 1, |h, _| {
                    let c = snap(hsv_to_rgb([h, 1.0, 1.0]));
                    Color32::from_rgb(c[0], c[1], c[2])
                });
                return;
            }
            let stops: Vec<Color32> = (0..=6).map(|i| { let c = hsv_to_rgb([i as f32 / 6.0, 1.0, 1.0]); Color32::from_rgb(c[0], c[1], c[2]) }).collect();
            for i in 0..6 {
                let part = Rect::from_min_max(Pos2::new(egui::lerp(rect.left()..=rect.right(), i as f32 / 6.0), rect.top()), Pos2::new(egui::lerp(rect.left()..=rect.right(), (i + 1) as f32 / 6.0), rect.bottom()));
                gradient(painter, part, [stops[i], stops[i + 1], stops[i + 1], stops[i]], 1, 1);
            }
        }) {
            new = Some(state.set_hsv([hue.min(0.9999), state.hsv[1], state.hsv[2]]));
        }
        if has_alpha {
            let mut a = f32::from(state.rgba[3]) / 255.0;
            let [r, g, b, _] = state.rgba;
            if strip(ui, &mut a, crate::i18n::tr("How see-through"), |painter, rect| {
                checkers(painter, rect);
                gradient(painter, rect, [Color32::TRANSPARENT, Color32::from_rgb(r, g, b), Color32::from_rgb(r, g, b), Color32::TRANSPARENT], 1, 1);
            }) {
                new = Some(state.set_rgba([r, g, b, (a * 255.0).round() as u8]));
            }
        }

        if !full {
            return;
        }
        // Before and after: the "before" swatch puts the colour back.
        ui.horizontal(|ui| {
            let half = SQUARE / 2.0 - 3.0;
            let (before, back) = ui.allocate_exact_size(vec2(half, 22.0), Sense::click());
            egui::color_picker::show_color_at(ui.painter(), state.before, before);
            let (after, _) = ui.allocate_exact_size(vec2(half, 22.0), Sense::hover());
            egui::color_picker::show_color_at(ui.painter(), *colour, after);
            if back.on_hover_text(crate::i18n::tr("Before: click to go back to this colour")).clicked() && *colour != state.before {
                let before = state.before;
                state.set_rgba(before.to_srgba_unmultiplied());
                new = Some(before);
            }
        });

        // The tabs for how the colour is written, and the picker for anything in the window.
        ui.horizontal(|ui| {
            let tab = TAB.load(Ordering::Relaxed);
            for (n, name) in ["RGB", "HSV/HSL", "Oklch"].into_iter().enumerate() {
                if ui.selectable_label(tab == n as u8, name).clicked() {
                    TAB.store(n as u8, Ordering::Relaxed);
                }
            }
            if ui.button(crate::i18n::tr("Pick\u{2026}")).on_hover_text(crate::i18n::tr("Pick a colour from anywhere in Limoniter's window: click it, or press Esc to stop")).clicked() {
                let slot: Arc<Mutex<Option<Arc<egui::ColorImage>>>> = Arc::default();
                let sink = slot.clone();
                let repaint = ui.ctx().clone();
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                    if let Ok(mut held) = sink.lock() {
                        *held = Some(image);
                    }
                    repaint.request_repaint();
                })));
                state.drop = Some(Dropper { start: ui.ctx().cumulative_frame_nr(), slot });
            }
        });
        match TAB.load(Ordering::Relaxed) {
            0 if options.levels.is_some() => {
                // In the machine's own steps.
                let bits = options.levels.unwrap_or(8);
                let most = (1u32 << bits) - 1;
                ui.label(egui::RichText::new(crate::i18n::tf!("0-{most}: the machine keeps {bits} bits a channel")).weak());
                ui.horizontal(|ui| {
                    let mut rgba = state.rgba;
                    let mut edited = false;
                    for (index, name) in ["R ", "G ", "B "].into_iter().enumerate() {
                        let mut level = level_of(rgba[index], bits);
                        if ui.add(egui::DragValue::new(&mut level).range(0..=most).speed(0.1).prefix(name)).changed() {
                            rgba[index] = byte_of(level, bits);
                            edited = true;
                        }
                    }
                    if has_alpha {
                        let drag = egui::DragValue::new(&mut rgba[3]).range(0..=255).speed(0.5).prefix("A ");
                        edited |= ui.add(drag).changed();
                    }
                    if edited {
                        new = Some(state.set_rgba(rgba));
                    }
                });
            }
            0 => {
                ui.horizontal(|ui| {
                    for f in Format::ALL {
                        if ui.selectable_label(format == f, f.label()).clicked() {
                            set_format(f);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let mut rgba = state.rgba;
                    let mut edited = false;
                    for (index, name) in ["R ", "G ", "B ", "A "].into_iter().enumerate().take(if has_alpha { 4 } else { 3 }) {
                        // The arrow keys nudge the channel that has the focus, by 16 with Shift.
                        let id = ui.next_auto_id();
                        if index == 0 {
                            ui.data_mut(|d| d.insert_temp(Id::unique("limoniter-colour-r-id"), id));
                        }
                        if ui.memory(|m| m.has_focus(id)) {
                            let steps = nudge_keys(ui.ctx());
                            if steps != 0 {
                                rgba[index] = nudged(rgba[index], steps);
                                edited = true;
                            }
                        }
                        let drag = egui::DragValue::new(&mut rgba[index]).range(0..=255).speed(0.5).prefix(name).custom_formatter(move |n, _| format_channel(n as u8, format)).custom_parser(move |text| parse_channel(text, format).map(f64::from));
                        edited |= ui.add(drag).changed();
                    }
                    if edited {
                        new = Some(state.set_rgba(rgba));
                    }
                });
            }
            1 => {
                let hsl = HSL.load(Ordering::Relaxed);
                ui.horizontal(|ui| {
                    if ui.selectable_label(!hsl, "HSV").clicked() {
                        HSL.store(false, Ordering::Relaxed);
                    }
                    if ui.selectable_label(hsl, "HSL").clicked() {
                        HSL.store(true, Ordering::Relaxed);
                    }
                });
                ui.spacing_mut().slider_width = 130.0;
                let rgb = [state.rgba[0], state.rgba[1], state.rgba[2]];
                let [h, s, third] = if hsl {
                    let [_, s, l] = rgb_to_hsl(rgb);
                    [state.hsv[0], s, l]
                } else {
                    state.hsv
                };
                let mut values = [h * 360.0, s * 100.0, third * 100.0];
                let mut edited = false;
                for (index, (name, most)) in [("H", 360.0), ("S", 100.0), (if hsl { "L" } else { "V" }, 100.0)].into_iter().enumerate() {
                    edited |= ui.add(egui::Slider::new(&mut values[index], 0.0..=most).text(name).fixed_decimals(0)).changed();
                }
                if edited {
                    let [h, s, third] = [(values[0] / 360.0).min(0.9999), values[1] / 100.0, values[2] / 100.0];
                    if hsl {
                        let [r, g, b] = hsl_to_rgb([h, s, third]);
                        new = Some(state.set_rgba([r, g, b, state.rgba[3]]));
                        state.hsv[0] = h;
                    } else {
                        new = Some(state.set_hsv([h, s, third]));
                    }
                }
            }
            _ => {
                ui.spacing_mut().slider_width = 130.0;
                let (lightness, chroma, hue) = crate::colour_picker::to_oklch([state.rgba[0], state.rgba[1], state.rgba[2]]);
                if chroma >= 0.002 {
                    state.lch_hue = hue as f32;
                }
                let mut values = [lightness as f32 * 100.0, chroma as f32, state.lch_hue];
                let mut edited = false;
                edited |= ui.add(egui::Slider::new(&mut values[0], 0.0..=100.0).text("L").fixed_decimals(1)).changed();
                edited |= ui.add(egui::Slider::new(&mut values[1], 0.0..=0.4).text("C").fixed_decimals(3)).changed();
                edited |= ui.add(egui::Slider::new(&mut values[2], 0.0..=360.0).text("h").fixed_decimals(0)).changed();
                if edited {
                    state.lch_hue = values[2];
                    let [r, g, b] = crate::colour_picker::from_oklch(f64::from(values[0]) / 100.0, f64::from(values[1]), f64::from(values[2]));
                    new = Some(state.set_rgba([r, g, b, state.rgba[3]]));
                }
            }
        }

        // The hex box, which takes what's pasted in.
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Hex"));
            let shown = if has_alpha { format!("{:02X}{:02X}{:02X}{:02X}", state.rgba[3], state.rgba[0], state.rgba[1], state.rgba[2]) } else { format!("{:02X}{:02X}{:02X}", state.rgba[0], state.rgba[1], state.rgba[2]) };
            let id = ui.scope_id().with("hex-box");
            let mut text = if ui.memory(|m| m.has_focus(id)) { state.hex.clone().unwrap_or_else(|| shown.clone()) } else { shown };
            let valid = parse_hex(&text).is_some();
            let hint = if has_alpha { crate::i18n::tr("AARRGGBB") } else { crate::i18n::tr("RRGGBB") };
            let mut edit = egui::TextEdit::singleline(&mut text).id(id).desired_width(86.0).font(egui::TextStyle::Monospace).hint_text(hint);
            if !valid {
                edit = edit.text_color(Color32::from_rgb(230, 60, 60));
            }
            let response = ui.add(edit);
            let response = response.on_hover_text(crate::i18n::tr("Type or paste a colour: RRGGBB, AARRGGBB, RGB or ARGB, with # or $ or 0x or &H in front, or h after"));
            ui.data_mut(|d| d.insert_temp(Id::unique("limoniter-colour-hex-rect"), response.rect));
            if response.changed() {
                state.hex = Some(text.clone());
                // A colour that can't be read leaves the colour as it was, and the text red.
                if let Some(typed) = parse_hex(&text) {
                    let a = if has_alpha { typed.alpha.unwrap_or(state.rgba[3]) } else { 255 };
                    new = Some(state.set_rgba([typed.rgb[0], typed.rgb[1], typed.rgb[2], a]));
                }
            }
            if response.lost_focus() {
                state.hex = None;
            }
        });

        // How readable it is, for text.
        if let Some(background) = options.against {
            let (shown, grade) = contrast_of(state.rgba, background);
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::tf!("Contrast with the background {shown}:1"));
                for (name, passed) in [("AA", grade.aa), ("AAA", grade.aaa)] {
                    let word = if passed { crate::i18n::tr("pass") } else { crate::i18n::tr("fail") };
                    let colour = if passed { Color32::from_rgb(70, 170, 90) } else { ui.visuals().warn_fg_color };
                    ui.label(egui::RichText::new(format!("{name} {word}")).color(colour));
                }
            });
        }

        // The colour as code, to copy.
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tr("Copy:"));
            for (label, text) in copy_forms(state.rgba, has_alpha) {
                if ui.small_button(label).on_hover_text(&text).clicked() {
                    ui.copy_text(text);
                }
            }
        });

        // The theme's colours, then the last ones chosen.
        for (label, list, hover) in [(crate::i18n::tr("Theme"), theme_colours(), crate::i18n::tr("A colour of the theme")), (crate::i18n::tr("Recent"), recent(), crate::i18n::tr("A colour chosen lately"))] {
            if list.is_empty() {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                ui.label(egui::RichText::new(label).weak());
                if let Some(rgba) = swatches(ui, &list, has_alpha, hover) {
                    new = Some(state.set_rgba(if has_alpha { rgba } else { [rgba[0], rgba[1], rgba[2], 255] }));
                }
            });
        }

        // The mode's own colours, the only ones it can show.
        if !pool.is_empty() {
            let list: Vec<[u8; 4]> = pool.iter().map(|c| [c[0], c[1], c[2], 255]).collect();
            let hover = crate::i18n::tr("One of the colours this screen mode can show");
            ui.label(egui::RichText::new(crate::i18n::tf!("This screen mode can show {} colours:", pool.len())).weak());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                if let Some(rgba) = swatches(ui, &list, false, hover) {
                    new = Some(state.set_rgba([rgba[0], rgba[1], rgba[2], if has_alpha { state.rgba[3] } else { 255 }]));
                }
            });
        }
        // The machine's own colours, and holding the colour to them.
        if let Some(machine) = options.machine {
            let palette = crate::colour_picker::palette(machine);
            if (1..=64).contains(&palette.len()) {
                let list: Vec<[u8; 4]> = palette.iter().map(|c| [c[0], c[1], c[2], 255]).collect();
                let hover = crate::i18n::tf!("A colour of the {name}", name = crate::i18n::tr(machine.name()));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                    if let Some(rgba) = swatches(ui, &list, false, &hover) {
                        new = Some(state.set_rgba([rgba[0], rgba[1], rgba[2], if has_alpha { state.rgba[3] } else { 255 }]));
                    }
                });
            }
            let mut snap = SNAP.load(Ordering::Relaxed);
            if ui.checkbox(&mut snap, crate::i18n::tr("Hold to the machine's colours")).on_hover_text(crate::i18n::tr("Every colour chosen goes to the nearest one the machine can show")).changed() {
                SNAP.store(snap, Ordering::Relaxed);
                if snap {
                    new = Some(state.made);
                }
            }
        }
    });

    // A mode with a set of colours to pick from: whatever was chosen goes to the nearest of them.
    if let (false, Some(chosen)) = (pool.is_empty(), new) {
        let rgba = chosen.to_srgba_unmultiplied();
        let labs: Vec<[f32; 3]> = pool.iter().map(|&c| crate::quantise::oklab(crate::quantise::as_f32(c))).collect();
        let near = pool[crate::quantise::nearest(&labs, crate::quantise::oklab(crate::quantise::as_f32([rgba[0], rgba[1], rgba[2]]))).0];
        let held = [near[0], near[1], near[2], rgba[3]];
        if held != rgba {
            new = Some(state.set_rgba(held));
        }
    }
    // A machine that keeps fewer bits: whatever was chosen goes to its nearest step.
    if let (Some(bits), Some(chosen), true) = (options.levels, new, pool.is_empty()) {
        let rgba = chosen.to_srgba_unmultiplied();
        let step = |v: u8| byte_of(level_of(v, bits), bits);
        let held = [step(rgba[0]), step(rgba[1]), step(rgba[2]), rgba[3]];
        if held != rgba {
            new = Some(state.set_rgba(held));
        }
    }
    // A machine's colours only, if asked: whatever was chosen goes to the nearest one.
    if let (Some(machine), Some(chosen)) = (options.machine, new)
        && SNAP.load(Ordering::Relaxed)
    {
        let rgba = chosen.to_srgba_unmultiplied();
        let snapped = crate::colour_picker::snap(machine, [rgba[0], rgba[1], rgba[2]]).rgb;
        new = Some(state.set_rgba([snapped[0], snapped[1], snapped[2], rgba[3]]));
    }
    match new {
        Some(made) if made != *colour || state.made != *colour => {
            *colour = made;
            on_change(made);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_with_few_colours_is_shown_in_its_bands() {
        // OCS's 4 bits: every colour shown is one of its 16 levels a channel.
        let options = Options::new(Alpha::Opaque).levels(4);
        let snap = as_machine_shows(&options, &[]).expect("an OCS colour box is banded");
        for c in [[0, 0, 0], [7, 130, 250], [255, 255, 255], [100, 200, 33]] {
            assert!(snap(c).iter().all(|v| v % 17 == 0), "{:?}", snap(c));
        }
        // A machine with a set of colours shows only those.
        let pool = [[0, 0, 0], [255, 0, 0]];
        let snap = as_machine_shows(&Options::new(Alpha::Opaque), &pool).unwrap();
        assert_eq!(snap([200, 20, 20]), [255, 0, 0]);
        // True colour is drawn smooth.
        assert!(as_machine_shows(&Options::new(Alpha::Opaque), &[]).is_none());
    }

    /// The tests that change the remembered format run one at a time.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn hex(text: &str) -> Option<([u8; 3], Option<u8>)> {
        parse_hex(text).map(|t| (t.rgb, t.alpha))
    }

    #[test]
    fn hex_is_read_with_whatever_is_pasted_around_it() {
        let want = Some(([0xFF, 0x80, 0x00], None));
        for text in ["FF8000", "ff8000", "#FF8000", "$FF8000", "0xFF8000", "0XFF8000", "&HFF8000", "&hff8000", "FF8000h", "FF8000H", "\\xFF\\x80\\x00", "\"FF8000\"", "'#ff8000'", " ff 80 00 ", "0xFF, 0x80, 0x00", "ff_80_00"] {
            assert_eq!(hex(text), want, "{text}");
        }
    }

    #[test]
    fn hex_takes_alpha_first_and_the_short_forms() {
        assert_eq!(hex("80FF8000"), Some(([0xFF, 0x80, 0x00], Some(0x80))));
        assert_eq!(hex("0x80FF8000"), Some(([0xFF, 0x80, 0x00], Some(0x80))));
        assert_eq!(hex("f80"), Some(([0xFF, 0x88, 0x00], None)));
        assert_eq!(hex("#8f80"), Some(([0xFF, 0x88, 0x00], Some(0x88))));
        // The Amiga's $0RGB has no alpha.
        assert_eq!(hex("$0f80"), Some(([0xFF, 0x88, 0x00], None)));
    }

    #[test]
    fn hex_that_cannot_be_read_is_refused() {
        for text in ["", "#", "0x", "12345", "1234567", "123456789", "GG0000", "ff80zz", "$", "&H", "rgb(1,2,3)"] {
            assert_eq!(hex(text), None, "{text}");
        }
    }

    #[test]
    fn every_byte_comes_back_the_same_in_each_format() {
        for format in Format::ALL {
            for byte in 0..=255u8 {
                assert_eq!(parse_channel(&format_channel(byte, format), format), Some(byte), "{format:?} {byte}");
            }
        }
        assert_eq!(format_channel(255, Format::Hex), "FF");
        assert_eq!(format_channel(255, Format::Unit), "1.000");
        assert_eq!(format_channel(0, Format::Unit), "0.000");
    }

    #[test]
    fn typed_channels_are_cleaned_and_held_in_range() {
        assert_eq!(parse_channel("0xff", Format::Hex), Some(255));
        assert_eq!(parse_channel("$1F", Format::Hex), Some(31));
        assert_eq!(parse_channel("$1F", Format::Dec), Some(31));
        assert_eq!(parse_channel("300", Format::Dec), Some(255));
        assert_eq!(parse_channel("0,5", Format::Unit), Some(128));
        assert_eq!(parse_channel("2", Format::Unit), Some(255));
        assert_eq!(parse_channel("words", Format::Dec), None);
    }

    #[test]
    fn colours_go_round_the_hue_circle_and_back() {
        for rgb in [[255, 0, 0], [0, 255, 0], [12, 200, 99], [255, 255, 255], [40, 40, 40], [200, 10, 150]] {
            assert_eq!(hsv_to_rgb(rgb_to_hsv(rgb)), rgb);
        }
    }

    #[test]
    fn copy_forms_write_the_colour_as_code() {
        let forms = copy_forms([0xFF, 0x88, 0x00, 0x80], true);
        assert_eq!(forms[0].1, "#FF880080");
        assert_eq!(forms[2].1, "0x80FF8800");
        assert_eq!(forms[3].1, "$0F80");
        let opaque = copy_forms([0xFF, 0x88, 0x00, 255], false);
        assert_eq!(opaque[0].1, "#FF8800");
        assert_eq!(opaque[1].1, "rgb(255, 136, 0)");
        assert_eq!(opaque[4].1, "Color32::from_rgb(255, 136, 0)");
    }

    // ----- The box, drawn -----

    struct Rig {
        ctx: Context,
        colour: Color32,
        changes: Vec<Color32>,
        button: Rect,
        hex: Rect,
        /// What `adjusting` and `just_closed` said at the end of the last frame.
        adjusting: bool,
        closed: bool,
        id: Id,
        machine: Option<crate::colour_picker::Machine>,
        against: Option<Color32>,
    }

    impl Rig {
        fn new(colour: Color32) -> Self {
            Rig { ctx: Context::default(), colour, changes: Vec::new(), button: Rect::NOTHING, hex: Rect::NOTHING, adjusting: false, closed: false, id: Id::NULL, machine: None, against: None }
        }

        fn draw(&mut self, events: Vec<egui::Event>, alpha: Alpha) {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))), events, ..Default::default() };
            let (colour, changes) = (&mut self.colour, &mut self.changes);
            let mut options = Options::new(alpha);
            options.machine = self.machine;
            options.against = self.against;
            let mut id = Id::NULL;
            let mut button = Rect::NOTHING;
            let (mut adjusting_now, mut closed_now) = (false, false);
            self.ctx.run_ui(input, |ui| {
                let response = colour_button_full(ui, colour, &options, |c| changes.push(c));
                button = response.rect;
                id = response.id;
                (adjusting_now, closed_now) = (adjusting(ui.ctx()), just_closed(ui.ctx()));
            }).textures_delta.clear();
            (self.adjusting, self.closed) = (adjusting_now, closed_now);
            self.button = button;
            self.id = id;
            self.hex = self.ctx.data(|d| d.get_temp::<Rect>(Id::unique("limoniter-colour-hex-rect"))).unwrap_or(Rect::NOTHING);
        }
    }

    fn press(pos: Pos2) -> Vec<egui::Event> {
        vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]
    }

    fn release(pos: Pos2) -> Vec<egui::Event> {
        vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]
    }

    fn key(key: egui::Key) -> Vec<egui::Event> {
        vec![egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }]
    }

    /// Opens the box the way a click does, and settles it.
    fn opened(rig: &mut Rig, alpha: Alpha) {
        rig.draw(vec![], alpha);
        open_next(&rig.ctx);
        for _ in 0..3 {
            rig.draw(vec![], alpha);
        }
        assert!(rig.adjusting, "the box is open");
    }

    /// A real click on the swatch opens the box, and another click on it closes it again.
    #[test]
    fn clicking_the_swatch_opens_the_box() {
        let mut rig = Rig::new(Color32::from_rgb(10, 20, 30));
        rig.draw(vec![], Alpha::Opaque);
        let at = rig.button.center();
        rig.draw(press(at), Alpha::Opaque);
        rig.draw(release(at), Alpha::Opaque);
        rig.draw(vec![], Alpha::Opaque);
        assert!(rig.adjusting, "the box opened");
        rig.draw(press(at), Alpha::Opaque);
        rig.draw(release(at), Alpha::Opaque);
        rig.draw(vec![], Alpha::Opaque);
        rig.draw(vec![], Alpha::Opaque);
        assert!(!rig.adjusting, "a second click closed it");
    }

    #[test]
    fn a_colour_dragged_in_the_box_changes_at_once_and_esc_puts_it_back() {
        let mut rig = Rig::new(Color32::from_rgb(10, 20, 30));
        opened(&mut rig, Alpha::Opaque);
        // The square is the first thing in the box, below the button.
        let inside = Pos2::new(rig.button.left() + 60.0, rig.button.bottom() + 40.0);
        rig.draw(press(inside), Alpha::Opaque);
        assert_ne!(rig.colour, Color32::from_rgb(10, 20, 30), "the colour followed the pointer in the same frame");
        assert!(!rig.changes.is_empty(), "the caller was told");
        let told = *rig.changes.last().unwrap();
        assert_eq!(told, rig.colour);
        rig.draw(release(inside), Alpha::Opaque);
        assert!(rig.adjusting, "still open, so a caller waits to save");
        rig.draw(key(egui::Key::Escape), Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(10, 20, 30), "Esc restored it");
        assert_eq!(*rig.changes.last().unwrap(), Color32::from_rgb(10, 20, 30), "and the caller was told");
        rig.draw(vec![], Alpha::Opaque);
        rig.draw(vec![], Alpha::Opaque);
        assert!(!rig.adjusting, "closed, so a caller can save");
    }

    #[test]
    fn a_machine_s_levels_are_its_own_steps() {
        // The Amiga's OCS: 4 bits, 0 to 15, written back as 0, 17, 34 … 255.
        assert_eq!(level_of(255, 4), 15);
        assert_eq!(level_of(0, 4), 0);
        assert_eq!(byte_of(15, 4), 255);
        assert_eq!(byte_of(8, 4), 136);
        for level in 0..16 {
            assert_eq!(level_of(byte_of(level, 4), 4), level);
        }
        // The ST's 3 bits: 0 to 7.
        assert_eq!(level_of(255, 3), 7);
        assert_eq!(byte_of(1, 3), 36);
        assert_eq!(Options::new(Alpha::Opaque).levels(8).levels, None, "8 bits is every colour");
        assert_eq!(Options::new(Alpha::Opaque).levels(4).levels, Some(4));
    }

    #[test]
    fn typing_valid_hex_changes_the_colour_and_invalid_leaves_it() {
        // How hex is read is remembered in the box (another test changes it), so this one waits its turn.
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut rig = Rig::new(Color32::from_rgb(10, 20, 30));
        opened(&mut rig, Alpha::Opaque);
        let centre = rig.hex.center();
        assert!(rig.hex.is_positive());
        rig.draw(press(centre), Alpha::Opaque);
        rig.draw(release(centre), Alpha::Opaque);
        let select_all = vec![egui::Event::Key { key: egui::Key::A, physical_key: Some(egui::Key::A), pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }];
        rig.draw(select_all, Alpha::Opaque);
        rig.draw(vec![egui::Event::Text("$00ff00".into())], Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(0, 255, 0));
        rig.draw(vec![egui::Event::Text("x".into())], Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(0, 255, 0), "text that isn't a colour leaves it as it was");
    }

    #[test]
    fn the_box_tells_a_caller_when_it_closes() {
        let mut rig = Rig::new(Color32::from_rgb(1, 2, 3));
        opened(&mut rig, Alpha::Opaque);
        let mut closed = false;
        for _ in 0..4 {
            rig.draw(key(egui::Key::Enter), Alpha::Opaque);
            closed |= rig.closed;
        }
        assert!(closed, "a frame said the box had closed");
        assert!(!rig.adjusting);
    }

    #[test]
    fn the_chosen_format_is_the_same_in_every_box() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        set_format(Format::Hex);
        let mut first = Rig::new(Color32::from_rgb(1, 2, 3));
        opened(&mut first, Alpha::Opaque);
        let mut second = Rig::new(Color32::from_rgb(4, 5, 6));
        opened(&mut second, Alpha::Opaque);
        assert_eq!(format(), Format::Hex);
        assert_eq!(format_channel(171, format()), "AB");
        set_format(Format::Unit);
        assert_eq!(format_channel(255, format()), "1.000");
        set_format(Format::Dec);
        assert_eq!(format_channel(255, format()), "255");
    }

    #[test]
    fn recent_colours_keep_the_newest_twelve_once_each() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        for n in 0..20u8 {
            remember([n, 0, 0, 255]);
        }
        remember([19, 0, 0, 255]);
        let list = recent();
        assert_eq!(list.len(), MOST_RECENT);
        assert_eq!(list[0], [19, 0, 0, 255]);
        assert_eq!(list.iter().filter(|c| **c == [19, 0, 0, 255]).count(), 1);
    }

    #[test]
    fn state_keeps_the_hue_of_a_grey() {
        let mut state = State::new(Color32::from_rgb(200, 0, 0));
        let hue = state.hsv[0];
        state.set_rgba([120, 120, 120, 255]);
        assert_eq!(state.hsv[0], hue);
        let made = state.set_hsv([0.5, 1.0, 1.0]);
        assert_eq!(made, Color32::from_rgb(0, 255, 255));
    }

    // ----- Picking, tabs, nudging and the rest -----

    #[test]
    fn the_other_ways_to_write_a_colour_round_trip() {
        for rgb in [[255, 0, 0], [12, 200, 99], [255, 255, 255], [0, 0, 0], [40, 40, 40], [200, 10, 150], [1, 2, 3]] {
            let back = hsl_to_rgb(rgb_to_hsl(rgb));
            for (a, b) in back.iter().zip(rgb) {
                assert!(a.abs_diff(b) <= 1, "HSL {rgb:?} came back {back:?}");
            }
            let (l, c, h) = crate::colour_picker::to_oklch(rgb);
            let back = crate::colour_picker::from_oklch(l, c, h);
            for (a, b) in back.iter().zip(rgb) {
                assert!(a.abs_diff(b) <= 1, "Oklch {rgb:?} came back {back:?}");
            }
        }
        assert_eq!(rgb_to_hsl([255, 0, 0]), [0.0, 1.0, 0.5]);
        assert_eq!(hsl_to_rgb([0.0, 0.0, 1.0]), [255, 255, 255]);
    }

    #[test]
    fn contrast_is_worked_out_and_graded() {
        let white = Color32::WHITE;
        let (shown, grade) = contrast_of([0, 0, 0, 255], white);
        assert_eq!(shown, "21.0");
        assert!(grade.aa && grade.aaa);
        let (shown, grade) = contrast_of([118, 118, 118, 255], white);
        assert_eq!(shown, "4.5");
        assert!(grade.aa && !grade.aaa, "#767676 on white is the plainest grey that passes AA");
        let (_, grade) = contrast_of([200, 200, 200, 255], white);
        assert!(!grade.aa);
        // Half see-through black on white is mid grey.
        assert_eq!(contrast_of([0, 0, 0, 128], white).0, "4.0");
    }

    #[test]
    fn a_pixel_is_found_under_a_point_whatever_the_scale() {
        let mut image = egui::ColorImage::new([4, 2], vec![Color32::BLACK; 8]);
        image[(3, 1)] = Color32::from_rgb(1, 2, 3);
        assert_eq!(pixel_at(&image, Pos2::new(1.5, 0.5), 2.0), Color32::from_rgb(1, 2, 3));
        assert_eq!(pixel_at(&image, Pos2::new(99.0, 99.0), 1.0), Color32::from_rgb(1, 2, 3), "held inside the picture");
        assert_eq!(pixel_at(&image, Pos2::new(-5.0, -5.0), 1.0), Color32::BLACK);
    }

    #[test]
    fn nudging_holds_a_byte_between_0_and_255() {
        assert_eq!(nudged(10, 1), 11);
        assert_eq!(nudged(10, -16), 0);
        assert_eq!(nudged(250, 16), 255);
    }

    fn arrow(key: egui::Key, shift: bool) -> Vec<egui::Event> {
        vec![egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE } }]
    }

    #[test]
    fn arrows_nudge_the_focused_channel_and_shift_makes_it_sixteen() {
        let mut rig = Rig::new(Color32::from_rgb(100, 20, 30));
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        TAB.store(0, Ordering::Relaxed);
        opened(&mut rig, Alpha::Opaque);
        let id = rig.ctx.data(|d| d.get_temp::<Id>(Id::unique("limoniter-colour-r-id"))).expect("the red box");
        rig.ctx.memory_mut(|m| m.request_focus(id));
        rig.draw(vec![], Alpha::Opaque);
        rig.draw(arrow(egui::Key::ArrowUp, false), Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(101, 20, 30));
        rig.draw(arrow(egui::Key::ArrowUp, true), Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(117, 20, 30));
        rig.draw(arrow(egui::Key::ArrowLeft, false), Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(116, 20, 30));
        rig.draw(arrow(egui::Key::ArrowDown, true), Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(100, 20, 30));
    }

    fn pick_state(rig: &Rig, colour: Color32) {
        let state_id = rig.id.with("colour-box");
        let mut state: State = rig.ctx.data(|d| d.get_temp(state_id)).expect("the open box's state");
        let image = Arc::new(egui::ColorImage::new([1280, 720], vec![colour; 1280 * 720]));
        state.drop = Some(Dropper { start: 0, slot: Arc::new(Mutex::new(Some(image))) });
        rig.ctx.data_mut(|d| d.insert_temp(state_id, state));
    }

    #[test]
    fn a_click_in_the_window_picks_its_colour_and_the_box_stays_open() {
        let mut rig = Rig::new(Color32::from_rgb(10, 20, 30));
        opened(&mut rig, Alpha::Opaque);
        pick_state(&rig, Color32::from_rgb(9, 8, 7));
        rig.draw(vec![], Alpha::Opaque);
        let at = Pos2::new(900.0, 500.0);
        // The pointer arrives before it presses, as a hand's does.
        rig.draw(vec![egui::Event::PointerMoved(at)], Alpha::Opaque);
        rig.draw(press(at), Alpha::Opaque);
        rig.draw(release(at), Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(9, 8, 7));
        assert!(rig.changes.contains(&Color32::from_rgb(9, 8, 7)));
        rig.draw(vec![], Alpha::Opaque);
        assert!(rig.adjusting, "the click didn't close the box");
        let state: State = rig.ctx.data(|d| d.get_temp(rig.id.with("colour-box"))).expect("state");
        assert!(state.drop.is_none(), "one pick only");
    }

    #[test]
    fn esc_while_picking_only_stops_picking() {
        let mut rig = Rig::new(Color32::from_rgb(10, 20, 30));
        opened(&mut rig, Alpha::Opaque);
        let inside = Pos2::new(rig.button.left() + 60.0, rig.button.bottom() + 40.0);
        rig.draw(press(inside), Alpha::Opaque);
        rig.draw(release(inside), Alpha::Opaque);
        let moved = rig.colour;
        pick_state(&rig, Color32::WHITE);
        rig.draw(vec![], Alpha::Opaque);
        rig.draw(key(egui::Key::Escape), Alpha::Opaque);
        let state: State = rig.ctx.data(|d| d.get_temp(rig.id.with("colour-box"))).expect("still open");
        assert!(state.drop.is_none());
        assert_eq!(rig.colour, moved, "the colour was left as it was");
        assert!(rig.adjusting);
        rig.draw(key(egui::Key::Escape), Alpha::Opaque);
        assert_eq!(rig.colour, Color32::from_rgb(10, 20, 30), "a second Esc restores it");
    }

    #[test]
    fn every_tab_draws_and_a_machine_holds_the_colour_to_its_own() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        for tab in 0..3u8 {
            TAB.store(tab, Ordering::Relaxed);
            let mut rig = Rig::new(Color32::from_rgb(10, 120, 200));
            rig.against = Some(Color32::WHITE);
            opened(&mut rig, Alpha::OnlyBlend);
            assert!(rig.adjusting, "tab {tab}");
        }
        TAB.store(0, Ordering::Relaxed);
        SNAP.store(true, Ordering::Relaxed);
        let mut rig = Rig::new(Color32::from_rgb(0, 0, 0));
        rig.machine = Some(crate::colour_picker::Machine::C64);
        opened(&mut rig, Alpha::Opaque);
        let centre = rig.hex.center();
        rig.draw(press(centre), Alpha::Opaque);
        rig.draw(release(centre), Alpha::Opaque);
        rig.draw(vec![egui::Event::Key { key: egui::Key::A, physical_key: Some(egui::Key::A), pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }], Alpha::Opaque);
        rig.draw(vec![egui::Event::Text("FF0001".into())], Alpha::Opaque);
        SNAP.store(false, Ordering::Relaxed);
        let palette = crate::colour_picker::palette(crate::colour_picker::Machine::C64);
        let got = [rig.colour.r(), rig.colour.g(), rig.colour.b()];
        assert!(palette.contains(&got), "{got:?} is one of the C64's");
        assert_ne!(got, [255, 0, 1]);
    }

    #[test]
    fn tag_colours_being_chosen_show_until_cleared() {
        crate::own_tags::set_preview(vec![(9, [1, 2, 3])]);
        assert_eq!(crate::own_tags::colour(9), Color32::from_rgb(1, 2, 3));
        crate::own_tags::clear_preview();
        assert_eq!(crate::own_tags::colour(9), Color32::GRAY);
    }
}

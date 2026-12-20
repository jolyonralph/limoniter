//! The tracker's new look: a tab in a window, laid out from its own size by `tracker::geo` (one set of channel edges
//! for the scopes, headers, stripes, the editing strip, the cursor, a block and the mouse), with the double-height
//! editing strip fixed in the middle of the pattern. This first styling is plain; the geometry is what it is for.
//! The 1990 look, the ProTracker-style screen, is `tracker_screen` as it was.

use super::*;
use crate::i18n::{tf, tr};
use crate::tracker::font::glyph as glyph6;
use crate::tracker::font8::{glyph8, glyph16};
use crate::tracker::geo::{self, Density, Geometry, Input, Kind, Name, StatusBtn};
use crate::tracker::ops::Field;
use std::sync::Arc;

// The palette: the design guide's steel panel, its mode faces for the editing strip, and its two glass colours.
const BEVEL_HI: Color32 = Color32::from_rgb(0xE0, 0xE4, 0xEC);
const SEC_HI: Color32 = Color32::from_rgb(0xBC, 0xC4, 0xD0);
const BUTTON: Color32 = Color32::from_rgb(0x92, 0x9C, 0xAA);
const PANEL_FACE: Color32 = Color32::from_rgb(0x78, 0x84, 0x94);
const RECESS: Color32 = Color32::from_rgb(0x56, 0x61, 0x70);
const BEV_SH: Color32 = Color32::from_rgb(0x39, 0x44, 0x52);
const DEEP: Color32 = Color32::from_rgb(0x19, 0x21, 0x2C);
const WELL: Color32 = Color32::from_rgb(0x08, 0x0E, 0x18);
const DISPLAY_TEXT: Color32 = Color32::from_rgb(0xE0, 0xEC, 0xF8);
const GOLD: Color32 = Color32::from_rgb(0xFF, 0xD0, 0x60);
const CURSOR_INK: Color32 = Color32::from_rgb(0x10, 0x18, 0x20);
const AMBER: Color32 = Color32::from_rgb(0xE8, 0xA8, 0x20);
// The pattern, in the classic light palette.
const ROW_PLAIN: Color32 = Color32::from_rgb(0xA4, 0xAD, 0xBA);
const ROW_BEAT: Color32 = Color32::from_rgb(0xB5, 0xBE, 0xCC);
const ROW_MEASURE: Color32 = Color32::from_rgb(0xC6, 0xCF, 0xDC);
const ROW_OUTSIDE: Color32 = Color32::from_rgb(0x6E, 0x78, 0x88);
const NOTE_INK: Color32 = Color32::from_rgb(0x10, 0x1A, 0x28);
const SAMPLE_INK: Color32 = Color32::from_rgb(0x23, 0x4B, 0x75);
const EFFECT_INK: Color32 = Color32::from_rgb(0x71, 0x34, 0x4D);
const PARAM_INK: Color32 = Color32::from_rgb(0x51, 0x3D, 0x68);
const EMPTY_INK: Color32 = Color32::from_rgb(0x79, 0x86, 0x95);
const ROWNUM_INK: Color32 = Color32::from_rgb(0x34, 0x45, 0x58);
const DIVIDER: Color32 = Color32::from_rgb(0x8A, 0x95, 0xA5);
const DIVIDER_STRONG: Color32 = Color32::from_rgb(0x4E, 0x5A, 0x6A);
const BLOCK_TINT: Color32 = Color32::from_rgb(0xA8, 0x98, 0xCC);
const BLOCK_STRIP: Color32 = Color32::from_rgb(0x53, 0x3E, 0x78);
// The editing strip's faces, by what the tracker is doing.
const FACE_STOP: Color32 = Color32::from_rgb(0x34, 0x4A, 0x68);
const FACE_EDIT: Color32 = Color32::from_rgb(0x18, 0x48, 0x98);
const FACE_PLAY: Color32 = Color32::from_rgb(0x10, 0x60, 0x58);
const FACE_REC: Color32 = Color32::from_rgb(0x98, 0x24, 0x28);
// Glass: the scopes and the sample's wave.
const GLASS: Color32 = Color32::from_rgb(0x05, 0x0E, 0x13);
const GRID: Color32 = Color32::from_rgb(0x10, 0x26, 0x2A);
const ZERO_LINE: Color32 = Color32::from_rgb(0x1A, 0x3B, 0x40);
const TRACE: Color32 = Color32::from_rgb(0x56, 0xFC, 0xA0);
const TRACE_DIM: Color32 = Color32::from_rgb(0x16, 0x68, 0x46);
const LOOP_BAND: Color32 = Color32::from_rgb(0x1C, 0x2C, 0x58);

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// What the tracker is doing, which the strip's face shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Stop,
    Edit,
    Play,
    Rec,
}

impl Mode {
    fn face(self) -> Color32 {
        match self {
            Mode::Stop => FACE_STOP,
            Mode::Edit => FACE_EDIT,
            Mode::Play => FACE_PLAY,
            Mode::Rec => FACE_REC,
        }
    }

    fn word(self) -> String {
        match self {
            Mode::Stop => tr("STOP"),
            Mode::Edit => tr("EDIT"),
            Mode::Play => tr("PLAY"),
            Mode::Rec => tr("REC"),
        }
        .to_string()
    }
}

// ---------- Fonts and the canvas ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum F {
    /// 6 by 8: the condensed font, small labels.
    F6,
    /// 8 by 8: pattern data and controls.
    F8,
    /// 8 by 16: the editing strip.
    F16,
    /// 6 by 16: the strip when condensed.
    F6T,
}

impl F {
    const ALL: [F; 4] = [F::F6, F::F8, F::F16, F::F6T];

    fn w(self) -> i32 {
        if matches!(self, F::F6 | F::F6T) { 6 } else { 8 }
    }

    fn h(self) -> i32 {
        if matches!(self, F::F6 | F::F8) { 8 } else { 16 }
    }

    fn index(self) -> usize {
        self as usize
    }
}

type Uvs = Arc<Vec<HashMap<char, Rect>>>;

pub(super) struct Fonts {
    texture: egui::TextureHandle,
    uv: Uvs,
    white: Rect,
}

pub(super) fn build_fonts(ctx: &egui::Context) -> Fonts {
    let mut chars = crate::tracker::font8::chars();
    for c in crate::tracker::font::chars() {
        if !chars.contains(&c) {
            chars.push(c);
        }
    }
    let cols = 16usize;
    let rows = chars.len().div_ceil(cols);
    let width = cols * 8;
    let height: usize = F::ALL.iter().map(|f| rows * f.h() as usize).sum::<usize>() + 2;
    let mut pixels = vec![Color32::TRANSPARENT; width * height];
    let mut uv = Vec::new();
    let mut top = 0usize;
    for f in F::ALL {
        let (cw, ch) = (f.w() as usize, f.h() as usize);
        let mut map = HashMap::new();
        for (i, &c) in chars.iter().enumerate() {
            let (cx, cy) = ((i % cols) * cw, top + (i / cols) * ch);
            let mut put = |x: usize, y: usize| pixels[(cy + y) * width + cx + x] = Color32::WHITE;
            match f {
                F::F6 => {
                    for (y, row) in glyph6(c).iter().enumerate() {
                        (0..5).filter(|x| row >> (4 - x) & 1 == 1).for_each(|x| put(x, y));
                    }
                }
                F::F6T => {
                    for (y, row) in glyph6(c).iter().enumerate() {
                        for x in (0..5).filter(|x| row >> (4 - x) & 1 == 1) {
                            put(x, y * 2);
                            put(x, y * 2 + 1);
                        }
                    }
                }
                F::F8 => {
                    for (y, row) in glyph8(c).iter().enumerate() {
                        (0..8).filter(|x| row >> (7 - x) & 1 == 1).for_each(|x| put(x, y));
                    }
                }
                F::F16 => {
                    for (y, row) in glyph16(c).iter().enumerate() {
                        (0..8).filter(|x| row >> (7 - x) & 1 == 1).for_each(|x| put(x, y));
                    }
                }
            }
            let (w, h) = (width as f32, height as f32);
            map.insert(c, Rect::from_min_max(pos2(cx as f32 / w, cy as f32 / h), pos2((cx + cw) as f32 / w, (cy + ch) as f32 / h)));
        }
        uv.push(map);
        top += rows * ch;
    }
    // A block of white at the bottom corner: filled rectangles go through the same mesh, so everything drawn keeps its order.
    for y in 0..2 {
        for x in 0..2 {
            pixels[(top + y) * width + x] = Color32::WHITE;
        }
    }
    let (w, h) = (width as f32, height as f32);
    let white = Rect::from_min_max(pos2(0.5 / w, (top as f32 + 0.5) / h), pos2(1.5 / w, (top as f32 + 1.5) / h));
    let texture = ctx.load_texture("tracker-look-fonts", egui::ColorImage::new([width, height], pixels), egui::TextureOptions::NEAREST);
    Fonts { texture, uv: Arc::new(uv), white }
}

/// Draws in the screen's logical pixels, everything in order through one mesh.
pub(super) struct Px {
    painter: egui::Painter,
    origin: Pos2,
    unit: f32,
    mesh: Mesh,
    uv: Uvs,
    white: Rect,
}

impl Px {
    fn rect_of(&self, r: R) -> Rect {
        Rect::from_min_size(self.origin + vec2(r.x as f32, r.y as f32) * self.unit, vec2(r.w as f32, r.h as f32) * self.unit)
    }

    fn fill(&mut self, r: R, color: Color32) {
        if r.w > 0 && r.h > 0 {
            let rect = self.rect_of(r);
            self.mesh.add_rect_with_uv(rect, self.white, color);
        }
    }

    fn text(&mut self, f: F, x: i32, y: i32, text: &str, color: Color32) {
        for (i, ch) in text.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let map = &self.uv[f.index()];
            let key = if map.contains_key(&ch.to_ascii_uppercase()) { ch.to_ascii_uppercase() } else { '\0' };
            let uv = map[&key];
            let rect = self.rect_of(R::new(x + i as i32 * f.w(), y, f.w(), f.h()));
            self.mesh.add_rect_with_uv(rect, uv, color);
        }
    }

    /// A one-pixel frame: `tl` on the top and left, `br` on the bottom and right.
    fn frame(&mut self, r: R, tl: Color32, br: Color32) {
        self.fill(R::new(r.x, r.y, r.w, 1), tl);
        self.fill(R::new(r.x, r.y, 1, r.h), tl);
        self.fill(R::new(r.x, r.y + r.h - 1, r.w, 1), br);
        self.fill(R::new(r.x + r.w - 1, r.y, 1, r.h), br);
    }

    /// A raised face, or a pressed one with the bevel reversed.
    fn raised(&mut self, r: R, pressed: bool, face: Color32) {
        self.fill(r, face);
        if pressed {
            self.frame(r, BEV_SH, BEVEL_HI);
        } else {
            self.frame(r, BEVEL_HI, BEV_SH);
        }
    }

    /// A recessed well for a value.
    fn well(&mut self, r: R, face: Color32) {
        self.fill(r, face);
        self.frame(r, BEV_SH, BEVEL_HI);
    }

    /// A label engraved with a pixel of light below it.
    fn engraved(&mut self, f: F, x: i32, y: i32, text: &str) {
        self.text(f, x + 1, y + 1, text, BEVEL_HI);
        self.text(f, x, y, text, DEEP);
    }

    fn finish(mut self) {
        let id = self.mesh.texture_id;
        let mesh = std::mem::replace(&mut self.mesh, Mesh::with_texture(id));
        if !mesh.is_empty() {
            self.painter.add(mesh);
        }
    }
}

/// A label's width in a font.
fn text_w(f: F, s: &str) -> i32 {
    s.chars().count() as i32 * f.w()
}

/// The status band's left side takes this much (the mode, the place in the song and the channels shown).
const STATUS_LEFT: i32 = 4 + 40 + 4 + 174 + 4 + 88;

/// The lit segments' colours: green below 60 per cent, yellow-green to 80, amber to 90 and orange-red above.
fn led_colour(at: f32) -> Color32 {
    if at < 0.6 {
        Color32::from_rgb(0x36, 0xD2, 0x6A)
    } else if at < 0.8 {
        Color32::from_rgb(0xA8, 0xE0, 0x3A)
    } else if at < 0.9 {
        Color32::from_rgb(0xF0, 0xB0, 0x20)
    } else {
        Color32::from_rgb(0xF0, 0x60, 0x20)
    }
}

/// What the person has asked of the strip's fields, for painting a step.
struct StepInk {
    note: Color32,
    sample: Color32,
    volume: Color32,
    effect: Color32,
    param: Color32,
    empty: Color32,
}

impl TrackerTab {
    pub fn mode(&self) -> Mode {
        match (self.playing.is_some(), self.editor.edit_mode) {
            (true, true) => Mode::Rec,
            (true, false) => Mode::Play,
            (false, true) => Mode::Edit,
            (false, false) => Mode::Stop,
        }
    }

    fn fonts(&mut self, ctx: &egui::Context) -> (egui::TextureId, Uvs, Rect) {
        if self.fonts.is_none() {
            self.fonts = Some(build_fonts(ctx));
        }
        let f = self.fonts.as_ref().expect("made above");
        (f.texture.id(), f.uv.clone(), f.white)
    }

    /// Saves what is remembered between runs.
    fn remember(&self) {
        self.prefs.remember();
    }

    /// The layout the screen last drew with, if it has drawn.
    #[cfg(test)]
    pub fn geometry(&self) -> Option<&Geometry> {
        self.geo.as_ref()
    }

    /// The sample panel opened or shut, as the person asks.
    pub fn toggle_panel(&mut self) {
        let channels = self.editor.module.channels();
        let open = self.geo.as_ref().is_some_and(|g| g.panel.is_some());
        let class = self.prefs.class_mut(channels);
        class.panel_open = !open;
        class.panel_user = true;
        self.remember();
    }

    /// Steps to the bank a way along: the view and the cursor's channel together, the row and field kept.
    pub fn bank_step(&mut self, direction: i32) {
        let Some(g) = self.geo.as_ref() else { return };
        if !g.hidden_any() {
            return;
        }
        let first = g.bank_first(direction, false);
        let by = first as i32 - g.first as i32;
        self.first = first;
        self.editor.channel = (self.editor.channel as i32 + by).clamp(0, self.editor.module.channels() as i32 - 1) as usize;
        if let Some(g) = self.geo.as_mut() {
            g.first = first;
            g.input.first = first;
        }
        self.seen_channel = self.editor.channel;
    }

    // ---------- Drawing ----------

    pub(super) fn draw_modern(&mut self, ui: &mut Ui, input_on: bool) {
        let rect = ui.available_rect_before_wrap();
        // Not focusable: a Tab must reach the tracker's own keys, and a focused widget would take them all.
        // An id of its own: one counted from what's drawn before it changes when a bar comes or goes above, and a click
        // begun before that (or a menu open) is lost.
        ui.allocate_rect(rect, Sense::hover());
        let response = ui.interact(rect, ui.scope_id().with("tracker"), Sense::CLICK | Sense::DRAG);
        let ppp = ui.ctx().pixels_per_point();
        let caps = self.editor.caps();
        let scale = match self.scale {
            ScaleMode::Fill => geo::auto_scale(rect.width() * ppp, rect.height() * ppp, caps.channels),
            ScaleMode::X1 => 1,
            ScaleMode::X2 => 2,
            ScaleMode::X3 => 3,
        };
        let unit = scale as f32 / ppp;
        let origin = pos2((rect.min.x * ppp).round() / ppp, (rect.min.y * ppp).round() / ppp);
        let (w, h) = ((rect.width() / unit).floor() as i32, (rect.height() / unit).floor() as i32);
        // The layout is worked out again only when the size, the song's channels or a choice changes.
        let input = Input { width: w, height: h, caps, prefs: *self.prefs.class(caps.channels), first: self.first, pattern_only: self.pattern_only };
        let key = |i: Input| Input { first: 0, ..i };
        let mut g = match self.geo.take() {
            Some(g) if g.input == input => g,
            Some(g) if key(g.input) == key(input) => Geometry::new(input),
            _ => {
                let mut g = Geometry::new(input);
                g.follow(self.editor.channel);
                g
            }
        };
        if self.editor.channel != self.seen_channel {
            g.follow(self.editor.channel);
            self.seen_channel = self.editor.channel;
        }
        g.input.first = g.first;
        self.first = g.first;
        let to_x = |p: Pos2| ((p.x - origin.x) / unit).floor() as i32;
        let to_y = |p: Pos2| ((p.y - origin.y) / unit).floor() as i32;
        if input_on && let Some(p) = response.interact_pointer_pos().or(response.hover_pos()) {
            let (x, y) = (to_x(p), to_y(p));
            if response.hovered() {
                if g.splitter.is_some_and(|s| R::new(s.x - 2, s.y, s.w + 4, s.h).has(x, y)) || self.splitting {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 1.0 && (g.hit(x, y).is_some() || g.row_rect(-g.rows_each).y <= y && y < g.edit.y + g.edit.h && x < g.right) {
                    self.editor.move_rows(if scroll > 0.0 { -1 } else { 1 });
                }
            }
            let origin_pos = ui.input(|i| i.pointer.press_origin()).map(|o| (to_x(o), to_y(o)));
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Some((ox, oy)) = origin_pos
            {
                if g.splitter.is_some_and(|s| R::new(s.x - 2, s.y, s.w + 4, s.h).has(ox, oy)) {
                    self.splitting = true;
                } else if self.sampler && self.wave_rect(&g).has(ox, oy) {
                    self.drag_from = Some(self.frame_in(self.wave_rect(&g), ox));
                } else if let Some(hit) = g.hit(ox, oy) {
                    self.editor.move_rows(hit.offset);
                    self.editor.channel = hit.channel;
                    self.editor.field = hit.field;
                    self.editor.unmark();
                    self.drag_pat = Some((hit.offset, 0));
                }
            }
            if response.dragged_by(egui::PointerButton::Primary) {
                if self.splitting {
                    let wanted = g.width() - OUTER_HALF - x;
                    let snapped = geo::snap_panel(&g.input, wanted);
                    let channels = self.editor.module.channels();
                    let class = self.prefs.class_mut(channels);
                    class.panel_w = snapped;
                    class.panel_open = true;
                    class.panel_user = true;
                } else if let Some(from) = self.drag_from {
                    let to = self.frame_in(self.wave_rect(&g), x);
                    self.editor.set_sample_loop(from.min(to), from.abs_diff(to));
                } else if let Some((start_offset, moved)) = self.drag_pat
                    && let Some(hit) = g.hit_clamped(x, y.clamp(g.row_rect(-g.rows_each).y, g.row_rect(g.rows_each).y + geo::ROW_PITCH - 1))
                {
                    // The rows move with the cursor, so a drag counts rows from where it began.
                    let wanted = hit.offset - start_offset;
                    if self.editor.anchor.is_none() && (wanted != 0 || hit.channel != self.editor.channel) {
                        self.editor.mark();
                    }
                    self.editor.move_rows(wanted - moved);
                    self.drag_pat = Some((start_offset, wanted));
                    self.editor.channel = hit.channel;
                    self.editor.field = hit.field;
                }
            } else if response.clicked_by(egui::PointerButton::Primary) {
                self.click_modern(&g, x, y, ui.input(|i| i.modifiers.shift));
            } else if response.clicked_by(egui::PointerButton::Secondary) {
                self.ins_menu = None;
                if let Some(parts) = g.panel_parts()
                    && parts.list.has(x, y)
                {
                    // A right click on an instrument in the list opens that instrument's menu.
                    let n = self.plist_first(parts.list) + ((y - parts.list.y) / geo::ROW_PITCH) as usize;
                    if n <= self.editor.module.slot_count() {
                        self.open_ins_menu(n);
                    }
                } else if let Some(hit) = g.hit(x, y) {
                    if self.editor.anchor.is_none() {
                        self.editor.mark();
                    }
                    self.editor.move_rows(hit.offset);
                    self.editor.channel = hit.channel;
                    self.editor.field = hit.field;
                }
            }
            if response.drag_stopped() {
                if self.splitting {
                    self.remember();
                }
                self.splitting = false;
                self.drag_from = None;
                self.drag_pat = None;
            }
        }
        self.shot = Some((origin, unit));
        self.ins_menu_ui(&response);
        let slot = g.panel_parts().and_then(|parts| {
            let p = ui.input(|i| i.pointer.latest_pos())?;
            let (x, y) = (to_x(p), to_y(p));
            let n = self.plist_first(parts.list) + ((y - parts.list.y) / geo::ROW_PITCH).max(0) as usize;
            (parts.list.has(x, y) && n >= 1 && n <= self.editor.module.slot_count()).then_some(n)
        });
        self.library_drop(ui.ctx(), &response, slot);
        // A drag that ends away from the window still ends.
        if !response.dragged() && (self.splitting || self.drag_pat.is_some()) && !ui.input(|i| i.pointer.any_down()) {
            self.splitting = false;
            self.drag_pat = None;
        }
        // The size or the panel may have changed with that drag: the picture is of what it left.
        let input = Input { prefs: *self.prefs.class(caps.channels), ..g.input };
        if input != g.input {
            let first = g.first;
            g = Geometry::new(Input { first, ..input });
            g.input.first = g.first;
        }
        let (texture, uv, white) = self.fonts(ui.ctx());
        let time = ui.input(|i| i.time);
        let mut px = Px { painter: ui.painter_at(rect), origin, unit, mesh: Mesh::with_texture(texture), uv, white };
        px.painter.rect_filled(rect, 0.0, PANEL_FACE);
        self.paint_look(&mut px, &g, time);
        px.finish();
        self.geo = Some(g);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(if self.playing.is_some() || self.vu.iter().any(|&v| v > 0.02) { 30 } else { 400 }));
    }

    fn paint_look(&mut self, px: &mut Px, g: &Geometry, time: f64) {
        let (w, h) = (g.width(), g.height());
        px.fill(R::new(0, 0, w, h), PANEL_FACE);
        self.paint_deck(px, g);
        self.paint_scopes_look(px, g);
        if g.status.h > 0 {
            self.paint_status_look(px, g);
        }
        if g.chstrip.h > 0 {
            self.paint_chstrip(px, g);
        }
        self.paint_headers(px, g);
        self.paint_rows(px, g, time);
        if g.footer.h > 0 {
            self.paint_footer(px, g);
        }
        if g.panel.is_some() {
            self.paint_panel(px, g);
        }
        if let Some((btn, items)) = &self.menu {
            let anchor = g.deck_items.iter().find(|i| i.kind == Kind::Button(*btn)).map_or(R::new(4, 4, 0, 0), |i| i.r);
            let (r, cols, per) = geo::menu_layout(anchor, items.len(), w, h);
            px.raised(r, false, PANEL_FACE);
            for (i, item) in items.iter().enumerate() {
                let (col, row) = (i / per, i % per);
                if col < cols {
                    px.text(F::F6, r.x + 4 + col as i32 * 220, r.y + 3 + row as i32 * geo::ROW_PITCH, &item.label(), DEEP);
                }
            }
        }
    }

    // ---------- The deck ----------

    fn paint_deck(&self, px: &mut Px, g: &Geometry) {
        px.raised(g.deck, false, PANEL_FACE);
        let (dx, dy) = (g.deck.x, g.deck.y);
        for item in &g.deck_items {
            let r = R::new(item.r.x + dx, item.r.y + dy, item.r.w, item.r.h);
            match item.kind {
                Kind::Group(title) => {
                    px.engraved(F::F6, r.x, r.y, tr(title));
                    px.fill(R::new(r.x, r.y + 9, r.w, 1), RECESS);
                }
                Kind::Label(text) => px.text(F::F6, r.x, r.y + 1, tr(text), DEEP),
                Kind::Value(fld) => {
                    px.well(r, WELL);
                    let value = self.field_value(fld);
                    px.text(F::F8, r.x + r.w - 2 - text_w(F::F8, &value), r.y + 1, &value, DISPLAY_TEXT);
                }
                Kind::Left(_) => self.small_button(px, r, "<", false),
                Kind::Right(_) => self.small_button(px, r, ">", false),
                Kind::Button(btn) => {
                    let on = match btn {
                        Btn::Play => self.playing == Some(PlayKind::Song),
                        Btn::PlayPattern => self.playing == Some(PlayKind::Pattern),
                        Btn::Edit => self.editor.edit_mode,
                        Btn::Sampler => self.sampler,
                        _ => false,
                    };
                    let label = view::BUTTONS.iter().find(|b| b.0 == btn).map_or("", |b| b.1);
                    self.small_button(px, r, tr(label), on);
                }
                Kind::Name(name) => {
                    px.well(r, WELL);
                    let text = match (&self.naming, name) {
                        (Some((Naming::Song, t)), Name::Song) | (Some((Naming::Sample, t)), Name::Sample) => format!("{t}_"),
                        (_, Name::Song) => self.editor.module.title_text(),
                        (_, Name::Sample) => self.editor.module.slot_name(self.editor.sample),
                    };
                    let room = ((r.w - 4) / 6).max(1) as usize;
                    let count = text.chars().count();
                    let shown: String = text.chars().skip(count.saturating_sub(room)).collect();
                    px.text(F::F6, r.x + 2, r.y + 1, &shown, DISPLAY_TEXT);
                }
            }
        }
    }

    fn small_button(&self, px: &mut Px, r: R, label: &str, pressed: bool) {
        px.raised(r, pressed, if pressed { SEC_HI } else { BUTTON });
        let w = text_w(F::F6, label) - 1;
        let off = i32::from(pressed);
        px.text(F::F6, r.x + (r.w - w) / 2 + off, r.y + (r.h - 7) / 2 + off, label, DEEP);
    }

    // ---------- Scopes, status, the activity strip, headers ----------

    fn divider(&self, g: &Geometry, slot: usize) -> Color32 {
        if (g.first + slot).is_multiple_of(4) { DIVIDER_STRONG } else { DIVIDER }
    }

    fn paint_scopes_look(&self, px: &mut Px, g: &Geometry) {
        if g.scopes.h == 0 {
            return;
        }
        let band = g.scopes;
        if self.sampler && g.panel.is_none() {
            let area = self.wave_rect(g);
            self.paint_wave_look(px, area);
            return;
        }
        let e = &self.editor;
        for slot in 0..g.count {
            let ch = g.first + slot;
            let (x, cw) = g.column(slot);
            let glass = R::new(x + 1, band.y + 1, cw - 1, band.h - 2);
            px.fill(glass, GLASS);
            let mid = glass.y + glass.h / 2;
            px.fill(R::new(glass.x, mid, glass.w, 1), ZERO_LINE);
            // A sparse dotted graticule.
            for gx in (glass.x..glass.x + glass.w).step_by(8) {
                for gy in (glass.y..glass.y + glass.h).step_by(8) {
                    px.fill(R::new(gx, gy, 1, 1), GRID);
                }
            }
            let muted = e.muted.get(ch).copied().unwrap_or(false);
            let vu = self.vu.get(ch).copied().unwrap_or(0.0);
            if let Some(s) = e.module.slot(self.scope.get(ch).copied().unwrap_or(0)).filter(|s| !s.data.is_empty() && vu > 0.02) {
                let mut last = mid;
                for gx in 0..glass.w {
                    let v = s.data[gx as usize * s.data.len() / glass.w as usize];
                    let y = (mid - (i32::from(v) * (glass.h / 2 - 1) / 32768 * (vu * 100.0) as i32 / 100)).clamp(glass.y, glass.y + glass.h - 1);
                    let (top, bottom) = (y.min(last), y.max(last));
                    px.fill(R::new(glass.x + gx, top, 1, bottom - top + 1), if muted { TRACE_DIM } else { TRACE });
                    last = y;
                }
            }
            if g.count <= 8 && glass.h >= 24 && cw >= 60 {
                px.text(F::F6, glass.x + 2, glass.y + 2, &format!("{:02}", ch + 1), if muted { TRACE_DIM } else { mix(TRACE, GLASS, 0.3) });
            }
            px.fill(R::new(x, band.y, 1, band.h), self.divider(g, slot));
        }
    }

    fn paint_status_look(&self, px: &mut Px, g: &Geometry) {
        let s = g.status;
        px.raised(s, false, PANEL_FACE);
        let e = &self.editor;
        let mode = self.mode();
        let y = s.y + 1;
        let mode_well = R::new(s.x + 4, y, 40, STATUS_H_INNER);
        px.fill(mode_well, mode.face());
        px.frame(mode_well, BEV_SH, BEVEL_HI);
        let word = mode.word();
        px.text(F::F6, mode_well.x + (mode_well.w - text_w(F::F6, &word)) / 2 + 1, y + 2, &word, DISPLAY_TEXT);
        let (pos, len, pat, row) = (format!("{:03}", e.position), format!("{:03}", e.module.length), format!("{:02X}", e.pattern_number()), format!("{:02X}", e.row));
        let place = tf!("POS {pos}/{len}  PAT {pat}  ROW {row}");
        let place_well = R::new(mode_well.x + mode_well.w + 4, y, 174, STATUS_H_INNER);
        px.well(place_well, WELL);
        px.text(F::F6, place_well.x + 3, y + 2, &place, DISPLAY_TEXT);
        let range_well = R::new(place_well.x + place_well.w + 4, y, 88, STATUS_H_INNER);
        px.well(range_well, WELL);
        let (a, b, n) = (format!("{:02}", g.first + 1), format!("{:02}", g.first + g.count), format!("{:02}", g.channels()));
        px.text(F::F6, range_well.x + 3, y + 2, &tf!("CH {a}-{b} / {n}"), if g.hidden_any() { GOLD } else { DISPLAY_TEXT });
        for (r, b) in g.status_buttons(STATUS_LEFT) {
            let label = self.status_label(b, g);
            self.small_button(px, r, &label, b == StatusBtn::Panel && g.panel.is_some() || b == StatusBtn::Midi && self.midi.open);
        }
    }

    fn status_label(&self, b: StatusBtn, g: &Geometry) -> String {
        let channels = self.editor.module.channels();
        let class = self.prefs.class(channels);
        match b {
            StatusBtn::Look => tr("1990").to_string(),
            StatusBtn::Scale => match self.scale {
                ScaleMode::Fill => tr("FILL").to_string(),
                ScaleMode::X1 => "1X".into(),
                ScaleMode::X2 => "2X".into(),
                ScaleMode::X3 => "3X".into(),
            },
            StatusBtn::Density => if class.density.is_some() { g.density.short().to_string() } else { tr("AUTO").to_string() },
            StatusBtn::Bank => if class.bank > 0 { format!("B{}", class.bank) } else { tr("ALL").to_string() },
            StatusBtn::View => tr("PAT").to_string(),
            StatusBtn::Panel => tr("SMP").to_string(),
            StatusBtn::Midi => tr("MIDI").to_string(),
        }
    }

    fn paint_chstrip(&self, px: &mut Px, g: &Geometry) {
        let c = g.chstrip;
        px.fill(c, RECESS);
        let e = &self.editor;
        for right in [false, true] {
            let r = g.bank_arrow(right);
            let possible = g.bank_first(if right { 1 } else { -1 }, false) != g.first;
            px.raised(r, false, if possible { BUTTON } else { PANEL_FACE });
            px.text(F::F6, r.x + 3, r.y + 2, if right { ">" } else { "<" }, if possible { DEEP } else { RECESS });
        }
        for ch in 0..g.channels() {
            let cell = g.chstrip_cell(ch);
            let shown = g.visible().contains(&ch);
            px.fill(R::new(cell.x, cell.y + 1, cell.w - 1, cell.h - 2), if shown { BUTTON } else { BEV_SH });
            let muted = e.muted.get(ch).copied().unwrap_or(false);
            let ink = if muted { AMBER } else if shown { DEEP } else { SEC_HI };
            if cell.w >= 13 {
                px.text(F::F6, cell.x + (cell.w - 12) / 2, cell.y + 2, &format!("{:02}", ch + 1), ink);
            }
            let vu = self.vu.get(ch).copied().unwrap_or(0.0);
            let lit = ((cell.w - 3) as f32 * vu.clamp(0.0, 1.0)).round() as i32;
            if lit > 0 {
                px.fill(R::new(cell.x + 1, cell.y + cell.h - 4, lit, 2), if muted { AMBER } else { led_colour(vu) });
            }
            if ch == e.channel {
                px.fill(R::new(cell.x, cell.y + cell.h - 2, cell.w - 1, 1), GOLD);
            }
        }
    }

    fn paint_headers(&self, px: &mut Px, g: &Geometry) {
        let hd = g.headers;
        px.fill(R::new(hd.x, hd.y, g.right, hd.h), RECESS);
        let e = &self.editor;
        for slot in 0..g.count {
            let ch = g.first + slot;
            let (x, cw) = g.column(slot);
            let here = ch == e.channel;
            let muted = e.muted.get(ch).copied().unwrap_or(false);
            let number = R::new(x + 2, hd.y + 1, 18, hd.h - 2);
            px.fill(number, if here { GOLD } else { WELL });
            px.text(F::F8, number.x + 1, number.y + 1, &format!("{:02}", ch + 1), if here { CURSOR_INK } else { DISPLAY_TEXT });
            let m = g.header_mute(slot);
            px.raised(m, muted, if muted { AMBER } else { BUTTON });
            px.text(F::F6, m.x + 2 + i32::from(muted), m.y + 1 + i32::from(muted), "M", DEEP);
            let meter = g.header_meter(slot);
            if meter.w >= 6 {
                px.fill(meter, WELL);
                let total = (meter.w / 3).max(1);
                let vu = self.vu.get(ch).copied().unwrap_or(0.0);
                let lit = meter_segments(vu, total);
                for i in 0..total {
                    let seg = R::new(meter.x + i * 3, meter.y + 1, 2, meter.h - 2);
                    let colour = if i < lit { if muted { TRACE_DIM } else { led_colour(i as f32 / total as f32) } } else { mix(WELL, DISPLAY_TEXT, 0.12) };
                    px.fill(seg, colour);
                }
            }
            px.fill(R::new(x, hd.y, 1, hd.h), self.divider(g, slot));
            let _ = cw;
        }
    }

    // ---------- The pattern ----------

    fn ink_for(&self, strip: bool, muted: bool, dim: bool, bg: Color32) -> StepInk {
        let base = if strip {
            StepInk { note: Color32::from_rgb(0xF4, 0xF8, 0xFF), sample: Color32::from_rgb(0x8F, 0xE0, 0xFF), volume: Color32::from_rgb(0xA8, 0xF0, 0xB0), effect: Color32::from_rgb(0xFF, 0xD0, 0x68), param: Color32::from_rgb(0xD0, 0xAC, 0xFF), empty: Color32::from_rgb(0x8A, 0xA2, 0xC4) }
        } else {
            StepInk { note: NOTE_INK, sample: SAMPLE_INK, volume: Color32::from_rgb(0x2A, 0x5E, 0x3A), effect: EFFECT_INK, param: PARAM_INK, empty: EMPTY_INK }
        };
        let soften = if muted { 0.5 } else if dim { 0.45 } else { 0.0 };
        if soften == 0.0 {
            return base;
        }
        let m = |c: Color32| mix(c, bg, soften);
        StepInk { note: m(base.note), sample: m(base.sample), volume: m(base.volume), effect: m(base.effect), param: m(base.param), empty: m(base.empty) }
    }

    /// One step's text at a row, each field at its own x.
    #[allow(clippy::too_many_arguments)]
    fn paint_step_look(&self, px: &mut Px, g: &Geometry, slot: usize, y: i32, font: F, s: &crate::tracker::doc::Step, ink: &StepInk, cursor: Option<Field>) {
        let m = &self.editor.module;
        let dots = |n: usize| "\u{B7}".repeat(n);
        let put = |px: &mut Px, field: Field, text: &str, colour: Color32| {
            let colour = if cursor.is_some_and(|c| c == field) { CURSOR_INK } else { colour };
            px.text(font, g.field_x(slot, field), y, text, colour);
        };
        match s.note {
            0 => put(px, Field::Note, &dots(3), ink.empty),
            n => put(px, Field::Note, &m.note_name(n), ink.note),
        }
        if s.sample == 0 {
            put(px, Field::SampleHigh, &dots(2), ink.empty);
        } else {
            put(px, Field::SampleHigh, &format!("{:02X}", s.sample), ink.sample);
        }
        if g.caps.volume_column {
            if s.volume == 0 {
                put(px, Field::VolumeHigh, &dots(2), ink.empty);
            } else {
                put(px, Field::VolumeHigh, &format!("{:02X}", s.volume), ink.volume);
            }
        }
        if s.effect == 0 && s.param == 0 {
            put(px, Field::Effect, &dots(3), ink.empty);
        } else {
            put(px, Field::Effect, &char::from_digit(u32::from(s.effect), 36).unwrap_or('?').to_ascii_uppercase().to_string(), ink.effect);
            put(px, Field::ParamHigh, &format!("{:02X}", s.param), ink.param);
        }
    }

    fn paint_rows(&self, px: &mut Px, g: &Geometry, time: f64) {
        let e = &self.editor;
        let band = R::new(g.strip.x, g.edit.y, g.strip.w, g.edit.h);
        px.fill(band, ROW_PLAIN);
        let block = e.anchor.map(|_| e.block());
        let font = if g.density == Density::Condensed { F::F6 } else { F::F8 };
        let gutter_x = OUTER_HALF + (g.gutter - 2 * font.w()) / 2;
        let in_block = |position: usize, row: usize, ch: usize| {
            block.is_some_and(|(r0, c0, rows, chans)| position == e.position && (r0..r0 + rows).contains(&row) && (c0..c0 + chans).contains(&ch))
        };
        for offset in -g.rows_each..=g.rows_each {
            if offset == 0 {
                continue;
            }
            let r = g.row_rect(offset);
            let Some((position, row)) = self.row_at(offset) else {
                px.fill(r, ROW_OUTSIDE);
                continue;
            };
            let pattern = e.module.pattern_at(position);
            let dim = position != e.position;
            let measure = row % 16 == 0;
            let bg = if measure { ROW_MEASURE } else if row % 4 == 0 { ROW_BEAT } else { ROW_PLAIN };
            let bg = if dim { mix(bg, ROW_OUTSIDE, 0.35) } else { bg };
            px.fill(r, bg);
            if measure {
                px.fill(R::new(r.x, r.y, r.w, 1), mix(bg, ROWNUM_INK, 0.35));
            }
            let ink = if row % 4 == 0 { NOTE_INK } else { ROWNUM_INK };
            px.text(font, gutter_x, r.y + 1, &format!("{row:02X}"), if dim { mix(ink, bg, 0.45) } else { ink });
            for slot in 0..g.count {
                let ch = g.first + slot;
                if in_block(position, row, ch) {
                    let (bx, bw) = g.step_extent(slot);
                    px.fill(R::new(bx - 1, r.y, bw + 2, r.h), BLOCK_TINT);
                }
                let step = e.module.step(pattern, row, ch);
                let muted = e.muted.get(ch).copied().unwrap_or(false);
                let ink = self.ink_for(false, muted, dim, bg);
                self.paint_step_look(px, g, slot, r.y + 1, font, &step, &ink, None);
            }
        }
        for slot in 0..g.count {
            let x = g.edges[slot];
            px.fill(R::new(x, band.y, 1, band.h), self.divider(g, slot));
        }
        self.paint_edit_strip(px, g, time, &in_block);
    }

    /// The editing strip: a rim, a highlight, a pixel of padding, sixteen rows of glyphs, a pixel of padding, the dark
    /// bevel and a shadow; the row number in a recess of its own; the channel dividers carried through.
    fn paint_edit_strip(&self, px: &mut Px, g: &Geometry, time: f64, in_block: &dyn Fn(usize, usize, usize) -> bool) {
        let e = &self.editor;
        let s = g.strip;
        let mode = self.mode();
        let face = mode.face();
        let hi = mix(face, Color32::WHITE, 0.07);
        px.fill(R::new(s.x, s.y, s.w, 1), mix(face, Color32::WHITE, 0.55));
        px.fill(R::new(s.x, s.y + 1, s.w, 1), mix(face, Color32::WHITE, 0.3));
        px.fill(R::new(s.x, s.y + 2, s.w, 9), hi);
        px.fill(R::new(s.x, s.y + 11, s.w, 8), face);
        px.fill(R::new(s.x, s.y + 19, s.w, 1), face);
        px.fill(R::new(s.x, s.y + 20, s.w, 1), mix(face, Color32::BLACK, 0.5));
        px.fill(R::new(s.x, s.y + 21, s.w, 1), DEEP);
        // The row number in its own window.
        let font = if g.density == Density::Condensed { F::F6T } else { F::F16 };
        let win = R::new(s.x + 1, s.y + 2, g.gutter - 2, 18);
        px.fill(win, WELL);
        px.frame(win, DEEP, mix(face, Color32::WHITE, 0.4));
        px.text(font, win.x + (win.w - 2 * font.w()) / 2, s.y + 3, &format!("{:02X}", e.row), DISPLAY_TEXT);
        // A block's selected fields, in violet.
        for slot in 0..g.count {
            if in_block(e.position, e.row, g.first + slot) {
                let (bx, bw) = g.step_extent(slot);
                px.fill(R::new(bx - 1, s.y + 2, bw + 2, 18), BLOCK_STRIP);
            }
        }
        // The channel dividers go through it.
        for slot in 0..g.count {
            px.fill(R::new(g.edges[slot], s.y, 1, s.h), mix(face, Color32::BLACK, if (g.first + slot).is_multiple_of(4) { 0.65 } else { 0.4 }));
        }
        // The cursor: yellow with dark ink, a bright top and a dark lower edge; only its outline blinks.
        let cursor = g.slot_of(e.channel).map(|slot| (slot, e.field));
        if let Some((slot, field)) = cursor {
            let (cx, cw) = (g.field_x(slot, field), g.field_w(field));
            let c = R::new(cx, s.y + 2, cw, 18);
            px.fill(c, GOLD);
            px.fill(R::new(c.x, c.y, c.w, 1), Color32::from_rgb(0xFF, 0xF0, 0xB0));
            px.fill(R::new(c.x, c.y + c.h - 1, c.w, 1), Color32::from_rgb(0xB0, 0x80, 0x18));
            let on = (time * 2.0) as i64 % 2 == 0;
            let outline = R::new(c.x - 1, c.y - 1, c.w + 2, c.h + 2);
            px.frame(outline, if on { Color32::WHITE } else { CURSOR_INK }, if on { Color32::WHITE } else { CURSOR_INK });
        }
        // The step's fields, at the same x as the ordinary rows.
        let pattern = e.module.pattern_at(e.position);
        for slot in 0..g.count {
            let ch = g.first + slot;
            let step = e.module.step(pattern, e.row, ch);
            let muted = e.muted.get(ch).copied().unwrap_or(false);
            let ink = self.ink_for(true, muted, false, face);
            let field = cursor.filter(|c| c.0 == slot).map(|c| c.1);
            self.paint_step_look_strip(px, g, slot, s.y + 3, font, &step, &ink, field);
        }
        // The mode's rim at the ends, and the arrows of a hidden channel at the strip's edges.
        let rim = mix(face, Color32::WHITE, 0.55);
        px.fill(R::new(s.x, s.y, 2, s.h), rim);
        px.fill(R::new(s.x + s.w - 2, s.y, 2, s.h), rim);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_step_look_strip(&self, px: &mut Px, g: &Geometry, slot: usize, y: i32, font: F, s: &crate::tracker::doc::Step, ink: &StepInk, cursor: Option<Field>) {
        self.paint_step_look(px, g, slot, y, font, s, ink, cursor);
    }

    fn paint_footer(&self, px: &mut Px, g: &Geometry) {
        let f = g.footer;
        px.fill(f, PANEL_FACE);
        let e = &self.editor;
        let text = if e.anchor.is_some() {
            let (r0, c0, rows, chans) = e.block();
            let (a, b, ra, rb, n) = (format!("{:02}", c0 + 1), format!("{:02}", c0 + chans), format!("{r0:02X}"), format!("{:02X}", r0 + rows - 1), rows);
            tf!("CH {a}-{b} \u{B7} ROW {ra}-{rb} HEX \u{B7} {n} ROWS")
        } else if !self.said.is_empty() {
            self.said.clone()
        } else {
            self.status_words()
        };
        let room = ((f.w - 8) / 6).max(1) as usize;
        let shown: String = text.chars().take(room).collect();
        px.text(F::F6, f.x + 4, f.y + 2, &shown, DEEP);
    }

    // ---------- The sample panel ----------

    pub(super) fn plist_first(&self, list: R) -> usize {
        let rows = (list.h / geo::ROW_PITCH).max(1) as usize;
        (self.editor.sample + 1).saturating_sub(rows).max(1).min(self.editor.sample.max(1))
    }

    fn paint_panel(&self, px: &mut Px, g: &Geometry) {
        let (Some(p), Some(parts)) = (g.panel, g.panel_parts()) else { return };
        px.fill(p, PANEL_FACE);
        // The splitter: a grip of three lines.
        let sp = g.splitter.expect("with a panel");
        px.fill(R::new(sp.x, sp.y, sp.w, sp.h), RECESS);
        px.fill(R::new(sp.x + 1, sp.y + sp.h / 2 - 6, 1, 12), BEVEL_HI);
        px.fill(R::new(sp.x + 2, sp.y + sp.h / 2 - 6, 1, 12), BEV_SH);
        let e = &self.editor;
        let head = parts.head;
        px.engraved(F::F6, head.x + 3, head.y + 2, tr("SAMPLES"));
        let count = format!("{:02}/{:02}", e.sample, e.module.slot_count());
        px.text(F::F6, head.x + head.w - 3 - text_w(F::F6, &count), head.y + 2, &count, DEEP);
        self.small_button(px, self.head_save_all_rect(head), &ins_menu::save_all_label(), false);
        let list = parts.list;
        px.fill(list, WELL);
        let first = self.plist_first(list);
        let rows = list.h / geo::ROW_PITCH;
        for i in 0..rows {
            let n = first + i as usize;
            if n > e.module.slot_count() {
                break;
            }
            let y = list.y + i * geo::ROW_PITCH;
            let here = n == e.sample;
            if here {
                px.fill(R::new(list.x, y, list.w, geo::ROW_PITCH), AMBER);
            }
            let (len, vol) = e.module.slot(n).map_or((0, 0), |s| (s.data.len(), s.volume));
            let ink = if here { CURSOR_INK } else if len == 0 { mix(DISPLAY_TEXT, WELL, 0.6) } else { DISPLAY_TEXT };
            px.text(F::F8, list.x + 2, y + 1, &format!("{n:02X}"), ink);
            let name = match &self.naming {
                // A name being typed in this row shows its end, with the cursor.
                Some((Naming::Sample, t)) if here => format!("{t}_"),
                _ => e.module.slot_name(n),
            };
            let skip = if here && self.naming.is_some() { name.chars().count().saturating_sub(((list.w - 2 - 16 - 6 - 16 - 4) / 6).max(1) as usize) } else { 0 };
            let name: String = name.chars().skip(skip).collect();
            let room8 = ((list.w - 2 - 16 - 6 - 16 - 4) / 8).max(0) as usize;
            let (font, room) = if name.chars().count() <= room8 { (F::F8, room8) } else { (F::F6, ((list.w - 2 - 16 - 6 - 16 - 4) / 6).max(0) as usize) };
            let shown: String = name.chars().take(room).collect();
            px.text(font, list.x + 2 + 16 + 6, y + 1, &shown, ink);
            if len > 0 {
                px.text(F::F6, list.x + list.w - 2 - 12, y + 1, &format!("{vol:02X}"), ink);
            }
        }
        // The chosen sample's figures and its wave.
        let info = parts.info;
        let line = match e.module.slot(e.sample) {
            Some(s) if !s.data.is_empty() => {
                let (n, len, vol) = (format!("{:02X}", e.sample), s.data.len(), format!("{:02X}", s.volume));
                tf!("SMP {n}  LEN {len}  VOL {vol}")
            }
            _ => tr("NO SAMPLE").to_string(),
        };
        let shown: String = line.chars().take(((info.w - 6) / 6).max(1) as usize).collect();
        px.text(F::F6, info.x + 3, info.y + 1, &shown, DEEP);
        self.paint_wave_look(px, parts.wave);
    }

    /// The Save all button in the panel's header, between its title and the count.
    pub(super) fn head_save_all_rect(&self, head: R) -> R {
        let label = ins_menu::save_all_label();
        let x = head.x + 3 + text_w(F::F6, tr("SAMPLES")) + 6;
        R::new(x, head.y, text_w(F::F6, &label) + 8, head.h)
    }

    fn paint_wave_look(&self, px: &mut Px, area: R) {
        px.fill(area, GLASS);
        px.frame(area, DEEP, BEVEL_HI);
        let e = &self.editor;
        let mid = area.y + area.h / 2;
        px.fill(R::new(area.x + 1, mid, area.w - 2, 1), ZERO_LINE);
        if let Some(s) = e.module.slot(e.sample).filter(|s| !s.data.is_empty()) {
            let inner = R::new(area.x + 1, area.y + 1, area.w - 2, area.h - 2);
            for x in 0..inner.w {
                let from = x as usize * s.data.len() / inner.w as usize;
                let to = (((x + 1) as usize * s.data.len() / inner.w as usize).max(from + 1)).min(s.data.len());
                let (lo, hi) = s.data[from..to].iter().fold((i16::MAX, i16::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                let scale = |v: i16| i32::from(v) * (inner.h / 2 - 1) / 32768;
                let (top, bottom) = (mid - scale(hi), mid - scale(lo));
                if s.loops(e.module.target.is_amiga()) && from >= s.loop_start && from < s.loop_start + s.loop_len {
                    px.fill(R::new(inner.x + x, inner.y, 1, inner.h), LOOP_BAND);
                }
                px.fill(R::new(inner.x + x, top, 1, (bottom - top).max(1)), TRACE);
            }
        } else {
            px.text(F::F6, area.x + 4, area.y + 4, tr("NO SAMPLE"), TRACE_DIM);
        }
    }

    /// Where the sample's wave is: in the panel, or across the displays when the panel is shut.
    fn wave_rect(&self, g: &Geometry) -> R {
        g.panel_parts().map_or_else(|| R::new(g.scopes.x + 4, g.scopes.y + 1, (g.right - 8).max(8), (g.scopes.h - 2).max(8)), |p| p.wave)
    }

    fn frame_in(&self, area: R, x: i32) -> usize {
        let len = self.editor.module.slot(self.editor.sample).map_or(0, |s| s.data.len());
        (((x - area.x).max(0) as usize) * len / area.w.max(1) as usize).min(len)
    }

    // ---------- The mouse ----------

    fn click_modern(&mut self, g: &Geometry, x: i32, y: i32, shift: bool) {
        // A menu in front takes the click.
        if let Some((btn, items)) = self.menu.take() {
            let anchor = g.deck_items.iter().find(|i| i.kind == Kind::Button(btn)).map_or(R::new(4, 4, 0, 0), |i| i.r);
            let (r, cols, per) = geo::menu_layout(anchor, items.len(), g.width(), g.height());
            if r.has(x, y) {
                let (col, row) = (((x - r.x - 2) / 220).clamp(0, cols as i32 - 1) as usize, ((y - r.y - 2) / geo::ROW_PITCH).max(0) as usize);
                if row < per && col * per + row < items.len() {
                    self.menu_act(items[col * per + row]);
                }
            }
            return;
        }
        if self.naming.is_some() {
            self.naming = None;
        }
        let by = if shift { 10 } else { 1 };
        for item in g.deck_items.clone() {
            let r = R::new(item.r.x + g.deck.x, item.r.y + g.deck.y, item.r.w, item.r.h);
            if !r.has(x, y) {
                continue;
            }
            match item.kind {
                Kind::Left(f) => self.field_step(f, -by),
                Kind::Right(f) => self.field_step(f, by),
                Kind::Button(b) => self.button(b),
                Kind::Name(Name::Song) => self.naming = Some((Naming::Song, self.editor.module.title_text())),
                Kind::Name(Name::Sample) => self.naming = Some((Naming::Sample, self.editor.module.slot_name(self.editor.sample))),
                _ => {}
            }
            return;
        }
        if g.status.has(x, y) {
            for (r, b) in g.status_buttons(STATUS_LEFT) {
                if r.has(x, y) {
                    self.status_button(b, g);
                    return;
                }
            }
            return;
        }
        if g.chstrip.h > 0 && g.chstrip.has(x, y) {
            for right in [false, true] {
                if g.bank_arrow(right).has(x, y) {
                    let first = g.bank_first(if right { 1 } else { -1 }, shift);
                    self.first = first;
                    return;
                }
            }
            if let Some(ch) = (0..g.channels()).find(|&c| g.chstrip_cell(c).has(x, y)) {
                let mut reveal = g.clone();
                reveal.follow(ch);
                self.first = reveal.first;
            }
            return;
        }
        if g.headers.has(x, y) {
            for slot in 0..g.count {
                let ch = g.first + slot;
                if g.header_mute(slot).has(x, y) {
                    if let Some(m) = self.editor.muted.get_mut(ch) {
                        *m = !*m;
                    }
                    return;
                }
                let (cx, cw) = g.column(slot);
                if x >= cx && x < cx + cw {
                    self.editor.channel = ch;
                    return;
                }
            }
            return;
        }
        if let Some(parts) = g.panel_parts()
            && self.head_save_all_rect(parts.head).has(x, y)
        {
            self.acts.push(Act::Sound(SoundCmd::TrackerAllToLibrary));
            return;
        }
        if let Some(parts) = g.panel_parts()
            && parts.list.has(x, y)
        {
            let n = self.plist_first(parts.list) + ((y - parts.list.y) / geo::ROW_PITCH) as usize;
            if n <= self.editor.module.slot_count() {
                self.editor.select_sample(n as i32 - self.editor.sample as i32);
            }
            return;
        }
        if g.drawer && let Some(tab) = g.drawer_tab() && tab.has(x, y) {
            self.toggle_panel();
            return;
        }
        if let Some(hit) = g.hit(x, y) {
            self.editor.move_rows(hit.offset);
            self.editor.channel = hit.channel;
            self.editor.field = hit.field;
            self.editor.unmark();
        }
    }

    fn status_button(&mut self, b: StatusBtn, g: &Geometry) {
        let channels = self.editor.module.channels();
        match b {
            StatusBtn::Look => self.prefs.modern = false,
            StatusBtn::Scale => {
                let all = ScaleMode::ALL;
                let at = all.iter().position(|&m| m == self.scale).unwrap_or(0);
                self.scale = all[(at + 1) % all.len()];
            }
            StatusBtn::Density => {
                let class = self.prefs.class_mut(channels);
                class.density = match class.density {
                    None => Some(Density::Studio),
                    Some(Density::Studio) => Some(Density::Standard),
                    Some(Density::Standard) => Some(Density::Compact),
                    Some(Density::Compact) => Some(Density::Condensed),
                    Some(Density::Condensed) => None,
                };
            }
            StatusBtn::Bank => {
                let sizes: Vec<usize> = std::iter::once(0).chain([8usize, 4].into_iter().filter(|&s| s < channels)).collect();
                let class = self.prefs.class_mut(channels);
                let at = sizes.iter().position(|&s| s == class.bank).unwrap_or(0);
                class.bank = sizes[(at + 1) % sizes.len()];
            }
            StatusBtn::View => self.pattern_only = !self.pattern_only,
            StatusBtn::Midi => self.midi.open = !self.midi.open,
            StatusBtn::Panel => {
                let open = g.panel.is_some();
                let class = self.prefs.class_mut(channels);
                class.panel_open = !open;
                class.panel_user = true;
            }
        }
        self.remember();
    }

    /// Back to the new look from the 1990 one.
    pub(super) fn use_modern(&mut self) {
        self.prefs.modern = true;
        self.remember();
    }
}

/// Half of what the outside edges take.
const OUTER_HALF: i32 = geo::OUTER / 2;
/// A well in the status band is this tall.
const STATUS_H_INNER: i32 = geo::STATUS_H - 2;

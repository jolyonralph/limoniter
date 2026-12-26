//! What a chip song looks like in a tab: the same ProTracker-look as the module tracker (`tracker_screen`), with the
//! chip's tracks, and an instrument editor that draws each of the instrument's tables as bars to draw on. Laid out in
//! screen pixels (the window scales them up whole) with Limoniter's own pixel font. The song and what editing does to
//! it are `chiptrack`; the keys, playing and saving are `chip_host`.

use super::tracker_screen::{CURSOR, CURSOR_EDIT, PAPER, DARK, EDIT_ROW, FAINT, INK, INSET, PANEL, PATTERN, PLAIN_ROW, SHADED, WAVE, build_atlas};
use super::tracker_screen::Canvas;
use super::*;
use crate::chiptrack::edit::{CField, ChipEditor, TRACK_CHARS};
use crate::chiptrack::{ChipSong, Family, TableKind};
use crate::i18n::{tf, tr};
use crate::tracker::view::{CHAR_W, R, ROW_H, SIDE_MAX, SIDE_MIN, ScaleMode, scale_for};
use egui::{Color32, Mesh, Pos2, Rect, Sense, pos2};
use std::collections::HashMap;

pub const TOP_H: i32 = 98;
pub const STRIP_H: i32 = 14;
pub const NUM_W: i32 = 22;
/// A track's width: its twelve characters and a gap.
pub const TRACK_W: i32 = TRACK_CHARS * CHAR_W;
/// A table step's width on the screen, and where the bars start.
pub const STEP_W: i32 = 4;
pub const BARS_X: i32 = 66;

/// What the tab asks of the window around it.
#[derive(Clone, Debug, PartialEq)]
pub enum ChipAct {
    PlaySong,
    PlayPattern,
    PlayRow,
    Stop,
    Audition(usize, u8, u8),
    Save,
    Wav,
    Vgm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fld {
    Pos,
    Pattern,
    Length,
    Speed,
    Octave,
    Step,
    Instrument,
}

const FIELDS: [(Fld, &str); 7] = [(Fld::Pos, "POS"), (Fld::Pattern, "PATTERN"), (Fld::Length, "LENGTH"), (Fld::Speed, "SPEED"), (Fld::Octave, "OCT"), (Fld::Step, "STEP"), (Fld::Instrument, "INSTR")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Play,
    PlayPattern,
    Stop,
    Edit,
    Instruments,
    Wav,
    Vgm,
    Save,
    Midi,
}

const BUTTONS: [(Btn, &str); 9] = [(Btn::Play, "PLAY"), (Btn::PlayPattern, "PATTERN"), (Btn::Stop, "STOP"), (Btn::Edit, "EDIT"), (Btn::Instruments, "INSTR."), (Btn::Wav, "AUDIO"), (Btn::Vgm, "VGM"), (Btn::Save, "SAVE"), (Btn::Midi, "MIDI")];

/// A field's label, value box and arrows.
pub fn field_rects(i: usize) -> (R, R, R, R) {
    let x = 4 + i as i32 * 52;
    (R::new(x, 16, 50, 8), R::new(x + 10, 24, 28, 11), R::new(x, 24, 9, 11), R::new(x + 39, 24, 9, 11))
}

pub fn button_rect(i: usize) -> R {
    R::new(4 + i as i32 * 45, 40, 44, 12)
}

pub const TITLE_BOX: R = R::new(4, 2, 150, 11);
pub const INSTRUMENT_NAME: R = R::new(4, 56, 130, 11);
pub const SCALE_BUTTON: R = R::new(300, 56, 32, 11);

pub fn scope_area(width: i32) -> R {
    R::new(4, 70, width - 8, TOP_H - 72)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    Song,
    Instrument,
}

/// Where the screen's parts are for a window of this size.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub first: usize,
    pub visible: usize,
    pub rows: i32,
    /// The side panel's left edge (the instrument list and its tables) when every track shows with room to spare.
    pub side_x: Option<i32>,
}

impl Layout {
    pub fn new(width: i32, height: i32, tracks: usize, first: usize) -> Layout {
        let visible = (((width - NUM_W) / TRACK_W).max(1) as usize).min(tracks);
        let rows = (((height - TOP_H - STRIP_H) / ROW_H).max(1)) | 1;
        let leftover = width - (NUM_W + visible as i32 * TRACK_W);
        let side_x = (visible == tracks && leftover >= SIDE_MIN).then_some(width - leftover.min(SIDE_MAX));
        Layout { width, height, first: first.min(tracks - visible), visible, rows, side_x }
    }

    /// The side panel, from the top of the pattern down.
    pub fn side(&self) -> Option<R> {
        self.side_x.map(|x| R::new(x, TOP_H, self.width - x, self.height - TOP_H))
    }

    /// The instrument list in the side panel, and how many rows it has.
    pub fn instrument_list(&self) -> Option<(R, usize)> {
        let side = self.side()?;
        let rows = (((side.h - 14) / 2) / ROW_H).clamp(3, 16) as usize;
        Some((R::new(side.x + 2, side.y + 11, side.w - 4, rows as i32 * ROW_H), rows))
    }

    pub fn follow(&mut self, track: usize) {
        if track < self.first {
            self.first = track;
        } else if track >= self.first + self.visible {
            self.first = track + 1 - self.visible;
        }
    }

    pub fn pattern_y(&self) -> i32 {
        TOP_H + STRIP_H
    }

    pub fn row_y(&self, offset: i32) -> i32 {
        self.pattern_y() + (self.rows / 2 + offset) * ROW_H
    }

    pub fn track_x(&self, track: usize) -> i32 {
        NUM_W + (track - self.first) as i32 * TRACK_W
    }

    pub fn field_x(&self, track: usize, field: CField) -> i32 {
        self.track_x(track) + 3 + field.chars().0 * CHAR_W
    }

    /// The row offset, track and field a point in the pattern is on.
    pub fn hit(&self, x: i32, y: i32) -> Option<(i32, usize, CField)> {
        if y < self.pattern_y() || x < NUM_W {
            return None;
        }
        let offset = (y - self.pattern_y()) / ROW_H - self.rows / 2;
        if offset.abs() > self.rows / 2 {
            return None;
        }
        let track = self.first + ((x - NUM_W) / TRACK_W) as usize;
        if track >= self.first + self.visible {
            return None;
        }
        let at = (x - self.track_x(track) - 3) / CHAR_W;
        let field = CField::ALL.iter().rev().find(|f| at >= f.chars().0).copied().unwrap_or(CField::Note);
        Some((offset, track, field))
    }

    pub fn mute_rect(&self, track: usize) -> R {
        R::new(self.track_x(track), TOP_H + 1, 12, STRIP_H - 2)
    }
}

/// The tables the instrument editor shows for a chip, each in a band of the area under the panel.
pub fn tables_shown(family: Family) -> Vec<TableKind> {
    TableKind::ALL.iter().copied().filter(|k| k.used_by(family)).collect()
}

/// A table's band: its label's top, and its height.
pub fn band(family: Family, index: usize, height: i32) -> R {
    let n = tables_shown(family).len() as i32;
    let avail = height - TOP_H - 16;
    let h = (avail / n).clamp(12, 40);
    R::new(2, TOP_H + 2 + index as i32 * h, 0, h - 2)
}

/// The envelope row's parts: ON, SHAPE and its arrows, RAW/NOTES, VALUE and its arrows.
pub fn envelope_rects(height: i32) -> [R; 7] {
    let y = height - 13;
    [R::new(4, y, 54, 11), R::new(100, y, 9, 11), R::new(110, y, 18, 11), R::new(129, y, 9, 11), R::new(144, y, 44, 11), R::new(232, y, 9, 11), R::new(284, y, 9, 11)]
}

pub struct ChipTab {
    pub editor: ChipEditor,
    pub scale: ScaleMode,
    pub first: usize,
    pub instruments_view: bool,
    pub naming: Option<(Naming, String)>,
    pub playing: Option<super::tracker_screen::PlayKind>,
    pub played_revision: u64,
    pub play_start: usize,
    pub said: String,
    pub vu: Vec<f32>,
    pub scope: Vec<f32>,
    /// The meters and scope are left as they are (for pictures).
    pub hold: bool,
    pub acts: Vec<ChipAct>,
    /// Whether a drag in the instrument editor is drawing.
    drawing: Option<TableKind>,
    atlas: Option<(egui::TextureHandle, HashMap<char, Rect>)>,
    pub layout: Option<Layout>,
    /// The MIDI keyboards, while the tab's in front.
    pub midi: super::tracker_midi::Midi,
    /// Counts the changes to what the instruments sound like: how many, the song's revision when they were last looked
    /// at, and what they were.
    pub sounds: (u64, Option<u64>, Option<(crate::chiptrack::Machine, u8, Vec<crate::chiptrack::Instrument>)>),
}

impl ChipTab {
    pub fn new(editor: ChipEditor) -> ChipTab {
        let tracks = editor.song.tracks();
        ChipTab { editor, scale: ScaleMode::Fill, first: 0, instruments_view: false, naming: None, playing: None, played_revision: 0, play_start: 0, said: String::new(), vu: vec![0.0; tracks], scope: Vec::new(), hold: false, acts: Vec::new(), drawing: None, atlas: None, layout: None, midi: Default::default(), sounds: (0, None, None) }
    }

    pub fn status_words(&self) -> String {
        let e = &self.editor;
        let machine = e.song.machine.label();
        let at = tf!("{machine} \u{B7} position {} of {} \u{B7} pattern {:02X} \u{B7} row {:02X}", e.position, e.song.order.len(), e.pattern_number(), e.row);
        match self.midi.words() {
            // What's wrong with the keyboard is said beside anything else.
            Some((words, true)) if !self.said.is_empty() => format!("{at} \u{B7} {} \u{B7} {words}", self.said),
            _ if !self.said.is_empty() => format!("{at} \u{B7} {}", self.said),
            Some((words, _)) => format!("{at} \u{B7} {words}"),
            None => at,
        }
    }

    /// Meters fall away and rise with the levels the player gives.
    pub fn tick_meters(&mut self, levels: Option<&[f32]>) {
        for (i, v) in self.vu.iter_mut().enumerate() {
            *v = match levels.and_then(|l| l.get(i)) {
                Some(&l) => l.max(*v * 0.85),
                None => *v * 0.85,
            };
        }
    }

    pub fn heard(&mut self, track: usize) {
        if let Some(v) = self.vu.get_mut(track) {
            *v = 1.0;
        }
    }

    fn atlas(&mut self, ctx: &egui::Context) -> (egui::TextureId, HashMap<char, Rect>) {
        if self.atlas.is_none() {
            self.atlas = Some(build_atlas(ctx));
        }
        let (t, uvs) = self.atlas.as_ref().expect("made above");
        (t.id(), uvs.clone())
    }

    /// Draws the tab in the space the window gives it.
    pub fn draw(&mut self, ui: &mut Ui, input_on: bool) {
        let rect = ui.available_rect_before_wrap();
        // An id of its own: one counted from what's drawn before it changes when a bar comes or goes above, and a click
        // begun before that (or a menu open) is lost.
        ui.allocate_rect(rect, Sense::hover());
        let response = ui.interact(rect, ui.scope_id().with("chip-tracker"), Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let scale = match self.scale {
            ScaleMode::Fill => crate::tracker::view::fill_scale(rect.width() * ppp, rect.height() * ppp, self.editor.song.tracks(), TRACK_W),
            fixed => scale_for(fixed, rect.width() * ppp, rect.height() * ppp),
        };
        let unit = scale as f32 / ppp;
        let origin = pos2((rect.min.x * ppp).round() / ppp, (rect.min.y * ppp).round() / ppp);
        let (w, h) = (((rect.width() / unit).floor()) as i32, ((rect.height() / unit).floor()) as i32);
        let mut layout = Layout::new(w, h, self.editor.song.tracks(), self.first);
        layout.follow(self.editor.track);
        self.first = layout.first;
        let to_screen = |p: Pos2| (((p.x - origin.x) / unit).floor() as i32, ((p.y - origin.y) / unit).floor() as i32);
        if input_on && let Some(p) = response.interact_pointer_pos().or(response.hover_pos()) {
            let (x, y) = to_screen(p);
            let shift = ui.input(|i| i.modifiers.shift);
            if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 1.0 && !self.instruments_view && y >= TOP_H {
                    self.editor.move_rows(if scroll > 0.0 { -1 } else { 1 });
                }
            }
            if self.instruments_view && y >= TOP_H {
                self.instrument_mouse(&response, x, y, h, shift);
            } else if response.clicked_by(egui::PointerButton::Primary) {
                self.click(&layout, x, y, shift);
            }
            if response.drag_stopped() {
                self.drawing = None;
                self.editor.end_stroke();
            }
        }
        let (texture, uvs) = self.atlas(ui.ctx());
        let mut c = Canvas { painter: ui.painter_at(rect), origin, unit, mesh: Mesh::with_texture(texture), uvs };
        self.paint(&mut c, &layout, rect);
        self.layout = Some(layout);
        if self.playing.is_some() || self.vu.iter().any(|&v| v > 0.02) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    // ---------- The mouse ----------

    fn band_step(&self, x: i32) -> Option<usize> {
        (x >= BARS_X).then_some(((x - BARS_X) / STEP_W) as usize).filter(|&s| s < crate::chiptrack::TABLE_LEN)
    }

    /// The table band a screen y is in.
    pub fn band_at(&self, y: i32, height: i32) -> Option<(TableKind, R)> {
        let family = self.editor.song.machine.family();
        tables_shown(family).into_iter().enumerate().map(|(i, k)| (k, band(family, i, height))).find(|(_, b)| y >= b.y && y < b.y + b.h)
    }

    /// The value a screen y means in a band for a kind of table.
    pub fn value_at(kind: TableKind, b: R, y: i32) -> i16 {
        let (lo, hi) = kind.range();
        let top = b.y + 1;
        let span = (b.h - 2).max(1);
        let frac = 1.0 - f64::from((y - top).clamp(0, span)) / f64::from(span);
        (f64::from(lo) + frac * f64::from(hi - lo)).round() as i16
    }

    fn instrument_mouse(&mut self, response: &egui::Response, x: i32, y: i32, height: i32, shift: bool) {
        let drag_start = response.drag_started_by(egui::PointerButton::Primary) || response.clicked_by(egui::PointerButton::Primary);
        if drag_start && let Some(k) = self.envelope_hit(x, y, height) {
            self.envelope_step(k, shift);
            return;
        }
        let (secondary, primary) = (response.clicked_by(egui::PointerButton::Secondary), response.is_pointer_button_down_on() && response.dragged_by(egui::PointerButton::Primary) || drag_start);
        if let Some((kind, b)) = self.band_at(y, height) {
            let step = self.band_step(x);
            if secondary && let Some(step) = step {
                let t = self.editor.current_instrument().map(|i| i.table(kind).clone()).unwrap_or_default();
                if shift {
                    self.editor.set_table_loop(kind, t.loop_start, step + 1);
                } else {
                    self.editor.set_table_loop(kind, step, if t.loop_end > step { t.loop_end } else { step + 1 });
                }
            } else if primary && let Some(step) = step {
                if self.drawing.is_none() {
                    self.drawing = Some(kind);
                    self.editor.begin_stroke();
                }
                if self.drawing == Some(kind) {
                    self.editor.table = kind;
                    self.editor.table_at = step;
                    self.editor.set_table_step(kind, step, Self::value_at(kind, b, y));
                }
            } else if drag_start && x < BARS_X {
                self.editor.table = kind;
            }
        }
    }

    fn envelope_hit(&self, x: i32, y: i32, height: i32) -> Option<usize> {
        if self.editor.song.machine.family() != Family::Ay {
            return None;
        }
        envelope_rects(height).iter().position(|r| r.has(x, y))
    }

    fn envelope_step(&mut self, part: usize, shift: bool) {
        let Some(mut e) = self.editor.current_instrument().map(|i| i.envelope) else { return };
        let big = if shift { 10 } else { 1 };
        match part {
            0 => e.on = !e.on,
            1 => e.shape = (e.shape + 15) & 15,
            3 => e.shape = (e.shape + 1) & 15,
            4 => e.raw = !e.raw,
            5 => e.value = e.value.saturating_sub(big),
            6 => e.value = e.value.saturating_add(big),
            _ => return,
        }
        self.editor.set_envelope(e);
    }

    fn click(&mut self, layout: &Layout, x: i32, y: i32, shift: bool) {
        if self.naming.is_some() {
            self.naming = None;
        }
        for (i, &(fld, _)) in FIELDS.iter().enumerate() {
            let (_, _, left, right) = field_rects(i);
            let by = if shift { 10 } else { 1 };
            if left.has(x, y) {
                self.field_step(fld, -by);
            } else if right.has(x, y) {
                self.field_step(fld, by);
            }
        }
        for (i, &(btn, _)) in BUTTONS.iter().enumerate() {
            if button_rect(i).has(x, y) {
                self.button(btn);
            }
        }
        if TITLE_BOX.has(x, y) {
            self.naming = Some((Naming::Song, self.editor.song.title.clone()));
        } else if INSTRUMENT_NAME.has(x, y) {
            let name = self.editor.current_instrument().map(|i| i.name.clone()).unwrap_or_default();
            self.naming = Some((Naming::Instrument, name));
        } else if SCALE_BUTTON.has(x, y) {
            let all = ScaleMode::ALL;
            let at = all.iter().position(|&m| m == self.scale).unwrap_or(0);
            self.scale = all[(at + 1) % all.len()];
        }
        if !self.instruments_view
            && let Some((list, rows)) = layout.instrument_list()
            && list.has(x, y)
        {
            let n = self.list_first(rows) + ((y - list.y) / ROW_H) as usize;
            if n <= self.editor.song.instruments.len() {
                self.editor.select_instrument(n as i32 - self.editor.instrument as i32);
            }
            return;
        }
        if (TOP_H..TOP_H + STRIP_H).contains(&y) {
            for t in layout.first..layout.first + layout.visible {
                if layout.mute_rect(t).has(x, y)
                    && let Some(m) = self.editor.muted.get_mut(t)
                {
                    *m = !*m;
                }
            }
            return;
        }
        if !self.instruments_view && let Some((offset, track, field)) = layout.hit(x, y) {
            self.editor.move_rows(offset);
            self.editor.track = track;
            self.editor.field = field;
        }
    }

    fn button(&mut self, btn: Btn) {
        match btn {
            Btn::Play => self.acts.push(ChipAct::PlaySong),
            Btn::PlayPattern => self.acts.push(ChipAct::PlayPattern),
            Btn::Stop => self.acts.push(ChipAct::Stop),
            Btn::Edit => self.editor.edit_mode = !self.editor.edit_mode,
            Btn::Instruments => self.instruments_view = !self.instruments_view,
            Btn::Wav => self.acts.push(ChipAct::Wav),
            Btn::Vgm => self.acts.push(ChipAct::Vgm),
            Btn::Save => self.acts.push(ChipAct::Save),
            Btn::Midi => self.midi.open = !self.midi.open,
        }
    }

    /// An arrow of a field pressed.
    pub fn field_step(&mut self, fld: Fld, by: i32) {
        let e = &mut self.editor;
        match fld {
            Fld::Pos => e.goto((e.position as i32 + by).clamp(0, e.song.order.len() as i32 - 1) as usize, 0, e.track, e.field),
            Fld::Pattern => e.step_pattern_number(by),
            Fld::Length => {
                for _ in 0..by.abs() {
                    if by > 0 {
                        e.insert_position();
                    } else {
                        e.delete_position();
                    }
                }
            }
            Fld::Speed => e.set_speed(i32::from(e.song.speed) + by),
            Fld::Octave => e.change_octave(by),
            Fld::Step => e.step = (e.step as i32 + by).clamp(0, 16) as usize,
            Fld::Instrument => e.select_instrument(by),
        }
    }

    fn field_value(&self, fld: Fld) -> String {
        let e = &self.editor;
        match fld {
            Fld::Pos => format!("{:03}", e.position),
            Fld::Pattern => format!("{:03}", e.pattern_number()),
            Fld::Length => format!("{:03}", e.song.order.len()),
            Fld::Speed => format!("{:02}", e.song.speed),
            Fld::Octave => format!("{}", e.octave),
            Fld::Step => format!("{}", e.step),
            Fld::Instrument => format!("{:02X}", e.instrument),
        }
    }

    // ---------- Drawing ----------

    fn paint(&mut self, c: &mut Canvas, layout: &Layout, rect: Rect) {
        let (w, h) = (layout.width, layout.height);
        c.painter.rect_filled(rect, 0.0, PANEL);
        c.bevel(R::new(0, 0, w, TOP_H), true, PANEL);
        let title = match &self.naming {
            Some((Naming::Song, t)) => format!("{t}_"),
            _ => self.editor.song.title.clone(),
        };
        c.inset(TITLE_BOX, &title);
        let chip = tf!("{} \u{B7} {} HZ", self.editor.song.machine.chip_name(), self.editor.song.hz);
        c.text(160, 4, &chip, INK);
        for (i, &(fld, label)) in FIELDS.iter().enumerate() {
            let (l, v, left, right) = field_rects(i);
            c.text(l.x + 1, l.y, tr(label), INK);
            c.inset(v, &self.field_value(fld));
            c.button(left, "<", false);
            c.button(right, ">", false);
        }
        for (i, &(btn, label)) in BUTTONS.iter().enumerate() {
            let on = match btn {
                Btn::Play => self.playing == Some(super::tracker_screen::PlayKind::Song),
                Btn::PlayPattern => self.playing == Some(super::tracker_screen::PlayKind::Pattern),
                Btn::Edit => self.editor.edit_mode,
                Btn::Instruments => self.instruments_view,
                Btn::Midi => self.midi.open,
                _ => false,
            };
            c.button(button_rect(i), tr(label), on);
        }
        let name = match &self.naming {
            Some((Naming::Instrument, t)) => format!("{t}_"),
            _ => self.editor.current_instrument().map(|i| i.name.clone()).unwrap_or_default(),
        };
        c.inset(INSTRUMENT_NAME, &name);
        c.button(SCALE_BUTTON, &match self.scale {
            ScaleMode::Fill => tr("FILL").to_string(),
            ScaleMode::X1 => "1X".into(),
            ScaleMode::X2 => "2X".into(),
            ScaleMode::X3 => "3X".into(),
        }, false);
        self.paint_scope(c, layout);
        self.paint_strip(c, layout);
        if self.instruments_view {
            self.paint_instrument(c, layout);
        } else {
            self.paint_pattern(c, layout);
            self.paint_side(c, layout);
        }
        c.flush();
        let _ = h;
    }

    /// The first instrument number in the side list, scrolled to keep the chosen one in view.
    fn list_first(&self, rows: usize) -> usize {
        (self.editor.instrument + 1).saturating_sub(rows).max(1).min(self.editor.instrument.max(1))
    }

    /// The side panel: the instruments listed, and the chosen one's tables as small bar graphs.
    fn paint_side(&self, c: &mut Canvas, layout: &Layout) {
        let (Some(side), Some((list, rows))) = (layout.side(), layout.instrument_list()) else { return };
        let e = &self.editor;
        c.bevel(R::new(side.x - 2, side.y, side.w + 2, side.h), true, PANEL);
        c.text(side.x + 4, side.y + 2, tr("INSTRUMENTS"), INK);
        c.fill(list, INSET);
        let first = self.list_first(rows);
        for i in 0..rows {
            let n = first + i;
            let Some(inst) = e.song.instruments.get(n - 1) else { break };
            let y = list.y + i as i32 * ROW_H;
            let here = n == e.instrument;
            if here {
                c.fill(R::new(list.x, y, list.w, ROW_H), PAPER);
            }
            let room = ((list.w - 2) / CHAR_W - 3).max(0) as usize;
            c.text(list.x + 2, y, &format!("{n:02X} {}", inst.name.chars().take(room).collect::<String>()), if here { INK } else { PAPER });
        }
        let Some(inst) = e.current_instrument() else { return };
        let family = e.song.machine.family();
        let kinds = tables_shown(family);
        let top = list.y + list.h + 4;
        let each = ((side.y + side.h - 3 - top) / kinds.len().max(1) as i32).clamp(10, 40);
        for (i, kind) in kinds.into_iter().enumerate() {
            let band = R::new(side.x + 2, top + i as i32 * each, side.w - 4, each - 2);
            let (lo, hi) = kind.range();
            c.text(band.x + 1, band.y, &kind.label(), INK);
            let graph = R::new(band.x + 11 * CHAR_W, band.y, (band.w - 11 * CHAR_W).max(8), band.h);
            c.fill(graph, INSET);
            let table = inst.table(kind);
            let span = i32::from(hi - lo).max(1);
            let width = (graph.w / crate::chiptrack::TABLE_LEN as i32).max(1);
            for (s, &v) in table.values.iter().enumerate().take((graph.w / width) as usize) {
                let h = ((i32::from(v) - i32::from(lo)) * (graph.h - 2) / span).clamp(0, graph.h - 2) + 1;
                c.fill(R::new(graph.x + s as i32 * width, graph.y + graph.h - h, (width - 1).max(1), h), WAVE);
            }
        }
    }

    fn paint_scope(&self, c: &mut Canvas, layout: &Layout) {
        let area = scope_area(layout.width);
        c.bevel(R::new(area.x - 1, area.y - 1, area.w + 2, area.h + 2), false, INSET);
        let mid = area.y + area.h / 2;
        c.fill(R::new(area.x, mid, area.w, 1), super::tracker_screen::SCOPE_RULE);
        if self.scope.is_empty() {
            return;
        }
        let mut last = mid;
        for x in 0..area.w {
            let i = (x as usize * self.scope.len() / area.w as usize).min(self.scope.len() - 1);
            let y = (mid - (self.scope[i] * (area.h as f32 / 2.0 - 1.0) * 1.6) as i32).clamp(area.y, area.y + area.h - 1);
            let (a, b) = (y.min(last), y.max(last));
            c.fill(R::new(area.x + x, a, 1, b - a + 1), WAVE);
            last = y;
        }
    }

    fn paint_strip(&self, c: &mut Canvas, layout: &Layout) {
        c.fill(R::new(0, TOP_H, layout.width, STRIP_H), PANEL);
        for t in layout.first..layout.first + layout.visible {
            let x = layout.track_x(t);
            let muted = self.editor.muted.get(t).copied().unwrap_or(false);
            c.button(layout.mute_rect(t), &format!("{}", t + 1), muted);
            let level = self.vu.get(t).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            let full = TRACK_W - 20;
            c.meter(R::new(x + 14, TOP_H + 3, full, STRIP_H - 6), level, muted);
        }
    }

    /// The position and row `offset` rows from the cursor's, across the order list.
    fn row_at(&self, offset: i32) -> Option<(usize, usize)> {
        let e = &self.editor;
        let (mut position, mut row) = (e.position as i32, e.row as i32 + offset);
        loop {
            if row < 0 {
                position -= 1;
                if position < 0 {
                    return None;
                }
                row += e.song.patterns.get(e.song.pattern_at(position as usize)).map_or(1, |p| p.rows) as i32;
            } else {
                let rows = e.song.patterns.get(e.song.pattern_at(position as usize)).map_or(1, |p| p.rows) as i32;
                if row < rows {
                    return Some((position as usize, row as usize));
                }
                row -= rows;
                position += 1;
                if position as usize >= e.song.order.len() {
                    return None;
                }
            }
        }
    }

    fn paint_pattern(&self, c: &mut Canvas, layout: &Layout) {
        let e = &self.editor;
        let y0 = layout.pattern_y();
        c.fill(R::new(0, y0, layout.width, layout.height - y0), PATTERN);
        for offset in -(layout.rows / 2)..=(layout.rows / 2) {
            let y = layout.row_y(offset);
            let Some((position, row)) = self.row_at(offset) else { continue };
            let pattern = e.song.pattern_at(position);
            let here = offset == 0;
            if here {
                c.fill(R::new(0, y, layout.width, ROW_H), if e.edit_mode { EDIT_ROW } else { PLAIN_ROW });
            } else if row % 4 == 0 {
                c.fill(R::new(0, y, layout.width, ROW_H), SHADED);
            }
            let dim = position != e.position;
            c.text(3, y, &format!("{row:02X}"), if dim { FAINT } else { INK });
            for t in layout.first..layout.first + layout.visible {
                let x = layout.track_x(t);
                let muted = e.muted.get(t).copied().unwrap_or(false);
                let ink = if muted || dim { FAINT } else { INK };
                if here && t == e.track {
                    let (_, n) = e.field.chars();
                    c.fill(R::new(layout.field_x(t, e.field) - 1, y, n * CHAR_W + 1, ROW_H), if e.edit_mode { CURSOR_EDIT } else { CURSOR });
                }
                c.text(x + 3, y, &cell_text(&e.song, pattern, row, t), ink);
                if t > layout.first {
                    c.fill(R::new(x - 2, y, 1, ROW_H), DARK);
                }
            }
        }
    }

    fn paint_instrument(&self, c: &mut Canvas, layout: &Layout) {
        let e = &self.editor;
        let family = e.song.machine.family();
        let y0 = TOP_H;
        c.fill(R::new(0, y0, layout.width, layout.height - y0), PATTERN);
        let Some(inst) = e.current_instrument() else { return };
        for (i, kind) in tables_shown(family).into_iter().enumerate() {
            let b = band(family, i, layout.height);
            let table = inst.table(kind);
            let on = e.table == kind;
            c.text(b.x + 2, b.y + 1, &kind.label(), if on { CURSOR } else { INK });
            let (lo, hi) = kind.range();
            c.text(b.x + 2, b.y + 10, &format!("{lo}..{hi}"), FAINT);
            let width = crate::chiptrack::TABLE_LEN as i32 * STEP_W;
            c.fill(R::new(BARS_X - 1, b.y, width + 1, b.h), INSET);
            let zero = if lo < 0 { Some(b.y + 1 + (b.h - 2) * i32::from(hi) / i32::from(hi - lo)) } else { None };
            for s in 0..crate::chiptrack::TABLE_LEN {
                let x = BARS_X + s as i32 * STEP_W;
                if table.looping() && (table.loop_start..table.loop_end).contains(&s) {
                    c.fill(R::new(x, b.y, STEP_W, b.h), Color32::from_rgb(0x30, 0x30, 0x30));
                }
                if s < table.values.len() {
                    let v = i32::from(table.values[s]);
                    let span = i32::from(hi - lo);
                    let top = b.y + 1 + (b.h - 2) * (i32::from(hi) - v) / span;
                    let base = zero.unwrap_or(b.y + b.h - 1);
                    let (a, z) = (top.min(base), top.max(base));
                    let ink = if e.table == kind && e.table_at == s { CURSOR } else { WAVE };
                    c.fill(R::new(x, a, STEP_W - 1, (z - a).max(1)), ink);
                }
            }
            if let Some(z) = zero {
                c.fill(R::new(BARS_X, z, width, 1), FAINT);
            }
        }
        if family == Family::Ay {
            let [on, left, shape, right, mode, minus, plus] = envelope_rects(layout.height);
            let env = inst.envelope;
            c.button(on, tr("ENVELOPE"), env.on);
            c.text(62, on.y + 2, tr("SHAPE"), INK);
            c.button(left, "<", false);
            c.inset(shape, &format!("{:X}", env.shape));
            c.button(right, ">", false);
            c.button(mode, if env.raw { tr("RAW") } else { tr("NOTES") }, false);
            c.text(194, on.y + 2, tr("VALUE"), INK);
            c.button(minus, "-", false);
            c.inset(R::new(242, on.y, 41, 11), &format!("{}", env.value));
            c.button(plus, "+", false);
        }
    }
}

/// A cell as the pattern shows it: `C-4 01 F 0A0`.
pub fn cell_text(song: &ChipSong, pattern: usize, row: usize, track: usize) -> String {
    let c = song.cell(pattern, row, track);
    let dots = |n: usize| "\u{B7}".repeat(n);
    let note = if c.note == 0 { dots(3) } else { ChipSong::note_name(c.note) };
    let inst = if c.instrument == 0 { dots(2) } else { format!("{:02X}", c.instrument) };
    let vol = if c.volume == 0 { dots(1) } else { format!("{:X}", c.volume - 1) };
    let fx = if c.effect == 0 && c.param == 0 { dots(3) } else { format!("{:X}{:02X}", c.effect, c.param) };
    format!("{note} {inst} {vol} {fx}")
}

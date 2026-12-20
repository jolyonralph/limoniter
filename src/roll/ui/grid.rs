//! The notes themselves, worked with the mouse: the ruler above them, the keys beside them, and the bars that move
//! them along and up.

use super::super::index::end_of;
use super::super::time::{Snap, View};
use super::super::{RollTab, Tool, moved};
use super::{STRIP, colour, notes::Notes};
use crate::i18n::{tf, tr};
use crate::midi_doc::edit::NewNote;
use crate::midi_doc::{Id, Note};
use crate::synth::Held;
use crate::synth::ui::piano::is_black;
use crate::theme;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Key, Modifiers, Painter, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use std::collections::HashSet;

const RULER: f32 = 24.0;
const BAR: f32 = 11.0;
const KEYS: f32 = 52.0;
const DRUM_KEYS: f32 = 134.0;
/// How near a note's end is to be to take hold of it.
const EDGE: f32 = 6.0;

/// What the mouse has hold of. Places are in the song, not on the screen, which may move under them.
#[derive(Clone, Debug)]
pub enum Drag {
    /// The notes chosen, by one of them, from a tick and a key.
    Move { id: Id, tick: f64, key: u8 },
    /// Their beginnings or their ends.
    Stretch { id: Id, start: bool, tick: f64 },
    /// A box round some, from a tick and a place down the rows, with what was chosen before.
    Box { tick: f64, down: f32, before: HashSet<Id> },
    /// A new note.
    Draw { key: u8, start: u64 },
}

/// What letting go would do, drawn as it's dragged.
enum Doing {
    Change(Vec<(Id, NewNote)>),
    Add(Vec<NewNote>),
    Choose(HashSet<Id>),
}

/// Where everything is.
struct Places {
    area: Rect,
    ruler: Rect,
    keys: Rect,
    strip: Rect,
    strip_label: Rect,
    along: Rect,
    up: Rect,
}

impl Places {
    fn new(all: Rect, keys: f32) -> Places {
        let left = all.left() + keys;
        let right = all.right() - BAR;
        let floor = all.bottom() - BAR - 2.0;
        // In a low window the notes have the room.
        let strip = if all.height() > 260.0 { STRIP } else { 0.0 };
        let foot = floor - strip - if strip > 0.0 { 5.0 } else { 0.0 };
        let top = all.top() + RULER;
        Places {
            area: Rect::from_min_max(pos2(left, top), pos2(right, foot)),
            ruler: Rect::from_min_max(pos2(left, all.top()), pos2(right, top)),
            keys: Rect::from_min_max(pos2(all.left(), top), pos2(left, foot)),
            strip: Rect::from_min_max(pos2(left, floor - strip), pos2(right, floor)),
            strip_label: Rect::from_min_max(pos2(all.left(), floor - strip), pos2(left, floor)),
            along: Rect::from_min_max(pos2(left, floor + 2.0), pos2(right, all.bottom())),
            up: Rect::from_min_max(pos2(right + 1.0, top), pos2(all.right(), foot)),
        }
    }
}

impl RollTab {
    /// The chosen track's notes in the middle, unless all their keys are in sight already.
    pub(in super::super) fn look_at_track(&mut self) {
        let height = self.ui.area.height();
        let Some(view) = &mut self.view else { return };
        let drums = self.song.tracks[self.track].channel() == Some(crate::midi_doc::tracks::DRUMS);
        let (low, high) = super::super::span(&self.song.tracks[self.track].notes);
        let (low, high) = if low > high { if drums { (35, 50) } else { (55, 69) } } else { (low, high) };
        let (top, foot) = (view.y(high), view.y(low) + view.row);
        if top < 0.0 || foot > height {
            view.top += (top + foot - height) / 2.0;
            view.keep_in(0.0, height, u64::MAX >> 12);
        }
    }

    pub(in super::super) fn bring_into_sight(&mut self, tick: u64) {
        let wide = f64::from(self.ui.area.width());
        if let Some(view) = &mut self.view {
            let x = f64::from(view.x(tick as f64));
            if !(0.0..=wide).contains(&x) {
                view.left = (tick as f64 - wide * 0.1 / view.scale).max(0.0);
            }
        }
    }

    /// The first time, as much as is easy to read.
    fn first_view(&self, size: egui::Vec2) -> View {
        let bars = (self.shown.end / self.bars.mark(0).bar + 1).clamp(4, 8);
        let scale = f64::from(size.x) / (bars * self.bars.mark(0).bar) as f64;
        View { left: 0.0, scale, top: 0.0, row: 16.0 }
    }

    pub(super) fn roll(&mut self, ui: &mut Ui, rect: Rect) {
        let drums = self.is_drums(self.track);
        let places = Places::new(rect, if drums { DRUM_KEYS } else { KEYS });
        let area = places.area;
        (self.ui.area, self.ui.strip) = (area, places.strip);
        if self.view.is_none() {
            self.view = Some(self.first_view(area.size()));
            self.look_at_track();
        }
        let Some(mut view) = self.view else { return };
        self.wheel(ui, rect, area, &mut view);
        self.scroll_bars(ui, &places, &mut view);
        view.keep_in(area.width(), area.height(), self.longest(&view));
        self.follow(&mut view, area.width());
        self.view = Some(view);

        let doing = self.mouse(ui, area, view);
        // It may have been moved along by a drag past the edge.
        let view = self.view.unwrap_or(view);
        self.ruler_mouse(ui, places.ruler, view);
        self.keys_mouse(ui, places.keys, view);

        let painter = ui.painter_at(area);
        self.draw_back(&painter, area, view);
        self.ui.shapes = self.draw_notes(&painter, area, view, doing.as_ref());
        if let Some(Drag::Box { tick, down, .. }) = &self.ui.drag
            && let Some(at) = ui.input(|i| i.pointer.latest_pos())
        {
            let from = pos2(area.left() + view.x(*tick), area.top() + down * view.row - view.top);
            let round = Rect::from_two_pos(from, at);
            painter.rect(round, 0.0, theme::accent().gamma_multiply(0.15), Stroke::new(1.0, theme::accent()), StrokeKind::Inside);
        }
        self.draw_ruler(&ui.painter_at(places.ruler), places.ruler, view);
        self.draw_keys(&ui.painter_at(places.keys), places.keys, view, drums);
        if places.strip.height() > 0.0 {
            self.strip(ui, places.strip, places.strip_label, view);
        }
        let x = view.x(self.position());
        if (0.0..=area.width()).contains(&x) {
            let x = area.left() + x;
            let line = Stroke::new(1.5, theme::strong_text());
            let foot = if places.strip.height() > 0.0 { places.strip.bottom() } else { area.bottom() };
            ui.painter().vline(x, area.top()..=foot, line);
            let top = places.ruler.bottom();
            ui.painter().add(Shape::convex_polygon(vec![pos2(x - 5.0, top - 8.0), pos2(x + 5.0, top - 8.0), pos2(x, top)], theme::strong_text(), Stroke::NONE));
        }
        ui.painter().rect_stroke(Rect::from_min_max(places.keys.left_top(), area.right_bottom()), 0.0, Stroke::new(1.0, theme::border()), StrokeKind::Outside);
        self.ui.in_sight = (0.0..=area.width()).contains(&x);
    }

    /// How far along it can be moved: past the end, to where more can be written.
    fn longest(&self, view: &View) -> u64 {
        let bar = self.bars.mark(self.shown.end).bar;
        self.shown.end.max(self.place).max(self.position() as u64) + (bar * 8).max((f64::from(self.ui.area.width()) * 0.5 / view.scale) as u64)
    }

    /// The wheel: up and down; along, with Shift; and with Ctrl, wider and narrower in time, or with both, in pitch.
    fn wheel(&mut self, ui: &Ui, all: Rect, area: Rect, view: &mut View) {
        let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| all.contains(*at) && ui.ui_contains_pointer()) else { return };
        let (zoom, shift, by) = ui.input(|i| (i.zoom_delta(), i.modifiers.shift, i.smooth_scroll_delta()));
        if zoom != 1.0 {
            if shift {
                view.zoom_pitch(zoom, (at.y - area.top()).max(0.0));
            } else {
                view.zoom_time(f64::from(zoom), (at.x - area.left()).max(0.0), &self.bars);
            }
        } else if by != egui::Vec2::ZERO {
            view.top -= by.y;
            view.left -= f64::from(by.x) / view.scale;
        }
        if ui.input(|i| i.pointer.button_down(PointerButton::Middle)) {
            let by = ui.input(|i| i.pointer.delta());
            view.top -= by.y;
            view.left -= f64::from(by.x) / view.scale;
        }
    }

    /// Keeps the place in sight as it plays, a page at a time, unless the person's gone to look elsewhere.
    fn follow(&mut self, view: &mut View, wide: f32) {
        if !self.is_playing() || !self.ui.in_sight || self.ui.drag.is_some() {
            return;
        }
        let at = self.position();
        let x = view.x(at);
        if x < 0.0 || x > wide * 0.94 {
            view.left = (at - f64::from(wide) * 0.06 / view.scale).max(0.0);
        }
    }

    // The mouse.

    /// The tick and the place down the rows that the pointer's at.
    fn at(area: Rect, view: View, pos: Pos2) -> (f64, f32) {
        (view.tick(pos.x - area.left()), (pos.y - area.top() + view.top) / view.row)
    }

    /// The note under the pointer, and whether that's its beginning or its end.
    fn note_at(&self, area: Rect, view: View, pos: Pos2) -> Option<(Note, Option<bool>)> {
        if !area.contains(pos) {
            return None;
        }
        let key = view.key(pos.y - area.top());
        let reach = f64::from(EDGE / 2.0) / view.scale;
        let (tick, offset, crotchet) = (view.tick(pos.x - area.left()) - self.offset() as f64, self.offset(), self.bars.crotchet);
        let (from, to) = ((tick - reach).max(0.0) as u64, (tick + reach).max(0.0).ceil() as u64);
        let over = self.shown.tracks[self.track].between(&self.song.tracks[self.track], from, to, crotchet).filter(|n| n.key == key);
        // Of several, the one drawn last is the one seen; and one that's truly under the pointer before one that's near.
        let note = *over.max_by_key(|n| ((n.start.tick as f64) <= tick && end_of(n, crotchet) as f64 >= tick, n.start))?;
        let (x0, x1) = (view.x((note.start.tick + offset) as f64), view.x((end_of(&note, crotchet) + offset) as f64));
        let x = pos.x - area.left();
        let edge = EDGE.min((x1 - x0) / 3.0);
        let end = if x >= x1 - edge { Some(false) } else if x <= x0 + edge { Some(true) } else { None };
        Some((note, end))
    }

    fn mouse(&mut self, ui: &mut Ui, area: Rect, view: View) -> Option<Doing> {
        let response = ui.interact(area, ui.make_persistent_id("roll-notes"), Sense::click_and_drag());
        let pos = ui.input(|i| i.pointer.latest_pos());
        let held = ui.input(|i| i.modifiers);
        let over = pos.filter(|_| response.hovered()).and_then(|pos| self.note_at(area, view, pos));
        let icon = match (&self.ui.drag, over) {
            (Some(Drag::Stretch { .. }), _) | (None, Some((_, Some(_)))) => CursorIcon::ResizeHorizontal,
            (Some(Drag::Move { .. }), _) => if held.command { CursorIcon::Copy } else { CursorIcon::Grabbing },
            (None, Some(_)) => CursorIcon::Grab,
            (None, None) if self.tool == Tool::Draw => CursorIcon::Crosshair,
            _ => CursorIcon::Default,
        };
        if response.hovered() || self.ui.drag.is_some() {
            ui.ctx().set_cursor_icon(icon);
        }
        let origin = ui.input(|i| i.pointer.press_origin());
        // A note's heard as soon as it's touched.
        if response.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_pressed())
            && let Some((note, _)) = over
        {
            self.sound(note.key, note.velocity);
        }
        if response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = origin
        {
            self.begin_drag(area, view, origin, held);
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.click(area, view, pos, held, response.double_clicked());
        }
        self.menu(&response, over.map(|(n, _)| n));

        let pos = pos?;
        let mut doing = None;
        if self.ui.drag.is_some() {
            self.drag_past_the_edge(ui, area, pos);
            let view = self.view.unwrap_or(view);
            doing = self.doing(area, view, pos, held);
            if let Some(Doing::Choose(ids)) = &doing {
                self.picked.clone_from(ids);
            }
            // Whatever ended it, the button's up.
            if !ui.input(|i| i.pointer.primary_down()) {
                self.ui.drag = None;
                match doing.take() {
                    Some(Doing::Change(notes)) => self.change_notes(&notes, false),
                    Some(Doing::Add(notes)) => {
                        if let [only] = notes[..] {
                            self.length = only.length;
                        }
                        self.add_notes(&notes);
                    }
                    _ => {}
                }
            }
        }
        doing
    }

    /// Moves the song along or up under a drag that's gone past the edge.
    fn drag_past_the_edge(&mut self, ui: &Ui, area: Rect, pos: Pos2) {
        let past = vec2((pos.x - area.right()).max(0.0) + (pos.x - area.left()).min(0.0), (pos.y - area.bottom()).max(0.0) + (pos.y - area.top()).min(0.0));
        if past != egui::Vec2::ZERO
            && let Some(view) = &mut self.view
        {
            let part = ui.input(|i| i.stable_dt).min(0.05) * 8.0;
            view.left += f64::from(past.x.clamp(-120.0, 120.0) * part) / view.scale;
            view.top += past.y.clamp(-80.0, 80.0) * part;
            let mut view = *view;
            view.keep_in(area.width(), area.height(), self.longest(&view).max((view.left + f64::from(area.width()) / view.scale) as u64));
            self.view = Some(view);
        }
    }

    fn begin_drag(&mut self, area: Rect, view: View, pos: Pos2, held: Modifiers) {
        let (tick, down) = RollTab::at(area, view, pos);
        self.ui.sounded = None;
        self.ui.drag = Some(match self.note_at(area, view, pos) {
            Some((note, end)) => {
                if !self.picked.contains(&note.id) {
                    if !held.command {
                        self.picked.clear();
                    }
                    self.picked.insert(note.id);
                }
                match end {
                    Some(start) if !held.command => Drag::Stretch { id: note.id, start, tick },
                    _ => Drag::Move { id: note.id, tick, key: note.key },
                }
            }
            None if self.tool == Tool::Draw => {
                let key = view.key(pos.y - area.top());
                self.sound(key, self.velocity);
                Drag::Draw { key, start: self.snapped_before(tick, held) }
            }
            None => Drag::Box { tick, down, before: if held.command || held.shift { self.picked.clone() } else { HashSet::new() } },
        });
    }

    fn click(&mut self, area: Rect, view: View, pos: Pos2, held: Modifiers, double: bool) {
        match self.note_at(area, view, pos) {
            Some((note, _)) if held.command || held.shift => {
                if !self.picked.remove(&note.id) {
                    self.picked.insert(note.id);
                }
            }
            Some((note, _)) => {
                self.picked = HashSet::from([note.id]);
                self.velocity = note.velocity;
                self.length = note.end.map(|e| e.at.tick - note.start.tick).filter(|l| *l > 0);
            }
            None if double || self.tool == Tool::Draw => {
                let (tick, _) = RollTab::at(area, view, pos);
                let start = self.snapped_before(tick, held);
                let length = self.length.unwrap_or_else(|| self.snap.length(&self.bars, start));
                let key = view.key(pos.y - area.top());
                self.add_notes(&[self.new_note(key, start, length)]);
                self.sound(key, self.velocity);
            }
            None => {
                if !(held.command || held.shift) {
                    self.picked.clear();
                }
            }
        }
    }

    /// A note of the chosen track, at a place in the whole song.
    fn new_note(&self, key: u8, start: u64, length: u64) -> NewNote {
        NewNote { channel: self.channel(), key, velocity: self.velocity, start: start.saturating_sub(self.offset()), length: Some(length.max(1)), release: 64 }
    }

    /// With Alt, there's no snap.
    fn snap_now(&self, held: Modifiers) -> Snap {
        if held.alt { Snap::Off } else { self.snap }
    }

    fn snapped_before(&self, tick: f64, held: Modifiers) -> u64 {
        self.snap_now(held).before(&self.bars, tick)
    }

    /// What the drag comes to with the pointer here.
    fn doing(&mut self, area: Rect, view: View, pos: Pos2, held: Modifiers) -> Option<Doing> {
        let (tick, down) = RollTab::at(area, view, pos);
        let key = view.key(pos.y - area.top());
        let (snap, offset) = (self.snap_now(held), self.offset());
        match self.ui.drag.clone()? {
            Drag::Move { id, tick: from, key: from_key } => {
                let notes = self.picked_notes();
                let grabbed = notes.iter().find(|n| n.id == id)?;
                let (mut across, mut up) = (tick - from, i32::from(key) - i32::from(from_key));
                if held.shift {
                    // Only along or only up, whichever it's gone further.
                    if (across * view.scale).abs() >= f64::from(up.unsigned_abs() as f32 * view.row) { up = 0 } else { across = 0.0 }
                }
                let start = grabbed.start.tick + offset;
                let across = if (across * view.scale).abs() < 3.0 { 0 } else { snap.nearest(&self.bars, start as f64 + across) as i64 - start as i64 };
                let first = notes.iter().map(|n| n.start.tick).min()?;
                let (low, high) = super::super::span(&notes);
                let (across, up) = (across.max(-(first as i64)), up.clamp(-i32::from(low), 127 - i32::from(high)));
                let new = (i32::from(grabbed.key) + up) as u8;
                if self.ui.sounded != Some(new) {
                    // Each pitch it's moved to is heard, but not the one it had, which was as it was touched.
                    if self.ui.sounded.is_some() || up != 0 {
                        self.sound(new, grabbed.velocity);
                    }
                    self.ui.sounded = Some(new);
                }
                if held.command {
                    return ((across, up) != (0, 0)).then(|| Doing::Add(notes.iter().map(|n| moved(n, across, up)).collect()));
                }
                Some(Doing::Change(notes.iter().map(|n| (n.id, moved(n, across, up))).collect()))
            }
            Drag::Stretch { id, start, tick: from } => {
                let notes = self.picked_notes();
                let grabbed = notes.iter().find(|n| n.id == id)?;
                let crotchet = self.bars.crotchet;
                let was = if start { grabbed.start.tick } else { end_of(grabbed, crotchet) } + offset;
                let by = if ((tick - from) * view.scale).abs() < 3.0 { 0 } else { snap.nearest(&self.bars, was as f64 + tick - from) as i64 - was as i64 };
                // No shorter than a step of the snap, unless it was already.
                let least = |length: u64| (snap.unit(&self.bars, was) as u64).clamp(1, length.max(1)) as i64;
                let changed = notes.iter().map(|n| {
                    let new = NewNote::from(n);
                    let length = end_of(n, crotchet) - n.start.tick;
                    let to = if start {
                        let by = by.clamp(-(new.start as i64), length as i64 - least(length));
                        NewNote { start: new.start.saturating_add_signed(by), length: new.length.map(|_| length.saturating_add_signed(-by)), ..new }
                    } else if by == 0 {
                        new
                    } else {
                        NewNote { length: Some((length as i64 + by).max(least(length)) as u64), ..new }
                    };
                    (n.id, to)
                });
                Some(Doing::Change(changed.collect()))
            }
            Drag::Box { tick: from, down: from_down, mut before } => {
                let (from, to) = (from.min(tick).max(0.0), from.max(tick).max(0.0));
                let rows = from_down.min(down)..=from_down.max(down);
                let touched = |key: u8| {
                    let top = 127.0 - f32::from(key);
                    top + 1.0 > *rows.start() && top < *rows.end()
                };
                let (from, to) = ((from as u64).saturating_sub(offset), (to as u64).saturating_sub(offset));
                let track = &self.song.tracks[self.track];
                before.extend(self.shown.tracks[self.track].between(track, from, to, self.bars.crotchet).filter(|n| touched(n.key)).map(|n| n.id));
                Some(Doing::Choose(before))
            }
            Drag::Draw { key, start } => {
                let least = if held.alt { 1 } else { self.snap.length(&self.bars, start) };
                let end = snap.nearest(&self.bars, tick).max(start + least);
                Some(Doing::Add(vec![self.new_note(key, start, end - start)]))
            }
        }
    }

    fn menu(&mut self, response: &Response, over: Option<Note>) {
        if response.secondary_clicked()
            && let Some(note) = over
            && !self.picked.contains(&note.id)
        {
            self.picked = HashSet::from([note.id]);
        }
        let ctx = response.ctx.clone();
        crate::fit::context_menu(response, |ui| {
            let any = self.has_picked();
            let item = |ui: &mut Ui, on: bool, words: &str, keys: &str| {
                let clicked = ui.add_enabled(on, egui::Button::new(words).shortcut_text(keys)).clicked();
                if clicked {
                    ui.close();
                }
                clicked
            };
            if item(ui, any, tr("Cut"), "Ctrl+X")
                && let Some(text) = self.cut()
            {
                ctx.copy_text(text);
            }
            if item(ui, any, tr("Copy"), "Ctrl+C")
                && let Some(text) = self.copy()
            {
                ctx.copy_text(text);
            }
            if item(ui, true, tr("Paste"), "Ctrl+V") {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            if item(ui, any, tr("Delete"), "Del") {
                self.delete();
            }
            ui.separator();
            if item(ui, any && self.snap != Snap::Off, &tf!("Quantise to {}", self.snap.words()), "") {
                self.quantise();
            }
            if item(ui, true, tr("Select all"), "Ctrl+A") {
                self.pick_all();
            }
        });
    }

    /// Clicking the ruler goes there. Dragging marks what's to be gone round.
    fn ruler_mouse(&mut self, ui: &mut Ui, rect: Rect, view: View) {
        let response = ui.interact(rect, ui.make_persistent_id("roll-ruler"), Sense::click_and_drag());
        let held = ui.input(|i| i.modifiers);
        let place = |tab: &RollTab, pos: Pos2| tab.snap_now(held).nearest(&tab.bars, view.tick(pos.x - rect.left()).max(0.0));
        let pos = response.interact_pointer_pos();
        if response.clicked()
            && let Some(pos) = pos
        {
            let to = place(self, pos);
            self.go_to(to);
        }
        if response.dragged_by(PointerButton::Primary)
            && let (Some(pos), Some(from)) = (pos, ui.input(|i| i.pointer.press_origin()))
        {
            let (a, b) = (place(self, from), place(self, pos));
            if a != b {
                self.marked = Some((a.min(b), a.max(b)));
                self.looping = true;
            }
        }
        response.on_hover_text(tr("Click to play from here. Drag to mark what Loop goes round"));
    }

    /// The keys at the side play under the mouse, the nearer their tips the louder, and slide from one to the next.
    fn keys_mouse(&mut self, ui: &mut Ui, rect: Rect, view: View) {
        let response = ui.interact(rect, ui.make_persistent_id("roll-keys"), Sense::click_and_drag());
        let down = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let at = response.interact_pointer_pos().filter(|at| down && rect.contains(*at));
        let key = at.map(|at| view.key(at.y - rect.top()));
        if key != self.held_by(Held::Mouse) {
            self.release_all(Held::Mouse);
            if let (Some(key), Some(at)) = (key, at) {
                self.press(Held::Mouse, key, (45.0 + 80.0 * ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0)) as u8);
            }
        }
    }

    fn scroll_bars(&mut self, ui: &mut Ui, places: &Places, view: &mut View) {
        let wide = f64::from(places.area.width()) / view.scale;
        let whole = (self.longest(view) as f64).max(view.left + wide);
        if let Some(to) = bar(ui, "roll-along", places.along, false, (view.left / whole) as f32, (wide / whole) as f32) {
            view.left = f64::from(to) * whole;
        }
        let high = 128.0 * view.row;
        if let Some(to) = bar(ui, "roll-up", places.up, true, view.top / high, places.area.height() / high) {
            view.top = to * high;
        }
    }

    // The drawing.

    /// The rows of the keys, the bars and beats, and what's gone round.
    fn draw_back(&self, painter: &Painter, area: Rect, view: View) {
        let back = theme::field();
        painter.rect_filled(area, 0.0, back);
        let dark = theme::mix(back, theme::text(), if theme::is_light() { 0.055 } else { 0.0 });
        let light = theme::mix(back, theme::text(), if theme::is_light() { 0.0 } else { 0.045 });
        let line = theme::mix(back, theme::border(), 0.45);
        for key in view.key(area.height())..=view.key(0.0) {
            let top = area.top() + view.y(key);
            let row = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), view.row));
            painter.rect_filled(row, 0.0, if is_black(key) { dark } else { light });
            if matches!(key % 12, 0 | 5) && view.row >= 5.0 {
                painter.hline(area.x_range(), row.bottom(), Stroke::new(1.0, line));
            }
        }
        self.lines(painter, area, view);
        if let Some((from, to)) = self.loop_range() {
            let shade = theme::window().gamma_multiply(0.45);
            for (a, b) in [(0.0, view.x(from as f64)), (view.x(to as f64), area.width())] {
                let (a, b) = (a.max(0.0), b.min(area.width()));
                if a < b {
                    painter.rect_filled(Rect::from_min_max(pos2(area.left() + a, area.top()), pos2(area.left() + b, area.bottom())), 0.0, shade);
                }
            }
        }
    }

    /// Lines for the bars, the beats and the steps of the snap, as close as there's room for.
    pub(super) fn lines(&self, painter: &Painter, area: Rect, view: View) {
        let back = theme::field();
        let stroke = |strength: f32| Stroke::new(1.0, theme::mix(back, theme::text(), strength));
        self.bars_in_sight(area.width(), view, 9.0, |from, to, _| {
            let mark = self.bars.mark(from);
            let x = |tick: f64| (area.left() + view.x(tick)).round() + 0.5;
            let divide = |unit: f64, strength: f32| {
                if unit * view.scale >= 8.0 {
                    let first = (((view.left - from as f64) / unit).floor().max(0.0)) as u64;
                    let mut n = first;
                    loop {
                        let tick = from as f64 + n as f64 * unit;
                        if tick >= to as f64 || view.x(tick) > area.width() {
                            break;
                        }
                        if n > 0 {
                            painter.vline(x(tick), area.y_range(), stroke(strength));
                        }
                        n += 1;
                    }
                }
            };
            if self.snap != Snap::Off {
                divide(self.snap.unit(&self.bars, from), 0.075);
            }
            divide(mark.beat as f64, 0.16);
            painter.vline(x(from as f64), area.y_range(), stroke(0.34));
        });
    }

    /// Each bar in sight, or where they'd be nearer than `room`, one of every so many: its ends and number.
    fn bars_in_sight(&self, wide: f32, view: View, room: f64, mut each: impl FnMut(u64, u64, u64)) {
        let mut tick = view.left.max(0.0) as u64;
        while view.x(tick as f64) <= wide {
            let (from, to, number) = self.bars.bar(tick);
            let bar = self.bars.mark(tick).bar;
            let every = ((room / (bar as f64 * view.scale)).ceil().max(1.0) as u64).next_power_of_two();
            if (number - 1).is_multiple_of(every) {
                each(from, to, number);
                tick = if every == 1 { to } else { from + bar * every };
            } else {
                tick = from + bar * (every - (number - 1) % every);
            }
        }
    }

    fn draw_notes(&self, painter: &Painter, area: Rect, view: View, doing: Option<&Doing>) -> usize {
        let back = theme::field();
        let crotchet = self.bars.crotchet;
        let (from, to) = (view.left.max(0.0) as u64, view.tick(area.width()).max(0.0) as u64 + 1);
        let drums = self.is_drums(self.track);
        let mut shapes = 0;
        // The other tracks, faintly: drums behind drums, and notes behind notes.
        for t in (0..self.song.tracks.len()).filter(|t| *t != self.track && self.is_drums(*t) == drums) {
            let (track, offset) = (&self.song.tracks[t], self.shown.offsets[t]);
            let faint = theme::mix(back, colour(t), if track.mute { 0.14 } else { 0.32 });
            let mut notes = Notes::new(painter, area, view);
            for n in self.shown.tracks[t].between(track, from.saturating_sub(offset), to.saturating_sub(offset), crotchet) {
                notes.add((n.start.tick + offset) as f64, (end_of(n, crotchet) + offset) as f64, n.key, faint, None);
            }
            shapes += notes.finish();
        }
        let offset = self.offset();
        let track = &self.song.tracks[self.track];
        let own = colour(self.track);
        // Eight strengths are enough to see how hard each is struck, and let the tiny ones be run together.
        let shades: Vec<Color32> = (0..8).map(|i| theme::mix(back, own, 0.42 + 0.58 * i as f32 / 7.0)).collect();
        let shade = |velocity: u8| shades[usize::from(velocity.min(127) >> 4)];
        let edge = Stroke::new(1.0, theme::mix(own, if theme::is_light() { Color32::BLACK } else { Color32::WHITE }, 0.35));
        let chosen = Stroke::new(2.0, theme::strong_text());
        let changing = matches!(doing, Some(Doing::Change(_)));
        let mut notes = Notes::new(painter, area, view);
        for n in self.shown.tracks[self.track].between(track, from.saturating_sub(offset), to.saturating_sub(offset), crotchet) {
            if self.picked.is_empty() || !self.picked.contains(&n.id) {
                notes.add((n.start.tick + offset) as f64, (end_of(n, crotchet) + offset) as f64, n.key, shade(n.velocity), Some(edge));
            }
        }
        shapes += notes.finish();
        // The chosen ones on top, where they're being moved to.
        let mut notes = Notes::new(painter, area, view);
        let picked_fill = |velocity: u8| theme::mix(shade(velocity), theme::strong_text(), 0.25);
        if !self.picked.is_empty() && !changing {
            for n in self.shown.tracks[self.track].between(track, from.saturating_sub(offset), to.saturating_sub(offset), crotchet).filter(|n| self.picked.contains(&n.id)) {
                notes.add((n.start.tick + offset) as f64, (end_of(n, crotchet) + offset) as f64, n.key, picked_fill(n.velocity), Some(chosen));
            }
        }
        let mut new = |n: &NewNote| {
            let start = n.start + offset;
            notes.add(start as f64, (start + n.length.unwrap_or(crotchet)) as f64, n.key, picked_fill(n.velocity), Some(chosen));
        };
        match doing {
            Some(Doing::Change(all)) => all.iter().for_each(|(_, n)| new(n)),
            Some(Doing::Add(all)) => all.iter().for_each(new),
            _ => {}
        }
        shapes += notes.finish();
        // What's being recorded, as it's played.
        let mut notes = Notes::new(painter, area, view);
        for (key, start, end, _) in self.coming_notes() {
            notes.add(start, end.max(start + 1.0), key, theme::mix(back, theme::problem_mark(), 0.85), Some(edge));
        }
        shapes + notes.finish()
    }

    fn draw_ruler(&self, painter: &Painter, rect: Rect, view: View) {
        painter.rect_filled(rect, 0.0, theme::ribbon());
        if let Some((from, to)) = self.marked.filter(|_| !self.looping).or(self.loop_range()) {
            let (a, b) = (rect.left() + view.x(from as f64), rect.left() + view.x(to as f64));
            let band = Rect::from_min_max(pos2(a, rect.top()), pos2(b, rect.top() + 7.0));
            painter.rect_filled(band, 2.0, if self.looping { theme::accent() } else { theme::border() });
            for x in [a, b - 2.0] {
                painter.rect_filled(Rect::from_min_size(pos2(x, rect.top()), vec2(2.0, rect.height())), 0.0, if self.looping { theme::accent() } else { theme::border() });
            }
        }
        self.bars_in_sight(rect.width(), view, 46.0, |from, _, number| {
            let x = rect.left() + view.x(from as f64);
            painter.vline(x.round() + 0.5, rect.top() + 8.0..=rect.bottom(), Stroke::new(1.0, theme::text_faint()));
            painter.text(pos2(x + 7.0, rect.bottom() - 2.0), Align2::LEFT_BOTTOM, number, FontId::proportional(11.0), theme::text_dim());
        });
        painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::border()));
    }

    fn draw_keys(&self, painter: &Painter, rect: Rect, view: View, drums: bool) {
        // Ivory and ebony in both themes, a little softer in the dark.
        let (ivory, ebony, line) = if theme::is_light() { (Color32::from_gray(255), Color32::from_gray(48), Color32::from_gray(190)) } else { (Color32::from_gray(214), Color32::from_gray(30), Color32::from_gray(140)) };
        painter.rect_filled(rect, 0.0, if drums { theme::ribbon() } else { ivory });
        for key in view.key(rect.height())..=view.key(0.0) {
            let top = rect.top() + view.y(key);
            let row = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), view.row));
            let held = self.is_held(key);
            let size = (view.row - 3.0).clamp(7.0, 11.5);
            if drums {
                let known = crate::engine::drums::ALL.contains(&key);
                if held {
                    painter.rect_filled(row, 0.0, theme::accent());
                }
                if view.row >= 9.0 || key % 2 == 0 {
                    let ink = if held { theme::window() } else if known { theme::text() } else { theme::text_disabled() };
                    let words = if known { crate::engine::drums::name(key).to_string() } else { crate::sound_pitch::midi_name(key.into()) };
                    let mut job = egui::text::LayoutJob::simple_singleline(words, FontId::proportional(size), ink);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 8.0);
                    let galley = painter.layout_job(job);
                    painter.galley(pos2(row.left() + 5.0, row.center().y - galley.size().y / 2.0), galley, ink);
                }
                painter.hline(rect.x_range(), row.bottom(), Stroke::new(1.0, theme::mix(theme::ribbon(), theme::border(), 0.5)));
                continue;
            }
            let pressed = |plain: Color32| if held { theme::mix(plain, theme::accent(), 0.8) } else { plain };
            if is_black(key) {
                // The white keys either side meet behind it.
                painter.hline(rect.x_range(), row.center().y, Stroke::new(1.0, line));
                painter.rect_filled(Rect::from_min_max(row.left_top(), pos2(row.left() + rect.width() * 0.6, row.bottom())), 1.5, pressed(ebony));
                continue;
            }
            if held {
                painter.rect_filled(row, 0.0, pressed(ivory));
            }
            if matches!(key % 12, 0 | 5) {
                painter.hline(rect.x_range(), row.bottom(), Stroke::new(1.0, line));
            }
            if key % 12 == 0 && view.row >= 7.0 {
                painter.text(pos2(rect.right() - 4.0, row.center().y), Align2::RIGHT_CENTER, crate::sound_pitch::midi_name(key.into()), FontId::proportional(size), Color32::from_gray(70));
            }
        }
        // The letter that plays each, on the octave they're on.
        if !drums && view.row >= 14.0 {
            let low = self.octave * 12 + 12;
            let painter = painter.with_clip_rect(rect);
            for (letter, up) in [(Key::Z, 0), (Key::Q, 12)] {
                let y = rect.top() + view.y((low + up).min(127)) + view.row / 2.0;
                painter.text(pos2(rect.left() + 4.0, y), Align2::LEFT_CENTER, letter.symbol_or_name(), FontId::proportional(10.0), Color32::from_gray(120));
            }
        }
    }
}

/// A bar to move what's in sight by: where it begins and how much is seen, as parts of the whole. Gives where it's been
/// moved to.
fn bar(ui: &mut Ui, name: &str, rect: Rect, upright: bool, from: f32, part: f32) -> Option<f32> {
    let response = ui.interact(rect, ui.make_persistent_id(name), Sense::click_and_drag());
    let (length, low) = if upright { (rect.height(), rect.top()) } else { (rect.width(), rect.left()) };
    let part = part.clamp(0.0, 1.0);
    // It's never too small to take hold of.
    let handle = (length * part).max(24.0).min(length);
    let free = (length - handle).max(1.0);
    let most = (1.0 - part).max(1e-6);
    let at = low + (from / most).clamp(0.0, 1.0) * free;
    let shape = if upright { Rect::from_min_size(pos2(rect.left() + 1.0, at), vec2(rect.width() - 2.0, handle)) } else { Rect::from_min_size(pos2(at, rect.top() + 1.0), vec2(handle, rect.height() - 2.0)) };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::mix(theme::window(), theme::border(), 0.35));
    let lit = response.hovered() || response.dragged();
    painter.rect_filled(shape, 4.0, if lit { theme::text_faint() } else { theme::mix(theme::border(), theme::text_faint(), 0.45) });
    let moved = |by: f32| Some(((at - low + by) / free).clamp(0.0, 1.0) * most);
    if response.dragged() {
        let by = response.drag_delta();
        return moved(if upright { by.y } else { by.x });
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
        && !shape.contains(pos)
    {
        return moved(if upright { pos.y } else { pos.x } - at - handle / 2.0);
    }
    None
}

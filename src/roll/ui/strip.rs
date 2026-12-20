//! The strip under the notes: how hard each is struck, as a bar with a head to take hold of.

use super::super::RollTab;
use super::super::time::View;
use super::colour;
use crate::i18n::{tf, tr};
use crate::midi_doc::edit::NewNote;
use crate::midi_doc::{Id, Note};
use crate::theme;
use eframe::egui::{self, Align2, Color32, FontId, Mesh, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use std::collections::BTreeMap;

/// How near a bar the pointer has to be.
const REACH: f32 = 5.0;

impl RollTab {
    pub(super) fn strip(&mut self, ui: &mut Ui, rect: Rect, label: Rect, view: View) {
        self.strip_mouse(ui, rect, view);
        let back = theme::field();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, back);
        self.lines(&painter, rect, view);
        let full = rect.height() - 6.0;
        for part in [0.5, 1.0] {
            painter.hline(rect.x_range(), rect.bottom() - full * part, Stroke::new(1.0, theme::mix(back, theme::border(), 0.5)));
        }
        let offset = self.offset();
        let from = (view.tick(-4.0).max(0.0) as u64).saturating_sub(offset);
        let to = (view.tick(rect.width() + 4.0).max(0.0) as u64).saturating_sub(offset);
        let own = colour(self.track);
        // One bar to a column of the screen, the hardest of those in it, so a hundred thousand take no longer.
        let mut columns: BTreeMap<i32, (u8, bool)> = BTreeMap::new();
        let mut heads = 0;
        let track = &self.song.tracks[self.track];
        for n in &track.notes[track.notes.partition_point(|n| n.start.tick < from)..] {
            if n.start.tick > to {
                break;
            }
            let x = view.x((n.start.tick + offset) as f64).round() as i32;
            let velocity = self.ui.striking.as_ref().and_then(|s| s.get(&n.id)).copied().unwrap_or(n.velocity);
            let picked = !self.picked.is_empty() && self.picked.contains(&n.id);
            let column = columns.entry(x).or_insert((0, false));
            // A chosen one is what's seen, as it's what would be moved.
            if (picked, velocity) >= (column.1, column.0) {
                *column = (velocity, picked);
            }
            heads += 1;
        }
        let mut mesh = Mesh::default();
        for (x, (velocity, picked)) in &columns {
            let x = rect.left() + *x as f32;
            let top = rect.bottom() - full * f32::from(*velocity) / 127.0;
            let ink = if *picked { theme::strong_text() } else { own };
            mesh.add_colored_rect(Rect::from_min_max(pos2(x, top), pos2(x + if *picked { 3.0 } else { 2.0 }, rect.bottom())), ink);
            if heads < 1500 {
                mesh.add_colored_rect(Rect::from_min_size(pos2(x, top), vec2(7.0, 3.0)), ink);
            }
        }
        painter.add(Shape::mesh(mesh));

        ui.painter().rect_filled(label, 0.0, theme::ribbon());
        ui.painter().rect_stroke(Rect::from_min_max(label.left_top(), rect.right_bottom()), 0.0, Stroke::new(1.0, theme::border()), egui::StrokeKind::Outside);
        let small = |at: Pos2, align, words: String, ink: Color32| ui.painter_at(label).text(at, align, words, FontId::proportional(10.5), ink);
        let names = small(pos2(label.left() + 5.0, label.center().y), Align2::LEFT_CENTER, tr("Velocity").to_string(), theme::text_dim());
        for (part, number) in [(1.0, "127"), (0.0, "0")] {
            // Beside the name there's no room for the middle one.
            let y = label.bottom() - 3.0 - full * part;
            if (y - names.center().y).abs() > 10.0 {
                small(pos2(label.right() - 4.0, y + if part > 0.5 { 4.0 } else { -4.0 }), Align2::RIGHT_CENTER, number.to_string(), theme::text_faint());
            }
        }
        ui.interact(label, ui.make_persistent_id("roll-strip-label"), Sense::hover()).on_hover_text(tr("How hard each note is struck. Drag along the bars to draw them; with some notes chosen, only theirs change"));
    }

    /// Dragging along the strip draws the velocities: every note passed over takes the height the pointer was at. It's
    /// put in the song when the button's let go, so a drag is one step to undo.
    fn strip_mouse(&mut self, ui: &mut Ui, rect: Rect, view: View) {
        let response = ui.interact(rect, ui.make_persistent_id("roll-strip"), Sense::click_and_drag());
        let velocity = |y: f32| ((rect.bottom() - y) / (rect.height() - 6.0) * 127.0).round().clamp(1.0, 127.0) as u8;
        if response.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_down(PointerButton::Primary)) {
            let Some(pos) = response.interact_pointer_pos() else { return };
            let before = pos - ui.input(|i| i.pointer.delta());
            let (a, b) = if self.ui.striking.is_none() { (pos, pos) } else if before.x < pos.x { (before, pos) } else { (pos, before) };
            let notes = self.struck_between(view, a.x - rect.left(), b.x - rect.left());
            let mut first = None;
            let striking = self.ui.striking.get_or_insert_default();
            for (note, x) in notes {
                let along = if b.x - a.x < 1.0 { 1.0 } else { ((x + rect.left() - a.x) / (b.x - a.x)).clamp(0.0, 1.0) };
                let new = velocity(a.y + (b.y - a.y) * along);
                striking.insert(note.id, new);
                first = first.or(Some((note.key, new)));
            }
            let tip = velocity(pos.y);
            response.clone().show_tooltip_text(tf!("Velocity {}", tip));
            if let Some((key, new)) = first
                && !self.is_playing()
                && ui.input(|i| i.pointer.primary_pressed())
            {
                self.sound(key, new);
            }
        } else if let Some(striking) = self.ui.striking.take() {
            let last = striking.values().next_back().copied();
            let track = &self.song.tracks[self.track];
            let notes: Vec<(Id, NewNote)> = track.notes.iter().filter_map(|n| striking.get(&n.id).map(|v| (n.id, NewNote { velocity: *v, ..NewNote::from(n) }))).collect();
            self.change_notes(&notes, false);
            // The next note that's added is struck as the last was set.
            self.velocity = last.unwrap_or(self.velocity);
        }
    }

    /// The notes whose bars are between two places across the strip, or near them, and where each bar is. With a
    /// single place, only the nearest.
    fn struck_between(&self, view: View, from: f32, to: f32) -> Vec<(Note, f32)> {
        let offset = self.offset();
        let track = &self.song.tracks[self.track];
        let first = (view.tick(from - REACH).max(0.0) as u64).saturating_sub(offset);
        let last = (view.tick(to + REACH).max(0.0) as u64).saturating_sub(offset);
        let all = track.notes[track.notes.partition_point(|n| n.start.tick < first)..].iter().take_while(|n| n.start.tick <= last);
        let all = all.filter(|n| self.picked.is_empty() || self.picked.contains(&n.id)).map(|n| (*n, view.x((n.start.tick + offset) as f64)));
        if to - from < 1.0 {
            let all: Vec<(Note, f32)> = all.collect();
            let near = |x: f32| (x + 1.0 - to).abs();
            let Some(best) = all.iter().map(|(_, x)| near(*x)).min_by(f32::total_cmp) else { return Vec::new() };
            return all.into_iter().filter(|(_, x)| near(*x) <= best + 0.5).collect();
        }
        all.filter(|(_, x)| *x >= from - 2.0 && *x <= to + 2.0).collect()
    }
}

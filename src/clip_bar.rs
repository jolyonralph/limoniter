//! Choosing a clip of something that plays: a line with a handle at the start and the end of the part kept and a mark
//! where it is now, the two set from where it is, and both as numbers to type. The GIF box uses it, counting in
//! frames, and Make a GIF from a video, counting in seconds. Both ends are part of the clip.

use crate::i18n::tr;
use crate::theme;
use eframe::egui::{self, CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};

/// What the clip is of.
pub struct Scale<'a> {
    /// The last place there is; the first is 0.
    pub end: f64,
    /// The least two places are apart: 1 for frames.
    pub step: f64,
    /// How long what's shown at a place lasts, to take it in when the clip ends with it: nothing for frames, which are
    /// counted whole.
    pub lasts: f64,
    /// A place in words, as it's shown and typed over.
    pub words: &'a dyn Fn(f64) -> String,
    /// What was typed, as a place.
    pub read: &'a dyn Fn(&str) -> Option<f64>,
    /// What the button that keeps everything says.
    pub all: &'static str,
}

impl Scale<'_> {
    fn round(&self, at: f64) -> f64 {
        ((at / self.step).round() * self.step).clamp(0.0, self.end)
    }
}

/// The start put somewhere: past the end, the end goes back to the last there is.
pub fn set_start(clip: &mut (f64, f64), to: f64, end: f64) {
    clip.0 = to;
    if clip.1 < to {
        clip.1 = end;
    }
}

/// The end put somewhere: before the start, the start goes back to the first.
pub fn set_end(clip: &mut (f64, f64), to: f64) {
    clip.1 = to;
    if clip.0 > to {
        clip.0 = 0.0;
    }
}

/// The line across all the room there is. Returns where to go: a press or a drag on the line, or the place a handle is
/// being dragged to, to see it.
pub fn line(ui: &mut Ui, scale: &Scale<'_>, clip: &mut (f64, f64), at: f64) -> Option<f64> {
    const HANDLE: f32 = 9.0;
    let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    // The handles stand outside the part they hold, so both can be taken hold of when it's one frame long.
    let track = Rect::from_min_max(pos2(room.min.x + HANDLE + 2.0, room.min.y + 3.0), pos2(room.max.x - HANDLE - 2.0, room.min.y + 13.0));
    let across = |place: f64| track.min.x + (place / scale.end.max(1e-9)) as f32 * track.width();
    let place = |x: f32| scale.round(f64::from((x - track.min.x) / track.width().max(1.0)) * scale.end);
    let id = ui.scope_id().with("clip-line");
    let mut go = None;

    let pressed = ui.interact(track.expand2(vec2(HANDLE, 3.0)), id.with("at"), Sense::click_and_drag());
    if let Some(pointer) = pressed.interact_pointer_pos().filter(|_| pressed.is_pointer_button_down_on() || pressed.clicked()) {
        go = Some(place(pointer.x));
    }
    crate::access::called(pressed, "Where it is now");

    let grips = |clip: (f64, f64)| {
        let (a, b) = (across(clip.0), across(clip.1));
        [Rect::from_min_max(pos2(a - HANDLE, room.min.y), pos2(a, room.max.y)), Rect::from_min_max(pos2(b, room.min.y), pos2(b + HANDLE, room.max.y))]
    };
    let mut lit = [false; 2];
    for (n, (rect, (name, hint))) in grips(*clip).into_iter().zip([("The clip's start", "Drag to where the clip starts"), ("The clip's end", "Drag to where the clip ends")]).enumerate() {
        let grip = ui.interact(rect.expand(2.0), id.with(n), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        let mut to = None;
        if let Some(pointer) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
            // It's held by its middle, which is half its width from the edge it marks.
            to = Some(place(pointer.x + if n == 0 { HANDLE / 2.0 } else { -HANDLE / 2.0 }));
        }
        if grip.has_focus() {
            let by = ui.input(|i| f64::from(i.num_presses(egui::Key::ArrowRight) as i32 - i.num_presses(egui::Key::ArrowLeft) as i32));
            if by != 0.0 {
                let was = if n == 0 { clip.0 } else { clip.1 };
                to = Some(scale.round(was + by * scale.step));
            }
        }
        if let Some(to) = to {
            // A handle stops at the other.
            let to = if n == 0 { to.min(clip.1) } else { to.max(clip.0) };
            *(if n == 0 { &mut clip.0 } else { &mut clip.1 }) = to;
            go = Some(to);
        }
        lit[n] = grip.hovered() || grip.dragged() || grip.has_focus();
        crate::access::called(grip, name).on_hover_text(tr(hint));
    }

    let painter = ui.painter();
    let visuals = ui.visuals();
    let round = CornerRadius::same(3);
    painter.rect_filled(track, round, visuals.extreme_bg_color);
    painter.rect_stroke(track, round, Stroke::new(1.0, theme::border()), egui::StrokeKind::Inside);
    let part = Rect::from_min_max(pos2(across(clip.0), track.min.y), pos2(across(clip.1), track.max.y));
    painter.rect_filled(part, 0.0, visuals.selection.bg_fill);
    for (n, rect) in grips(*clip).into_iter().enumerate() {
        let style = if lit[n] { &visuals.widgets.hovered } else { &visuals.widgets.inactive };
        let corners = if n == 0 { CornerRadius { nw: 4, sw: 4, ..CornerRadius::ZERO } } else { CornerRadius { ne: 4, se: 4, ..CornerRadius::ZERO } };
        painter.rect(rect, corners, style.bg_fill, Stroke::new(1.0, style.fg_stroke.color), egui::StrokeKind::Inside);
        let middle = rect.center();
        painter.line_segment([middle - vec2(0.0, 5.0), middle + vec2(0.0, 5.0)], Stroke::new(1.5, style.fg_stroke.color));
    }
    let mark = across(at.clamp(0.0, scale.end));
    painter.line_segment([pos2(mark, room.min.y), pos2(mark, track.max.y + 3.0)], Stroke::new(2.0, visuals.strong_text_color()));
    painter.circle_filled(pos2(mark, room.min.y + 8.0), 4.0, visuals.strong_text_color());
    go
}

/// Start and end set where it is now or typed, and all of it back. Returns where to go to see a place typed.
pub fn choices(ui: &mut Ui, scale: &Scale<'_>, clip: &mut (f64, f64), at: f64) -> Option<f64> {
    let mut go = None;
    for n in 0..2 {
        ui.horizontal(|ui| {
            let (label, here, hint) = if n == 0 { ("Start", "Set start here", "Start the clip at what's shown now") } else { ("End", "Set end here", "End the clip with what's shown now, which is kept") };
            ui.label(tr(label));
            let mut value = if n == 0 { clip.0 } else { clip.1 };
            let field = ui.add(egui::DragValue::new(&mut value).range(0.0..=scale.end).speed(scale.step * 0.1).custom_formatter(|v, _| (scale.words)(v)).custom_parser(scale.read));
            let mut set = None;
            if crate::access::called(field, label).changed() {
                set = Some(scale.round(value));
                go = set;
            }
            if ui.button(tr(here)).on_hover_text(tr(hint)).clicked() {
                set = Some(scale.round(if n == 0 { at } else { at + scale.lasts }));
            }
            match set {
                Some(to) if n == 0 => set_start(clip, to, scale.end),
                Some(to) => set_end(clip, to),
                None => {}
            }
            if n == 1 && ui.add_enabled(*clip != (0.0, scale.end), egui::Button::new(tr(scale.all))).clicked() {
                *clip = (0.0, scale.end);
            }
        });
    }
    go
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_past_the_end_lets_the_end_go_and_the_other_way_round() {
        let mut clip = (2.0, 5.0);
        set_start(&mut clip, 7.0, 9.0);
        assert_eq!(clip, (7.0, 9.0));
        set_end(&mut clip, 3.0);
        assert_eq!(clip, (0.0, 3.0));
        set_start(&mut clip, 3.0, 9.0);
        assert_eq!(clip, (3.0, 3.0), "one frame is a clip");
    }

    /// The line drawn 418 wide with the pointer pressed at one place and moved to another: the clip, and where to go.
    fn dragged(clip: (f64, f64), from: f32, to: f32) -> ((f64, f64), Option<f64>) {
        let ctx = egui::Context::default();
        let mut clip = clip;
        let mut go = None;
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let y = 20.0;
        for events in [vec![], vec![egui::Event::PointerMoved(pos2(from, y))], vec![button(pos2(from, y), true)], vec![egui::Event::PointerMoved(pos2(to, y))], vec![egui::Event::PointerMoved(pos2(to, y))]] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(422.0, 100.0))), events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                let scale = Scale { end: 10.0, step: 1.0, lasts: 0.0, words: &|v| v.to_string(), read: &|t| t.parse().ok(), all: "All" };
                let mut room = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(0.0, 0.0), vec2(422.0, 40.0))));
                go = line(&mut room, &scale, &mut clip, 4.0).or(go);
            })
            .textures_delta
            .clear();
        }
        (clip, go)
    }

    #[test]
    fn the_handles_are_dragged_to_whole_frames_and_stop_at_each_other() {
        // The track is 400 wide from 11, so a frame is 40.
        let (start, end) = (11.0 + 2.0 * 40.0 - 4.5, 11.0 + 6.0 * 40.0 + 4.5);
        assert_eq!(dragged((2.0, 6.0), start, start + 83.0), ((4.0, 6.0), Some(4.0)));
        assert_eq!(dragged((2.0, 6.0), start, 400.0), ((6.0, 6.0), Some(6.0)), "no further than the end");
        assert_eq!(dragged((2.0, 6.0), end, 421.0), ((2.0, 10.0), Some(10.0)));
        assert_eq!(dragged((2.0, 6.0), end, 20.0), ((2.0, 2.0), Some(2.0)));
    }
}

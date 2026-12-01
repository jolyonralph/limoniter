//! A magnifying glass over a converted picture: while the pointer is over it, the pointer becomes a magnifier and a box
//! beside it shows the pixels under it, each several screen pixels across, so that a dither can be looked at closely.

use eframe::egui::{self, Color32, Pos2, Rect, Response, Stroke, TextureId, Ui, pos2, vec2};

/// How many screen pixels tall each of the picture's pixels is in the glass.
pub const ZOOM: f32 = 4.0;
/// How much of the picture the glass shows, in its own pixels (before the pixels' shape).
const ACROSS: f32 = 64.0;
const DOWN: f32 = 48.0;

/// The part of the picture (as 0 to 1 of its width and height) the glass shows with the pointer at `at`, kept inside
/// the picture; and the pixel under the pointer, as the same.
pub fn view(rect: Rect, size: [usize; 2], at: Pos2) -> (Rect, Rect) {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let x = ((at.x - rect.min.x) / rect.width() * w).clamp(0.0, w - 1.0).floor();
    let y = ((at.y - rect.min.y) / rect.height() * h).clamp(0.0, h - 1.0).floor();
    let across = ACROSS.min(w);
    let down = DOWN.min(h);
    let left = (x + 0.5 - across / 2.0).round().clamp(0.0, w - across);
    let top = (y + 0.5 - down / 2.0).round().clamp(0.0, h - down);
    let part = Rect::from_min_size(pos2(left / w, top / h), vec2(across / w, down / h));
    let pixel = Rect::from_min_size(pos2(x / w, y / h), vec2(1.0 / w, 1.0 / h));
    (part, pixel)
}

/// Shows the glass while the pointer is over `response`, a picture `size` pixels large drawn from `texture` into
/// `rect` (at whatever shape its pixels have there).
pub fn over(ui: &Ui, response: &Response, texture: TextureId, size: [usize; 2], rect: Rect) {
    let Some(at) = response.hover_pos().filter(|p| rect.contains(*p)) else { return };
    if size[0] == 0 || size[1] == 0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let ctx = ui.ctx().clone();
    ctx.set_cursor_icon(egui::CursorIcon::ZoomIn);
    let (part, pixel) = view(rect, size, at);
    // The pixels' own shape, as the picture is shown.
    let shape = (rect.width() / size[0] as f32) / (rect.height() / size[1] as f32);
    let glass = vec2(part.width() * size[0] as f32 * ZOOM * shape, part.height() * size[1] as f32 * ZOOM);
    let to_screen = |uv: Pos2| pos2(rect.min.x + uv.x * rect.width(), rect.min.y + uv.y * rect.height());
    // Where on the picture the glass is looking.
    ui.painter().rect_stroke(Rect::from_min_max(to_screen(part.min), to_screen(part.max)), 0.0, Stroke::new(1.0, Color32::from_white_alpha(160)), egui::StrokeKind::Outside);
    // Beside the pointer, on whichever side has room.
    let screen = ctx.content_rect();
    let gap = 24.0;
    let mut place = at + vec2(gap, gap);
    if place.x + glass.x + 12.0 > screen.max.x {
        place.x = at.x - gap - glass.x - 12.0;
    }
    if place.y + glass.y + 12.0 > screen.max.y {
        place.y = at.y - gap - glass.y - 12.0;
    }
    egui::Area::new(response.id.with("loupe")).order(egui::Order::Tooltip).fixed_pos(place.max(screen.min)).interactable(false).show(&ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(4.0).show(ui, |ui| {
            let (inside, _) = ui.allocate_exact_size(glass, egui::Sense::hover());
            ui.painter().image(texture, inside, part, Color32::WHITE);
            // The pixel under the pointer, outlined.
            let at_glass = |uv: Pos2| pos2(inside.min.x + (uv.x - part.min.x) / part.width() * inside.width(), inside.min.y + (uv.y - part.min.y) / part.height() * inside.height());
            let mark = Rect::from_min_max(at_glass(pixel.min), at_glass(pixel.max));
            ui.painter().rect_stroke(mark, 0.0, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
            ui.painter().rect_stroke(mark.expand(1.0), 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glass_stays_inside_the_picture_and_marks_the_pixel_under_the_pointer() {
        let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(640.0, 512.0));
        // A 320 by 256 picture shown twice its size: the pointer in the middle.
        let (part, pixel) = view(rect, [320, 256], pos2(420.0, 306.0));
        assert_eq!(pixel.min, pos2(160.0 / 320.0, 128.0 / 256.0));
        assert!((part.width() - 64.0 / 320.0).abs() < 1e-6 && (part.height() - 48.0 / 256.0).abs() < 1e-6);
        assert!(part.contains(pixel.center()));
        // In a corner, the glass is held at the picture's edge.
        let (part, pixel) = view(rect, [320, 256], pos2(100.5, 50.5));
        assert_eq!(part.min, pos2(0.0, 0.0));
        assert_eq!(pixel.min, pos2(0.0, 0.0));
        let (part, _) = view(rect, [320, 256], pos2(739.0, 561.0));
        assert!((part.max.x - 1.0).abs() < 1e-6 && (part.max.y - 1.0).abs() < 1e-6);
        // A picture smaller than the glass is shown whole.
        let (part, _) = view(rect, [16, 8], pos2(300.0, 300.0));
        assert_eq!(part, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
    }
}

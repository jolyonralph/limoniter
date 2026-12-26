//! A picture in the preview turned by quarters. Only how it's drawn changes, by which corner of the texture goes where,
//! so it costs nothing and moving pictures turn as they play; its pixels are turned when it's saved as a PNG.

use crate::i18n::tr;
use crate::pictures::Picture;
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, TextureId, Ui, Vec2, pos2, vec2};

/// How many quarters clockwise, 0 to 3.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn(u8);

impl Turn {
    pub fn clockwise(self) -> Turn {
        Turn((self.0 + 1) % 4)
    }

    pub fn anticlockwise(self) -> Turn {
        Turn((self.0 + 3) % 4)
    }

    /// So many quarters clockwise.
    pub fn quarters(n: usize) -> Turn {
        Turn((n % 4) as u8)
    }

    /// On its side, so its width and height change places.
    fn on_its_side(self) -> bool {
        self.0 % 2 == 1
    }

    /// The size of a picture once it's turned.
    pub fn size(self, size: Vec2) -> Vec2 {
        if self.on_its_side() { vec2(size.y, size.x) } else { size }
    }

    /// The place in the picture that's seen at a place in it turned, both from 0 to 1.
    fn from(self, at: Pos2) -> Pos2 {
        match self.0 {
            1 => pos2(at.y, 1.0 - at.x),
            2 => pos2(1.0 - at.x, 1.0 - at.y),
            3 => pos2(1.0 - at.y, at.x),
            _ => at,
        }
    }

    /// Draws a texture, turned, to fill `rect`.
    pub fn paint(self, painter: &egui::Painter, texture: TextureId, rect: Rect) {
        let mut mesh = Mesh::with_texture(texture);
        mesh.add_rect_with_uv(rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        for v in &mut mesh.vertices {
            v.uv = self.from(v.uv);
        }
        painter.add(mesh);
    }

    /// The picture with its pixels turned.
    pub fn of(self, picture: Picture) -> Picture {
        // The same turns as EXIF's numbers for them.
        let mut turned = match self.0 {
            1 => crate::image_strip::orient(&picture, 6),
            2 => crate::image_strip::orient(&picture, 3),
            3 => crate::image_strip::orient(&picture, 8),
            _ => return picture,
        };
        if self.on_its_side() {
            // Wide pixels are tall ones on their side.
            turned.aspect = 1.0 / picture.aspect;
        }
        turned
    }

    /// The two buttons.
    pub fn buttons(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;
        if crate::access::called(ui.button("\u{21BA} 90\u{B0}"), "Turn anticlockwise").on_hover_text(tr("Turn the picture a quarter anticlockwise. The file isn't changed")).clicked() {
            *self = self.anticlockwise();
        }
        if crate::access::called(ui.button("\u{21BB} 90\u{B0}"), "Turn clockwise").on_hover_text(tr("Turn the picture a quarter clockwise. The file isn't changed")).clicked() {
            *self = self.clockwise();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_drawn_is_whats_saved() {
        // Every pixel its own number.
        let (w, h) = (3, 2);
        let rgba = (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        let picture = Picture { width: w, height: h, rgba, aspect: 0.5, info: Vec::new(), cycling: None };
        for n in 0..4 {
            let turn = Turn::quarters(n);
            let saved = turn.of(picture.clone());
            assert_eq!(turn.size(vec2(3.0, 2.0)), vec2(saved.width as f32, saved.height as f32));
            assert_eq!(saved.aspect, if n % 2 == 1 { 2.0 } else { 0.5 });
            for y in 0..saved.height {
                for x in 0..saved.width {
                    let at = turn.from(pos2((x as f32 + 0.5) / saved.width as f32, (y as f32 + 0.5) / saved.height as f32));
                    let (sx, sy) = ((at.x * w as f32) as usize, (at.y * h as f32) as usize);
                    assert_eq!(saved.rgba[(y * saved.width + x) * 4] as usize, sy * w + sx, "{n}: {x},{y}");
                }
            }
        }
        // Clockwise puts the bottom left at the top left.
        assert_eq!(Turn::default().clockwise().of(picture.clone()).rgba[0], 3);
        assert_eq!(Turn::default().anticlockwise().of(picture).rgba[0], 2);
    }

    #[test]
    fn four_quarters_are_none_and_each_way_undoes_the_other() {
        let mut turn = Turn::default();
        (0..4).for_each(|_| turn = turn.clockwise());
        assert_eq!(turn, Turn::default());
        assert_eq!(turn.clockwise().anticlockwise(), turn);
        assert_eq!(turn.anticlockwise(), Turn::quarters(3));
    }
}

//! The top of the About box, as an 80s demo would have it: the logo in the middle of a black screen, copper bars
//! bouncing behind it, and a sine scroller along the bottom carrying the line that says what Limoniter is.
//!
//! The copper bars are drawn as an Amiga's copper makes them, a line at a time, each line one colour, shaded from
//! dark at a bar's edges to a white-hot middle. Each bar swings on its own sine, a step behind the one before.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

/// The screen's height in points; it takes the About box's whole width.
const HEIGHT: f32 = 190.0;
/// The copper bars' colours, as the classic ones went: red, orange, yellow, green, cyan, blue, magenta.
const BARS: [(u8, u8, u8); 7] = [(255, 40, 40), (255, 140, 0), (255, 230, 40), (60, 230, 60), (40, 220, 230), (60, 100, 255), (230, 60, 230)];
/// Each bar's height, in lines of 2 points (the Amiga's low-resolution lines, as the About box draws them).
const BAR_LINES: usize = 9;
const LINE: f32 = 2.0;

/// Draws the screen, and asks for the next frame while it's shown. Faded towards black by `dim` (0 not at all, 1 all
/// the way), as the usual intro goes when S A E is typed.
pub fn show_dimmed(ui: &mut Ui, message: &str, dim: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, Color32::BLACK);
    // Time from when the box was opened, so every opening starts the same: bars from the top and the message
    // scrolling in from the right. A gap of more than a moment since the last frame drawn means it was just opened.
    let now = ui.input(|input| input.time);
    let id = egui::Id::unique("about-demo-clock");
    let (mut opened, last) = ui.ctx().data(|d| d.get_temp::<(f64, f64)>(id)).unwrap_or((now, f64::NEG_INFINITY));
    if now - last > 0.5 {
        opened = now;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, (opened, now)));
    let time = (now - opened) as f32;

    // The copper bars, the last drawn over the others, swinging through the top of the screen behind the logo.
    let swing_top = rect.top() + 8.0;
    let swing = 120.0 - BAR_LINES as f32 * LINE;
    for (index, (red, green, blue)) in BARS.iter().enumerate() {
        let phase = time * 1.7 - index as f32 * 0.42;
        let top = swing_top + swing * (0.5 + 0.5 * phase.sin());
        for line in 0..BAR_LINES {
            let middle = (BAR_LINES - 1) as f32 / 2.0;
            let light = 1.0 - (line as f32 - middle).abs() / (middle + 1.0);
            // Shaded towards black at the edges, and towards white in the middle line, as copper bars are.
            let white = if (line as f32 - middle).abs() < 0.5 { 0.55 } else { 0.0 };
            let shade = |c: u8| (c as f32 * (0.18 + 0.82 * light) * (1.0 - white) + 255.0 * white) as u8;
            let y = top + line as f32 * LINE;
            painter.rect_filled(Rect::from_min_max(Pos2::new(rect.left(), y), Pos2::new(rect.right(), y + LINE)), 0.0, Color32::from_rgb(shade(*red), shade(*green), shade(*blue)));
        }
    }

    // The logo, in the middle of the bars.
    let logo_middle = Pos2::new(rect.center().x, rect.top() + 72.0);
    match logo(ui.ctx()) {
        Some(logo) => {
            let size = logo.size_vec2();
            let width = (rect.width() - 40.0).min(500.0);
            let shown = Vec2::new(width, width * size.y / size.x);
            painter.image(logo.id(), Rect::from_center_size(logo_middle, shown), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            painter.text(logo_middle, egui::Align2::CENTER_CENTER, "LIMONITER", FontId::proportional(48.0), Color32::from_rgb(255, 170, 30));
        }
    }

    // The scroller, as demos did it: the message drawn once in the gold font, then each narrow vertical strip of it
    // put where the sine wave is at that point of the screen, so every letter bends round the wave.
    match scroller(ui.ctx(), message) {
        Some((pieces, width)) => {
            let scale = 0.5; // the font's 64-pixel cells shown 32 points high
            let shown_width = width as f32 * scale;
            let travelled = (time * 95.0) % (shown_width + rect.width());
            let start = rect.right() - travelled;
            let height = FONT_CELL as f32 * scale;
            let top = rect.bottom() - height - 18.0;
            // The message is in pieces no wider than the graphics card takes, each with its own pair of meshes.
            let piece_width = PIECE as f32 * scale;
            let mut shadows: Vec<egui::Mesh> = pieces.iter().map(|t| egui::Mesh::with_texture(t.id())).collect();
            let mut letters: Vec<egui::Mesh> = pieces.iter().map(|t| egui::Mesh::with_texture(t.id())).collect();
            let mut x = rect.left().max(start);
            while x < rect.right().min(start + shown_width) {
                let y = top + 9.0 * (x * 0.021 + time * 3.2).sin();
                let end = (x + STRIP).min(start + shown_width);
                // A strip that crosses from one piece to the next is drawn in two parts.
                let mut from = x;
                while from < end {
                    let index = (((from - start) / piece_width) as usize).min(pieces.len() - 1);
                    let piece_left = start + index as f32 * piece_width;
                    let piece_shown = (shown_width - index as f32 * piece_width).min(piece_width);
                    let to = end.min(piece_left + piece_shown);
                    let uv = Rect::from_min_max(Pos2::new((from - piece_left) / piece_shown, 0.0), Pos2::new(((to - piece_left) / piece_shown).min(1.0), 1.0));
                    let strip = Rect::from_min_max(Pos2::new(from, y), Pos2::new(to, y + height));
                    shadows[index].add_rect_with_uv(strip.translate(Vec2::new(3.0, 3.0)), uv, Color32::from_black_alpha(170));
                    letters[index].add_rect_with_uv(strip, uv, Color32::WHITE);
                    if to <= from {
                        break;
                    }
                    from = to;
                }
                x += STRIP;
            }
            for mesh in shadows.into_iter().chain(letters) {
                painter.add(mesh);
            }
        }
        None => {
            let font = FontId::monospace(20.0);
            let x = rect.right() - (time * 95.0) % (rect.width() * 4.0);
            painter.text(Pos2::new(x, rect.bottom() - 28.0), egui::Align2::LEFT_CENTER, message, font, Color32::from_rgb(255, 190, 60));
        }
    }
    if dim > 0.0 {
        painter.rect_filled(rect, 6.0, Color32::from_black_alpha((dim.min(1.0) * 255.0) as u8));
    }
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, Color32::from_gray(40)), egui::StrokeKind::Inside);
    ui.ctx().request_repaint();
}

/// The gold font: 64-pixel cells, sixteen to a row, holding these characters in this order.
pub(crate) const FONT_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789./+!?-,";
pub(crate) const FONT_CELL: usize = 64;
/// How wide each strip of the scroller is, in points: narrow enough that the letters curve smoothly.
pub(crate) const STRIP: f32 = 2.0;

/// A letter the font hasn't got, as the nearest one it has: accents dropped (é is e), so other languages' messages
/// scroll too. None for a space or anything else.
pub(crate) fn in_font(c: char) -> Option<char> {
    if FONT_CHARS.contains(c) || c == '\'' {
        return Some(c);
    }
    let plain = match c {
        'À'..='Å' => 'A',
        'à'..='å' => 'a',
        'Ç' => 'C',
        'ç' => 'c',
        'È'..='Ë' => 'E',
        'è'..='ë' => 'e',
        'Ì'..='Ï' => 'I',
        'ì'..='ï' => 'i',
        'Ñ' => 'N',
        'ñ' => 'n',
        'Ò'..='Ö' | 'Ø' => 'O',
        'ò'..='ö' | 'ø' => 'o',
        'Ù'..='Ü' => 'U',
        'ù'..='ü' => 'u',
        'Ý' => 'Y',
        'ý' | 'ÿ' => 'y',
        'ß' => 's',
        // An apostrophe is the comma raised to the top of the letters (see `message_pixels`).
        '\'' | '\u{2019}' | '\u{2018}' => '\'',
        ';' | ':' => ',',
        _ => return None,
    };
    Some(plain)
}

/// Pixels of an RGBA picture made from a PNG in the program, or None if it isn't one.
pub(crate) fn rgba_png(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(frame.buffer_size());
    (frame.color_type == png::ColorType::Rgba).then_some((frame.width as usize, frame.height as usize, rgba))
}

/// The message drawn in the gold font, each letter as wide as its own pixels with a little space after: the pixels,
/// and how wide they are.
#[cfg(test)]
pub(crate) fn message_pixels(message: &str) -> Option<(usize, Vec<u8>)> {
    message_pixels_styled(message, false)
}

/// As `message_pixels`; with `stacked_colon` a colon is the full stop twice, one above the other (not the comma).
pub(crate) fn message_pixels_styled(message: &str, stacked_colon: bool) -> Option<(usize, Vec<u8>)> {
    let (font_width, _, font) = rgba_png(include_bytes!("../data/about-font.png"))?;
    let per_row = font_width / FONT_CELL;
    let alpha = |x: usize, y: usize| font[(y * font_width + x) * 4 + 3];
    let cell = |c: char| -> Option<(usize, usize)> {
        let index = FONT_CHARS.chars().position(|f| f == c)?;
        Some(((index % per_row) * FONT_CELL, (index / per_row) * FONT_CELL))
    };
    // The first and last rows of a cell that have something in them.
    let rows_used = |(cx, cy): (usize, usize)| -> Option<(usize, usize)> {
        let used: Vec<usize> = (0..FONT_CELL).filter(|&y| (0..FONT_CELL).any(|x| alpha(cx + x, cy + y) > 16)).collect();
        Some((*used.first()?, *used.last()?))
    };
    // The font has no apostrophe, so the comma stands in for it, moved up until its top is level with the capitals'.
    let raise = match (cell(',').and_then(rows_used), cell('A').and_then(rows_used)) {
        (Some((comma_top, _)), Some((capital_top, _))) => comma_top.saturating_sub(capital_top),
        _ => 0,
    };
    // Each character's columns that have something in them, and how far it's moved up.
    let glyph = |c: char| -> Option<(usize, usize, usize, usize)> {
        let (cx, cy) = cell(if c == '\'' { ',' } else { c })?;
        let used: Vec<usize> = (0..FONT_CELL).filter(|&x| (0..FONT_CELL).any(|y| alpha(cx + x, cy + y) > 16)).collect();
        Some((cx + *used.first()?, cy, used.last()? - used.first()? + 1, if c == '\'' { raise } else { 0 }))
    };
    const GAP: usize = 1;
    const SPACE: usize = 24;
    // How far the upper dot of a stacked colon is raised: just under half the capitals' height.
    let colon_lift = cell('A').and_then(rows_used).map_or(0, |(top, bottom)| (bottom - top) * 45 / 100);
    let pieces: Vec<Option<(usize, usize, usize, usize)>> = message.chars().map(|c| if stacked_colon && c == ':' { glyph('.') } else { in_font(c).and_then(glyph) }).collect();
    let colons: Vec<bool> = message.chars().map(|c| stacked_colon && c == ':').collect();
    let width: usize = pieces.iter().map(|piece| piece.map_or(SPACE, |(_, _, w, _)| w + GAP)).sum::<usize>().max(1);
    let mut pixels = vec![0u8; width * FONT_CELL * 4];
    let mut x = 0;
    for (piece, colon) in pieces.into_iter().zip(colons) {
        match piece {
            Some((gx, gy, w, up)) => {
                for lift in if colon { vec![up, up + colon_lift] } else { vec![up] } {
                    for row in lift..FONT_CELL {
                        let from = ((gy + row) * font_width + gx) * 4;
                        let to = ((row - lift) * width + x) * 4;
                        // Over what's there, so the two dots of a colon don't wipe one another.
                        for k in 0..w {
                            if font[from + k * 4 + 3] > 0 || lift == up {
                                pixels[to + k * 4..to + k * 4 + 4].copy_from_slice(&font[from + k * 4..from + k * 4 + 4]);
                            }
                        }
                    }
                }
                x += w + GAP;
            }
            None => x += SPACE,
        }
    }
    Some((width, pixels))
}

/// How many pixels wide each piece of the scroller's message is: within the smallest texture any graphics card
/// takes, as the whole message (13,000 pixels in English) isn't.
pub(crate) const PIECE: usize = 2048;

/// The scroller's message as textures, a piece of it each, made again only when the message changes (a new
/// language), with the whole message's width in pixels.
pub(crate) fn scroller(ctx: &egui::Context, message: &str) -> Option<(Vec<egui::TextureHandle>, usize)> {
    scroller_styled(ctx, message, false)
}

/// As `scroller`, with `stacked_colon` as for `message_pixels_styled`.
pub(crate) fn scroller_styled(ctx: &egui::Context, message: &str, stacked_colon: bool) -> Option<(Vec<egui::TextureHandle>, usize)> {
    let id = egui::Id::unique("about-demo-scroller");
    if let Some((_, pieces, width)) = ctx.data(|d| d.get_temp::<(String, Vec<egui::TextureHandle>, usize)>(id)).filter(|(made_for, _, _)| made_for == message) {
        return Some((pieces, width));
    }
    let (width, pixels) = message_pixels_styled(message, stacked_colon)?;
    let pieces: Vec<egui::TextureHandle> = (0..width.div_ceil(PIECE))
        .map(|n| {
            let left = n * PIECE;
            let wide = (width - left).min(PIECE);
            let rgba: Vec<u8> = (0..FONT_CELL).flat_map(|row| pixels[(row * width + left) * 4..(row * width + left + wide) * 4].iter().copied()).collect();
            let image = egui::ColorImage::from_rgba_unmultiplied([wide, FONT_CELL], &rgba);
            ctx.load_texture(format!("about-demo-scroller-{n}"), image, egui::TextureOptions::LINEAR)
        })
        .collect();
    ctx.data_mut(|d| d.insert_temp(id, (message.to_string(), pieces.clone(), width)));
    Some((pieces, width))
}

/// The logo as a texture, made once.
fn logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("about-demo-logo");
    if let Some(logo) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(logo);
    }
    let (width, height, rgba) = rgba_png(include_bytes!("../data/about-demo-logo.png"))?;
    let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
    let logo = ctx.load_texture("about-demo-logo", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, logo.clone()));
    Some(logo)
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    /// The logo is a picture with transparency that decodes, so the About box never falls back to plain text.
    #[test]
    fn the_logo_decodes() {
        let ctx = egui::Context::default();
        let logo = super::logo(&ctx).expect("the logo decodes");
        assert!(logo.size()[0] > logo.size()[1] * 3, "a wide logo");
    }

    /// The message is cut into pieces no wider than the smallest texture a graphics card takes, which together hold
    /// every column of it.
    #[test]
    fn the_scroller_is_in_pieces_a_graphics_card_takes() {
        let ctx = egui::Context::default();
        let message = "Limoniter is a text editor for every kind of file, old and new. ".repeat(4);
        let (pieces, width) = super::scroller(&ctx, &message).expect("the font decodes");
        assert!(width > super::PIECE, "a long message: {width}");
        assert_eq!(pieces.len(), width.div_ceil(super::PIECE));
        assert!(pieces.iter().all(|p| p.size()[0] <= super::PIECE && p.size()[1] == super::FONT_CELL));
        assert_eq!(pieces.iter().map(|p| p.size()[0]).sum::<usize>(), width);
    }

    /// The gold font has every letter it says, each with pixels in its cell, and a message (accents and all) is
    /// drawn in it with spaces as gaps.
    #[test]
    fn the_scroller_font_draws_messages() {
        for c in super::FONT_CHARS.chars() {
            let (width, _) = super::message_pixels(&c.to_string()).expect("the font decodes");
            assert!(width > super::FONT_CELL / 8 && width < super::FONT_CELL + 8, "{c} is {width} wide");
        }
        let (one, _) = super::message_pixels("I").unwrap();
        let (wide, _) = super::message_pixels("W").unwrap();
        assert!(wide > one, "letters are as wide as they are");
        let (spaced, _) = super::message_pixels("A B").unwrap();
        let (close, _) = super::message_pixels("AB").unwrap();
        assert!(spaced > close);
        assert_eq!(super::in_font('é'), Some('e'));
        assert_eq!(super::in_font('Ü'), Some('U'));
        assert_eq!(super::in_font(' '), None);
        // An apostrophe is the comma, raised: its pixels are in the top half of the line, a comma's in the bottom.
        assert_eq!(super::in_font('\u{2019}'), Some('\''));
        let lit_rows = |text: &str| {
            let (width, pixels) = super::message_pixels(text).unwrap();
            (0..super::FONT_CELL).filter(|&y| (0..width).any(|x| pixels[(y * width + x) * 4 + 3] > 16)).collect::<Vec<_>>()
        };
        let (apostrophe, comma) = (lit_rows("'"), lit_rows(","));
        assert!(!apostrophe.is_empty() && apostrophe.len() == comma.len());
        assert!(apostrophe[0] < super::FONT_CELL / 2 && comma[0] >= super::FONT_CELL / 2, "{apostrophe:?} {comma:?}");
    }
}

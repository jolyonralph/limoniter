use super::*;
use crate::paper_read::Font;

/// A white page, as a grey picture.
pub(crate) fn blank(width: u32, height: u32) -> Grey {
    Grey { width, height, pixels: vec![255; (width * height) as usize] }
}

/// Draws a listing the way a printer with square dots does: each character from the Spectrum's font, a dot being
/// `dot` pixels square, the rows `13 * dot / 8 * 8` pixels apart, `advance` giving each character's width in dots
/// (8 for a fixed-width listing). Returns the width and height drawn, in pixels.
pub(crate) fn draw_text(page: &mut Grey, font: &Font, left: usize, top: usize, rows: &[String], dot: usize, advance: &dyn Fn(char, usize) -> usize) -> (usize, usize) {
    let pitch = 13 * dot;
    let mut widest = 0;
    for (r, row) in rows.iter().enumerate() {
        let mut x = left;
        for (position, ch) in row.chars().enumerate() {
            if let Some(glyph) = font.glyphs.iter().find(|g| g.ch == ch && g.learnt.is_none()) {
                for (gy, bits) in glyph.bits.iter().enumerate() {
                    for gx in 0..8 {
                        if bits & (0x80 >> gx) != 0 {
                            for py in 0..dot {
                                for px in 0..dot {
                                    let (x, y) = (x + gx * dot + px, top + r * pitch + 2 * dot + gy * dot + py);
                                    if x < page.width as usize && y < page.height as usize {
                                        page.pixels[y * page.width as usize + x] = 30;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            x += advance(ch, position + r) * dot;
        }
        widest = widest.max(x - left);
    }
    (widest, rows.len() * pitch)
}

/// Program-like rows, `width` characters across, made the same way each time.
pub(crate) fn program_rows(count: usize, width: usize, seed: usize) -> Vec<String> {
    let words = ["PRINT", "LET", "FOR", "NEXT", "IF", "THEN", "GO TO", "READ", "DATA", "REM", "INPUT", "BORDER 0", "PAPER 7", "CLS", "RETURN"];
    (0..count)
        .map(|n| {
            let number = 10 * (n + 1);
            let body = format!("{} {}{}", words[(n * 7 + seed) % words.len()], (b'a' + ((n * 3 + seed) % 26) as u8) as char, (n * 11 + seed) % 97);
            // Listings fill their rows: a statement and a remark after it.
            let remark = format!(" : REM {}{}", words[(n * 5 + seed + 3) % words.len()].to_lowercase(), "xqzk".repeat(4));
            let row = format!("{number:>4} {body}{remark}");
            row.chars().take(width).collect()
        })
        .collect()
}

/// The width of a letter in a proportional face, in dots: narrow ones, wide ones and everything between, as type is set.
pub(crate) fn proportional(c: char, position: usize) -> usize {
    match c {
        'i' | 'l' | 'j' | ' ' | 't' | 'r' | 'f' | '1' => 3 + position % 2,
        'm' | 'w' => 10 + position % 3,
        _ => 5 + (c as usize * 7 + position * 13) % 6,
    }
}

fn page_with_listing_and_text() -> (Grey, [usize; 4], [usize; 4]) {
    let font = Font::spectrum();
    let mut page = blank(970, 1372);
    let rows = program_rows(22, 32, 3);
    let (w, h) = draw_text(&mut page, &font, 100, 120, &rows, 1, &|_, _| 8);
    let listing = [100, 120, 100 + w, 120 + h];
    // Body text: the same letters, each its own width, as a proportional typeface would set them.
    let text: Vec<String> = (0..24).map(|n| format!("the quick brown fox number {n} jumps over the lazy dog and then it runs away from here")).collect();
    let (w2, h2) = draw_text(&mut page, &font, 520, 700, &text, 1, &proportional);
    (page, listing, [520, 700, 520 + w2.min(300), 700 + h2])
}

fn overlaps(block: &Block, rect: [usize; 4], page: &Grey) -> bool {
    let b = [block.rect[0] * page.width as f32, block.rect[1] * page.height as f32, block.rect[2] * page.width as f32, block.rect[3] * page.height as f32];
    b[0] < rect[2] as f32 && b[2] > rect[0] as f32 && b[1] < rect[3] as f32 && b[3] > rect[1] as f32
}

#[test]
fn a_listing_is_found_and_the_text_beside_it_isnt() {
    let (page, listing, text) = page_with_listing_and_text();
    let blocks = prescan(&page);
    assert!(blocks.iter().any(|b| overlaps(b, listing, &page)), "the listing wasn't found: {blocks:?}");
    assert!(!blocks.iter().any(|b| overlaps(b, text, &page)), "body text was taken for a listing: {blocks:?}");
    // The block hugs the listing: not much bigger than it, and with most of it inside.
    let found = blocks.iter().find(|b| overlaps(b, listing, &page)).unwrap();
    let (left, top, right, bottom) = (found.rect[0] * 970.0, found.rect[1] * 1372.0, found.rect[2] * 970.0, found.rect[3] * 1372.0);
    assert!(left > listing[0] as f32 - 40.0 && top > listing[1] as f32 - 40.0 && right < listing[2] as f32 + 40.0 && bottom < listing[3] as f32 + 40.0, "{left} {top} {right} {bottom} vs {listing:?}");
    assert!(right - left > 0.8 * (listing[2] - listing[0]) as f32 && bottom - top > 0.8 * (listing[3] - listing[1]) as f32);
}

#[test]
fn a_blank_page_and_a_page_of_text_have_no_listings() {
    assert!(prescan(&blank(970, 1372)).is_empty());
    let font = Font::spectrum();
    let mut page = blank(970, 1372);
    let text: Vec<String> = (0..60).map(|n| format!("it was a bright cold day in april number {n} and the clocks were striking thirteen")).collect();
    draw_text(&mut page, &font, 100, 100, &text, 1, &proportional);
    assert!(prescan(&page).is_empty(), "{:?}", prescan(&page));
}

#[test]
fn two_listings_side_by_side_are_cut_into_columns() {
    let font = Font::spectrum();
    let mut page = blank(970, 1372);
    let a = program_rows(30, 32, 1);
    let b = program_rows(30, 32, 5);
    draw_text(&mut page, &font, 100, 120, &a, 1, &|_, _| 8);
    draw_text(&mut page, &font, 356, 120, &b, 1, &|_, _| 8);
    let blocks = prescan(&page);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert!(blocks[0].rect[0] < blocks[1].rect[0], "left to right");
    assert!((blocks[0].rect[2] - blocks[1].rect[0]).abs() < 0.03, "they meet in the middle");
}

#[test]
fn blocks_are_given_top_to_bottom_and_left_to_right_within_a_row() {
    let font = Font::spectrum();
    let mut page = blank(970, 1372);
    draw_text(&mut page, &font, 100, 700, &program_rows(20, 32, 2), 1, &|_, _| 8);
    draw_text(&mut page, &font, 600, 110, &program_rows(20, 32, 4), 1, &|_, _| 8);
    draw_text(&mut page, &font, 100, 120, &program_rows(20, 32, 6), 1, &|_, _| 8);
    let blocks = prescan(&page);
    assert_eq!(blocks.len(), 3, "{blocks:?}");
    assert!(blocks[0].rect[0] < blocks[1].rect[0] && blocks[1].rect[1] < blocks[2].rect[1]);
}

/// The magazine scan (`LIMONITER_PAPER`), page 57: its two-column box and its three-column box are found.
#[test]
#[ignore]
fn page_57_of_the_magazine_has_its_listings() {
    let Ok(path) = std::env::var("LIMONITER_PAPER") else { return };
    let pdf = crate::pdf_read::PdfFile::open(std::fs::read(path).unwrap()).unwrap();
    for page in [55usize, 56] {
        let image = pdf.render(page, 198.0).unwrap();
        let grey = Grey::from_rgb(image.width, image.height, &image.rgb);
        let started = std::time::Instant::now();
        let blocks = prescan(&grey);
        eprintln!("page {} ({} ms): {} blocks", page + 1, started.elapsed().as_millis(), blocks.len());
        for b in &blocks {
            eprintln!("  {:?} -> pixels {:?}", b.rect, [b.rect[0] * grey.width as f32, b.rect[1] * grey.height as f32, b.rect[2] * grey.width as f32, b.rect[3] * grey.height as f32]);
        }
    }
}

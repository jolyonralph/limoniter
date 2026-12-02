//! A picture out as SVG or PDF, for the pictures that are going on a web page or on paper.
//!
//! SVG: each colour's pixels as rectangles, runs along a row joined and rows with the same run joined down, drawn with
//! `shape-rendering="crispEdges"` so the pixels stay square-edged however large it is shown. The pixel's shape is kept:
//! a picture of tall or wide pixels (the Amiga's, the ST's) is as wide as it looked on its own screen.
//!
//! PDF: the picture as an image on one page (through `pdf`, which makes the file, packs the image and keeps its
//! transparency), on A4 or Letter paper with a margin, or on a page of the picture's own size at the dots an inch
//! the person gives.

use super::flatten;
use super::page::Page;
use crate::i18n::tr;
use std::collections::HashMap;
use std::fmt::Write;

/// One rectangle of one colour, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub colour: [u8; 4],
}

/// The solid parts of the picture as rectangles: along each row the runs of one colour, each run joined with the one
/// above it when they start and end in the same places and are the same colour. Clear pixels have none.
pub fn blocks(page: &Page) -> Vec<Block> {
    let rgba = flatten::flatten(page).rgba(page.palette.transparent);
    let (w, h) = (page.width, page.height);
    let mut done: Vec<Block> = Vec::new();
    // The runs still growing down: by (x, width, colour), where each began.
    let mut open: HashMap<(usize, usize, [u8; 4]), usize> = HashMap::new();
    for y in 0..=h {
        let mut now: HashMap<(usize, usize, [u8; 4]), usize> = HashMap::new();
        if y < h {
            let mut x = 0;
            while x < w {
                let at = (y * w + x) * 4;
                let colour = [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]];
                let mut end = x + 1;
                while end < w && rgba[(y * w + end) * 4..(y * w + end) * 4 + 4] == colour {
                    end += 1;
                }
                if colour[3] != 0 {
                    let key = (x, end - x, colour);
                    now.insert(key, open.get(&key).copied().unwrap_or(y));
                }
                x = end;
            }
        }
        for (key, &start) in &open {
            if !now.contains_key(key) {
                done.push(Block { x: key.0, y: start, width: key.1, height: y - start, colour: key.2 });
            }
        }
        open = now;
    }
    done.sort_by_key(|b| (b.colour, b.y, b.x));
    done
}

/// The picture as an SVG file, each pixel `scale` units across (and as many times its shape tall: a pixel taller than
/// it is wide is drawn so).
pub fn svg_text(page: &Page, scale: usize) -> Result<String, String> {
    if scale == 0 || scale > 256 {
        return Err(tr("The size of a pixel can be 1 to 256.").to_string());
    }
    let (w, h) = (page.width, page.height);
    // A pixel's width for its height: the picture is as wide as that makes it.
    let across = ((w * scale) as f32 * page.aspect).round().max(1.0);
    let down = (h * scale) as f32;
    let mut out = String::new();
    let _ = writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(out, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{across}\" height=\"{down}\" viewBox=\"0 0 {w} {h}\" preserveAspectRatio=\"none\" shape-rendering=\"crispEdges\">");
    let all = blocks(page);
    let mut at = 0;
    while at < all.len() {
        let colour = all[at].colour;
        let end = at + all[at..].iter().take_while(|b| b.colour == colour).count();
        let opacity = if colour[3] == 255 { String::new() } else { format!(" fill-opacity=\"{:.3}\"", f32::from(colour[3]) / 255.0) };
        let _ = writeln!(out, "  <g fill=\"#{:02x}{:02x}{:02x}\"{opacity}>", colour[0], colour[1], colour[2]);
        for b in &all[at..end] {
            let _ = writeln!(out, "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>", b.x, b.y, b.width, b.height);
        }
        let _ = writeln!(out, "  </g>");
        at = end;
    }
    out.push_str("</svg>\n");
    Ok(out)
}

/// How the picture sits on paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paper {
    /// A4 (210 by 297 millimetres), the picture as large as fits inside a margin.
    A4,
    /// US Letter (8.5 by 11 inches).
    Letter,
    /// A page of the picture's own size at this many dots an inch.
    Own(f32),
}

/// The picture as a PDF file of one page.
pub fn pdf_bytes(page: &Page, paper: Paper, title: &str) -> Result<Vec<u8>, String> {
    let (w, h) = (page.width as f32 * page.aspect.max(0.01), page.height as f32);
    let mut doc = crate::pdf::Document::a4(title);
    let (x, y, width, height);
    match paper {
        Paper::Own(dpi) => {
            if !(1.0..=2400.0).contains(&dpi) {
                return Err(tr("The dots an inch can be 1 to 2400.").to_string());
            }
            (width, height) = (w / dpi * 72.0, h / dpi * 72.0);
            (doc.width, doc.height) = (width, height);
            (x, y) = (0.0, 0.0);
        }
        Paper::A4 | Paper::Letter => {
            let (pw, ph) = if paper == Paper::A4 { (595.28, 841.89) } else { (612.0, 792.0) };
            (doc.width, doc.height) = (pw, ph);
            let margin = 36.0;
            let fit = ((pw - 2.0 * margin) / w).min((ph - 2.0 * margin) / h);
            (width, height) = (w * fit, h * fit);
            (x, y) = ((pw - width) / 2.0, (ph - height) / 2.0);
        }
    }
    let rgba = flatten::flatten(page).rgba(page.palette.transparent);
    let index = doc.add_picture(crate::pdf::Picture { width: page.width, height: page.height, rgba });
    let mut sheet = crate::pdf::Page::default();
    sheet.picture(&doc, index, x, y, width, height);
    doc.pages.push(sheet);
    Ok(doc.to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Format;
    use crate::paint::page::Surface;

    fn page(rows: &[&str]) -> Page {
        let mut f = Format::custom(rows[0].len(), rows.len(), 4);
        f.palette = vec![[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255]];
        let mut p = Page::new(f);
        p.layers[0].surface = Surface::Indexed(rows.iter().flat_map(|r| r.bytes().map(|b| b - b'0')).collect());
        p
    }

    #[test]
    fn runs_join_along_a_row_and_down_rows() {
        let p = page(&["0011", "0011", "2211"]);
        let b = blocks(&p);
        // Colour 0 and 2 and 1 each: 0 is one 2x2, 2 is one 2x1, 1 is one 2x3.
        assert_eq!(b.len(), 3, "{b:?}");
        assert!(b.contains(&Block { x: 2, y: 0, width: 2, height: 3, colour: [255, 0, 0, 255] }));
        assert!(b.contains(&Block { x: 0, y: 0, width: 2, height: 2, colour: [0, 0, 0, 255] }));
        assert!(b.contains(&Block { x: 0, y: 2, width: 2, height: 1, colour: [0, 255, 0, 255] }));
        // Together the rectangles are every pixel exactly once.
        assert_eq!(b.iter().map(|b| b.width * b.height).sum::<usize>(), 12);
    }

    #[test]
    fn the_svg_has_a_rectangle_for_each_block_in_its_colours_and_crisp_edges() {
        let p = page(&["01", "10"]);
        let svg = svg_text(&p, 4).unwrap();
        assert_eq!(svg.matches("<rect").count(), 4, "a checkerboard has no runs to join");
        assert!(svg.contains("shape-rendering=\"crispEdges\""));
        assert!(svg.contains("<g fill=\"#ff0000\">") && svg.contains("<g fill=\"#000000\">"));
        assert!(svg.contains("width=\"8\" height=\"8\" viewBox=\"0 0 2 2\""));
        assert!(roxmltree::Document::parse(&svg[svg.find("<svg").unwrap()..]).is_ok(), "it is well-formed");
    }

    #[test]
    fn a_wide_pixel_makes_a_wide_picture_and_clear_pixels_are_left_out() {
        let mut p = page(&["01", "00"]);
        p.aspect = 2.0;
        p.layers[0].mask[0] = 0;
        let svg = svg_text(&p, 3).unwrap();
        assert!(svg.contains("width=\"12\" height=\"6\""), "{svg}");
        assert_eq!(blocks(&p).iter().map(|b| b.width * b.height).sum::<usize>(), 3);
        assert!(svg_text(&p, 0).is_err());
    }

    /// Every cross-reference entry points at the object it names, and startxref at the table.
    fn check_xref(pdf: &[u8]) {
        let find = |needle: &[u8]| pdf.windows(needle.len()).rposition(|w| w == needle).unwrap();
        let tail = String::from_utf8_lossy(&pdf[find(b"startxref") + 10..]).into_owned();
        let start: usize = tail.lines().next().unwrap().trim().parse().unwrap();
        assert!(pdf[start..].starts_with(b"xref\n"));
        let table = String::from_utf8_lossy(&pdf[start..]).into_owned();
        let mut lines = table.lines();
        lines.next();
        let count: usize = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        assert_eq!(lines.next().unwrap(), "0000000000 65535 f ");
        for n in 1..count {
            let offset: usize = lines.next().unwrap().split(' ').next().unwrap().parse().unwrap();
            assert!(pdf[offset..].starts_with(format!("{n} 0 obj").as_bytes()), "object {n} is at {offset}");
        }
    }

    #[test]
    fn the_pdf_is_a_valid_file_with_the_picture_on_one_page() {
        let p = page(&["0123", "3210"]);
        for (paper, size) in [(Paper::A4, "595.28 841.89"), (Paper::Letter, "612 792")] {
            let pdf = pdf_bytes(&p, paper, "Test").unwrap();
            assert!(pdf.starts_with(b"%PDF-"));
            assert!(pdf.ends_with(b"%%EOF\n"));
            let text = String::from_utf8_lossy(&pdf);
            assert!(text.contains(&format!("/MediaBox [0 0 {size}]")), "{paper:?}");
            assert!(text.contains("/Subtype /Image /Width 4 /Height 2"));
            assert_eq!(text.matches("/Type /Page ").count(), 1);
            check_xref(&pdf);
        }
    }

    #[test]
    fn a_page_of_the_pictures_own_size_follows_the_dots_an_inch() {
        let p = page(&["0123", "3210"]);
        let text = String::from_utf8_lossy(&pdf_bytes(&p, Paper::Own(72.0), "T").unwrap()).into_owned();
        assert!(text.contains("/MediaBox [0 0 4 2]"), "{text}");
        let text = String::from_utf8_lossy(&pdf_bytes(&p, Paper::Own(36.0), "T").unwrap()).into_owned();
        assert!(text.contains("/MediaBox [0 0 8 4]"));
        assert!(pdf_bytes(&p, Paper::Own(0.0), "T").is_err());
        check_xref(&pdf_bytes(&p, Paper::Own(300.0), "T").unwrap());
    }
}

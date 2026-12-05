//! A script's pages written out: as a PDF (Courier, with a bookmark for each scene) and as plain rows of text for
//! printers that are given text.

use crate::pdf::{Bookmark, Document, Font, Page as PdfPage, Paint, Rgb};
use crate::screenplay_pages::{CELL_W, Pages, ROW_H, TOP_ROWS};

const BLACK: Rgb = Rgb(0.0, 0.0, 0.0);
const SIZE: f32 = 12.0;

/// Where a line's baseline sits within its row.
fn baseline(row: usize) -> f32 {
    row as f32 * ROW_H + 9.0
}

/// The pages as a PDF.
pub fn to_pdf(pages: &Pages, title: &str) -> Vec<u8> {
    let mut document = Document::a4(title);
    let (width, height) = pages.paper.size();
    document.width = width;
    document.height = height;
    for page in &pages.pages {
        let mut out = PdfPage::default();
        for line in &page.lines {
            let mut x = line.col as f32 * CELL_W;
            let y = baseline(line.row);
            for run in &line.runs {
                let font = Font::courier(run.style.bold, run.style.italic);
                out.text(&document, x, y, font, SIZE, BLACK, &run.text);
                let end = x + run.text.chars().count() as f32 * CELL_W;
                if run.style.underline && !run.text.trim().is_empty() {
                    out.path(&document, &[(x, y + 1.6), (end, y + 1.6)], false, Paint::stroke(BLACK, 0.6));
                }
                x = end;
            }
        }
        document.pages.push(out);
    }
    let offset = usize::from(pages.has_title_page);
    for scene in &pages.scenes {
        let title = match &scene.number {
            Some(number) => format!("{number}  {}", scene.heading),
            None => scene.heading.clone(),
        };
        let page = (scene.page - 1 + offset).min(pages.pages.len().saturating_sub(1));
        document.bookmarks.push(Bookmark { depth: 0, title, page, y: (TOP_ROWS as f32) * ROW_H });
    }
    document.to_bytes()
}

/// The pages as rows of characters, every page the paper's full height so each is one printed page, for printers
/// that are sent text. Emphasis can't show in this.
pub fn to_rows(pages: &Pages) -> Vec<String> {
    let rows = pages.paper.rows();
    pages.pages.iter().flat_map(|page| page.rows_text(rows, 90)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenplay::parse;
    use crate::screenplay_pages::{Options, layout};

    #[test]
    fn a_pdf_has_a_page_for_each_and_a_bookmark_for_each_scene() {
        let script = parse("Title: T\n\nINT. A - DAY\n\nHello *there*.\n\n===\n\nINT. B - DAY\n\nBye.\n");
        let pages = layout(&script, &Options::default());
        let bytes = to_pdf(&pages, "T");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF"));
        assert!(text.contains("/Count 3"));
        assert!(text.contains("/Type /Outlines") || text.contains("/Outlines"));
        assert!(text.contains("Courier-Oblique"));
        assert_eq!(pages.scenes.len(), 2);
    }

    #[test]
    fn rows_make_whole_pages() {
        let pages = layout(&parse("One.\n\n===\n\nTwo.\n"), &Options::default());
        let rows = to_rows(&pages);
        assert_eq!(rows.len(), 2 * pages.paper.rows());
        assert!(rows[TOP_ROWS].contains("One."));
    }
}

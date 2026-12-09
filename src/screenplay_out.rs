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

/// A stretch of text in one style, put at a row and column of a page (counted in character cells), for printers that
/// are told where to draw each piece, as Windows' are. The styles are the same as the PDF has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawnRun {
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl DrawnRun {
    /// Which of the eight fonts (`font_style`) the run is drawn in.
    #[cfg_attr(not(windows), allow(dead_code, reason = "Windows draws each piece itself"))]
    pub fn font(&self) -> usize {
        font_index(self.bold, self.italic, self.underline)
    }
}

/// The pages as pieces of styled text, a list for each page. Blank pieces aren't kept (the PDF underlines them
/// neither).
pub fn to_drawn(pages: &Pages) -> Vec<Vec<DrawnRun>> {
    pages
        .pages
        .iter()
        .map(|page| {
            let mut runs = Vec::new();
            for line in &page.lines {
                let mut col = line.col;
                for run in &line.runs {
                    if !run.text.trim().is_empty() {
                        runs.push(DrawnRun { row: line.row, col, text: run.text.clone(), bold: run.style.bold, italic: run.style.italic, underline: run.style.underline });
                    }
                    col += run.text.chars().count();
                }
            }
            runs
        })
        .collect()
}

/// Which of eight fonts a style is: plain, bold, italic, bold italic, then those underlined.
#[cfg_attr(not(windows), allow(dead_code, reason = "Windows draws each piece itself"))]
pub fn font_index(bold: bool, italic: bool, underline: bool) -> usize {
    usize::from(bold) + 2 * usize::from(italic) + 4 * usize::from(underline)
}

/// The other way round: bold, italic and underline of the nth font.
#[cfg_attr(not(windows), allow(dead_code, reason = "Windows draws each piece itself"))]
pub fn font_style(index: usize) -> (bool, bool, bool) {
    (index & 1 != 0, index & 2 != 0, index & 4 != 0)
}

/// Where a cell of the page is on a printer that has this many dots to the inch: ten characters and six rows to the
/// inch, counted from the paper's corner, less how far the printer can't print from that corner.
#[cfg_attr(not(windows), allow(dead_code, reason = "Windows draws each piece itself"))]
pub fn dots(col: usize, row: usize, dpi_x: i32, dpi_y: i32, offset_x: i32, offset_y: i32) -> (i32, i32) {
    (col as i32 * dpi_x / 10 - offset_x, row as i32 * dpi_y / 6 - offset_y)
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
    fn styled_pieces_keep_their_emphasis_and_places_for_a_printer() {
        let pages = layout(&parse("INT. A - DAY\n\nA **bold** and *slanted* and _lined_ word, then ***all***.\n"), &Options::default());
        let drawn = to_drawn(&pages);
        let page = &drawn[0];
        let find = |text: &str| page.iter().find(|r| r.text == text).unwrap_or_else(|| panic!("{text}: {page:?}"));
        assert!(find("bold").bold && !find("bold").italic && !find("bold").underline);
        assert!(find("slanted").italic && !find("slanted").bold);
        assert!(find("lined").underline && !find("lined").bold);
        let all = find("all");
        assert!(all.bold && all.italic);
        assert_eq!((find("bold").font(), find("slanted").font(), find("lined").font(), all.font()), (1, 2, 4, 3));
        // Each piece is where the pieces before it end: "A " is two cells, then "bold".
        let first = page.iter().find(|r| r.text == "A ").unwrap();
        assert_eq!(find("bold").col, first.col + 2);
        assert_eq!(find("bold").row, first.row);
        // Nothing blank is drawn.
        assert!(page.iter().all(|r| !r.text.trim().is_empty()));
    }

    #[test]
    fn the_fonts_are_the_eight_ways_to_style_courier_and_dots_are_a_tenth_and_a_sixth_of_an_inch() {
        for n in 0..8 {
            let (b, i, u) = font_style(n);
            assert_eq!(font_index(b, i, u), n);
        }
        assert_eq!(font_style(5), (true, false, true));
        // At 600 dots to the inch: column 15 is an inch and a half over, row 6 an inch down.
        assert_eq!(dots(15, 6, 600, 600, 0, 0), (900, 600));
        assert_eq!(dots(15, 6, 600, 600, 25, 30), (875, 570));
        assert_eq!(dots(0, 0, 300, 300, 0, 0), (0, 0));
    }

    #[test]
    fn rows_make_whole_pages() {
        let pages = layout(&parse("One.\n\n===\n\nTwo.\n"), &Options::default());
        let rows = to_rows(&pages);
        assert_eq!(rows.len(), 2 * pages.paper.rows());
        assert!(rows[TOP_ROWS].contains("One."));
    }
}

//! Painting a cell's colours directly, for the machines that keep colours in cells (the Spectrum's INK and PAPER, the
//! C64's cell colours, the MSX's foreground and background): which colour of a cell is its ink and which its paper,
//! recolouring a cell without moving the pixels that are set, and the attributes-only view.
//!
//! A cell's pixels are only colours, so which is INK is worked out from them: the colour that fills most of the cell
//! is the PAPER and the other the INK (when both fill the same, the colour of the cell's first pixel is the PAPER, so
//! the answer doesn't flip when the colours are changed), unless the colours are kept in order (`normal_order`): then
//! the lower colour number is the PAPER in every cell. For the C64's multicolour, whose background belongs to the
//! whole picture, the PAPER is that background and the INK the cell's most used other colour.

use super::format::CellRule;

/// A cell's two colours as its pixels have them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attr {
    pub paper: u8,
    /// None when the cell has only one colour.
    pub ink: Option<u8>,
}

fn key(rule: &CellRule, c: u8) -> u8 {
    if rule.shared_bright { c & 7 } else { c }
}

/// The cell's colours in order of how much of the cell each fills (the colour of the first pixel first when equal).
fn groups(rule: &CellRule, background: Option<u8>, cell: &[u8]) -> Vec<u8> {
    let mut seen: Vec<(u8, usize)> = Vec::new();
    for &c in cell {
        if background == Some(c) {
            continue;
        }
        match seen.iter_mut().find(|(m, _)| key(rule, *m) == key(rule, c)) {
            Some(g) => g.1 += 1,
            None => seen.push((c, 1)),
        }
    }
    // A stable sort keeps the first pixel's colour first among equals.
    seen.sort_by_key(|a| std::cmp::Reverse(a.1));
    seen.into_iter().map(|(c, _)| c).collect()
}

/// The paper and ink of a cell's pixels.
pub fn attributes(rule: &CellRule, background: u8, cell: &[u8]) -> Attr {
    if rule.background {
        let g = groups(rule, Some(background), cell);
        return Attr { paper: background, ink: g.first().copied() };
    }
    let g = groups(rule, None, cell);
    match (g.first().copied(), g.get(1).copied()) {
        // In colour number order, the lower is the PAPER, whichever fills more of the cell.
        (Some(a), Some(b)) if rule.normal_order => {
            let (paper, ink) = if key(rule, a) <= key(rule, b) { (a, b) } else { (b, a) };
            Attr { paper, ink: Some(ink) }
        }
        (first, second) => Attr { paper: first.unwrap_or(background), ink: second },
    }
}

/// The cell with its INK and PAPER given other colours (None leaves one as it was), the same pixels set. On the
/// Spectrum's kind of cell, BRIGHT follows the colour chosen: the other colour is made as bright, so the cell stays legal.
pub fn recolour(rule: &CellRule, background: u8, cell: &[u8], ink: Option<u8>, paper: Option<u8>) -> Vec<u8> {
    let was = attributes(rule, background, cell);
    let mut new_ink = ink.or(was.ink);
    let mut new_paper = if rule.background { was.paper } else { paper.unwrap_or(was.paper) };
    if rule.shared_bright {
        let follow = |chosen: u8, other: u8| if other & 7 != 0 && chosen & 7 != 0 { (other & 7) | (chosen & 8) } else { other };
        if let Some(i) = ink {
            new_paper = follow(i, new_paper);
        } else if let Some(p) = paper {
            new_ink = new_ink.map(|i| follow(p, i));
        }
    }
    let ink_key = was.ink.map(|c| key(rule, c));
    cell.iter()
        .map(|&c| {
            if rule.background && c == background {
                c
            } else if !rule.background && key(rule, c) == key(rule, was.paper) {
                new_paper
            } else if Some(key(rule, c)) == ink_key {
                new_ink.unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// The picture as attributes only: every cell a flat block of its PAPER with its INK as a small inset in the middle.
/// `index` is the picture's colours; the cells that have one colour show just that.
pub fn attributes_view(rule: &CellRule, background: u8, (w, h): (usize, usize), index: &[u8]) -> Vec<u8> {
    let mut out = index.to_vec();
    for y0 in (0..h).step_by(rule.height) {
        for x0 in (0..w).step_by(rule.width) {
            let (x1, y1) = ((x0 + rule.width).min(w), (y0 + rule.height).min(h));
            let cell: Vec<u8> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| index[y * w + x])).collect();
            let a = attributes(rule, background, &cell);
            let (cw, ch) = (x1 - x0, y1 - y0);
            let (ix0, ix1, iy0, iy1) = (cw / 4, cw - cw / 4, ch / 4, ch - ch / 4);
            for y in y0..y1 {
                for x in x0..x1 {
                    let inset = (x - x0) >= ix0 && (x - x0) < ix1 && (y - y0) >= iy0 && (y - y0) < iy1;
                    out[y * w + x] = match (inset, a.ink) {
                        (true, Some(ink)) => ink,
                        _ => a.paper,
                    };
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::preset;

    #[test]
    fn the_more_used_colour_is_paper_and_the_other_ink() {
        let rule = preset("zx-spectrum").unwrap().cells.unwrap();
        let mut cell = vec![7u8; 64];
        cell[9] = 2;
        cell[10] = 2;
        assert_eq!(attributes(&rule, 0, &cell), Attr { paper: 7, ink: Some(2) });
        assert_eq!(attributes(&rule, 0, &[5; 64]), Attr { paper: 5, ink: None });
    }

    #[test]
    fn recolouring_keeps_the_set_pixels_and_bright_follows() {
        let rule = preset("zx-spectrum").unwrap().cells.unwrap();
        let mut cell = vec![1u8; 64];
        cell[3] = 2;
        cell[20] = 2;
        let out = recolour(&rule, 0, &cell, Some(10), None);
        assert_eq!(out.iter().filter(|&&c| c == 10).count(), 2);
        assert_eq!(out[3], 10);
        assert_eq!(out[0], 9, "the paper went bright with the ink");
        let out = recolour(&rule, 0, &cell, None, Some(6));
        assert_eq!((out[0], out[3]), (6, 2));
        // The same pixels are ink after, whatever the colours are now.
        assert_eq!(attributes(&rule, 0, &out), Attr { paper: 6, ink: Some(2) });
    }

    #[test]
    fn a_multicolour_cell_keeps_its_background() {
        let rule = preset("c64-multicolour").unwrap().cells.unwrap();
        let mut cell = vec![0u8; 32];
        cell[1] = 5;
        cell[2] = 5;
        cell[3] = 7;
        let out = recolour(&rule, 0, &cell, Some(9), Some(4));
        assert_eq!((out[0], out[1], out[2], out[3]), (0, 9, 9, 7));
    }

    #[test]
    fn the_attributes_view_is_paper_with_an_ink_inset() {
        let rule = preset("zx-spectrum").unwrap().cells.unwrap();
        let mut index = vec![7u8; 256 * 192];
        for y in 0..8 {
            for x in 0..3 {
                index[y * 256 + x] = 2;
            }
        }
        let v = attributes_view(&rule, 0, (256, 192), &index);
        assert_eq!((v[0], v[2 * 256 + 2], v[7]), (7, 2, 7));
    }

    #[test]
    fn normalised_cells_take_the_lower_colour_for_paper() {
        let mut rule = preset("zx-spectrum").unwrap().cells.unwrap();
        rule.normal_order = true;
        let mut cell = vec![7u8; 64];
        cell[9] = 2;
        assert_eq!(attributes(&rule, 0, &cell), Attr { paper: 2, ink: Some(7) }, "red is lower than white");
        // Bright colours are compared as the colour they're a bright one of.
        let mut cell = vec![9u8; 64];
        cell[0] = 6;
        assert_eq!(attributes(&rule, 0, &cell), Attr { paper: 9, ink: Some(6) });
    }
}

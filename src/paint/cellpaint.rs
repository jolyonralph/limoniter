//! Painting a cell's colours directly, for the machines that keep colours in cells (the Spectrum's INK and PAPER, the
//! C64's cell colours, the MSX's foreground and background): recolouring a cell without moving the pixels that are
//! set, and the attributes-only view.
//!
//! Which colour of a cell is its INK and which its PAPER is kept with the page (`cell_attrs`). For the C64's
//! multicolour, whose background belongs to the whole picture, the PAPER is that background and the INK the cell's
//! most used other colour.

use super::cell_attrs::{self, CellAttr, key};
use super::format::CellRule;

/// A multicolour cell's most used colour besides the background, if it has one.
fn multi_ink(background: u8, cell: &[u8]) -> Option<u8> {
    cell_attrs::most_used(cell, Some(background)).first().map(|u| u.0)
}

/// The cell with its INK and PAPER given other colours (None leaves one as it was), the same pixels set, and its
/// attributes after. `was` is what the cell's attributes are now. On the Spectrum's kind of cell, BRIGHT follows the
/// colour chosen: the other colour is made as bright, so the cell stays legal.
pub fn recolour(rule: &CellRule, background: u8, cell: &[u8], was: CellAttr, ink: Option<u8>, paper: Option<u8>) -> (Vec<u8>, CellAttr) {
    recolour_slot(rule, background, cell, was, ink, paper, None)
}

/// As [`recolour`], and for a multicolour cell (one with the picture's background) the one of its three colours to
/// change: 1, 2 or 3, the bit pairs 01, 10 and 11. Without one, the cell's most used colour is changed.
pub fn recolour_slot(rule: &CellRule, background: u8, cell: &[u8], was: CellAttr, ink: Option<u8>, paper: Option<u8>, slot: Option<usize>) -> (Vec<u8>, CellAttr) {
    if rule.background {
        // The background is the picture's, so it can't change here.
        if let Some(s) = slot.filter(|s| (1..=3).contains(s)) {
            let Some(new) = ink.or(paper) else { return (cell.to_vec(), was) };
            let old = was.0[s - 1];
            // The pixels of that colour change; one shared with another slot or the background stays put.
            let shared = old == background || was.0.iter().enumerate().any(|(k, &c)| k != s - 1 && c == old);
            let pixels = cell.iter().map(|&c| if c == old && !shared { new } else { c }).collect();
            let mut after = was;
            after.0[s - 1] = new;
            return (pixels, after);
        }
        let Some(old) = multi_ink(background, cell) else { return (cell.to_vec(), was) };
        let new = ink.unwrap_or(old);
        let pixels = cell.iter().map(|&c| if c == old { new } else { c }).collect();
        let mut after = was;
        for c in &mut after.0 {
            if *c == old {
                *c = new;
            }
        }
        return (pixels, after);
    }
    let mut new_ink = ink.unwrap_or(was.ink());
    let mut new_paper = paper.unwrap_or(was.paper());
    if rule.shared_bright {
        let follow = |chosen: u8, other: u8| if other & 7 != 0 && chosen & 7 != 0 { (other & 7) | (chosen & 8) } else { other };
        if let Some(i) = ink {
            new_paper = follow(i, new_paper);
        } else if let Some(p) = paper {
            new_ink = follow(p, new_ink);
        }
    }
    let pixels = cell
        .iter()
        .map(|&c| {
            if key(rule, c) == key(rule, was.paper()) {
                new_paper
            } else if key(rule, c) == key(rule, was.ink()) {
                new_ink
            } else {
                c
            }
        })
        .collect();
    (pixels, CellAttr::two(new_paper, new_ink))
}

/// The picture as attributes only: every cell a flat block of its PAPER with its INK as a small inset in the middle.
/// `index` is the picture's colours and `attrs` each cell's attributes, row by row; a multicolour cell shows the
/// background with its most used other colour.
pub fn attributes_view(rule: &CellRule, background: u8, (w, h): (usize, usize), index: &[u8], attrs: &[CellAttr]) -> Vec<u8> {
    let mut out = index.to_vec();
    let across = w.div_ceil(rule.width);
    for y0 in (0..h).step_by(rule.height) {
        for x0 in (0..w).step_by(rule.width) {
            let (x1, y1) = ((x0 + rule.width).min(w), (y0 + rule.height).min(h));
            let (paper, ink) = if rule.background {
                let cell: Vec<u8> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| index[y * w + x])).collect();
                (background, multi_ink(background, &cell))
            } else {
                match attrs.get((y0 / rule.height) * across + x0 / rule.width) {
                    Some(a) => (a.paper(), Some(a.ink())),
                    None => (index[y0 * w + x0], None),
                }
            };
            let (cw, ch) = (x1 - x0, y1 - y0);
            let (ix0, ix1, iy0, iy1) = (cw / 4, cw - cw / 4, ch / 4, ch - ch / 4);
            for y in y0..y1 {
                for x in x0..x1 {
                    let inset = (x - x0) >= ix0 && (x - x0) < ix1 && (y - y0) >= iy0 && (y - y0) < iy1;
                    out[y * w + x] = match (inset, ink) {
                        (true, Some(ink)) => ink,
                        _ => paper,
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
    fn recolouring_keeps_the_set_pixels_and_bright_follows() {
        let rule = preset("zx-spectrum").unwrap().cells.unwrap();
        let mut cell = vec![1u8; 64];
        cell[3] = 2;
        cell[20] = 2;
        let was = CellAttr::two(1, 2);
        let (out, after) = recolour(&rule, 0, &cell, was, Some(10), None);
        assert_eq!(out.iter().filter(|&&c| c == 10).count(), 2);
        assert_eq!(out[3], 10);
        assert_eq!(out[0], 9, "the paper went bright with the ink");
        assert_eq!(after, CellAttr::two(9, 10));
        let (out, after) = recolour(&rule, 0, &cell, was, None, Some(6));
        assert_eq!((out[0], out[3]), (6, 2));
        assert_eq!(after, CellAttr::two(6, 2));
        // A cell of one colour changes its hidden INK, and no pixel.
        let (out, after) = recolour(&rule, 0, &[1; 64], was, Some(4), None);
        assert_eq!((out, after), (vec![1; 64], CellAttr::two(1, 4)));
    }

    #[test]
    fn a_multicolour_cell_keeps_its_background() {
        let rule = preset("c64-multicolour").unwrap().cells.unwrap();
        let mut cell = vec![0u8; 32];
        cell[1] = 5;
        cell[2] = 5;
        cell[3] = 7;
        let (out, after) = recolour(&rule, 0, &cell, CellAttr([5, 7, 0]), Some(9), Some(4));
        assert_eq!((out[0], out[1], out[2], out[3]), (0, 9, 9, 7));
        assert_eq!(after, CellAttr([9, 7, 0]));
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
        let mut attrs = vec![CellAttr::two(7, 0); 768];
        attrs[0] = CellAttr::two(7, 2);
        let v = attributes_view(&rule, 0, (256, 192), &index, &attrs);
        assert_eq!((v[0], v[2 * 256 + 2], v[7]), (7, 2, 7));
        // A cell of one colour shows the INK it hides.
        assert_eq!(v[2 * 256 + 10], 0);
    }
}

//! Cells as the Spectrum screen designer worked on them: a block of whole cells taken out with its pixels, its
//! attributes (which colour is each cell's INK and which its PAPER) and its FLASH, changed (flipped, cleared) and put
//! back, or put down somewhere else; and the whole screen scrolled round, a pixel at a time (the bitmap moving under
//! the cells' colours, as it does on the machine) or a cell at a time (pixels and colours together). Each is one undo
//! step. They work on the current layer of a picture with cells.

use super::whole::WholeSnap;
use super::*;
use crate::paint::cell_attrs;
use crate::paint::format::CellRule;

/// Cells: the first's column and row, and how many across and down.
pub type CellBlock = (i32, i32, i32, i32);

/// Whole cells taken out of a picture: their pixels row by row (palette indexes), how much of each shows, and each
/// cell's attributes and FLASH, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellClip {
    pub across: usize,
    pub down: usize,
    pub cell_w: usize,
    pub cell_h: usize,
    pub pixels: Vec<u8>,
    pub mask: Vec<u8>,
    pub attrs: Vec<Option<CellAttr>>,
    pub flash: Vec<bool>,
}

impl CellClip {
    fn width(&self) -> usize {
        self.across * self.cell_w
    }

    /// Left for right: the pixels and the cells' colours mirrored together.
    pub fn flip_across(&mut self) {
        let w = self.width();
        for row in self.pixels.chunks_mut(w) {
            row.reverse();
        }
        for row in self.mask.chunks_mut(w) {
            row.reverse();
        }
        for row in self.attrs.chunks_mut(self.across) {
            row.reverse();
        }
        for row in self.flash.chunks_mut(self.across) {
            row.reverse();
        }
    }

    /// Top for bottom.
    pub fn flip_down(&mut self) {
        fn rows_reversed<T: Clone>(v: &[T], w: usize) -> Vec<T> {
            v.chunks(w.max(1)).rev().flat_map(<[T]>::to_vec).collect()
        }
        let w = self.width();
        self.pixels = rows_reversed(&self.pixels, w);
        self.mask = rows_reversed(&self.mask, w);
        self.attrs = rows_reversed(&self.attrs, self.across);
        self.flash = rows_reversed(&self.flash, self.across);
    }

    /// Every cell PAPER all over, in these colours.
    pub fn clear(&mut self, paper: u8, ink: u8, flash: bool) {
        self.pixels.iter_mut().for_each(|p| *p = paper);
        self.mask.iter_mut().for_each(|m| *m = 255);
        self.attrs.iter_mut().for_each(|a| *a = Some(CellAttr::two(paper, ink)));
        self.flash.iter_mut().for_each(|f| *f = flash);
    }
}

impl Page {
    /// The rule of a picture whose cells these work on: two colours (or three and the background) kept as bits.
    fn bit_cells(&self) -> Option<CellRule> {
        self.format.cells.filter(|r| r.keeps_bits() && self.is_indexed())
    }

    /// How many cells there are across and down.
    pub fn cells_across_down(&self) -> Option<(i32, i32)> {
        let rule = self.bit_cells()?;
        Some((self.width.div_ceil(rule.width) as i32, self.height.div_ceil(rule.height) as i32))
    }

    /// Every cell.
    pub fn every_cell(&self) -> Option<CellBlock> {
        self.cells_across_down().map(|(a, d)| (0, 0, a, d))
    }

    /// The current layer's palette indexes and how much each shows, in the page's places.
    fn layer_grid(&self) -> Option<(Vec<u8>, Vec<u8>)> {
        let layer = &self.layers[self.current];
        let Surface::Indexed(v) = &layer.surface else { return None };
        let n = self.width * self.height;
        let (mut pixels, mut mask) = (vec![0u8; n], vec![0u8; n]);
        for y in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                if let Some(i) = layer.local(x, y) {
                    let at = y as usize * self.width + x as usize;
                    pixels[at] = v[i];
                    mask[at] = layer.mask[i];
                }
            }
        }
        Some((pixels, mask))
    }

    /// Each cell's attributes as they are now on the current layer.
    fn grid_attrs(&self, rule: &CellRule, pixels: &[u8]) -> Vec<CellAttr> {
        let Some((across, down)) = self.cells_across_down() else { return Vec::new() };
        let mut out = Vec::with_capacity((across * down) as usize);
        for cy in 0..down {
            for cx in 0..across {
                let r = self.cell_rect(cx, cy);
                let cell: Vec<u8> = (r.y0..r.y1).flat_map(|y| (r.x0..r.x1).map(move |x| pixels[y as usize * self.width + x as usize])).collect();
                let kept = self.cell_number(cx, cy).and_then(|i| self.cell_attrs.get(i).copied().flatten());
                out.push(cell_attrs::now(rule, self.background, self.format.id, kept, &cell));
            }
        }
        out
    }

    /// The picture with the current layer's pixels, the attributes and FLASH replaced, as one undo step.
    fn put_grid(&mut self, name: &str, pixels: &[u8], mask: &[u8], attrs: Vec<Option<CellAttr>>, flash: Vec<bool>) -> bool {
        if self.layers[self.current].props.locked {
            return false;
        }
        let mut snap: WholeSnap = self.whole_snap();
        let layer = &mut snap.layers[self.current];
        let places: Vec<(usize, usize)> = (0..self.height as i32).flat_map(|y| (0..self.width as i32).map(move |x| (x, y))).filter_map(|(x, y)| layer.local(x, y).map(|i| (i, y as usize * self.width + x as usize))).collect();
        if let Surface::Indexed(v) = &mut layer.surface {
            for &(i, at) in &places {
                v[i] = pixels[at];
                layer.mask[i] = mask[at];
            }
        }
        snap.cell_attrs = attrs;
        snap.flash = flash;
        let now = self.whole_snap();
        if snap.layers[self.current].surface == now.layers[self.current].surface && snap.layers[self.current].mask == now.layers[self.current].mask && snap.cell_attrs == now.cell_attrs && snap.flash == now.flash {
            return false;
        }
        self.replace_whole(name, snap);
        true
    }

    /// The cells of a block taken out, as much of it as is on the picture.
    pub fn copy_cells(&self, block: CellBlock) -> Option<CellClip> {
        let rule = self.bit_cells()?;
        let (across, down) = self.cells_across_down()?;
        let (cx0, cy0) = (block.0.clamp(0, across - 1), block.1.clamp(0, down - 1));
        let (w, h) = (block.2.min(across - cx0).max(1), block.3.min(down - cy0).max(1));
        let (pixels, mask) = self.layer_grid()?;
        let attrs = self.grid_attrs(&rule, &pixels);
        let (cw, ch) = (rule.width, rule.height);
        let mut clip = CellClip { across: w as usize, down: h as usize, cell_w: cw, cell_h: ch, pixels: Vec::new(), mask: Vec::new(), attrs: Vec::new(), flash: Vec::new() };
        for y in cy0 as usize * ch..(cy0 + h) as usize * ch {
            for x in cx0 as usize * cw..(cx0 + w) as usize * cw {
                let inside = x < self.width && y < self.height;
                let at = y * self.width + x;
                clip.pixels.push(if inside { pixels[at] } else { 0 });
                clip.mask.push(if inside { mask[at] } else { 0 });
            }
        }
        for cy in cy0..cy0 + h {
            for cx in cx0..cx0 + w {
                let i = (cy * across + cx) as usize;
                clip.attrs.push(attrs.get(i).copied());
                clip.flash.push(self.flash.get(i).copied().unwrap_or(false));
            }
        }
        Some(clip)
    }

    /// Cells put down with their top left cell at (cx, cy), as much of them as is on the picture: one undo step.
    pub fn paste_cells(&mut self, name: &str, clip: &CellClip, cx: i32, cy: i32) -> bool {
        let Some(rule) = self.bit_cells() else { return false };
        let Some((across, down)) = self.cells_across_down() else { return false };
        if clip.cell_w != rule.width || clip.cell_h != rule.height {
            return false;
        }
        self.cancel_stroke();
        let Some((mut pixels, mut mask)) = self.layer_grid() else { return false };
        let mut attrs: Vec<Option<CellAttr>> = self.grid_attrs(&rule, &pixels).into_iter().map(Some).collect();
        let mut flash = self.flash.clone();
        let cw = clip.width();
        for y in 0..clip.down * clip.cell_h {
            for x in 0..cw {
                let (px, py) = (cx as i64 * clip.cell_w as i64 + x as i64, cy as i64 * clip.cell_h as i64 + y as i64);
                if px >= 0 && py >= 0 && (px as usize) < self.width && (py as usize) < self.height {
                    let at = py as usize * self.width + px as usize;
                    pixels[at] = clip.pixels[y * cw + x];
                    mask[at] = clip.mask[y * cw + x];
                }
            }
        }
        for y in 0..clip.down as i32 {
            for x in 0..clip.across as i32 {
                let (tx, ty) = (cx + x, cy + y);
                if tx >= 0 && ty >= 0 && tx < across && ty < down {
                    let (to, from) = ((ty * across + tx) as usize, (y * clip.across as i32 + x) as usize);
                    if let Some(a) = clip.attrs[from] {
                        attrs[to] = Some(a);
                    }
                    if let Some(f) = flash.get_mut(to) {
                        *f = clip.flash[from];
                    }
                }
            }
        }
        self.put_grid(name, &pixels, &mask, attrs, flash)
    }

    /// The cells of a block taken out, changed and put back: one undo step.
    pub fn change_cells(&mut self, name: &str, block: CellBlock, change: impl FnOnce(&mut CellClip)) -> bool {
        let Some(mut clip) = self.copy_cells(block) else { return false };
        change(&mut clip);
        self.paste_cells(name, &clip, block.0.max(0), block.1.max(0))
    }

    /// The whole picture moved round by (dx, dy), what goes off one side coming back at the other: by cells, the
    /// pixels and the cells' colours together; by pixels, the bitmap alone, each cell keeping its colours, as the
    /// Spectrum's screen does when its bitmap is scrolled. One undo step.
    pub fn scroll_cells(&mut self, dx: i32, dy: i32, by_cell: bool) -> bool {
        let Some(rule) = self.bit_cells() else { return false };
        let Some((across, down)) = self.cells_across_down() else { return false };
        self.cancel_stroke();
        let Some((pixels, mask)) = self.layer_grid() else { return false };
        let (w, h) = (self.width as i32, self.height as i32);
        let attrs = self.grid_attrs(&rule, &pixels);
        let (sx, sy) = if by_cell { (dx * rule.width as i32, dy * rule.height as i32) } else { (dx, dy) };
        let from = |x: i32, y: i32| ((y - sy).rem_euclid(h) * w + (x - sx).rem_euclid(w)) as usize;
        let mut new_pixels = vec![0u8; pixels.len()];
        let mut new_mask = vec![0u8; mask.len()];
        let (new_attrs, new_flash) = if by_cell {
            let cell_from = |cx: i32, cy: i32| ((cy - dy).rem_euclid(down) * across + (cx - dx).rem_euclid(across)) as usize;
            let cells = (0..down).flat_map(|cy| (0..across).map(move |cx| (cx, cy)));
            let a: Vec<Option<CellAttr>> = cells.clone().map(|(cx, cy)| attrs.get(cell_from(cx, cy)).copied()).collect();
            let f: Vec<bool> = cells.map(|(cx, cy)| self.flash.get(cell_from(cx, cy)).copied().unwrap_or(false)).collect();
            for y in 0..h {
                for x in 0..w {
                    let at = (y * w + x) as usize;
                    new_pixels[at] = pixels[from(x, y)];
                    new_mask[at] = mask[from(x, y)];
                }
            }
            (a, f)
        } else {
            // Each pixel's bits, moved, then shown in the colours of the cell they land in.
            let attr_of = |x: i32, y: i32| attrs[((y / rule.height as i32) * across + x / rule.width as i32) as usize];
            for y in 0..h {
                for x in 0..w {
                    let (at, src) = ((y * w + x) as usize, from(x, y));
                    let (ox, oy) = ((src % w as usize) as i32, (src / w as usize) as i32);
                    let bits = cell_attrs::bits_of(&rule, self.background, attr_of(ox, oy), pixels[src]).unwrap_or(0);
                    new_pixels[at] = cell_attrs::colours(&rule, self.background, attr_of(x, y))[usize::from(bits)];
                    new_mask[at] = mask[src];
                }
            }
            (attrs.iter().copied().map(Some).collect(), self.flash.clone())
        };
        self.put_grid("Scroll", &new_pixels, &new_mask, new_attrs, new_flash)
    }

    /// Sets some cells' attributes and FLASH as part of the step just made (text written as PRINT writes it says
    /// which colour is each cell's INK and which its PAPER, and whether it flashes). Gives whether any changed.
    pub fn amend_last_cells(&mut self, attrs: &[(usize, CellAttr)], flash: &[(usize, bool)]) -> bool {
        let (attrs_before, flash_before) = (self.cell_attrs.clone(), self.flash.clone());
        for &(i, a) in attrs {
            if let Some(slot) = self.cell_attrs.get_mut(i) {
                *slot = Some(a);
            }
        }
        for &(i, f) in flash {
            if let Some(slot) = self.flash.get_mut(i) {
                *slot = f;
            }
        }
        let (attrs_now, flash_now) = (self.cell_attrs.clone(), self.flash.clone());
        let changed = (attrs_now != attrs_before, flash_now != flash_before);
        if changed == (false, false) {
            return false;
        }
        let Some(step) = self.history.undo.last_mut() else { return true };
        if changed.0 {
            match step.edits.iter_mut().find_map(|e| if let Edit::Attrs { after, .. } = e { Some(after) } else { None }) {
                Some(after) => *after = attrs_now,
                None => step.edits.push(Edit::Attrs { before: attrs_before, after: attrs_now }),
            }
        }
        if changed.1 {
            match step.edits.iter_mut().find_map(|e| if let Edit::Flash { after, .. } = e { Some(after) } else { None }) {
                Some(after) => *after = flash_now,
                None => step.edits.push(Edit::Flash { before: flash_before, after: flash_now }),
            }
        }
        true
    }

    /// The current layer of a picture without cells moved round by (dx, dy) pixels, what goes off one side coming
    /// back at the other (the Next painter's scroll): one undo step.
    pub fn scroll_round(&mut self, dx: i32, dy: i32) -> bool {
        if self.format.cells.is_some() || (dx == 0 && dy == 0) {
            return false;
        }
        self.cancel_stroke();
        let Some((pixels, mask)) = self.layer_grid() else { return false };
        let (w, h) = (self.width as i32, self.height as i32);
        let from = |x: i32, y: i32| ((y - dy).rem_euclid(h) * w + (x - dx).rem_euclid(w)) as usize;
        let places = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
        let moved: Vec<u8> = places.clone().map(|(x, y)| pixels[from(x, y)]).collect();
        let moved_mask: Vec<u8> = places.map(|(x, y)| mask[from(x, y)]).collect();
        let (attrs, flash) = (self.cell_attrs.clone(), self.flash.clone());
        self.put_grid("Scroll", &moved, &moved_mask, attrs, flash)
    }

    /// In the selection (or the whole layer), the pixels of one colour made another (the Next painter's recolour,
    /// the left colour made the right one): one undo step. Gives how many changed.
    pub fn recolour(&mut self, inside: Option<&dyn Fn(i32, i32) -> bool>, from: u8, to: u8) -> usize {
        if from == to || !self.is_indexed() {
            return 0;
        }
        let Some((pixels, mask)) = self.layer_grid() else { return 0 };
        let w = self.width as i32;
        let points: Vec<Pt> = (0..pixels.len())
            .filter(|&i| pixels[i] == from && mask[i] > 0)
            .map(|i| (i as i32 % w, i as i32 / w))
            .filter(|&(x, y)| inside.is_none_or(|f| f(x, y)))
            .collect();
        if points.is_empty() {
            return 0;
        }
        self.cancel_stroke();
        self.begin_stroke("Recolour");
        let n = self.plot_all(&points, Ink::Index(to));
        self.end_stroke();
        n
    }
}

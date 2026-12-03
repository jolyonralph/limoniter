//! The cells of the cell machines on a page: their attributes as they are now, kept up to date by strokes, painting
//! their bits with the colours hidden, turning cells' bits over, and putting every cell's colours in number order.

use super::*;
use crate::paint::cell_attrs;
use crate::paint::format::CellRule;

impl Page {
    /// The number of a cell (row by row), if the picture has cells and it is one of them.
    pub fn cell_number(&self, cx: i32, cy: i32) -> Option<usize> {
        let rule = self.format.cells?;
        let (across, down) = (self.width.div_ceil(rule.width), self.height.div_ceil(rule.height));
        (cx >= 0 && cy >= 0 && (cx as usize) < across && (cy as usize) < down).then(|| cy as usize * across + cx as usize)
    }

    /// A cell's place on the page.
    pub fn cell_rect(&self, cx: i32, cy: i32) -> Rect {
        let Some(rule) = self.format.cells else { return Rect::empty() };
        let (cw, ch) = (rule.width as i32, rule.height as i32);
        Rect::new(cx * cw, cy * ch, (cx + 1) * cw, (cy + 1) * ch).intersect(self.rect())
    }

    /// The cell a page pixel is in.
    pub fn cell_at(&self, (x, y): Pt) -> Option<(i32, i32)> {
        let rule = self.format.cells?;
        (x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32).then(|| (x / rule.width as i32, y / rule.height as i32))
    }

    /// Every cell, as (across, down).
    fn all_cells(&self) -> Vec<(i32, i32)> {
        let Some(rule) = self.format.cells else { return Vec::new() };
        let (across, down) = (self.width.div_ceil(rule.width) as i32, self.height.div_ceil(rule.height) as i32);
        (0..down).flat_map(|cy| (0..across).map(move |cx| (cx, cy))).collect()
    }

    /// A cell's pixels, from the whole picture's seen colours.
    fn cell_pixels(&self, seen: &[u8], cx: i32, cy: i32) -> Vec<u8> {
        let r = self.cell_rect(cx, cy);
        (r.y0..r.y1).flat_map(|y| (r.x0..r.x1).map(move |x| seen[y as usize * self.width + x as usize])).collect()
    }

    fn kept_attr(&self, cx: i32, cy: i32) -> Option<CellAttr> {
        self.cell_number(cx, cy).and_then(|i| self.cell_attrs.get(i).copied().flatten())
    }

    /// A cell's attributes as they are now: those kept, while they fit its pixels, or else worked out from them.
    pub fn attr_now(&self, seen: &[u8], cx: i32, cy: i32) -> Option<CellAttr> {
        let rule = self.format.cells.filter(CellRule::keeps_bits)?;
        Some(cell_attrs::now(&rule, self.background, self.format.id, self.kept_attr(cx, cy), &self.cell_pixels(seen, cx, cy)))
    }

    /// Every cell's attributes as they are now, row by row.
    pub fn attrs_now(&self, seen: &[u8]) -> Vec<CellAttr> {
        self.all_cells().into_iter().filter_map(|(cx, cy)| self.attr_now(seen, cx, cy)).collect()
    }

    /// Keeps every cell's attributes as they are now (no step of its own).
    pub(super) fn set_all_attrs(&mut self, seen: &[u8]) {
        let now = self.attrs_now(seen);
        self.cell_attrs = now.into_iter().map(Some).collect();
    }

    /// Whether painting sets and clears the cells' bits: their colours are hidden, or the attribute lock is on.
    pub(super) fn bits_painting(&self) -> bool {
        (self.colours_hidden || self.keep_cell_colours) && !self.attrs_only && self.format.cells.is_some() && self.is_indexed() && self.plane.is_none() && self.stroke.as_ref().is_none_or(|s| s.grey.is_none())
    }

    /// What painting a bit at a page pixel puts there: the cell's INK for a set bit (any ink but 0, or a dark colour),
    /// its PAPER for a clear one (the background and the bit pair 11 in multicolour).
    pub(super) fn bit_ink(&self, x: i32, y: i32, ink: Ink) -> Ink {
        let set = match ink {
            Ink::Index(i) => i != 0,
            Ink::Rgb(c) => u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2]) < 1275,
        };
        let (Some(rule), Some((cx, cy))) = (self.format.cells, self.cell_at((x, y))) else { return Ink::Index(0) };
        let Some(a) = self.kept_attr(cx, cy) else { return Ink::Index(0) };
        let shown = cell_attrs::colours(&rule, self.background, a);
        Ink::Index(shown[usize::from(if set { cell_attrs::all_set(&rule) } else { 0 })])
    }

    /// Brings the attributes of the cells a stroke changed up to date: `before` and `after` are what was seen.
    pub(super) fn attrs_after_stroke(&mut self, before: &[u8], after: &[u8], dirty: Rect) {
        let Some(rule) = self.format.cells.filter(CellRule::keeps_bits) else { return };
        let dirty = dirty.intersect(self.rect());
        if dirty.is_empty() {
            return;
        }
        let (cw, ch) = (rule.width as i32, rule.height as i32);
        for cy in dirty.y0 / ch..=(dirty.y1 - 1) / ch {
            for cx in dirty.x0 / cw..=(dirty.x1 - 1) / cw {
                let (b, a) = (self.cell_pixels(before, cx, cy), self.cell_pixels(after, cx, cy));
                let Some(i) = self.cell_number(cx, cy).filter(|_| a != b) else { continue };
                // Attributes that already fit what the cell is now were set for it (by the cell colours tool during
                // this stroke) or still hold every colour in its role: they stay as they are.
                if self.cell_attrs.get(i).copied().flatten().is_some_and(|k| cell_attrs::fits(&rule, self.background, k, &a)) {
                    continue;
                }
                // Attributes that no longer fit what the cell was (it was changed some other way) count as never set.
                let kept = self.cell_attrs.get(i).copied().flatten().filter(|k| cell_attrs::fits(&rule, self.background, *k, &b));
                let new = cell_attrs::after_change(&rule, self.background, self.format.id, kept, &b, &a);
                if let Some(slot) = self.cell_attrs.get_mut(i) {
                    *slot = Some(new);
                }
            }
        }
    }

    /// The cells with any pixel in the selection, or all of them with none.
    pub fn cells_touched(&self, inside: Option<&dyn Fn(i32, i32) -> bool>, area: Rect) -> Vec<(i32, i32)> {
        let Some(rule) = self.format.cells else { return Vec::new() };
        let area = area.intersect(self.rect());
        if area.is_empty() {
            return Vec::new();
        }
        let (cw, ch) = (rule.width as i32, rule.height as i32);
        let mut out = Vec::new();
        for cy in area.y0 / ch..=(area.y1 - 1) / ch {
            for cx in area.x0 / cw..=(area.x1 - 1) / cw {
                let r = self.cell_rect(cx, cy).intersect(area);
                let hit = match inside {
                    Some(f) => (r.y0..r.y1).any(|y| (r.x0..r.x1).any(|x| f(x, y))),
                    None => !r.is_empty(),
                };
                if hit {
                    out.push((cx, cy));
                }
            }
        }
        out
    }

    /// Turns every bit of these cells over, INK and PAPER left as they are, so that each cell's picture is turned
    /// inside out: one undo step. Gives the rectangle that changed.
    pub fn invert_cells(&mut self, cells: &[(i32, i32)]) -> Option<Rect> {
        let rule = self.format.cells?;
        if cells.is_empty() || self.layers[self.current].props.locked {
            return None;
        }
        self.cancel_stroke();
        let seen = flatten::flatten(self).index;
        self.begin_stroke("Invert the cells' pixels");
        for &(cx, cy) in cells {
            let Some(a) = self.attr_now(&seen, cx, cy) else { continue };
            // The roles are kept as they are, so the bits turn over rather than the colours being worked out again.
            if let Some(slot) = self.cell_number(cx, cy).and_then(|i| self.cell_attrs.get_mut(i)) {
                *slot = Some(a);
            }
            let cell = self.cell_pixels(&seen, cx, cy);
            let turned = cell_attrs::inverted(&rule, self.background, a, &cell);
            let r = self.cell_rect(cx, cy);
            let places = (r.y0..r.y1).flat_map(|y| (r.x0..r.x1).map(move |x| (x, y)));
            for (k, (x, y)) in places.enumerate() {
                if turned[k] != cell[k] {
                    self.plot_resolved(x, y, Ink::Index(turned[k]));
                }
            }
        }
        self.end_stroke()
    }

    /// Changes these cells' INK and PAPER round and turns their bits over, so that they look the same but are kept the
    /// other way round: one undo step. False when nothing changed (multicolour cells can't be swapped).
    pub fn swap_cells(&mut self, cells: &[(i32, i32)]) -> bool {
        let Some(rule) = self.format.cells else { return false };
        self.cancel_stroke();
        let seen = flatten::flatten(self).index;
        let before = self.cell_attrs.clone();
        let mut after = before.clone();
        for &(cx, cy) in cells {
            if let (Some(a), Some(i)) = (self.attr_now(&seen, cx, cy), self.cell_number(cx, cy))
                && let Some(s) = cell_attrs::swapped(&rule, a)
                && let Some(slot) = after.get_mut(i)
            {
                *slot = Some(s);
            }
        }
        if after == before {
            return false;
        }
        self.commit("Swap INK and PAPER", vec![Edit::Attrs { before, after }], self.current);
        true
    }

    /// Puts every cell's colours in number order, the lower the PAPER and the higher the INK, turning the bits over
    /// where a cell is changed round, so that the picture looks exactly the same: one undo step, done once over the
    /// whole screen. Gives how many cells changed.
    pub fn normalise_cells(&mut self) -> usize {
        let Some(rule) = self.format.cells else { return 0 };
        self.cancel_stroke();
        let seen = flatten::flatten(self).index;
        let before = self.cell_attrs.clone();
        let mut after = before.clone();
        let mut changed = 0;
        for (cx, cy) in self.all_cells() {
            let (Some(a), Some(i)) = (self.attr_now(&seen, cx, cy), self.cell_number(cx, cy)) else { continue };
            let n = cell_attrs::normalised(&rule, a);
            if n != a
                && let Some(slot) = after.get_mut(i)
            {
                *slot = Some(n);
                changed += 1;
            }
        }
        if changed > 0 {
            self.commit("Normalise the cells' colour order", vec![Edit::Attrs { before, after }], self.current);
        }
        changed
    }

    /// The picture's raw bitmap, as greys: set bits black and clear bits white (multicolour's bit pairs as four greys).
    /// `seen` is what is seen of the whole picture.
    pub fn bitmap_greys(&self, seen: &[u8]) -> Vec<u8> {
        let Some(rule) = self.format.cells else { return Vec::new() };
        let mut out = vec![255u8; seen.len()];
        for (cx, cy) in self.all_cells() {
            let Some(a) = self.attr_now(seen, cx, cy) else { continue };
            let r = self.cell_rect(cx, cy);
            for y in r.y0..r.y1 {
                for x in r.x0..r.x1 {
                    let at = y as usize * self.width + x as usize;
                    let bits = cell_attrs::bits_of(&rule, self.background, a, seen[at]).unwrap_or(0);
                    out[at] = cell_attrs::bit_grey(&rule, bits);
                }
            }
        }
        out
    }
}

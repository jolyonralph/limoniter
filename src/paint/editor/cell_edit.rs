//! What the Spectrum screen designer did with cells, in Paint: the Select cells tool (a rectangle snapped to whole
//! cells), the cells selected (or the whole screen) copied, cut, pasted where a click puts their top left cell,
//! flipped either way and cleared, all with their colours; the screen scrolled a pixel or a cell at a time, wrapping
//! round; FLASH given to the cells the cell colours tool paints; text in the ROM's letters put at a cell as PRINT AT
//! puts it and written as PRINT writes it; and what the status line says of the pixel under the pointer (its AT row
//! and column, its cell's colours, and the addresses of its bitmap byte and attribute).

use super::{Button, Editor, SelectShape, Tool};
use crate::i18n::tr;
use crate::paint::cell_attrs::{self, CellAttr};
use crate::paint::page::{CellBlock, CellClip, Ink, Rect};
use crate::paint::raster::Pt;
use crate::paint::text;

/// The cell machines' state in the editor.
#[derive(Clone, Debug, Default)]
pub struct CellEdit {
    /// The Select cells tool is in hand: the rectangle selection snaps to whole cells.
    pub select_cells: bool,
    /// Cells copied, with their colours.
    pub clip: Option<CellClip>,
    /// A paste is waiting for the click that says where its top left cell goes.
    pub pasting: bool,
    /// FLASH for the cells the cell colours tool paints, and for text written as PRINT does.
    pub flash: bool,
}

/// The names of the steps made here, in the language chosen; None for others.
pub fn step_name(name: &str) -> Option<String> {
    let known = [("Next palette", tr("Next palette")), ("Recolour", tr("Recolour")), ("Paste cells", tr("Paste cells")), ("Cut cells", tr("Cut cells")), ("Flip cells", tr("Flip cells")), ("Clear cells", tr("Clear cells")), ("Scroll", tr("Scroll"))];
    known.iter().find(|(e, _)| *e == name).map(|(_, t)| t.to_string())
}

/// The pixels of each character's square that its letter doesn't cover: where PRINT puts PAPER.
pub(super) fn print_paper(bitmap: &text::Bitmap, at: Pt) -> Vec<Pt> {
    let mut out = Vec::new();
    for &(x0, y0, size) in &bitmap.boxes {
        for y in y0..y0 + size {
            for x in x0..x0 + size {
                if bitmap.at(x, y) < 128 {
                    out.push((at.0 + x, at.1 + y));
                }
            }
        }
    }
    out
}

impl Editor {
    /// Whether the picture has cells these commands work on (two colours, or three and the background, kept as bits).
    pub fn has_bit_cells(&self) -> bool {
        self.page.cells_across_down().is_some()
    }

    /// Takes up the Select cells tool: a rectangle selection that snaps to whole cells.
    pub fn take_select_cells(&mut self) {
        if !self.has_bit_cells() {
            return;
        }
        self.select_tool(Tool::Select(SelectShape::Rectangle));
        self.cell_edit.select_cells = true;
    }

    /// Whether the Select cells tool is in hand.
    pub fn selecting_cells(&self) -> bool {
        self.cell_edit.select_cells && self.tool == Tool::Select(SelectShape::Rectangle)
    }

    /// Two corners of a rectangle selection moved out to the edges of the cells they are in, with the Select cells tool.
    pub(super) fn cell_corners(&self, a: Pt, b: Pt) -> (Pt, Pt) {
        let Some(rule) = self.page.format.cells.filter(|_| self.selecting_cells()) else { return (a, b) };
        let (cw, ch) = (rule.width as i32, rule.height as i32);
        let (x0, y0, x1, y1) = (a.0.min(b.0).div_euclid(cw) * cw, a.1.min(b.1).div_euclid(ch) * ch, a.0.max(b.0).div_euclid(cw) * cw + cw - 1, a.1.max(b.1).div_euclid(ch) * ch + ch - 1);
        ((x0, y0), (x1, y1))
    }

    /// The cells the commands work on: every cell the selection touches, as a block, or with none the whole screen.
    pub fn chosen_cells(&self) -> Option<CellBlock> {
        let rule = self.page.format.cells?;
        let every = self.page.every_cell()?;
        let Some(sel) = &self.selection else { return Some(every) };
        let r = sel.bounds.intersect(self.page.rect());
        if r.is_empty() {
            return Some(every);
        }
        let (cw, ch) = (rule.width as i32, rule.height as i32);
        let (cx0, cy0) = (r.x0 / cw, r.y0 / ch);
        Some((cx0, cy0, (r.x1 - 1) / cw - cx0 + 1, (r.y1 - 1) / ch - cy0 + 1))
    }

    /// Whether the commands work on the cells selected (false: on the whole screen).
    pub fn cells_selected(&self) -> bool {
        self.selection.is_some()
    }

    fn cells_done(&mut self, done: bool) -> bool {
        if done {
            self.refresh_all();
            self.touch();
        }
        done
    }

    /// The cells chosen copied, with their colours.
    pub fn copy_cells(&mut self) -> bool {
        self.cancel();
        let clip = self.chosen_cells().and_then(|b| self.page.copy_cells(b));
        let any = clip.is_some();
        if any {
            self.cell_edit.clip = clip;
        }
        any
    }

    /// The cells chosen copied, and left as PAPER in the colours chosen: one undo step.
    pub fn cut_cells(&mut self) -> bool {
        if !self.copy_cells() {
            return false;
        }
        let (paper, ink, flash) = (self.bg, self.fg, self.cell_edit.flash);
        let Some(block) = self.chosen_cells() else { return false };
        let done = self.page.change_cells("Cut cells", block, |c| c.clear(paper, ink, flash));
        self.cells_done(done)
    }

    /// The cells chosen made PAPER all over in the colours chosen: one undo step.
    pub fn clear_cells(&mut self) -> bool {
        self.cancel();
        let (paper, ink, flash) = (self.bg, self.fg, self.cell_edit.flash);
        let Some(block) = self.chosen_cells() else { return false };
        let done = self.page.change_cells("Clear cells", block, |c| c.clear(paper, ink, flash));
        self.cells_done(done)
    }

    /// The cells chosen flipped left for right (or top for bottom), pixels and colours together: one undo step.
    pub fn flip_cells(&mut self, across: bool) -> bool {
        self.cancel();
        let Some(block) = self.chosen_cells() else { return false };
        let done = self.page.change_cells("Flip cells", block, |c| if across { c.flip_across() } else { c.flip_down() });
        self.cells_done(done)
    }

    /// Waits for the click that puts the cells copied down. False when nothing has been copied.
    pub fn start_cell_paste(&mut self) -> bool {
        let fits = self.cell_edit.clip.as_ref().zip(self.page.format.cells).is_some_and(|(c, r)| c.cell_w == r.width && c.cell_h == r.height);
        self.cell_edit.pasting = fits && self.has_bit_cells();
        self.cell_edit.pasting
    }

    /// The cells copied put down with their top left cell at the cell of `p`: one undo step.
    pub fn paste_cells_at(&mut self, p: Pt) -> bool {
        let (Some(clip), Some((cx, cy))) = (self.cell_edit.clip.clone(), self.page.cell_at(p)) else { return false };
        let done = self.page.paste_cells("Paste cells", &clip, cx, cy);
        self.cells_done(done)
    }

    /// A press while a paste waits puts the cells down there. True when the press was taken.
    pub(super) fn cell_paste_press(&mut self, p: Pt) -> bool {
        if !self.cell_edit.pasting {
            return false;
        }
        self.cell_edit.pasting = false;
        self.paste_cells_at(p);
        true
    }

    /// Where a paste waiting would go, as the part of the page it covers.
    pub fn cell_paste_outline(&self) -> Option<Rect> {
        let clip = self.cell_edit.clip.as_ref().filter(|_| self.cell_edit.pasting)?;
        let (cx, cy) = self.page.cell_at(self.pointer)?;
        let (x0, y0) = (cx * clip.cell_w as i32, cy * clip.cell_h as i32);
        Some(Rect::new(x0, y0, x0 + (clip.across * clip.cell_w) as i32, y0 + (clip.down * clip.cell_h) as i32))
    }

    /// Whether the screen can be scrolled round: a picture with cells, or a Spectrum Next screen.
    pub fn can_scroll(&self) -> bool {
        self.has_bit_cells() || crate::paint::next_files::mode_of(self.page.format.id).is_some()
    }

    /// The whole screen moved round by (dx, dy) pixels or cells (8 pixels on a Next screen): one undo step.
    pub fn scroll_screen(&mut self, dx: i32, dy: i32, by_cell: bool) -> bool {
        self.cancel();
        let done = if self.has_bit_cells() {
            self.page.scroll_cells(dx, dy, by_cell)
        } else if self.can_scroll() {
            let step = if by_cell { 8 } else { 1 };
            self.page.scroll_round(dx * step, dy * step)
        } else {
            false
        };
        self.cells_done(done)
    }

    /// In the selection (or everywhere), the left colour made the right one: one undo step. Gives how many changed.
    pub fn recolour_selection(&mut self) -> usize {
        self.cancel();
        let (from, to) = (self.fg, self.bg);
        let n = match &self.selection {
            Some(sel) => {
                let sel = sel.clone();
                let inside = move |x: i32, y: i32| sel.contains(x, y);
                self.page.recolour(Some(&inside), from, to)
            }
            None => self.page.recolour(None, from, to),
        };
        self.cells_done(n > 0);
        n
    }

    /// Turns the attribute lock on or off: on, drawing changes only pixels and every cell keeps its colours.
    pub fn set_keep_cell_colours(&mut self, keep: bool) {
        self.cancel();
        self.page.keep_cell_colours = keep;
    }

    /// The cell colours tool's FLASH: the cell painted gets it.
    pub(super) fn flash_cell(&mut self, cx: i32, cy: i32) {
        let on = self.cell_edit.flash;
        if let Some(slot) = self.page.cell_number(cx, cy).and_then(|i| self.page.flash.get_mut(i)) {
            *slot = on;
        }
    }

    /// Where text goes: at a character cell, as PRINT AT puts it, when the font says so.
    pub(super) fn text_place(&self, p: Pt) -> Pt {
        let font = &self.aids.font;
        if font.is_bitmap() && font.at_cells { (p.0.div_euclid(8) * 8, p.1.div_euclid(8) * 8) } else { p }
    }

    /// After text written as PRINT writes it: each cell a character covers takes its INK and PAPER in those roles
    /// (and the FLASH chosen), as the Spectrum keeps them, part of the same step.
    pub(super) fn print_cells(&mut self, t: &crate::paint::aids::TextEdit) {
        let font = self.aids.font.clone();
        let Some(rule) = self.page.format.cells.filter(|r| r.keeps_bits() && !r.background) else { return };
        if !font.is_bitmap() || !font.print || self.page.plane.is_some() {
            return;
        }
        let other = if t.button == Button::Left { Button::Right } else { Button::Left };
        let (Ink::Index(ink), Ink::Index(paper)) = (self.ink(t.button), self.ink(other)) else { return };
        let at = self.text_place(t.at);
        let rendered = text::render(&font, &t.text, (self.page.width as i32 - at.0).max(1), 0);
        let seen = self.page.flatten().index;
        let (cw, ch) = (rule.width as i32, rule.height as i32);
        let (mut attrs, mut flash) = (Vec::new(), Vec::new());
        for &(x0, y0, size) in &rendered.bitmap.boxes {
            let (x0, y0) = (at.0 + x0, at.1 + y0);
            for cy in y0.div_euclid(ch)..(y0 + size).div_euclid(ch) {
                for cx in x0.div_euclid(cw)..(x0 + size).div_euclid(cw) {
                    let r = self.page.cell_rect(cx, cy);
                    let (Some(i), Some(now)) = (self.page.cell_number(cx, cy), self.page.attr_now(&seen, cx, cy)) else { continue };
                    if r.x0 < x0 || r.y0 < y0 || r.x1 > x0 + size || r.y1 > y0 + size {
                        continue;
                    }
                    // The cell's brightness is what its pixels came to.
                    let bright = if rule.shared_bright { now.paper() & 8 } else { 0 };
                    let tone = |c: u8| if rule.shared_bright { (c & 7) | bright } else { c };
                    let wanted = CellAttr::two(tone(paper), tone(ink));
                    let cell: Vec<u8> = (r.y0..r.y1).flat_map(|y| (r.x0..r.x1).map(move |x| (x, y))).map(|(x, y)| seen[y as usize * self.page.width + x as usize]).collect();
                    if cell_attrs::fits(&rule, self.page.background, wanted, &cell) {
                        attrs.push((i, wanted));
                    }
                    flash.push((i, self.cell_edit.flash));
                }
            }
        }
        if self.page.amend_last_cells(&attrs, &flash) {
            self.refresh_all();
        }
    }

    /// What the status line says of the pixel at `p` on a Spectrum or Timex screen: the pixel, its AT row and column,
    /// its cell's INK, PAPER, BRIGHT and FLASH, and the addresses of its bitmap byte and attribute. On a Next screen,
    /// its colour and the byte it is kept in (`next_files::status`).
    pub fn zx_status(&self, p: Pt) -> Option<String> {
        if let Some(next) = crate::paint::next_files::status(&self.page, p) {
            return Some(next);
        }
        let id = self.page.format.id;
        if !matches!(id, "zx-spectrum" | "zx-timex-hicolour") || p.0 < 0 || p.1 < 0 || p.0 >= 256 || p.1 >= 192 {
            return None;
        }
        let (cx, cy) = self.page.cell_at(p)?;
        let mut flat = crate::paint::flatten::Flat::new(&self.page);
        let r = self.page.cell_rect(cx, cy);
        crate::paint::flatten::flatten_rect(&self.page, &mut flat, r);
        let a = self.page.attr_now(&flat.index, cx, cy)?;
        let (x, y) = (p.0 as usize, p.1 as usize);
        let bright = a.paper() >= 8 || a.ink() >= 8;
        let flash = self.page.cell_number(cx, cy).and_then(|i| self.page.flash.get(i).copied()).unwrap_or(false);
        let byte = 0x4000 + crate::zx_screen::row_offset(y) + x / 8;
        let attribute = if id == "zx-timex-hicolour" { 0x6000 + crate::zx_screen::row_offset(y) + x / 8 } else { 0x5800 + (y / 8) * 32 + x / 8 };
        let (ink, paper) = (a.ink() & 7, a.paper() & 7);
        let mut out = crate::i18n::tf!("AT {},{}  INK {ink} PAPER {paper}", y / 8, x / 8);
        if bright {
            out.push_str(" BRIGHT");
        }
        if flash {
            out.push_str(" FLASH");
        }
        out.push_str(&crate::i18n::tf!("  bitmap ${byte:04X} attribute ${attribute:04X}"));
        Some(out)
    }
}

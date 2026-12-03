//! The cell machines in the editor: the Paint cell colours tool taken up and put down, the two views of a cell page
//! (its raw bitmap with the colours hidden, and its attributes with the bitmap hidden), turning a cell's bits over, and
//! putting every cell's colours in number order.

use super::{Editor, Tool};
use crate::i18n::tr;
use crate::paint::raster::Pt;

/// The names of the steps made here, in the language chosen; None for others.
pub fn step_name(name: &str) -> Option<String> {
    let known = [
        ("Invert the cells' pixels", tr("Invert the cells' pixels")),
        ("Swap INK and PAPER", tr("Swap INK and PAPER")),
        ("Normalise the cells' colour order", tr("Normalise the cells' colour order")),
    ];
    known.iter().find(|(e, _)| *e == name).map(|(_, t)| t.to_string())
}

impl Editor {
    /// Takes up the Paint cell colours tool, or, when it is in hand, puts it down for the tool used before it.
    pub fn toggle_cell_tool(&mut self) {
        if self.page.format.cells.is_none() {
            return;
        }
        if self.tool == Tool::CellColours {
            let back = if self.before_cells == Tool::CellColours { Tool::Dotted } else { self.before_cells };
            self.select_tool(back);
        } else {
            self.before_cells = self.tool;
            self.select_tool(Tool::CellColours);
        }
    }

    /// Whether the cells' colours are shown (the Layers panel's Cell colours row).
    pub fn cell_colours_shown(&self) -> bool {
        !self.page.colours_hidden
    }

    /// Whether the cells' bitmap is shown (the Layers panel's Bitmap row; hidden is the attributes-only view).
    pub fn bitmap_shown(&self) -> bool {
        !self.page.attrs_only
    }

    /// Shows or hides the cells' colours. Hidden, the raw bitmap shows and painting sets and clears bits. Only one of
    /// the two rows is hidden at a time: hiding one shows the other.
    pub fn show_cell_colours(&mut self, shown: bool) {
        if self.page.format.cells.is_none() || self.page.colours_hidden == !shown {
            return;
        }
        self.cancel();
        self.page.colours_hidden = !shown;
        if !shown {
            self.page.attrs_only = false;
        }
        self.refresh_all();
    }

    /// Shows or hides the cells' bitmap. Hidden, each cell shows as its PAPER with its INK inset.
    pub fn show_bitmap(&mut self, shown: bool) {
        if self.page.format.cells.is_none() || self.page.attrs_only == !shown {
            return;
        }
        self.cancel();
        self.page.attrs_only = !shown;
        if !shown {
            self.page.colours_hidden = false;
        }
        self.refresh_all();
    }

    fn cells_changed(&mut self, done: bool) -> bool {
        if done {
            self.refresh_all();
            self.touch();
        }
        done
    }

    /// The cells a command works on: the one at `at`, or with none every cell the selection touches (every cell with
    /// nothing selected).
    fn cells_for(&self, at: Option<Pt>) -> Vec<(i32, i32)> {
        match (at, &self.selection) {
            (Some(p), _) => self.page.cell_at(p).into_iter().collect(),
            (None, Some(sel)) => {
                let inside = |x: i32, y: i32| sel.contains(x, y);
                self.page.cells_touched(Some(&inside), sel.bounds)
            }
            // With nothing selected, the whole screen, as the Spectrum screen designer's commands worked.
            (None, None) => self.page.cells_touched(None, self.page.rect()),
        }
    }

    /// Turns every bit of a cell over (the one at `at`, or every cell the selection touches): one undo step.
    pub fn invert_cells(&mut self, at: Option<Pt>) -> bool {
        self.cancel();
        let cells = self.cells_for(at);
        let done = self.page.invert_cells(&cells).is_some();
        self.cells_changed(done)
    }

    /// Changes a cell's INK and PAPER round, keeping its look (the one at `at`, or every cell the selection touches):
    /// one undo step.
    pub fn swap_cells(&mut self, at: Option<Pt>) -> bool {
        self.cancel();
        let cells = self.cells_for(at);
        let done = self.page.swap_cells(&cells);
        self.cells_changed(done)
    }

    /// Puts every cell's colours in number order, once, over the whole picture. Gives how many cells changed.
    pub fn normalise_cells(&mut self) -> usize {
        self.cancel();
        let n = self.page.normalise_cells();
        self.cells_changed(n > 0);
        n
    }

    /// What the cell colours tool paints, for the title bar: INK and PAPER, or which of a multicolour cell's colours.
    pub fn cell_tool_note(&self) -> String {
        match self.page.format.cells {
            Some(r) if r.background => {
                let slot = self.cell_slot.clamp(1, 3);
                let pair = ["01", "10", "11"][slot - 1];
                crate::i18n::tf!("Cell colours: colour {slot} (bits {pair}); 1, 2, 3 choose")
            }
            _ => crate::i18n::tr("Cell colours: left paints INK, right paints PAPER").to_string(),
        }
    }

    /// Whether a command on the selection's cells has any to work on.
    pub fn has_selected_cells(&self) -> bool {
        self.page.format.cells.is_some() && !self.cells_for(None).is_empty()
    }

    /// The keys of the Paint cell colours tool: `x` turns the bits of the cell under the pointer over and `X` changes
    /// its INK and PAPER round. True when the key was taken.
    pub(super) fn cell_key(&mut self, c: char) -> bool {
        if self.tool != Tool::CellColours || self.page.format.cells.is_none() {
            return false;
        }
        let at = Some(self.pointer);
        match c {
            'x' => {
                self.invert_cells(at);
            }
            'X' => {
                self.swap_cells(at);
            }
            // A multicolour cell's colour to paint: 1, 2 or 3, the bit pairs 01, 10 and 11.
            '1' | '2' | '3' if self.page.format.cells.is_some_and(|r| r.background) => {
                self.cell_slot = c.to_digit(10).unwrap_or(1) as usize;
            }
            _ => return false,
        }
        true
    }
}

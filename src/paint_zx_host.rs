//! The Spectrum screen designer's ways in Paint's window: every way into the old designer (Tools, ZX Spectrum and Next,
//! Screen designer; a .scr in front; the picture converter; the Ripper) opening a Spectrum picture in Paint, and the
//! cell commands of the Mode and Picture menus (`paint::editor::cell_edit` does the work).

use super::*;

/// What the cell commands ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CellAct {
    /// Mode, Select cells: a rectangle selection snapped to whole cells.
    SelectCells,
    /// Mode, Drawing colours the cells: off is the attribute lock.
    ColourCells,
    /// Mode, FLASH for the cells painted.
    Flash,
    Copy,
    Cut,
    /// Then a click says where the top left cell goes.
    Paste,
    FlipAcross,
    FlipDown,
    Clear,
    /// Picture, Scroll: by (dx, dy) pixels, or cells when true.
    Scroll(i8, i8, bool),
}

impl Limoniter {
    /// Tools, ZX Spectrum and Next, Screen designer: the Spectrum screen in front opened in Paint, or with none a new
    /// Spectrum picture.
    pub(super) fn open_spectrum_in_paint(&mut self) {
        if !self.no_file() && self.docs[self.active].paint.is_none() && self.docs[self.active].path_or_name().extension().is_some_and(|e| e.eq_ignore_ascii_case("scr")) {
            let name = self.docs[self.active].path_or_name().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if self.open_scr_in_paint(&self.document_bytes(), &name) {
                return;
            }
        }
        if let Some(format) = crate::paint::format::preset("zx-spectrum") {
            self.open_paint_new(format);
        }
    }

    /// A Spectrum screen's bytes (a .scr, 6912 bytes, or 6144 without colours) opened as a new picture in Paint.
    /// False when they aren't one.
    pub(super) fn open_scr_in_paint(&mut self, scr: &[u8], name: &str) -> bool {
        let name = if name.to_lowercase().ends_with(".scr") { name.to_string() } else { "screen.scr".to_string() };
        match crate::paint::cell_files::decode(&name, scr) {
            Ok(mut page) => {
                if let Some(i) = super::paint_host::clash_group(&page.format) {
                    page.format.clash = self.paint_prefs.clash[i];
                }
                self.open_paint_page(page, None);
                true
            }
            Err(_) => false,
        }
    }

    /// Whether a cell command can be used on the picture in front.
    pub(super) fn paint_cell_can(&self, act: CellAct) -> bool {
        let Some(e) = self.paint_tab_ref().map(|t| &t.editor) else { return false };
        match act {
            CellAct::ColourCells | CellAct::Flash => e.page.format.cells.is_some_and(|c| c.keeps_bits()),
            CellAct::Paste => e.has_bit_cells() && e.cell_edit.clip.is_some(),
            CellAct::Scroll(..) => e.can_scroll(),
            _ => e.has_bit_cells(),
        }
    }

    /// Whether a cell command's menu item is ticked; None for those that aren't switches.
    pub(super) fn paint_cell_ticked(&self, act: CellAct) -> Option<bool> {
        let e = &self.paint_tab_ref()?.editor;
        match act {
            CellAct::SelectCells => Some(e.selecting_cells()),
            CellAct::ColourCells => Some(!e.page.keep_cell_colours),
            CellAct::Flash => Some(e.cell_edit.flash),
            _ => None,
        }
    }

    pub(super) fn paint_cell_act(&mut self, act: CellAct) {
        if act == CellAct::ColourCells {
            let group = self.paint_tab().and_then(|tab| {
                let keep = !tab.editor.page.keep_cell_colours;
                tab.editor.set_keep_cell_colours(keep);
                super::paint_host::clash_group(&tab.editor.page.format).map(|i| (i, !keep))
            });
            if let Some((i, colour)) = group {
                self.paint_prefs.colour_cells[i] = colour;
                self.save_settings_if_changed();
            }
            return;
        }
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        match act {
            CellAct::SelectCells => e.take_select_cells(),
            CellAct::Flash => e.cell_edit.flash = !e.cell_edit.flash,
            CellAct::Copy => {
                e.copy_cells();
            }
            CellAct::Cut => {
                e.cut_cells();
            }
            CellAct::Paste => {
                e.start_cell_paste();
            }
            CellAct::FlipAcross | CellAct::FlipDown => {
                e.flip_cells(act == CellAct::FlipAcross);
            }
            CellAct::Clear => {
                e.clear_cells();
            }
            CellAct::Scroll(dx, dy, by_cell) => {
                e.scroll_screen(i32::from(dx), i32::from(dy), by_cell);
            }
            CellAct::ColourCells => {}
        }
    }

    /// The screenshot step: a Spectrum (or, with "next", a Next) picture with text written as PRINT does and the
    /// pointer over it, so that the status line says where its pixel is kept.
    pub(super) fn paint_zx_step(&mut self, how: &str) {
        let id = if how.contains("next") { "next-layer2-256" } else { "zx-spectrum" };
        let Some(format) = crate::paint::format::preset(id) else { return };
        self.open_paint_new(format);
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        e.view.cell_grid = !how.contains("next");
        let font = crate::paint::text::FontSpec { at_cells: true, print: true, ..crate::paint::text::FontSpec::default() };
        for (line, (ink, paper, text)) in [(15u8, 9u8, "10 PRINT AT 2,1;\"HELLO\""), (14, 0, "Limonite Paint \u{A9} 2026"), (0, 13, "INK 0: PAPER 5: BRIGHT 1")].into_iter().enumerate() {
            e.fg = ink;
            e.bg = paper;
            e.set_font(font.clone());
            e.select_tool(crate::paint::editor::Tool::Text);
            e.start_text((8, 16 + line as i32 * 24), crate::paint::editor::Button::Left);
            e.type_str(text);
            e.commit_text();
        }
        e.select_tool(crate::paint::editor::Tool::Dotted);
        e.pointer = (20, 18);
    }
}

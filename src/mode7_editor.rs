//! The Mode 7 teletext editor's window contents: the 40 by 25 page drawn as the preview draws it, typed on with a
//! cursor, drawn on with the mouse a sixth of a mosaic at a time, with the control codes put down from a row of
//! buttons and shown as marks when asked for. Select, copy, paste and fill work on rectangles; every change can be
//! undone. The page is held as the BBC holds it (bytes in screen memory), so what's saved is what was drawn.

use crate::mode7_page::{self as page, COLS, Page, ROWS, Subpage, Tti};
use crate::retro_screens::TELETEXT;
use crate::screen::paint_cell;
use crate::theme;
use eframe::egui::{self, Align2, Color32, FontId, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// What the mouse does on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// A click puts the cursor there, to type.
    Type,
    /// A click sets or clears a sixth of a mosaic; dragging carries on as the first click did.
    Mosaic,
    /// Drag across a rectangle to copy, cut, fill or clear.
    Select,
}

/// What the editor asks its window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Open,
    Save,
    SaveAs,
    /// Show the page on the built-in BBC Micro.
    Run,
    Close,
}

/// A rectangle copied: its width and its bytes by rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub width: usize,
    pub bytes: Vec<u8>,
}

/// A rectangle of the page, rows and columns both inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub row0: usize,
    pub col0: usize,
    pub row1: usize,
    pub col1: usize,
}

impl Area {
    fn of(a: (usize, usize), b: (usize, usize)) -> Area {
        Area { row0: a.0.min(b.0), col0: a.1.min(b.1), row1: a.0.max(b.0), col1: a.1.max(b.1) }
    }
}

const MOST_UNDO: usize = 300;

pub struct Editor {
    pub page: Page,
    /// The 24 bytes after the screen in a 1,024-byte file, kept to write back as they were.
    pub tail: Vec<u8>,
    /// Saved as the 1,024 bytes `*SAVE 7C00 8000` makes.
    pub whole: bool,
    /// The `.tti` file the page came from or goes into, and which of its subpages is on the page.
    pub tti: Tti,
    pub sub: usize,
    pub cursor: (usize, usize),
    pub tool: Tool,
    pub selection: Option<Area>,
    pub clipboard: Option<Block>,
    pub show_codes: bool,
    pub reveal: bool,
    pub path: Option<std::path::PathBuf>,
    /// Something said after the last thing done.
    pub note: String,
    /// A mosaic drawn where the row isn't in graphics, so it shows as a letter: its place, for the one-click fix.
    pub stray: Option<(usize, usize)>,
    undo: Vec<Page>,
    redo: Vec<Page>,
    /// The page as it was when a drag began, so a stroke is one change to undo, and what the drag does.
    stroke: Option<(Page, bool)>,
    drag_from: Option<(usize, usize)>,
    /// Whether the page has the keyboard.
    pub focused: bool,
    /// Where the page was drawn last, for the tests' clicks.
    pub grid: Rect,
    dirty: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new(Page::default())
    }
}

/// The character set typed letters are looked up in.
fn set() -> &'static crate::charset::Charset {
    crate::charset::known("bbc-mode7")
}

impl Editor {
    pub fn new(page: Page) -> Editor {
        Editor {
            tti: Tti::of(page.clone(), ""),
            page,
            tail: Vec::new(),
            whole: false,
            sub: 0,
            cursor: (0, 0),
            tool: Tool::Type,
            selection: None,
            clipboard: None,
            show_codes: true,
            reveal: false,
            path: None,
            note: String::new(),
            stray: None,
            undo: Vec::new(),
            redo: Vec::new(),
            stroke: None,
            drag_from: None,
            focused: false,
            grid: Rect::NOTHING,
            dirty: false,
        }
    }

    /// Whether anything has changed since it was opened or saved.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    // ---- Files ----

    /// A file put in, by what it is: a `.tti` page, a BBC BASIC program this editor made, or the screen's bytes.
    pub fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        if Tti::looks_like(bytes) {
            let tti = Tti::read(bytes)?;
            self.page = tti.subpages[0].page.clone();
            self.tti = tti;
            self.sub = 0;
            self.tail.clear();
            self.whole = false;
        } else if let Ok(text) = std::str::from_utf8(bytes)
            && page::looks_like_basic(text)
        {
            self.page = page::from_basic(text)?;
            self.tti = Tti::of(self.page.clone(), "");
            self.sub = 0;
            self.tail.clear();
            self.whole = false;
        } else {
            let (loaded, tail) = page::from_screen(bytes)?;
            self.whole = !tail.is_empty();
            self.tail = tail;
            self.page = loaded;
            self.tti = Tti::of(self.page.clone(), "");
            self.sub = 0;
        }
        self.undo.clear();
        self.redo.clear();
        self.selection = None;
        self.stray = None;
        self.cursor = (0, 0);
        self.dirty = false;
        Ok(())
    }

    /// The `.tti` file as it is now, with the page on the screen put into its subpage.
    pub fn tti_now(&self) -> Tti {
        let mut tti = self.tti.clone();
        tti.subpages[self.sub].page = self.page.clone();
        tti
    }

    /// The bytes for a file of this ending: `.tti`, a BBC BASIC listing (`.bas`), or the screen as it is.
    pub fn bytes_for(&self, ending: &str) -> Vec<u8> {
        match ending {
            "tti" => self.tti_now().write(),
            "bas" => (page::to_basic(&self.page).join("\n") + "\n").into_bytes(),
            _ => page::to_screen(&self.page, self.whole, &self.tail),
        }
    }

    /// Another subpage of the `.tti` file on the page; the one that was there is kept.
    pub fn show_subpage(&mut self, index: usize) {
        if index >= self.tti.subpages.len() || index == self.sub {
            return;
        }
        self.tti.subpages[self.sub].page = self.page.clone();
        self.sub = index;
        self.page = self.tti.subpages[index].page.clone();
        self.undo.clear();
        self.redo.clear();
        self.selection = None;
    }

    /// A new subpage after the last, a copy of the one shown.
    pub fn add_subpage(&mut self) {
        self.tti.subpages[self.sub].page = self.page.clone();
        let n = self.tti.subpages.len();
        let header = vec![format!("PN,100{:02}", n.min(99)), format!("SC,{:04}", n.min(9999)), "PS,8000".to_string()];
        self.tti.subpages.push(Subpage { header, page: self.page.clone() });
        let last = self.tti.subpages.len() - 1;
        self.show_subpage(last);
        self.dirty = true;
    }

    // ---- Changes ----

    /// Runs a change to the page as one step to undo; the double-height rows are kept right after it.
    fn edit(&mut self, change: impl FnOnce(&mut Page)) {
        let before = self.page.clone();
        change(&mut self.page);
        self.page.mend_double_rows(&before);
        if self.page != before {
            if self.stroke.is_none() {
                self.undo.push(before);
                if self.undo.len() > MOST_UNDO {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            self.dirty = true;
        }
    }

    pub fn undo(&mut self) {
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.page, before));
            self.dirty = true;
            self.stray = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.page, after));
            self.dirty = true;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The row a change to this row goes to: the second row of a double-height pair is the first's repeat.
    fn real_row(&self, row: usize) -> usize {
        if self.page.lower_rows()[row] { row - 1 } else { row }
    }

    /// The character code a typed character is drawn by.
    pub fn code_of(ch: char) -> Option<u8> {
        (0x20u8..0x80).find(|code| set().entry(0, *code).and_then(|e| e.unicode) == Some(ch))
    }

    fn advance(&mut self) {
        let (row, col) = self.cursor;
        self.cursor = if col + 1 < COLS { (row, col + 1) } else if row + 1 < ROWS { (row + 1, 0) } else { (row, col) };
    }

    /// Types a character at the cursor, which moves on.
    pub fn type_char(&mut self, ch: char) {
        let Some(code) = Self::code_of(ch) else {
            self.note = crate::i18n::tf!("{ch} isn't one of Mode 7's characters.");
            return;
        };
        self.put_byte(code);
    }

    /// Puts a code at the cursor, which moves on.
    pub fn put_byte(&mut self, byte: u8) {
        let (row, col) = self.cursor;
        let row = self.real_row(row);
        self.edit(|p| p.set(row, col, byte));
        self.cursor = (row, col);
        self.advance();
    }

    /// Puts a control code down at the cursor (with the top bit set, as the BBC's own OSWRCH leaves them).
    pub fn put_control(&mut self, code: u8) {
        self.put_byte(0x80 | code);
    }

    /// Takes away the cell before the cursor (backspace) or under it (delete).
    pub fn erase(&mut self, before: bool) {
        let (mut row, mut col) = self.cursor;
        if before {
            if col > 0 {
                col -= 1;
            } else if row > 0 {
                row -= 1;
                col = COLS - 1;
            } else {
                return;
            }
        }
        let real = self.real_row(row);
        self.edit(|p| p.set(real, col, 0x20));
        self.cursor = (real, col);
    }

    pub fn move_cursor(&mut self, rows: isize, cols: isize) {
        let row = (self.cursor.0 as isize + rows).clamp(0, ROWS as isize - 1) as usize;
        let col = (self.cursor.1 as isize + cols).clamp(0, COLS as isize - 1) as usize;
        self.cursor = (row, col);
    }

    /// Return: the start of the next row.
    pub fn new_line(&mut self) {
        self.cursor = ((self.cursor.0 + 1).min(ROWS - 1), 0);
    }

    /// Sets or clears one of a cell's six blocks (0 top left, 1 top right, then the middle pair and the bottom
    /// pair). A cell that isn't a mosaic yet becomes an empty one first. Nothing else is put down: if the row
    /// isn't in graphics there, the cell shows as a letter, and `stray` says so.
    pub fn draw_sixth(&mut self, row: usize, col: usize, sixth: usize, on: bool) {
        let row = self.real_row(row);
        let byte = self.page.get(row, col);
        if byte & 0x7F < 0x20 {
            self.note = crate::i18n::tr("That cell holds a control code: clear it first to draw there.").into();
            return;
        }
        let mut sixths = if page::is_mosaic_code(byte) { page::mosaic_sixths(byte & 0x7F) } else { 0 };
        if on {
            sixths |= 1 << sixth;
        } else {
            sixths &= !(1 << sixth);
        }
        let new = (byte & 0x80) | page::mosaic_code(sixths);
        self.edit(|p| p.set(row, col, new));
        self.cursor = (row, col);
        let graphics = page::states(self.page.row(row))[col].graphics;
        if graphics {
            if self.stray == Some((row, col)) {
                self.stray = None;
            }
        } else {
            self.stray = Some((row, col));
        }
    }

    /// Whether the stray mosaic is still where it was and still not in graphics.
    pub fn stray_now(&self) -> Option<(usize, usize)> {
        let (row, col) = self.stray?;
        let byte = self.page.get(row, col);
        (page::is_mosaic_code(byte) && !page::states(self.page.row(row))[col].graphics).then_some((row, col))
    }

    /// The one-click fix for a stray mosaic: a graphics code before it, in the colour the text there has. It goes
    /// in the space before the mosaic if there is one; else the rest of the row moves along to make room (if its
    /// last cell is a space).
    pub fn fix_stray(&mut self) {
        let Some((row, col)) = self.stray_now() else {
            self.stray = None;
            return;
        };
        let colour = page::states(self.page.row(row))[col].fg.max(1);
        let code = 0x80 | (0x10 + colour);
        let space = |b: u8| b & 0x7F == 0x20;
        if col > 0 && space(self.page.get(row, col - 1)) {
            self.edit(|p| p.set(row, col - 1, code));
        } else if space(self.page.get(row, COLS - 1)) {
            self.edit(|p| {
                let cells = p.row_mut(row);
                cells.copy_within(col..COLS - 1, col + 1);
                cells[col] = code;
            });
            self.stray = Some((row, col + 1));
        } else {
            self.note = crate::i18n::tr("There's no space for a graphics code on this row: make one by clearing a cell.").into();
            return;
        }
        self.stray = None;
        self.note = crate::i18n::tr("A graphics code was put in before the mosaic.").into();
    }

    // ---- Rectangles ----

    pub fn copy(&mut self) {
        let Some(a) = self.selection else {
            return;
        };
        let mut bytes = Vec::new();
        for row in a.row0..=a.row1 {
            bytes.extend_from_slice(&self.page.row(row)[a.col0..=a.col1]);
        }
        self.clipboard = Some(Block { width: a.col1 - a.col0 + 1, bytes });
    }

    pub fn cut(&mut self) {
        self.copy();
        self.fill(0x20);
    }

    /// Puts the copied block down with its top left at the cursor, as much of it as fits.
    pub fn paste(&mut self) {
        let Some(block) = self.clipboard.clone() else {
            return;
        };
        let (row0, col0) = self.cursor;
        let rows = block.bytes.len() / block.width;
        self.edit(|p| {
            for r in 0..rows {
                for c in 0..block.width {
                    if row0 + r < ROWS && col0 + c < COLS {
                        p.set(row0 + r, col0 + c, block.bytes[r * block.width + c]);
                    }
                }
            }
        });
        self.selection = Some(Area { row0, col0, row1: (row0 + rows - 1).min(ROWS - 1), col1: (col0 + block.width - 1).min(COLS - 1) });
    }

    /// Fills the selected rectangle with one code.
    pub fn fill(&mut self, byte: u8) {
        let Some(a) = self.selection else {
            return;
        };
        self.edit(|p| {
            for row in a.row0..=a.row1 {
                p.row_mut(row)[a.col0..=a.col1].fill(byte);
            }
        });
    }

    // ---- The mouse and the keys ----

    /// The cell under a place, and which sixth of it (a double-height pair is one tall cell).
    fn cell_at(&self, at: egui::Pos2) -> Option<((usize, usize), usize)> {
        if !self.grid.contains(at) {
            return None;
        }
        let (cw, ch) = (self.grid.width() / COLS as f32, self.grid.height() / ROWS as f32);
        let (x, y) = (at.x - self.grid.min.x, at.y - self.grid.min.y);
        let (col, row) = (((x / cw) as usize).min(COLS - 1), ((y / ch) as usize).min(ROWS - 1));
        let across = usize::from((x / cw).fract() >= 0.5);
        let real = self.real_row(row);
        let down = if real != row || (self.page.is_double(real) && real + 1 < ROWS) {
            // Double height: the pair's two rows are one cell's height.
            let top = real as f32 * ch;
            (((y - top) / (2.0 * ch)) * 3.0) as usize
        } else {
            ((y / ch).fract() * 3.0) as usize
        };
        Some(((row, col), down.min(2) * 2 + across))
    }

    fn mouse(&mut self, response: &egui::Response) {
        let Some(at) = response.interact_pointer_pos() else {
            return;
        };
        let Some(((row, col), sixth)) = self.cell_at(at) else {
            return;
        };
        // A drag is only noticed once the pointer has moved a little: it starts where the button went down.
        let start = if response.drag_started() { response.ctx.input(|i| i.pointer.press_origin()).and_then(|p| self.cell_at(p)) } else { None };
        match self.tool {
            Tool::Type => {
                if response.clicked() || response.drag_started() {
                    self.cursor = (self.real_row(row), col);
                }
            }
            Tool::Mosaic => {
                let ((row, col), sixth) = start.unwrap_or(((row, col), sixth));
                if response.drag_started() || response.clicked() && self.stroke.is_none() {
                    // The first sixth decides whether the stroke sets or clears.
                    let real = self.real_row(row);
                    let byte = self.page.get(real, col);
                    let on = !(page::is_mosaic_code(byte) && byte & 0x7F >= 0x20 && page::mosaic_sixths(byte & 0x7F) & (1 << sixth) != 0);
                    self.stroke = Some((self.page.clone(), on));
                }
                if let Some((_, on)) = self.stroke.as_ref().map(|(p, on)| (p, *on)) {
                    self.draw_sixth(row, col, sixth, on);
                }
                if response.drag_stopped() || response.clicked() {
                    self.end_stroke();
                }
            }
            Tool::Select => {
                if response.drag_started() || response.clicked() && self.drag_from.is_none() {
                    self.drag_from = Some(start.map_or((row, col), |s| s.0));
                }
                if let Some(from) = self.drag_from {
                    self.selection = Some(Area::of(from, (row, col)));
                    self.cursor = (self.real_row(from.0.min(row)), from.1.min(col));
                }
                if response.drag_stopped() || response.clicked() {
                    self.drag_from = None;
                }
            }
        }
    }

    /// A stroke ends: everything it drew is one step to undo.
    pub fn end_stroke(&mut self) {
        if let Some((before, _)) = self.stroke.take()
            && self.page != before
        {
            self.undo.push(before);
            self.redo.clear();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Text(text) => {
                    for ch in text.chars() {
                        self.type_char(ch);
                    }
                }
                egui::Event::Copy => self.copy(),
                egui::Event::Cut => self.cut(),
                egui::Event::Paste(_) => self.paste(),
                egui::Event::Key { key, pressed: true, modifiers, .. } => match key {
                    Key::ArrowLeft => self.move_cursor(0, -1),
                    Key::ArrowRight => self.move_cursor(0, 1),
                    Key::ArrowUp => self.move_cursor(-1, 0),
                    Key::ArrowDown => self.move_cursor(1, 0),
                    Key::Home => self.cursor.1 = 0,
                    Key::End => self.cursor.1 = COLS - 1,
                    Key::Enter => self.new_line(),
                    Key::Backspace => self.erase(true),
                    Key::Delete => self.erase(false),
                    Key::Z if modifiers.command && modifiers.shift => self.redo(),
                    Key::Z if modifiers.command => self.undo(),
                    Key::Y if modifiers.command => self.redo(),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    // ---- Drawing ----

    pub fn draw(&mut self, ui: &mut Ui) -> Option<Asked> {
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::i18n::tr("Open\u{2026}")).clicked() {
                asked = Some(Asked::Open);
            }
            if ui.button(crate::i18n::tr("Save")).on_hover_text(crate::i18n::tr("Saved as the file's ending says: .tti, .bas (a BBC BASIC program), or the screen's bytes")).clicked() {
                asked = Some(Asked::Save);
            }
            if ui.button(crate::i18n::tr("Save as\u{2026}")).clicked() {
                asked = Some(Asked::SaveAs);
            }
            ui.separator();
            if ui.add_enabled(self.can_undo(), egui::Button::new(crate::i18n::tr("Undo"))).clicked() {
                self.undo();
            }
            if ui.add_enabled(self.can_redo(), egui::Button::new(crate::i18n::tr("Redo"))).clicked() {
                self.redo();
            }
            ui.separator();
            if ui.button(crate::i18n::tr("Show on the BBC (F9)")).on_hover_text(crate::i18n::tr("Runs a BASIC program that puts this page on the built-in BBC Micro's screen")).clicked() {
                asked = Some(Asked::Run);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (tool, name, hint) in [
                (Tool::Type, "Type", "Click a cell, then type; the arrow keys move"),
                (Tool::Mosaic, "Draw blocks", "Click a sixth of a cell to set or clear it; drag to carry on"),
                (Tool::Select, "Select", "Drag across a rectangle to copy, cut, fill or clear it"),
            ] {
                ui.selectable_value(&mut self.tool, tool, crate::i18n::tr(name)).on_hover_text(crate::i18n::tr(hint));
            }
            ui.separator();
            ui.checkbox(&mut self.show_codes, crate::i18n::tr("Show control codes"));
            ui.checkbox(&mut self.reveal, crate::i18n::tr("Reveal concealed text"));
            ui.checkbox(&mut self.whole, crate::i18n::tr("Screen files are 1,024 bytes")).on_hover_text(crate::i18n::tr("As *SAVE name 7C00 8000 makes them"));
            ui.separator();
            ui.label(crate::i18n::tr("Subpage"));
            let mut shown = self.sub;
            for n in 0..self.tti.subpages.len() {
                ui.selectable_value(&mut shown, n, (n + 1).to_string());
            }
            if ui.small_button("+").on_hover_text(crate::i18n::tr("Add a subpage, a copy of this one")).clicked() {
                self.add_subpage();
            } else {
                self.show_subpage(shown);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for control in page::CONTROLS.iter().take(25) {
                let colour = (matches!(control.code, 0x01..=0x07 | 0x11..=0x17)).then(|| TELETEXT[usize::from(control.code & 7)]);
                let mut label = egui::RichText::new(control.mark).monospace().size(13.0);
                let mut button = egui::Button::new(label.clone()).min_size(vec2(24.0, 20.0));
                if let Some(colour) = colour {
                    let ink = if colour.r() as u32 + colour.g() as u32 + colour.b() as u32 > 300 { Color32::BLACK } else { Color32::WHITE };
                    label = label.color(ink);
                    button = egui::Button::new(label).fill(colour).min_size(vec2(24.0, 20.0));
                }
                if ui.add(button).on_hover_text(crate::i18n::tr(control.name)).clicked() {
                    self.put_control(control.code);
                }
            }
        });
        if self.tool == Tool::Select {
            ui.horizontal(|ui| {
                let some = self.selection.is_some();
                if ui.add_enabled(some, egui::Button::new(crate::i18n::tr("Copy"))).clicked() {
                    self.copy();
                }
                if ui.add_enabled(some, egui::Button::new(crate::i18n::tr("Cut"))).clicked() {
                    self.cut();
                }
                if ui.add_enabled(self.clipboard.is_some(), egui::Button::new(crate::i18n::tr("Paste at the cursor"))).clicked() {
                    self.paste();
                }
                if ui.add_enabled(some, egui::Button::new(crate::i18n::tr("Fill with the cell at the cursor"))).clicked() {
                    let byte = self.page.get(self.cursor.0, self.cursor.1);
                    self.fill(byte);
                }
                if ui.add_enabled(some, egui::Button::new(crate::i18n::tr("Clear"))).clicked() {
                    self.fill(0x20);
                }
            });
        }
        self.page_view(ui);
        if let Some((row, col)) = self.stray_now() {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(crate::i18n::tf!("Row {} has a block drawn at column {} where it isn't in graphics, so it shows as a letter.", row + 1, col + 1)).color(theme::text_dim()));
                if ui.button(crate::i18n::tr("Put a graphics code before it")).clicked() {
                    self.fix_stray();
                }
            });
        }
        let (row, col) = self.cursor;
        ui.label(egui::RichText::new(crate::i18n::tf!("Row {}, column {}. {}{}", row + 1, col + 1, if self.is_dirty() { crate::i18n::tr("Changed since saved. ") } else { "".into() }, self.note)).size(12.0).color(theme::text_faint()));
        asked
    }

    fn page_view(&mut self, ui: &mut Ui) {
        let (cw, ch) = (14.0, 17.5);
        let (rect, response) = ui.allocate_exact_size(vec2(cw * COLS as f32, ch * ROWS as f32), Sense::click_and_drag());
        self.grid = rect;
        let id = response.id;
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        self.focused = response.has_focus();
        self.mouse(&response);
        if self.focused {
            self.keys(ui.ctx());
        }
        let painter = ui.painter_at(rect);
        let screen = crate::retro_screens::teletext_shown(self.page.bytes(), set(), true, true, self.reveal);
        painter.rect_filled(rect, 0.0, TELETEXT[0]);
        let font = FontId::monospace(ch);
        for row in 0..ROWS {
            for col in 0..COLS {
                let at = Rect::from_min_size(pos2(rect.min.x + col as f32 * cw, rect.min.y + row as f32 * ch), vec2(cw, ch));
                if let Some(cell) = screen.get(row, col) {
                    paint_cell(&painter, cell, at, &font);
                }
                if self.show_codes
                    && let Some(mark) = page::mark(self.page.get(row, col))
                    && self.page.get(row, col) & 0x7F < 0x20
                {
                    painter.rect_stroke(at.shrink(0.5), 0.0, Stroke::new(1.0, theme::text_faint()), StrokeKind::Inside);
                    painter.text(at.center(), Align2::CENTER_CENTER, mark, FontId::monospace(ch * 0.5), Color32::from_rgb(255, 210, 90));
                }
            }
        }
        // Rows that show the bottom halves of the row above are marked at their edge.
        for (row, lower) in self.page.lower_rows().iter().enumerate() {
            if *lower {
                painter.line_segment([pos2(rect.min.x + 1.0, rect.min.y + row as f32 * ch), pos2(rect.min.x + 1.0, rect.min.y + (row + 1) as f32 * ch)], Stroke::new(2.0, Color32::from_rgb(255, 210, 90)));
            }
        }
        if let Some(a) = self.selection {
            let area = Rect::from_min_max(pos2(rect.min.x + a.col0 as f32 * cw, rect.min.y + a.row0 as f32 * ch), pos2(rect.min.x + (a.col1 + 1) as f32 * cw, rect.min.y + (a.row1 + 1) as f32 * ch));
            painter.rect_stroke(area, 0.0, Stroke::new(2.0, Color32::from_rgb(90, 200, 255)), StrokeKind::Outside);
        }
        let (row, col) = self.cursor;
        let at = Rect::from_min_size(pos2(rect.min.x + col as f32 * cw, rect.min.y + row as f32 * ch), vec2(cw, ch));
        let ink = if self.focused { Color32::WHITE } else { theme::text_faint() };
        painter.rect_stroke(at, 0.0, Stroke::new(1.5, ink), StrokeKind::Outside);
        if let Some((row, col)) = self.stray_now() {
            let at = Rect::from_min_size(pos2(rect.min.x + col as f32 * cw, rect.min.y + row as f32 * ch), vec2(cw, ch));
            painter.rect_stroke(at, 0.0, Stroke::new(2.0, Color32::from_rgb(255, 90, 90)), StrokeKind::Outside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode7_page::mosaic_code;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

    fn frame(ctx: &egui::Context, editor: &mut Editor, events: Vec<Event>) {
        let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))), events, ..Default::default() };
        ctx.run_ui(raw, |ui| {
            editor.draw(ui);
        })
        .textures_delta
        .clear();
    }

    /// The middle of a cell's sixth (0 to 5) on the drawn page.
    fn sixth_at(editor: &Editor, row: usize, col: usize, sixth: usize) -> Pos2 {
        let (cw, ch) = (editor.grid.width() / COLS as f32, editor.grid.height() / ROWS as f32);
        let (across, band) = (sixth % 2, sixth / 2);
        editor.grid.min + vec2(col as f32 * cw + (across as f32 + 0.5) * cw / 2.0, row as f32 * ch + (band as f32 + 0.5) * ch / 3.0)
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn click(ctx: &egui::Context, editor: &mut Editor, at: Pos2) {
        frame(ctx, editor, vec![Event::PointerMoved(at)]);
        frame(ctx, editor, vec![press(at, true)]);
        frame(ctx, editor, vec![press(at, false)]);
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    fn shown(editor: &Editor) -> crate::screen::Screen {
        crate::retro_screens::teletext_shown(editor.page.bytes(), set(), true, true, editor.reveal)
    }

    #[test]
    fn typing_puts_the_charsets_codes_down_and_moves_the_cursor() {
        let mut e = Editor::default();
        e.type_char('H');
        e.type_char('£');
        e.type_char('#');
        assert_eq!(e.page.row(0)[..3], [b'H', 0x23, 0x5F], "the pound sign and hash are where the SAA5050 has them");
        assert_eq!(e.cursor, (0, 3));
        e.type_char('\u{4E2D}');
        assert_eq!(e.cursor, (0, 3), "a character Mode 7 hasn't is left out");
        e.erase(true);
        assert_eq!((e.cursor, e.page.get(0, 2)), ((0, 2), 0x20));
        e.cursor = (0, 39);
        e.type_char('x');
        assert_eq!(e.cursor, (1, 0), "typing runs on to the next row");
        e.cursor = (24, 39);
        e.type_char('y');
        assert_eq!(e.cursor, (24, 39), "and stops at the end of the page");
        e.undo();
        assert_eq!(e.page.get(24, 39), 0x20);
        e.redo();
        assert_eq!(e.page.get(24, 39), b'y');
    }

    #[test]
    fn each_control_code_does_what_the_data_sheet_says_in_the_drawn_page() {
        let red = TELETEXT[1];
        let white = TELETEXT[7];
        // (the codes, the cell to look at, what it should show)
        let mut e = Editor::default();
        fn shows(e: &mut Editor, codes: &[u8], at: usize) -> crate::screen::Cell {
            e.page = Page::default();
            for (i, c) in codes.iter().enumerate() {
                e.page.set(0, i, *c);
            }
            shown(e).get(0, at).copied().unwrap()
        }
        // Colours: the code's own cell is as it was, the next shows the new colour.
        for colour in 1..8u8 {
            let c = shows(&mut e, &[0x80 | colour, b'A', b'A'], 1);
            assert_eq!(c.fg, TELETEXT[usize::from(colour)], "alpha colour {colour}");
            assert_eq!(shows(&mut e, &[0x80 | colour, b'A'], 0).fg, white);
            let g = shows(&mut e, &[0x80 | (0x10 + colour), 0x7F], 1);
            assert_eq!((g.fg, g.mosaic.map(|m| m.bits)), (TELETEXT[usize::from(colour)], Some(0x5F)), "graphics colour {colour}");
        }
        // A letter in graphics (a code with bit 5 clear) is still a letter.
        assert!(shows(&mut e, &[0x91, b'A'], 1).mosaic.is_none());
        // Separated and contiguous.
        assert_eq!(shows(&mut e, &[0x91, 0x9A, 0x7F], 2).mosaic.map(|m| m.separated), Some(true));
        assert_eq!(shows(&mut e, &[0x91, 0x9A, 0x99, 0x7F], 3).mosaic.map(|m| m.separated), Some(false));
        // New background takes the text's colour, set at its own cell; black background takes it away.
        let nb = shows(&mut e, &[0x81, 0x9D, b'A'], 2);
        assert_eq!((nb.bg, nb.fg), (red, red));
        assert_eq!(shows(&mut e, &[0x81, 0x9D, 0x9C, b'A'], 3).bg, TELETEXT[0]);
        // Flash after, steady at.
        assert!(!shows(&mut e, &[0x88, b'A'], 0).flash);
        assert!(shows(&mut e, &[0x88, b'A'], 1).flash);
        assert!(!shows(&mut e, &[0x88, b'A', 0x89, b'A'], 3).flash);
        // Double height after, normal height at.
        assert_eq!(shows(&mut e, &[0x8D, b'A'], 1).height, crate::screen::Height::Top);
        assert_eq!(shows(&mut e, &[0x8D, 0x8C, b'A'], 2).height, crate::screen::Height::Normal);
        // Concealed text is hidden (its colour is its background's) until a colour code, or Reveal.
        let hidden = shows(&mut e, &[0x98, b'A', b'A'], 1);
        assert_eq!(hidden.fg, hidden.bg);
        assert_ne!(shows(&mut e, &[0x98, 0x82, b'A'], 2).fg, shows(&mut e, &[0x98, 0x82, b'A'], 2).bg);
        e.reveal = true;
        assert_eq!(shown(&e).get(0, 1).unwrap().fg, white);
        e.reveal = false;
        // Held graphics: a control code shows the last mosaic.
        let held = shows(&mut e, &[0x91, 0x7F, 0x9E, 0x92, b' '], 3);
        assert_eq!(held.mosaic.map(|m| m.bits), Some(0x5F), "the code shows the held block");
        let held_off = shows(&mut e, &[0x91, 0x7F, 0x9E, 0x92, 0x9F, 0x93], 5);
        assert_eq!(held_off.mosaic, None, "released after the release code's own cell");
        assert_eq!(shows(&mut e, &[0x91, 0x7F, 0x93], 2).mosaic, None, "not held: a space");
    }

    #[test]
    fn the_mouse_draws_a_sixth_at_a_time_and_a_drag_is_one_step_to_undo() {
        let ctx = egui::Context::default();
        let mut e = Editor::default();
        e.page.set(3, 4, 0x97);
        e.cursor = (3, 4);
        frame(&ctx, &mut e, vec![]);
        e.tool = Tool::Mosaic;
        // A click on the top left sixth of the cell after the graphics code.
        let at = sixth_at(&e, 3, 5, 0);
        click(&ctx, &mut e, at);
        assert_eq!(e.page.get(3, 5), mosaic_code(0b000001));
        assert_eq!(e.stray_now(), None, "the row is in graphics: nothing to say");
        // Another sixth adds to it; clicking one that's set clears it.
        let at = sixth_at(&e, 3, 5, 5);
        click(&ctx, &mut e, at);
        assert_eq!(e.page.get(3, 5), mosaic_code(0b100001));
        let at = sixth_at(&e, 3, 5, 0);
        click(&ctx, &mut e, at);
        assert_eq!(e.page.get(3, 5), mosaic_code(0b100000));
        // Nothing but the cell clicked has changed: no codes were added behind its back.
        let mut expected = Page::default();
        expected.set(3, 4, 0x97);
        expected.set(3, 5, mosaic_code(0b100000));
        assert_eq!(e.page, expected);
        // A drag across three cells sets the sixths it passes over, and one undo takes them all away.
        let from = sixth_at(&e, 3, 6, 2);
        let to = sixth_at(&e, 3, 8, 3);
        frame(&ctx, &mut e, vec![Event::PointerMoved(from)]);
        frame(&ctx, &mut e, vec![press(from, true)]);
        for x in 1..=6 {
            let at = from + (to - from) * (x as f32 / 6.0);
            frame(&ctx, &mut e, vec![Event::PointerMoved(at)]);
        }
        frame(&ctx, &mut e, vec![press(to, false)]);
        assert_ne!(e.page.get(3, 6), 0x20);
        assert_ne!(e.page.get(3, 7), 0x20);
        assert_ne!(e.page.get(3, 8), 0x20);
        e.undo();
        assert_eq!(e.page, expected, "the whole drag was one change");
    }

    #[test]
    fn a_mosaic_where_the_row_isnt_in_graphics_is_noted_and_fixed_in_one_click() {
        let ctx = egui::Context::default();
        let mut e = Editor { tool: Tool::Mosaic, ..Editor::default() };
        frame(&ctx, &mut e, vec![]);
        let at = sixth_at(&e, 5, 3, 1);
        click(&ctx, &mut e, at);
        assert_eq!(e.page.get(5, 3), mosaic_code(0b10), "only the block was drawn");
        assert_eq!(e.page.get(5, 2), 0x20, "no control code was added by itself");
        assert_eq!(e.stray_now(), Some((5, 3)));
        assert!(shown(&e).get(5, 3).unwrap().mosaic.is_none(), "it shows as a character");
        e.fix_stray();
        assert_eq!(e.page.get(5, 2), 0x97, "a graphics code before it, in the row's colour");
        assert_eq!(e.stray_now(), None);
        assert!(shown(&e).get(5, 3).unwrap().mosaic.is_some());
        e.undo();
        assert_eq!(e.page.get(5, 2), 0x20);
        // With no space before it the row moves along to make room.
        let mut e = Editor::default();
        e.page.set(2, 0, b'A');
        e.draw_sixth(2, 1, 0, true);
        assert_eq!(e.stray_now(), Some((2, 1)));
        e.fix_stray();
        assert_eq!(e.page.row(2)[..3], [b'A', 0x97, mosaic_code(1)]);
        // A full row can't be fixed, and says so.
        let mut e = Editor::default();
        e.page.row_mut(1).fill(b'A');
        e.draw_sixth(1, 4, 0, true);
        e.fix_stray();
        assert!(e.note.contains("no space"), "{}", e.note);
        assert_eq!(e.stray_now(), Some((1, 4)));
    }

    #[test]
    fn double_height_keeps_its_second_row_a_copy_of_the_first() {
        let mut e = Editor { cursor: (4, 0), ..Editor::default() };
        e.put_control(0x0D);
        e.type_char('H');
        e.type_char('i');
        assert_eq!(e.page.row(5), e.page.row(4), "the BBC draws the second row from its own bytes");
        assert!(e.page.lower_rows()[5]);
        // Typing on the second row goes to the first.
        e.cursor = (5, 10);
        e.type_char('!');
        assert_eq!(e.page.get(4, 10), b'!');
        assert_eq!(e.page.row(5), e.page.row(4));
        assert_eq!(e.cursor.0, 4);
        // Clearing the double-height code takes the copy away.
        e.cursor = (4, 1);
        e.erase(true);
        assert!(!e.page.is_double(4));
        assert_eq!(e.page.row(5), Page::default().row(5));
        // One undo puts both rows back.
        e.undo();
        assert_eq!(e.page.row(5), e.page.row(4));
        assert!(e.page.is_double(4));
        // The second row shows the bottom halves of the first's characters.
        let screen = shown(&e);
        assert_eq!(screen.get(5, 2).unwrap().height, crate::screen::Height::Bottom);
        assert_eq!(screen.get(4, 2).unwrap().height, crate::screen::Height::Top);
    }

    #[test]
    fn rectangles_are_copied_pasted_filled_and_undone() {
        let mut e = Editor::default();
        for (i, ch) in "HELLO".chars().enumerate() {
            e.cursor = (1, 2 + i);
            e.type_char(ch);
        }
        e.selection = Some(Area::of((1, 3), (1, 5)));
        e.copy();
        assert_eq!(e.clipboard, Some(Block { width: 3, bytes: b"ELL".to_vec() }));
        e.cursor = (6, 37);
        e.paste();
        assert_eq!(e.page.row(6)[37..], *b"ELL", "pasted at the cursor");
        e.cursor = (7, 38);
        e.paste();
        assert_eq!(e.page.row(7)[38..], *b"EL", "and cut off at the edge of the page");
        e.selection = Some(Area::of((1, 2), (1, 6)));
        e.cursor = (1, 2);
        e.fill(mosaic_code(0b111111));
        assert_eq!(e.page.row(1)[2..7], [0x7F; 5]);
        e.undo();
        assert_eq!(e.page.row(1)[2..7], *b"HELLO");
        e.cut();
        assert_eq!(e.page.row(1)[2..7], [0x20; 5]);
        assert_eq!(e.clipboard.as_ref().unwrap().bytes, b"HELLO");
        e.undo();
        assert_eq!(e.page.row(1)[2..7], *b"HELLO");
    }

    #[test]
    fn the_keys_type_move_and_undo_when_the_page_has_the_keyboard() {
        let ctx = egui::Context::default();
        let mut e = Editor::default();
        frame(&ctx, &mut e, vec![]);
        // Nothing is typed until the page is clicked.
        frame(&ctx, &mut e, vec![Event::Text("x".into())]);
        assert_eq!(e.page.get(0, 0), 0x20);
        let at = e.grid.min + vec2(14.0 * 5.5, 17.5 * 2.5);
        click(&ctx, &mut e, at);
        assert_eq!(e.cursor, (2, 5));
        frame(&ctx, &mut e, vec![]);
        assert!(e.focused);
        frame(&ctx, &mut e, vec![Event::Text("Hi".into()), key(Key::ArrowDown, Modifiers::NONE), key(Key::ArrowLeft, Modifiers::NONE), key(Key::Enter, Modifiers::NONE)]);
        assert_eq!(e.page.row(2)[5..7], *b"Hi");
        assert_eq!(e.cursor, (4, 0), "down, left and enter");
        frame(&ctx, &mut e, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(e.page.get(2, 6), 0x20, "Ctrl+Z took the i away");
        frame(&ctx, &mut e, vec![key(Key::Y, Modifiers::COMMAND)]);
        assert_eq!(e.page.get(2, 6), b'i');
        frame(&ctx, &mut e, vec![key(Key::Home, Modifiers::NONE), key(Key::Delete, Modifiers::NONE)]);
        assert_eq!(e.cursor, (4, 0));
    }

    #[test]
    fn subpages_are_kept_when_switching_and_saved() {
        let mut e = Editor::default();
        e.type_char('A');
        e.add_subpage();
        assert_eq!((e.sub, e.tti.subpages.len()), (1, 2));
        e.cursor = (0, 0);
        e.type_char('B');
        e.show_subpage(0);
        assert_eq!(e.page.get(0, 0), b'A');
        let tti = e.tti_now();
        assert_eq!(tti.subpages[1].page.get(0, 0), b'B');
        let bytes = e.bytes_for("tti");
        let mut back = Editor::default();
        back.load(&bytes).unwrap();
        assert_eq!(back.tti.subpages.len(), 2);
        assert_eq!(back.tti.subpages[1].header[0], "PN,10001");
        assert_eq!(back.bytes_for("tti"), bytes);
    }

    #[test]
    fn the_window_draws_with_every_option_and_tool() {
        let ctx = egui::Context::default();
        let mut e = Editor::default();
        e.page.set(0, 0, 0x8D);
        e.page.set(0, 1, 0x91);
        e.page.set(0, 2, 0x7F);
        let before = Page::default();
        e.page.mend_double_rows(&before);
        e.selection = Some(Area::of((0, 0), (1, 3)));
        for tool in [Tool::Type, Tool::Mosaic, Tool::Select] {
            for codes in [false, true] {
                e.tool = tool;
                e.show_codes = codes;
                e.reveal = codes;
                frame(&ctx, &mut e, vec![]);
                frame(&ctx, &mut e, vec![]);
            }
        }
        assert!(e.grid.width() > 500.0);
    }
}

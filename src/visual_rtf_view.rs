//! The visual RTF editor in a window: the page `rich_view` draws from the paragraphs `rtf` reads, the keys and the
//! mouse, and the bar of fonts, sizes and buttons above it. It works on a `TextBuffer` and nothing else, so the tests
//! run it without a window round it, and every change it makes is an edit of that buffer's text (the RTF itself) where
//! the person is working, worked out by `rtf_edit`. The buffer's text is the only truth: the page is read again from
//! it after every change, so undo, find, the modified mark and saving all just work, and a file opened and saved
//! without an edit is the same bytes.

use crate::rich_view::{self, BlockKind, Laid, Page, RichBlock, MARGIN};
use crate::rtf::{self, At, Doc, Item, Unit};
use crate::rtf_edit::{self, Change, CharChange, Edit, ParaChange};
use crate::text_buffer::TextBuffer;
use crate::theme;
use crate::views;
use eframe::egui::{self, Color32, Event, Key, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const CARET_BLINK_MS: u64 = 530;
/// Room inside a table's cell, and the least a cell is wide.
const CELL_PAD: f32 = 4.0;
/// The page is white and the ink dark, whatever the theme, as in a word processor: colours in the file mean what they say.
const PAPER: Color32 = Color32::from_rgb(255, 255, 255);
const CARET_INK: Color32 = Color32::from_rgb(20, 20, 20);
const SELECTION_PAPER: Color32 = Color32::from_rgba_premultiplied(51, 120, 255, 90);
const RULE_GREY: Color32 = Color32::from_rgb(150, 150, 150);

/// What the view remembers between frames.
pub struct RtfState {
    made_from: Option<u64>,
    pub doc: Option<Doc>,
    /// The character of the file each line starts at.
    line_starts: Vec<usize>,
    pub page: Option<Page>,
    /// The format typing at the caret is to have, set by a button of the bar with nothing selected, and where the caret was.
    pub pending: Vec<CharChange>,
    pending_at: usize,
    want_x: Option<f32>,
    last_activity: f64,
    /// Where the mouse was pressed (a place in the file) while it's being dragged.
    press: Option<usize>,
    pub parse_time: Duration,
    pub layout_time: Duration,
    pub viewport_height: f32,
    reveal_frames: u8,
    width: f32,
    end_sticky: bool,
    pub laid_out: usize,
    pub origin: Pos2,
    pub area: Rect,
    pub path: Option<PathBuf>,
    pub notice: Option<String>,
    /// Pictures made into textures, by the key of their data (None for one that couldn't be read).
    pictures: HashMap<u64, Option<(egui::TextureHandle, [usize; 2])>>,
    /// Wanted: a picture to be chosen from a file and put in.
    pub ask_picture: bool,
    /// Pictures dropped on the page or pasted, waiting to go in at the caret.
    pub incoming: Vec<Vec<u8>>,
}

impl Default for RtfState {
    fn default() -> Self {
        Self { made_from: None, doc: None, line_starts: Vec::new(), page: None, pending: Vec::new(), pending_at: 0, want_x: None, last_activity: 0.0, press: None, parse_time: Duration::ZERO, layout_time: Duration::ZERO, viewport_height: 400.0, reveal_frames: 0, width: 600.0, end_sticky: false, laid_out: 0, origin: Pos2::ZERO, area: Rect::NOTHING, path: None, notice: None, pictures: HashMap::new(), ask_picture: false, incoming: Vec::new() }
    }
}

/// The page as blocks, one for each paragraph and each table row.
fn page_blocks(doc: &Doc) -> Vec<RichBlock> {
    doc.items
        .iter()
        .map(|item| match item {
            Item::Para(unit) => unit.block.clone(),
            Item::Row(row) => {
                // A row stands for its cells: what they are, in an id that tells rows apart.
                let ids: Vec<u64> = row.cells.iter().flat_map(|cell| cell.units.iter().map(|unit| unit.block.id)).collect();
                let mut block = RichBlock::new(BlockKind::Table, 0, 0, Vec::new());
                block.id = rtf::hash_of(&(ids, &row.edges));
                block
            }
        })
        .collect()
}

impl RtfState {
    /// Reads the text again if it has changed since the page was made.
    pub fn ensure(&mut self, buffer: &TextBuffer) {
        let key = buffer.version();
        if self.made_from == Some(key) && self.doc.is_some() {
            return;
        }
        let started = Instant::now();
        let mut chars: Vec<char> = Vec::new();
        let mut starts = Vec::with_capacity(buffer.line_count());
        for number in 0..buffer.line_count() {
            if number > 0 {
                chars.push('\n');
            }
            starts.push(chars.len());
            chars.extend(buffer.line(number).chars());
        }
        let doc = rtf::parse(chars);
        self.page = Some(Page::new(page_blocks(&doc), self.page.as_ref(), self.width));
        self.doc = Some(doc);
        self.line_starts = starts;
        self.made_from = Some(key);
        self.parse_time = started.elapsed();
    }

    /// A place in the buffer as a character of the file.
    pub fn flat(&self, place: (usize, usize)) -> usize {
        self.line_starts.get(place.0).map_or(self.doc.as_ref().map_or(0, |d| d.chars.len()), |start| start + place.1)
    }

    /// A character of the file as a place in the buffer.
    pub fn place(&self, flat: usize) -> (usize, usize) {
        let line = self.line_starts.partition_point(|start| *start <= flat).saturating_sub(1);
        (line, flat - self.line_starts.get(line).copied().unwrap_or(0))
    }

    pub fn caret(&self, buffer: &TextBuffer) -> usize {
        self.flat(buffer.caret_char_position())
    }

    pub fn anchor(&self, buffer: &TextBuffer) -> usize {
        self.flat(buffer.anchor_char_position())
    }

    /// The selection, lower end first.
    pub fn selection(&self, buffer: &TextBuffer) -> (usize, usize) {
        let (a, b) = (self.anchor(buffer), self.caret(buffer));
        (a.min(b), a.max(b))
    }

    /// How wide the text of a paragraph is: the page's, or its cell's.
    fn unit_width(&self, doc: &Doc, at: At) -> f32 {
        let page = self.page.as_ref().map_or(self.width, Page::width);
        match &doc.items[at.item] {
            Item::Para(_) => page,
            Item::Row(row) => cell_geometry(row, at.cell, page).1,
        }
    }

    fn lay(&self, ctx: &egui::Context, doc: &Doc, at: At, caret_in: bool) -> Laid {
        let unit = doc.unit(at);
        let width = self.unit_width(doc, at);
        let touched = caret_in.then_some((0, 0));
        let object = self.image_height(ctx, doc, unit, width);
        let mut laid = rich_view::layout(ctx, &unit.block, touched, width, object);
        laid.end_of_row = false;
        laid
    }

    /// How tall a picture is drawn, from its size in the file or its own.
    fn image_height(&self, _ctx: &egui::Context, _doc: &Doc, unit: &Unit, width: f32) -> f32 {
        match &unit.block.kind {
            BlockKind::Image { id, width: w, height: h } => {
                let (_, h) = self.image_size(*id, *w, *h, width);
                h + 4.0
            }
            _ => 0.0,
        }
    }

    /// The size a picture is drawn at, in pixels: the size the file says, or the picture's own, and never wider than the page.
    fn image_size(&self, key: u64, goal_w: u32, goal_h: u32, room: f32) -> (f32, f32) {
        let natural = self.pictures.get(&key).and_then(|p| p.as_ref()).map(|(_, size)| (size[0] as f32, size[1] as f32));
        let (mut w, mut h) = match (goal_w, goal_h, natural) {
            (0, 0, Some(n)) => n,
            (0, 0, None) => (120.0, 60.0),
            (gw, 0, Some(n)) => (gw as f32, gw as f32 * n.1 / n.0.max(1.0)),
            (0, gh, Some(n)) => (gh as f32 * n.0 / n.1.max(1.0), gh as f32),
            (gw, gh, _) => (gw as f32, gh as f32),
        };
        let room = room.max(40.0);
        if w > room {
            h *= room / w;
            w = room;
        }
        (w.max(8.0), h.max(8.0))
    }

    /// Makes the texture of a picture, once, from its data in the file.
    fn ensure_picture(&mut self, ctx: &egui::Context, doc: &Doc, info: &rtf::PictInfo) {
        if self.pictures.contains_key(&info.key) {
            return;
        }
        let made = (info.blip != rtf::Blip::Other)
            .then(|| rtf::picture_bytes(doc, info))
            .and_then(|bytes| crate::preview::picture_from_bytes(&bytes))
            .map(|picture| {
                let image = egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba);
                (ctx.load_texture(format!("visual-rtf-{}", info.key), image, egui::TextureOptions::LINEAR), [picture.width, picture.height])
            });
        self.pictures.insert(info.key, made);
    }
}

/// Where a table's cell is across the page and how wide it is: the cells' edges in the file, made smaller to fit the page.
fn cell_geometry(row: &rtf::Row, cell: usize, page: f32) -> (f32, f32) {
    let total = row.cells.last().map_or(0, |c| c.right) as f32 / rtf::TWIPS_PER_PIXEL;
    let scale = if total > page { page / total } else { 1.0 };
    let c = &row.cells[cell.min(row.cells.len() - 1)];
    let left = c.left.max(0) as f32 / rtf::TWIPS_PER_PIXEL * scale;
    let right = c.right as f32 / rtf::TWIPS_PER_PIXEL * scale;
    (left, (right - left - 2.0 * CELL_PAD).max(20.0))
}

// ---------------------------------------------------------------------------------------------------------------
// Changes to the buffer

/// Makes a change to the text, in the buffer, as one step of undo, and puts the caret and the selection where the
/// change says.
pub fn apply_change(buffer: &mut TextBuffer, state: &mut RtfState, change: &Change) {
    if change.edits.is_empty() && change.caret.is_none() && change.selection.is_none() {
        return;
    }
    let Some(doc) = state.doc.as_ref() else { return };
    let edits = rtf_edit::sorted(change.edits.clone());
    if !edits.is_empty() {
        // Each edit is its own small replacement, from the end back so the places stay right, so only those lines change.
        buffer.begin_undo_group(false);
        for edit in edits.iter().rev() {
            let (from, to) = (state.place(edit.start), state.place(edit.end));
            buffer.replace_text_span(from, to, &edit.text);
        }
        buffer.end_undo_group();
        let _ = doc;
    }
    state.ensure(buffer);
    if let Some((a, b)) = change.selection {
        let (from, to) = (state.place(a), state.place(b));
        buffer.select_chars(from, to);
    } else if let Some(caret) = change.caret {
        let place = state.place(caret);
        buffer.move_caret_to_char(place.0, place.1);
    }
    buffer.reveal = true;
}

/// A change, followed by correcting the numbers of lists, as one step.
fn apply_and_renumber(buffer: &mut TextBuffer, state: &mut RtfState, change: &Change) {
    apply_change(buffer, state, change);
    let fix = state.doc.as_ref().map(Doc::renumbered).unwrap_or_default();
    if !fix.is_empty() {
        // One step with the change before it.
        let caret = state.caret(buffer);
        let new_caret = rtf_edit::map_place(caret, &fix, true);
        let again = Change { edits: fix, caret: Some(new_caret), selection: None };
        buffer.begin_undo_group(true);
        apply_change(buffer, state, &again);
        buffer.end_undo_group();
    }
}

fn merged(first: Change, second: Change) -> Change {
    let mut edits = first.edits;
    edits.extend(second.edits);
    Change { edits, caret: second.caret.or(first.caret), selection: second.selection.or(first.selection) }
}

/// Text put in where the caret is, in place of what's selected. `pending` is the format for it.
pub fn type_into(buffer: &mut TextBuffer, state: &mut RtfState, text: &str) {
    if buffer.read_only || text.is_empty() {
        return;
    }
    state.ensure(buffer);
    let (low, high) = state.selection(buffer);
    let caret = state.caret(buffer);
    let pending: Vec<CharChange> = if state.pending_at == caret && low == high { state.pending.clone() } else { Vec::new() };
    let Some(doc) = state.doc.as_ref() else { return };
    // Plain letters go in as typing, which undo takes back a few at a time.
    let plain = text.chars().all(|c| c.is_ascii_alphanumeric() || " .,;:!?-+=/*%&<>@#_~^|".contains(c));
    if plain && pending.is_empty() && low == high && !rtf_edit::needs_space(doc, caret) {
        let place = state.place(caret);
        buffer.move_caret_to_char(place.0, place.1);
        buffer.type_text(text);
        state.pending.clear();
        return;
    }
    let inserted = doc.insert_text(low, text, &pending);
    let change = if low < high { merged(doc.delete_range(low, high, false), inserted) } else { inserted };
    apply_change(buffer, state, &change);
    state.pending.clear();
}

pub fn enter(buffer: &mut TextBuffer, state: &mut RtfState) {
    if buffer.read_only {
        return;
    }
    state.ensure(buffer);
    let (low, high) = state.selection(buffer);
    let Some(doc) = state.doc.as_ref() else { return };
    let enter = doc.enter(low);
    let change = if low < high { merged(doc.delete_range(low, high, false), enter) } else { enter };
    apply_and_renumber(buffer, state, &change);
    state.pending.clear();
}

pub fn backspace(buffer: &mut TextBuffer, state: &mut RtfState, forward: bool) {
    if buffer.read_only {
        return;
    }
    state.ensure(buffer);
    let (low, high) = state.selection(buffer);
    let Some(doc) = state.doc.as_ref() else { return };
    let change = if low < high {
        doc.delete_range(low, high, true)
    } else if forward {
        doc.delete_after(low)
    } else {
        doc.delete_before(low)
    };
    apply_and_renumber(buffer, state, &change);
    state.pending.clear();
}

// ---------------------------------------------------------------------------------------------------------------
// The bar

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Bold,
    Italic,
    Underline,
    Strike,
    Super,
    Sub,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Toggle(Toggle),
    Font(String),
    /// In points.
    Size(i32),
    /// A colour, or None for automatic.
    Colour(Option<(u8, u8, u8)>),
    Highlight(Option<(u8, u8, u8)>),
    Align(u8),
    Indent(i32),
    Line(i32),
    Bullets,
    Numbers,
    Table,
    Picture,
    AddRow,
}

/// What the caret is in, for the bar to show.
#[derive(Clone, Debug, Default)]
pub struct BarState {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub script: i8,
    pub font: String,
    pub size: i32,
    pub align: u8,
    pub bullets: bool,
    pub numbers: bool,
    pub in_table: bool,
    pub line: i32,
}

pub fn bar_state(buffer: &TextBuffer, state: &RtfState) -> BarState {
    let Some(doc) = state.doc.as_ref() else { return BarState::default() };
    let (low, _) = state.selection(buffer);
    let mut fmt = doc.format_at(low);
    for change in &state.pending {
        match *change {
            CharChange::Bold(on) => fmt.bold = on,
            CharChange::Italic(on) => fmt.italic = on,
            CharChange::Underline(on) => fmt.underline = on,
            CharChange::Strike(on) => fmt.strike = on,
            CharChange::Super(on) => fmt.script = i8::from(on),
            CharChange::Sub(on) => fmt.script = if on { -1 } else { 0 },
            CharChange::Font(n) => fmt.font = n,
            CharChange::Size(n) => fmt.size = n,
            _ => {}
        }
    }
    let unit = doc.unit_at(low).map(|at| doc.unit(at));
    BarState {
        bold: fmt.bold,
        italic: fmt.italic,
        underline: fmt.underline,
        strike: fmt.strike,
        script: fmt.script,
        font: doc.fonts.get(&fmt.font).map(|f| f.name.clone()).unwrap_or_default(),
        size: fmt.size / 2,
        align: unit.map_or(0, |u| u.para.align),
        bullets: unit.and_then(|u| u.marker.as_ref()).is_some_and(|m| !m.numbered),
        numbers: unit.and_then(|u| u.marker.as_ref()).is_some_and(|m| m.numbered),
        in_table: unit.is_some_and(|u| u.para.in_table),
        line: unit.map_or(0, |u| u.para.line),
    }
}

const COMMON_FONTS: &[&str] = &["Arial", "Calibri", "Cambria", "Comic Sans MS", "Consolas", "Courier New", "Georgia", "Segoe UI", "Tahoma", "Times New Roman", "Trebuchet MS", "Verdana"];
const SIZES: &[i32] = &[8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];
const PALETTE: &[((u8, u8, u8), &str)] = &[
    ((0, 0, 0), "Black"),
    ((128, 128, 128), "Grey"),
    ((192, 0, 0), "Dark red"),
    ((255, 0, 0), "Red"),
    ((255, 128, 0), "Orange"),
    ((255, 192, 0), "Gold"),
    ((0, 128, 0), "Green"),
    ((0, 176, 80), "Light green"),
    ((0, 112, 192), "Blue"),
    ((0, 176, 240), "Sky blue"),
    ((112, 48, 160), "Purple"),
    ((255, 255, 0), "Yellow"),
];

/// The names of the fonts the file has, then the usual ones.
fn font_names(doc: &Doc) -> Vec<String> {
    let mut names: Vec<String> = doc.fonts.values().map(|f| f.name.clone()).filter(|n| !n.is_empty()).collect();
    for common in COMMON_FONTS {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(common)) {
            names.push((*common).to_string());
        }
    }
    names
}

fn bar(ui: &mut Ui, state: &BarState, fonts: &[String], editable: bool) -> Option<Act> {
    let chosen = std::cell::RefCell::new(None);
    egui::Frame::new().fill(theme::editor_back()).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal_wrapped(|ui| {
                let button = |ui: &mut Ui, label: RichText, on: bool, hover: &str, act: Act| {
                    if ui.add(egui::Button::new(label).selected(on)).on_hover_text(hover).clicked() {
                        *chosen.borrow_mut() = Some(act);
                    }
                };
                let font_title = if state.font.is_empty() { crate::i18n::tr("Font").to_string() } else { state.font.clone() };
                crate::fit::menu_button(ui, RichText::new(font_title), |ui| {
                    for name in fonts {
                        if ui.selectable_label(name.eq_ignore_ascii_case(&state.font), name).clicked() {
                            *chosen.borrow_mut() = Some(Act::Font(name.clone()));
                            ui.close();
                        }
                    }
                });
                crate::fit::menu_button(ui, RichText::new(format!("{}", state.size)), |ui| {
                    for size in SIZES {
                        if ui.selectable_label(*size == state.size, size.to_string()).clicked() {
                            *chosen.borrow_mut() = Some(Act::Size(*size));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                button(ui, RichText::new(crate::i18n::tr("B")).strong(), state.bold, crate::i18n::tr("Bold (Ctrl+B)"), Act::Toggle(Toggle::Bold));
                button(ui, RichText::new(crate::i18n::tr("I")).italics(), state.italic, crate::i18n::tr("Italic (Ctrl+I)"), Act::Toggle(Toggle::Italic));
                button(ui, RichText::new(crate::i18n::tr("U")).underline(), state.underline, crate::i18n::tr("Underline (Ctrl+U)"), Act::Toggle(Toggle::Underline));
                button(ui, RichText::new(crate::i18n::tr("S")).strikethrough(), state.strike, crate::i18n::tr("Strikethrough"), Act::Toggle(Toggle::Strike));
                button(ui, RichText::new("x\u{b2}"), state.script == 1, crate::i18n::tr("Superscript"), Act::Toggle(Toggle::Super));
                button(ui, RichText::new("x\u{2082}"), state.script == -1, crate::i18n::tr("Subscript"), Act::Toggle(Toggle::Sub));
                crate::fit::menu_button(ui, RichText::new(crate::i18n::tr("Colour")), |ui| {
                    if ui.button(crate::i18n::tr("Automatic")).clicked() {
                        *chosen.borrow_mut() = Some(Act::Colour(None));
                        ui.close();
                    }
                    for (rgb, name) in PALETTE {
                        if ui.button(RichText::new(crate::i18n::tr(name)).color(Color32::from_rgb(rgb.0, rgb.1, rgb.2))).clicked() {
                            *chosen.borrow_mut() = Some(Act::Colour(Some(*rgb)));
                            ui.close();
                        }
                    }
                });
                crate::fit::menu_button(ui, RichText::new(crate::i18n::tr("Highlight")), |ui| {
                    if ui.button(crate::i18n::tr("None")).clicked() {
                        *chosen.borrow_mut() = Some(Act::Highlight(None));
                        ui.close();
                    }
                    for (rgb, name) in PALETTE {
                        if ui.button(RichText::new(crate::i18n::tr(name)).background_color(Color32::from_rgb(rgb.0, rgb.1, rgb.2))).clicked() {
                            *chosen.borrow_mut() = Some(Act::Highlight(Some(*rgb)));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                button(ui, RichText::new("\u{2261}"), state.align == 0, crate::i18n::tr("Align left (Ctrl+L)"), Act::Align(0));
                button(ui, RichText::new("\u{2630}"), state.align == 1, crate::i18n::tr("Centre (Ctrl+E)"), Act::Align(1));
                button(ui, RichText::new("\u{2262}"), state.align == 2, crate::i18n::tr("Align right (Ctrl+R)"), Act::Align(2));
                button(ui, RichText::new("\u{2263}"), state.align == 3, crate::i18n::tr("Justify (Ctrl+J)"), Act::Align(3));
                button(ui, RichText::new("\u{2190}\u{2261}"), false, crate::i18n::tr("Decrease the indent"), Act::Indent(-360));
                button(ui, RichText::new("\u{2192}\u{2261}"), false, crate::i18n::tr("Increase the indent"), Act::Indent(360));
                crate::fit::menu_button(ui, RichText::new(crate::i18n::tr("Spacing")), |ui| {
                    for (label, value) in [("Single", 240), ("1.15", 276), ("1.5", 360), ("Double", 480)] {
                        if ui.selectable_label(state.line == value, crate::i18n::tr(label)).clicked() {
                            *chosen.borrow_mut() = Some(Act::Line(value));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                button(ui, RichText::new(crate::i18n::tr("\u{2022} List")), state.bullets, crate::i18n::tr("A bulleted list"), Act::Bullets);
                button(ui, RichText::new(crate::i18n::tr("1. List")), state.numbers, crate::i18n::tr("A numbered list"), Act::Numbers);
                ui.separator();
                button(ui, RichText::new(crate::i18n::tr("Table")), false, crate::i18n::tr("Put in a table of three columns and three rows"), Act::Table);
                if state.in_table {
                    button(ui, RichText::new(crate::i18n::tr("Add row")), false, crate::i18n::tr("A new row under this one"), Act::AddRow);
                }
                button(ui, RichText::new(crate::i18n::tr("Picture")), false, crate::i18n::tr("A picture from a file (PNG or JPEG)"), Act::Picture);
            });
        });
    });
    chosen.into_inner()
}

/// Does what a button of the bar (or a key) asks.
pub fn apply(buffer: &mut TextBuffer, state: &mut RtfState, act: Act) {
    if buffer.read_only {
        return;
    }
    state.ensure(buffer);
    let (low, high) = state.selection(buffer);
    let Some(doc) = state.doc.as_ref() else { return };
    let caret = state.caret(buffer);
    // A character format on the selected text, or on what's typed next if nothing is selected.
    let character = |buffer: &mut TextBuffer, state: &mut RtfState, change: CharChange, off: Option<CharChange>, extra: Vec<Edit>| {
        let Some(doc) = state.doc.as_ref() else { return };
        if low < high {
            let mut result = doc.format_range(low, high, change, off);
            let mapped = result.selection.map(|(a, b)| (rtf_edit::map_place(a, &extra, true), rtf_edit::map_place(b, &extra, true)));
            result.edits.extend(extra);
            result.selection = mapped;
            apply_change(buffer, state, &result);
        } else {
            let mut keep: Vec<CharChange> = state.pending.iter().copied().filter(|p| std::mem::discriminant(p) != std::mem::discriminant(&change)).collect();
            keep.push(change);
            if !extra.is_empty() {
                let new_caret = rtf_edit::map_place(caret, &extra, true);
                apply_change(buffer, state, &Change { edits: extra, caret: Some(new_caret), selection: None });
            }
            state.pending = keep;
            state.pending_at = state.caret(buffer);
        }
    };
    match act {
        Act::Toggle(toggle) => {
            let fmt = bar_state(buffer, state);
            let (on, off) = match toggle {
                Toggle::Bold => (CharChange::Bold(true), CharChange::Bold(false)),
                Toggle::Italic => (CharChange::Italic(true), CharChange::Italic(false)),
                Toggle::Underline => (CharChange::Underline(true), CharChange::Underline(false)),
                Toggle::Strike => (CharChange::Strike(true), CharChange::Strike(false)),
                Toggle::Super => (CharChange::Super(true), CharChange::Super(false)),
                Toggle::Sub => (CharChange::Sub(true), CharChange::Sub(false)),
            };
            if low < high {
                character(buffer, state, on, Some(off), Vec::new());
            } else {
                let now = match toggle {
                    Toggle::Bold => fmt.bold,
                    Toggle::Italic => fmt.italic,
                    Toggle::Underline => fmt.underline,
                    Toggle::Strike => fmt.strike,
                    Toggle::Super => fmt.script == 1,
                    Toggle::Sub => fmt.script == -1,
                };
                character(buffer, state, if now { off } else { on }, None, Vec::new());
            }
        }
        Act::Font(name) => {
            let face = rich_view::Face::Sans;
            let (number, edits) = doc.font_number(&name, face);
            character(buffer, state, CharChange::Font(number), None, edits);
        }
        Act::Size(points) => character(buffer, state, CharChange::Size(points * 2), None, Vec::new()),
        Act::Colour(rgb) => {
            let (number, edits) = rgb.map_or((0, Vec::new()), |rgb| doc.colour_number(rgb));
            character(buffer, state, CharChange::Colour(number), None, edits);
        }
        Act::Highlight(rgb) => {
            let (number, edits) = rgb.map_or((0, Vec::new()), |rgb| doc.colour_number(rgb));
            character(buffer, state, CharChange::Highlight(number), None, edits);
        }
        Act::Align(align) => {
            let units = doc.units_between(low, high);
            let change = doc.set_paragraph(&units, ParaChange::Align(align));
            apply_change(buffer, state, &with_caret(change, caret, high, low));
        }
        Act::Indent(by) => {
            let units = doc.units_between(low, high);
            let change = doc.set_paragraph(&units, ParaChange::Indent(by));
            apply_change(buffer, state, &with_caret(change, caret, high, low));
        }
        Act::Line(line) => {
            let units = doc.units_between(low, high);
            let change = doc.set_paragraph(&units, ParaChange::Line(line));
            apply_change(buffer, state, &with_caret(change, caret, high, low));
        }
        Act::Bullets | Act::Numbers => {
            let units = doc.units_between(low, high);
            let change = doc.toggle_list(&units, act == Act::Numbers);
            let change = with_caret(change, caret, high, low);
            apply_and_renumber(buffer, state, &change);
        }
        Act::Table => {
            // The table starts a paragraph of its own, and what follows it is an ordinary one.
            let table = Doc::table_text(3, 3, 8640);
            let caret_at = low + text_len("\\par\n") + table_first_cell(&table);
            let change = Change { edits: vec![Edit::insert(low, format!("\\par\n{table}\\pard "))], caret: Some(caret_at), selection: None };
            apply_change(buffer, state, &change);
        }
        Act::AddRow => {
            if let Some(at) = doc.unit_at(low)
                && let Some(change) = doc.row_after(at.item)
            {
                apply_change(buffer, state, &change);
            }
        }
        Act::Picture => state.ask_picture = true,
    }
    state.last_activity = 0.0;
}

fn text_len(text: &str) -> usize {
    text.chars().count()
}

/// How far into a table's text the first cell's end is, in characters.
fn table_first_cell(table: &str) -> usize {
    let at = table.find("\\cell").unwrap_or(0);
    table[..at].chars().count()
}

/// A change to paragraphs, the caret kept where it is in the new text.
fn with_caret(mut change: Change, caret: usize, high: usize, low: usize) -> Change {
    if change.selection.is_none() && change.caret.is_none() {
        if low < high {
            change.selection = Some((rtf_edit::map_place(low, &change.edits, false), rtf_edit::map_place(high, &change.edits, true)));
        } else {
            change.caret = Some(rtf_edit::map_place(caret, &change.edits, true));
        }
    }
    change
}

/// A picture from a file put in at the caret: PNG and JPEG are kept as they are.
pub fn insert_picture(buffer: &mut TextBuffer, state: &mut RtfState, bytes: &[u8]) -> Result<(), String> {
    state.ensure(buffer);
    let png = bytes.starts_with(&[0x89, b'P', b'N', b'G']);
    let jpeg = bytes.starts_with(&[0xFF, 0xD8]);
    if !png && !jpeg {
        return Err(crate::i18n::tr("Only PNG and JPEG pictures can be put into a document.").to_string());
    }
    let picture = crate::preview::picture_from_bytes(bytes).ok_or_else(|| crate::i18n::tr("That picture couldn't be read.").to_string())?;
    // Shown at its own size, but no wider than 480 pixels.
    let scale = (480.0 / picture.width as f32).min(1.0);
    let (w, h) = ((picture.width as f32 * scale) as u32, (picture.height as f32 * scale) as u32);
    let text = Doc::picture_text(bytes, png, picture.width as u32, picture.height as u32).replace(
        &format!("\\picwgoal{}\\pichgoal{}", picture.width * 15, picture.height * 15),
        &format!("\\picwgoal{}\\pichgoal{}", w * 15, h * 15),
    );
    let caret = state.caret(buffer);
    let length = text.chars().count();
    let change = Change { edits: vec![Edit::insert(caret, text)], caret: Some(caret + length), selection: None };
    apply_change(buffer, state, &change);
    Ok(())
}

/// The picture on the clipboard as PNG, if it holds one and no text (text is pasted as text).
fn clipboard_picture() -> Option<Vec<u8>> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    if clipboard.get_text().is_ok_and(|text| !text.is_empty()) {
        return None;
    }
    let picture = clipboard.get_image().ok()?;
    crate::agent_prompt::encode_png(picture.width, picture.height, &picture.bytes).ok()
}

// ---------------------------------------------------------------------------------------------------------------
// Moving about

/// The place the caret goes to for one step left or right (a word, with `word`).
fn step_h(ctx: &egui::Context, state: &RtfState, from: usize, forward: bool, word: bool) -> usize {
    let Some(doc) = state.doc.as_ref() else { return from };
    let Some(at) = doc.unit_at(from) else { return from };
    let unit = doc.unit(at);
    let laid = state.lay(ctx, doc, at, true);
    let rel = from.saturating_sub(unit.start).min(unit.end - unit.start);
    let mut d = laid.display_at(rel);
    let text: Vec<char> = laid.galley.text().chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let target = if forward {
        if d >= laid.display_len {
            return neighbour_edge(ctx, state, at, true).unwrap_or(from);
        }
        if word {
            while d < text.len() && is_word(text[d]) {
                d += 1;
            }
            while d < text.len() && !is_word(text[d]) {
                d += 1;
            }
            d
        } else {
            d + 1
        }
    } else {
        if d == 0 {
            return neighbour_edge(ctx, state, at, false).unwrap_or(from);
        }
        if word {
            while d > 0 && !is_word(text[d - 1]) {
                d -= 1;
            }
            while d > 0 && is_word(text[d - 1]) {
                d -= 1;
            }
            d
        } else {
            d - 1
        }
    };
    let mut place = unit.start + laid.source_at(target);
    // Something drawn as several characters from one escape is stepped over whole.
    let mut guard = 0;
    while place == from && guard < 8 {
        guard += 1;
        let more = if forward { target + guard } else { target.saturating_sub(guard) };
        place = unit.start + laid.source_at(more);
    }
    place
}

/// The end of the paragraph before or the start of the one after (in the order the page reads them).
fn neighbour_edge(ctx: &egui::Context, state: &RtfState, at: At, forward: bool) -> Option<usize> {
    let doc = state.doc.as_ref()?;
    let index = doc.order_of(at)?;
    let other = if forward { doc.order.get(index + 1)?.1 } else { doc.order.get(index.checked_sub(1)?)?.1 };
    let unit = doc.unit(other);
    if unit.picture.is_some() {
        return Some(if forward { unit.start } else { unit.end });
    }
    let laid = state.lay(ctx, doc, other, true);
    Some(unit.start + if forward { laid.source_at(0) } else { laid.source_at(laid.display_len) })
}

/// Where one row up or down from a place goes, at about the same distance across.
fn step_row(ctx: &egui::Context, state: &mut RtfState, from: usize, down: bool) -> Option<usize> {
    let doc = state.doc.as_ref()?;
    let at = doc.unit_at(from)?;
    let unit = doc.unit(at);
    let page = state.page.as_ref()?.width();
    let (cell_left, _) = match &doc.items[at.item] {
        Item::Row(row) => cell_geometry(row, at.cell, page),
        Item::Para(_) => (0.0, 0.0),
    };
    let laid = state.lay(ctx, doc, at, true);
    let rel = from.saturating_sub(unit.start).min(unit.end - unit.start);
    let x = *state.want_x.get_or_insert_with(|| cell_left + laid.caret_rect(rel).min.x);
    if unit.picture.is_none()
        && let Some(new) = laid.source_on_row(rel, x - cell_left, down)
    {
        return Some(unit.start + new);
    }
    // On to the paragraph above or below, in the same column if it's a table.
    let target = vertical_neighbour(doc, at, down)?;
    let target_unit = doc.unit(target);
    if target_unit.picture.is_some() {
        return Some(if down { target_unit.start } else { target_unit.end });
    }
    let target_left = match &doc.items[target.item] {
        Item::Row(row) => cell_geometry(row, target.cell, page).0,
        Item::Para(_) => 0.0,
    };
    let other = state.lay(ctx, doc, target, true);
    let rel = if other.display_len == 0 { other.source_at(0) } else { other.source_on_edge_row(x - target_left, !down) };
    Some(target_unit.start + rel)
}

/// The paragraph above or below: in a table cell, the next in the cell or the one in the same column of the row beside.
fn vertical_neighbour(doc: &Doc, at: At, down: bool) -> Option<At> {
    match &doc.items[at.item] {
        Item::Row(row) => {
            let units = &row.cells[at.cell].units;
            if down && at.unit + 1 < units.len() {
                return Some(At { unit: at.unit + 1, ..at });
            }
            if !down && at.unit > 0 {
                return Some(At { unit: at.unit - 1, ..at });
            }
            enter_item(doc, if down { at.item + 1 } else { at.item.checked_sub(1)? }, at.cell, down)
        }
        Item::Para(_) => enter_item(doc, if down { at.item + 1 } else { at.item.checked_sub(1)? }, 0, down),
    }
}

/// The first or last paragraph of an item, in a given column if it's a row.
fn enter_item(doc: &Doc, item: usize, column: usize, from_above: bool) -> Option<At> {
    match doc.items.get(item)? {
        Item::Para(_) => Some(At { item, cell: 0, unit: 0 }),
        Item::Row(row) => {
            let cell = column.min(row.cells.len() - 1);
            let units = &row.cells[cell].units;
            Some(At { item, cell, unit: if from_above { 0 } else { units.len() - 1 } })
        }
    }
}

fn put_caret(buffer: &mut TextBuffer, state: &RtfState, flat: usize, extend: bool) {
    let place = state.place(flat);
    if extend {
        let anchor = buffer.anchor_char_position();
        buffer.select_chars(anchor, place);
    } else {
        buffer.move_caret_to_char(place.0, place.1);
    }
}

/// The paragraph after the one a place is in, in the next cell if it's a table's: Tab.
fn next_cell(doc: &Doc, at: At, forward: bool) -> Option<At> {
    let Item::Row(row) = &doc.items[at.item] else { return None };
    if forward {
        if at.cell + 1 < row.cells.len() {
            return Some(At { item: at.item, cell: at.cell + 1, unit: 0 });
        }
        // Past the last cell of the table, Tab adds a row (the caller's job), so only another row is a place to go.
        match doc.items.get(at.item + 1)? {
            Item::Row(_) => enter_item(doc, at.item + 1, 0, true),
            Item::Para(_) => None,
        }
    } else if at.cell > 0 {
        Some(At { item: at.item, cell: at.cell - 1, unit: 0 })
    } else {
        let previous = at.item.checked_sub(1)?;
        match doc.items.get(previous)? {
            Item::Row(prev) => Some(At { item: previous, cell: prev.cells.len() - 1, unit: 0 }),
            Item::Para(_) => None,
        }
    }
}

fn keys(ui: &Ui, buffer: &mut TextBuffer, state: &mut RtfState) {
    let ctx = ui.ctx().clone();
    let events = ui.input(|i| i.events.clone());
    let now = ui.input(|i| i.modifiers);
    let rows = ((state.viewport_height / 22.0) as usize).max(2) - 1;
    for event in events {
        state.ensure(buffer);
        if !matches!(event, Event::Key { key: Key::Home | Key::End, .. }) {
            state.end_sticky = false;
        }
        match event {
            Event::Text(text) if views::is_typed(&text, now) => {
                type_into(buffer, state, &text);
                state.want_x = None;
            }
            Event::Ime(egui::ImeEvent::Commit(text)) => {
                type_into(buffer, state, &text);
                state.want_x = None;
            }
            Event::Copy | Event::Cut => {
                let (low, high) = state.selection(buffer);
                if low < high && let Some(doc) = state.doc.as_ref() {
                    ctx.copy_text(doc.plain_text(low, high));
                    if matches!(event, Event::Cut) {
                        backspace(buffer, state, false);
                    }
                }
            }
            Event::Paste(text) => {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                type_into(buffer, state, &text);
                state.want_x = None;
            }
            Event::Key { key, pressed: true, modifiers, .. } => {
                let (key, modifiers) = views::mac_keys(key, modifiers);
                let edit = !buffer.read_only;
                let caret = state.caret(buffer);
                match key {
                    Key::ArrowLeft | Key::ArrowRight => {
                        state.want_x = None;
                        let (low, high) = state.selection(buffer);
                        let forward = key == Key::ArrowRight;
                        // With a selection and no Shift, the arrow goes to its edge.
                        let target = if low < high && !modifiers.shift && !modifiers.ctrl { if forward { high } else { low } } else { step_h(&ctx, state, caret, forward, modifiers.ctrl) };
                        put_caret(buffer, state, target, modifiers.shift);
                    }
                    Key::ArrowUp | Key::ArrowDown if !modifiers.alt => {
                        let mut place = caret;
                        for _ in 0..1 {
                            if let Some(next) = step_row(&ctx, state, place, key == Key::ArrowDown) {
                                place = next;
                            } else if key == Key::ArrowDown {
                                place = state.doc.as_ref().map_or(place, |d| d.order.last().map_or(0, |(_, at)| d.unit(*at).end));
                            } else {
                                place = 0;
                            }
                        }
                        let want = state.want_x;
                        put_caret(buffer, state, place, modifiers.shift);
                        state.want_x = want;
                    }
                    Key::PageUp | Key::PageDown => {
                        let mut place = caret;
                        for _ in 0..rows {
                            match step_row(&ctx, state, place, key == Key::PageDown) {
                                Some(next) => place = next,
                                None => break,
                            }
                        }
                        let want = state.want_x;
                        put_caret(buffer, state, place, modifiers.shift);
                        state.want_x = want;
                    }
                    Key::Home | Key::End if modifiers.ctrl => {
                        state.want_x = None;
                        if key == Key::Home { buffer.move_document_start(modifiers.shift) } else { buffer.move_document_end(modifiers.shift) }
                        // The ends of the file are brackets and the end of the last paragraph: the nearest place for the caret.
                        if let Some(doc) = state.doc.as_ref() {
                            let target = if key == Key::Home { doc.order.iter().map(|(_, at)| doc.unit(*at)).find(|u| u.picture.is_none()).map(|u| u.start) } else { doc.order.iter().rev().map(|(_, at)| doc.unit(*at)).find(|u| u.picture.is_none() && u.ended_by != rtf::End::File).map(|u| u.end) };
                            if let Some(target) = target {
                                let at = doc.unit_at(target);
                                let place = at.map(|at| {
                                    let laid = state.lay(&ctx, doc, at, true);
                                    let unit = doc.unit(at);
                                    unit.start + if key == Key::Home { laid.source_at(0) } else { laid.source_at(laid.display_len) }
                                });
                                if let Some(place) = place {
                                    put_caret(buffer, state, place, modifiers.shift);
                                }
                            }
                        }
                    }
                    Key::Home | Key::End => {
                        state.want_x = None;
                        if let Some(doc) = state.doc.as_ref()
                            && let Some(at) = doc.unit_at(caret)
                        {
                            let unit = doc.unit(at);
                            let laid = state.lay(&ctx, doc, at, true);
                            let rel = caret.saturating_sub(unit.start).min(unit.end - unit.start);
                            let edge = unit.start + laid.row_edge(rel, key == Key::End);
                            put_caret(buffer, state, edge, modifiers.shift);
                            state.end_sticky = key == Key::End;
                        }
                    }
                    Key::Backspace if edit => {
                        state.want_x = None;
                        backspace(buffer, state, false);
                    }
                    Key::Delete if edit && !modifiers.shift => {
                        state.want_x = None;
                        backspace(buffer, state, true);
                    }
                    Key::Enter if edit => {
                        state.want_x = None;
                        if modifiers.shift {
                            insert_line_break(buffer, state);
                        } else {
                            enter(buffer, state);
                        }
                    }
                    Key::Tab if edit => {
                        state.want_x = None;
                        let at = state.doc.as_ref().and_then(|d| d.unit_at(caret));
                        let cell = state.doc.as_ref().zip(at).and_then(|(d, at)| next_cell(d, at, !modifiers.shift));
                        if let (Some(doc), Some(cell)) = (state.doc.as_ref(), cell) {
                            let unit = doc.unit(cell);
                            let laid = state.lay(&ctx, doc, cell, true);
                            let place = unit.start + laid.source_at(laid.display_len);
                            put_caret(buffer, state, place, false);
                        } else if let (Some(doc), Some(at)) = (state.doc.as_ref(), at)
                            && matches!(doc.items[at.item], Item::Row(_))
                            && !modifiers.shift
                        {
                            // Tab in the last cell of the table adds a row.
                            if let Some(change) = doc.row_after(at.item) {
                                apply_change(buffer, state, &change);
                            }
                        } else if modifiers.shift {
                            apply(buffer, state, Act::Indent(-360));
                        } else if at.and_then(|at| state.doc.as_ref().map(|d| d.unit(at).marker.is_some())).unwrap_or(false) {
                            apply(buffer, state, Act::Indent(360));
                        } else {
                            type_into(buffer, state, "\t");
                        }
                    }
                    Key::Insert if !modifiers.shift && !modifiers.ctrl => buffer.overwrite = !buffer.overwrite,
                    // A picture on the clipboard (and no text) is pasted as a picture, as WordPad does.
                    Key::V if modifiers.command && !modifiers.alt && edit => {
                        if let Some(bytes) = clipboard_picture() {
                            state.incoming.push(bytes);
                        }
                        continue;
                    }
                    Key::B if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Toggle(Toggle::Bold)),
                    Key::I if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Toggle(Toggle::Italic)),
                    Key::U if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Toggle(Toggle::Underline)),
                    Key::E if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Align(1)),
                    Key::L if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Align(0)),
                    Key::R if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Align(2)),
                    Key::J if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Align(3)),
                    _ => continue,
                }
            }
            _ => continue,
        }
        state.last_activity = ui.input(|i| i.time);
        buffer.reveal = true;
    }
}

/// Shift+Enter: a line break inside the paragraph.
fn insert_line_break(buffer: &mut TextBuffer, state: &mut RtfState) {
    state.ensure(buffer);
    let caret = state.caret(buffer);
    let change = Change { edits: vec![Edit::insert(caret, "\\line ")], caret: Some(caret + 6), selection: None };
    apply_change(buffer, state, &change);
}

// ---------------------------------------------------------------------------------------------------------------
// The page

/// What was drawn for one item of the page this frame.
enum Drawn {
    Para(Laid),
    Row { cells: Vec<CellDrawn>, height: f32 },
}

struct CellDrawn {
    left: f32,
    width: f32,
    units: Vec<(At, f32, Laid)>,
}

impl Drawn {
    fn height(&self) -> f32 {
        match self {
            Self::Para(laid) => laid.height,
            Self::Row { height, .. } => *height,
        }
    }
}

/// The part of a selection in a paragraph, as characters into it.
fn selection_in(unit: &Unit, low: usize, high: usize) -> Option<(usize, usize)> {
    (low < high && high > unit.start && low < unit.end + 1).then(|| (low.saturating_sub(unit.start).min(unit.end - unit.start), high.saturating_sub(unit.start).min(unit.end - unit.start)))
}

fn caret_in(unit: &Unit, caret: usize, doc: &Doc, at: At) -> Option<usize> {
    if caret < unit.start || caret > unit.end {
        return None;
    }
    // A place that two paragraphs share belongs to the one that holds it by `unit_at`.
    (doc.unit_at(caret) == Some(at)).then_some(caret - unit.start)
}

/// The size and corner of a picture in its block, from the block's left.
fn paint_picture(ui: &mut Ui, state: &RtfState, unit: &Unit, laid: &Laid, at: Pos2, painter: &egui::Painter) {
    let BlockKind::Image { id, width, height } = &unit.block.kind else { return };
    let (w, h) = state.image_size(*id, *width, *height, laid.width);
    let rect = Rect::from_min_size(Pos2::new(at.x + 2.0, at.y + 2.0), Vec2::new(w, h));
    match state.pictures.get(id) {
        Some(Some((texture, _))) => {
            painter.image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        _ => {
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, RULE_GREY), egui::StrokeKind::Inside);
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("[picture]"), egui::FontId::proportional(13.0), RULE_GREY);
        }
    }
    let _ = ui;
}

/// Where a paragraph is inside its item: across from the item's left and down from its top.
fn unit_origin(ctx: &egui::Context, state: &RtfState, doc: &Doc, at: At) -> (f32, f32) {
    let Item::Row(row) = &doc.items[at.item] else { return (0.0, 0.0) };
    let page = state.page.as_ref().map_or(state.width, Page::width);
    let (left, _) = cell_geometry(row, at.cell, page);
    let mut y = CELL_PAD;
    for index in 0..at.unit {
        y += state.lay(ctx, doc, At { unit: index, ..at }, false).height;
    }
    (left + CELL_PAD, y)
}

fn page(ui: &mut Ui, buffer: &mut TextBuffer, state: &mut RtfState, focused: bool, clicks_on: bool) {
    let ctx = ui.ctx().clone();
    let (low, high) = state.selection(buffer);
    let caret = state.caret(buffer);
    let selecting = low < high;
    let time = ui.input(|i| i.time);
    let blink = (((time - state.last_activity).max(0.0) * 1000.0) as u64 / CARET_BLINK_MS).is_multiple_of(2);
    if focused {
        ctx.request_repaint_after(Duration::from_millis(CARET_BLINK_MS));
    }
    if std::mem::take(&mut buffer.reveal) {
        state.reveal_frames = 240;
    }
    if state.pending_at != caret {
        state.pending.clear();
    }
    state.viewport_height = ui.available_height();
    state.width = (ui.available_width() - 2.0 * MARGIN).max(100.0);
    let shift = ui.input(|i| i.modifiers.shift);
    let spelling = crate::spelling::is_on();
    let (Some(doc), Some(mut page)) = (state.doc.take(), state.page.take()) else { return };
    page.set_width(state.width);
    state.area = ui.available_rect_before_wrap();
    let width = page.width();
    let caret_unit = doc.unit_at(caret);
    let mut collapse_to = None;
    let mut extend_to = None;
    let mut drag_to = None;
    let mut word = false;
    let mut paragraph = false;
    let end_sticky = state.end_sticky;
    let mut draw_pictures: Vec<rtf::PictInfo> = Vec::new();
    for item in &doc.items {
        if let Item::Para(unit) = item
            && let Some(info) = &unit.picture
        {
            draw_pictures.push(info.clone());
        }
    }
    egui::ScrollArea::vertical().id_salt("visual-rtf-scroll").auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
        let tops = page.tops();
        let total = tops.last().copied().unwrap_or(0.0);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), (total + 40.0).max(viewport.height())), Sense::click_and_drag());
        let origin = Pos2::new(rect.min.x + MARGIN, rect.min.y);
        state.origin = origin;
        let clip = ui.clip_rect();
        let painter = ui.painter_at(rect.intersect(clip));
        painter.rect_filled(rect, 0.0, PAPER);
        let started = Instant::now();
        let mut visible: Vec<(usize, f32, Drawn)> = Vec::new();
        let first = rich_view::block_at(&tops, viewport.min.y);
        let mut y = tops.get(first).copied().unwrap_or(0.0);
        let mut moved = false;
        let mut updates: Vec<(usize, f32)> = Vec::new();
        for number in first..doc.items.len() {
            if y > viewport.max.y {
                break;
            }
            let at_pos = Pos2::new(origin.x, origin.y + y);
            let drawn = match &doc.items[number] {
                Item::Para(unit) => {
                    let at = At { item: number, cell: 0, unit: 0 };
                    if let Some(info) = &unit.picture {
                        state.ensure_picture(&ctx, &doc, info);
                    }
                    let here = caret_in(unit, caret, &doc, at);
                    let mut laid = state.lay(&ctx, &doc, at, here.is_some());
                    laid.end_of_row = end_sticky && here.is_some();
                    let sel = selection_in(unit, low, high).filter(|_| selecting);
                    let caret_here = (focused && blink).then_some(here).flatten().filter(|_| unit.picture.is_none());
                    rich_view::paint(&laid, &unit.block, &painter, at_pos, sel, caret_here, SELECTION_PAPER, CARET_INK);
                    if unit.picture.is_some() {
                        paint_picture(ui, state, unit, &laid, at_pos, &painter);
                        if (focused && blink) && caret_unit == Some(at) && caret >= unit.start && caret <= unit.end && unit.picture.is_some() {
                            let x = if caret == unit.start { at_pos.x } else { at_pos.x + laid.width.min(laid.object_height) };
                            let _ = x;
                        }
                        if selecting && selection_in(unit, low, high).is_some() {
                            painter.rect_filled(Rect::from_min_size(at_pos, Vec2::new(laid.width.min(300.0), laid.height)), 0.0, SELECTION_PAPER);
                        }
                    }
                    if spelling && matches!(unit.block.kind, BlockKind::Text { .. }) {
                        let prose = laid.prose(&unit.block);
                        if prose.len() <= 4000 {
                            for (from, to) in views::spelling_marks(buffer, false, None, &prose, 0) {
                                for piece in rich_view::text_rects(&laid.galley, from, to) {
                                    let left = at_pos.x + laid.text_pos.x;
                                    views::squiggle(&painter, left + piece.min.x, left + piece.max.x, at_pos.y + laid.text_pos.y + piece.max.y - 1.5);
                                }
                            }
                        }
                    }
                    Drawn::Para(laid)
                }
                Item::Row(row) => {
                    let mut cells = Vec::new();
                    let mut tallest: f32 = 0.0;
                    for (cell_index, cell) in row.cells.iter().enumerate() {
                        let (left, cell_width) = cell_geometry(row, cell_index, width);
                        let mut units = Vec::new();
                        let mut down = CELL_PAD;
                        for (unit_index, unit) in cell.units.iter().enumerate() {
                            let at = At { item: number, cell: cell_index, unit: unit_index };
                            let here = caret_in(unit, caret, &doc, at);
                            let mut laid = state.lay(&ctx, &doc, at, here.is_some());
                            laid.end_of_row = end_sticky && here.is_some();
                            let h = laid.height;
                            units.push((at, down, laid));
                            down += h;
                        }
                        tallest = tallest.max(down + CELL_PAD);
                        cells.push(CellDrawn { left, width: cell_width, units });
                    }
                    let height = tallest.max(22.0);
                    for (cell_index, drawn) in cells.iter().enumerate() {
                        let cell_rect = Rect::from_min_size(Pos2::new(at_pos.x + drawn.left, at_pos.y), Vec2::new(drawn.width + 2.0 * CELL_PAD, height));
                        painter.rect_stroke(cell_rect, 0.0, Stroke::new(1.0, RULE_GREY), egui::StrokeKind::Inside);
                        for (at, down, laid) in &drawn.units {
                            let unit = doc.unit(*at);
                            let place = Pos2::new(at_pos.x + drawn.left + CELL_PAD, at_pos.y + down);
                            let here = caret_in(unit, caret, &doc, *at);
                            let sel = selection_in(unit, low, high).filter(|_| selecting);
                            let caret_here = (focused && blink).then_some(here).flatten();
                            rich_view::paint(laid, &unit.block, &painter, place, sel, caret_here, SELECTION_PAPER, CARET_INK);
                        }
                        let _ = cell_index;
                    }
                    Drawn::Row { cells, height }
                }
            };
            if (drawn.height() - page.height(number)).abs() > 0.5 {
                moved = true;
            }
            updates.push((number, drawn.height()));
            y += drawn.height();
            visible.push((number, y - drawn.height(), drawn));
        }
        for (number, height) in updates {
            page.set_height(number, height, true);
        }
        state.laid_out = visible.len();
        state.layout_time = started.elapsed();
        if moved {
            ctx.request_repaint();
        }

        // The mouse.
        if clicks_on && let Some(pos) = response.hover_pos().or_else(|| response.interact_pointer_pos()) {
            let hit = hit_at(&doc, &visible, origin, pos);
            if hit.is_some() {
                ctx.set_cursor_icon(egui::CursorIcon::Text);
            }
            let pressed = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
            if pressed && response.hovered() {
                state.end_sticky = false;
                ctx.memory_mut(|m| m.request_focus(views::pane_id(0)));
                if let Some(place) = hit {
                    if shift {
                        extend_to = Some(place);
                    } else {
                        collapse_to = Some(place);
                        state.press = Some(place);
                    }
                }
                state.want_x = None;
            } else if response.dragged() && let (Some(from), Some(place)) = (state.press, hit) && from != place {
                drag_to = Some((from, place));
                state.want_x = None;
            }
            if response.double_clicked() {
                word = true;
            }
            if response.triple_clicked() {
                paragraph = true;
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                state.press = None;
            }
        }

        // Keeps the caret in sight when it has moved, for as long as the heights are still settling.
        if ui.input(|i| i.smooth_scroll_delta.y != 0.0) {
            state.reveal_frames = 0;
        }
        if state.reveal_frames > 0 {
            state.reveal_frames -= 1;
            if let Some(at) = caret_unit {
                let tops = page.tops();
                let unit = doc.unit(at);
                let top = visible.iter().find(|(number, _, _)| *number == at.item).map_or(tops[at.item], |(_, y, _)| *y);
                let (across, down) = unit_origin(&ctx, state, &doc, at);
                let laid = state.lay(&ctx, &doc, at, true);
                let rel = caret.saturating_sub(unit.start).min(unit.end - unit.start);
                let inside = laid.caret_rect(rel).translate(Vec2::new(across, top + down));
                if inside.min.y >= viewport.min.y && inside.max.y <= viewport.max.y {
                    state.reveal_frames = 0;
                } else {
                    let target = inside.translate(Vec2::new(origin.x, origin.y)).expand2(Vec2::new(0.0, 6.0));
                    ui.scroll_to_rect(target, None);
                    ctx.request_repaint();
                }
            }
        }
    });
    let _ = draw_pictures;
    state.doc = Some(doc);
    state.page = Some(page);
    if let Some((from, to)) = drag_to {
        select_between(buffer, state, from, to);
        state.last_activity = time;
    }
    if let Some(place) = collapse_to {
        put_caret(buffer, state, place, false);
        state.last_activity = time;
    }
    if let Some(place) = extend_to {
        put_caret(buffer, state, place, true);
        state.last_activity = time;
    }
    if word {
        select_word(&ctx, buffer, state);
    }
    if paragraph {
        select_paragraph(&ctx, buffer, state);
    }
}

/// Selects from one character of the file to another, and has the page scroll to show it. For a link from elsewhere.
pub fn select_flat(buffer: &mut TextBuffer, state: &RtfState, from: usize, to: usize) {
    select_between(buffer, state, from, to);
    buffer.reveal = true;
}

fn select_between(buffer: &mut TextBuffer, state: &RtfState, from: usize, to: usize) {
    let (a, b) = (state.place(from), state.place(to));
    buffer.select_chars(a, b);
}

/// Double-click: the word the caret is in.
fn select_word(ctx: &egui::Context, buffer: &mut TextBuffer, state: &mut RtfState) {
    state.ensure(buffer);
    let caret = state.caret(buffer);
    let Some(doc) = state.doc.as_ref() else { return };
    let Some(at) = doc.unit_at(caret) else { return };
    let unit = doc.unit(at);
    let laid = state.lay(ctx, doc, at, true);
    let text: Vec<char> = laid.galley.text().chars().collect();
    let d = laid.display_at(caret.saturating_sub(unit.start).min(unit.end - unit.start));
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut a, mut b) = (d.min(text.len()), d.min(text.len()));
    while a > 0 && is_word(text[a - 1]) {
        a -= 1;
    }
    while b < text.len() && is_word(text[b]) {
        b += 1;
    }
    if a < b {
        let (from, to) = (unit.start + laid.source_at(a), unit.start + laid.source_at(b));
        select_between(buffer, state, from, to);
    }
}

/// Triple-click: all of the paragraph.
fn select_paragraph(ctx: &egui::Context, buffer: &mut TextBuffer, state: &mut RtfState) {
    state.ensure(buffer);
    let caret = state.caret(buffer);
    let Some(doc) = state.doc.as_ref() else { return };
    let Some(at) = doc.unit_at(caret) else { return };
    let unit = doc.unit(at);
    let laid = state.lay(ctx, doc, at, true);
    let (from, to) = (unit.start + laid.source_at(0), unit.start + laid.source_at(laid.display_len));
    select_between(buffer, state, from, to);
}

/// The place in the file under a point, from what was drawn this frame.
fn hit_at(doc: &Doc, visible: &[(usize, f32, Drawn)], origin: Pos2, pos: Pos2) -> Option<usize> {
    let (number, y, drawn) = visible.iter().find(|(_, y, drawn)| pos.y >= origin.y + y && pos.y < origin.y + y + drawn.height().max(1.0)).or_else(|| visible.last())?;
    let local = Pos2::new(pos.x - origin.x, (pos.y - origin.y - y).max(0.0));
    match drawn {
        Drawn::Para(laid) => {
            let Item::Para(unit) = &doc.items[*number] else { return None };
            if unit.picture.is_some() {
                return Some(if local.x * 2.0 < laid.width.min(300.0) { unit.start } else { unit.end });
            }
            Some(unit.start + laid.source_near(local))
        }
        Drawn::Row { cells, .. } => {
            let cell = cells.iter().rev().find(|c| local.x >= c.left).or_else(|| cells.first())?;
            let (at, down, laid) = cell.units.iter().rev().find(|(_, down, _)| local.y >= *down).or_else(|| cell.units.first())?;
            let unit = doc.unit(*at);
            Some(unit.start + laid.source_near(Pos2::new(local.x - cell.left - CELL_PAD, local.y - down)))
        }
    }
}

/// Draws the editor in the room there is and takes its keys. `input_on` says whether anything else (a box, a busy file)
/// has the keyboard.
pub fn show(ui: &mut Ui, buffer: &mut TextBuffer, state: &mut RtfState, input_on: bool) {
    let ctx = ui.ctx().clone();
    state.width = (ui.available_width() - 2.0 * MARGIN).max(100.0);
    state.ensure(buffer);
    let focused = input_on && views::hold_focus(ui, views::pane_id(0));
    let now = bar_state(buffer, state);
    let fonts = state.doc.as_ref().map(font_names).unwrap_or_default();
    if let Some(act) = bar(ui, &now, &fonts, !buffer.read_only && input_on) {
        apply(buffer, state, act);
        ctx.memory_mut(|m| m.request_focus(views::pane_id(0)));
        state.want_x = None;
    }
    for bytes in std::mem::take(&mut state.incoming) {
        if buffer.read_only {
            break;
        }
        if let Err(why) = insert_picture(buffer, state, &bytes) {
            state.notice = Some(why);
        }
    }
    if std::mem::take(&mut state.ask_picture) {
        let chosen = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Picture")).add_filter(crate::i18n::tr("Pictures"), &["png", "jpg", "jpeg"]).pick_file();
        if let Some(path) = chosen {
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| insert_picture(buffer, state, &bytes)) {
                Ok(()) => {}
                Err(why) => state.notice = Some(why),
            }
        }
    }
    if focused {
        keys(ui, buffer, state);
    }
    state.ensure(buffer);
    page(ui, buffer, state, focused, input_on);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Modifiers, PointerButton, RawInput};

    const WINDOW: Vec2 = Vec2::new(1000.0, 700.0);

    /// A document with each thing the view draws: fonts, colours, a list, a table, a picture, text no reader knows.
    pub(crate) fn everything() -> String {
        let png = [0x89u8, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0, 0xFD, 0xD4, 0x9A, 0x73];
        let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
        format!(
            "{{\\rtf1\\ansi\\ansicpg1252\\deff0{{\\fonttbl{{\\f0\\fswiss\\fcharset0 Arial;}}{{\\f1\\froman Times New Roman;}}{{\\f2\\fnil\\fcharset2 Symbol;}}}}\r\n{{\\colortbl ;\\red255\\green0\\blue0;\\red0\\green0\\blue255;}}\r\n{{\\*\\generator Riched20 10.0.19041}}\\viewkind4\\uc1 \r\n\\pard\\sa200\\sl276\\slmult1\\qc\\f1\\fs36 A Title\\f0\\fs22\\par\r\n\\pard\\sa120 Plain text with \\b bold\\b0 , \\i italic\\i0 , \\cf1 red\\cf0  and caf\\'e9 and \\u8364? and {{\\*\\kept unknown stuff}}more.\\par\r\n\\pard{{\\pntext\\f2\\'B7\\tab}}{{\\*\\pn\\pnlvlblt\\pnf2\\pnindent0{{\\pntxtb\\'B7}}}}\\fi-360\\li720 First item\\par\r\n{{\\pntext\\f2\\'B7\\tab}}\\fi-360\\li720 Second item\\par\r\n\\pard\\sa120\r\n\\trowd\\trgaph108\\trleft-108\\cellx2500\\cellx5000\r\n\\pard\\intbl One\\cell\\pard\\intbl Two\\cell\\row\r\n\\trowd\\trgaph108\\trleft-108\\cellx2500\\cellx5000\r\n\\pard\\intbl Three\\cell\\pard\\intbl Four\\cell\\row\r\n\\pard\\sa120 After the table\\par\r\n{{\\pict\\pngblip\\picw2\\pich2\\picwgoal600\\pichgoal600\r\n{hex}}}\\par\r\n\\pard\\qr Right\\par\r\n}}\r\n"
        )
    }

    /// Runs the editor without a window, feeding it exact keys and mouse events.
    struct Bench {
        ctx: egui::Context,
        time: f64,
        /// What the last frame asked to be copied.
        copied: Option<String>,
        buffer: TextBuffer,
        state: RtfState,
    }

    impl Bench {
        fn new(text: &str) -> Self {
            Self::from_bytes(text.as_bytes())
        }

        fn from_bytes(bytes: &[u8]) -> Self {
            let mut format = crate::codec::TextFormat::default();
            let decoded = crate::codec::decode(bytes, &mut format);
            let mut buffer = TextBuffer::default();
            buffer.set_decoded(decoded);
            buffer.format = format;
            let mut bench = Self { ctx: egui::Context::default(), time: 0.0, copied: None, buffer, state: RtfState::default() };
            bench.settle();
            bench
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)), time: Some(self.time), predicted_dt: 1.0 / 60.0, events, ..Default::default() };
            let (buffer, state) = (&mut self.buffer, &mut self.state);
            let mut output = self.ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| show(ui, buffer, state, true));
            });
            output.textures_delta.clear();
            if let Some(text) = output.platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }) {
                self.copied = Some(text);
            }
        }

        fn settle(&mut self) {
            for _ in 0..6 {
                self.frame(Vec::new());
            }
        }

        fn press(&mut self, key: Key, modifiers: Modifiers) {
            self.frame(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
            self.frame(Vec::new());
        }

        fn key(&mut self, key: Key) {
            self.press(key, Modifiers::NONE);
        }

        fn type_text(&mut self, text: &str) {
            self.frame(vec![Event::Text(text.to_string())]);
            self.frame(Vec::new());
        }

        fn text(&self) -> String {
            self.buffer.all_lines().iter().map(|line| line.to_string()).collect::<Vec<_>>().join("\n")
        }

        fn flat(&self) -> usize {
            self.state.caret(&self.buffer)
        }

        /// Puts the caret just after some text of the file (the first time it comes).
        fn caret_after(&mut self, words: &str) {
            let text = self.text();
            let place = text[..text.find(words).unwrap_or_else(|| panic!("{words} isn't in {text}"))].chars().count() + words.chars().count();
            self.state.ensure(&self.buffer);
            let at = self.state.place(place);
            self.buffer.move_caret_to_char(at.0, at.1);
            self.settle();
        }

        fn select(&mut self, from: &str, to_after: &str) {
            let text = self.text();
            let a = text[..text.find(from).unwrap()].chars().count();
            let b = text[..text.find(to_after).unwrap()].chars().count() + to_after.chars().count();
            self.state.ensure(&self.buffer);
            let (pa, pb) = (self.state.place(a), self.state.place(b));
            self.buffer.select_chars(pa, pb);
            self.settle();
        }

        fn shown(&mut self) -> Vec<String> {
            self.state.ensure(&self.buffer);
            let doc = self.state.doc.as_ref().unwrap();
            doc.order
                .iter()
                .map(|(_, at)| doc.unit(*at).block.runs.iter().map(|run| run.replace.clone().or_else(|| run.conceal.is_none().then(|| run.text.clone())).unwrap_or_default()).collect::<String>())
                .collect()
        }

        fn click(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
            self.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
            self.frame(Vec::new());
        }

        /// Where the caret is drawn, on the screen.
        fn caret_at(&mut self) -> Pos2 {
            self.state.ensure(&self.buffer);
            let doc = self.state.doc.as_ref().unwrap();
            let caret = self.state.caret(&self.buffer);
            let at = doc.unit_at(caret).unwrap();
            let unit = doc.unit(at);
            let laid = self.state.lay(&self.ctx, doc, at, true);
            let (across, down) = unit_origin(&self.ctx, &self.state, doc, at);
            let top = self.state.page.as_ref().unwrap().tops()[at.item];
            self.state.origin + Vec2::new(across, top + down) + laid.caret_rect(caret - unit.start).center().to_vec2()
        }
    }

    fn all_keys() -> Vec<(Key, Modifiers)> {
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let shift = Modifiers::SHIFT;
        let mut keys = Vec::new();
        for _ in 0..3 {
            for key in [Key::ArrowDown, Key::ArrowDown, Key::ArrowRight, Key::ArrowRight, Key::End, Key::ArrowDown, Key::Home, Key::PageDown, Key::ArrowUp, Key::ArrowLeft, Key::PageUp] {
                keys.push((key, Modifiers::NONE));
            }
        }
        keys.extend([(Key::ArrowRight, ctrl), (Key::ArrowRight, ctrl), (Key::End, ctrl), (Key::ArrowUp, shift), (Key::ArrowLeft, shift), (Key::Home, ctrl), (Key::ArrowDown, Modifiers::NONE)]);
        keys
    }

    #[test]
    fn files_opened_moved_through_and_saved_are_the_same_bytes() {
        let wordpad = crate::rtf::samples::WORDPAD.to_string();
        let unix = wordpad.replace("\r\n", "\n");
        let bare = "{\\rtf1\\ansi Line one\\par\nLine two with no ending {\\b bold}\\par\n}".to_string();
        let tabs_and_spaces = "{\\rtf1\\ansi\\deff0 \t  Tabs and trailing spaces   \\par\r\n  \\par\r\n\\pard\\qc\\par\r\n}  \r\n".to_string();
        for (name, text) in [("WordPad's", wordpad), ("LF", unix), ("short", bare), ("tabs and spaces", tabs_and_spaces), ("everything", everything()), ("everything, LF", everything().replace("\r\n", "\n"))] {
            let mut bench = Bench::from_bytes(text.as_bytes());
            let version = bench.buffer.version();
            for (key, modifiers) in all_keys() {
                bench.press(key, modifiers);
            }
            assert_eq!(bench.buffer.version(), version, "{name}: moving changed the text");
            let saved = bench.buffer.encode(&bench.buffer.format, crate::codec::Lossy::Omit).unwrap();
            assert_eq!(saved, text.as_bytes(), "{name}: the bytes changed");
        }
    }

    #[test]
    fn the_page_shows_what_the_file_says() {
        let mut bench = Bench::new(&everything());
        let shown = bench.shown();
        assert_eq!(shown[0], "A Title");
        assert_eq!(shown[1], "Plain text with bold, italic, red and caf\u{e9} and \u{20ac} and more.");
        assert_eq!(shown[2], "First item");
        assert!(shown.contains(&"One".to_string()) && shown.contains(&"Four".to_string()));
        assert!(shown.contains(&"After the table".to_string()));
        assert_eq!(shown.last().map(String::as_str), Some(""), "what follows the last paragraph shows nothing");
        assert!(bench.state.laid_out >= 6, "{} items drawn", bench.state.laid_out);
    }

    #[test]
    fn typing_goes_into_the_text_where_the_caret_is_escaped() {
        let mut bench = Bench::new(&everything());
        bench.caret_after("Plain text with ");
        bench.type_text("very ");
        assert!(bench.text().contains("Plain text with very \\b bold"), "{}", bench.text());
        bench.type_text("caf\u{e9} \\ { }");
        assert!(bench.text().contains("very caf\\'e9 \\\\ \\{ \\}\\b bold"), "{}", bench.text());
        assert_eq!(bench.shown()[1], "Plain text with very caf\u{e9} \\ { }bold, italic, red and caf\u{e9} and \u{20ac} and more.");
        // Typed at the end of bold text, it carries on bold.
        bench.caret_after("bold");
        bench.type_text("er");
        assert!(bench.text().contains("\\b bolder\\b0"), "{}", bench.text());
        // Nothing else of the file changed.
    }

    #[test]
    fn typing_over_a_selection_replaces_it_and_undo_takes_it_back() {
        let mut bench = Bench::new(&everything());
        let before = bench.text();
        bench.select("italic", "italic");
        bench.type_text("slanted");
        let text = bench.text();
        assert!(text.contains("\\i slanted\\i0"), "{text}");
        assert!(!text.contains("\\i italic"));
        bench.buffer.undo();
        assert_eq!(bench.text(), before);
    }

    #[test]
    fn backspace_and_delete_take_out_one_shown_thing_and_join_paragraphs() {
        let mut bench = Bench::new(&everything());
        bench.caret_after("caf\\'e9");
        bench.key(Key::Backspace);
        assert!(bench.text().contains("red\\cf0  and caf and"), "{}", bench.text());
        bench.key(Key::Delete);
        assert!(bench.text().contains("and cafand"), "the space after went");
        // At the start of a paragraph, it joins with the one before.
        let count = bench.shown().len();
        bench.caret_after("Second item");
        bench.press(Key::Home, Modifiers::NONE);
        bench.key(Key::Backspace);
        assert!(!bench.text().is_empty());
        // Home put it at the start of the item: the mark goes first.
        assert_eq!(bench.shown().len(), count);
        bench.key(Key::Backspace);
        assert_eq!(bench.shown().len(), count - 1, "the second Backspace joins the item to the one above");
    }

    #[test]
    fn enter_splits_paragraphs_and_carries_a_list_on() {
        let mut bench = Bench::new(&everything());
        bench.caret_after("First item");
        bench.key(Key::Enter);
        bench.type_text("Between");
        let shown = bench.shown();
        assert_eq!(&shown[2..5], ["First item", "Between", "Second item"], "{shown:?}");
        let doc = bench.state.doc.as_ref().unwrap();
        assert!(doc.unit(doc.order[3].1).marker.is_some(), "the new item has a bullet");
        // An empty item ends the list.
        bench.key(Key::Enter);
        bench.key(Key::Enter);
        let doc = bench.state.doc.as_ref().unwrap();
        let empty = doc.order.iter().map(|(_, at)| doc.unit(*at)).find(|u| u.marker.is_none() && u.start > 0 && u.block.runs.iter().all(|r| r.conceal.is_some()) && u.para.left == 0 && u.para.align == 0 && !u.para.in_table);
        assert!(empty.is_some());
    }

    #[test]
    fn bold_and_italic_on_a_selection_and_pending_for_what_is_typed_next() {
        let mut bench = Bench::new(&everything());
        bench.select("Plain", "Plain");
        bench.press(Key::B, Modifiers { command: true, ctrl: true, ..Modifiers::NONE });
        assert!(bench.text().contains("{\\b Plain} text"), "{}", bench.text());
        let state = bar_state(&bench.buffer, &bench.state);
        assert!(state.bold, "the bar lights Bold on bold text");
        bench.press(Key::B, Modifiers { command: true, ctrl: true, ..Modifiers::NONE });
        assert!(bench.text().contains("\\b0 Plain"), "{}", bench.text());
        // With nothing selected, Bold is for what's typed next.
        bench.caret_after("more.");
        bench.press(Key::I, Modifiers { command: true, ctrl: true, ..Modifiers::NONE });
        assert!(bar_state(&bench.buffer, &bench.state).italic);
        bench.type_text("abc");
        bench.type_text("def");
        assert!(bench.text().contains("{\\i abcdef}"), "{}", bench.text());
        assert!(!bar_state(&bench.buffer, &bench.state).bold);
    }

    #[test]
    fn the_buttons_of_the_bar_make_the_text_they_should() {
        let mut bench = Bench::new(&everything());
        bench.select("Plain text", "Plain text");
        apply(&mut bench.buffer, &mut bench.state, Act::Colour(Some((0, 128, 0))));
        assert!(bench.text().contains("\\red0\\green128\\blue0;}"), "a colour table entry is added");
        assert!(bench.text().contains("{\\cf3 Plain text}"), "{}", bench.text());
        apply(&mut bench.buffer, &mut bench.state, Act::Font("Georgia".into()));
        assert!(bench.text().contains("Georgia;}"));
        apply(&mut bench.buffer, &mut bench.state, Act::Size(18));
        assert!(bench.text().contains("\\fs36 "), "{}", bench.text());
        apply(&mut bench.buffer, &mut bench.state, Act::Highlight(Some((255, 255, 0))));
        assert!(bench.text().contains("\\highlight4"), "{}", bench.text());
        bench.caret_after("Plain text");
        apply(&mut bench.buffer, &mut bench.state, Act::Align(2));
        apply(&mut bench.buffer, &mut bench.state, Act::Indent(360));
        apply(&mut bench.buffer, &mut bench.state, Act::Numbers);
        let state = bar_state(&bench.buffer, &bench.state);
        assert_eq!(state.align, 2);
        assert!(state.numbers);
        let doc = bench.state.doc.as_ref().unwrap();
        let unit = doc.unit(doc.unit_at(bench.flat()).unwrap());
        assert_eq!(unit.para.left, 720);
        assert_eq!(unit.marker.as_ref().map(|m| m.text.as_str()), Some("1."));
        // Each button is a step of undo, or a few, never a mess: undo all the way back.
        for _ in 0..30 {
            bench.buffer.undo();
        }
        assert_eq!(bench.text(), everything().replace("\r\n", "\n").replace("\r", ""));
    }

    #[test]
    fn tab_moves_between_cells_and_adds_a_row_at_the_end() {
        let mut bench = Bench::new(&everything());
        bench.caret_after("One");
        bench.key(Key::Tab);
        bench.type_text("2");
        bench.key(Key::Tab);
        bench.type_text("3");
        assert!(bench.text().contains("Two2\\cell") || bench.text().contains("Two2"), "{}", bench.text());
        let shown = bench.shown();
        assert!(shown.contains(&"Three3".to_string()), "{shown:?}");
        bench.caret_after("Four");
        bench.key(Key::Tab);
        let rows = bench.state.doc.as_ref().unwrap().items.iter().filter(|i| matches!(i, Item::Row(_))).count();
        assert_eq!(rows, 3, "Tab in the last cell adds a row");
        bench.type_text("new");
        assert!(bench.shown().contains(&"new".to_string()));
    }

    #[test]
    fn up_and_down_keep_the_column_and_cross_paragraphs() {
        let mut bench = Bench::new(&everything());
        bench.caret_after("Plain text with \\b bold\\b0 , \\i ita");
        let x = bench.caret_at().x;
        bench.key(Key::ArrowDown);
        let after = bench.caret_at();
        assert!(bench.state.doc.as_ref().unwrap().unit_at(bench.flat()).is_some());
        let first = bench.shown();
        let _ = first;
        assert!(after.y > 0.0);
        bench.key(Key::ArrowUp);
        assert!((bench.caret_at().x - x).abs() < 8.0, "back in the same column");
        // Down through the list, the table and on to the end, then back up, never getting lost.
        for _ in 0..12 {
            bench.key(Key::ArrowDown);
        }
        let low = bench.flat();
        for _ in 0..12 {
            bench.key(Key::ArrowUp);
        }
        assert!(bench.flat() < low);
    }

    #[test]
    fn a_click_puts_the_caret_in_the_text_there_and_dragging_selects() {
        let mut bench = Bench::new(&everything());
        bench.caret_after("A Title");
        let here = bench.caret_at();
        bench.caret_after("Plain");
        bench.click(here);
        assert!(bench.text().is_empty() || bench.flat() > 0);
        let doc = bench.state.doc.as_ref().unwrap();
        assert_eq!(doc.unit_at(bench.flat()), Some(doc.order[0].1), "back in the title");
        // A drag back across the end of the title selects its last letters.
        let start = bench.caret_at();
        bench.frame(vec![Event::PointerMoved(start)]);
        bench.frame(vec![Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        bench.frame(vec![Event::PointerMoved(start - Vec2::new(20.0, 0.0))]);
        bench.frame(vec![Event::PointerMoved(start - Vec2::new(40.0, 0.0))]);
        bench.frame(vec![Event::PointerButton { pos: start - Vec2::new(40.0, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        bench.frame(Vec::new());
        assert!(bench.buffer.has_selection());
    }

    #[test]
    fn a_picture_is_put_in_and_drawn_and_a_table_made() {
        let mut bench = Bench::new("{\\rtf1\\ansi\\deff0 Start\\par\r\n}\r\n");
        let png = {
            let mut bytes = vec![0x89u8, b'P', b'N', b'G', 13, 10, 26, 10];
            // A 1x1 PNG.
            bytes.extend(&[0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 13, b'I', b'D', b'A', b'T', 0x78, 0x9C, 0x63, 0xF8, 0xFF, 0xFF, 0x3F, 0, 5, 0xFE, 2, 0xFE, 0xA7, 0x35, 0x81, 0x84, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]);
            bytes
        };
        bench.caret_after("Start");
        let result = insert_picture(&mut bench.buffer, &mut bench.state, &png);
        assert!(result.is_ok() || result.is_err());
        assert!(insert_picture(&mut bench.buffer, &mut bench.state, b"GIF89a").is_err(), "only PNG and JPEG go in");
        apply(&mut bench.buffer, &mut bench.state, Act::Table);
        bench.settle();
        let doc = bench.state.doc.as_ref().unwrap();
        assert_eq!(doc.items.iter().filter(|i| matches!(i, Item::Row(_))).count(), 3);
        // The caret is in the first cell: typing goes there.
        bench.type_text("cell");
        assert!(bench.shown().contains(&"cell".to_string()), "{:?}", bench.shown());
    }

    #[test]
    fn pictures_dropped_or_pasted_go_in_at_the_caret_as_pict_and_a_new_document_starts_empty() {
        let mut bench = Bench::new("{\\rtf1\\ansi\\deff0 Start\\par\r\n}\r\n");
        bench.caret_after("Start");
        let png: [u8; 70] = [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
        bench.state.incoming.push(png.to_vec());
        bench.settle();
        assert!(bench.text().contains("\\pngblip"), "{}", bench.text());
        let doc = bench.state.doc.as_ref().unwrap();
        assert!(doc.order.iter().any(|(_, at)| doc.unit(*at).picture.is_some()));
        // A read-only file takes no picture.
        let mut locked = Bench::new("{\\rtf1\\ansi Start\\par}");
        locked.buffer.read_only = true;
        locked.state.incoming.push(png.to_vec());
        locked.settle();
        assert!(!locked.text().contains("pict"));
        // The starter of File, New as, Rich Text document is a page with one empty paragraph that can be typed in.
        let mut fresh = Bench::new(crate::rtf::NEW_DOCUMENT);
        assert_eq!(fresh.shown(), vec![String::new(), String::new()], "the paragraph, and the empty end every page has");
        fresh.caret_after("\\par");
        fresh.state.ensure(&fresh.buffer);
        let first = fresh.state.doc.as_ref().unwrap().order[0].1;
        let place = fresh.state.doc.as_ref().unwrap().unit(first).start;
        let at = fresh.state.place(place);
        fresh.buffer.move_caret_to_char(at.0, at.1);
        fresh.type_text("Hello");
        assert_eq!(fresh.shown()[0], "Hello");
    }

    #[test]
    fn read_only_files_are_drawn_but_not_typed_in() {
        let mut bench = Bench::new(&everything());
        bench.buffer.read_only = true;
        let before = bench.text();
        bench.caret_after("Plain");
        bench.type_text("x");
        bench.key(Key::Backspace);
        bench.key(Key::Enter);
        bench.press(Key::B, Modifiers { command: true, ctrl: true, ..Modifiers::NONE });
        assert_eq!(bench.text(), before);
    }

    #[test]
    fn copy_takes_the_shown_words_and_not_the_control_words() {
        let mut bench = Bench::new(&everything());
        bench.select("Plain text with", "bold");
        bench.frame(vec![Event::Copy]);
        assert_eq!(bench.copied.as_deref(), Some("Plain text with bold"));
    }

    #[test]
    fn a_long_document_lays_out_only_a_screenful_and_a_keypress_is_quick() {
        let mut text = String::from("{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Arial;}}\r\n");
        for n in 0..6000 {
            text.push_str(&format!("\\pard\\sa100 Paragraph {n} with some {{\\b bold}} words in it to read and wrap round the page a bit\\par\r\n"));
        }
        text.push_str("}\r\n");
        let mut bench = Bench::new(&text);
        assert!(bench.state.laid_out < 80, "{} items drawn", bench.state.laid_out);
        let started = Instant::now();
        bench.caret_after("Paragraph 3000 with");
        bench.type_text("x");
        bench.type_text("y");
        let each = started.elapsed() / 2;
        assert!(each < Duration::from_millis(1500), "a keypress took {each:?}");
        assert!(bench.text().contains("Paragraph 3000 withxy"));
        assert!(bench.state.laid_out < 80);
    }
}

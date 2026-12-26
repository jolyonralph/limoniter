//! The visual Markdown editor in a window: the page `rich_view` draws from the blocks `visual_md` reads, the keys and
//! the mouse, and the bar above it. It works on a `TextBuffer` and nothing else, so it can be run without the window
//! round it (the tests do), and every change it makes is an edit of that buffer's text where the person is editing.

use crate::rich_view::{self, BlockKind, Format, Laid, Page, RichBlock, MARGIN};
use crate::text_buffer::TextBuffer;
use crate::theme;
use crate::views::{self, ClipState};
use crate::visual_md::{self, BarState, ListKind};
use crate::visual_md_grid as grid;
use crate::visual_md_table::{self as tables, Op, Step, Table};
use eframe::egui::{self, Event, Key, Pos2, Rect, RichText, Sense, Ui, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const CARET_BLINK_MS: u64 = 530;

/// What the view remembers between frames.
pub struct VisualState {
    /// The text version, and whether pictures can be found, that the page was made from.
    made_from: Option<(u64, bool)>,
    pub page: Option<Page>,
    line_block: Vec<usize>,
    /// The lines the page was made from, to see what an edit changed.
    lines: Option<Vec<std::sync::Arc<str>>>,
    /// How far across the page up and down try to stay, from the page's left edge.
    want_x: Option<f32>,
    last_activity: f64,
    /// Where the mouse was pressed, as a line and character, while it's being dragged.
    press: Option<(usize, usize)>,
    /// How long the last parse and the last laying out of what's on the screen took.
    pub parse_time: Duration,
    pub layout_time: Duration,
    pub viewport_height: f32,
    reveal_frames: u8,
    width: f32,
    /// The caret was sent to the end of a wrapped row with End, so it's drawn there.
    end_sticky: bool,
    /// A link whose address someone Ctrl+clicked, for the window.
    pub followed: Option<String>,
    /// How many blocks were laid out in the last frame, and the first of them.
    pub laid_out: usize,
    pub first_visible: usize,
    /// Where the page's top left was drawn, for working out where things are.
    pub origin: Pos2,
    /// The room the page was drawn in, which is where a picture dropped on the window is meant for.
    pub area: Rect,
    /// The file being edited, for naming the pictures saved beside it.
    pub path: Option<PathBuf>,
    /// Something for the window to tell the person (a picture that couldn't be saved).
    pub notice: Option<String>,
    /// Pictures from the internet that were asked for, by address.
    pub remote: HashMap<String, Remote>,
    /// The table and cell a right-click was on, for the menu that's open.
    menu: Option<(usize, Table, (usize, usize))>,
    /// The small field asking for a link's address, while it's open.
    pub link_prompt: Option<LinkPrompt>,
    /// A link to be made at once, from a selected address.
    link_ready: Option<String>,
}

/// The field that asks for a link's address: what it's for and what's been typed.
#[derive(Clone, Debug)]
pub struct LinkPrompt {
    pub address: String,
    pub focus: bool,
}

/// A picture from the internet, once the person has asked for it.
pub enum Remote {
    Fetching(std::sync::mpsc::Receiver<Result<crate::pictures::Picture, String>>),
    Ready(egui::TextureHandle),
    Failed(String),
}

impl Default for VisualState {
    fn default() -> Self {
        Self { made_from: None, page: None, line_block: Vec::new(), lines: None, want_x: None, last_activity: 0.0, press: None, parse_time: Duration::ZERO, layout_time: Duration::ZERO, viewport_height: 400.0, reveal_frames: 0, width: 600.0, end_sticky: false, followed: None, laid_out: 0, first_visible: 0, origin: Pos2::ZERO, area: Rect::NOTHING, path: None, notice: None, remote: HashMap::new(), menu: None, link_prompt: None, link_ready: None }
    }
}

impl VisualState {
    /// Reads the text again if it has changed since the page was made.
    pub fn ensure(&mut self, buffer: &TextBuffer, has_folder: bool) {
        let key = (buffer.version(), has_folder);
        if self.made_from == Some(key) && self.page.is_some() {
            return;
        }
        let started = Instant::now();
        let lines = buffer.all_lines();
        // After an edit in a long file only what's round the edit is read again.
        let again = match (self.page.as_mut(), self.lines.take()) {
            (Some(page), Some(old_lines)) if self.made_from.is_some_and(|(_, was)| was == has_folder) => {
                let old = visual_md::Parsed { blocks: std::mem::take(&mut page.blocks), line_block: std::mem::take(&mut self.line_block) };
                visual_md::reparse(old, &old_lines, &lines, has_folder)
            }
            _ => None,
        };
        let parsed = again.unwrap_or_else(|| visual_md::parse(&lines, has_folder));
        self.page = Some(Page::new(parsed.blocks, self.page.as_ref(), self.width));
        self.line_block = parsed.line_block;
        self.lines = Some(lines);
        self.made_from = Some(key);
        self.parse_time = started.elapsed();
    }

    fn block_of_line(&self, line: usize) -> usize {
        self.line_block.get(line).copied().unwrap_or(0)
    }

    /// The block the caret is in.
    pub fn caret_block(&self, buffer: &TextBuffer) -> Option<&RichBlock> {
        self.page.as_ref()?.blocks.get(self.block_of_line(buffer.caret_char_position().0))
    }

    /// A block laid out as it is drawn, with the selection's hand in what shows.
    fn laid(&self, ctx: &egui::Context, buffer: &TextBuffer, folder: Option<&Path>, number: usize) -> Option<Laid> {
        let page = self.page.as_ref()?;
        let block = page.blocks.get(number)?;
        let (low, high) = visual_md::selection_ends(buffer);
        let touched = visual_md::touched(buffer, block, low, high);
        let (mut laid, _) = lay_out(ctx, buffer, block, touched, folder, page.width(), &self.remote);
        laid.end_of_row = self.end_sticky && number == self.block_of_line(buffer.caret_line);
        Some(laid)
    }
}

/// A table the caret is in, read from the text, with its grid laid out.
struct Edited {
    table: Table,
    grid: grid::Grid,
}

/// The table a block is, if it's one to be edited as a grid.
fn table_of(buffer: &TextBuffer, block: &RichBlock) -> Option<Table> {
    if !matches!(block.kind, BlockKind::Table) {
        return None;
    }
    let lines: Vec<String> = (block.first_line..=block.last_line).map(|line| buffer.line(line).to_string()).collect();
    tables::read(block.first_line, &lines)
}

/// How far in from the page's left edge a block's own things start.
fn left_of(block: &RichBlock) -> f32 {
    block.indent as f32 * rich_view::INDENT + block.quote as f32 * rich_view::QUOTE
}

/// A block laid out as it is drawn. A table the caret is in is its grid, made from what's written in the file.
fn lay_out(ctx: &egui::Context, buffer: &TextBuffer, block: &RichBlock, touched: Option<(usize, usize)>, folder: Option<&Path>, width: f32, remote: &HashMap<String, Remote>) -> (Laid, Option<Edited>) {
    if touched.is_some()
        && let Some(table) = table_of(buffer, block)
    {
        let room = (width - left_of(block)).max(40.0);
        let grid = grid::layout(ctx, &table, room);
        let laid = rich_view::layout(ctx, block, None, width, grid.height + 1.0);
        return (laid, Some(Edited { table, grid }));
    }
    (rich_view::layout(ctx, block, touched, width, object_height(ctx, block, folder, width, remote)), None)
}

/// Whether a picture's address is on the internet.
fn is_remote(path: &str) -> bool {
    path.starts_with("http://") || path.starts_with("https://")
}

const REMOTE_BOX: f32 = 34.0;

/// How big a drawn figure is for the room there is: a diagram or a formula, and the scale it's drawn at.
fn figure_size(ctx: &egui::Context, what: &str, source: &str, room: f32) -> (f32, f32) {
    match what {
        "mermaid" => match &*crate::mermaid::cached(source) {
            Ok(scene) => {
                let scale = (room / scene.width.max(1.0)).min(1.0);
                (scene.width * scale, scene.height * scale + 8.0)
            }
            Err(_) => (room, 22.0),
        },
        _ => {
            let formula = display_formula(ctx, source, room);
            (formula.width, formula.height + 12.0)
        }
    }
}

/// A formula on a line of its own, made smaller if it would run past the room.
fn display_formula(ctx: &egui::Context, source: &str, room: f32) -> std::sync::Arc<crate::maths_view::Formula> {
    let size = rich_view::BODY * 1.3;
    let formula = crate::maths_view::cached(ctx, source, size, true);
    if formula.width > room && room > 20.0 { crate::maths_view::cached(ctx, source, (size * room / formula.width).max(6.0), true) } else { formula }
}

/// How tall a rule, picture, figure or table is, which the block itself can't say.
fn object_height(ctx: &egui::Context, block: &RichBlock, folder: Option<&Path>, width: f32, remote: &HashMap<String, Remote>) -> f32 {
    let room = (width - left_of(block)).max(40.0);
    match &block.kind {
        BlockKind::Rule => rich_view::spacing().rule_height,
        BlockKind::Picture { path, .. } if is_remote(path) => match remote.get(path) {
            Some(Remote::Ready(texture)) => {
                let size = texture.size_vec2();
                size.y * (room / size.x).min(1.0) + 4.0 * 2.0 + rich_view::ITEM_GAP * 3.0
            }
            _ => REMOTE_BOX + rich_view::ITEM_GAP,
        },
        BlockKind::Picture { path, .. } => match folder.and_then(|folder| crate::preview::local_picture(ctx, &folder.join(path))) {
            Some(texture) => {
                let size = texture.size_vec2();
                size.y * (room / size.x).min(1.0) + 4.0 * 2.0 + rich_view::ITEM_GAP * 3.0
            }
            None => 17.0 + rich_view::ITEM_GAP,
        },
        BlockKind::Table => crate::preview::table_height(ctx, &block.rows, room),
        BlockKind::Figure { what, source } => figure_size(ctx, what, source, room).1,
        _ => 0.0,
    }
}

/// Draws a rule, picture, figure or table where its block says it goes. A picture from the internet that hasn't been
/// asked for is a box with its address and a button; the address is left in `asked` when the button is pressed.
fn paint_object(ui: &mut Ui, block: &RichBlock, laid: &Laid, at: Pos2, folder: Option<&Path>, remote: &HashMap<String, Remote>, asked: &mut Option<String>) {
    if laid.object_height <= 0.0 {
        return;
    }
    let left = left_of(block);
    let top = at.y + laid.object_top;
    let room = (laid.width - left).max(40.0);
    match &block.kind {
        BlockKind::Rule => {
            let y = top + rich_view::spacing().rule_y;
            ui.painter().hline(at.x + left..=at.x + laid.width, y, egui::Stroke::new(1.0, theme::border()));
        }
        BlockKind::Picture { path, alt } if is_remote(path) => match remote.get(path) {
            Some(Remote::Ready(texture)) => {
                let size = texture.size_vec2();
                let scale = (room / size.x).min(1.0);
                let rect = Rect::from_min_size(Pos2::new(at.x + left, top + 4.0 + rich_view::ITEM_GAP), size * scale);
                ui.painter().image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
            }
            other => {
                let rect = Rect::from_min_size(Pos2::new(at.x + left, top), Vec2::new(room, REMOTE_BOX));
                ui.painter().rect_filled(rect, 3.0, theme::ruler_back());
                let words = if alt.is_empty() { path.clone() } else { crate::i18n::tf!("{alt}: {path}") };
                let say = match other {
                    Some(Remote::Fetching(_)) => crate::i18n::tr("Fetching the picture...").to_string(),
                    Some(Remote::Failed(why)) => why.clone(),
                    _ => words,
                };
                let button_width = 70.0;
                let text_rect = Rect::from_min_size(rect.min + Vec2::new(8.0, 0.0), Vec2::new((room - button_width - 24.0).max(20.0), REMOTE_BOX));
                ui.painter().with_clip_rect(text_rect).text(Pos2::new(text_rect.min.x, rect.center().y), egui::Align2::LEFT_CENTER, say, egui::FontId::proportional(12.5), theme::text_faint());
                if !matches!(other, Some(Remote::Fetching(_))) {
                    let button = Rect::from_center_size(Pos2::new(rect.max.x - button_width / 2.0 - 8.0, rect.center().y), Vec2::new(button_width, 22.0));
                    if ui.put(button, egui::Button::new(crate::i18n::tr("Show"))).on_hover_text(crate::i18n::tr("Fetch this picture from the internet, now")).clicked() {
                        *asked = Some(path.clone());
                    }
                }
            }
        },
        BlockKind::Picture { path, alt } => match folder.and_then(|folder| crate::preview::local_picture(ui.ctx(), &folder.join(path))) {
            Some(texture) => {
                let size = texture.size_vec2();
                let scale = (room / size.x).min(1.0);
                let rect = Rect::from_min_size(Pos2::new(at.x + left, top + 4.0 + rich_view::ITEM_GAP), size * scale);
                ui.painter().image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                let text = crate::i18n::tf!("[image: {alt}]");
                ui.painter().text(Pos2::new(at.x + left, top), egui::Align2::LEFT_TOP, text, egui::FontId::proportional(rich_view::BODY), theme::text_faint());
            }
        },
        BlockKind::Table => {
            let rect = Rect::from_min_size(Pos2::new(at.x + left, top), Vec2::new(room, laid.object_height));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            crate::preview::draw_table(&mut child, &block.rows);
        }
        BlockKind::Figure { what, source } => {
            let (width, _) = figure_size(ui.ctx(), what, source, room);
            let across = at.x + left + ((room - width) / 2.0).max(0.0);
            match what.as_str() {
                "mermaid" => match &*crate::mermaid::cached(source) {
                    Ok(scene) => {
                        let scale = (room / scene.width.max(1.0)).min(1.0);
                        crate::diagram::paint(ui.painter(), scene, Pos2::new(across, top + 4.0), scale);
                    }
                    Err(why) => {
                        ui.painter().text(Pos2::new(at.x + left, top + 2.0), egui::Align2::LEFT_TOP, why, egui::FontId::proportional(12.5), theme::text_faint());
                    }
                },
                _ => {
                    let formula = display_formula(ui.ctx(), source, room);
                    crate::maths_view::paint(ui.painter(), &formula, Pos2::new(across, top + 6.0), theme::text());
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The bar

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Format(Format),
    Link,
    Picture,
    Heading(u8),
    List(ListKind),
    Quote,
    CodeBlock,
    Table,
    Rule,
}

/// The bar of buttons above the page. Gives what was chosen, if anything.
fn bar(ui: &mut Ui, state: &BarState, editable: bool) -> Option<Act> {
    let chosen = std::cell::Cell::new(None);
    egui::Frame::new().fill(theme::editor_back()).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal_wrapped(|ui| {
                let button = |ui: &mut Ui, label: RichText, on: bool, hover: &str, act: Act| {
                    if ui.add(egui::Button::new(label).selected(on)).on_hover_text(hover).clicked() {
                        chosen.set(Some(act));
                    }
                };
                button(ui, RichText::new(crate::i18n::tr("B")).strong(), state.bold, crate::i18n::tr("Bold (Ctrl+B)"), Act::Format(Format::Bold));
                button(ui, RichText::new(crate::i18n::tr("I")).italics(), state.italic, crate::i18n::tr("Italic (Ctrl+I)"), Act::Format(Format::Italic));
                button(ui, RichText::new(crate::i18n::tr("S")).strikethrough(), state.strike, crate::i18n::tr("Strikethrough"), Act::Format(Format::Strike));
                button(ui, RichText::new(crate::i18n::tr("Code")).monospace(), state.code, crate::i18n::tr("Code in the line of text"), Act::Format(Format::Code));
                button(ui, RichText::new(crate::i18n::tr("Link")), state.link, crate::i18n::tr("A link: the selected words, and an address to type (Ctrl+K)"), Act::Link);
                ui.separator();
                let title = if state.heading == 0 { crate::i18n::tr("Normal").to_string() } else { crate::i18n::tf!("Heading {n}", n = state.heading) };
                crate::fit::menu_button(ui, RichText::new(title), |ui| {
                    if ui.selectable_label(state.heading == 0, crate::i18n::tr("Normal")).clicked() {
                        chosen.set(Some(Act::Heading(0)));
                        ui.close();
                    }
                    for level in 1..=6u8 {
                        if ui.selectable_label(state.heading == level, crate::i18n::tf!("Heading {level}")).clicked() {
                            chosen.set(Some(Act::Heading(level)));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                button(ui, RichText::new(crate::i18n::tr("List")), state.list == Some(ListKind::Bullet), crate::i18n::tr("A bulleted list"), Act::List(ListKind::Bullet));
                button(ui, RichText::new(crate::i18n::tr("1. List")), state.list == Some(ListKind::Numbered), crate::i18n::tr("A numbered list"), Act::List(ListKind::Numbered));
                button(ui, RichText::new(crate::i18n::tr("Tasks")), state.list == Some(ListKind::Task), crate::i18n::tr("A list of tasks with boxes to tick"), Act::List(ListKind::Task));
                button(ui, RichText::new(crate::i18n::tr("Quote")), state.quote, crate::i18n::tr("A quotation"), Act::Quote);
                button(ui, RichText::new(crate::i18n::tr("Code block")).monospace(), state.code_block, crate::i18n::tr("A box of code"), Act::CodeBlock);
                ui.separator();
                button(ui, RichText::new(crate::i18n::tr("Table")), false, crate::i18n::tr("Put in a table of three columns"), Act::Table);
                button(ui, RichText::new(crate::i18n::tr("Picture")), false, crate::i18n::tr("A picture: its words, and the file to type after them"), Act::Picture);
                button(ui, RichText::new(crate::i18n::tr("Rule")), false, crate::i18n::tr("A line across the page"), Act::Rule);
            });
        });
    });
    chosen.get()
}

/// Link, from the bar or Ctrl+K: an address that's selected becomes a link as it is, and anything else asks for the
/// address in a small field first.
fn start_link(buffer: &TextBuffer, state: &mut VisualState) {
    if buffer.read_only {
        return;
    }
    if visual_md::is_address(&buffer.selection_for_preview()) {
        // Nothing to ask: the address is there.
        state.link_prompt = None;
        state.link_ready = Some(String::new());
    } else {
        state.link_prompt = Some(LinkPrompt { address: String::new(), focus: true });
    }
}

/// Puts the link in, once the address is known (the field's answer), or as it is for a selected address.
fn finish_link(buffer: &mut TextBuffer, state: &mut VisualState, address: Option<String>) {
    state.link_prompt = None;
    let Some(address) = address else { return };
    let Some(block) = state.caret_block(buffer).cloned() else { return };
    if address.is_empty() && visual_md::is_address(&buffer.selection_for_preview()) {
        visual_md::make_autolink(buffer, &block);
    } else {
        visual_md::make_link_to(buffer, &block, false, address.trim());
    }
    buffer.reveal = true;
}

/// A picture on the clipboard, as a PNG.
#[cfg(not(test))]
fn clipboard_picture() -> Option<Vec<u8>> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    crate::picture_resize::png_bytes(image.width, image.height, &image.bytes).ok()
}

/// (Tests never touch the system's clipboard.)
#[cfg(test)]
fn clipboard_picture() -> Option<Vec<u8>> {
    None
}

/// Ctrl+V with a picture and no text on the clipboard: the picture is saved beside the file and linked at the caret.
fn paste_picture(buffer: &mut TextBuffer, state: &mut VisualState) {
    if buffer.read_only {
        return;
    }
    if let Some(bytes) = clipboard_picture()
        && let Err(why) = crate::visual_md_pictures::insert(buffer, state.path.as_deref(), &[crate::visual_md_pictures::Picture::Pasted(bytes)])
    {
        state.notice = Some(why);
    }
}

/// The small field that asks for a link's address. Gives Some(Some(address)) when it's answered, Some(None) when it's
/// given up, and None while it's open.
fn link_field(ui: &mut Ui, prompt: &mut LinkPrompt) -> Option<Option<String>> {
    let mut answer = None;
    egui::Frame::new().fill(theme::editor_back()).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Address of the link:"));
            let field = ui.add(egui::TextEdit::singleline(&mut prompt.address).hint_text(crate::i18n::tr("https://")).desired_width(320.0));
            if std::mem::take(&mut prompt.focus) {
                field.request_focus();
            }
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.button(crate::i18n::tr("OK")).clicked() || entered {
                answer = Some(Some(prompt.address.clone()));
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                answer = Some(None);
            }
        });
    });
    answer
}

/// Does what the bar or a key asked for, to the text.
pub fn apply(buffer: &mut TextBuffer, state: &VisualState, act: Act) {
    if buffer.read_only {
        return;
    }
    let block = state.caret_block(buffer).cloned();
    match act {
        Act::Format(format) => {
            if let Some(block) = &block {
                visual_md::toggle_format(buffer, block, format);
            }
        }
        Act::Link | Act::Picture => {
            if let Some(block) = &block {
                visual_md::make_link(buffer, block, act == Act::Picture);
            }
        }
        Act::Heading(level) => visual_md::set_heading(buffer, level),
        Act::List(kind) => visual_md::toggle_list(buffer, kind),
        Act::Quote => visual_md::toggle_quote(buffer),
        Act::CodeBlock => visual_md::toggle_code_block(buffer, block.as_ref()),
        Act::Table => visual_md::insert_table(buffer),
        Act::Rule => visual_md::insert_rule(buffer),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Keys

fn put_caret(buffer: &mut TextBuffer, place: (usize, usize), extend: bool) {
    if extend {
        let anchor = buffer.anchor_char_position();
        buffer.select_chars(anchor, place);
    } else {
        buffer.move_caret_to_char(place.0, place.1);
    }
}

/// One row up or down, keeping to the same distance across. None at the top or bottom of the page.
fn step_row(ctx: &egui::Context, buffer: &TextBuffer, state: &mut VisualState, folder: Option<&Path>, down: bool) -> Option<(usize, usize)> {
    let (line, col) = buffer.caret_char_position();
    let number = state.block_of_line(line);
    let block = state.page.as_ref()?.blocks.get(number)?;
    let rel = visual_md::rel_of(buffer, block, line, col);
    let laid = state.laid(ctx, buffer, folder, number)?;
    let x = *state.want_x.get_or_insert_with(|| laid.caret_rect(rel).min.x);
    if let Some(new) = laid.source_on_row(rel, x, down) {
        return Some(visual_md::place_of(buffer, block, block.snap_out(new)));
    }
    // On to the next block, where it's untouched by the caret and so as it's drawn.
    let next = if down { number + 1 } else { number.checked_sub(1)? };
    let target = state.page.as_ref()?.blocks.get(next)?;
    let untouched = rich_view::layout(ctx, target, None, state.page.as_ref()?.width(), object_height(ctx, target, folder, state.page.as_ref()?.width(), &state.remote));
    let rel = if untouched.display_len == 0 { 0 } else { target.snap_out(untouched.source_on_edge_row(x, !down)) };
    Some(visual_md::place_of(buffer, target, rel))
}

fn vertical(ctx: &egui::Context, buffer: &mut TextBuffer, state: &mut VisualState, folder: Option<&Path>, down: bool, rows: usize, extend: bool) {
    let mut place = None;
    for _ in 0..rows {
        match step_row(ctx, buffer, state, folder, down) {
            Some(next) => {
                place = Some(next);
                // The next step starts from here.
                if rows > 1 {
                    put_caret(buffer, next, extend);
                }
            }
            None => {
                // Up from the first row, or down from the last, goes to the end of the page.
                if down { buffer.move_document_end(extend) } else { buffer.move_document_start(extend) }
                return;
            }
        }
    }
    if let Some(place) = place {
        let want = state.want_x;
        put_caret(buffer, place, extend);
        state.want_x = want;
    }
}

/// Left or right, stepping over markup whole rather than stopping inside it.
fn horizontal(buffer: &mut TextBuffer, state: &VisualState, forward: bool, word: bool, extend: bool) {
    buffer.move_horizontal(forward, word, extend);
    let (line, col) = buffer.caret_char_position();
    if let Some(block) = state.page.as_ref().and_then(|page| page.blocks.get(state.block_of_line(line))) {
        let rel = visual_md::rel_of(buffer, block, line, col);
        let stepped = block.step_over(rel, forward);
        if stepped != rel {
            put_caret(buffer, visual_md::place_of(buffer, block, stepped), extend);
        }
    }
}

/// The table the caret is in, if it's one to be edited as a grid, with the row and cell the caret is in.
fn caret_table(state: &VisualState, buffer: &TextBuffer) -> Option<(Table, (usize, usize))> {
    let table = table_of(buffer, state.caret_block(buffer)?)?;
    let (line, col) = buffer.caret_char_position();
    let at = table.locate(line, col)?;
    Some((table, at))
}

/// Whether the selection (or the caret) is all in one cell, so that an edit can't reach a pipe.
fn within_cell(buffer: &TextBuffer, table: &Table, at: (usize, usize)) -> bool {
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    anchor.0 == caret.0 && table.locate(anchor.0, anchor.1) == Some(at) && table.locate(caret.0, caret.1) == Some(at) && caret.0 != table.first_line + 1
}

/// Puts the caret in the cell's text if it's in the room round it, or on the line of dashes.
fn snap_to_cell(buffer: &mut TextBuffer, table: &Table) {
    let (line, col) = buffer.caret_char_position();
    if let Some(at) = table.locate(line, col) {
        let row = if line == table.first_line + 1 { 0 } else { at.0 };
        if let Some(cell) = table.cell(row, at.1) {
            let target = (table.first_line + row, col.clamp(cell.content.0, cell.content.1.max(cell.content.0)));
            if target != (line, col) {
                buffer.move_caret_to_char(target.0, target.1);
            }
        }
    }
}

/// A key in a table's grid. Gives false if the key isn't one that works on cells here.
fn grid_key(buffer: &mut TextBuffer, table: &Table, at: (usize, usize), key: Key, modifiers: egui::Modifiers) -> bool {
    let edit = !buffer.read_only;
    let Some(cell) = table.cell(at.0, at.1) else { return false };
    let (line, col) = buffer.caret_char_position();
    let plain = !modifiers.shift && !modifiers.command && !modifiers.alt;
    match key {
        Key::Tab if edit => tables::go(buffer, table, at, if modifiers.shift { Step::Previous } else { Step::Next }),
        Key::Enter if edit => tables::go(buffer, table, at, Step::Down),
        Key::Backspace if edit => {
            if within_cell(buffer, table, at) && (buffer.has_selection() || col > cell.content.0) {
                buffer.backspace();
            }
        }
        Key::Delete if edit && !modifiers.shift => {
            if within_cell(buffer, table, at) && (buffer.has_selection() || col < cell.content.1) {
                buffer.delete_forward();
            }
        }
        Key::ArrowLeft | Key::ArrowRight if !modifiers.shift && !modifiers.alt => {
            let forward = key == Key::ArrowRight;
            if buffer.has_selection() {
                buffer.move_horizontal(forward, modifiers.command, false);
                snap_to_cell(buffer, table);
            } else if modifiers.command {
                // A word at a time, within the cell; at its edge, on to the next cell.
                buffer.move_horizontal(forward, true, false);
                let (now_line, now_col) = buffer.caret_char_position();
                if now_line != line || now_col < cell.content.0 || now_col > cell.content.1 {
                    buffer.move_caret_to_char(line, col);
                    if (forward && col < cell.content.1) || (!forward && col > cell.content.0) {
                        buffer.move_caret_to_char(line, if forward { cell.content.1 } else { cell.content.0 });
                    } else {
                        tables::go(buffer, table, at, if forward { Step::Forward } else { Step::Backward });
                    }
                }
            } else if forward && col < cell.content.1 {
                buffer.move_caret_to_char(line, col + 1);
            } else if !forward && col > cell.content.0 {
                buffer.move_caret_to_char(line, col - 1);
            } else {
                tables::go(buffer, table, at, if forward { Step::Forward } else { Step::Backward });
            }
        }
        Key::Home | Key::End if !modifiers.command && !modifiers.alt => {
            let to = if key == Key::Home { cell.content.0 } else { cell.content.1 };
            put_caret(buffer, (table.first_line + at.0, to), modifiers.shift);
        }
        Key::ArrowUp | Key::ArrowDown if plain => {
            let down = key == Key::ArrowDown;
            let visible = table.visible_of_row(at.0);
            let target = if down { (visible + 1 < table.visible_rows()).then_some(visible + 1) } else { visible.checked_sub(1) };
            let Some(target) = target else { return false };
            let row = table.row_of_visible(target);
            let Some(next) = table.cell(row, at.1.min(table.columns - 1)) else { return false };
            let inside = col.saturating_sub(cell.content.0).min(next.content.1 - next.content.0);
            buffer.move_caret_to_char(table.first_line + row, next.content.0 + inside);
        }
        _ => return false,
    }
    true
}

fn keys(ui: &Ui, buffer: &mut TextBuffer, state: &mut VisualState, clip: &mut ClipState, folder: Option<&Path>) {
    let ctx = ui.ctx().clone();
    let events = ui.input(|i| i.events.clone());
    let now = ui.input(|i| i.modifiers);
    let rows = ((state.viewport_height / 22.0) as usize).max(2) - 1;
    // A paste with a picture on the clipboard and no text has no event of its own, only the keys.
    let pasted_text = events.iter().any(|event| matches!(event, Event::Paste(_)));
    for event in events {
        state.ensure(buffer, folder.is_some());
        // Any key but Home and End puts the caret back to where a row wraps being the start of the next.
        if !matches!(event, Event::Key { key: Key::Home | Key::End, .. }) {
            state.end_sticky = false;
        }
        let in_code = state.caret_block(buffer).is_some_and(|block| matches!(block.kind, BlockKind::Code(_) | BlockKind::Table | BlockKind::Raw | BlockKind::Front | BlockKind::Figure { .. }));
        // In a table that is a grid, the caret stays in the text of a cell, and what's typed stays in it.
        let in_grid = caret_table(state, buffer);
        if let Some((table, at)) = &in_grid
            && matches!(event, Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Ime(_) | Event::Key { .. })
        {
            let (line, _) = buffer.caret_char_position();
            if line == table.first_line + 1 && !buffer.has_selection() {
                let (line, col) = table.cell_end(0, at.1);
                buffer.move_caret_to_char(line, col);
            }
        }
        match event {
            Event::Text(text) if views::is_typed(&text, now) => {
                if !buffer.read_only {
                    match &in_grid {
                        Some((table, at)) => {
                            if within_cell(buffer, table, *at) {
                                buffer.type_text(&tables::for_cell(&text));
                            }
                        }
                        None => buffer.type_text(&text),
                    }
                }
                state.want_x = None;
            }
            Event::Ime(egui::ImeEvent::Commit(text)) => {
                if !buffer.read_only && in_grid.as_ref().is_none_or(|(table, at)| within_cell(buffer, table, *at)) {
                    buffer.type_text(&if in_grid.is_some() { tables::for_cell(&text) } else { text });
                }
                state.want_x = None;
            }
            Event::Copy => views::copy_text(&ctx, buffer, clip),
            Event::Cut => {
                if in_grid.as_ref().is_none_or(|(table, at)| within_cell(buffer, table, *at)) {
                    views::cut_text(&ctx, buffer, clip);
                }
                state.want_x = None;
            }
            Event::Paste(text) => {
                if !buffer.read_only && in_grid.as_ref().is_none_or(|(table, at)| within_cell(buffer, table, *at)) {
                    let pasted = crate::clipboards::pasted(&text);
                    views::paste_into(&ctx, buffer, clip, &if in_grid.is_some() { tables::for_cell(&pasted) } else { pasted });
                }
                state.want_x = None;
            }
            Event::Key { key, pressed: true, modifiers, .. } => {
                let (key, modifiers) = views::mac_keys(key, modifiers);
                let edit = !buffer.read_only;
                if let Some((table, at)) = &in_grid
                    && grid_key(buffer, table, *at, key, modifiers)
                {
                    state.want_x = None;
                    state.last_activity = ui.input(|i| i.time);
                    buffer.reveal = true;
                    continue;
                }
                match key {
                    Key::ArrowLeft | Key::ArrowRight => {
                        state.want_x = None;
                        horizontal(buffer, state, key == Key::ArrowRight, modifiers.ctrl, modifiers.shift);
                    }
                    Key::ArrowUp | Key::ArrowDown if !modifiers.alt => vertical(&ctx, buffer, state, folder, key == Key::ArrowDown, 1, modifiers.shift),
                    Key::PageUp | Key::PageDown => vertical(&ctx, buffer, state, folder, key == Key::PageDown, rows, modifiers.shift),
                    Key::Home | Key::End if modifiers.ctrl => {
                        state.want_x = None;
                        state.end_sticky = false;
                        if key == Key::Home { buffer.move_document_start(modifiers.shift) } else { buffer.move_document_end(modifiers.shift) }
                    }
                    Key::Home | Key::End => {
                        state.want_x = None;
                        let (line, col) = buffer.caret_char_position();
                        let number = state.block_of_line(line);
                        if let (Some(block), Some(laid)) = (state.page.as_ref().and_then(|page| page.blocks.get(number)), state.laid(&ctx, buffer, folder, number)) {
                            let rel = visual_md::rel_of(buffer, block, line, col);
                            let edge = block.snap_out(laid.row_edge(rel, key == Key::End));
                            put_caret(buffer, visual_md::place_of(buffer, block, edge), modifiers.shift);
                            state.end_sticky = key == Key::End;
                        }
                    }
                    Key::Backspace if edit => {
                        state.want_x = None;
                        if in_code || !visual_md::backspace_mark(buffer) {
                            buffer.backspace();
                        }
                    }
                    Key::Delete if edit && !modifiers.shift => {
                        state.want_x = None;
                        buffer.delete_forward();
                    }
                    Key::Enter if edit => {
                        state.want_x = None;
                        if modifiers.shift && !in_code {
                            visual_md::soft_enter(buffer);
                        } else {
                            visual_md::enter(buffer, in_code);
                        }
                    }
                    Key::Tab if edit => {
                        state.want_x = None;
                        if in_code || !visual_md::tab_in_list(buffer, modifiers.shift) {
                            buffer.tab_key(modifiers.shift);
                        }
                    }
                    Key::Insert if !modifiers.shift && !modifiers.ctrl => buffer.overwrite = !buffer.overwrite,
                    Key::B if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Format(Format::Bold)),
                    Key::I if modifiers.command && !modifiers.alt && !modifiers.shift => apply(buffer, state, Act::Format(Format::Italic)),
                    Key::K if modifiers.command && !modifiers.alt && !modifiers.shift => start_link(buffer, state),
                    Key::V if modifiers.command && !modifiers.alt && !modifiers.shift && !pasted_text => paste_picture(buffer, state),
                    _ => continue,
                }
            }
            _ => continue,
        }
        state.last_activity = ui.input(|i| i.time);
        buffer.reveal = true;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The page

/// What's under a point on the page.
struct Hit {
    place: (usize, usize),
    block: usize,
    run: Option<usize>,
    /// Whether the run, if it is one, is shown as its source because the caret is against it.
    revealed: bool,
}

/// Which place in the text a point on the page is at, from what was drawn this frame.
#[allow(clippy::too_many_arguments)]
fn hit_at(ctx: &egui::Context, buffer: &TextBuffer, page: &Page, visible: &[(usize, f32, Laid)], edited: &HashMap<usize, Edited>, origin: Pos2, pos: Pos2, ends: ((usize, usize), (usize, usize))) -> Option<Hit> {
    let (number, y, laid) = visible.iter().find(|(_, y, laid)| pos.y >= origin.y + y && pos.y < origin.y + y + laid.height.max(1.0)).or_else(|| visible.last())?;
    let block = &page.blocks[*number];
    let local = Pos2::new(pos.x - origin.x, (pos.y - origin.y - y).clamp(0.0, laid.height.max(1.0)));
    if !laid.shows_source {
        // A rule, picture, figure or grid isn't text: the caret goes to its first line, or the cell of the table.
        let line = match &block.kind {
            BlockKind::Table => {
                let inside = Pos2::new((local.x - left_of(block)).max(0.0), (local.y - laid.object_top).max(0.0));
                if let Some(edit) = edited.get(number) {
                    let (row, column, at) = edit.grid.hit(inside);
                    let table_row = edit.table.row_of_visible(row);
                    let cell = edit.table.cell(table_row, column);
                    let col = cell.map_or(0, |cell| cell.content.0 + at.min(cell.text.chars().count()));
                    return Some(Hit { place: (edit.table.first_line + table_row, col), block: *number, run: None, revealed: false });
                }
                match table_of(buffer, block) {
                    Some(table) => {
                        let room = (laid.width - left_of(block)).max(40.0);
                        let (row, column) = grid::preview_hit(ctx, &block.rows, room, inside);
                        let table_row = table.row_of_visible(row.min(table.visible_rows() - 1));
                        let (line, col) = table.cell_end(table_row, column);
                        return Some(Hit { place: (line, col), block: *number, run: None, revealed: false });
                    }
                    None => block.first_line,
                }
            }
            _ => block.first_line,
        };
        return Some(Hit { place: (line, 0), block: *number, run: None, revealed: false });
    }
    let rel = block.snap_out(laid.source_near(local));
    let place = visual_md::place_of(buffer, block, rel);
    let run = laid.run_near(local);
    let touched = visual_md::touched(buffer, block, ends.0, ends.1);
    let revealed = run.and_then(|run| block.runs.get(run)).and_then(|run| run.conceal.as_ref()).is_some_and(|conceal| touched.is_some_and(|(from, to)| from <= conceal.zone.1 && to >= conceal.zone.0));
    Some(Hit { place, block: *number, run, revealed })
}

/// The heading a link to `#name` goes to, as GitHub names them, if there is one: its line.
pub fn heading_line(page: &Page, name: &str) -> Option<usize> {
    let mut used: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for block in &page.blocks {
        let BlockKind::Text { heading } = block.kind else { continue };
        if heading == 0 {
            continue;
        }
        let text: String = block.runs.iter().filter(|run| !run.mark).map(|run| run.replace.as_deref().unwrap_or(&run.text)).collect();
        let base = crate::markdown_tools::anchor(text.trim());
        let count = used.entry(base.clone()).or_insert(0);
        let found = if *count == 0 { base } else { format!("{base}-{count}") };
        *count += 1;
        if found == name {
            return Some(block.first_line);
        }
    }
    None
}

/// Follows a link that was Ctrl+clicked: a heading here, another file beside this one, or a web page.
fn follow(ctx: &egui::Context, buffer: &mut TextBuffer, state: &mut VisualState, address: &str) {
    if let Some(anchor) = address.strip_prefix('#') {
        if let Some(line) = state.page.as_ref().and_then(|page| heading_line(page, &anchor.to_lowercase())) {
            buffer.move_caret_to_char(line, 0);
        }
    } else if let Some(path) = address.strip_prefix(crate::preview::LOCAL) {
        state.followed = Some(path.to_string());
    } else {
        ctx.open_url(egui::OpenUrl::new_tab(address));
    }
}

/// Draws the page and takes the mouse. Returns nothing; a followed link is left in `state.followed`.
fn page(ui: &mut Ui, buffer: &mut TextBuffer, state: &mut VisualState, folder: Option<&Path>, focused: bool, clicks_on: bool) {
    let ctx = ui.ctx().clone();
    let ends = visual_md::selection_ends(buffer);
    let selecting = buffer.has_selection();
    let caret = buffer.caret_char_position();
    let time = ui.input(|i| i.time);
    let blink = (((time - state.last_activity).max(0.0) * 1000.0) as u64 / CARET_BLINK_MS).is_multiple_of(2);
    if focused {
        ctx.request_repaint_after(Duration::from_millis(CARET_BLINK_MS));
    }
    let reveal = std::mem::take(&mut buffer.reveal);
    if reveal {
        // For as long as it takes to get there: the heights of blocks never drawn are only guessed at, and settle as the
        // page passes over them.
        state.reveal_frames = 240;
    }
    let caret_number = state.block_of_line(caret.0);
    let selection_colour = theme::selection();
    let caret_colour = theme::caret();
    state.viewport_height = ui.available_height();
    state.width = (ui.available_width() - 2.0 * MARGIN).max(100.0);
    let width = state.width;
    let end_sticky = state.end_sticky;
    let ctrl = ui.input(|i| i.modifiers.command);
    let shift = ui.input(|i| i.modifiers.shift);
    let spelling = crate::spelling::is_on();
    let VisualState { page, press, want_x, end_sticky: end_sticky_now, laid_out, layout_time, reveal_frames, last_activity, first_visible, origin: page_origin, area, remote, menu, .. } = state;
    let Some(page) = page.as_mut() else { return };
    page.set_width(width);
    let mut followed = None;
    let mut toggle = None;
    let mut collapse_to = None;
    let mut extend_to = None;
    let mut drag_to = None;
    let mut word = false;
    let mut paragraph = false;
    let mut table_op: Option<(usize, Op, (usize, usize))> = None;
    let mut asked: Option<String> = None;
    *area = ui.available_rect_before_wrap();
    // Pictures from the internet that were asked for, which have come by now or not.
    let mut arrived: Vec<(String, Remote)> = Vec::new();
    for (address, state) in remote.iter() {
        if let Remote::Fetching(receiver) = state {
            match receiver.try_recv() {
                Ok(Ok(picture)) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba);
                    arrived.push((address.clone(), Remote::Ready(ctx.load_texture(format!("visual-md-remote-{address}"), image, egui::TextureOptions::LINEAR))));
                }
                Ok(Err(why)) => arrived.push((address.clone(), Remote::Failed(why))),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => arrived.push((address.clone(), Remote::Failed(crate::i18n::tr("The picture couldn't be fetched.").to_string()))),
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        }
    }
    for (address, now) in arrived {
        remote.insert(address, now);
    }
    egui::ScrollArea::vertical().id_salt("visual-md-scroll").auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
        let tops = page.tops();
        let total = tops.last().copied().unwrap_or(0.0);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), total + 40.0), Sense::click_and_drag());
        let origin = Pos2::new(rect.min.x + MARGIN, rect.min.y);
        *page_origin = origin;
        let clip = ui.clip_rect();
        let painter = ui.painter_at(rect.intersect(clip));
        let started = Instant::now();
        let mut visible: Vec<(usize, f32, Laid)> = Vec::new();
        let mut edited: HashMap<usize, Edited> = HashMap::new();
        let mut y = tops.get(rich_view::block_at(&tops, viewport.min.y)).copied().unwrap_or(0.0);
        let mut moved = false;
        let mut updates: Vec<(usize, f32, bool)> = Vec::new();
        for number in rich_view::block_at(&tops, viewport.min.y)..page.blocks.len() {
            if y > viewport.max.y {
                break;
            }
            let block = &page.blocks[number];
            let touched = visual_md::touched(buffer, block, ends.0, ends.1);
            let (mut laid, edit) = lay_out(&ctx, buffer, block, touched, folder, width, remote);
            laid.end_of_row = end_sticky && number == caret_number;
            if (laid.height - page.height(number)).abs() > 0.5 {
                moved = true;
            }
            updates.push((number, laid.height, touched.is_none()));
            let at = Pos2::new(origin.x, origin.y + y);
            let caret_here = (focused && blink && number == caret_number).then(|| visual_md::rel_of(buffer, block, caret.0, caret.1));
            if let Some(edit) = edit {
                // A grid: its cells have their own selection and caret.
                rich_view::paint(&laid, block, &painter, at, None, None, selection_colour, caret_colour);
                let grid_at = Pos2::new(at.x + left_of(block), at.y + laid.object_top);
                grid::paint(&painter, &edit.grid, &edit.table, grid_at, selecting.then_some(ends), (focused && blink).then_some(caret), selection_colour, caret_colour);
                edited.insert(number, edit);
            } else {
                rich_view::paint(&laid, block, &painter, at, if selecting { touched } else { None }, caret_here, selection_colour, caret_colour);
                // Spelling mistakes in prose, which is paragraphs and headings and not code or markup.
                if spelling && matches!(block.kind, BlockKind::Text { .. }) {
                    let prose = laid.prose(block);
                    if prose.len() <= 4000 {
                        for (from, to) in views::spelling_marks(buffer, false, None, &prose, 0) {
                            for piece in rich_view::text_rects(&laid.galley, from, to) {
                                let left = at.x + laid.text_pos.x;
                                views::squiggle(&painter, left + piece.min.x, left + piece.max.x, at.y + laid.text_pos.y + piece.max.y - 1.5);
                            }
                        }
                    }
                }
                let mut object_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                object_ui.set_clip_rect(rect.intersect(clip));
                paint_object(&mut object_ui, block, &laid, at, folder, remote, &mut asked);
            }
            y += laid.height;
            visible.push((number, y - laid.height, laid));
        }
        for (number, height, at_rest) in updates {
            page.set_height(number, height, at_rest);
        }
        *laid_out = visible.len();
        *first_visible = visible.first().map_or(0, |(number, _, _)| *number);
        *layout_time = started.elapsed();
        if moved {
            ctx.request_repaint();
        }

        // The mouse.
        if clicks_on && let Some(pos) = response.hover_pos().or_else(|| response.interact_pointer_pos()) {
            let hit = hit_at(&ctx, buffer, page, &visible, &edited, origin, pos, ends);
            if response.secondary_clicked() {
                // A right-click in a table puts the caret in that cell and opens the table's menu.
                *menu = None;
                if let Some(hit) = &hit
                    && let Some(table) = edited.get(&hit.block).map(|edit| edit.table.clone()).or_else(|| table_of(buffer, &page.blocks[hit.block]))
                    && let Some(at) = table.locate(hit.place.0, hit.place.1)
                {
                    *menu = Some((hit.block, table, at));
                    collapse_to = Some(hit.place);
                }
            }
            if let Some(hit) = &hit {
                let over_link = hit.run.and_then(|run| page.blocks[hit.block].runs.get(run)).is_some_and(|run| run.link.is_some());
                let over_box = hit.run.and_then(|run| page.blocks[hit.block].runs.get(run)).is_some_and(|run| run.task.is_some() && !hit.revealed);
                ctx.set_cursor_icon(if (over_link && ctrl) || over_box { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Text });
            }
            let pressed = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
            if pressed && response.hovered() {
                *end_sticky_now = false;
                ctx.memory_mut(|m| m.request_focus(views::pane_id(0)));
                if let Some(hit) = &hit {
                    let run = hit.run.and_then(|run| page.blocks[hit.block].runs.get(run));
                    if let Some(run) = run.filter(|run| run.task.is_some() && !hit.revealed) {
                        toggle = Some((hit.block, run.start, run.task == Some(true)));
                    } else if let Some(address) = run.filter(|_| ctrl).and_then(|run| run.link.clone()) {
                        followed = Some(address);
                    } else if shift {
                        extend_to = Some(hit.place);
                    } else {
                        collapse_to = Some(hit.place);
                        *press = Some(hit.place);
                    }
                }
                *want_x = None;
            } else if response.dragged() && let (Some(from), Some(hit)) = (*press, &hit) && from != hit.place {
                // Drags select from where they began.
                drag_to = Some((from, hit.place));
                *want_x = None;
            }
            if response.double_clicked() {
                word = true;
            }
            if response.triple_clicked() {
                paragraph = true;
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                *press = None;
            }
        }

        if let Some((block, table, at)) = menu.clone() {
            let read_only = buffer.read_only;
            crate::fit::context_menu(&response, |ui| table_menu(ui, block, &table, at, read_only, &mut table_op));
        }

        // Keeps the caret in sight when it has moved, for as long as the heights are still settling.
        if ui.input(|i| i.smooth_scroll_delta.y != 0.0) {
            // Someone is scrolling by hand, which is where they want to be.
            *reveal_frames = 0;
        }
        if *reveal_frames > 0 {
            *reveal_frames -= 1;
            let tops = page.tops();
            if let Some(block) = page.blocks.get(caret_number) {
                let at = visible.iter().find(|(number, _, _)| *number == caret_number).map_or(tops[caret_number], |(_, at, _)| *at);
                let touched = visual_md::touched(buffer, block, ends.0, ends.1);
                let (mut laid, _) = lay_out(&ctx, buffer, block, touched, folder, width, remote);
                laid.end_of_row = end_sticky;
                let rel = visual_md::rel_of(buffer, block, caret.0, caret.1);
                let inside = laid.caret_rect(rel).translate(Vec2::new(0.0, at));
                if inside.min.y >= viewport.min.y && inside.max.y <= viewport.max.y {
                    *reveal_frames = 0;
                } else {
                    let target = inside.translate(Vec2::new(origin.x, origin.y)).expand2(Vec2::new(0.0, 6.0));
                    ui.scroll_to_rect(target, None);
                    ctx.request_repaint();
                }
            }
        }
    });
    if let Some((block, start, done)) = toggle
        && !buffer.read_only
        && let Some(block) = page.blocks.get(block)
    {
        let (line, col) = visual_md::place_of(buffer, block, start);
        buffer.replace_text_span((line, col + 1), (line, col + 2), if done { " " } else { "x" });
    }
    if let Some((block, op, at)) = table_op
        && !buffer.read_only
        && let Some(block) = page.blocks.get(block)
        && let Some(table) = table_of(buffer, block)
    {
        tables::apply(buffer, &table, op, Some(at));
        *last_activity = time;
        buffer.reveal = true;
    }
    if let Some(address) = asked {
        let (sender, receiver) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        let wanted = address.clone();
        std::thread::spawn(move || {
            let _ = sender.send(fetch_picture(&wanted));
            wake.request_repaint();
        });
        remote.insert(address, Remote::Fetching(receiver));
    }
    if let Some((from, to)) = drag_to {
        buffer.select_chars(from, to);
        *last_activity = time;
    }
    if let Some(place) = collapse_to {
        buffer.move_caret_to_char(place.0, place.1);
        *last_activity = time;
    }
    if let Some(place) = extend_to {
        put_caret(buffer, place, true);
        *last_activity = time;
    }
    if word {
        buffer.select_word_at_caret();
    }
    if paragraph && let Some(block) = page.blocks.get(state_block(&state.line_block, buffer.caret_line)) {
        let last = buffer.line(block.last_line).chars().count();
        buffer.select_chars((block.first_line, 0), (block.last_line, last));
    }
    if let Some(address) = followed {
        follow(&ctx, buffer, state, &address);
    }
}

/// The right-click menu of a table's cell: rows and columns put in, taken out and moved, and the column aligned.
fn table_menu(ui: &mut Ui, block: usize, table: &Table, at: (usize, usize), read_only: bool, chosen: &mut Option<(usize, Op, (usize, usize))>) {
    let (row, column) = at;
    let mut item = |ui: &mut Ui, label: String, enabled: bool, op: Op| {
        if ui.add_enabled(enabled && !read_only, egui::Button::new(label)).clicked() {
            *chosen = Some((block, op, at));
            ui.close();
        }
    };
    item(ui, crate::i18n::tr("Insert row above").to_string(), row >= 2, Op::RowAbove(row));
    item(ui, crate::i18n::tr("Insert row below").to_string(), true, Op::RowBelow(row));
    item(ui, crate::i18n::tr("Delete row").to_string(), row >= 2, Op::DeleteRow(row));
    ui.separator();
    item(ui, crate::i18n::tr("Insert column left").to_string(), true, Op::ColumnLeft(column));
    item(ui, crate::i18n::tr("Insert column right").to_string(), true, Op::ColumnRight(column));
    item(ui, crate::i18n::tr("Delete column").to_string(), table.columns > 1, Op::DeleteColumn(column));
    item(ui, crate::i18n::tr("Move column left").to_string(), column > 0, Op::MoveColumn(column, false));
    item(ui, crate::i18n::tr("Move column right").to_string(), column + 1 < table.columns, Op::MoveColumn(column, true));
    ui.separator();
    let now = table.aligns.get(column).copied().unwrap_or(tables::Align::None);
    for (label, align) in [(crate::i18n::tr("Align column left"), tables::Align::Left), (crate::i18n::tr("Centre column"), tables::Align::Centre), (crate::i18n::tr("Align column right"), tables::Align::Right), (crate::i18n::tr("No alignment"), tables::Align::None)] {
        if ui.add_enabled(!read_only, egui::Button::new(label).selected(now == align)).clicked() {
            *chosen = Some((block, Op::Align(column, align), at));
            ui.close();
        }
    }
}

/// Fetches a picture from the internet: only done when the person has pressed Show for it. PNG, JPEG and SVG are read.
fn fetch_picture(address: &str) -> Result<crate::pictures::Picture, String> {
    use std::io::Read;
    const MOST: u64 = 24 * 1024 * 1024;
    let response = ureq::get(address).header("User-Agent", "Limoniter").call().map_err(|e| crate::i18n::tf!("{address} couldn't be reached: {e}"))?;
    let mut bytes = Vec::new();
    response.into_body().into_reader().take(MOST).read_to_end(&mut bytes).map_err(|e| crate::i18n::tf!("The picture couldn't be read: {e}"))?;
    crate::preview::picture_from_bytes(&bytes).ok_or_else(|| crate::i18n::tr("That isn't a PNG, JPEG or SVG picture, which are the ones that can be shown.").to_string())
}

fn state_block(line_block: &[usize], line: usize) -> usize {
    line_block.get(line).copied().unwrap_or(0)
}

/// Draws the editor in the room there is and takes its keys. `input_on` says whether anything else (a box, a busy file)
/// has the keyboard. A link to a file beside this one, Ctrl+clicked, is left in `state.followed`.
pub fn show(ui: &mut Ui, buffer: &mut TextBuffer, state: &mut VisualState, clip: &mut ClipState, folder: Option<&Path>, input_on: bool) {
    let ctx = ui.ctx().clone();
    state.width = (ui.available_width() - 2.0 * MARGIN).max(100.0);
    state.ensure(buffer, folder.is_some());
    let focused = input_on && views::hold_focus(ui, views::pane_id(0));
    // The bar.
    let bar_state = visual_md::bar_state(buffer, state.caret_block(buffer));
    if let Some(act) = bar(ui, &bar_state, !buffer.read_only && input_on) {
        if act == Act::Link {
            start_link(buffer, state);
        } else {
            apply(buffer, state, act);
        }
        ctx.memory_mut(|m| m.request_focus(views::pane_id(0)));
        buffer.reveal = true;
        state.want_x = None;
    }
    if focused {
        keys(ui, buffer, state, clip, folder);
    }
    if let Some(address) = state.link_ready.take() {
        finish_link(buffer, state, Some(address));
    }
    if let Some(prompt) = state.link_prompt.as_mut()
        && let Some(answer) = link_field(ui, prompt)
    {
        finish_link(buffer, state, answer);
        ctx.memory_mut(|m| m.request_focus(views::pane_id(0)));
    }
    state.ensure(buffer, folder.is_some());
    // However the caret got there, in a grid it's in the text of a cell, and not on a pipe or the line of dashes.
    if !buffer.has_selection()
        && let Some((table, _)) = caret_table(state, buffer)
    {
        snap_to_cell(buffer, &table);
    }
    page(ui, buffer, state, folder, focused, input_on);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Modifiers, PointerButton, RawInput};
    use crate::visual_md_table::Op;

    const WINDOW: Vec2 = Vec2::new(1000.0, 700.0);

    /// Runs the editor without a window, feeding it exact keys and mouse events.
    struct Bench {
        ctx: egui::Context,
        time: f64,
        buffer: TextBuffer,
        state: VisualState,
        clip: ClipState,
    }

    impl Bench {
        fn new(text: &str) -> Self {
            let mut buffer = TextBuffer::default();
            buffer.set_content(text.split('\n').map(str::to_string).collect());
            buffer.markdown = true;
            let mut bench = Self { ctx: egui::Context::default(), time: 0.0, buffer, state: VisualState::default(), clip: ClipState::default() };
            bench.settle();
            bench
        }

        fn from_bytes(bytes: &[u8]) -> Self {
            let mut format = crate::codec::TextFormat::default();
            let decoded = crate::codec::decode(bytes, &mut format);
            let mut buffer = TextBuffer::default();
            buffer.set_decoded(decoded);
            buffer.format = format;
            buffer.markdown = true;
            let mut bench = Self { ctx: egui::Context::default(), time: 0.0, buffer, state: VisualState::default(), clip: ClipState::default() };
            bench.settle();
            bench
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)), time: Some(self.time), predicted_dt: 1.0 / 60.0, events, ..Default::default() };
            let (buffer, state, clip) = (&mut self.buffer, &mut self.state, &mut self.clip);
            let mut output = self.ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| show(ui, buffer, state, clip, None, true));
            });
            output.textures_delta.clear();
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

        fn caret(&self) -> (usize, usize) {
            self.buffer.caret_char_position()
        }

        /// Where the caret is drawn, on the screen.
        fn caret_at(&self) -> Pos2 {
            let state = &self.state;
            let number = state.block_of_line(self.caret().0);
            let page = state.page.as_ref().unwrap();
            let block = &page.blocks[number];
            let laid = state.laid(&self.ctx, &self.buffer, None, number).unwrap();
            let rel = visual_md::rel_of(&self.buffer, block, self.caret().0, self.caret().1);
            state.origin + Vec2::new(0.0, page.tops()[number]) + laid.caret_rect(rel).center().to_vec2()
        }

        fn click(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
            self.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
            self.frame(Vec::new());
        }
    }

    fn all_keys() -> Vec<(Key, Modifiers)> {
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let shift = Modifiers::SHIFT;
        let mut keys = Vec::new();
        for key in [Key::ArrowDown, Key::ArrowDown, Key::ArrowRight, Key::ArrowRight, Key::End, Key::ArrowDown, Key::Home, Key::PageDown, Key::ArrowUp, Key::ArrowLeft, Key::PageUp] {
            keys.push((key, Modifiers::NONE));
        }
        keys.extend([(Key::ArrowRight, ctrl), (Key::ArrowRight, ctrl), (Key::End, ctrl), (Key::ArrowUp, shift), (Key::ArrowLeft, shift), (Key::Home, ctrl), (Key::ArrowDown, Modifiers::NONE)]);
        keys
    }

    #[test]
    fn a_file_opened_moved_through_and_saved_is_the_same_bytes() {
        let lf = crate::visual_md::SAMPLE.as_bytes().to_vec();
        let crlf = crate::visual_md::SAMPLE.replace('\n', "\r\n").into_bytes();
        let mut with_spaces = lf.clone();
        with_spaces.extend_from_slice(b"\nlast line without an ending  ");
        for (name, bytes) in [("LF", lf), ("CRLF", crlf), ("no final newline, trailing spaces", with_spaces)] {
            let mut bench = Bench::from_bytes(&bytes);
            let version = bench.buffer.version();
            for (key, modifiers) in all_keys() {
                bench.press(key, modifiers);
            }
            // Every line, visited by the caret and the pointer in turn.
            for _ in 0..bench.buffer.line_count() {
                bench.key(Key::ArrowDown);
            }
            for line in 0..bench.buffer.line_count().min(80) {
                bench.buffer.move_caret_to_char(line, 3);
                bench.frame(Vec::new());
            }
            assert_eq!(bench.buffer.version(), version, "{name}: moving never edits");
            assert!(!bench.buffer.is_modified(), "{name}");
            let saved = bench.buffer.encode(&bench.buffer.format, crate::codec::Lossy::Omit).unwrap();
            assert_eq!(saved, bytes, "{name}: saved byte for byte");
        }
    }

    #[test]
    fn typing_goes_in_the_text_where_the_caret_is_and_nowhere_else() {
        let mut bench = Bench::new("# Title\n\nsome **bold** words\n\nlast");
        bench.buffer.move_caret_to_char(2, 5);
        bench.type_text("X");
        assert_eq!(bench.text(), "# Title\n\nsome X**bold** words\n\nlast");
        bench.key(Key::Backspace);
        assert_eq!(bench.text(), "# Title\n\nsome **bold** words\n\nlast");
        // Against the stars the caret steps over them whole.
        bench.key(Key::ArrowRight);
        assert_eq!(bench.caret(), (2, 7), "from before the opening stars to after them");
        bench.type_text("Y");
        assert_eq!(bench.text(), "# Title\n\nsome **Ybold** words\n\nlast", "typed inside the bold");
        bench.key(Key::Delete);
        assert_eq!(bench.text(), "# Title\n\nsome **Yold** words\n\nlast");
        bench.key(Key::ArrowLeft);
        bench.key(Key::ArrowLeft);
        assert_eq!(bench.caret(), (2, 5), "and back over them");
        bench.buffer.undo();
        bench.frame(Vec::new());
        assert!(bench.text().contains("**Ybold**") || bench.text().contains("**bold**"));
    }

    #[test]
    fn read_only_files_are_drawn_but_not_typed_in() {
        let mut bench = Bench::new("hello **world**");
        bench.buffer.read_only = true;
        bench.type_text("x");
        bench.key(Key::Backspace);
        bench.key(Key::Enter);
        bench.press(Key::B, Modifiers::COMMAND);
        assert_eq!(bench.text(), "hello **world**");
        bench.key(Key::ArrowRight);
        assert_eq!(bench.caret(), (0, 1), "it can be moved in");
    }

    #[test]
    fn enter_and_tab_work_in_lists_and_boxes_of_code() {
        let mut bench = Bench::new("- one");
        bench.buffer.move_caret_to_char(0, 5);
        bench.key(Key::Enter);
        bench.type_text("two");
        bench.key(Key::Tab);
        bench.key(Key::Enter);
        bench.type_text("deeper");
        assert_eq!(bench.text(), "- one\n  - two\n  - deeper");
        bench.press(Key::Tab, Modifiers::SHIFT);
        assert_eq!(bench.text(), "- one\n  - two\n- deeper");
        // An empty item ends the list.
        bench.key(Key::Enter);
        bench.key(Key::Enter);
        assert_eq!(bench.text(), "- one\n  - two\n- deeper\n");

        let mut bench = Bench::new("```\n    indented\n```");
        bench.buffer.move_caret_to_char(1, 12);
        bench.key(Key::Enter);
        assert_eq!(bench.text(), "```\n    indented\n    \n```", "a code block keeps the indent");
        bench.key(Key::Tab);
        assert!(bench.text().contains("\n    \t\n") || bench.text().contains("\n        \n"), "Tab indents in code: {:?}", bench.text());
    }

    #[test]
    fn the_bars_keys_toggle_bold_and_italic() {
        let mut bench = Bench::new("one two three");
        bench.buffer.select_chars((0, 4), (0, 7));
        bench.press(Key::B, Modifiers::COMMAND);
        assert_eq!(bench.text(), "one **two** three");
        bench.press(Key::B, Modifiers::COMMAND);
        assert_eq!(bench.text(), "one two three");
        bench.press(Key::I, Modifiers::COMMAND);
        assert_eq!(bench.text(), "one *two* three");
        // Link asks for the address in a small field, and makes the link when it's given.
        bench.press(Key::K, Modifiers::COMMAND);
        assert!(bench.state.link_prompt.is_some());
        assert_eq!(bench.text(), "one *two* three", "nothing is changed before the address is known");
        finish_link(&mut bench.buffer, &mut bench.state, Some("https://x.org".to_string()));
        assert_eq!(bench.text(), "one *[two](https://x.org)* three");
        assert!(bench.state.link_prompt.is_none());
        bench.buffer.undo();
        // Given up, it leaves the text as it was.
        bench.press(Key::K, Modifiers::COMMAND);
        finish_link(&mut bench.buffer, &mut bench.state, None);
        assert_eq!(bench.text(), "one *two* three");
        // An address that's selected is made a link at once, without asking.
        let mut bench = Bench::new("see https://x.org now");
        bench.buffer.select_chars((0, 4), (0, 17));
        bench.press(Key::K, Modifiers::COMMAND);
        bench.frame(Vec::new());
        assert!(bench.state.link_prompt.is_none());
        assert_eq!(bench.text(), "see <https://x.org> now");
        // Nothing selected: the address is asked for, and the brackets for the words are made.
        let mut bench = Bench::new("word");
        bench.buffer.move_caret_to_char(0, 4);
        bench.press(Key::K, Modifiers::COMMAND);
        assert!(bench.state.link_prompt.is_some());
        finish_link(&mut bench.buffer, &mut bench.state, Some(String::new()));
        assert_eq!(bench.text(), "word[]()");
    }

    #[test]
    fn each_button_of_the_bar_makes_the_text_it_should() {
        let mut bench = Bench::new("word");
        for (act, expected) in [
            (Act::Heading(3), "### word"),
            (Act::Heading(0), "word"),
            (Act::List(ListKind::Bullet), "- word"),
            (Act::List(ListKind::Bullet), "word"),
            (Act::List(ListKind::Numbered), "1. word"),
            (Act::List(ListKind::Numbered), "word"),
            (Act::List(ListKind::Task), "- [ ] word"),
            (Act::List(ListKind::Task), "word"),
            (Act::Quote, "> word"),
            (Act::Quote, "word"),
        ] {
            bench.buffer.move_caret_to_char(0, 0);
            bench.frame(Vec::new());
            apply(&mut bench.buffer, &bench.state, act);
            bench.frame(Vec::new());
            assert_eq!(bench.text(), expected, "{act:?}");
        }
        bench.buffer.select_chars((0, 0), (0, 4));
        bench.frame(Vec::new());
        apply(&mut bench.buffer, &bench.state, Act::Format(Format::Strike));
        assert_eq!(bench.text(), "~~word~~");
        apply(&mut bench.buffer, &bench.state, Act::Format(Format::Strike));
        assert_eq!(bench.text(), "word");
        apply(&mut bench.buffer, &bench.state, Act::Format(Format::Code));
        assert_eq!(bench.text(), "`word`");
        apply(&mut bench.buffer, &bench.state, Act::Rule);
        assert!(bench.text().ends_with("\n\n---"), "{}", bench.text());
    }

    #[test]
    fn up_and_down_keep_the_column_in_pixels_across_lines_of_different_letters() {
        let wide = "WWWWWWWWWWWWWWWWWWWW";
        let narrow = "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii";
        let mut bench = Bench::new(&format!("{wide}\n\n{narrow}\n\n{wide}"));
        bench.buffer.move_caret_to_char(0, 10);
        bench.frame(Vec::new());
        let x = bench.caret_at().x;
        for _ in 0..4 {
            bench.key(Key::ArrowDown);
        }
        assert_eq!(bench.caret().0, 4);
        let back = bench.caret_at().x;
        assert!((back - x).abs() < 9.0, "{x} then {back}");
        // On the way, over the narrow line, it was at the same distance across, not the same character.
        bench.key(Key::ArrowUp);
        bench.key(Key::ArrowUp);
        assert_eq!(bench.caret().0, 2);
        assert!(bench.caret().1 > 20, "{:?}: more of the narrow letters fit in the same width", bench.caret());
        assert!((bench.caret_at().x - x).abs() < 6.0);
    }

    #[test]
    fn home_and_end_go_by_the_visual_row_in_a_wrapped_paragraph() {
        let words = "word ".repeat(120);
        let mut bench = Bench::new(words.trim_end());
        bench.buffer.move_caret_to_char(0, 150);
        bench.frame(Vec::new());
        bench.key(Key::Home);
        let (_, start) = bench.caret();
        assert!(start > 20 && start < 150, "the start of a row, not of the line: {start}");
        bench.key(Key::End);
        let (_, end) = bench.caret();
        assert!(end > start && end - start < 200, "{start} {end}");
        bench.press(Key::End, Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
        assert_eq!(bench.caret().1, words.trim_end().chars().count());
        bench.press(Key::Home, Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
        assert_eq!(bench.caret(), (0, 0));
    }

    #[test]
    fn a_click_puts_the_caret_there_and_ticking_a_box_edits_the_text() {
        let mut bench = Bench::new("# Heading\n\nA paragraph of plain words.\n\n- [ ] tick me\n- [x] ticked");
        let page = bench.state.page.as_ref().unwrap();
        let top = page.tops()[page.blocks.iter().position(|block| block.first_line == 2).unwrap()];
        let at = bench.state.origin + Vec2::new(120.0, top + 9.0);
        bench.click(at);
        assert_eq!(bench.caret().0, 2);
        assert!(bench.caret().1 > 3 && bench.caret().1 < 20, "{:?}", bench.caret());
        // The tick box of the first task.
        let page = bench.state.page.as_ref().unwrap();
        let number = page.blocks.iter().position(|block| block.first_line == 4).unwrap();
        let top = page.tops()[number];
        let laid = bench.state.laid(&bench.ctx, &bench.buffer, None, number).unwrap();
        let box_at = bench.state.origin + Vec2::new(laid.text_pos.x + 4.0, top + 9.0);
        let before = bench.caret();
        bench.click(box_at);
        assert_eq!(bench.text(), "# Heading\n\nA paragraph of plain words.\n\n- [x] tick me\n- [x] ticked");
        assert_eq!(bench.caret(), before, "ticking leaves the caret where it was");
        bench.buffer.undo();
        bench.frame(Vec::new());
        assert_eq!(bench.text().lines().nth(4), Some("- [ ] tick me"));
    }

    #[test]
    fn dragging_and_double_clicking_select() {
        let mut bench = Bench::new("alpha beta gamma\n\nnext");
        let (a, b) = (bench.state.origin + Vec2::new(30.0, 9.0), bench.state.origin + Vec2::new(90.0, 9.0));
        bench.frame(vec![Event::PointerMoved(a)]);
        bench.frame(vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        bench.frame(vec![Event::PointerMoved(b)]);
        bench.frame(vec![Event::PointerMoved(b + Vec2::new(2.0, 0.0))]);
        bench.frame(vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        bench.frame(Vec::new());
        assert!(bench.buffer.has_selection(), "dragging selects");
        assert!(bench.buffer.selection_text().len() > 3);
        bench.buffer.move_caret_to_char(0, 0);
        bench.frame(Vec::new());
        bench.buffer.select_word_at_caret();
        assert_eq!(bench.buffer.selection_text(), "alpha");
    }

    #[test]
    fn a_heading_link_is_found_the_way_the_preview_names_them() {
        let bench = Bench::new("# Intro\n\ntext\n\n## A *Second* Part\n\n## A *Second* Part");
        let page = bench.state.page.as_ref().unwrap();
        assert_eq!(heading_line(page, "intro"), Some(0));
        assert_eq!(heading_line(page, "a-second-part"), Some(4));
        assert_eq!(heading_line(page, "a-second-part-1"), Some(6));
        assert_eq!(heading_line(page, "nowhere"), None);
    }

    #[test]
    fn a_long_file_scrolls_and_a_keypress_costs_little_layout() {
        let mut text = String::new();
        for n in 0..3500 {
            text.push_str(&format!("## Section {n}\n\nSome *words* and **more** with `code` in section {n}.\n\n- one\n- two\n\n"));
        }
        let mut bench = Bench::new(&text);
        let lines = bench.buffer.line_count();
        assert!(lines >= 20_000, "{lines}");
        assert!(bench.state.laid_out < 80, "only what's on the screen is laid out: {}", bench.state.laid_out);
        bench.buffer.move_caret_to_char(10_000, 0);
        bench.frame(Vec::new());
        // The page glides there over a few tenths of a second.
        for _ in 0..90 {
            bench.frame(Vec::new());
        }
        let number = bench.state.block_of_line(10_000);
        assert!(bench.state.first_visible <= number && number <= bench.state.first_visible + bench.state.laid_out, "the page scrolled to the caret: {} {number}", bench.state.first_visible);
        bench.type_text("x");
        bench.frame(Vec::new());
        // A generous bound: a slow, busy machine still lays out a screenful in this.
        assert!(bench.state.layout_time < Duration::from_millis(250), "{:?}", bench.state.layout_time);
        assert!(bench.state.parse_time < Duration::from_secs(5), "{:?}", bench.state.parse_time);
        // A search jumps there too.
        let options = crate::text_buffer::SearchOptions { pattern: "Section 3400".to_string(), ..Default::default() };
        assert_eq!(bench.buffer.find(&options), Ok(true));
        for _ in 0..90 {
            bench.frame(Vec::new());
        }
        let number = bench.state.block_of_line(bench.buffer.caret_line);
        assert!(bench.state.first_visible <= number && number <= bench.state.first_visible + bench.state.laid_out, "the match is in view");
        assert_eq!(bench.buffer.selection_text(), "Section 3400");
    }

    fn cell_point(bench: &Bench, line: usize, visible_row: usize, column: usize) -> Pos2 {
        let state = &bench.state;
        let number = state.block_of_line(line);
        let page = state.page.as_ref().unwrap();
        let block = &page.blocks[number];
        let (laid, edit) = lay_out(&bench.ctx, &bench.buffer, block, Some((0, 0)), None, page.width(), &HashMap::new());
        let rect = edit.expect("a grid").grid.cell_rect(visible_row, column);
        state.origin + Vec2::new(left_of(block) + rect.center().x, page.tops()[number] + laid.object_top + rect.center().y)
    }

    const TABLE_TEXT: &str = "intro\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\nafter";

    #[test]
    fn cells_of_a_table_are_edited_where_they_are() {
        let mut bench = Bench::new(TABLE_TEXT);
        bench.buffer.move_caret_to_char(4, 3);
        bench.frame(Vec::new());
        bench.type_text("x");
        assert_eq!(bench.text(), "intro\n\n| A | B |\n|---|---|\n| 1x | 2 |\n\nafter");
        // Tab goes to the next cell, and what's typed goes in that one.
        bench.key(Key::Tab);
        assert_eq!(bench.caret(), (4, 8));
        bench.type_text("y");
        assert_eq!(bench.text().lines().nth(4).unwrap(), "| 1x | 2y |");
        // Shift+Tab goes back; Left and Right step over the pipes from cell to cell.
        bench.press(Key::Tab, Modifiers::SHIFT);
        assert_eq!(bench.caret(), (4, 4));
        bench.key(Key::ArrowRight);
        assert_eq!(bench.caret(), (4, 7), "the start of the next cell");
        bench.key(Key::ArrowLeft);
        assert_eq!(bench.caret(), (4, 4), "the end of the one before");
        // Up skips the line of dashes.
        bench.key(Key::ArrowUp);
        assert_eq!(bench.caret().0, 2);
        bench.key(Key::ArrowDown);
        assert_eq!(bench.caret().0, 4);
        // Backspace at the start of a cell and Delete at the end don't reach the pipes.
        bench.buffer.move_caret_to_char(4, 7);
        bench.key(Key::Backspace);
        assert_eq!(bench.text().lines().nth(4).unwrap(), "| 1x | 2y |");
        bench.buffer.move_caret_to_char(4, 4);
        bench.key(Key::Delete);
        assert_eq!(bench.text().lines().nth(4).unwrap(), "| 1x | 2y |");
        bench.key(Key::Backspace);
        assert_eq!(bench.text().lines().nth(4).unwrap(), "| 1 | 2y |");
        // A pipe typed in a cell is part of its text.
        bench.type_text("|");
        assert_eq!(bench.text().lines().nth(4).unwrap(), "| 1\\| | 2y |");
        // Enter in the last row, and Tab in the last cell, each add a row.
        bench.buffer.move_caret_to_char(4, 3);
        bench.key(Key::Enter);
        assert_eq!(bench.text().lines().count(), 8);
        assert_eq!(bench.text().lines().nth(5).unwrap(), "|  |  |");
        assert_eq!(bench.caret().0, 5);
        bench.key(Key::Tab);
        bench.key(Key::Tab);
        assert_eq!(bench.text().lines().count(), 9);
        assert_eq!(bench.text().lines().nth(8).unwrap(), "after");
        assert_eq!(bench.caret().0, 6);
        // One undo takes a row away.
        bench.buffer.undo();
        assert_eq!(bench.text().lines().count(), 8);
    }

    #[test]
    fn a_click_in_a_grid_goes_to_the_cell_and_a_selection_across_cells_isnt_typed_over() {
        let mut bench = Bench::new(TABLE_TEXT);
        bench.buffer.move_caret_to_char(4, 3);
        bench.frame(Vec::new());
        bench.frame(Vec::new());
        let at = cell_point(&bench, 4, 0, 1);
        bench.click(at);
        assert_eq!(bench.caret().0, 2, "in the header's second cell");
        assert!(bench.caret().1 >= 6 && bench.caret().1 <= 7, "{:?}", bench.caret());
        // A selection from one cell to another is kept from the typing.
        bench.buffer.select_chars((2, 3), (4, 3));
        bench.frame(Vec::new());
        bench.type_text("zzz");
        bench.key(Key::Backspace);
        assert_eq!(bench.text(), TABLE_TEXT);
        // The right-click puts the caret in the cell and has its menu ready.
        let at = cell_point(&bench, 4, 1, 1);
        bench.frame(vec![Event::PointerMoved(at)]);
        bench.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
        bench.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
        bench.frame(Vec::new());
        let (_, table, cell) = bench.state.menu.clone().expect("the menu of the cell");
        assert_eq!(cell, (2, 1));
        assert_eq!(table.columns, 2);
        assert_eq!(bench.caret().0, 4);
    }

    #[test]
    fn the_menus_choices_edit_only_the_tables_lines() {
        let mut bench = Bench::new("intro\n\n| Name  | Age |\n| ----- | --- |\n| Alice | 30  |\n\nafter");
        bench.buffer.move_caret_to_char(4, 3);
        bench.frame(Vec::new());
        let (table, at) = caret_table(&bench.state, &bench.buffer).expect("a table");
        assert_eq!(at, (2, 0));
        tables::apply(&mut bench.buffer, &table, Op::RowBelow(2), Some(at));
        let table = caret_table(&bench.state, &bench.buffer).map(|t| t.0).unwrap_or(table);
        tables::apply(&mut bench.buffer, &table, Op::Align(1, tables::Align::Right), None);
        bench.frame(Vec::new());
        let text = bench.text();
        assert!(text.starts_with("intro\n\n| Name  | Age |\n| ----- | --: |\n| Alice | 30  |\n"), "{text}");
        assert!(text.ends_with("\nafter"));
    }

    #[test]
    fn mermaid_is_drawn_until_the_caret_is_in_its_source() {
        let mut bench = Bench::new("# T\n\n```mermaid\ngraph TD\n  A-->B\n```\n\nafter");
        let number = bench.state.block_of_line(3);
        assert!(matches!(bench.state.page.as_ref().unwrap().blocks[number].kind, BlockKind::Figure { .. }));
        let away = bench.state.laid(&bench.ctx, &bench.buffer, None, number).unwrap();
        assert!(!away.shows_source);
        assert!(away.object_height > 30.0, "the drawing has room: {}", away.object_height);
        bench.buffer.move_caret_to_char(3, 2);
        bench.frame(Vec::new());
        let inside = bench.state.laid(&bench.ctx, &bench.buffer, None, number).unwrap();
        assert!(inside.shows_source);
        assert_eq!(inside.object_height, away.object_height);
        // The drawing follows what's typed.
        let before = bench.state.page.as_ref().unwrap().blocks[number].id;
        bench.buffer.move_caret_to_char(4, 8);
        bench.type_text("-->C");
        let after = &bench.state.page.as_ref().unwrap().blocks[bench.state.block_of_line(3)];
        assert_ne!(after.id, before);
        assert!(matches!(&after.kind, BlockKind::Figure { source, .. } if source.contains("A-->B-->C")));
    }

    #[test]
    fn a_page_of_stage_two_is_kept_exactly() {
        let text = crate::visual_md::sample_two();
        let mut with_spaces = text.clone().into_bytes();
        with_spaces.extend_from_slice(b"\nlast line without an ending  ");
        for (name, bytes) in [("LF", text.clone().into_bytes()), ("CRLF", text.replace('\n', "\r\n").into_bytes()), ("no final newline, trailing spaces", with_spaces)] {
            let mut bench = Bench::from_bytes(&bytes);
            let version = bench.buffer.version();
            for (key, modifiers) in all_keys() {
                bench.press(key, modifiers);
            }
            // Every line, visited by the arrows and the caret, tables and formulas and diagrams included.
            bench.buffer.move_caret_to_char(0, 0);
            for _ in 0..bench.buffer.line_count() {
                for key in [Key::ArrowRight, Key::ArrowRight, Key::ArrowRight, Key::End, Key::Home, Key::ArrowDown] {
                    bench.key(key);
                }
            }
            for line in 0..bench.buffer.line_count() {
                bench.buffer.move_caret_to_char(line, 3);
                bench.frame(Vec::new());
            }
            assert_eq!(bench.buffer.version(), version, "{name}: moving never edits");
            assert!(!bench.buffer.is_modified(), "{name}");
            let saved = bench.buffer.encode(&bench.buffer.format, crate::codec::Lossy::Omit).unwrap();
            assert_eq!(saved, bytes, "{name}: saved byte for byte");
        }
    }

    #[test]
    fn a_long_file_is_read_again_only_round_an_edit_and_stays_quick() {
        let mut text = String::new();
        for n in 0..3500 {
            text.push_str(&format!("## Section {n}\n\nSome *words* and **more** with `code` in section {n}.\n\n- one\n- two\n\n"));
        }
        let mut bench = Bench::new(&text);
        assert!(bench.buffer.line_count() >= 20_000);
        let whole = bench.state.parse_time;
        bench.buffer.move_caret_to_char(10_001, 3);
        bench.frame(Vec::new());
        // The quickest of five: a busy machine can hold up any one of them, but reading it all would slow them all.
        let mut quickest = Duration::MAX;
        for letter in ["a", "b", "c", "d", "e"] {
            bench.type_text(letter);
            quickest = quickest.min(bench.state.parse_time);
        }
        let limit = Duration::from_millis(60).max(whole / 4);
        assert!(quickest < limit, "a keypress in a file of 20,000 lines reads {quickest:?} (all of it took {whole:?})");
        // What's there is what reading it all would make.
        let lines = bench.buffer.all_lines();
        let again = crate::visual_md::parse(&lines, false);
        let page = bench.state.page.as_ref().unwrap();
        assert_eq!(page.blocks.len(), again.blocks.len());
        assert!(page.blocks.iter().zip(&again.blocks).all(|(a, b)| a.id == b.id && a.first_line == b.first_line && a.last_line == b.last_line));
        assert_eq!(bench.state.line_block, again.line_block);
    }
}

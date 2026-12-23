//! AI completion in the editor: asks after a pause in typing, keeps the answer, draws it as grey text after the
//! cursor and takes Tab (all of it), Ctrl+Right (a word) and Esc (drop it). `ghost` knows where the text is sent
//! and how; this is the part that belongs to one view of one file.
//!
//! The hooks in `views.rs` are three: `key` and `typed` around the keys, `tick` once a frame, `paint` after the
//! text. The language server's list of words, snippets and Vim's modes win over this: the list being open hides the
//! ghost text and leaves Tab to the list, and `ghost_host` turns it off in Vim's normal mode.

use crate::ghost::{self, Answer, Cache, Config, Context, Failure, Why};
use crate::ghost_next::{self, Edit};
use eframe::egui::{self, Event, FontId, Key, Pos2, Rect, Ui, Vec2};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What the status bar's mark shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    Off,
    /// A request is out.
    Waiting,
    Ready,
    /// Something is wrong, and what.
    Error(String),
    /// Switched on, but not for this file, and why.
    Skipped(String),
}

fn mark_cell() -> &'static Mutex<Mark> {
    static CELL: std::sync::OnceLock<Mutex<Mark>> = std::sync::OnceLock::new();
    CELL.get_or_init(|| Mutex::new(Mark::Off))
}

pub fn mark() -> Mark {
    mark_cell().lock().map(|m| m.clone()).unwrap_or(Mark::Off)
}

pub fn set_mark(mark: Mark) {
    if let Ok(mut cell) = mark_cell().lock() {
        *cell = mark;
    }
}

/// What a view knows about its file for this: set each frame by the window, which is where the rules are applied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    pub language: String,
    pub path: Option<std::path::PathBuf>,
    pub tabs: Vec<String>,
}

/// The answer being shown, and where it belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    line: usize,
    col: usize,
    version: u64,
    text: String,
    /// What follows the cursor on its line (without trailing spaces), which the suggestion goes in front of.
    tail: String,
}

struct Waiting {
    rx: Receiver<Result<Answer, Failure>>,
    line: usize,
    col: usize,
    version: u64,
    key: u64,
    context: Context,
}

/// A suggested edit elsewhere in the file, while it's offered.
struct NextShown {
    edit: Edit,
    version: u64,
    /// The cursor has been taken there: the next Tab makes the change.
    jumped: bool,
}

struct NextWaiting {
    rx: Receiver<Option<Edit>>,
    version: u64,
}

/// The most lines of a file that next edits are worked out for: each is looked at once per pause.
const NEXT_EDIT_LINES: usize = 20_000;

/// One row of the grey text as drawn: its words, and how many of their characters are grey. The rest are the
/// line's own text that was pushed along (after a suggestion in the middle of a line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub grey: usize,
}

/// The rows the grey text takes: the first continues the cursor's row, each later one is a row of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub rows: Vec<Row>,
    /// Whether the rest of the cursor's line is drawn by the grey text (so its own drawing is covered).
    pub moves_rest: bool,
}

impl Layout {
    /// How many rows below the cursor's the grey text needs, so the real lines can be pushed down.
    pub fn extra_rows(&self) -> usize {
        self.rows.len().saturating_sub(1)
    }
}

/// Breaks text into rows of `width` cells (one cell a character), the first row already holding `used`. Like the
/// editor's own wrapping it breaks after a space where it can and splits a word only if it is wider than a row.
/// Returns the start of each row, as character numbers.
fn break_rows(chars: &[char], used: usize, width: Option<usize>) -> Vec<usize> {
    let mut starts = vec![0];
    let Some(width) = width.map(|w| w.max(1)) else { return starts };
    let (mut row_start, mut after_space, mut filled) = (0, 0, used);
    for (i, c) in chars.iter().enumerate() {
        if filled + 1 > width && (i > row_start || (starts.len() == 1 && used > 0 && i == 0)) {
            let at = if after_space > row_start { after_space } else { i };
            starts.push(at);
            filled = i - at;
            row_start = at;
        }
        filled += 1;
        if *c == ' ' {
            after_space = i + 1;
        }
    }
    starts
}

fn layout_of(text: &str, tail: &str, used: usize, width: Option<usize>, tab_size: usize) -> Layout {
    let spaced = |line: &str| line.replace('\t', &" ".repeat(tab_size.max(1)));
    let lines: Vec<&str> = text.split('\n').collect();
    let mut rows = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let grey = spaced(line).chars().count();
        let whole = if index + 1 == lines.len() { spaced(&format!("{line}{tail}")) } else { spaced(line) };
        let chars: Vec<char> = whole.chars().collect();
        let starts = break_rows(&chars, if index == 0 { used } else { 0 }, width);
        for (n, start) in starts.iter().enumerate() {
            let end = starts.get(n + 1).copied().unwrap_or(chars.len());
            rows.push(Row { text: chars[*start..end].iter().collect(), grey: grey.saturating_sub(*start).min(end - start) });
        }
    }
    Layout { rows, moves_rest: !tail.is_empty() }
}

/// What may follow the cursor for text to be offered before it, as in VS Code: closing brackets and quotes.
fn is_closing(c: char) -> bool {
    c.is_whitespace() || matches!(c, ')' | ']' | '}' | '>' | '"' | '\'' | '`' | ';' | ',')
}

/// What follows the cursor on its line, without trailing spaces.
fn tail_at(buffer: &crate::text_buffer::TextBuffer) -> String {
    let line = buffer.line(buffer.caret_line);
    line.chars().skip(buffer.caret_col).collect::<String>().trim_end().to_string()
}

/// One view's AI completion.
#[derive(Default)]
pub struct Ghost {
    /// Where this file may be completed, or None where it may not: set by the window.
    pub scope: Option<Scope>,
    /// Choices used in place of the saved ones (tests only).
    pub config: Option<Config>,
    shown: Option<Shown>,
    waiting: Option<Waiting>,
    /// The text version last asked about, or taken as the starting point.
    asked: Option<u64>,
    seen: Option<(u64, usize, usize)>,
    changed_at: f64,
    cache: Cache,
    /// How the last request went, for this view; the status bar shows the front view's.
    pub mark: Mark,
    /// The file as it was when typing last paused, to find what the edit since changed.
    snapshot: Option<Vec<String>>,
    next_checked: Option<u64>,
    next_waiting: Option<NextWaiting>,
    next: Option<NextShown>,
    /// Set by the screenshot step, which shows a suggestion with no model behind it: the pause and the request
    /// are left alone.
    demo: bool,
}

impl Ghost {
    /// Shows `text` at the cursor as if a model had said it, for pictures of the program (the `ghost-demo` step).
    pub fn show_demo(&mut self, buffer: &crate::text_buffer::TextBuffer, text: &str) {
        self.demo = true;
        self.shown = Some(Shown { line: buffer.caret_line, col: buffer.caret_col, version: buffer.version(), text: text.to_string(), tail: tail_at(buffer) });
    }

    /// The grey text being offered, for tests and the status bar.
    #[cfg(test)]
    pub fn offered(&self) -> Option<&str> {
        self.shown.as_ref().map(|s| s.text.as_str())
    }

    /// How the grey text lies on screen: `used` cells of the cursor's row are before the cursor, `width` is the row's
    /// width where lines wrap, and `row_last` says the cursor is on its line's last row (a suggestion before the
    /// rest of a line is only shown there). None when nothing is shown.
    pub fn layout(&self, buffer: &crate::text_buffer::TextBuffer, used: usize, width: Option<usize>, tab_size: usize, row_last: bool) -> Option<Layout> {
        let shown = self.shown.as_ref().filter(|s| s.fits(buffer))?;
        if !shown.tail.is_empty() && !row_last {
            return None;
        }
        Some(layout_of(&shown.text, &shown.tail, used, width, tab_size))
    }

    /// The line a next edit is suggested for, if there is one.
    pub fn next_line(&self) -> Option<usize> {
        self.next.as_ref().map(|n| n.edit.line)
    }

    /// Notes how things are, here and for the status bar.
    fn note(&mut self, mark: Mark) {
        set_mark(mark.clone());
        self.mark = mark;
    }

    fn config(&self) -> Config {
        self.config.clone().unwrap_or_else(ghost::config)
    }
}

impl Shown {
    fn fits(&self, buffer: &crate::text_buffer::TextBuffer) -> bool {
        self.version == buffer.version() && (buffer.caret_line, buffer.caret_col) == (self.line, self.col) && !buffer.has_selection() && !buffer.has_multi()
    }
}

/// Ghost text's keys. True when the key was used. The list of words wins while it's open.
pub fn key(buffer: &mut crate::text_buffer::TextBuffer, ghost: &mut Ghost, list_open: bool, event: &Event) -> bool {
    let Event::Key { key, pressed: true, modifiers, .. } = event else { return false };
    let Some(shown) = ghost.shown.as_ref() else { return next_key(buffer, ghost, list_open, *key, *modifiers) };
    if list_open || buffer.read_only || !shown.fits(buffer) {
        return false;
    }
    let take = match key {
        Key::Tab if modifiers.is_none() => shown.text.len(),
        Key::ArrowRight if modifiers.ctrl && !modifiers.shift && !modifiers.alt => ghost::next_word(&shown.text),
        Key::Escape if modifiers.is_none() => {
            ghost.shown = None;
            return true;
        }
        _ => return false,
    };
    let text = shown.text[..take].to_string();
    let rest = shown.text[take..].to_string();
    buffer.paste_text(&text, false);
    buffer.reveal = true;
    ghost.asked = Some(buffer.version());
    let tail = shown.tail.clone();
    ghost.shown = (!rest.is_empty()).then(|| Shown { line: buffer.caret_line, col: buffer.caret_col, version: buffer.version(), text: rest, tail });
    true
}

/// Tab for a suggested next edit: the first goes to its line, the second makes the change. Escape drops it.
fn next_key(buffer: &mut crate::text_buffer::TextBuffer, ghost: &mut Ghost, list_open: bool, key: Key, modifiers: egui::Modifiers) -> bool {
    let Some(next) = ghost.next.as_mut() else { return false };
    if list_open || buffer.read_only || next.version != buffer.version() || !modifiers.is_none() || buffer.has_selection() || buffer.has_multi() {
        return false;
    }
    match key {
        Key::Escape => {
            ghost.next = None;
            true
        }
        Key::Tab if !next.jumped && buffer.caret_line != next.edit.line => {
            next.jumped = true;
            let end = buffer.line(next.edit.line).chars().count();
            buffer.move_caret(next.edit.line, end, false);
            buffer.reveal = true;
            true
        }
        Key::Tab => {
            let edit = next.edit.clone();
            ghost.next = None;
            if buffer.line_count() <= edit.line || *buffer.line(edit.line) != *edit.old {
                return true;
            }
            buffer.move_caret(edit.line, 0, false);
            buffer.move_caret(edit.line, edit.old.chars().count(), true);
            buffer.paste_text(&edit.new, false);
            buffer.reveal = true;
            ghost.asked = Some(buffer.version());
            true
        }
        _ => false,
    }
}

/// After the keys of a frame: what has been typed that the answer already said keeps the rest showing; any other
/// change drops it.
pub fn typed(buffer: &crate::text_buffer::TextBuffer, ghost: &mut Ghost) {
    let Some(shown) = ghost.shown.as_ref() else { return };
    if shown.version == buffer.version() {
        return;
    }
    if buffer.caret_line == shown.line && buffer.caret_col > shown.col && !buffer.has_selection() && !buffer.has_multi() && tail_at(buffer) == shown.tail {
        let line = buffer.line(shown.line);
        let chars: Vec<char> = line.chars().collect();
        if buffer.caret_col <= chars.len() {
            let typed: String = chars[shown.col..buffer.caret_col].iter().collect();
            if let Some(rest) = shown.text.strip_prefix(&typed) {
                ghost.shown = (!rest.is_empty()).then(|| Shown { line: shown.line, col: buffer.caret_col, version: buffer.version(), text: rest.to_string(), tail: shown.tail.clone() });
                ghost.asked = Some(buffer.version());
                return;
            }
        }
    }
    ghost.shown = None;
}

/// What the model is shown: the text either side of the cursor, cut to size.
pub fn context_at(buffer: &crate::text_buffer::TextBuffer, scope: &Scope) -> Context {
    let (line, col) = (buffer.caret_line, buffer.caret_col);
    let current = buffer.line(line);
    let split = current.char_indices().nth(col).map_or(current.len(), |(i, _)| i);
    // Before: lines from the top of the budget down to the cursor.
    let mut before = String::from(&current[..split]);
    let mut at = line;
    while at > 0 && before.len() < ghost::MOST_BEFORE {
        at -= 1;
        before.insert_str(0, &format!("{}\n", buffer.line(at)));
    }
    let before = ghost::cut_before(&before, ghost::MOST_BEFORE).to_string();
    let mut after = String::from(&current[split..]);
    let mut next = line + 1;
    while next < buffer.line_count() && after.len() < ghost::MOST_AFTER {
        after.push('\n');
        after.push_str(&buffer.line(next));
        next += 1;
    }
    let after = ghost::cut_after(&after, ghost::MOST_AFTER).to_string();
    Context { name: scope.name.clone(), language: scope.language.clone(), before, after, tabs: scope.tabs.clone() }
}

/// Whether text is wanted at the cursor now: nothing selected, and at the end of a line or, as in VS Code, in front
/// of closing brackets and quotes only (or anything, if the setting says so).
fn wanted_here(buffer: &crate::text_buffer::TextBuffer, config: &Config) -> bool {
    if buffer.read_only || buffer.has_selection() || buffer.has_multi() {
        return false;
    }
    config.mid_line_always || tail_at(buffer).chars().all(is_closing)
}

/// Once a frame: takes in an answer that has come, and asks for one when typing has paused.
pub fn tick(ui: &Ui, buffer: &crate::text_buffer::TextBuffer, ghost: &mut Ghost, live: bool) {
    if ghost.demo {
        if ghost.shown.as_ref().is_some_and(|s| !s.fits(buffer)) {
            ghost.shown = None;
        }
        return;
    }
    let Some(scope) = ghost.scope.clone().filter(|_| live) else {
        ghost.shown = None;
        ghost.waiting = None;
        ghost.seen = None;
        return;
    };
    let config = ghost.config();
    if !config.enabled {
        ghost.shown = None;
        ghost.waiting = None;
        return;
    }
    let version = buffer.version();
    let at = (buffer.caret_line, buffer.caret_col);
    let now = ui.input(|i| i.time);
    if ghost.shown.as_ref().is_some_and(|s| !s.fits(buffer)) {
        ghost.shown = None;
    }
    if ghost.next.as_ref().is_some_and(|n| n.version != version) {
        ghost.next = None;
    }
    if ghost.seen != Some((version, at.0, at.1)) {
        ghost.seen = Some((version, at.0, at.1));
        ghost.changed_at = now;
    }
    // The first look at a file is its starting point, not an edit.
    let asked = *ghost.asked.get_or_insert(version);
    next_edit(ui, buffer, ghost, &config, &scope, version, now);

    // An answer has come.
    if let Some(waiting) = ghost.waiting.take() {
        match waiting.rx.try_recv() {
            Err(TryRecvError::Empty) => ghost.waiting = Some(waiting),
            Err(TryRecvError::Disconnected) => ghost.note(Mark::Error(crate::i18n::tr("The request stopped without an answer.").to_string())),
            Ok(Ok(answer)) => {
                let text = ghost::clean(&answer.text, &waiting.context);
                ghost.cache.put(waiting.key, text.clone());
                ghost.note(Mark::Ready);
                // Only if the person hasn't moved on.
                if let Some(text) = text.filter(|_| waiting.version == version && (waiting.line, waiting.col) == at && wanted_here(buffer, &config)) {
                    ghost.shown = Some(Shown { line: waiting.line, col: waiting.col, version, text, tail: tail_at(buffer) });
                }
            }
            Ok(Err(failure)) => ghost.note(if failure.why == Why::NotAllowed { Mark::Skipped(failure.explain()) } else { Mark::Error(failure.explain()) }),
        }
    }
    if ghost.waiting.is_some() {
        ghost.note(Mark::Waiting);
    }

    if ghost.shown.is_some() || asked == version {
        return;
    }
    if !wanted_here(buffer, &config) {
        ghost.asked = Some(version);
        return;
    }
    if let Err(why) = config.ready() {
        ghost.asked = Some(version);
        ghost.note(Mark::Error(why));
        return;
    }
    let wait = config.delay_ms as f64 / 1000.0 - (now - ghost.changed_at);
    if wait > 0.0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.01)));
        return;
    }
    ghost.asked = Some(version);
    let context = context_at(buffer, &scope);
    let key = ghost::cache_key(&config, &context);
    if let Some(found) = ghost.cache.get(key) {
        if let Some(text) = found {
            ghost.shown = Some(Shown { line: at.0, col: at.1, version, text, tail: tail_at(buffer) });
        }
        ghost.note(Mark::Ready);
        return;
    }
    let (tx, rx) = channel();
    let (worker_config, worker_context, path, repaint) = (config, context.clone(), scope.path.clone(), ui.ctx().clone());
    let started = std::thread::Builder::new().name("ai-completion".into()).spawn(move || {
        let result = ask(&worker_config, &worker_context, path.as_deref());
        let _ = tx.send(result);
        repaint.request_repaint();
    });
    if started.is_ok() {
        ghost.waiting = Some(Waiting { rx, line: at.0, col: at.1, version, key, context });
        ghost.note(Mark::Waiting);
    }
}

/// The next edit: when typing pauses after an edit, asks where the same change belongs next; takes in the answer.
fn next_edit(ui: &Ui, buffer: &crate::text_buffer::TextBuffer, ghost: &mut Ghost, config: &Config, scope: &Scope, version: u64, now: f64) {
    if !config.next_edit || buffer.line_count() > NEXT_EDIT_LINES {
        ghost.next = None;
        ghost.next_waiting = None;
        ghost.snapshot = None;
        return;
    }
    let lines = || (0..buffer.line_count()).map(|i| buffer.line(i).to_string()).collect::<Vec<String>>();
    if ghost.snapshot.is_none() {
        ghost.snapshot = Some(lines());
        ghost.next_checked = Some(version);
        return;
    }
    if let Some(waiting) = ghost.next_waiting.take() {
        match waiting.rx.try_recv() {
            Err(TryRecvError::Empty) => ghost.next_waiting = Some(waiting),
            Err(TryRecvError::Disconnected) => {}
            Ok(found) => {
                if let Some(edit) = found.filter(|_| waiting.version == version) {
                    ghost.next = Some(NextShown { edit, version, jumped: false });
                }
            }
        }
    }
    if ghost.next_checked == Some(version) || now - ghost.changed_at < config.delay_ms as f64 / 1000.0 {
        return;
    }
    ghost.next_checked = Some(version);
    let now_lines = lines();
    let Some(before) = ghost.snapshot.replace(now_lines.clone()) else { return };
    let Some((diff, touched)) = ghost_next::diff_of(&before, &now_lines) else { return };
    if config.ready().is_err() {
        return;
    }
    let (tx, rx) = channel();
    let (config, name, path, repaint) = (config.clone(), scope.name.clone(), scope.path.clone(), ui.ctx().clone());
    let user = ghost_next::message(&name, &diff, &now_lines, buffer.caret_line);
    let started = std::thread::Builder::new().name("ai-next-edit".into()).spawn(move || {
        let found = (|| {
            if path.as_deref().is_some_and(ghost::git_ignores) {
                return None;
            }
            let key = ghost::key_for(config.source);
            let answer = ghost::chat(&config, ghost_next::SYSTEM, &user, key.as_deref()).ok()?;
            if config.source != ghost::Source::Local {
                ghost::add_usage(answer.input_tokens, answer.output_tokens);
            }
            ghost_next::parse(&answer.text, &now_lines, &touched)
        })();
        let _ = tx.send(found);
        repaint.request_repaint();
    });
    if started.is_ok() {
        ghost.next_waiting = Some(NextWaiting { rx, version });
    }
}

/// The request itself, on its own thread: the checks that need to look at the disk, the key, the call, the count.
fn ask(config: &Config, context: &Context, path: Option<&std::path::Path>) -> Result<Answer, Failure> {
    if let Some(path) = path
        && ghost::git_ignores(path)
    {
        return Err(Failure { why: Why::NotAllowed, detail: crate::i18n::tr("Git ignores this file, so none of it is sent anywhere.").to_string() });
    }
    let key = ghost::key_for(config.source);
    let answer = ghost::complete(config, context, key.as_deref())?;
    if config.source != ghost::Source::Local {
        ghost::add_usage(answer.input_tokens, answer.output_tokens);
    }
    Ok(answer)
}

/// Draws the answer after the cursor, in the theme's faint colour. `caret` is the left of the cursor's cell on its
/// row and `row_top` the top of that row; later rows of the layout go on the blank rows below it, in front of
/// `row_left`. Where the rest of the cursor's line follows the grey text, that rest's own drawing is covered and it
/// is drawn again after the grey text, in the text's colour (`active` says the line has the active-line wash and
/// `caret_on` that the caret is showing, which the cover would otherwise hide).
#[allow(clippy::too_many_arguments)]
pub fn paint(ui: &Ui, layout: &Layout, view: Rect, text_left: f32, row_left: f32, caret: Pos2, row_top: f32, cell: Vec2, pad: f32, font: &FontId, active: bool, caret_on: bool) {
    let painter = ui.painter_at(view);
    let faint = crate::theme::text_faint();
    let plain = crate::theme::editor_text();
    let draw = |x: f32, top: f32, row: &Row| {
        let (grey, rest): (String, String) = (row.text.chars().take(row.grey).collect(), row.text.chars().skip(row.grey).collect());
        if !grey.is_empty() {
            painter.text(egui::pos2(x, top + pad), egui::Align2::LEFT_TOP, &grey, font.clone(), faint);
        }
        if !rest.is_empty() {
            painter.text(egui::pos2(x + grey.chars().count() as f32 * cell.x, top + pad), egui::Align2::LEFT_TOP, rest, font.clone(), plain);
        }
    };
    if layout.moves_rest && !layout.rows.is_empty() {
        let cover = Rect::from_min_max(egui::pos2(caret.x, row_top), egui::pos2(view.max.x, row_top + cell.y));
        painter.rect_filled(cover, 0.0, crate::theme::editor_back());
        if active {
            painter.rect_filled(cover, 0.0, crate::theme::active_line());
        }
        if caret_on {
            painter.rect_filled(Rect::from_min_size(egui::pos2(caret.x, row_top), egui::vec2(1.5, cell.y)), 0.0, crate::theme::caret());
        }
    }
    let Some((first, following)) = layout.rows.split_first() else { return };
    draw(caret.x, row_top, first);
    for (index, row) in following.iter().enumerate() {
        let top = row_top + cell.y * (index + 1) as f32;
        if top > view.max.y {
            break;
        }
        draw(row_left, top, row);
    }
    if !following.is_empty() {
        let bottom = (row_top + cell.y * (following.len() + 1) as f32).min(view.max.y);
        painter.vline(text_left, row_top + cell.y..=bottom, egui::Stroke::new(1.0, faint));
    }
}

/// The marker in the margin for a suggested next edit, and the change as a hint after the line. `row_top` is the
/// top of the line's row, `column_zero` where its column 0 is.
#[allow(clippy::too_many_arguments)]
pub fn paint_next(ui: &Ui, ghost: &Ghost, view: Rect, text_left: f32, column_zero: f32, row_top: f32, cell: Vec2, pad: f32, font: &FontId, tab_size: usize, left: usize) {
    let Some(next) = ghost.next.as_ref() else { return };
    let painter = ui.painter_at(view);
    let accent = crate::theme::accent();
    let (x, mid) = (text_left - 4.0, row_top + cell.y / 2.0);
    painter.add(egui::Shape::convex_polygon(vec![egui::pos2(x - cell.x * 0.6, mid - cell.y * 0.25), egui::pos2(x, mid), egui::pos2(x - cell.x * 0.6, mid + cell.y * 0.25)], accent, egui::Stroke::NONE));
    let width = next.edit.old.replace('\t', &" ".repeat(tab_size.max(1))).chars().count();
    let hint = format!("  \u{2192} {}   {}", next.edit.new.trim(), if next.jumped { crate::i18n::tr("Tab makes the change") } else { crate::i18n::tr("Tab goes there") });
    let at = column_zero + (width as f32 - left as f32 + 0.0) * cell.x;
    painter.text(egui::pos2(at.max(text_left), row_top + pad), egui::Align2::LEFT_TOP, hint, font.clone(), accent.gamma_multiply(0.7));
}

#[cfg(test)]
#[path = "ghost_view_tests.rs"]
mod tests;

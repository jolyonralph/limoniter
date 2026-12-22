//! The minimap: the file drawn small at the right of the text, each character a point in its own syntax colour,
//! with marks beside it for the selection, copies of the word, problems and Git changes. The picture is a texture
//! made only when the text, the colours or the part of the file in the map change; every other frame just draws it.
//! Its colours are chosen from its right-click menu (Syntax colours, Plain, or Newest, which tints each line by how
//! recently it changed), and colour tags run over it as a layer of their own in every one of them.
//! (View, Document map; Settings sets how wide it is and how it's coloured.)

use crate::highlight::ColouredLine;
use crate::text_buffer::{TextBuffer, next_visual};
use crate::theme;
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// The bright, warm orange the newest lines are tinted towards in Newest; it reads on light and dark maps alike.
const WARM: Color32 = Color32::from_rgb(255, 130, 20);

/// How tall a line is in the map, in points.
pub const LINE_H: f32 = 2.0;

/// The widths the map can have, in points.
pub const WIDTHS: std::ops::RangeInclusive<usize> = 60..=240;

/// How long the text must have stayed as it is before its colours are worked out again.
const PAUSE: Duration = Duration::from_millis(350);

/// Files longer than this aren't coloured in the map: working out all their colours takes too long.
const MOST_COLOURED_LINES: usize = 60_000;

/// How the map is coloured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Each character in its syntax colour.
    #[default]
    Syntax,
    /// The shapes of the text in one dim colour.
    Plain,
    /// The shapes of the text, each line tinted by how recently it changed.
    Newest,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Syntax, Mode::Plain, Mode::Newest];

    /// What it's called in the menus.
    pub fn label(self) -> String {
        match self {
            Mode::Syntax => crate::i18n::tr("Syntax colours"),
            Mode::Plain => crate::i18n::tr("Plain"),
            Mode::Newest => crate::i18n::tr("Newest"),
        }
        .to_string()
    }

    /// The word it's kept as in the settings.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Syntax => "syntax",
            Mode::Plain => "plain",
            Mode::Newest => "newest",
        }
    }

    pub fn from_word(word: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.word() == word)
    }
}

/// Where a line's age comes from, for the hover text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Edited in this session.
    Edited,
    /// Last changed in a commit: its short hash and the author.
    Commit(String, String),
}

/// What git blame said about a file: when each line last changed (milliseconds since 1970), by whom, and the text
/// of the lines it was run on, so they can be lined up with the document if that's changed since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blamed {
    pub lines: Vec<(u64, String, String)>,
    pub text: Vec<String>,
}

/// Reads `git blame --line-porcelain` into each line's time, commit and author.
pub fn parse_blame(said: &str) -> Blamed {
    let mut out = Blamed::default();
    let (mut when, mut hash, mut author) = (0u64, String::new(), String::new());
    for line in said.lines() {
        if let Some(text) = line.strip_prefix('\t') {
            // Lines not yet committed have a hash of noughts: they count as now.
            let when = if hash.chars().all(|c| c == '0') { crate::line_store::now_ms() } else { when };
            out.lines.push((when, hash.chars().take(7).collect(), author.clone()));
            out.text.push(text.to_string());
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "author" => author = value.to_string(),
            "author-time" => when = value.trim().parse::<u64>().map_or(0, |t| t * 1000),
            hash_like if hash_like.len() == 40 && hash_like.chars().all(|c| c.is_ascii_hexdigit()) => {
                hash = hash_like.to_string();
            }
            _ => {}
        }
    }
    out
}

/// For each line of `now`, the line of `then` it came from, if it can be told.
fn line_up(then: &[String], now: &[std::sync::Arc<str>]) -> Vec<Option<usize>> {
    if then.len() == now.len() {
        return (0..now.len()).map(Some).collect();
    }
    use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};
    let old: Vec<&str> = then.iter().map(String::as_str).collect();
    let new: Vec<&str> = now.iter().map(AsRef::as_ref).collect();
    let mut out = vec![None; new.len()];
    let deadline = Some(Instant::now() + Duration::from_millis(40));
    for op in capture_diff_slices_deadline(Algorithm::Myers, &old, &new, deadline) {
        if let DiffOp::Equal { old_index, new_index, len } = op {
            for k in 0..len {
                out[new_index + k] = Some(old_index + k);
            }
        }
    }
    out
}

/// Each line's last change: from this session's edits if it has been edited, else from git, else not known.
pub fn line_ages(buffer: &TextBuffer, blamed: Option<&Blamed>) -> Vec<Option<(u64, Origin)>> {
    let times = buffer.change_times();
    let from_git = blamed.map(|b| line_up(&b.text, &buffer.all_lines()));
    (0..buffer.line_count())
        .map(|line| {
            if let Some(when) = times.get(&line) {
                return Some((*when, Origin::Edited));
            }
            let (blamed, from) = (blamed?, from_git.as_ref()?);
            let (when, hash, author) = blamed.lines.get((*from.get(line)?)?)?;
            Some((*when, Origin::Commit(hash.clone(), author.clone())))
        })
        .collect()
}

/// How far from the plain colour to the warm one each line is tinted: 1.0 for the newest, 0.0 for the oldest, on a log
/// scale so today's edits stand out from a file's whole history. None where nothing is known about any line.
pub fn heat(ages: &[Option<(u64, Origin)>], now: u64) -> Option<Vec<f32>> {
    let age = |when: u64| (now.saturating_sub(when) as f64 / 1000.0 + 1.0).ln();
    let oldest = ages.iter().flatten().map(|(w, _)| age(*w)).fold(0.0, f64::max);
    if ages.iter().flatten().count() == 0 || oldest <= 0.0 {
        return None;
    }
    Some(ages.iter().map(|a| a.as_ref().map_or(0.0, |(w, _)| (1.0 - age(*w) / oldest).clamp(0.0, 1.0) as f32)).collect())
}

/// The colour of a line `heat` of the way from the plain colour to the warm one.
pub fn tint(plain: Color32, warm: Color32, heat: f32) -> Color32 {
    plain.lerp_to_gamma(warm, heat * heat.sqrt())
}

/// "3 min ago", for the hover text.
fn ago(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    match seconds {
        0..=44 => crate::i18n::tr("just now").to_string(),
        45..=3_599 => crate::i18n::tf!("{n} min ago", n = ((seconds + 30) / 60).max(1)),
        3_600..=86_399 => crate::i18n::tf!("{n} h ago", n = seconds / 3_600),
        _ => crate::i18n::tf!("{n} days ago", n = seconds / 86_400),
    }
}

/// What the hover says about a line in Newest.
pub fn age_text(line: usize, age: &(u64, Origin), now: u64) -> String {
    let number = line + 1;
    match &age.1 {
        Origin::Edited => crate::i18n::tf!("Line {number}: changed {when}", when = ago(age.0, now)),
        Origin::Commit(hash, author) => {
            let date = chrono::DateTime::from_timestamp((age.0 / 1000) as i64, 0).map(|t| t.format("%-d %B %Y").to_string()).unwrap_or_default();
            if author.is_empty() { crate::i18n::tf!("Line {number}: changed on {date} ({hash})") } else { crate::i18n::tf!("Line {number}: changed on {date} ({hash}, {author})") }
        }
    }
}

/// A background `git blame` of the file, run when Newest is first shown and again after a save.
#[derive(Default)]
struct BlameJob {
    /// The saved version of the text it was started for.
    for_saved: Option<u64>,
    job: Option<Receiver<Option<Blamed>>>,
    pub done: Option<std::sync::Arc<Blamed>>,
    /// How many answers have come in, so the picture knows to be made again.
    count: u64,
}

/// What the picture was made from; when any of it differs, it's made again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    version: u64,
    coloured: u64,
    first: usize,
    rows: usize,
    width: usize,
    scheme: String,
    mode: Mode,
    /// In Newest: the minute, and how many blames have come in.
    ages: (u64, u64),
}

/// A document's map: its picture, and the colours of every line of it, worked out in the background.
#[derive(Default)]
pub struct Cache {
    texture: Option<TextureHandle>,
    key: Option<Key>,
    /// The colour of each line, and the version of the text they're for.
    colours: Option<(u64, Arc<Vec<ColouredLine>>)>,
    job: Option<(u64, Receiver<Vec<ColouredLine>>)>,
    /// When the text last changed, and to what version.
    changed: Option<(u64, Instant)>,
    blame: BlameJob,
    /// Each line's age as the picture was last made, for the hover text.
    pub ages: Vec<Option<(u64, Origin)>>,
    /// How many times the picture has been made, for the tests.
    pub made: usize,
}

impl Cache {
    /// Takes in what the background job has finished, and starts one if the text has stood still since its colours were
    /// last worked out.
    fn keep_colours_up_to_date(&mut self, ctx: &egui::Context, buffer: &TextBuffer, syntax: Option<usize>) {
        if let Some((version, receive)) = &self.job
            && let Ok(found) = receive.try_recv()
        {
            self.colours = Some((*version, Arc::new(found)));
            self.job = None;
        }
        let version = buffer.version();
        let current = self.colours.as_ref().is_some_and(|(v, _)| *v == version) || self.job.as_ref().is_some_and(|(v, _)| *v == version);
        let Some(syntax) = syntax else { return };
        if current || buffer.line_count() > MOST_COLOURED_LINES || self.job.is_some() {
            return;
        }
        let Some(engine) = crate::highlight::engine() else { return };
        let now = Instant::now();
        let since = match self.changed {
            Some((v, when)) if v == version => when,
            _ => {
                self.changed = Some((version, now));
                now
            }
        };
        // The first time, at once; after that, once typing has stopped.
        if self.colours.is_some() && now.duration_since(since) < PAUSE {
            ctx.request_repaint_after(PAUSE);
            return;
        }
        let lines = buffer.all_lines();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.regions_of(syntax, &lines))).unwrap_or_default();
            let _ = send.send(found);
        });
        self.job = Some((version, receive));
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

impl Cache {
    /// Starts git blame on the file, in the background, if Newest needs it and it hasn't been done since the last save.
    fn keep_blame_up_to_date(&mut self, buffer: &TextBuffer) {
        if let Some(receive) = &self.blame.job
            && let Ok(found) = receive.try_recv()
        {
            self.blame.job = None;
            self.blame.done = found.map(std::sync::Arc::new);
            self.blame.count += 1;
        }
        let saved = buffer.saved_at();
        if self.blame.job.is_some() || self.blame.for_saved == Some(saved) {
            return;
        }
        let Some((root, relative)) = buffer.blame_target.clone() else { return };
        self.blame.for_saved = Some(saved);
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let found = crate::git::run(&root, &["blame", "--line-porcelain", "--", &relative]).ok().map(|said| parse_blame(&said));
            let _ = send.send(found);
        });
        self.blame.job = Some(receive);
    }
}

/// The colour of each visual column of a line (None where it's blank), up to `width` columns.
fn line_columns(text: &str, coloured: Option<&ColouredLine>, width: usize, plain: Color32) -> Vec<Option<Color32>> {
    let mut out = Vec::with_capacity(width);
    // The line's spans are lengths in characters, each with its colour.
    let mut spans = coloured.map_or([].iter(), |line| line.spans.iter()).peekable();
    let mut left_in_span = spans.peek().map_or(usize::MAX, |s| s.0);
    let mut colour = spans.peek().map_or(plain, |s| s.1);
    let mut column = 0usize;
    for c in text.chars() {
        while left_in_span == 0 {
            spans.next();
            match spans.peek() {
                Some(s) => (left_in_span, colour) = (s.0, s.1),
                None => (left_in_span, colour) = (usize::MAX, plain),
            }
        }
        left_in_span = left_in_span.saturating_sub(1);
        let next = next_visual(column, c);
        if column >= width {
            break;
        }
        for _ in column..next.min(width) {
            out.push(if c.is_whitespace() { None } else { Some(colour) });
        }
        column = next;
    }
    out
}

/// Makes the picture of `rows` lines from `first`, `width` points wide.
fn make_image(buffer: &TextBuffer, colours: Option<&[ColouredLine]>, tints: Option<&[Color32]>, first: usize, rows: usize, width: usize) -> ColorImage {
    let plain = theme::map_text();
    let mut image = ColorImage::filled([width, rows * LINE_H as usize], Color32::TRANSPARENT);
    for i in 0..rows.min(buffer.line_count().saturating_sub(first)) {
        let line = first + i;
        let text = buffer.line(line);
        let coloured = colours.and_then(|c| c.get(line));
        let plain = tints.and_then(|t| t.get(line)).copied().unwrap_or(plain);
        for (x, colour) in line_columns(&text, coloured, width, plain).into_iter().enumerate() {
            let Some(colour) = colour else { continue };
            // Strong on the first of its two rows and fainter on the second, so lines are told apart.
            image.pixels[2 * i * width + x] = Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), 235);
            image.pixels[(2 * i + 1) * width + x] = Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), 120);
        }
    }
    image
}

/// What the map shows in a frame: which lines it starts at, how many fit, and where its rectangle is.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub rect: Rect,
    pub first: usize,
    pub rows: usize,
}

impl Window {
    /// The y of the top of a line in the map.
    pub fn y_of(&self, line: usize) -> f32 {
        self.rect.min.y + (line as f32 - self.first as f32) * LINE_H
    }
}

/// Draws the map's picture, making it again if what it's made from has changed.
pub fn paint_picture(ui: &egui::Ui, cache: &mut Cache, buffer: &TextBuffer, syntax: Option<usize>, window: Window, mode: Mode) {
    cache.keep_colours_up_to_date(ui.ctx(), buffer, if mode == Mode::Syntax { syntax } else { None });
    let newest = mode == Mode::Newest;
    if newest {
        cache.keep_blame_up_to_date(buffer);
        // The warmth fades as time passes, so the picture is made again each minute.
        ui.ctx().request_repaint_after(Duration::from_secs(30));
    }
    let now = crate::line_store::now_ms();
    let width = (window.rect.width() as usize).max(1);
    let ages_key = if newest { (now / 60_000, cache.blame.count) } else { (0, 0) };
    let key = Key { version: buffer.version(), coloured: cache.colours.as_ref().map_or(0, |(v, _)| *v + 1), first: window.first, rows: window.rows, width, scheme: theme::syntax_scheme(), mode, ages: ages_key };
    if cache.key.as_ref() != Some(&key) || cache.texture.is_none() {
        // The colours are of another text if lines have been added or taken out since: left out until they're redone.
        let usable = cache.colours.as_ref().filter(|(_, lines)| lines.len() == buffer.line_count()).map(|(_, lines)| lines.clone());
        let colours = if mode == Mode::Syntax { usable.as_deref().map(Vec::as_slice) } else { None };
        let tints = if newest {
            cache.ages = line_ages(buffer, cache.blame.done.as_deref());
            heat(&cache.ages, now).map(|h| h.into_iter().map(|h| tint(theme::map_text(), WARM, h)).collect::<Vec<_>>())
        } else {
            cache.ages.clear();
            None
        };
        let image = make_image(buffer, colours, tints.as_deref(), window.first, window.rows, width);
        match &mut cache.texture {
            Some(texture) => texture.set(image, TextureOptions::NEAREST),
            None => cache.texture = Some(ui.ctx().load_texture("minimap", image, TextureOptions::NEAREST)),
        }
        cache.key = Some(key);
        cache.made += 1;
    }
    if let Some(texture) = &cache.texture {
        let height = (window.rows as f32 * LINE_H).min(window.rect.height());
        let shown = Rect::from_min_size(window.rect.min, egui::vec2(width as f32, height));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, height / (window.rows as f32 * LINE_H)));
        ui.painter_at(window.rect).image(texture.id(), shown, uv, Color32::WHITE);
    }
}

/// The tagged sections in the part of the file shown, as rectangles across the map with their tag's colour number.
/// They don't depend on how the map is coloured.
pub fn tag_bands(buffer: &TextBuffer, window: Window) -> Vec<(Rect, u8)> {
    let shown_end = window.first + window.rows;
    buffer
        .tags()
        .into_iter()
        .filter(|(first, last, _)| *last >= window.first && *first < shown_end)
        .map(|(first, last, colour)| {
            let y1 = window.y_of(first.max(window.first));
            let y2 = window.y_of((last + 1).min(shown_end)).max(y1 + 3.0);
            (Rect::from_min_max(pos2(window.rect.min.x, y1), pos2(window.rect.max.x, y2)), colour)
        })
        .collect()
}

/// Draws the colour tags over the picture, as a layer of their own: they show the same in every colouring.
pub fn paint_tags(ui: &egui::Ui, buffer: &TextBuffer, window: Window) {
    let painter = ui.painter_at(window.rect);
    for (rect, colour) in tag_bands(buffer, window) {
        painter.rect_filled(rect, 0.0, crate::own_tags::colour(colour).gamma_multiply(0.45));
    }
}

/// The marks beside the picture: Git's changes down the left edge, the selection as a faint band across, problems and
/// copies of the word down the right.
pub fn paint_marks(ui: &egui::Ui, buffer: &TextBuffer, window: Window, copies: &[usize]) {
    let painter = ui.painter_at(window.rect);
    let (left, right) = (window.rect.min.x, window.rect.max.x);
    let last = (window.first + window.rows).min(buffer.line_count());
    // The selection (or the cursor's line).
    let (from, to) = if buffer.has_selection() { (buffer.caret_line.min(buffer.anchor_line), buffer.caret_line.max(buffer.anchor_line)) } else { (buffer.caret_line, buffer.caret_line) };
    let strength = if buffer.has_selection() { 0.5 } else { 0.25 };
    for line in from.max(window.first)..=to.min(last.saturating_sub(1)) {
        let y = window.y_of(line);
        painter.rect_filled(Rect::from_min_max(pos2(left, y), pos2(right, y + LINE_H)), 0.0, theme::selection().gamma_multiply(strength));
    }
    if let Some(marks) = buffer.git_marks.as_ref() {
        for line in window.first..last {
            if let Some(Some(mark)) = marks.get(line) {
                let colour = match mark {
                    crate::git::Mark::Added => theme::git_added(),
                    crate::git::Mark::Changed => theme::git_changed(),
                    _ => theme::git_deleted(),
                };
                let y = window.y_of(line);
                painter.rect_filled(Rect::from_min_max(pos2(left, y), pos2(left + 3.0, y + LINE_H.max(2.0))), 0.0, colour);
            }
        }
    }
    let problem_lines = problem_lines(buffer, window.first, last);
    for line in problem_lines {
        let y = window.y_of(line);
        painter.rect_filled(Rect::from_min_max(pos2(right - 12.0, y), pos2(right - 7.0, y + LINE_H)), 0.0, theme::problem_mark());
    }
    for i in copies {
        let y = window.y_of(window.first + i);
        painter.rect_filled(Rect::from_min_max(pos2(right - 6.0, y), pos2(right - 1.0, y + LINE_H)), 0.0, theme::caret());
    }
}

/// The lines in a stretch that have a problem: a language server's, the last build's, or the assembler's.
pub fn problem_lines(buffer: &TextBuffer, first: usize, last: usize) -> Vec<usize> {
    let mut lines: Vec<usize> = Vec::new();
    if let Some(intel) = buffer.intel.as_ref() {
        lines.extend(intel.diagnostics.iter().chain(&intel.build_problems).map(|(line, _)| *line).filter(|l| *l >= first && *l < last));
    }
    if let Some(code) = buffer.code.as_ref() {
        lines.extend((first..last).filter(|line| code.problem_at(*line).is_some()));
    }
    lines.sort_unstable();
    lines.dedup();
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn a_lines_columns_take_the_colour_of_their_span_and_leave_blanks_clear() {
        let red = Color32::RED;
        let blue = Color32::BLUE;
        let mut line = ColouredLine::default();
        line.spans = vec![(3, red), (4, blue)];
        let columns = line_columns("ab \tcd", Some(&line), 20, Color32::GRAY);
        assert_eq!(columns[0], Some(red));
        assert_eq!(columns[2], None, "a space");
        let tab = crate::text_buffer::visual_len("ab \t");
        assert_eq!(columns.len(), crate::text_buffer::visual_len("ab \tcd"));
        assert_eq!(columns[tab], Some(blue), "c comes after the tab and is in the second span");
        assert!(line_columns("abcdefgh", None, 3, Color32::GRAY).len() <= 3, "no wider than the map");
    }

    #[test]
    fn the_picture_has_a_pixel_for_each_character_and_a_blank_for_each_space() {
        let mut b = TextBuffer::default();
        b.set_content(vec!["ab cd".into(), "".into(), "x".into()]);
        let image = make_image(&b, None, None, 0, 4, 10);
        assert_eq!(image.size, [10, 8]);
        let at = |x: usize, y: usize| image.pixels[y * 10 + x];
        assert_ne!(at(0, 0), Color32::TRANSPARENT);
        assert_eq!(at(2, 0), Color32::TRANSPARENT);
        assert_ne!(at(3, 1), Color32::TRANSPARENT, "the second row of the line is fainter, not empty");
        assert_eq!(at(0, 2), Color32::TRANSPARENT, "an empty line");
        assert_ne!(at(0, 4), Color32::TRANSPARENT);
        assert_eq!(at(0, 6), Color32::TRANSPARENT, "past the end of the file");
    }

    const BLAME: &str = "1111111111111111111111111111111111111111 1 1 2\nauthor Ann\nauthor-time 1000000\nsummary one\n\tfirst\n1111111111111111111111111111111111111111 2 2\nauthor Ann\nauthor-time 1000000\n\tsecond\n2222222222222222222222222222222222222222 3 3 1\nauthor Bob\nauthor-time 2000000\n\tthird\n";

    fn blamed_buffer(lines: &[&str]) -> TextBuffer {
        let mut b = TextBuffer::default();
        b.set_content(lines.iter().map(|l| l.to_string()).collect());
        b
    }

    #[test]
    fn blame_is_read_into_times_commits_and_authors() {
        let blamed = parse_blame(BLAME);
        assert_eq!(blamed.text, ["first", "second", "third"]);
        assert_eq!(blamed.lines[0], (1_000_000_000, "1111111".to_string(), "Ann".to_string()));
        assert_eq!(blamed.lines[2], (2_000_000_000, "2222222".to_string(), "Bob".to_string()));
        let new = parse_blame("0000000000000000000000000000000000000000 1 1 1\nauthor Not Committed Yet\nauthor-time 5\n\tx\n");
        assert!(new.lines[0].0 > 1_700_000_000_000, "lines not yet committed count as now");
    }

    #[test]
    fn ages_follow_edits_and_lines_moving_above_them() {
        let blamed = parse_blame(BLAME);
        let mut b = blamed_buffer(&["first", "second", "third"]);
        let ages = line_ages(&b, Some(&blamed));
        assert_eq!(ages[2].as_ref().unwrap().1, Origin::Commit("2222222".into(), "Bob".into()));
        b.move_caret(0, 0, false);
        b.new_line();
        b.move_caret(0, 0, false);
        b.type_text("added");
        let ages = line_ages(&b, Some(&blamed));
        assert_eq!(ages.len(), 4);
        assert_eq!(ages[0].as_ref().unwrap().1, Origin::Edited, "the new line is the newest");
        assert_eq!(ages[3].as_ref().unwrap().1, Origin::Commit("2222222".into(), "Bob".into()), "an old line is still matched with its commit after lines were added above it");
        let no_git = line_ages(&blamed_buffer(&["a", "b"]), None);
        assert!(no_git.iter().all(Option::is_none));
        assert!(heat(&no_git, 10_000).is_none(), "no edits and no Git looks plain");
    }

    #[test]
    fn heat_is_warmest_for_the_newest_and_log_scaled() {
        let now = 1_000_000_000_000;
        let day = 86_400_000;
        let ages = vec![Some((now - 400 * day, Origin::Edited)), Some((now - 2 * day, Origin::Edited)), Some((now - 60_000, Origin::Edited)), None];
        let h = heat(&ages, now).unwrap();
        assert_eq!(h[0], 0.0);
        assert!(h[1] > h[0] && h[2] > h[1]);
        assert!(h[1] > 0.25, "two days ago is well above a year ago on a log scale: {}", h[1]);
        assert_eq!(h[3], 0.0, "unknown lines take the oldest colour");
        assert_eq!(tint(Color32::GRAY, Color32::RED, 0.0), Color32::GRAY);
        assert_eq!(tint(Color32::GRAY, Color32::RED, 1.0), Color32::RED);
    }

    #[test]
    fn plain_and_newest_pictures_differ_from_syntax_and_tags_are_not_in_them() {
        let mut b = blamed_buffer(&["let x = 1;", "let y = 2;"]);
        let mut line = ColouredLine::default();
        line.spans = vec![(3, Color32::RED), (7, Color32::BLUE)];
        let coloured = vec![line.clone(), line];
        let syntax = make_image(&b, Some(&coloured), None, 0, 2, 20);
        let plain = make_image(&b, None, None, 0, 2, 20);
        let tints = [Color32::YELLOW, theme::map_text()];
        let newest = make_image(&b, None, Some(&tints), 0, 2, 20);
        assert_ne!(syntax.pixels, plain.pixels);
        assert_ne!(plain.pixels, newest.pixels);
        assert_eq!(newest.pixels[0].a(), plain.pixels[0].a(), "the shapes are kept");
        b.tag_lines(0, 1, 1);
        assert_eq!(make_image(&b, None, None, 0, 2, 20).pixels, plain.pixels, "tags are a layer of their own, not in the picture");
    }

    #[test]
    fn the_hover_text_says_how_long_ago_or_on_what_date() {
        let now = 1_700_000_000_000;
        assert_eq!(age_text(119, &(now - 180_000, Origin::Edited), now), "Line 120: changed 3 min ago");
        let text = age_text(0, &(1_741_046_400_000, Origin::Commit("abc1234".into(), "Ann".into())), now);
        assert!(text.contains("on 4 March 2025 (abc1234, Ann)") || text.contains("on 3 March 2025 (abc1234, Ann)"), "{text}");
    }

    #[test]
    fn git_blame_is_run_in_the_background_on_a_real_repository() {
        let folder = std::env::temp_dir().join(format!("limoniter-mapmodes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        if crate::git::run(&folder, &["init", "-q"]).is_err() {
            return;
        }
        std::fs::write(folder.join("a.txt"), "one\ntwo\n").unwrap();
        let ok = crate::git::run(&folder, &["add", "a.txt"]).is_ok() && crate::git::run(&folder, &["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "-m", "first"]).is_ok();
        if ok {
            let mut b = blamed_buffer(&["one", "two"]);
            b.blame_target = Some((folder.clone(), "a.txt".to_string()));
            let mut cache = Cache::default();
            cache.keep_blame_up_to_date(&b);
            let start = Instant::now();
            while cache.blame.done.is_none() && start.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(20));
                cache.keep_blame_up_to_date(&b);
            }
            let ages = line_ages(&b, cache.blame.done.as_deref());
            assert!(matches!(ages[0], Some((_, Origin::Commit(..)))), "the blame came in and dated the lines");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}

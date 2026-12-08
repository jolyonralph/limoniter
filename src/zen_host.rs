//! Distraction-free writing and typewriter scrolling: the window's side. Full screen with the menus, ribbon, tabs,
//! panels and status bar gone, and the text in a column of a chosen width on the page of the theme. Esc (or
//! Ctrl+K Z again) brings everything back as it was, since nothing but what's drawn is changed. Typewriter scrolling
//! keeps the line being written at a fixed height (the middle, or a third of the way down).
//!
//! The choices are kept in `writing.txt` beside the settings, in a file of their own (see `words_host`).

use super::*;
use crate::views::Focus;
use std::sync::RwLock;

pub use super::words_host::Switch;

/// The columns offered for the text: from a narrow measure to a wide one.
pub const WIDTHS: std::ops::RangeInclusive<usize> = 30..=140;
const DEFAULT_WIDTH: usize = 66;
/// How long after the mouse last moved the foot of the page stays, in seconds.
const FOOT_SECONDS: f64 = 2.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// How wide the column is, in characters.
    pub width: usize,
    pub focus: Focus,
    /// Typewriter scrolling while in distraction-free writing, and in ordinary editing.
    pub zen_typewriter: bool,
    pub typewriter: bool,
    /// The typewriter line a third of the way down rather than in the middle.
    pub third: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { width: DEFAULT_WIDTH, focus: Focus::Off, zen_typewriter: true, typewriter: false, third: false }
    }
}

impl Options {
    fn from_text(text: &str) -> Self {
        let mut o = Options::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let (key, value) = (key.trim(), value.trim());
            let flag = value.parse::<bool>().ok();
            match key {
                "width" => o.width = value.parse().ok().filter(|w| WIDTHS.contains(w)).unwrap_or(o.width),
                "focus" => {
                    o.focus = match value {
                        "paragraph" => Focus::Paragraph,
                        "sentence" => Focus::Sentence,
                        _ => Focus::Off,
                    }
                }
                "zen_typewriter" => o.zen_typewriter = flag.unwrap_or(o.zen_typewriter),
                "typewriter" => o.typewriter = flag.unwrap_or(o.typewriter),
                "third" => o.third = flag.unwrap_or(o.third),
                _ => {}
            }
        }
        o
    }

    fn to_text(self) -> String {
        let focus = match self.focus {
            Focus::Off => "off",
            Focus::Paragraph => "paragraph",
            Focus::Sentence => "sentence",
        };
        format!("width={}\nfocus={focus}\nzen_typewriter={}\ntypewriter={}\nthird={}\n", self.width, self.zen_typewriter, self.typewriter, self.third)
    }

    /// Where the typewriter line is kept, as a share of the view's height.
    fn fraction(self) -> f32 {
        if self.third { 1.0 / 3.0 } else { 0.5 }
    }
}

fn settings_file() -> Option<std::path::PathBuf> {
    crate::settings::data_folder().map(|dir| dir.join("writing.txt"))
}

static OPTIONS: RwLock<Option<Options>> = RwLock::new(None);

/// The writing options, read from the settings folder the first time they're asked for (never in tests).
pub fn options() -> Options {
    if let Some(known) = OPTIONS.read().ok().and_then(|o| *o) {
        return known;
    }
    let read = if cfg!(test) { None } else { settings_file().and_then(|f| std::fs::read_to_string(f).ok()) };
    let options = read.map(|t| Options::from_text(&t)).unwrap_or_default();
    remember(options);
    options
}

fn remember(options: Options) {
    if let Ok(mut kept) = OPTIONS.write() {
        *kept = Some(options);
    }
}

fn set_options(options: Options) {
    remember(options);
    if !cfg!(test)
        && let Some(file) = settings_file()
    {
        let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
        let _ = std::fs::write(file, options.to_text());
    }
}

pub fn switch_on(switch: Switch) -> bool {
    let o = options();
    match switch {
        Switch::Typewriter => o.typewriter,
        Switch::TypewriterThird => o.third,
        Switch::ZenTypewriter => o.zen_typewriter,
        Switch::FocusParagraph => o.focus == Focus::Paragraph,
        Switch::FocusSentence => o.focus == Focus::Sentence,
        _ => false,
    }
}

pub fn toggle(switch: Switch) {
    let mut o = options();
    match switch {
        Switch::Typewriter => o.typewriter = !o.typewriter,
        Switch::TypewriterThird => o.third = !o.third,
        Switch::ZenTypewriter => o.zen_typewriter = !o.zen_typewriter,
        Switch::FocusParagraph => o.focus = if o.focus == Focus::Paragraph { Focus::Off } else { Focus::Paragraph },
        Switch::FocusSentence => o.focus = if o.focus == Focus::Sentence { Focus::Off } else { Focus::Sentence },
        _ => return,
    }
    set_options(o);
}

/// The view's options as distraction-free writing shows the text: no margins, numbers, maps or marks of code, the
/// lines wrapped, and a little more room between them. Only the way it's drawn changes, never a setting.
pub fn zen_view(mut view: ViewOptions) -> ViewOptions {
    let o = options();
    view.ruler = false;
    view.line_numbers = false;
    view.active_line = false;
    view.active_col = false;
    view.document_map = false;
    view.bookmark_gutter = false;
    view.fold_lines = false;
    view.line_change = false;
    view.word_wrap = true;
    view.column_markers = false;
    view.breadcrumbs = false;
    view.sticky_scroll = false;
    view.indent_guides = false;
    view.problems_at_line_end = false;
    view.colour_swatches = false;
    view.highlight_selected = false;
    view.highlight_word = false;
    view.whitespace = false;
    view.line_endings = false;
    view.complete_words = false;
    view.line_spacing = view.line_spacing.max(1.4);
    view.typewriter = o.zen_typewriter.then(|| o.fraction());
    view.focus = o.focus;
    view
}

/// The view's options with typewriter scrolling, if it's on for ordinary editing.
pub fn editing_view(mut view: ViewOptions) -> ViewOptions {
    let o = options();
    view.typewriter = o.typewriter.then(|| o.fraction());
    view
}

/// How wide the area for the text is, in pixels, for the column's width in characters: the characters, the
/// room to the left of them, and the scroll bar.
pub fn column_pixels(cell_x: f32, chars: usize) -> f32 {
    (chars as f32 + 1.0) * cell_x + 14.0
}

/// The part of the text that's at full strength while writing: the paragraph the caret's in, or its sentence. From
/// and to are places, a line and a column of characters, to not included. `None` if the text is empty.
pub fn focus_range(line_at: &dyn Fn(usize) -> String, count: usize, caret: (usize, usize), sentence: bool, markdown: bool) -> Option<((usize, usize), (usize, usize))> {
    if count == 0 {
        return None;
    }
    const MOST_LINES: usize = 300;
    let caret = (caret.0.min(count - 1), caret.1);
    let blank = |i: usize| line_at(i).trim().is_empty();
    if blank(caret.0) {
        return Some(((caret.0, 0), (caret.0, usize::MAX)));
    }
    let (mut first, mut last) = (caret.0, caret.0);
    while first > 0 && caret.0 - first < MOST_LINES && !blank(first - 1) {
        first -= 1;
    }
    while last + 1 < count && last - caret.0 < MOST_LINES && !blank(last + 1) {
        last += 1;
    }
    if !sentence {
        return Some(((first, 0), (last, usize::MAX)));
    }
    let lines: Vec<String> = (first..=last).map(line_at).collect();
    let report = crate::readability::analyse(&lines, first, 0, markdown);
    // The last sentence that starts at or before the caret, else the first one.
    let found = report.list.iter().rev().find(|s| s.from <= caret).or(report.list.first());
    Some(match found {
        Some(s) => (s.from, s.to.max(caret)),
        None => ((first, 0), (last, usize::MAX)),
    })
}

/// What distraction-free writing keeps, while it's on.
#[derive(Default)]
pub struct Zen {
    pub active: bool,
    /// Whether the window was full screen already, so leaving doesn't take it out of full screen.
    was_full_screen: bool,
    /// When the mouse last moved, for the foot of the page; infinite to show it always (for a picture).
    last_move: f64,
    words: Option<(u64, u64, usize)>,
}

impl Limoniter {
    /// Whether the file in front is one that distraction-free writing can show: text, not a picture or a table.
    fn zen_can_show(&self) -> bool {
        let Some(doc) = self.docs.get(self.active) else { return false };
        !doc.hex_mode && !doc.placeholder && doc.table.is_none() && doc.paint.is_none() && doc.tracker.is_none() && doc.chip.is_none() && doc.picture.is_none() && doc.browser.is_none() && doc.data.is_none() && doc.game.is_none() && doc.compare.is_none() && doc.merge.is_none() && !self.notebook_shown(self.active)
    }

    /// Distraction-free writing on, or off again.
    pub(super) fn zen_toggle(&mut self) {
        if self.zen.active {
            self.zen_leave();
            return;
        }
        if !self.zen_can_show() {
            return;
        }
        self.zen.active = true;
        self.zen.was_full_screen = self.full_screen;
        self.zen.last_move = 0.0;
        self.zen_full_screen(true);
        self.pending_focus = true;
    }

    fn zen_leave(&mut self) {
        self.zen.active = false;
        let keep = self.zen.was_full_screen;
        self.zen_full_screen(keep);
        self.pending_focus = true;
    }

    /// Full screen to the state wanted (not in a picture, which keeps its size).
    fn zen_full_screen(&mut self, on: bool) {
        self.full_screen = on;
        if self.screenshot.is_none()
            && let Some(ctx) = &self.waker
        {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
        }
    }

    /// Ctrl+K, then Z, and Esc: called from `shortcuts`, before the keys of the Ctrl+K Ctrl+D chord are looked at.
    /// Returns whether a key was used.
    pub(super) fn zen_keys(&mut self, ctx: &Context, in_editor: bool) -> bool {
        let now = ctx.input(|i| i.time);
        if in_editor && self.chord_started.is_some_and(|started| now - started < 3.0) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Z)) {
            // The letter itself would be typed otherwise.
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case("z"))));
            self.chord_started = None;
            self.zen_toggle();
            return true;
        }
        use crate::manuscript_board::Mode;
        // Ctrl+K B and Ctrl+K L: the manuscript's corkboard and outline.
        if in_editor && self.chord_started.is_some_and(|started| now - started < 3.0) && self.manuscript.book.is_some() {
            for (key, text, mode) in [(Key::B, "b", Mode::Corkboard), (Key::L, "l", Mode::Outline)] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case(text))));
                    self.chord_started = None;
                    self.manuscript_panel_act(crate::manuscript_panel::Act::Board(mode));
                    return true;
                }
            }
        }
        if self.zen.active && matches!(self.dialog, Dialog::None) && !self.find.open && self.docs[self.active].text_state.completion.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.zen_leave();
            return true;
        }
        false
    }

    /// The text of the file in front is counted, again only when it changes.
    fn zen_words(&mut self) -> usize {
        let doc = &self.docs[self.active];
        let (id, version) = (doc.id, doc.text.version());
        if let Some((i, v, n)) = self.zen.words
            && (i, v) == (id, version)
        {
            return n;
        }
        let n = crate::readability::count_words((0..doc.text.line_count()).map(|i| doc.text.format.readable_text(&doc.text.line(i))));
        self.zen.words = Some((id, version, n));
        n
    }

    /// The foot of the page: the word count and the few choices, there while the mouse has moved lately.
    pub(super) fn zen_foot(&mut self, ctx: &Context) {
        if !self.zen.active {
            return;
        }
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| i.pointer.delta().length() > 0.0) {
            self.zen.last_move = now;
        }
        let words = self.zen_words();
        let mut o = options();
        let before = o;
        let mut leave = false;
        let area = egui::Area::new(egui::Id::unique("zen-foot")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -10.0]);
        let shown = now - self.zen.last_move < FOOT_SECONDS;
        let hovered = ctx.memory(|m| m.area_rect(egui::Id::unique("zen-foot"))).is_some_and(|rect| ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| rect.contains(p)));
        if !(shown || hovered) {
            return;
        }
        let response = area.show(ctx, |ui| {
            egui::Frame::new().fill(theme::editor_back()).inner_margin(egui::Margin::symmetric(10, 4)).corner_radius(4.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let dim = |text: String| egui::RichText::new(text).color(theme::text_faint()).size(12.5);
                    ui.label(dim(if words == 1 { crate::i18n::tr("1 word").to_string() } else { crate::i18n::tf!("{words} words") }));
                    ui.label(dim("\u{00B7}".to_string()));
                    if ui.small_button("\u{2212}").on_hover_text(crate::i18n::tr("A narrower column")).clicked() {
                        o.width = o.width.saturating_sub(4).max(*WIDTHS.start());
                    }
                    let width = o.width;
                    ui.label(dim(crate::i18n::tf!("{width} characters wide")));
                    if ui.small_button("+").on_hover_text(crate::i18n::tr("A wider column")).clicked() {
                        o.width = (o.width + 4).min(*WIDTHS.end());
                    }
                    ui.label(dim("\u{00B7}".to_string()));
                    for (focus, label) in [(Focus::Off, "No focus"), (Focus::Paragraph, "Paragraph"), (Focus::Sentence, "Sentence")] {
                        if ui.selectable_label(o.focus == focus, egui::RichText::new(crate::i18n::tr(label)).size(12.5)).on_hover_text(crate::i18n::tr("What stays at full strength: the rest is dimmed")).clicked() {
                            o.focus = focus;
                        }
                    }
                    ui.label(dim("\u{00B7}".to_string()));
                    ui.checkbox(&mut o.zen_typewriter, egui::RichText::new(crate::i18n::tr("Typewriter")).size(12.5)).on_hover_text(crate::i18n::tr("Keep the line being written at the same height"));
                    ui.label(dim("\u{00B7}".to_string()));
                    if ui.small_button(crate::i18n::tr("Leave (Esc)")).clicked() {
                        leave = true;
                    }
                });
            });
        });
        let _ = response;
        if o != before {
            set_options(o);
        }
        if leave {
            self.zen_leave();
        }
        // Back to nothing once the mouse has rested.
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }

    /// For pictures: distraction-free writing, the foot showing, with the cursor in the middle of the text and a
    /// focus if asked for.
    pub(super) fn zen_screenshot_step(&mut self, step: &str) {
        if !self.zen.active {
            self.zen_toggle();
        }
        self.zen.last_move = f64::INFINITY;
        // The picture's own choices; kept out of the settings file.
        let mut o = options();
        o.focus = if step == "zen-focus" { Focus::Sentence } else { Focus::Off };
        remember(o);
        if step == "zen-focus" {
            let text = &mut self.docs[self.active].text;
            let line = text.line_count() / 2;
            text.move_caret_to_char(line, 12);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &'static str) -> impl Fn(usize) -> String {
        move |i| text.lines().nth(i).unwrap_or("").to_string()
    }

    #[test]
    fn options_round_trip_and_bad_values_keep_defaults() {
        let o = Options { width: 80, focus: Focus::Sentence, zen_typewriter: false, typewriter: true, third: true };
        assert_eq!(Options::from_text(&o.to_text()), o);
        assert_eq!(Options::from_text("width=5\nfocus=nonsense\ntypewriter=maybe\n"), Options { focus: Focus::Off, ..Options::default() });
        assert_eq!(Options::default().fraction(), 0.5);
        assert!((o.fraction() - 1.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn the_view_for_writing_has_no_code_furniture() {
        let v = zen_view(ViewOptions::default());
        assert!(!v.line_numbers && !v.document_map && !v.ruler && v.word_wrap && v.line_spacing >= 1.4);
        assert_eq!(v.typewriter, Some(0.5));
        // Not changing the view it's made from.
        let plain = ViewOptions::default();
        assert!(plain.line_numbers && !plain.word_wrap && plain.typewriter.is_none());
        assert_eq!(editing_view(plain).typewriter, None);
    }

    #[test]
    fn the_focus_is_the_paragraph_or_the_sentence() {
        let text = "First para line one.\nline two.\n\nSecond one. Another here. Last.\n";
        let line = at(text);
        assert_eq!(focus_range(&line, 4, (1, 3), false, false), Some(((0, 0), (1, usize::MAX))));
        assert_eq!(focus_range(&line, 4, (3, 15), false, false), Some(((3, 0), (3, usize::MAX))));
        // In the second sentence of the second paragraph.
        assert_eq!(focus_range(&line, 4, (3, 15), true, false), Some(((3, 12), (3, 25))));
        // On the blank line: that line alone.
        assert_eq!(focus_range(&line, 4, (2, 0), false, false), Some(((2, 0), (2, usize::MAX))));
        assert_eq!(focus_range(&line, 0, (0, 0), false, false), None);
        // Just after a sentence's end, still that sentence.
        assert_eq!(focus_range(&line, 4, (3, 25), true, false), Some(((3, 12), (3, 25))));
    }

    #[test]
    fn the_column_is_a_little_wider_than_its_characters() {
        assert!(column_pixels(8.0, 66) > 66.0 * 8.0);
    }
}

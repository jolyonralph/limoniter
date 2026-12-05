//! The window's side of readability (see `readability`): the Readability window, with its scores and its lists of
//! the longest and hardest sentences (a click goes there), and the marks along very hard sentences, which are off
//! until asked for (Words, Mark very hard sentences).

use super::*;
use crate::readability::{self as read, Report, Sentence};
use crate::words_prose as prose;
use std::collections::HashMap;
use std::sync::Mutex;

/// How many sentences each list shows.
const LIST: usize = 6;
/// Past this many words a changed file isn't counted again until asked for.
const AUTO_WORDS: usize = 50_000;
/// The most lines looked at either side of the ones on screen, to find where their paragraph begins and ends.
const MOST_LINES: usize = 200;
/// A short wait between counts as the text changes.
const WAIT: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    File,
    Selection,
}

type Range = Option<((usize, usize), (usize, usize))>;

struct Window {
    open: bool,
    scope: Scope,
    report: Option<Report>,
    /// What the report was made from: the file, its version, the scope and the selection.
    stamp: Option<(u64, u64, Scope, Range)>,
    counted_at: f64,
}

impl Window {
    const fn new() -> Self {
        Window { open: false, scope: Scope::File, report: None, stamp: None, counted_at: 0.0 }
    }
}

static WINDOW: Mutex<Window> = Mutex::new(Window::new());

/// The marks along the very hard sentences of the lines `first..=last`, by line. Looks at the paragraphs those lines
/// are in, so that a sentence's marks don't depend on which lines are on screen.
pub fn hard_marks(line_at: &dyn Fn(usize) -> String, count: usize, first: usize, last: usize, markdown: bool) -> HashMap<usize, Vec<prose::Mark>> {
    let mut found: HashMap<usize, Vec<prose::Mark>> = HashMap::new();
    if count == 0 || first >= count {
        return found;
    }
    let last = last.min(count - 1);
    let blank = |i: usize| line_at(i).trim().is_empty();
    let mut from = first;
    while from > 0 && first - from < MOST_LINES && !blank(from - 1) {
        from -= 1;
    }
    let mut to = last;
    while to + 1 < count && to - last < MOST_LINES && !blank(to + 1) {
        to += 1;
    }
    let lines: Vec<String> = (from..=to).map(line_at).collect();
    let lengths: Vec<usize> = lines.iter().map(|l| l.chars().count()).collect();
    let report = read::analyse(&lines, from, 0, markdown);
    for sentence in report.list.iter().filter(|s| s.is_very_hard() && s.to.0 >= first && s.from.0 <= last) {
        for line in sentence.from.0.max(first)..=sentence.to.0.min(last) {
            if let Some((a, z)) = read::part_on_line(sentence, line, lengths[line - from]) {
                found.entry(line).or_default().push(prose::Mark { from: a, to: z, kind: prose::Kind::HardSentence, apart: 0 });
            }
        }
    }
    found
}

/// What's selected, as lines and where the first starts; or the whole file.
fn lines_of(text: &TextBuffer, scope: Scope) -> (Vec<String>, usize, usize) {
    let read = |i: usize| text.format.readable_text(&text.line(i));
    if scope == Scope::Selection && text.has_selection() {
        let (a, b) = (text.caret_char_position(), text.anchor_char_position());
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        let mut lines: Vec<String> = (from.0..=to.0.min(text.line_count().saturating_sub(1))).map(read).collect();
        let last = lines.len() - 1;
        if from.0 == to.0 {
            lines[0] = lines[0].chars().skip(from.1).take(to.1 - from.1).collect();
        } else {
            lines[0] = lines[0].chars().skip(from.1).collect();
            lines[last] = lines[last].chars().take(to.1).collect();
        }
        return (lines, from.0, from.1);
    }
    ((0..text.line_count()).map(read).collect(), 0, 0)
}

fn selection_range(text: &TextBuffer) -> Range {
    text.has_selection().then(|| {
        let (a, b) = (text.caret_char_position(), text.anchor_char_position());
        if a <= b { (a, b) } else { (b, a) }
    })
}

impl Limoniter {
    pub(super) fn readability_command(&mut self) {
        let doc = &self.docs[self.active];
        if doc.hex_mode || doc.placeholder {
            return;
        }
        let scope = if doc.text.has_selection() { Scope::Selection } else { Scope::File };
        let Ok(mut w) = WINDOW.lock() else { return };
        w.open = true;
        w.scope = scope;
        w.stamp = None;
    }

    /// Counts the file in front (or its selection) again if it's changed since.
    fn readability_count(&self, w: &mut Window, now: f64, force: bool) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let stamp = (doc.id, doc.text.version(), w.scope, (w.scope == Scope::Selection).then(|| selection_range(&doc.text)).flatten());
        if w.stamp == Some(stamp) && !force {
            return;
        }
        let big = w.report.as_ref().is_some_and(|r| r.words > AUTO_WORDS);
        let same_file = w.stamp.is_some_and(|s| s.0 == stamp.0 && s.2 == stamp.2);
        if !force && w.report.is_some() && same_file && (big || now - w.counted_at < WAIT) {
            return;
        }
        let markdown = matches!(Self::preview_kind(doc), Some(preview::Kind::Markdown));
        let (lines, line, col) = lines_of(&doc.text, w.scope);
        w.report = Some(read::analyse(&lines, line, col, markdown));
        w.stamp = Some(stamp);
        w.counted_at = now;
    }

    /// Draws the Readability window while it's open; a click on a sentence goes to it.
    pub(super) fn readability_window(&mut self, ctx: &egui::Context) {
        let Ok(mut w) = WINDOW.lock() else { return };
        if !w.open {
            return;
        }
        let now = ctx.input(|i| i.time);
        let has_selection = self.docs.get(self.active).is_some_and(|d| d.text.has_selection());
        if w.scope == Scope::Selection && !has_selection {
            w.scope = Scope::File;
        }
        self.readability_count(&mut w, now, false);
        if w.stamp.is_some_and(|s| Some(s.1) != self.docs.get(self.active).map(|d| d.text.version())) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        let mut open = true;
        let mut go: Option<(Place, Place)> = None;
        let mut again = false;
        let mut hard = crate::app::words_host::options().hard_sentences;
        let hard_before = hard;
        let state = &mut *w;
        crate::fit::Dialog::new(crate::i18n::tr("Readability")).open(&mut open).collapsible(false).resizable(true).default_size(egui::vec2(470.0, 560.0)).anchor(egui::Align2::RIGHT_TOP, [-40.0, 90.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.scope, Scope::File, crate::i18n::tr("Whole file"));
                ui.add_enabled_ui(has_selection, |ui| ui.selectable_value(&mut state.scope, Scope::Selection, crate::i18n::tr("Selection")));
                if ui.button(crate::i18n::tr("Count again")).clicked() {
                    again = true;
                }
            });
            ui.label(egui::RichText::new(crate::i18n::tr("For English only. Markdown's markup and a file's front matter aren't counted.")).color(theme::text_faint()));
            ui.separator();
            let Some(report) = &state.report else { return };
            if report.words == 0 {
                ui.label(crate::i18n::tr("There are no words to read here."));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                scores(ui, report);
                ui.add_space(6.0);
                ui.checkbox(&mut hard, crate::i18n::tr("Mark very hard sentences in the text")).on_hover_text(crate::i18n::tr("Draws a line under sentences that are long, or full of long words"));
                ui.add_space(6.0);
                sentence_list(ui, crate::i18n::tr("Longest sentences"), &report.longest(LIST), true, &mut go);
                ui.add_space(6.0);
                sentence_list(ui, crate::i18n::tr("Hardest sentences"), &report.hardest(LIST), false, &mut go);
            });
        });
        if !open {
            w.open = false;
        }
        if again {
            self.readability_count(&mut w, now, true);
        }
        drop(w);
        if hard != hard_before {
            super::words_host::toggle(super::words_host::Switch::HardSentences, &mut self.docs[self.active].text);
        }
        if let Some((from, to)) = go {
            self.readability_go(from, to);
        }
    }

    /// Selects a sentence of the file in front (and brings it into view).
    fn readability_go(&mut self, from: Place, to: Place) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let count = doc.text.line_count();
        if from.0 >= count {
            return;
        }
        let to = if to.0 >= count { (count - 1, doc.text.line(count - 1).chars().count()) } else { to };
        doc.text.select_chars(from, to);
        doc.text.reveal = true;
        self.pending_focus = true;
    }

    /// For pictures: the window open on the file, the marks on.
    pub(super) fn readability_screenshot_step(&mut self, step: &str) {
        let text = &mut self.docs[self.active].text;
        text.syllable_counts = None;
        self.readability_command();
        if step == "readability-marks" {
            crate::app::words_host::set_hard_sentences_for_picture();
        }
    }
}

type Place = read::Place;

/// The scores, in a grid.
fn scores(ui: &mut Ui, r: &Report) {
    let ease = r.ease();
    let band = crate::i18n::tr(read::band(ease));
    let (grade, per_sentence, letters, syllables) = (r.grade(), r.words_per_sentence(), r.letters_per_word(), r.syllables_per_word());
    let (silent, aloud) = (minutes(r.minutes_silent()), minutes(r.minutes_aloud()));
    egui::Grid::new("readability-scores").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
        let mut row = |name: &str, value: String| {
            ui.label(egui::RichText::new(crate::i18n::tr(name)).color(theme::text_dim()));
            ui.label(value);
            ui.end_row();
        };
        row("Flesch Reading Ease", format!("{ease:.0}  ({band})"));
        row("Flesch\u{2013}Kincaid grade", format!("{grade:.1}"));
        row("Words", r.words.to_string());
        row("Sentences", r.sentences.to_string());
        row("Paragraphs", r.paragraphs.to_string());
        row("Words in a sentence, on average", format!("{per_sentence:.1}"));
        row("Letters in a word, on average", format!("{letters:.1}"));
        row("Syllables in a word, on average", format!("{syllables:.2}"));
        row("Reading time", silent);
        row("Reading aloud", aloud);
    });
}

/// "5 min", "1 h 5 min", or "under a minute".
fn minutes(m: f64) -> String {
    let whole = m.round() as u64;
    if m < 1.0 {
        crate::i18n::tr("under a minute").to_string()
    } else if whole < 60 {
        crate::i18n::tf!("{whole} min")
    } else {
        let (h, rest) = (whole / 60, whole % 60);
        crate::i18n::tf!("{h} h {rest} min")
    }
}

/// A heading and a list of sentences, each a button that goes to it.
fn sentence_list(ui: &mut Ui, title: &str, list: &[&Sentence], by_length: bool, go: &mut Option<(Place, Place)>) {
    ui.label(egui::RichText::new(title).strong());
    for s in list {
        let note = if by_length {
            let n = s.words;
            crate::i18n::tf!("{n} words")
        } else {
            let e = s.ease().round();
            crate::i18n::tf!("ease {e}")
        };
        let line = s.from.0 + 1;
        let row = egui::RichText::new(format!("{note} \u{2013} {} ({})", s.start.trim(), crate::i18n::tf!("line {line}")));
        if ui.add(egui::Button::new(row).frame(false)).on_hover_text(crate::i18n::tr("Go to this sentence")).clicked() {
            *go = Some((s.from, s.to));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &'static str) -> impl Fn(usize) -> String {
        move |i| text.lines().nth(i).unwrap_or("").to_string()
    }

    const HARD: &str = "The extraordinarily complicated administrative responsibilities overwhelmed the unfortunate representatives, notwithstanding considerable organisational reorganisation.";

    #[test]
    fn very_hard_sentences_are_marked_along_their_length() {
        let text: &'static str = Box::leak(format!("Short one. {HARD}\n\nAn easy line here.").into_boxed_str());
        let found = hard_marks(&lines(text), 3, 0, 2, false);
        assert_eq!(found.len(), 1);
        let mark = found[&0][0];
        assert_eq!((mark.from, mark.kind), (11, prose::Kind::HardSentence));
        assert_eq!(mark.to, text.lines().next().unwrap().chars().count());
    }

    #[test]
    fn a_sentence_over_two_lines_is_marked_on_both_even_if_only_one_is_asked_for() {
        let (a, b) = HARD.split_at(70);
        let text: &'static str = Box::leak(format!("{a}\n{b}").into_boxed_str());
        let found = hard_marks(&lines(text), 2, 1, 1, false);
        assert_eq!(found.keys().copied().collect::<Vec<_>>(), vec![1]);
        let both = hard_marks(&lines(text), 2, 0, 1, false);
        assert_eq!(both.len(), 2);
        assert_eq!(both[&0][0].from, 0);
    }

    #[test]
    fn plain_text_has_no_marks_and_nothing_goes_wrong_past_the_end() {
        assert!(hard_marks(&lines("The cat sat on the mat."), 1, 0, 0, false).is_empty());
        assert!(hard_marks(&lines(""), 0, 0, 5, false).is_empty());
        assert!(hard_marks(&lines("x"), 1, 7, 9, false).is_empty());
    }

    #[test]
    fn times_are_written_in_minutes_and_hours() {
        assert_eq!(minutes(0.4), "under a minute");
        assert_eq!(minutes(5.2), "5 min");
        assert_eq!(minutes(65.0), "1 h 5 min");
    }
}

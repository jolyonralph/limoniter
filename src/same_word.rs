//! Marking every copy of the word at the cursor. Once the cursor has rested in a word for a moment, and nothing is
//! selected, the word is marked wherever else it is in the view and in the document map. A selection's own copies
//! are marked by the view in the usual way, and win over this.

use crate::text_buffer::TextBuffer;
use crate::word_complete::{Kind, word_at, words_on_line};

/// How long the cursor rests in a word before its copies are marked, in seconds.
pub const PAUSE: f64 = 0.4;
/// A document with more lines than this is very large: only the view is marked, not the document map.
pub const MAP_LINES_LIMIT: usize = 100_000;

/// What the cursor is in, and since when.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dwell {
    /// The word's line, where it starts, and the word.
    key: Option<(usize, usize, String)>,
    since: f64,
}

/// What the pause has come to.
#[derive(Clone, Debug, PartialEq)]
pub enum Wait {
    /// There's no word to mark.
    Nothing,
    /// There will be, in this many seconds.
    Pending(f64),
    /// The word has been rested in long enough.
    Ready(String),
}

impl Dwell {
    /// Called every frame with the word the cursor is in (if any) and the time.
    pub fn watch(&mut self, now: f64, word: Option<(usize, usize, String)>) -> Wait {
        if self.key != word {
            self.key = word;
            self.since = now;
        }
        match &self.key {
            None => Wait::Nothing,
            Some((_, _, word)) if now - self.since >= PAUSE => Wait::Ready(word.clone()),
            Some(_) => Wait::Pending(PAUSE - (now - self.since)),
        }
    }
}

/// The word the cursor is in, if it's one worth marking: not one letter, and not one of the language's own words.
/// `keywords` are the stretches of the cursor's line that the highlighter calls keywords, by character.
pub fn word_to_mark(buffer: &TextBuffer, kind: Kind, keywords: &[(usize, usize)]) -> Option<(usize, usize, String)> {
    if buffer.has_selection() || buffer.has_multi() {
        return None;
    }
    let line = buffer.caret_line;
    let (start, end, word) = word_at(&buffer.line(line), buffer.caret_col, kind)?;
    if word.chars().count() < 2 || keywords.iter().any(|(a, z)| start >= *a && end <= *z) {
        return None;
    }
    Some((line, start, word))
}

/// What is marked in the document map, and in the view: the copies of a selection, or of a word.
#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    /// Copies of the selected text, wherever they are.
    Text(String),
    /// Whole-word copies of a word.
    Word(String, Kind),
}

impl Marker {
    /// Where the copies are on a line, as characters from and to.
    pub fn on_line(&self, line: &str) -> Vec<(usize, usize)> {
        match self {
            Marker::Text(text) => {
                if text.is_empty() {
                    return Vec::new();
                }
                let width = text.chars().count();
                line.match_indices(text.as_str()).map(|(at, _)| line[..at].chars().count()).map(|from| (from, from + width)).collect()
            }
            Marker::Word(word, kind) => words_on_line(line, *kind).into_iter().filter(|(_, _, found)| kind.same(found, word)).map(|(a, z, _)| (a, z)).collect(),
        }
    }

    /// Whether there's a copy on the line, for the map's marks.
    pub fn is_on(&self, line: &str) -> bool {
        match self {
            Marker::Text(text) => !text.is_empty() && line.contains(text.as_str()),
            Marker::Word(..) => !self.on_line(line).is_empty(),
        }
    }
}

/// The lines of the map's stretch, from the first, that have a copy, as offsets from the first.
pub fn map_marks(marker: &Marker, buffer: &TextBuffer, first: usize, count: usize) -> Vec<usize> {
    if buffer.line_count() > MAP_LINES_LIMIT {
        return Vec::new();
    }
    (0..count).filter(|i| first + i < buffer.line_count() && marker.is_on(&buffer.line(first + i))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: Kind = Kind::Code { dollar: false, dash: false };

    fn buffer(lines: &[&str]) -> TextBuffer {
        let mut b = TextBuffer::default();
        b.set_content(lines.iter().map(|l| l.to_string()).collect());
        b
    }

    #[test]
    fn the_word_at_the_cursor_is_found_only_as_a_whole_word() {
        let marker = Marker::Word("cat".into(), CODE);
        assert_eq!(marker.on_line("cat concat cat_x cat"), [(0, 3), (17, 20)]);
        assert_eq!(marker.on_line("(cat)"), [(1, 4)]);
        assert!(marker.on_line("category").is_empty());
        // Prose doesn't mind capitals, code does.
        assert_eq!(Marker::Word("cat".into(), Kind::Prose).on_line("Cat cat"), [(0, 3), (4, 7)]);
        assert_eq!(marker.on_line("Cat cat"), [(4, 7)]);
        // A selection's copies are anywhere.
        assert_eq!(Marker::Text("cat".into()).on_line("concat"), [(3, 6)]);
    }

    #[test]
    fn short_words_and_keywords_are_not_marked() {
        let mut b = buffer(&["let x = foo + foo;"]);
        b.move_caret(0, 1, false);
        assert_eq!(word_to_mark(&b, CODE, &[(0, 3)]), None, "a keyword");
        b.move_caret(0, 4, false);
        assert_eq!(word_to_mark(&b, CODE, &[]), None, "one letter");
        b.move_caret(0, 9, false);
        assert_eq!(word_to_mark(&b, CODE, &[(0, 3)]), Some((0, 8, "foo".into())));
        assert_eq!(word_to_mark(&b, CODE, &[]), Some((0, 8, "foo".into())));
        b.move_caret(0, 12, false);
        assert_eq!(word_to_mark(&b, CODE, &[]), None, "between words");
    }

    #[test]
    fn a_selection_wins() {
        let mut b = buffer(&["foo foo"]);
        b.move_caret(0, 1, false);
        assert!(word_to_mark(&b, CODE, &[]).is_some());
        b.move_caret(0, 3, true);
        assert_eq!(word_to_mark(&b, CODE, &[]), None);
    }

    #[test]
    fn nothing_is_marked_before_the_pause() {
        let mut dwell = Dwell::default();
        let word = Some((0, 8, "foo".to_string()));
        assert!(matches!(dwell.watch(10.0, word.clone()), Wait::Pending(_)));
        assert!(matches!(dwell.watch(10.2, word.clone()), Wait::Pending(left) if left > 0.1 && left < 0.3));
        assert_eq!(dwell.watch(10.45, word.clone()), Wait::Ready("foo".into()));
        // Moving to another word starts the wait again; leaving every word stops it.
        assert!(matches!(dwell.watch(10.5, Some((0, 0, "bar".into()))), Wait::Pending(_)));
        assert_eq!(dwell.watch(10.6, None), Wait::Nothing);
        assert!(matches!(dwell.watch(10.7, word), Wait::Pending(_)));
    }

    #[test]
    fn the_map_marks_come_at_the_right_lines() {
        let b = buffer(&["foo", "bar", "a foo b", "foobar", "foo"]);
        let marker = Marker::Word("foo".into(), CODE);
        assert_eq!(map_marks(&marker, &b, 0, 5), [0, 2, 4]);
        assert_eq!(map_marks(&marker, &b, 2, 10), [0, 2], "from the map's first line, and not past the end");
        assert_eq!(map_marks(&Marker::Text("foo".into()), &b, 0, 5), [0, 2, 3, 4]);
    }
}

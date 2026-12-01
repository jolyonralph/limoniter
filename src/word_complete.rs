//! Words that are already written: what counts as a word in a language, the words in a file and in the other open
//! files, and which of them could finish the one being typed. Completion from the file uses these when no language
//! server or built-in list has anything to offer, and the highlighting of every copy of the word at the cursor
//! uses the same idea of a word.

use crate::text_buffer::TextBuffer;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

/// The fewest characters typed before words are offered from the file.
pub const MIN_TYPED: usize = 3;
/// The most words offered.
pub const MOST_OFFERED: usize = 50;
/// How many lines either side of the cursor are read in a very long file.
const NEAR_LINES: usize = 20_000;
/// How many lines of each other open file are read.
const OTHER_LINES: usize = 5_000;
/// Lines longer than this (in bytes) are skipped: they're data, not writing.
const LONGEST_LINE: usize = 4_000;

/// What makes up a word, which depends on what is being written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A programming language: letters, digits and `_`, with `$` for languages that start variables with it and
    /// `-` for those that allow it inside names.
    Code { dollar: bool, dash: bool },
    /// Writing: letters, and apostrophes inside a word.
    Prose,
}

impl Kind {
    /// The kind of word for a language, by the name the highlighter gives it (none for plain text).
    pub fn for_language(name: Option<&str>, is_code: bool) -> Kind {
        if !is_code {
            return Kind::Prose;
        }
        let name = name.unwrap_or("").to_lowercase();
        let has = |word: &str| name.split(|c: char| !c.is_alphanumeric()).any(|part| part == word);
        let dollar = has("php") || has("perl") || has("shell") || has("bash") || has("sh") || has("zsh") || has("powershell");
        let dash = has("css") || has("scss") || has("sass") || has("less") || has("lisp") || has("scheme") || has("clojure") || has("racket");
        Kind::Code { dollar, dash }
    }

    pub fn is_word_char(self, c: char) -> bool {
        match self {
            Kind::Code { dollar, dash } => c.is_alphanumeric() || c == '_' || (dollar && c == '$') || (dash && c == '-'),
            Kind::Prose => c.is_alphabetic() || c == '\'' || c == '\u{2019}',
        }
    }

    /// Whether a word begins and ends with characters that can be trimmed off (a dash, an apostrophe).
    fn trims(self, c: char) -> bool {
        match self {
            Kind::Code { dash, .. } => dash && c == '-',
            Kind::Prose => c == '\'' || c == '\u{2019}',
        }
    }

    /// Whether two words are the same word: code keeps its capitals, prose doesn't.
    pub fn same(self, a: &str, b: &str) -> bool {
        match self {
            Kind::Code { .. } => a == b,
            Kind::Prose => a.to_lowercase() == b.to_lowercase(),
        }
    }
}

/// Every word on a line, as its first and last character (the last not included) and the word.
pub fn words_on_line(line: &str, kind: Kind) -> Vec<(usize, usize, String)> {
    let mut found = Vec::new();
    let mut run: Option<usize> = None;
    let chars: Vec<char> = line.chars().collect();
    for at in 0..=chars.len() {
        let inside = chars.get(at).is_some_and(|c| kind.is_word_char(*c));
        match (inside, run) {
            (true, None) => run = Some(at),
            (false, Some(from)) => {
                run = None;
                let (mut a, mut z) = (from, at);
                while a < z && kind.trims(chars[a]) {
                    a += 1;
                }
                while z > a && kind.trims(chars[z - 1]) {
                    z -= 1;
                }
                // A number isn't a word to finish.
                if a < z && !chars[a].is_ascii_digit() {
                    found.push((a, z, chars[a..z].iter().collect()));
                }
            }
            _ => {}
        }
    }
    found
}

/// The word at a column, or the one that ends there, as where it starts, where it ends and the word.
pub fn word_at(line: &str, col: usize, kind: Kind) -> Option<(usize, usize, String)> {
    words_on_line(line, kind).into_iter().find(|(a, z, _)| *a <= col && col <= *z)
}

/// What has been typed of the word before a column: where it starts, and the letters.
pub fn prefix_before(line: &str, col: usize, kind: Kind) -> Option<(usize, String)> {
    let chars: Vec<char> = line.chars().collect();
    let at = col.min(chars.len());
    let mut start = at;
    while start > 0 && kind.is_word_char(chars[start - 1]) {
        start -= 1;
    }
    while start < at && kind.trims(chars[start]) {
        start += 1;
    }
    (start < at && !chars[start].is_ascii_digit()).then(|| (start, chars[start..at].iter().collect()))
}

/// How often each word is in some lines, for the other open files.
fn counts_of(buffer: &TextBuffer) -> HashMap<String, u32> {
    // Words are collected as widely as any language writes them, and checked against the language at hand when
    // they're offered.
    let kind = Kind::Code { dollar: true, dash: true };
    let mut counts: HashMap<String, u32> = HashMap::new();
    for line in 0..buffer.line_count().min(OTHER_LINES) {
        let text = buffer.line(line);
        if text.len() > LONGEST_LINE {
            continue;
        }
        for (_, _, word) in words_on_line(&text, kind) {
            *counts.entry(word).or_insert(0) += 1;
        }
    }
    counts
}

/// The words of the open files other than the one being written in, kept until their text changes.
#[derive(Default)]
struct Others {
    active: u64,
    files: Vec<(u64, u64, Arc<HashMap<String, u32>>)>,
}

thread_local! {
    static OTHERS: RefCell<Others> = RefCell::new(Others::default());
}

/// Keeps the words of the open files up to date: each file's words are read again only when its text has changed.
/// The one being written in is read afresh each time it's wanted, so it isn't read here.
pub fn refresh<'a>(files: impl Iterator<Item = (u64, &'a TextBuffer)>, active: u64) {
    OTHERS.with(|cell| {
        let mut others = cell.borrow_mut();
        others.active = active;
        let mut kept = Vec::new();
        for (id, buffer) in files {
            if id == active {
                continue;
            }
            let version = buffer.version();
            let words = match others.files.iter().find(|(i, v, _)| *i == id && *v == version) {
                Some((_, _, words)) => words.clone(),
                None => Arc::new(counts_of(buffer)),
            };
            kept.push((id, version, words));
        }
        others.files = kept;
    });
}

/// The words in the file at the cursor and in the other open files that could finish the word being typed, nearest
/// first (the nearest copy of the word to the cursor in this file), then the commonest. Nothing is offered until
/// `MIN_TYPED` characters are typed.
pub fn suggestions(buffer: &TextBuffer, kind: Kind) -> Option<(usize, Vec<String>)> {
    let (line, col) = (buffer.caret_line, buffer.caret_col);
    let (start, prefix) = prefix_before(&buffer.line(line), col, kind)?;
    if prefix.chars().count() < MIN_TYPED {
        return None;
    }
    let matches = |word: &str| word.chars().count() > prefix.chars().count() && !kind.same(word, &prefix) && starts_with(word, &prefix, kind);
    // Word: how near the nearest copy is, and how many copies.
    let mut found: HashMap<String, (usize, u32)> = HashMap::new();
    let total = buffer.line_count();
    let first = line.saturating_sub(NEAR_LINES);
    let last = (line + NEAR_LINES).min(total.saturating_sub(1));
    for at in first..=last {
        let text = buffer.line(at);
        if text.len() > LONGEST_LINE {
            continue;
        }
        let distance = at.abs_diff(line);
        for (a, _, word) in words_on_line(&text, kind) {
            // The word being typed isn't offered to itself.
            if (at == line && a == start) || !matches(&word) {
                continue;
            }
            let entry = found.entry(word).or_insert((usize::MAX, 0));
            entry.0 = entry.0.min(distance);
            entry.1 += 1;
        }
    }
    OTHERS.with(|cell| {
        let others = cell.borrow();
        for (id, _, words) in &others.files {
            if *id == others.active {
                continue;
            }
            for (word, count) in words.iter() {
                if word.chars().all(|c| kind.is_word_char(c)) && matches(word) {
                    let entry = found.entry(word.clone()).or_insert((usize::MAX, 0));
                    entry.1 += count;
                }
            }
        }
    });
    let mut words: Vec<(String, (usize, u32))> = found.into_iter().collect();
    words.sort_by(|a, b| (a.1.0, Reverse(a.1.1), &a.0).cmp(&(b.1.0, Reverse(b.1.1), &b.0)));
    words.truncate(MOST_OFFERED);
    (!words.is_empty()).then(|| (start, words.into_iter().map(|(word, _)| word).collect()))
}

fn starts_with(word: &str, prefix: &str, kind: Kind) -> bool {
    match kind {
        Kind::Code { .. } => word.starts_with(prefix),
        Kind::Prose => word.to_lowercase().starts_with(&prefix.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(lines: &[&str]) -> TextBuffer {
        let mut b = TextBuffer::default();
        b.set_content(lines.iter().map(|l| l.to_string()).collect());
        b
    }

    fn at_end_of(b: &mut TextBuffer, line: usize) {
        let len = b.line(line).chars().count();
        b.move_caret(line, len, false);
    }

    const CODE: Kind = Kind::Code { dollar: false, dash: false };

    #[test]
    fn what_a_word_is_depends_on_the_language() {
        assert_eq!(Kind::for_language(Some("PHP"), true), Kind::Code { dollar: true, dash: false });
        assert_eq!(Kind::for_language(Some("CSS"), true), Kind::Code { dollar: false, dash: true });
        assert_eq!(Kind::for_language(Some("Rust"), true), CODE);
        assert_eq!(Kind::for_language(None, false), Kind::Prose);
        let words: Vec<String> = words_on_line("let $a_b = 12 + x1;", Kind::Code { dollar: true, dash: false }).into_iter().map(|w| w.2).collect();
        assert_eq!(words, ["let", "$a_b", "x1"], "numbers aren't words");
        let words: Vec<String> = words_on_line("don't 'quote' it", Kind::Prose).into_iter().map(|w| w.2).collect();
        assert_eq!(words, ["don't", "quote", "it"]);
    }

    #[test]
    fn words_are_collected_from_two_open_documents() {
        let mut here = buffer(&["let alpha_one = 1;", "alp"]);
        let there = buffer(&["alphabet soup", "alphabet again"]);
        at_end_of(&mut here, 1);
        refresh([(1, &here), (2, &there)].into_iter(), 1);
        let (start, words) = suggestions(&here, CODE).unwrap();
        assert_eq!(start, 0);
        assert_eq!(words, ["alpha_one", "alphabet"], "this file's first, then the other's");
        // The same words come from the file alone when it's the only one.
        refresh([(1, &here)].into_iter(), 1);
        assert_eq!(suggestions(&here, CODE).unwrap().1, ["alpha_one"]);
    }

    #[test]
    fn the_nearest_come_first_then_the_commonest() {
        let mut b = buffer(&["tree_far", "tree_far", "tree_far", "x", "x", "x", "x", "tree_near", "tre"]);
        at_end_of(&mut b, 8);
        refresh(std::iter::empty(), 1);
        assert_eq!(suggestions(&b, CODE).unwrap().1, ["tree_near", "tree_far"]);
        let mut b = buffer(&["tre", "tree_once", "tree_twice", "tree_twice"]);
        at_end_of(&mut b, 0);
        // Equally near would be a tie; here the commonest of those at the same distance goes first.
        let mut c = buffer(&["tree_b tree_a tree_a tre"]);
        at_end_of(&mut c, 0);
        assert_eq!(suggestions(&c, CODE).unwrap().1, ["tree_a", "tree_b"]);
        assert_eq!(suggestions(&b, CODE).unwrap().1, ["tree_once", "tree_twice"]);
    }

    #[test]
    fn short_prefixes_and_the_word_itself_offer_nothing() {
        refresh(std::iter::empty(), 1);
        let mut b = buffer(&["alpha alp", "alpha"]);
        at_end_of(&mut b, 0);
        b.move_caret(0, 8, false);
        assert!(suggestions(&b, CODE).is_none(), "two characters is too few");
        b.move_caret(0, 9, false);
        assert_eq!(suggestions(&b, CODE).unwrap().1, ["alpha"]);
        let mut b = buffer(&["alpha"]);
        at_end_of(&mut b, 0);
        assert!(suggestions(&b, CODE).is_none(), "a finished word isn't offered to itself");
    }

    #[test]
    fn no_more_than_fifty_are_offered() {
        refresh(std::iter::empty(), 1);
        let mut lines: Vec<String> = (0..80).map(|n| format!("word{n:02}")).collect();
        lines.push("wor".into());
        let mut b = TextBuffer::default();
        b.set_content(lines);
        at_end_of(&mut b, 80);
        assert_eq!(suggestions(&b, CODE).unwrap().1.len(), MOST_OFFERED);
    }

    #[test]
    fn prose_ignores_capitals() {
        refresh(std::iter::empty(), 1);
        let mut b = buffer(&["Wonderful days", "won"]);
        at_end_of(&mut b, 1);
        assert_eq!(suggestions(&b, Kind::Prose).unwrap().1, ["Wonderful"]);
        assert!(suggestions(&b, CODE).is_none());
    }
}

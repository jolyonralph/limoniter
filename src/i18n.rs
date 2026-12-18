//! The words Limoniter shows, in the language chosen: English as it's written in the code, or another from its table,
//! each line of which is the English, a tab, and the translation. The tables aren't in the program: `lang_files` keeps
//! and fetches them. Fixed words go through `tr`, words with values in them through `tf!` (`format!` translated), and
//! the comments in the source Limoniter writes (starters, players, programs to run) through `comments`. Anything
//! a table doesn't have stays in English.
//!
//! Languages are listed under their own names (Deutsch, not German), so whichever is chosen, the way back can
//! always be read.

use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub use limoniter_macros::tf;

/// A language: its code (as the settings keep it) and its own name for itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
}

/// The ones there were when this Limoniter was made; the site's list may have more.
const FIRST: [Language; 5] = [
    Language { code: "en", name: "English" },
    Language { code: "de", name: "Deutsch" },
    Language { code: "es", name: "Espa\u{F1}ol" },
    Language { code: "fr", name: "Fran\u{E7}ais" },
    Language { code: "it", name: "Italiano" },
];

#[cfg(test)]
thread_local! {
    /// A table for this thread's test alone, in place of the language chosen.
    pub static OVERRIDE: std::cell::RefCell<Option<HashMap<String, String>>> = const { std::cell::RefCell::new(None) };
}

type Table = HashMap<&'static str, &'static str>;

/// Whether there's a table: in English, which most are in, the lock isn't looked at.
static TRANSLATING: AtomicBool = AtomicBool::new(false);
static TABLE: RwLock<Option<&'static Table>> = RwLock::new(None);
/// English first; then the others by their own names. Empty until it's first asked for.
static KNOWN: RwLock<Vec<Language>> = RwLock::new(Vec::new());

/// The languages there are: those this Limoniter was made with, and those on the site's list when it was last fetched.
pub fn languages() -> Vec<Language> {
    let known = KNOWN.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if known.is_empty() { list_again() } else { known }
}

/// The list made afresh, as when one has come from the site.
pub fn list_again() -> Vec<Language> {
    let mut known = KNOWN.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    if known.is_empty() {
        known.extend(FIRST);
    }
    for language in crate::lang_files::listed() {
        match known.iter_mut().find(|l| l.code == language.code) {
            Some(had) if had.name == language.name => {}
            Some(had) => had.name = Box::leak(language.name.into_boxed_str()),
            None => known.push(Language { code: Box::leak(language.code.into_boxed_str()), name: Box::leak(language.name.into_boxed_str()) }),
        }
    }
    known[1..].sort_by_key(|l| l.name.to_lowercase());
    known.clone()
}

/// A code from the settings: a language that's known, or one that looks like a language's, whose list hasn't come yet.
pub fn code(wanted: &str) -> Option<&'static str> {
    if let Some(language) = languages().iter().find(|l| l.code == wanted) {
        return Some(language.code);
    }
    if !crate::lang_files::is_code(wanted) {
        return None;
    }
    let code: &'static str = Box::leak(wanted.to_string().into_boxed_str());
    KNOWN.write().unwrap_or_else(std::sync::PoisonError::into_inner).push(Language { code, name: code });
    Some(code)
}

/// Chooses a language by its code; one whose file isn't here is in English until it comes.
pub fn set(code: &str) {
    // Read once and kept for good: words already handed out are still in use.
    let table = crate::lang_files::table(code).map(|text| {
        let words: Table = read_table(&text).into_iter().map(|(e, t)| (&*Box::leak(e.into_boxed_str()), &*Box::leak(t.into_boxed_str()))).collect();
        &*Box::leak(Box::new(words))
    });
    TRANSLATING.store(table.is_some(), Ordering::Relaxed);
    *TABLE.write().unwrap_or_else(std::sync::PoisonError::into_inner) = table;
}

/// A table's escapes undone: `\n` a new line, `\t` a tab, `\\` a backslash.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A table read: each line's English and its translation. Lines starting # with no tab in them are notes.
pub fn read_table(table: &str) -> Vec<(String, String)> {
    table
        .lines()
        .filter(|l| !(l.starts_with('#') && !l.contains('\t')) && !l.trim().is_empty())
        .filter_map(|l| l.split_once('\t'))
        .map(|(english, translated)| (unescape(english), unescape(translated)))
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

/// The translation of some English, in the language chosen, if there is one.
pub fn translation(english: &str) -> Option<&'static str> {
    #[cfg(test)]
    if let Some(t) = OVERRIDE.with(|o| o.borrow().as_ref().map(|table| table.get(english).map(|t| &*Box::leak(t.clone().into_boxed_str())))) {
        return t;
    }
    if !TRANSLATING.load(Ordering::Relaxed) {
        return None;
    }
    TABLE.read().unwrap_or_else(std::sync::PoisonError::into_inner).and_then(|table| table.get(english).copied())
}

/// Some English in the language chosen, or as it is.
pub fn tr(english: &str) -> &str {
    translation(english).unwrap_or(english)
}

/// A translated format string filled in: each placeholder (as the English wrote it) given its value; unnamed
/// ones (`{}`) in turn. `{{` and `}}` are braces.
pub fn fill(template: &str, pieces: &[(&str, String)]) -> String {
    let mut used = vec![false; pieces.len()];
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if tail.starts_with('{')
            && let Some(end) = tail.find('}')
        {
            let key = &tail[..=end];
            match pieces.iter().enumerate().find(|(n, (k, _))| *k == key && !used[*n]) {
                Some((n, (_, value))) => {
                    used[n] = true;
                    out.push_str(value);
                }
                None => match pieces.iter().find(|(k, _)| *k == key) {
                    // A named value used twice in the translation.
                    Some((_, value)) => out.push_str(value),
                    None => out.push_str(key),
                },
            }
            rest = &tail[end + 1..];
            continue;
        }
        out.push_str(&tail[..1]);
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// Where a line of source's comment starts, if it has one: after `;` (not in quotes) for assembler, `//` for C and
/// Rust, or a `*` starting the line, as 68000 source writes whole-line comments. The index of its text.
pub fn comment_start(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    // A numbered BASIC line: its ; separates what PRINT prints (`20 PRINT AT 0,11;"SINE WAVE"`), so nothing in it is
    // taken for a comment, and what the machine prints stays as written.
    let number = trimmed.chars().take_while(char::is_ascii_digit).count();
    if number > 0 && trimmed[number..].starts_with(' ') {
        return None;
    }
    // BASIC's ' at the start of a line (Boriel's ZX Basic writes comments that way), and 68000 source's *.
    if trimmed.starts_with("* ") || trimmed.starts_with("' ") {
        return Some(line.len() - trimmed.len() + 2);
    }
    let mut quote: Option<char> = None;
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for (k, &(i, c)) in chars.iter().enumerate() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' => quote = Some('"'),
                '\'' if chars.get(k + 2).is_some_and(|&(_, end)| end == '\'') => quote = Some('\''),
                // BASIC's PRINT separates what it prints with ; (`PRINT AT 0, 0; "A spiral"`): a ; before a string
                // is that, not a comment's start.
                ';' if !line[i + 1..].trim_start().starts_with('"') => return Some(i + 1),
                '/' if chars.get(k + 1).is_some_and(|&(_, next)| next == '/') => return Some(i + 2),
                _ => {}
            },
        }
    }
    None
}

/// Source Limoniter writes, with its comments in the language chosen: each comment that's in the table, line by
/// line. The code is never touched.
pub fn comments(source: &str) -> String {
    #[cfg(test)]
    let english = !TRANSLATING.load(Ordering::Relaxed) && OVERRIDE.with(|o| o.borrow().is_none());
    #[cfg(not(test))]
    let english = !TRANSLATING.load(Ordering::Relaxed);
    if english {
        return source.to_string();
    }
    let mut out = String::with_capacity(source.len() + source.len() / 8);
    for (n, line) in source.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let Some(at) = comment_start(line) else {
            out.push_str(line);
            continue;
        };
        let (code, comment) = line.split_at(at);
        let text = comment.trim();
        let spaces = &comment[..comment.len() - comment.trim_start().len()];
        let ending = if comment.ends_with('\r') { "\r" } else { "" };
        match translation(text) {
            Some(t) => {
                out.push_str(code);
                out.push_str(spaces);
                out.push_str(t);
                out.push_str(ending);
            }
            None => out.push_str(line),
        }
    }
    out
}

#[cfg(test)]
mod tests;

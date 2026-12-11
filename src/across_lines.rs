//! Searching text with its line ends in it, for a pattern that can match a line break (UltraEdit's `^p`, `\n`,
//! `\r\n`, `\s` and the like). The editor keeps lines apart, so a search like that is run on a stretch of lines joined
//! up with the endings the file has, and each match's place in the stretch is turned back into a line and a column.
//!
//! A pattern that can't match a line break is never searched this way: it is looked for a line at a time, which is
//! faster, and its `[^x]` and `.` can't run on over the end of a line.
//!
//! A stretch is a run of lines, so a big file is searched a stretch at a time. Each stretch reaches on past the lines it
//! answers for, by as many as the longest match can take, so a match across the join of two stretches is found whole.

use crate::codec::Eol;
use regex::Regex;
use regex_syntax::hir::{Class, Hir, HirKind};

/// What a regular expression built for text with line ends starts with: `^` and `$` mean the start and end of each
/// line, and a line end can be a carriage return, a line feed or both. It's how the rest of the program can tell
/// such an expression from one for a line at a time.
pub const MARK: &str = "(?mR)";

/// Whether this expression was built for text with its line ends in it.
pub fn is_across(re: &Regex) -> bool {
    re.as_str().starts_with(MARK)
}

/// How a line end reads in the stretch. The one-byte endings of other computers read as a line feed, so `\n` finds them.
pub fn break_text(eol: Eol) -> &'static str {
    match eol {
        Eol::CrLf => "\r\n",
        Eol::Cr => "\r",
        Eol::Lf | Eol::Atascii | Eol::Nl => "\n",
        Eol::None => "",
    }
}

/// Splits text at its line breaks, whichever kind they are. One piece for text with none.
pub fn split_breaks(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                parts.push(&text[from..i]);
                i += if bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                from = i;
            }
            b'\n' => {
                parts.push(&text[from..i]);
                i += 1;
                from = i;
            }
            _ => i += 1,
        }
    }
    parts.push(&text[from..]);
    parts
}

/// What any line break reads as when the person has typed or pasted text to look for.
const ANY_BREAK: &str = r"(?:\r\n|\n|\r)";

/// Plain text to look for, as an expression: each line break in it finds any kind, so text pasted from Windows
/// is found in a file with Unix line ends.
pub fn literal(text: &str) -> String {
    split_breaks(text).into_iter().map(regex::escape).collect::<Vec<_>>().join(ANY_BREAK)
}

/// The expression with `\n` outside a set also finding the `\r\n` of a Windows file, as it does in VS Code.
/// A `\n` straight after `\r` is left, as that is a Windows line end asked for exactly.
pub fn prepare(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut depth = 0usize;
    let mut after_cr = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let next = chars.get(i + 1).copied();
                if next == Some('n') && depth == 0 && !after_cr {
                    out.push_str(r"(?:\r\n|\n)");
                } else {
                    out.push('\\');
                    out.extend(next);
                }
                after_cr = next == Some('r');
                i += 2;
                continue;
            }
            '[' => {
                // A `]` straight after the opening is a letter in the set, not its end.
                depth += 1;
                out.push('[');
                if depth == 1 {
                    if chars.get(i + 1) == Some(&'^') {
                        out.push('^');
                        i += 1;
                    }
                    if chars.get(i + 1) == Some(&']') {
                        out.push_str("\\]");
                        i += 1;
                    }
                }
            }
            ']' if depth > 0 => {
                depth -= 1;
                out.push(']');
            }
            _ => out.push(c),
        }
        after_cr = false;
        i += 1;
    }
    out
}

fn class_spans(ranges: impl Iterator<Item = (u32, u32)>, everything: u32) -> bool {
    let (mut breaks, mut total) = (false, 0u32);
    for (a, z) in ranges {
        breaks |= (a..=z).contains(&10) || (a..=z).contains(&13);
        total = total.saturating_add(z - a + 1);
    }
    // A set that names a line break (such as `\s`) counts; one that is nearly everything (`[^a]`, `\S`'s cousins,
    // `.`) doesn't, as it means "any character", not "a line break". The set of everything, from `(?s).`, does.
    breaks && (total <= 1000 || total == everything)
}

fn walk(hir: &Hir) -> bool {
    match hir.kind() {
        HirKind::Literal(literal) => literal.0.iter().any(|b| *b == b'\n' || *b == b'\r'),
        HirKind::Class(Class::Unicode(class)) => class_spans(class.ranges().iter().map(|r| (r.start() as u32, r.end() as u32)), 0x11_0000),
        HirKind::Class(Class::Bytes(class)) => class_spans(class.ranges().iter().map(|r| (u32::from(r.start()), u32::from(r.end()))), 256),
        HirKind::Repetition(rep) => walk(&rep.sub),
        HirKind::Capture(capture) => walk(&capture.sub),
        HirKind::Concat(parts) | HirKind::Alternation(parts) => parts.iter().any(walk),
        _ => false,
    }
}

fn parse(pattern: &str) -> Option<Hir> {
    regex_syntax::ParserBuilder::new().build().parse(pattern).ok()
}

/// Whether an expression, as the engine reads it, can match a line break: it names one (`\n`, `\r`, `\x0A`),
/// or has a set with one in it (`\s`, `[\n,]`), or `.` with the s flag.
pub fn can_span(pattern: &str) -> bool {
    parse(pattern).is_some_and(|hir| walk(&hir))
}

/// How long a match can be at most, in bytes, if it has a limit.
pub fn longest(pattern: &str) -> Option<usize> {
    parse(pattern)?.properties().maximum_len()
}

/// How many lines a stretch answers for, and how many more it reaches on past them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub width: usize,
    pub overlap: usize,
    /// A match has no longest length, so in stretches (not the whole text) it can be cut short at `MOST_LINES`.
    pub unbounded: bool,
}

/// The most lines an unbounded match can run over in a file searched in stretches.
pub const MOST_LINES: usize = BIG_WIDTH / 2;

/// The most lines a stretch reaches past its own, however long a match could be.
const MOST_OVERLAP: usize = 50_000;
/// How many lines a stretch answers for at least.
const LEAST_WIDTH: usize = 2000;
/// A file with more lines than this is searched in stretches even if a match could be of any length.
const WHOLE_BELOW: usize = 100_000;
/// The stretch used then: a match can run to half of it.
const BIG_WIDTH: usize = 20_000;

impl Plan {
    /// The stretches for an expression in a file of this many lines. A match that has no longest length is looked for
    /// in the whole text, unless there's too much of it, and then it can reach `BIG_WIDTH / 2` lines.
    pub fn new(longest: Option<usize>, count: usize, on_disk: bool) -> Plan {
        match longest {
            Some(bytes) => {
                let overlap = bytes.min(MOST_OVERLAP) + 1;
                Plan { width: LEAST_WIDTH.max(overlap * 4), overlap, unbounded: false }
            }
            None if on_disk || count > WHOLE_BELOW => Plan { width: BIG_WIDTH / 2, overlap: BIG_WIDTH / 2, unbounded: true },
            None => Plan { width: usize::MAX / 4, overlap: 0, unbounded: false },
        }
    }

    pub fn for_regex(re: &Regex, count: usize, on_disk: bool) -> Plan {
        Plan::new(longest(re.as_str()), count, on_disk)
    }
}

/// A run of lines joined up with their endings, and where each line starts in it.
pub struct Stretch {
    /// The number of the first line.
    pub first: usize,
    pub text: String,
    /// Where each line starts in the text, with the end of the text after them.
    pub starts: Vec<usize>,
    /// Where each line's ending starts.
    ends: Vec<usize>,
    pub eols: Vec<Eol>,
    /// The stretch goes right to the end of the file.
    pub at_end: bool,
}

impl Stretch {
    pub fn new(first: usize, at_end: bool) -> Stretch {
        Stretch { first, text: String::new(), starts: vec![0], ends: Vec::new(), eols: Vec::new(), at_end }
    }

    /// Adds the next line, with the ending it has (none, for the last line of a file).
    pub fn push(&mut self, line: &str, eol: Eol) {
        self.text.push_str(line);
        self.ends.push(self.text.len());
        self.text.push_str(break_text(eol));
        self.starts.push(self.text.len());
        self.eols.push(eol);
    }

    pub fn lines(&self) -> usize {
        self.eols.len()
    }

    /// The text of a line, by its number in the file.
    pub fn line_text(&self, line: usize) -> &str {
        let k = line - self.first;
        &self.text[self.starts[k]..self.ends[k]]
    }

    /// Where a line and a byte in it are in the text.
    pub fn offset(&self, line: usize, byte: usize) -> usize {
        let k = line.saturating_sub(self.first).min(self.lines().saturating_sub(1));
        (self.starts[k] + byte).min(self.ends[k])
    }

    /// The line (by its number in the file) and byte in it that a place in the text is. A place inside a line ending is
    /// the end of its line.
    pub fn position(&self, offset: usize) -> (usize, usize) {
        let n = self.lines();
        let k = self.starts[..n].partition_point(|start| *start <= offset).saturating_sub(1);
        (self.first + k, (offset - self.starts[k]).min(self.ends[k] - self.starts[k]))
    }

    /// The index in this stretch of the line a place in the text is on.
    fn index_of(&self, offset: usize) -> usize {
        self.position(offset).0 - self.first
    }
}

/// What looking through one stretch found.
pub struct Pass {
    pub stretch: Stretch,
    /// The start and end in the stretch's text of each match, in order.
    pub found: Vec<(usize, usize)>,
    /// Where to go on from, or None when the file is done. Going backward, the last line the next stretch answers for.
    pub next: Option<(usize, usize)>,
    /// A match reached `MOST_LINES` lines in a stretch, where it may have been cut short.
    pub capped: bool,
}

fn after_char(text: &str, at: usize) -> usize {
    at + text[at..].chars().next().map_or(1, char::len_utf8)
}

/// Looks for matches from a place on, through the lines the stretch answers for. A match belongs to the stretch it starts in.
/// `skip` says whether a match starting at a line and byte is to be left out (inside a comment, for instance), and `get`
/// reads the lines from the first to before the second.
pub fn forward(re: &Regex, plan: Plan, from: (usize, usize), skip: &dyn Fn(usize, usize) -> bool, get: &mut dyn FnMut(usize, usize) -> Stretch) -> Pass {
    let stretch = get(from.0, from.0.saturating_add(plan.width).saturating_add(plan.overlap));
    let n = stretch.lines();
    if n == 0 {
        return Pass { stretch, found: Vec::new(), next: None, capped: false };
    }
    let answers = if stretch.at_end { n } else { plan.width.min(n).max(1) };
    let limit = if stretch.at_end { usize::MAX } else { stretch.starts[answers] };
    let text = &stretch.text;
    let mut at = stretch.offset(from.0, from.1);
    let mut found = Vec::new();
    let mut last_end = at;
    let mut capped = false;
    while at <= text.len() {
        let Some(m) = re.find_at(text, at) else { break };
        if m.start() >= limit {
            break;
        }
        if m.is_empty() {
            at = after_char(text, m.end());
            continue;
        }
        let (line, byte) = stretch.position(m.start());
        if skip(line, byte) {
            at = after_char(text, m.start());
            continue;
        }
        if plan.unbounded && !stretch.at_end && stretch.position(m.end()).0 - line >= MOST_LINES - 1 {
            capped = true;
        }
        found.push((m.start(), m.end()));
        last_end = m.end();
        at = m.end();
    }
    let next = if stretch.at_end {
        None
    } else if last_end >= limit {
        Some(stretch.position(last_end))
    } else {
        Some((stretch.first + answers, 0))
    };
    Pass { stretch, found, next, capped }
}

/// Looks for matches the other way: through the lines up to `last`, which the stretch answers for. Only matches that end
/// at or before `ends_by`, and after `ends_after`, are kept, when those are given.
pub fn backward(re: &Regex, plan: Plan, last: usize, ends_by: Option<(usize, usize)>, ends_after: Option<(usize, usize)>, skip: &dyn Fn(usize, usize) -> bool, get: &mut dyn FnMut(usize, usize) -> Stretch) -> Pass {
    let low = (last + 1).saturating_sub(plan.width);
    let first = low.saturating_sub(plan.overlap);
    let stretch = get(first, last.saturating_add(1).saturating_add(plan.overlap));
    let mut found = Vec::new();
    for m in re.find_iter(&stretch.text) {
        if m.is_empty() {
            continue;
        }
        let (line, byte) = stretch.position(m.start());
        if line < low || line > last || skip(line, byte) {
            continue;
        }
        let end = stretch.position(m.end());
        if ends_by.is_some_and(|cap| end > cap) || ends_after.is_some_and(|floor| end <= floor) {
            continue;
        }
        found.push((m.start(), m.end()));
    }
    let next = (low > 0).then(|| (low - 1, 0));
    Pass { stretch, found, next, capped: false }
}

/// Lines being put together from pieces of the old ones and what replaces matches.
#[derive(Default)]
pub struct Out {
    lines: Vec<(String, Eol)>,
    current: String,
}

impl Out {
    /// Copies text between two places of a stretch. A line ending in it ends the line made so far, with the ending it had.
    pub fn copy(&mut self, stretch: &Stretch, from: usize, to: usize) {
        if from >= to {
            return;
        }
        let mut k = stretch.index_of(from);
        while k < stretch.lines() && stretch.starts[k] < to {
            let (a, z) = (from.max(stretch.starts[k]), to.min(stretch.ends[k]));
            if a < z {
                self.current.push_str(&stretch.text[a..z]);
            }
            if to >= stretch.starts[k + 1] {
                self.lines.push((std::mem::take(&mut self.current), stretch.eols[k]));
            }
            k += 1;
        }
    }

    /// Adds what takes the place of a match. Each line break in it is made the ending given.
    pub fn put(&mut self, text: &str, eol: Eol) {
        let parts = split_breaks(text);
        for (k, part) in parts.iter().enumerate() {
            self.current.push_str(part);
            if k + 1 < parts.len() {
                self.lines.push((std::mem::take(&mut self.current), eol));
            }
        }
    }

    /// The lines made. Anything left over, which only happens at the very end of a file, is a last line with no ending.
    pub fn finish(mut self) -> Vec<(String, Eol)> {
        if !self.current.is_empty() || self.lines.is_empty() {
            self.lines.push((self.current, Eol::None));
        }
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stretch(lines: &[(&str, Eol)]) -> Stretch {
        let mut s = Stretch::new(0, true);
        for (line, eol) in lines {
            s.push(line, *eol);
        }
        s
    }

    #[test]
    fn which_patterns_can_match_a_line_break() {
        for yes in [r"\n", r"a\r\nb", r"\s+", r"[\n,]", r"(?s)a.*b", r"\x0A", r"x\r?\n", r"(?:\r\n|\n|\r)", "a\nb"] {
            assert!(can_span(yes), "{yes}");
        }
        for no in [r"abc", r"[^,]+", r".*", r"\S+", r"\D", r"\W", r"^\w+$", r"\bword\b", r"[a-z]", r"\t"] {
            assert!(!can_span(no), "{no}");
        }
    }

    #[test]
    fn how_far_a_match_can_reach() {
        assert_eq!(longest(r"a\nb"), Some(3));
        assert_eq!(longest(r"a\s+b"), None);
        assert_eq!(Plan::new(Some(3), 1_000_000, false), Plan { width: 2000, overlap: 4, unbounded: false });
        assert_eq!(Plan::new(None, 50, false).overlap, 0);
        assert_eq!(Plan::new(None, 50, true).overlap, 10_000);
    }

    #[test]
    fn n_finds_windows_line_ends_too() {
        let re = Regex::new(&format!("{MARK}{}", prepare(r"a\nb"))).unwrap();
        assert!(re.is_match("a\nb") && re.is_match("a\r\nb") && !re.is_match("a\rb"));
        let exact = Regex::new(&format!("{MARK}{}", prepare(r"a\r\nb"))).unwrap();
        assert!(exact.is_match("a\r\nb") && !exact.is_match("a\nb"));
        // Inside a set it's the one character, and a quantifier takes the whole ending.
        assert_eq!(prepare(r"[\n]"), r"[\n]");
        let many = Regex::new(&format!("{MARK}{}", prepare(r"x\n+"))).unwrap();
        assert_eq!(many.find("x\r\n\r\n").map(|m| m.end()), Some(5));
        // ^ and $ are the start and end of lines.
        let ends = Regex::new(&format!("{MARK}a$")).unwrap();
        assert!(ends.is_match("a\r\nb") && ends.is_match("a\rb"));
    }

    #[test]
    fn literal_text_with_breaks_finds_any_kind() {
        let re = Regex::new(&format!("{MARK}{}", literal("a.b\r\nc"))).unwrap();
        assert!(re.is_match("a.b\nc") && re.is_match("a.b\r\nc") && re.is_match("a.b\rc") && !re.is_match("axb\nc"));
    }

    #[test]
    fn places_in_a_stretch_are_lines_and_bytes() {
        let s = stretch(&[("ab", Eol::CrLf), ("", Eol::Lf), ("cd", Eol::None)]);
        assert_eq!(s.text, "ab\r\n\ncd");
        assert_eq!(s.position(0), (0, 0));
        assert_eq!(s.position(2), (0, 2));
        // Inside the CRLF is still the end of the line.
        assert_eq!(s.position(3), (0, 2));
        assert_eq!(s.position(4), (1, 0));
        assert_eq!(s.position(5), (2, 0));
        assert_eq!(s.position(7), (2, 2));
        assert_eq!(s.offset(2, 1), 6);
        assert_eq!(s.line_text(2), "cd");
    }

    #[test]
    fn lines_are_put_back_together_with_their_own_endings() {
        let s = stretch(&[("one", Eol::CrLf), ("two", Eol::Atascii), ("three", Eol::None)]);
        let re = Regex::new(&format!("{MARK}{}", prepare(r"e\nt"))).unwrap();
        let m = re.find(&s.text).unwrap();
        let mut out = Out::default();
        out.copy(&s, 0, m.start());
        out.put("E-\nT", Eol::Cr);
        out.copy(&s, m.end(), s.text.len());
        assert_eq!(out.finish(), vec![("onE-".to_string(), Eol::Cr), ("Two".to_string(), Eol::Atascii), ("three".to_string(), Eol::None)]);
    }
}

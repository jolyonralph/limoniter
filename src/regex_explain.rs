//! A regular expression said in words, part by part: groups, classes, quantifiers (greedy or lazy), anchors,
//! look-arounds and flags, each with where it is in the pattern so the tester can mark it. The syntax is Rust's `regex`
//! crate's (the tester's engine), plus the look-arounds and back-references other engines have, which are explained
//! but said to be beyond it. No window here: `regex_tester` draws it.

use crate::i18n::{tf, tr};

/// One part of the pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Where it is in the pattern, in bytes. A group runs from its `(` to its `)`.
    pub start: usize,
    pub end: usize,
    /// How many groups it's inside.
    pub depth: usize,
    pub words: String,
}

fn quote(s: &str) -> String {
    format!("\u{201C}{s}\u{201D}")
}

/// The pattern's parts, in order.
pub fn explain(pattern: &str) -> Vec<Part> {
    let chars: Vec<(usize, char)> = pattern.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|c| c.1);
    let byte = |i: usize| chars.get(i).map_or(pattern.len(), |c| c.0);
    let mut parts: Vec<Part> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut captures = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let start = i;
        let depth = open.len();
        match c {
            '\\' => {
                let (len, words) = escape(&chars, i);
                i += len;
                parts.push(Part { start: byte(start), end: byte(i), depth, words });
            }
            '[' => {
                let (len, words) = class(&chars, i);
                i += len;
                parts.push(Part { start: byte(start), end: byte(i), depth, words });
            }
            '(' => {
                let (len, words, captured) = group_open(&chars, i);
                if captured {
                    captures += 1;
                }
                let words = if captured { tf!("Group {captures}: {words}") } else { words };
                // A flags-only group `(?i)` has no body: it ends where it begins.
                if len > 0 && at(i + len - 1) == Some(')') {
                    i += len;
                    parts.push(Part { start: byte(start), end: byte(i), depth, words });
                } else {
                    i += len;
                    open.push(parts.len());
                    parts.push(Part { start: byte(start), end: pattern.len(), depth, words });
                }
            }
            ')' => {
                i += 1;
                match open.pop() {
                    Some(p) => parts[p].end = byte(i),
                    None => parts.push(Part { start: byte(start), end: byte(i), depth, words: tr("A closing bracket with no group open: the pattern is wrong here.").to_string() }),
                }
            }
            '|' => {
                i += 1;
                parts.push(Part { start: byte(start), end: byte(i), depth, words: tr("Or: either what comes before this, or what comes after it.").to_string() });
            }
            '^' => {
                i += 1;
                parts.push(Part { start: byte(start), end: byte(i), depth, words: tr("The start of the text (of each line with ^ and $ at each line).").to_string() });
            }
            '$' => {
                i += 1;
                parts.push(Part { start: byte(start), end: byte(i), depth, words: tr("The end of the text (of each line with ^ and $ at each line).").to_string() });
            }
            '.' => {
                i += 1;
                parts.push(Part { start: byte(start), end: byte(i), depth, words: tr("Any one character except a line break (a line break too with . takes line breaks).").to_string() });
            }
            '*' | '+' | '?' | '{' if let Some((len, words)) = quantifier(&chars, i) => {
                i += len;
                parts.push(Part { start: byte(start), end: byte(i), depth, words });
            }
            _ => {
                // A run of plain characters, up to one that means something; the last of the run goes alone when a
                // quantifier follows, as the quantifier is for it only.
                let mut end = i;
                while let Some(ch) = at(end) {
                    if "\\[()|^$.*+?".contains(ch) || (ch == '{' && quantifier(&chars, end).is_some()) {
                        break;
                    }
                    end += 1;
                }
                if end == i {
                    end = i + 1;
                }
                if end - i > 1 && at(end).is_some_and(|ch| "*+?{".contains(ch)) {
                    end -= 1;
                }
                let text: String = chars[i..end].iter().map(|c| c.1).collect();
                i = end;
                parts.push(Part { start: byte(start), end: byte(i), depth, words: if text.chars().count() == 1 { tf!("The character {}.", quote(&text)) } else { tf!("The text {}.", quote(&text)) } });
            }
        }
    }
    for p in open {
        parts.push(Part { start: parts[p].start, end: pattern.len(), depth: parts[p].depth, words: tr("This group is never closed: the pattern is wrong here.").to_string() });
    }
    parts
}

/// The flags set, in words.
pub fn flags(ignore_case: bool, multi_line: bool, dot_all: bool) -> Vec<String> {
    let mut out = Vec::new();
    if ignore_case {
        out.push(tr("Ignore case: capitals and small letters match each other.").to_string());
    }
    if multi_line {
        out.push(tr("^ and $ at each line: they match at every line, not only the whole text.").to_string());
    }
    if dot_all {
        out.push(tr(". takes line breaks: a dot matches a line break too.").to_string());
    }
    out
}

fn name_of(escape: char) -> Option<String> {
    Some(match escape {
        'd' => tr("a digit").to_string(),
        'D' => tr("anything but a digit").to_string(),
        'w' => tr("a letter, digit or underscore").to_string(),
        'W' => tr("anything but a letter, digit or underscore").to_string(),
        's' => tr("white space (space, tab, line break)").to_string(),
        'S' => tr("anything but white space").to_string(),
        'n' => tr("a line break (newline)").to_string(),
        'r' => tr("a carriage return").to_string(),
        't' => tr("a tab").to_string(),
        'f' => tr("a form feed").to_string(),
        'v' => tr("a vertical tab").to_string(),
        '0' => tr("a null character").to_string(),
        _ => return None,
    })
}

/// A backslash escape at `i`: how many characters it takes and what it says.
fn escape(chars: &[(usize, char)], i: usize) -> (usize, String) {
    let Some(&(_, next)) = chars.get(i + 1) else { return (1, tr("A backslash at the end with nothing after it: the pattern is wrong here.").to_string()) };
    if let Some(name) = name_of(next) {
        return (2, tf!("One character: {name}."));
    }
    match next {
        'b' => (2, tr("A word boundary: between a word character and something else.").to_string()),
        'B' => (2, tr("Not a word boundary.").to_string()),
        'A' => (2, tr("The very start of the text.").to_string()),
        'z' => (2, tr("The very end of the text.").to_string()),
        'x' => {
            if chars.get(i + 2).is_some_and(|c| c.1 == '{') {
                let end = (i + 3..chars.len()).find(|&k| chars[k].1 == '}').map_or(chars.len(), |k| k + 1);
                let code: String = chars[i + 3..end.saturating_sub(1).max(i + 3)].iter().map(|c| c.1).collect();
                (end - i, tf!("The character with hex code {code}."))
            } else {
                let code: String = chars[(i + 2).min(chars.len())..(i + 4).min(chars.len())].iter().map(|c| c.1).collect();
                ((i + 4).min(chars.len()) - i, tf!("The character with hex code {code}."))
            }
        }
        'u' | 'U' if chars.get(i + 2).is_some_and(|c| c.1 == '{') => {
            let end = (i + 3..chars.len()).find(|&k| chars[k].1 == '}').map_or(chars.len(), |k| k + 1);
            let code: String = chars[i + 3..end.saturating_sub(1).max(i + 3)].iter().map(|c| c.1).collect();
            (end - i, tf!("The character with Unicode code {code}."))
        }
        'p' | 'P' => {
            let (len, name) = if chars.get(i + 2).is_some_and(|c| c.1 == '{') {
                let end = (i + 3..chars.len()).find(|&k| chars[k].1 == '}').map_or(chars.len(), |k| k + 1);
                (end - i, chars[i + 3..end.saturating_sub(1).max(i + 3)].iter().map(|c| c.1).collect::<String>())
            } else {
                (3.min(chars.len() - i), chars.get(i + 2).map(|c| c.1.to_string()).unwrap_or_default())
            };
            if next == 'p' { (len, tf!("One character of the Unicode kind {name}.")) } else { (len, tf!("One character not of the Unicode kind {name}.")) }
        }
        'k' => {
            let end = (i + 2..chars.len()).find(|&k| chars[k].1 == '>').map_or(chars.len(), |k| k + 1);
            (end - i, tr("A back-reference to an earlier group: the tester's engine doesn't have these.").to_string())
        }
        '1'..='9' => (2, tf!("A back-reference to group {next}: the tester's engine doesn't have these.")),
        c if !c.is_alphanumeric() => (2, tf!("The character {} itself.", quote(&c.to_string()))),
        c => (2, tf!("The escape \\{c}, which this engine doesn't know.")),
    }
}

/// A `[...]` class at `i`.
fn class(chars: &[(usize, char)], i: usize) -> (usize, String) {
    let mut k = i + 1;
    let negated = chars.get(k).is_some_and(|c| c.1 == '^');
    if negated {
        k += 1;
    }
    let mut items: Vec<String> = Vec::new();
    let mut first = true;
    let mut depth = 1;
    while k < chars.len() {
        let c = chars[k].1;
        if c == ']' && !first {
            depth -= 1;
            k += 1;
            if depth == 0 {
                break;
            }
            continue;
        }
        first = false;
        match c {
            '[' if chars.get(k + 1).is_some_and(|c| c.1 == ':') => {
                let end = (k + 2..chars.len().saturating_sub(1)).find(|&j| chars[j].1 == ':' && chars[j + 1].1 == ']').map_or(chars.len(), |j| j + 2);
                let name: String = chars[k + 2..end.saturating_sub(2).max(k + 2)].iter().map(|c| c.1).collect();
                items.push(tf!("the {name} characters"));
                k = end;
            }
            '[' => {
                depth += 1;
                k += 1;
            }
            '\\' => {
                let (len, _) = escape(chars, k);
                let esc: String = chars[k..(k + len).min(chars.len())].iter().map(|c| c.1).collect();
                let word = chars.get(k + 1).and_then(|c| name_of(c.1)).unwrap_or_else(|| quote(&esc));
                items.push(word);
                k += len;
            }
            _ => {
                // A range a-z, or one character.
                if chars.get(k + 1).is_some_and(|d| d.1 == '-') && chars.get(k + 2).is_some_and(|d| d.1 != ']') {
                    let to = chars[k + 2].1;
                    items.push(tf!("{} to {}", quote(&c.to_string()), quote(&to.to_string())));
                    k += 3;
                } else {
                    items.push(quote(&c.to_string()));
                    k += 1;
                }
            }
        }
    }
    let list = items.join(", ");
    let words = if depth > 0 {
        tr("A class of characters that is never closed: the pattern is wrong here.").to_string()
    } else if negated {
        tf!("Any one character except: {list}.")
    } else {
        tf!("Any one of: {list}.")
    };
    (k - i, words)
}

/// The opening of a group at `i`: its length, what it says, and whether it captures.
fn group_open(chars: &[(usize, char)], i: usize) -> (usize, String, bool) {
    let rest: String = chars[i + 1..].iter().take(4).map(|c| c.1).collect();
    let name_to = |from: usize| -> (usize, String) {
        let end = (from..chars.len()).find(|&k| chars[k].1 == '>').map_or(chars.len(), |k| k + 1);
        (end - i, chars[from..end.saturating_sub(1).max(from)].iter().map(|c| c.1).collect())
    };
    if rest.starts_with("?:") {
        (3, tr("A group that doesn't capture, only holds its parts together.").to_string(), false)
    } else if rest.starts_with("?=") {
        (3, tr("Look-ahead: what follows must be this, which isn't used up. The tester's engine doesn't have look-arounds.").to_string(), false)
    } else if rest.starts_with("?!") {
        (3, tr("Negative look-ahead: what follows must not be this. The tester's engine doesn't have look-arounds.").to_string(), false)
    } else if rest.starts_with("?<=") {
        (4, tr("Look-behind: what comes before must be this. The tester's engine doesn't have look-arounds.").to_string(), false)
    } else if rest.starts_with("?<!") {
        (4, tr("Negative look-behind: what comes before must not be this. The tester's engine doesn't have look-arounds.").to_string(), false)
    } else if rest.starts_with("?P<") || rest.starts_with("?<") {
        let from = i + if rest.starts_with("?P<") { 4 } else { 3 };
        let (len, name) = name_to(from);
        (len, tf!("captured as {}", quote(&name)), true)
    } else if rest.starts_with('?') {
        // Flags: (?i) or (?i:...).
        let mut k = i + 2;
        let mut set = String::new();
        while k < chars.len() && !matches!(chars[k].1, ')' | ':') {
            set.push(chars[k].1);
            k += 1;
        }
        let ends_group = chars.get(k).is_some_and(|c| c.1 == ')');
        let len = (k + 1).min(chars.len()) - i;
        let mut words = Vec::new();
        let mut on = true;
        for f in set.chars() {
            let word = match f {
                '-' => {
                    on = false;
                    continue;
                }
                'i' => tr("ignore case"),
                'm' => tr("^ and $ at each line"),
                's' => tr(". takes line breaks"),
                'x' => tr("ignore white space and comments in the pattern"),
                'U' => tr("swap greedy and lazy"),
                'u' => tr("Unicode"),
                _ => continue,
            };
            words.push(if on { word.to_string() } else { tf!("not {word}") });
        }
        let list = words.join(", ");
        let words = if ends_group { tf!("Flags from here to the end of the group: {list}.") } else { tf!("A group that doesn't capture, with the flags: {list}.") };
        (len, words, false)
    } else {
        (1, tr("a group that captures what it matches").to_string(), true)
    }
}

/// A quantifier at `i`: its length and words, or none if a `{` isn't one.
fn quantifier(chars: &[(usize, char)], i: usize) -> Option<(usize, String)> {
    let (mut len, how) = match chars[i].1 {
        '*' => (1, tr("zero or more times").to_string()),
        '+' => (1, tr("one or more times").to_string()),
        '?' => (1, tr("optionally (zero or one time)").to_string()),
        '{' => {
            let end = (i + 1..chars.len()).find(|&k| chars[k].1 == '}')?;
            let body: String = chars[i + 1..end].iter().map(|c| c.1).collect();
            let (a, b) = match body.split_once(',') {
                Some((a, b)) => (a.trim(), Some(b.trim())),
                None => (body.trim(), None),
            };
            let n: u32 = a.parse().ok()?;
            let how = match b {
                None => tf!("exactly {n} times"),
                Some("") => tf!("{n} or more times"),
                Some(m) => {
                    let m: u32 = m.parse().ok()?;
                    tf!("between {n} and {m} times")
                }
            };
            (end + 1 - i, how)
        }
        _ => return None,
    };
    let lazy = chars.get(i + len).is_some_and(|c| c.1 == '?');
    if lazy {
        len += 1;
    }
    let tail = if lazy { tr("as few as possible (lazy)") } else { tr("as many as possible (greedy)") };
    Some((len, tf!("The part before it, {how}, {tail}.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text<'a>(pattern: &'a str, parts: &[Part]) -> Vec<&'a str> {
        parts.iter().map(|p| &pattern[p.start..p.end]).collect()
    }

    #[test]
    fn a_pattern_is_cut_into_its_parts_with_a_group_before_its_insides() {
        let p = r"^(\w+)@(?:ex|am)ple\.com$";
        let parts = explain(p);
        assert_eq!(text(p, &parts), ["^", r"(\w+)", r"\w", "+", "@", "(?:ex|am)", "ex", "|", "am", "ple", r"\.", "com", "$"]);
        assert_eq!(parts.iter().map(|p| p.depth).collect::<Vec<_>>(), [0, 0, 1, 1, 0, 0, 1, 1, 1, 0, 0, 0, 0]);
        assert!(parts[1].words.starts_with("Group 1"));
        assert!(parts[5].words.contains("doesn't capture"));
    }

    #[test]
    fn quantifiers_say_greedy_or_lazy_and_belong_to_the_last_character() {
        let p = "ab+?c{2,5}d{3}e{4,}";
        let parts = explain(p);
        assert_eq!(text(p, &parts), ["a", "b", "+?", "c", "{2,5}", "d", "{3}", "e", "{4,}"]);
        assert!(parts[2].words.contains("one or more") && parts[2].words.contains("lazy"));
        assert!(parts[4].words.contains("between 2 and 5") && parts[4].words.contains("greedy"));
        assert!(parts[6].words.contains("exactly 3"));
        assert!(parts[8].words.contains("4 or more"));
    }

    #[test]
    fn classes_escapes_and_anchors_are_said() {
        let p = r"[^a-z\d_]\bx\x41\p{L}";
        let parts = explain(p);
        assert_eq!(text(p, &parts), [r"[^a-z\d_]", r"\b", "x", r"\x41", r"\p{L}"]);
        assert!(parts[0].words.starts_with("Any one character except") && parts[0].words.contains("a\u{201D} to \u{201C}z") && parts[0].words.contains("a digit"));
        assert!(parts[1].words.contains("word boundary"));
        assert!(parts[3].words.contains("41"));
        assert!(parts[4].words.contains('L'));
        assert!(explain("[]a]")[0].words.contains("]"));
    }

    #[test]
    fn named_groups_look_arounds_and_flags() {
        let p = "(?P<year>\\d{4})(?=x)(?<!y)(?i)z";
        let parts = explain(p);
        assert_eq!(text(p, &parts)[0], "(?P<year>\\d{4})");
        assert!(parts[0].words.contains("year"));
        let kinds: Vec<&str> = parts.iter().filter(|p| p.depth == 0).map(|p| p.words.as_str()).collect();
        assert!(kinds[1].contains("Look-ahead") && kinds[2].contains("Negative look-behind") && kinds[3].contains("ignore case"));
        assert_eq!(flags(true, false, true).len(), 2);
    }

    #[test]
    fn mistakes_are_pointed_at_and_unicode_text_keeps_its_places() {
        let p = "é(ü";
        let parts = explain(p);
        assert_eq!(&p[parts[0].start..parts[0].end], "é");
        assert!(parts.last().unwrap().words.contains("never closed"));
        assert!(explain("a)")[1].words.contains("no group open"));
        assert!(explain("[a")[0].words.contains("never closed"));
        // A brace that isn't a quantifier is text.
        assert_eq!(explain("a{b").len(), 1);
    }
}

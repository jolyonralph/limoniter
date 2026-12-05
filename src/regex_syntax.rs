//! Regular expressions the way UltraEdit and Unix write them, turned into the syntax of the one engine Limoniter
//! searches with (the `regex` crate's, which is Perl-like). Each translator reads the pattern a character at a time and
//! says where it went wrong, so a mistake in an old saved search points at the place.
//!
//! A pattern that can match a line break (UltraEdit's `^p`, `\n`, `\r\n`, `\s`) is searched in the text with its line ends
//! (see `across_lines`); one that can't is searched a line at a time. A replacement can hold line breaks too.

use std::fmt::Write;

/// The way a pattern is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Syntax {
    /// The engine's own, which is Perl's.
    #[default]
    Perl,
    /// UltraEdit's own: `%`, `$`, `?`, `*`, `^p`, `[~...]`, `^(...^)`.
    UltraEdit,
    /// Unix's basic expressions, as `grep` and `sed` read them: `\(` and `\)` for groups, `\{m,n\}` for counts.
    Unix,
}

impl Syntax {
    pub const ALL: [Syntax; 3] = [Syntax::Perl, Syntax::UltraEdit, Syntax::Unix];

    /// What the settings file calls it.
    pub fn id(self) -> &'static str {
        match self {
            Syntax::Perl => "perl",
            Syntax::UltraEdit => "ultraedit",
            Syntax::Unix => "unix",
        }
    }

    pub fn from_id(id: &str) -> Syntax {
        Syntax::ALL.into_iter().find(|syntax| syntax.id() == id.trim()).unwrap_or_default()
    }

    /// What the choice is called, which is also what is translated.
    pub fn name(self) -> String {
        match self {
            Syntax::Perl => crate::i18n::tr("Perl"),
            Syntax::UltraEdit => crate::i18n::tr("UltraEdit"),
            Syntax::Unix => crate::i18n::tr("Unix"),
        }
        .to_string()
    }
}

/// What's wrong with a pattern and where, as a count of characters from its start (the first is 1).
#[derive(Debug, PartialEq, Eq)]
pub struct Problem {
    pub at: usize,
    pub what: String,
}

impl Problem {
    fn new(at: usize, what: String) -> Problem {
        Problem { at: at + 1, what }
    }

    /// The words shown to the person.
    pub fn said(&self) -> String {
        crate::i18n::tf!("{} (at character {})", self.what, self.at)
    }
}

/// The pattern turned into the engine's syntax.
pub fn translate(syntax: Syntax, pattern: &str) -> Result<String, Problem> {
    match syntax {
        Syntax::Perl => Ok(pattern.to_string()),
        Syntax::UltraEdit => ultra_edit(pattern),
        Syntax::Unix => unix(pattern),
    }
}

/// A replacement turned into what the engine expands: `${1}` for a group, `$$` for a dollar sign. Perl's is its own,
/// with `\n` and `\r` read as line breaks.
pub fn translate_replacement(syntax: Syntax, replacement: &str) -> Result<String, Problem> {
    match syntax {
        Syntax::Perl => Ok(perl_replacement(replacement)),
        Syntax::UltraEdit => ultra_edit_replacement(replacement),
        Syntax::Unix => unix_replacement(replacement),
    }
}

/// Perl's replacement is the engine's own, but `\n` and `\r` in it are line breaks, as people expect.
fn perl_replacement(replacement: &str) -> String {
    let mut out = String::new();
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn literal(out: &mut String, c: char) {
    out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4])));
}

fn literal_in_set(out: &mut String, c: char) {
    // Inside a set the engine gives `\`, `[`, `]`, `^`, `-`, `&` and `~` meanings of their own.
    if matches!(c, '\\' | '[' | ']' | '^' | '-' | '&' | '~') {
        out.push('\\');
    }
    out.push(c);
}

// ---------- UltraEdit ----------

/// What's open at the moment in an UltraEdit pattern.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Group,
    /// `^{ ... ^}`, which may be followed by another to make a choice of several.
    Choice,
}

fn ultra_edit(pattern: &str) -> Result<String, Problem> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut open: Vec<(Open, usize)> = Vec::new();
    // A `^}` just read: the choice stays open in case `^{` comes next, to add another way.
    let mut just_closed = false;
    // Whether the last thing read can be repeated by `+`.
    let mut repeatable = false;
    // Whether the next thing starts the pattern, a group or a way of a choice, where `%` means the start of a line.
    let mut at_start = true;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if just_closed && !(c == '^' && next == Some('{')) {
            out.push(')');
            open.pop();
            just_closed = false;
        }
        match c {
            '%' if at_start => {
                out.push('^');
                repeatable = false;
            }
            '$' if i + 1 == chars.len() || (chars[i + 1] == '^' && matches!(chars.get(i + 2), Some(')' | '}'))) => {
                out.push('$');
                repeatable = false;
            }
            '?' => {
                out.push('.');
                repeatable = true;
            }
            '*' => {
                out.push_str(".*");
                repeatable = false;
            }
            '+' => {
                if !repeatable {
                    return Err(Problem::new(i, crate::i18n::tr("+ needs something before it to repeat").to_string()));
                }
                out.push('+');
                repeatable = false;
            }
            '[' => {
                i = ultra_edit_set(&chars, i, &mut out)?;
                repeatable = true;
                at_start = false;
                continue;
            }
            '^' => {
                let Some(quoted) = next else {
                    return Err(Problem::new(i, crate::i18n::tr("^ needs a character after it").to_string()));
                };
                i += 2;
                match quoted {
                    'b' => out.push_str(r"\x0C"),
                    'p' => out.push_str(r"(?:\r\n|\n|\r)"),
                    'r' => out.push_str(r"\r"),
                    'n' => out.push_str(r"\n"),
                    't' => out.push_str(r"\t"),
                    '(' => {
                        open.push((Open::Group, i - 2));
                        out.push('(');
                        at_start = true;
                        repeatable = false;
                        continue;
                    }
                    ')' => {
                        match open.last() {
                            Some((Open::Group, _)) => {
                                open.pop();
                                out.push(')');
                                repeatable = true;
                            }
                            _ => return Err(Problem::new(i - 2, crate::i18n::tr("^) closes a group that isn't open").to_string())),
                        }
                        at_start = false;
                        continue;
                    }
                    '{' => {
                        if just_closed {
                            out.push('|');
                            just_closed = false;
                        } else {
                            open.push((Open::Choice, i - 2));
                            out.push_str("(?:");
                        }
                        at_start = true;
                        repeatable = false;
                        continue;
                    }
                    '}' => {
                        if !matches!(open.last(), Some((Open::Choice, _))) {
                            return Err(Problem::new(i - 2, crate::i18n::tr("^} ends a choice that isn't open").to_string()));
                        }
                        just_closed = true;
                        repeatable = true;
                        at_start = false;
                        continue;
                    }
                    d if d.is_ascii_digit() && d != '0' => {
                        return Err(Problem::new(i - 2, crate::i18n::tf!("^{d} can only be used in the replacement, not in what's searched for")));
                    }
                    other => literal(&mut out, other),
                }
                repeatable = true;
                at_start = false;
                continue;
            }
            other => {
                literal(&mut out, other);
                repeatable = true;
            }
        }
        at_start = false;
        i += 1;
    }
    if just_closed {
        out.push(')');
        open.pop();
    }
    if let Some((kind, at)) = open.last() {
        let what = if *kind == Open::Group { crate::i18n::tr("^( is never closed by ^)") } else { crate::i18n::tr("^{ is never closed by ^}") };
        return Err(Problem::new(*at, what.to_string()));
    }
    Ok(out)
}

/// A `[...]` set in UltraEdit's pattern, from its `[` at `start`; says where to carry on from.
fn ultra_edit_set(chars: &[char], start: usize, out: &mut String) -> Result<usize, Problem> {
    let mut i = start + 1;
    out.push('[');
    if chars.get(i) == Some(&'~') {
        out.push('^');
        i += 1;
    }
    let body = i;
    while i < chars.len() {
        match chars[i] {
            ']' if i > body => {
                out.push(']');
                return Ok(i + 1);
            }
            '-' if i > body && chars.get(i + 1).is_some_and(|c| *c != ']') => out.push('-'),
            '^' => {
                i += 1;
                match chars.get(i) {
                    Some('t') => out.push_str(r"\t"),
                    Some('r') => out.push_str(r"\r"),
                    Some('n') => out.push_str(r"\n"),
                    Some('b') => out.push_str(r"\x0C"),
                    Some(other) => literal_in_set(out, *other),
                    None => break,
                }
            }
            other => literal_in_set(out, other),
        }
        i += 1;
    }
    Err(Problem::new(start, crate::i18n::tr("[ is never closed by ]").to_string()))
}

fn ultra_edit_replacement(replacement: &str) -> Result<String, Problem> {
    let chars: Vec<char> = replacement.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '^' => {
                let Some(next) = chars.get(i + 1).copied() else {
                    return Err(Problem::new(i, crate::i18n::tr("^ needs a character after it").to_string()));
                };
                match next {
                    d if d.is_ascii_digit() && d != '0' => {
                        let _ = write!(out, "${{{d}}}");
                    }
                    'p' => out.push_str("\r\n"),
                    'r' => out.push('\r'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'b' => out.push('\x0C'),
                    '$' => out.push_str("$$"),
                    other => out.push(other),
                }
                i += 2;
            }
            '$' => {
                out.push_str("$$");
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    Ok(out)
}

// ---------- Unix ----------

/// The names a `[[:name:]]` can have.
const CLASSES: [&str; 12] = ["alnum", "alpha", "blank", "cntrl", "digit", "graph", "lower", "print", "punct", "space", "upper", "xdigit"];

fn unix(pattern: &str) -> Result<String, Problem> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut groups: Vec<usize> = Vec::new();
    let mut repeatable = false;
    // At the start of the pattern or of a group, `^` is an anchor and `*` an ordinary character.
    let mut at_start = true;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let Some(next) = chars.get(i + 1).copied() else {
                    return Err(Problem::new(i, crate::i18n::tr("\\ needs a character after it").to_string()));
                };
                match next {
                    '(' => {
                        groups.push(i);
                        out.push('(');
                        i += 2;
                        at_start = true;
                        repeatable = false;
                        continue;
                    }
                    ')' => {
                        if groups.pop().is_none() {
                            return Err(Problem::new(i, crate::i18n::tr("\\) closes a group that isn't open").to_string()));
                        }
                        out.push(')');
                        repeatable = true;
                    }
                    '{' => {
                        if !repeatable {
                            return Err(Problem::new(i, crate::i18n::tr("\\{ needs something before it to repeat").to_string()));
                        }
                        let Some(end) = (i + 2..chars.len().saturating_sub(1)).find(|j| chars[*j] == '\\' && chars[*j + 1] == '}') else {
                            return Err(Problem::new(i, crate::i18n::tr("\\{ is never closed by \\}").to_string()));
                        };
                        let count: String = chars[i + 2..end].iter().collect();
                        let valid = {
                            let (low, high) = count.split_once(',').map_or((count.as_str(), None), |(a, b)| (a, Some(b)));
                            !low.is_empty() && low.chars().all(|d| d.is_ascii_digit()) && high.is_none_or(|b| b.chars().all(|d| d.is_ascii_digit()))
                        };
                        if !valid {
                            return Err(Problem::new(i, crate::i18n::tf!("\\{{{count}\\}} isn't a count; it should be like \\{{3\\}}, \\{{2,\\}} or \\{{2,5\\}}")));
                        }
                        let _ = write!(out, "{{{count}}}");
                        i = end + 2;
                        repeatable = false;
                        at_start = false;
                        continue;
                    }
                    '}' => return Err(Problem::new(i, crate::i18n::tr("\\} ends a count that isn't open").to_string())),
                    d if d.is_ascii_digit() && d != '0' => {
                        return Err(Problem::new(i, crate::i18n::tf!("\\{d} can only be used in the replacement, not in what's searched for")));
                    }
                    '+' | '?' => {
                        if !repeatable {
                            return Err(Problem::new(i, crate::i18n::tf!("\\{next} needs something before it to repeat")));
                        }
                        out.push(next);
                        repeatable = false;
                    }
                    '|' => {
                        out.push('|');
                        repeatable = false;
                        at_start = true;
                        i += 2;
                        continue;
                    }
                    '<' | '>' => {
                        out.push_str(r"\b");
                        repeatable = false;
                    }
                    'n' => {
                        out.push_str(r"\n");
                        repeatable = true;
                    }
                    't' => {
                        out.push_str(r"\t");
                        repeatable = true;
                    }
                    'w' | 'W' | 's' | 'S' | 'b' | 'B' => {
                        out.push('\\');
                        out.push(next);
                        repeatable = !matches!(next, 'b' | 'B');
                    }
                    other => {
                        literal(&mut out, other);
                        repeatable = true;
                    }
                }
                at_start = false;
                i += 2;
            }
            '^' if at_start => {
                out.push('^');
                repeatable = false;
                i += 1;
            }
            '$' if i + 1 == chars.len() || (chars[i + 1] == '\\' && chars.get(i + 2).is_some_and(|c| matches!(c, ')' | '|'))) => {
                out.push('$');
                repeatable = false;
                i += 1;
                at_start = false;
            }
            '*' if !at_start => {
                if !repeatable {
                    return Err(Problem::new(i, crate::i18n::tr("* needs something before it to repeat").to_string()));
                }
                out.push('*');
                repeatable = false;
                i += 1;
            }
            '.' => {
                out.push('.');
                repeatable = true;
                at_start = false;
                i += 1;
            }
            '[' => {
                i = unix_set(&chars, i, &mut out)?;
                repeatable = true;
                at_start = false;
            }
            other => {
                literal(&mut out, other);
                repeatable = true;
                at_start = false;
                i += 1;
            }
        }
    }
    if let Some(at) = groups.last() {
        return Err(Problem::new(*at, crate::i18n::tr("\\( is never closed by \\)").to_string()));
    }
    Ok(out)
}

/// A `[...]` bracket expression, from its `[` at `start`; says where to carry on from. In Unix's, a backslash is just
/// a backslash, and a `]` straight after the `[` (or the `^`) belongs to the set.
fn unix_set(chars: &[char], start: usize, out: &mut String) -> Result<usize, Problem> {
    let mut i = start + 1;
    out.push('[');
    if chars.get(i) == Some(&'^') {
        out.push('^');
        i += 1;
    }
    let body = i;
    while i < chars.len() {
        match chars[i] {
            ']' if i > body => {
                out.push(']');
                return Ok(i + 1);
            }
            '[' if matches!(chars.get(i + 1), Some(':' | '.' | '=')) => {
                let kind = chars[i + 1];
                let Some(end) = (i + 2..chars.len().saturating_sub(1)).find(|j| chars[*j] == kind && chars[*j + 1] == ']') else {
                    return Err(Problem::new(i, crate::i18n::tr("[ in a set isn't closed").to_string()));
                };
                let name: String = chars[i + 2..end].iter().collect();
                if kind != ':' {
                    return Err(Problem::new(i, crate::i18n::tr("Collating symbols and equivalence classes can't be used").to_string()));
                }
                if !CLASSES.contains(&name.as_str()) {
                    return Err(Problem::new(i, crate::i18n::tf!("[:{name}:] isn't a class of characters; the classes are alnum, alpha, blank, cntrl, digit, graph, lower, print, punct, space, upper and xdigit")));
                }
                let _ = write!(out, "[:{name}:]");
                i = end + 2;
                continue;
            }
            '-' if i > body && chars.get(i + 1).is_some_and(|c| *c != ']') => out.push('-'),
            other => literal_in_set(out, other),
        }
        i += 1;
    }
    Err(Problem::new(start, crate::i18n::tr("[ is never closed by ]").to_string()))
}

fn unix_replacement(replacement: &str) -> Result<String, Problem> {
    let chars: Vec<char> = replacement.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                let Some(next) = chars.get(i + 1).copied() else {
                    return Err(Problem::new(i, crate::i18n::tr("\\ needs a character after it").to_string()));
                };
                match next {
                    d if d.is_ascii_digit() => {
                        let _ = write!(out, "${{{d}}}");
                    }
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '$' => out.push_str("$$"),
                    other => out.push(other),
                }
                i += 2;
            }
            // As in sed and vi, the whole of what matched.
            '&' => {
                out.push_str("${0}");
                i += 1;
            }
            '$' => {
                out.push_str("$$");
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;

    /// Every match of a pattern in a text, in a syntax.
    fn finds(syntax: Syntax, pattern: &str, text: &str) -> Vec<String> {
        let translated = translate(syntax, pattern).unwrap_or_else(|p| panic!("{pattern}: {}", p.what));
        Regex::new(&translated).unwrap_or_else(|e| panic!("{pattern} became {translated}: {e}")).find_iter(text).map(|m| m.as_str().to_string()).collect()
    }

    fn replaced(syntax: Syntax, pattern: &str, replacement: &str, text: &str) -> String {
        let re = Regex::new(&translate(syntax, pattern).unwrap()).unwrap();
        re.replace_all(text, translate_replacement(syntax, replacement).unwrap().as_str()).into_owned()
    }

    fn fails(syntax: Syntax, pattern: &str) -> Problem {
        translate(syntax, pattern).expect_err(pattern)
    }

    use Syntax::{Perl, UltraEdit as U, Unix as X};

    #[test]
    fn the_names_are_kept_and_found_again() {
        for syntax in Syntax::ALL {
            assert_eq!(Syntax::from_id(syntax.id()), syntax);
        }
        assert_eq!(Syntax::from_id("something else"), Perl);
    }

    #[test]
    fn perl_is_left_alone() {
        assert_eq!(translate(Perl, r"a(b|c)\d+").unwrap(), r"a(b|c)\d+");
        assert_eq!(translate_replacement(Perl, "$1-${name}").unwrap(), "$1-${name}");
    }

    // ----- UltraEdit -----

    #[test]
    fn ultraedit_starts_and_ends_of_lines() {
        assert_eq!(finds(U, "%abc", "abc abc"), ["abc"]);
        assert_eq!(finds(U, "abc$", "abc abc"), ["abc"]);
        assert_eq!(finds(U, "%abc$", "abc"), ["abc"]);
        assert!(finds(U, "%abc$", "xabc").is_empty());
        // Elsewhere they are what they look like.
        assert_eq!(finds(U, "a%b", "a%b"), ["a%b"]);
        assert_eq!(finds(U, "$5", "cost $5"), ["$5"]);
    }

    #[test]
    fn ultraedit_wildcards() {
        assert_eq!(finds(U, "a?c", "abc a-c ac"), ["abc", "a-c"]);
        assert!(finds(U, "a?c", "a\nc").is_empty(), "? isn't a new line");
        assert_eq!(finds(U, "a*c", "abbbc\nac"), ["abbbc", "ac"]);
        assert_eq!(finds(U, "a*z", "a\nz"), Vec::<String>::new(), "* stops at the end of a line");
        assert_eq!(finds(U, "ab+c", "ac abc abbbc"), ["abc", "abbbc"]);
        assert_eq!(finds(U, "[0-9]+", "a12b345"), ["12", "345"]);
    }

    #[test]
    fn ultraedit_special_characters() {
        assert_eq!(finds(U, "a^tb", "a\tb"), ["a\tb"]);
        assert_eq!(finds(U, "a^rb", "a\rb"), ["a\rb"]);
        assert_eq!(finds(U, "a^nb", "a\nb"), ["a\nb"]);
        assert_eq!(finds(U, "a^pb", "a\r\nb a\nb"), ["a\r\nb", "a\nb"]);
        assert_eq!(finds(U, "a^bb", "a\x0Cb"), ["a\x0Cb"]);
    }

    #[test]
    fn ultraedit_sets() {
        assert_eq!(finds(U, "[abc]", "xaybzc"), ["a", "b", "c"]);
        assert_eq!(finds(U, "[a-c]+", "xabcx"), ["abc"]);
        assert_eq!(finds(U, "[~abc]", "abxc"), ["x"]);
        assert_eq!(finds(U, "[~0-9]+", "ab12cd"), ["ab", "cd"]);
        // What means something to the engine doesn't in a set.
        assert_eq!(finds(U, "[.\\]+", r"a.\b"), [r".\"]);
        assert_eq!(finds(U, "[a^]]", "a]"), ["a", "]"]);
        assert_eq!(finds(U, "[^t]", "\t"), ["\t"]);
    }

    #[test]
    fn ultraedit_choices_and_groups() {
        assert_eq!(finds(U, "^{cat^}^{dog^}", "a cat and a dog"), ["cat", "dog"]);
        assert_eq!(finds(U, "^{a^}^{b^}^{c^}", "abcd"), ["a", "b", "c"]);
        assert_eq!(finds(U, "x^{1^}^{22^}y", "x1y x22y x3y"), ["x1y", "x22y"]);
        assert_eq!(finds(U, "^(ab^)+", "ababab"), ["ababab"]);
        assert_eq!(finds(U, "^(a^{b^}^{c^}^)d", "abd acd aed"), ["abd", "acd"]);
        assert_eq!(finds(U, "^(%a^)", "aa"), ["a"]);
    }

    #[test]
    fn ultraedit_quotes_the_next_character() {
        assert_eq!(finds(U, "a^?b", "a?b acb"), ["a?b"]);
        assert_eq!(finds(U, "a^*b", "a*b axb"), ["a*b"]);
        assert_eq!(finds(U, "1^+1", "1+1 11"), ["1+1"]);
        assert_eq!(finds(U, "^%x", "%x"), ["%x"]);
        assert_eq!(finds(U, "a^$", "a$"), ["a$"]);
        assert_eq!(finds(U, "^^", "a^b"), ["^"]);
        assert_eq!(finds(U, "^[x^]", "[x]"), ["[x]"]);
    }

    #[test]
    fn ultraedit_plain_characters_that_perl_would_use_are_plain() {
        assert_eq!(finds(U, "a.b", "a.b axb"), ["a.b"]);
        assert_eq!(finds(U, "(a|b){2}", "(a|b){2}"), ["(a|b){2}"]);
        assert_eq!(finds(U, r"\d", r"\d 5"), [r"\d"]);
    }

    #[test]
    fn ultraedit_replacements() {
        assert_eq!(replaced(U, "^([a-z]+^)=^([a-z]+^)", "^2=^1", "left=right"), "right=left");
        assert_eq!(replaced(U, "b", "^t", "abc"), "a\tc");
        assert_eq!(replaced(U, "b", "^^", "abc"), "a^c");
        assert_eq!(replaced(U, "b", "$1", "abc"), "a$1c", "a dollar sign is only a dollar sign");
        assert_eq!(translate_replacement(U, "^p").unwrap(), "\r\n");
        assert_eq!(translate_replacement(U, "^n^r^b").unwrap(), "\n\r\x0C");
        assert_eq!(replaced(U, "^(a^)", "^1^1", "a"), "aa");
    }

    #[test]
    fn ultraedit_mistakes_say_where() {
        assert_eq!(fails(U, "ab^").at, 3);
        assert_eq!(fails(U, "ab[cd").at, 3);
        assert_eq!(fails(U, "a^(b").at, 2);
        assert_eq!(fails(U, "ab^)").at, 3);
        assert_eq!(fails(U, "a^{b").at, 2);
        assert_eq!(fails(U, "ab^}").at, 3);
        assert_eq!(fails(U, "+a").at, 1);
        assert_eq!(fails(U, "ab^1").at, 3);
        assert_eq!(fails(U, "^(a^)^2").at, 6);
        assert!(fails(U, "ab^").said().contains("character 3"));
        assert!(translate_replacement(U, "x^").is_err());
    }

    // ----- Unix -----

    #[test]
    fn unix_groups_and_counts() {
        assert_eq!(finds(X, r"\(ab\)*c", "ababc c"), ["ababc", "c"]);
        assert_eq!(finds(X, r"a\{2\}", "a aa aaa"), ["aa", "aa"]);
        assert_eq!(finds(X, r"a\{2,\}", "a aa aaa"), ["aa", "aaa"]);
        assert_eq!(finds(X, r"a\{1,2\}b", "ab aab aaab"), ["ab", "aab", "aab"]);
        assert_eq!(finds(X, r"\(a\|b\)\{2\}", "abba"), ["ab", "ba"]);
    }

    #[test]
    fn unix_plain_characters_that_perl_would_use_are_plain() {
        assert_eq!(finds(X, "a+b", "a+b aab"), ["a+b"]);
        assert_eq!(finds(X, "a?b", "a?b ab"), ["a?b"]);
        assert_eq!(finds(X, "a|b", "a|b a"), ["a|b"]);
        assert_eq!(finds(X, "(a)", "(a) a"), ["(a)"]);
        assert_eq!(finds(X, "a{2}", "a{2} aa"), ["a{2}"]);
        assert_eq!(finds(X, "[(){}]", "x(y)"), ["(", ")"]);
    }

    #[test]
    fn unix_gnu_extras_with_a_backslash() {
        assert_eq!(finds(X, r"ab\+c", "ac abc abbc"), ["abc", "abbc"]);
        assert_eq!(finds(X, r"ab\?c", "ac abc abbc"), ["ac", "abc"]);
        assert_eq!(finds(X, r"cat\|dog", "cat dog cow"), ["cat", "dog"]);
        assert_eq!(finds(X, r"\<a", "an apple, a bad one"), ["a", "a", "a"]);
        assert_eq!(finds(X, r"d\>", "bad dad dads"), ["d", "d"]);
        assert_eq!(finds(X, r"a\.b", "a.b axb"), ["a.b"]);
        assert_eq!(finds(X, r"\w\+", "ab cd"), ["ab", "cd"]);
    }

    #[test]
    fn unix_anchors_and_stars() {
        assert_eq!(finds(X, "^ab", "ab ab"), ["ab"]);
        assert_eq!(finds(X, "ab$", "ab ab"), ["ab"]);
        assert_eq!(finds(X, "a^b", "a^b"), ["a^b"]);
        assert_eq!(finds(X, "a$b", "a$b"), ["a$b"]);
        assert_eq!(finds(X, "ab*", "a ab abbb"), ["a", "ab", "abbb"]);
        assert_eq!(finds(X, "*a", "*a a"), ["*a"], "a star at the start is a star");
        assert_eq!(finds(X, r"\(*a\)", "*a"), ["*a"]);
        assert_eq!(finds(X, r"^\(a\)$", "a"), ["a"]);
        assert_eq!(finds(X, "a.c", "abc a\nc"), ["abc"]);
    }

    #[test]
    fn unix_classes() {
        assert_eq!(finds(X, "[[:alpha:]]\\+", "ab12cd"), ["ab", "cd"]);
        assert_eq!(finds(X, "[[:digit:]]\\+", "ab12cd345"), ["12", "345"]);
        assert_eq!(finds(X, "[[:space:]]", "a b\tc"), [" ", "\t"]);
        assert_eq!(finds(X, "[[:upper:]][[:lower:]]*", "Hello World"), ["Hello", "World"]);
        assert_eq!(finds(X, "[^[:alnum:]]", "a-b"), ["-"]);
        assert_eq!(finds(X, "[[:alpha:][:digit:]_]\\+", "ab_1 x"), ["ab_1", "x"]);
        assert_eq!(finds(X, "[[:punct:]]", "a,b"), [","]);
        assert_eq!(finds(X, "[[:xdigit:]]\\+", "0xFFg"), ["0", "FF"]);
    }

    #[test]
    fn unix_sets() {
        assert_eq!(finds(X, "[abc]", "xaybzc"), ["a", "b", "c"]);
        assert_eq!(finds(X, "[a-c]\\+", "xabcx"), ["abc"]);
        assert_eq!(finds(X, "[^abc]", "abxc"), ["x"]);
        assert_eq!(finds(X, "[]a]", "]a"), ["]", "a"]);
        assert_eq!(finds(X, "[^]a]", "]ab"), ["b"]);
        assert_eq!(finds(X, r"[\.]", r"a\.b"), ["\\", "."], "a backslash in a set is a backslash");
        assert_eq!(finds(X, "[a-]", "-a"), ["-", "a"]);
    }

    #[test]
    fn unix_replacements() {
        assert_eq!(replaced(X, r"\([a-z]*\)=\([a-z]*\)", r"\2=\1", "left=right"), "right=left");
        assert_eq!(replaced(X, "b", "[&]", "abc"), "a[b]c");
        assert_eq!(replaced(X, "b", r"\&", "abc"), "a&c");
        assert_eq!(replaced(X, "b", r"\\", "abc"), "a\\c");
        assert_eq!(replaced(X, "b", r"\t", "abc"), "a\tc");
        assert_eq!(replaced(X, "b", "$1", "abc"), "a$1c");
        assert_eq!(replaced(X, r"\(a\)\(b\)\(c\)", r"\3\2\1", "abc"), "cba");
        assert!(translate_replacement(X, "x\\").is_err());
    }

    #[test]
    fn unix_mistakes_say_where() {
        assert_eq!(fails(X, r"ab\(c").at, 3);
        assert_eq!(fails(X, r"ab\)").at, 3);
        assert_eq!(fails(X, r"ab\{2").at, 3);
        assert_eq!(fails(X, r"ab\{x\}").at, 3);
        assert_eq!(fails(X, r"\{2\}").at, 1);
        assert_eq!(fails(X, r"a\}").at, 2);
        assert_eq!(fails(X, "ab[cd").at, 3);
        assert_eq!(fails(X, "a[[:nope:]]").at, 3);
        assert_eq!(fails(X, "a[[.x.]]").at, 3);
        assert_eq!(fails(X, r"\(a\)\1").at, 6);
        assert_eq!(fails(X, "ab\\").at, 3);
        assert_eq!(fails(X, r"\(\)*\+").at, 6);
        assert!(fails(X, "ab[cd").said().contains("character 3"));
    }

    // ----- In the editor -----

    use crate::text_buffer::{SearchOptions, TextBuffer};

    fn lines_after(syntax: Syntax, pattern: &str, replacement: &str, lines: &[&str]) -> Result<(usize, Vec<String>), String> {
        let mut buffer = TextBuffer::default();
        buffer.set_content(lines.iter().map(|line| line.to_string()).collect());
        let options = SearchOptions { pattern: pattern.into(), replacement: replacement.into(), regex: true, syntax, ..Default::default() };
        let count = buffer.replace_all(&options)?;
        Ok((count, buffer.all_lines().iter().map(|line| line.to_string()).collect()))
    }

    #[test]
    fn replace_all_works_in_each_syntax() {
        let (count, lines) = lines_after(U, "%^([a-z]+^)=^([a-z]+^)$", "^2=^1", &["left=right", "no match", "x=y=z"]).unwrap();
        assert_eq!((count, lines), (1, vec!["right=left".into(), "no match".into(), "x=y=z".into()]));
        let (count, lines) = lines_after(X, r"^\([a-z]*\)=\([a-z]*\)$", r"\2=\1 (&)", &["left=right"]).unwrap();
        assert_eq!((count, lines), (1, vec!["right=left (left=right)".into()]));
        let (count, lines) = lines_after(Perl, r"^([a-z]+)=([a-z]+)$", "$2=$1", &["left=right"]).unwrap();
        assert_eq!((count, lines), (1, vec!["right=left".into()]));
        // A dollar sign in the replacement is only that, outside Perl's syntax.
        assert_eq!(lines_after(U, "a", "$1", &["a"]).unwrap().1, ["$1"]);
    }

    #[test]
    fn find_reads_the_pattern_in_its_syntax_and_says_what_is_wrong() {
        let mut buffer = TextBuffer::default();
        buffer.set_content(vec!["one (two) three".into()]);
        let find = |syntax, pattern: &str| SearchOptions { pattern: pattern.into(), regex: true, syntax, ..Default::default() };
        // In Unix's syntax the brackets are only brackets, and in Perl's they make a group.
        assert_eq!(buffer.find(&find(X, "(two)")), Ok(true));
        assert_eq!(buffer.selection_text(), "(two)");
        assert_eq!(buffer.find(&find(Perl, r"\((\w+)\)")), Ok(true));
        let wrong = buffer.find(&find(U, "a[b")).unwrap_err();
        assert!(wrong.contains("character 2"), "{wrong}");
        let wrong = buffer.find(&find(X, r"a\(b")).unwrap_err();
        assert!(wrong.contains("character 2"), "{wrong}");
        // A mistake in the replacement is said as well.
        let bad = SearchOptions { pattern: "a".into(), replacement: "^".into(), regex: true, syntax: U, ..Default::default() };
        assert!(buffer.replace_all(&bad).is_err());
        // A line break can go in one, which splits the line.
        assert_eq!(lines_after(U, "a", "x^py", &["bab"]).unwrap().1, ["bx", "yb"]);
    }

    #[test]
    fn whole_word_and_case_still_apply() {
        assert_eq!(lines_after(U, "cat", "dog", &["cat concat Cat"]).unwrap().1, ["dog condog dog"]);
        let mut buffer = TextBuffer::default();
        buffer.set_content(vec!["cat concat".into()]);
        let options = SearchOptions { pattern: "c?t".into(), replacement: "X".into(), regex: true, syntax: U, whole_word: true, match_case: true, ..Default::default() };
        assert_eq!(buffer.replace_all(&options), Ok(1));
        assert_eq!(&*buffer.line(0), "X concat");
    }

    #[test]
    fn the_syntax_is_kept_in_the_settings() {
        assert_eq!(Syntax::from_id(Syntax::UltraEdit.id()), U);
        assert_eq!(Syntax::from_id(" unix\n"), X);
    }
}

//! Sorting lines by a column range or a field, and tidying them (duplicates, blank lines, order). These work on a
//! list of lines and know nothing of the editor, so that they can be tested on their own; the text buffer applies
//! the result as one step of undo.

use std::cmp::Ordering;

/// What of a line a key is made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The whole line.
    Whole,
    /// From one column to another, counting from 1 and including both.
    Columns { from: usize, to: usize },
    /// One field of a line that's split at a delimiter, counting from 1.
    Field { delimiter: Delimiter, number: usize },
}

/// What separates the fields of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delimiter {
    Tab,
    Comma,
    Semicolon,
    /// A run of spaces counts as one, so that columns lined up with spaces work.
    Space,
    Bar,
    /// Whatever was typed, which may be more than one character.
    Typed(String),
}

impl Delimiter {
    /// The delimiters offered by name, apart from a typed one.
    pub const NAMED: [Delimiter; 5] = [Delimiter::Tab, Delimiter::Comma, Delimiter::Semicolon, Delimiter::Space, Delimiter::Bar];

    pub fn name(&self) -> &'static str {
        match self {
            Delimiter::Tab => "Tab",
            Delimiter::Comma => "Comma",
            Delimiter::Semicolon => "Semicolon",
            Delimiter::Space => "Space",
            Delimiter::Bar => "|",
            Delimiter::Typed(_) => "Typed",
        }
    }

    fn fields<'a>(&self, line: &'a str) -> Vec<&'a str> {
        match self {
            Delimiter::Tab => line.split('\t').collect(),
            Delimiter::Comma => line.split(',').collect(),
            Delimiter::Semicolon => line.split(';').collect(),
            Delimiter::Bar => line.split('|').collect(),
            Delimiter::Space => line.split(' ').filter(|piece| !piece.is_empty()).collect(),
            Delimiter::Typed(text) if text.is_empty() => vec![line],
            Delimiter::Typed(text) => line.split(text.as_str()).collect(),
        }
    }
}

impl Part {
    /// The piece of the line this key looks at. A column or field the line doesn't reach is empty.
    pub fn of<'a>(&self, line: &'a str) -> &'a str {
        match self {
            Part::Whole => line,
            Part::Columns { from, to } => {
                let (from, to) = (from.max(&1) - 1, *to.max(&1));
                let start = line.char_indices().nth(from).map_or(line.len(), |(at, _)| at);
                let end = line.char_indices().nth(to).map_or(line.len(), |(at, _)| at);
                if start >= end { "" } else { &line[start..end] }
            }
            Part::Field { delimiter, number } => delimiter.fields(line).get(number.max(&1) - 1).copied().unwrap_or(""),
        }
    }
}

/// How two keys are put in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    /// As text, with capitals counting the same as small letters or not.
    Text { case_sensitive: bool },
    /// By the number the key starts with; the rest of the key breaks a tie, as text. Keys with no number come first.
    Number,
    /// By how many characters the key has.
    Length,
}

/// Everything about how to sort.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortSpec {
    /// The first key, then up to two more that settle a tie.
    pub keys: Vec<Part>,
    pub compare: Compare,
    pub reversed: bool,
    /// Keep only the first of the lines whose keys are all the same.
    pub keep_first: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        SortSpec { keys: vec![Part::Whole], compare: Compare::Text { case_sensitive: false }, reversed: false, keep_first: false }
    }
}

/// A key worked out once, so that comparing it is quick.
#[derive(Clone, Debug)]
enum Value {
    Text(String),
    Number(Option<f64>, String),
    Length(usize),
}

/// The number a piece of text starts with (after any spaces), and what follows it.
pub fn leading_number(text: &str) -> (Option<f64>, &str) {
    let trimmed = text.trim_start();
    let bytes = trimmed.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'-' | b'+')) {
        end = 1;
    }
    let digits_from = end;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    let mut digits = end - digits_from;
    if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
        end += 1;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return (None, trimmed);
    }
    match trimmed[..end].parse::<f64>() {
        Ok(number) => (Some(number), &trimmed[end..]),
        Err(_) => (None, trimmed),
    }
}

impl Value {
    fn make(piece: &str, compare: Compare) -> Value {
        match compare {
            Compare::Text { case_sensitive: true } => Value::Text(piece.to_string()),
            Compare::Text { case_sensitive: false } => Value::Text(piece.to_lowercase()),
            Compare::Number => {
                let (number, rest) = leading_number(piece);
                Value::Number(number, rest.to_lowercase())
            }
            Compare::Length => Value::Length(piece.chars().count()),
        }
    }

    fn order(&self, other: &Value) -> Ordering {
        match (self, other) {
            (Value::Text(a), Value::Text(b)) => a.cmp(b),
            (Value::Number(a, rest_a), Value::Number(b, rest_b)) => {
                let by_number = match (a, b) {
                    (None, None) => Ordering::Equal,
                    (None, Some(_)) => Ordering::Less,
                    (Some(_), None) => Ordering::Greater,
                    (Some(a), Some(b)) => a.total_cmp(b),
                };
                by_number.then_with(|| rest_a.cmp(rest_b))
            }
            (Value::Length(a), Value::Length(b)) => a.cmp(b),
            _ => Ordering::Equal,
        }
    }
}

/// The keys of one line, worked out once, for putting lines in order a few at a time (as a file too large to hold is).
pub struct Keys(Vec<Value>);

impl Keys {
    pub fn of(line: &str, spec: &SortSpec) -> Keys {
        let whole = [Part::Whole];
        let keys: &[Part] = if spec.keys.is_empty() { &whole } else { &spec.keys };
        Keys(keys.iter().map(|key| Value::make(key.of(line), spec.compare)).collect())
    }

    /// How two lines are put in order by the spec, as `sort` would, with the sort being reversed if it says so.
    pub fn order(&self, other: &Keys, spec: &SortSpec) -> Ordering {
        let result = self.same_keys(other);
        if spec.reversed { result.reverse() } else { result }
    }

    /// The order without the spec's reversing, which is also whether two lines count as the same.
    pub fn same_keys(&self, other: &Keys) -> Ordering {
        self.0.iter().zip(&other.0).map(|(a, b)| a.order(b)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
    }
}

/// The lines in the order the spec asks for, which is stable: lines that tie keep the order they had.
pub fn sort(lines: Vec<String>, spec: &SortSpec) -> Vec<String> {
    let whole = [Part::Whole];
    let keys: &[Part] = if spec.keys.is_empty() { &whole } else { &spec.keys };
    let mut keyed: Vec<(Vec<Value>, String)> = lines.into_iter().map(|line| (keys.iter().map(|key| Value::make(key.of(&line), spec.compare)).collect(), line)).collect();
    let order = |a: &[Value], b: &[Value]| a.iter().zip(b).map(|(a, b)| a.order(b)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal);
    keyed.sort_by(|a, b| {
        let result = order(&a.0, &b.0);
        if spec.reversed { result.reverse() } else { result }
    });
    if spec.keep_first {
        let mut kept: Vec<(Vec<Value>, String)> = Vec::with_capacity(keyed.len());
        for item in keyed {
            if kept.last().is_none_or(|last| order(&last.0, &item.0).is_ne()) {
                kept.push(item);
            }
        }
        keyed = kept;
    }
    keyed.into_iter().map(|(_, line)| line).collect()
}

/// A way of tidying lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tidy {
    /// Every line that has appeared before goes.
    Duplicates,
    /// A line the same as the one just above goes.
    NextToEachOther,
    /// Lines with nothing in them, or only spaces and tabs.
    BlankLines,
    Reverse,
    Shuffle,
}

/// The lines tidied. `seed` only matters for a shuffle.
pub fn tidy(lines: Vec<String>, how: Tidy, seed: u64) -> Vec<String> {
    match how {
        Tidy::Duplicates => {
            let mut seen = std::collections::HashSet::new();
            lines.into_iter().filter(|line| seen.insert(line.clone())).collect()
        }
        Tidy::NextToEachOther => {
            let mut result: Vec<String> = Vec::with_capacity(lines.len());
            for line in lines {
                if result.last() != Some(&line) {
                    result.push(line);
                }
            }
            result
        }
        Tidy::BlankLines => lines.into_iter().filter(|line| !line.trim_matches([' ', '\t']).is_empty()).collect(),
        Tidy::Reverse => lines.into_iter().rev().collect(),
        Tidy::Shuffle => shuffle(lines, seed),
    }
}

/// A fair shuffle (Fisher and Yates') driven by a small generator, so the same seed gives the same order.
pub fn shuffle(mut lines: Vec<String>, seed: u64) -> Vec<String> {
    let mut state = seed | 1;
    let mut next = || {
        // xorshift64*: plenty random for putting lines in a different order.
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    for at in (1..lines.len()).rev() {
        let pick = (next() % (at as u64 + 1)) as usize;
        lines.swap(at, pick);
    }
    lines
}

/// A seed that differs every time, for a shuffle.
pub fn fresh_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(String::from).collect()
    }

    fn field(number: usize, delimiter: Delimiter) -> Part {
        Part::Field { delimiter, number }
    }

    #[test]
    fn a_field_sort_breaks_ties_with_a_second_key() {
        let input = lines("b,2\na,2\nc,1\na,1");
        let spec = SortSpec { keys: vec![field(2, Delimiter::Comma), field(1, Delimiter::Comma)], ..SortSpec::default() };
        assert_eq!(sort(input, &spec), lines("a,1\nc,1\na,2\nb,2"));
    }

    #[test]
    fn numbers_sort_by_value_not_by_letters() {
        let spec = SortSpec { compare: Compare::Number, ..SortSpec::default() };
        assert_eq!(sort(lines("10 b\n9 z\n-3 q\nno number\n9 a\n2.5"), &spec), lines("no number\n-3 q\n2.5\n9 a\n9 z\n10 b"));
        // As text the same lines would put 10 before 9.
        assert_eq!(sort(lines("10\n9"), &SortSpec::default()), lines("10\n9"));
    }

    #[test]
    fn leading_numbers_are_read_with_signs_and_points() {
        assert_eq!(leading_number("  -12.5kg"), (Some(-12.5), "kg"));
        assert_eq!(leading_number("+7"), (Some(7.0), ""));
        assert_eq!(leading_number("3."), (Some(3.0), "."));
        assert_eq!(leading_number("-x"), (None, "-x"));
        assert_eq!(leading_number(""), (None, ""));
    }

    #[test]
    fn a_column_range_sorts_by_those_columns_only() {
        let spec = SortSpec { keys: vec![Part::Columns { from: 3, to: 4 }], ..SortSpec::default() };
        assert_eq!(sort(lines("zzbb\naaza\nyyaa"), &spec), lines("yyaa\nzzbb\naaza"));
        assert_eq!(Part::Columns { from: 3, to: 9 }.of("abcd"), "cd", "a range past the end stops at the end");
        assert_eq!(Part::Columns { from: 6, to: 9 }.of("abcd"), "", "a range wholly past the end is empty");
        assert_eq!(Part::Columns { from: 2, to: 2 }.of("a\u{E9}c"), "\u{E9}", "columns count characters, not bytes");
    }

    #[test]
    fn capitals_count_unless_asked_for() {
        let input = lines("b\nA\na\nB");
        assert_eq!(sort(input.clone(), &SortSpec::default()), lines("A\na\nb\nB"), "stable among a and A");
        let strict = SortSpec { compare: Compare::Text { case_sensitive: true }, ..SortSpec::default() };
        assert_eq!(sort(input, &strict), lines("A\nB\na\nb"));
    }

    #[test]
    fn length_sorts_shortest_first_and_keeps_ties_in_order() {
        let spec = SortSpec { compare: Compare::Length, ..SortSpec::default() };
        assert_eq!(sort(lines("ccc\nb\naa\nz"), &spec), lines("b\nz\naa\nccc"));
    }

    #[test]
    fn reversed_keeps_ties_in_their_first_order() {
        let spec = SortSpec { keys: vec![field(1, Delimiter::Tab)], reversed: true, ..SortSpec::default() };
        assert_eq!(sort(lines("a\t1\nb\t2\na\t3"), &spec), lines("b\t2\na\t1\na\t3"));
    }

    #[test]
    fn keep_first_drops_later_lines_with_the_same_key() {
        let spec = SortSpec { keys: vec![field(1, Delimiter::Comma)], keep_first: true, ..SortSpec::default() };
        assert_eq!(sort(lines("b,1\na,1\nB,2\na,3"), &spec), lines("a,1\nb,1"));
        let two = SortSpec { keys: vec![field(1, Delimiter::Comma), field(2, Delimiter::Comma)], keep_first: true, ..SortSpec::default() };
        assert_eq!(sort(lines("a,1\na,2\na,1"), &two), lines("a,1\na,2"), "both keys must match");
    }

    #[test]
    fn fields_split_at_each_kind_of_delimiter() {
        assert_eq!(field(2, Delimiter::Space).of("a   b  c"), "b", "runs of spaces count as one");
        assert_eq!(field(2, Delimiter::Bar).of("a|b|c"), "b");
        assert_eq!(field(3, Delimiter::Semicolon).of("a;b"), "", "a missing field is empty");
        assert_eq!(field(2, Delimiter::Typed("::".into())).of("a::b::c"), "b");
        assert_eq!(field(1, Delimiter::Typed(String::new())).of("whole"), "whole");
    }

    #[test]
    fn duplicates_go_keeping_the_first_or_only_those_side_by_side() {
        let input = lines("a\nb\na\na\nc\nb");
        assert_eq!(tidy(input.clone(), Tidy::Duplicates, 0), lines("a\nb\nc"));
        assert_eq!(tidy(input, Tidy::NextToEachOther, 0), lines("a\nb\na\nc\nb"));
    }

    #[test]
    fn blank_lines_include_those_with_only_spaces() {
        assert_eq!(tidy(lines("a\n\n  \t\nb"), Tidy::BlankLines, 0), lines("a\nb"));
    }

    #[test]
    fn reverse_and_shuffle_keep_every_line() {
        let input = lines("1\n2\n3\n4\n5\n6\n7\n8");
        assert_eq!(tidy(input.clone(), Tidy::Reverse, 0), lines("8\n7\n6\n5\n4\n3\n2\n1"));
        let mut shuffled = tidy(input.clone(), Tidy::Shuffle, 7);
        assert_eq!(shuffled, tidy(input.clone(), Tidy::Shuffle, 7), "the same seed gives the same order");
        assert!((1..20).any(|seed| tidy(input.clone(), Tidy::Shuffle, seed) != input), "some seed moves something");
        shuffled.sort();
        assert_eq!(shuffled, input);
    }
}

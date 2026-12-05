//! A JSON reader that keeps where everything is: the byte span of each key and each value, and of the comma after
//! it. serde_json doesn't give spans, and the JSON tree edits the document by changing only the span that has to
//! change, so the rest of the file keeps its layout, comments and key order. It reads JSON as VS Code reads its own
//! files: `//` and `/* */` comments and a comma left after the last item are allowed. Numbers stay as written (a
//! number too large for any machine type is still the digits it was). There is no recursion, so a deeply nested
//! file can't overflow the stack.

use crate::i18n::tr;

/// Marks "none" in the `u32` fields.
pub const NONE: u32 = u32::MAX;

/// The most text it reads: spans are held as `u32`.
pub const MOST_BYTES: usize = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
}

impl Ty {
    pub fn is_container(self) -> bool {
        matches!(self, Ty::Object | Ty::Array)
    }

    pub fn name(self) -> &'static str {
        match self {
            Ty::Object => "object",
            Ty::Array => "array",
            Ty::String => "string",
            Ty::Number => "number",
            Ty::Bool => "boolean",
            Ty::Null => "null",
        }
    }
}

/// One value, in the order the file holds them (a container, then everything in it).
#[derive(Clone, Debug)]
pub struct Node {
    pub ty: Ty,
    pub parent: u32,
    pub depth: u32,
    /// The index after this value's last descendant: the next sibling, if there is one.
    pub end: u32,
    pub children: u32,
    /// Its place in its parent.
    pub index: u32,
    /// The key as written, quotes and all (an object's members only).
    pub key: (u32, u32),
    /// The value as written.
    pub value: (u32, u32),
    /// The comma after this member or element, if there is one.
    pub comma: u32,
    /// Identifies the place in the file by the keys and indexes leading to it, so open and closed state survives edits.
    pub phash: u64,
}

impl Node {
    pub fn has_key(&self) -> bool {
        self.key.0 != NONE
    }

    /// Where the member starts: its key, or for an element its value.
    pub fn start(&self) -> usize {
        if self.has_key() { self.key.0 as usize } else { self.value.0 as usize }
    }

    pub fn stop(&self) -> usize {
        self.value.1 as usize
    }

    pub fn comma_at(&self) -> Option<usize> {
        (self.comma != NONE).then_some(self.comma as usize)
    }

    pub fn is_container(&self) -> bool {
        self.ty.is_container()
    }
}

pub struct Parsed {
    pub nodes: Vec<Node>,
}

#[derive(Debug)]
pub struct ParseError {
    pub offset: usize,
    pub message: String,
}

fn fail<T>(offset: usize, message: &str) -> Result<T, ParseError> {
    Err(ParseError { offset, message: tr(message).to_string() })
}

fn mix_hash(parent: u64, bytes: &[u8]) -> u64 {
    let mut h = parent ^ 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (h >> 29)
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    /// Past spaces, line ends and comments.
    fn skip(&mut self) -> Result<(), ParseError> {
        loop {
            match self.b.get(self.i) {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.i += 1,
                // A byte order mark.
                Some(0xEF) if self.b[self.i..].starts_with(&[0xEF, 0xBB, 0xBF]) => self.i += 3,
                Some(b'/') => match self.b.get(self.i + 1) {
                    Some(b'/') => {
                        while self.b.get(self.i).is_some_and(|c| *c != b'\n') {
                            self.i += 1;
                        }
                    }
                    Some(b'*') => {
                        let start = self.i;
                        self.i += 2;
                        loop {
                            match self.b.get(self.i) {
                                None => return fail(start, "This comment never ends"),
                                Some(b'*') if self.b.get(self.i + 1) == Some(&b'/') => {
                                    self.i += 2;
                                    break;
                                }
                                _ => self.i += 1,
                            }
                        }
                    }
                    _ => return Ok(()),
                },
                _ => return Ok(()),
            }
        }
    }

    /// A string starting at the quote the reader is on.
    fn string(&mut self) -> Result<(), ParseError> {
        let start = self.i;
        self.i += 1;
        loop {
            match self.b.get(self.i) {
                None => return fail(start, "This string never ends"),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(());
                }
                Some(b'\\') => match self.b.get(self.i + 1) {
                    Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => self.i += 2,
                    Some(b'u') => {
                        if self.b.len() < self.i + 6 || !self.b[self.i + 2..self.i + 6].iter().all(u8::is_ascii_hexdigit) {
                            return fail(self.i, "A \\u escape needs four hexadecimal digits");
                        }
                        self.i += 6;
                    }
                    _ => return fail(self.i, "That isn't a valid escape in a string"),
                },
                Some(c) if *c < 0x20 => return fail(self.i, "A string can't hold a raw line end or control character; write it as an escape"),
                _ => self.i += 1,
            }
        }
    }

    fn number(&mut self) -> Result<(), ParseError> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        let digits = |r: &mut Self| {
            let from = r.i;
            while r.b.get(r.i).is_some_and(u8::is_ascii_digit) {
                r.i += 1;
            }
            r.i - from
        };
        match self.b.get(self.i) {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                digits(self);
            }
            _ => return fail(start, "Expected a value"),
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if digits(self) == 0 {
                return fail(start, "This number has no digits after its point");
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if digits(self) == 0 {
                return fail(start, "This number has no digits in its exponent");
            }
        }
        if self.b.get(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'.') {
            return fail(start, "This isn't a number JSON can hold");
        }
        Ok(())
    }

    fn word(&mut self, word: &str) -> Result<(), ParseError> {
        if self.b[self.i..].starts_with(word.as_bytes()) && !self.b.get(self.i + word.len()).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            self.i += word.len();
            Ok(())
        } else {
            fail(self.i, "Expected a value")
        }
    }
}

enum State {
    Value,
    Member,
    After,
}

/// Reads one JSON value (with the comments and trailing commas VS Code allows), recording where everything is.
pub fn parse(text: &str) -> Result<Parsed, ParseError> {
    if text.len() > MOST_BYTES {
        return fail(0, "This file is too large to read as a tree");
    }
    let mut r = Reader { b: text.as_bytes(), i: 0 };
    let mut nodes: Vec<Node> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut key = (NONE, NONE);
    let mut last = NONE as usize;
    let mut state = State::Value;
    let blank = |ty: Ty, parent: u32, depth: usize, key: (u32, u32), start: usize| Node { ty, parent, depth: depth as u32, end: 0, children: 0, index: 0, key, value: (start as u32, start as u32), comma: NONE, phash: 0 };
    loop {
        match state {
            State::Value => {
                r.skip()?;
                let Some(&c) = r.b.get(r.i) else { return fail(r.i, "Expected a value") };
                let start = r.i;
                let parent = stack.last().map_or(NONE, |p| *p as u32);
                let mut node = blank(Ty::Null, parent, stack.len(), key, start);
                key = (NONE, NONE);
                if let Some(&p) = stack.last() {
                    node.index = nodes[p].children;
                    let seg = if node.has_key() { mix_hash(0x6b, &r.b[node.key.0 as usize..node.key.1 as usize]) } else { u64::from(node.index) ^ 0x1d };
                    node.phash = mix_hash(nodes[p].phash ^ seg, b"/");
                    nodes[p].children += 1;
                } else {
                    node.phash = 0x5151;
                }
                let at = nodes.len();
                match c {
                    b'{' | b'[' => {
                        node.ty = if c == b'{' { Ty::Object } else { Ty::Array };
                        nodes.push(node);
                        stack.push(at);
                        r.i += 1;
                        r.skip()?;
                        let closer = if c == b'{' { b'}' } else { b']' };
                        if r.b.get(r.i) == Some(&closer) {
                            close(&mut nodes, &mut stack, &mut r, &mut last);
                            state = State::After;
                        } else {
                            state = State::Member;
                        }
                        if stack.len() > 100_000 {
                            return fail(start, "This is nested too deeply to read");
                        }
                        continue;
                    }
                    b'"' => {
                        r.string()?;
                        node.ty = Ty::String;
                    }
                    b't' => {
                        r.word("true")?;
                        node.ty = Ty::Bool;
                    }
                    b'f' => {
                        r.word("false")?;
                        node.ty = Ty::Bool;
                    }
                    b'n' => {
                        r.word("null")?;
                        node.ty = Ty::Null;
                    }
                    b'-' | b'0'..=b'9' => {
                        r.number()?;
                        node.ty = Ty::Number;
                    }
                    _ => return fail(start, "Expected a value"),
                }
                node.value.1 = r.i as u32;
                node.end = at as u32 + 1;
                nodes.push(node);
                last = at;
                state = State::After;
            }
            State::Member => {
                let top = *stack.last().expect("a member is inside something");
                if nodes[top].ty == Ty::Object {
                    if r.b.get(r.i) != Some(&b'"') {
                        return fail(r.i, "Expected a key in quotes");
                    }
                    let start = r.i;
                    r.string()?;
                    key = (start as u32, r.i as u32);
                    r.skip()?;
                    if r.b.get(r.i) != Some(&b':') {
                        return fail(r.i, "Expected a colon after the key");
                    }
                    r.i += 1;
                }
                state = State::Value;
            }
            State::After => {
                if stack.is_empty() {
                    r.skip()?;
                    if r.i < r.b.len() {
                        return fail(r.i, "There is more text after the end of the value");
                    }
                    break;
                }
                r.skip()?;
                let top = *stack.last().expect("checked");
                let closer = if nodes[top].ty == Ty::Object { b'}' } else { b']' };
                match r.b.get(r.i) {
                    Some(b',') => {
                        nodes[last].comma = r.i as u32;
                        r.i += 1;
                        r.skip()?;
                        if r.b.get(r.i) == Some(&closer) {
                            close(&mut nodes, &mut stack, &mut r, &mut last);
                        } else {
                            state = State::Member;
                        }
                    }
                    Some(&c) if c == closer => close(&mut nodes, &mut stack, &mut r, &mut last),
                    None => return fail(r.i, "The text ends before this is closed"),
                    Some(_) => return fail(r.i, if closer == b'}' { "Expected a comma or a closing brace" } else { "Expected a comma or a closing bracket" }),
                }
            }
        }
    }
    Ok(Parsed { nodes })
}

/// Ends the container on top of the stack, the reader being on its closing bracket.
fn close(nodes: &mut [Node], stack: &mut Vec<usize>, r: &mut Reader<'_>, last: &mut usize) {
    let top = stack.pop().expect("a container is open");
    r.i += 1;
    nodes[top].value.1 = r.i as u32;
    nodes[top].end = nodes.len() as u32;
    *last = top;
}

/// A string as written (quotes and all) turned into the text it stands for.
pub fn unescape(token: &str) -> String {
    let inner = token.strip_prefix('"').unwrap_or(token);
    let inner = inner.strip_suffix('"').unwrap_or(inner);
    if !inner.contains('\\') {
        return inner.to_string();
    }
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                let unit = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                if (0xD800..0xDC00).contains(&unit) {
                    // A high surrogate wants a low one right after it.
                    let rest = chars.as_str();
                    let low = rest.strip_prefix("\\u").and_then(|r| r.get(..4)).and_then(|h| u32::from_str_radix(h, 16).ok()).filter(|l| (0xDC00..0xE000).contains(l));
                    match low {
                        Some(low) => {
                            chars.by_ref().take(6).for_each(drop);
                            out.push(char::from_u32(0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00)).unwrap_or('\u{FFFD}'));
                        }
                        None => out.push('\u{FFFD}'),
                    }
                } else {
                    out.push(char::from_u32(unit).unwrap_or('\u{FFFD}'));
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Text as a JSON string, quotes included.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether text is a number as JSON writes them.
pub fn is_number(text: &str) -> bool {
    let mut r = Reader { b: text.as_bytes(), i: 0 };
    !text.is_empty() && r.number().is_ok() && r.i == text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(text: &str, span: (u32, u32)) -> &str {
        &text[span.0 as usize..span.1 as usize]
    }

    #[test]
    fn spans_of_nested_values() {
        let text = "{\n  \"a\": [1, {\"b\": null}],\n  \"c\": \"x\"\n}";
        let p = parse(text).unwrap();
        let n = &p.nodes;
        assert_eq!(n.len(), 6);
        assert_eq!(slice(text, n[0].value), text);
        assert_eq!(slice(text, n[1].key), "\"a\"");
        assert_eq!(slice(text, n[1].value), "[1, {\"b\": null}]");
        assert_eq!(slice(text, n[2].value), "1");
        assert_eq!(slice(text, n[3].value), "{\"b\": null}");
        assert_eq!(slice(text, n[4].key), "\"b\"");
        assert_eq!(slice(text, n[4].value), "null");
        assert_eq!(slice(text, n[5].value), "\"x\"");
        assert_eq!((n[1].end, n[3].end, n[0].end), (5, 5, 6));
        assert_eq!(n[1].children, 2);
        assert_eq!(n[3].parent, 1);
        assert_eq!(n[2].comma, text.find(',').unwrap() as u32);
        assert_eq!(n[5].comma, NONE);
        assert_eq!(n[1].comma_at(), Some(text.find("],").unwrap() + 1));
    }

    #[test]
    fn comments_and_trailing_commas() {
        let text = "// head\n{ /* x */ \"a\": 1, // one\n \"b\": [1, 2, ], }\n// tail";
        let p = parse(text).unwrap();
        assert_eq!(p.nodes.len(), 5);
        assert_eq!(slice(text, p.nodes[2].value), "[1, 2, ]");
        // The comma after the last item is recorded too.
        assert!(p.nodes[4].comma != NONE);
        assert!(p.nodes[2].comma != NONE);
    }

    #[test]
    fn huge_numbers_are_kept_as_written() {
        let text = "[123456789012345678901234567890, -0.5e+300, 1E5, 0]";
        let p = parse(text).unwrap();
        assert_eq!(slice(text, p.nodes[1].value), "123456789012345678901234567890");
        assert_eq!(slice(text, p.nodes[2].value), "-0.5e+300");
        assert!(p.nodes.iter().skip(1).all(|n| n.ty == Ty::Number));
        assert!(is_number("1e6") && is_number("-3.5") && !is_number("01") && !is_number("1.") && !is_number("+1") && !is_number("0x10") && !is_number(""));
    }

    #[test]
    fn unicode_escapes() {
        assert_eq!(unescape(r#""aé\n\"q\" 😀 \ud800""#), "a\u{e9}\n\"q\" \u{1F600} \u{FFFD}");
        assert_eq!(escape("a\"b\\c\n\u{1}\u{e9}\u{1F600}"), "\"a\\\"b\\\\c\\n\\u0001\u{e9}\u{1F600}\"");
        assert_eq!(unescape(&escape("tab\there \"x\" \u{7f}")), "tab\there \"x\" \u{7f}");
        // Multi-byte text keeps its spans on character boundaries.
        let text = "{\"k\u{e9}\": \"\u{1F600}x\"}";
        let p = parse(text).unwrap();
        assert_eq!(slice(text, p.nodes[1].key), "\"k\u{e9}\"");
        assert_eq!(unescape(slice(text, p.nodes[1].value)), "\u{1F600}x");
    }

    #[test]
    fn errors_say_where() {
        for (text, at) in [("{\"a\": }", 6), ("[1 2]", 3), ("{\"a\" 1}", 5), ("", 0), ("[1] x", 4), ("{\"a\": \"b", 6), ("[1,", 3), ("[01]", 1), ("{a: 1}", 1), ("[1, 2}", 5), ("/* open", 0), ("\"a\nb\"", 2)] {
            let e = parse(text).err().unwrap_or_else(|| panic!("{text:?} should not read"));
            assert_eq!(e.offset, at, "{text:?}: {}", e.message);
        }
    }

    #[test]
    fn deep_nesting_does_not_overflow() {
        let text = format!("{}{}", "[".repeat(50_000), "]".repeat(50_000));
        let p = parse(&text).unwrap();
        assert_eq!(p.nodes.len(), 50_000);
        assert_eq!(p.nodes[49_999].depth, 49_999);
    }

    #[test]
    fn paths_hash_by_place_not_by_position_in_the_file() {
        let a = parse("{\"x\": 1, \"y\": [0, 5]}").unwrap();
        let b = parse("{\n \"y\": [0,\n 5], \"x\": 1}").unwrap();
        let find = |p: &Parsed, key: bool, idx: usize| p.nodes.iter().filter(|n| n.has_key() == key).nth(idx).unwrap().phash;
        assert_eq!(find(&a, true, 1), find(&b, true, 0));
        assert_eq!(a.nodes[3].phash, b.nodes[2].phash);
        assert_ne!(a.nodes[2].phash, a.nodes[3].phash);
    }
}

//! The external scanner of tree-sitter-html (`src/scanner.c` and `src/tag.h`): tag names, the end tags HTML lets
//! you leave out, the raw text of `<script>` and `<style>`, and comments, ported to safe Rust.
//!
//! Original: Copyright (c) 2014 Max Brunsfeld. MIT licence (see data/treesitter/LICENSES.txt).

use super::{is_alnum, is_space, valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const START_TAG_NAME: usize = 0;
const SCRIPT_START_TAG_NAME: usize = 1;
const STYLE_START_TAG_NAME: usize = 2;
const END_TAG_NAME: usize = 3;
const ERRONEOUS_END_TAG_NAME: usize = 4;
const SELF_CLOSING_TAG_DELIMITER: usize = 5;
const IMPLICIT_END_TAG: usize = 6;
const RAW_TEXT: usize = 7;
const COMMENT: usize = 8;

/// The tag names the scanner knows, in `tag.h`'s order; the first `VOID_TAGS` are the ones with no end tag.
const NAMES: [&str; 125] = [
    "AREA", "BASE", "BASEFONT", "BGSOUND", "BR", "COL", "COMMAND", "EMBED", "FRAME", "HR", "IMAGE", "IMG", "INPUT",
    "ISINDEX", "KEYGEN", "LINK", "MENUITEM", "META", "NEXTID", "PARAM", "SOURCE", "TRACK", "WBR", "A", "ABBR",
    "ADDRESS", "ARTICLE", "ASIDE", "AUDIO", "B", "BDI", "BDO", "BLOCKQUOTE", "BODY", "BUTTON", "CANVAS", "CAPTION",
    "CITE", "CODE", "COLGROUP", "DATA", "DATALIST", "DD", "DEL", "DETAILS", "DFN", "DIALOG", "DIV", "DL", "DT", "EM",
    "FIELDSET", "FIGCAPTION", "FIGURE", "FOOTER", "FORM", "H1", "H2", "H3", "H4", "H5", "H6", "HEAD", "HEADER",
    "HGROUP", "HTML", "I", "IFRAME", "INS", "KBD", "LABEL", "LEGEND", "LI", "MAIN", "MAP", "MARK", "MATH", "MENU",
    "METER", "NAV", "NOSCRIPT", "OBJECT", "OL", "OPTGROUP", "OPTION", "OUTPUT", "P", "PICTURE", "PRE", "PROGRESS",
    "Q", "RB", "RP", "RT", "RTC", "RUBY", "S", "SAMP", "SCRIPT", "SECTION", "SELECT", "SLOT", "SMALL", "SPAN",
    "STRONG", "STYLE", "SUB", "SUMMARY", "SUP", "SVG", "TABLE", "TBODY", "TD", "TEMPLATE", "TEXTAREA", "TFOOT", "TH",
    "THEAD", "TIME", "TITLE", "TR", "U", "UL", "VAR", "VIDEO",
];
const VOID_TAGS: u8 = 23;
/// A tag not in the list, kept with its name.
const CUSTOM: u8 = 254;
/// A tag the serialized state had no room for (C's `END_`).
const UNKNOWN: u8 = 255;

/// The tags a `<p>` can't hold: one of them closes the paragraph.
const NOT_IN_PARAGRAPHS: [&str; 26] = [
    "ADDRESS", "ARTICLE", "ASIDE", "BLOCKQUOTE", "DETAILS", "DIV", "DL", "FIELDSET", "FIGCAPTION", "FIGURE", "FOOTER",
    "FORM", "H1", "H2", "H3", "H4", "H5", "H6", "HEADER", "HR", "MAIN", "NAV", "OL", "P", "PRE", "SECTION",
];

/// The C serialization buffer's size.
const BUFFER_SIZE: usize = 1024;

#[derive(Clone, PartialEq, Eq, Debug)]
struct Tag {
    kind: u8,
    /// A custom tag's name, upper-cased (empty for the others).
    name: Vec<u8>,
}

impl Tag {
    fn for_name(name: Vec<u8>) -> Tag {
        match NAMES.iter().position(|n| n.as_bytes() == name.as_slice()) {
            Some(kind) => Tag { kind: kind as u8, name: Vec::new() },
            None => Tag { kind: CUSTOM, name },
        }
    }

    fn is(&self, name: &str) -> bool {
        NAMES.get(self.kind as usize) == Some(&name)
    }

    fn is_void(&self) -> bool {
        self.kind < VOID_TAGS
    }

    /// Whether this element can hold `child` without being closed first.
    fn can_contain(&self, child: &Tag) -> bool {
        let child_is = |names: &[&str]| names.iter().any(|n| child.is(n));
        let Some(name) = NAMES.get(self.kind as usize) else { return true };
        match *name {
            "LI" => !child.is("LI"),
            "DT" | "DD" => !child_is(&["DT", "DD"]),
            "P" => !child_is(&NOT_IN_PARAGRAPHS),
            "COLGROUP" => child.is("COL"),
            "RB" | "RT" | "RP" => !child_is(&["RB", "RT", "RP"]),
            "OPTGROUP" => !child.is("OPTGROUP"),
            "TR" => !child.is("TR"),
            "TD" | "TH" => !child_is(&["TD", "TH", "TR"]),
            _ => true,
        }
    }
}

#[derive(Default)]
pub struct Scanner {
    tags: Vec<Tag>,
}

pub fn new() -> Box<dyn ExternalScanner> {
    Box::new(Scanner::default())
}

fn is(c: i32, ch: char) -> bool {
    c == ch as i32
}

fn set(lexer: &mut Lexer, symbol: usize) {
    lexer.result_symbol = symbol as u16;
}

/// Upper-cases a character as C's `towupper` does in the C locale (ASCII letters only).
fn upper(c: i32) -> i32 {
    if (b'a' as i32..=b'z' as i32).contains(&c) {
        c - 32
    } else {
        c
    }
}

/// Reads a tag name, upper-cased; each character is kept as one byte, as the C keeps it in a `char`.
fn scan_tag_name(lexer: &mut Lexer) -> Vec<u8> {
    let mut name = Vec::new();
    while is_alnum(lexer.lookahead) || is(lexer.lookahead, '-') || is(lexer.lookahead, ':') {
        name.push(upper(lexer.lookahead) as u8);
        lexer.advance(false);
    }
    name
}

fn scan_comment(lexer: &mut Lexer) -> bool {
    if !is(lexer.lookahead, '-') {
        return false;
    }
    lexer.advance(false);
    if !is(lexer.lookahead, '-') {
        return false;
    }
    lexer.advance(false);
    let mut dashes = 0;
    while lexer.lookahead != 0 {
        if is(lexer.lookahead, '-') {
            dashes += 1;
        } else if is(lexer.lookahead, '>') && dashes >= 2 {
            set(lexer, COMMENT);
            lexer.advance(false);
            lexer.mark_end();
            return true;
        } else {
            dashes = 0;
        }
        lexer.advance(false);
    }
    false
}

impl Scanner {
    fn scan_raw_text(&mut self, lexer: &mut Lexer) -> bool {
        let Some(last) = self.tags.last() else { return false };
        lexer.mark_end();
        let end_delimiter: &[u8] = if last.is("SCRIPT") { b"</SCRIPT" } else { b"</STYLE" };
        let mut delimiter_index = 0;
        while lexer.lookahead != 0 {
            if upper(lexer.lookahead) == end_delimiter[delimiter_index] as i32 {
                delimiter_index += 1;
                if delimiter_index == end_delimiter.len() {
                    break;
                }
                lexer.advance(false);
            } else {
                delimiter_index = 0;
                lexer.advance(false);
                lexer.mark_end();
            }
        }
        set(lexer, RAW_TEXT);
        true
    }

    fn scan_implicit_end_tag(&mut self, lexer: &mut Lexer) -> bool {
        let mut is_closing_tag = false;
        if is(lexer.lookahead, '/') {
            is_closing_tag = true;
            lexer.advance(false);
        } else if self.tags.last().is_some_and(Tag::is_void) {
            self.tags.pop();
            set(lexer, IMPLICIT_END_TAG);
            return true;
        }
        let name = scan_tag_name(lexer);
        if name.is_empty() && !lexer.eof() {
            return false;
        }
        let next_tag = Tag::for_name(name);
        if is_closing_tag {
            // The tag correctly closes the topmost element on the stack.
            if self.tags.last() == Some(&next_tag) {
                return false;
            }
            // Otherwise, dig deeper and queue implicit end tags (to be nice with malformed HTML).
            if self.tags.iter().any(|t| t.kind == next_tag.kind) {
                self.tags.pop();
                set(lexer, IMPLICIT_END_TAG);
                return true;
            }
        } else if let Some(parent) = self.tags.last() {
            let closes = !parent.can_contain(&next_tag)
                || ((parent.is("HTML") || parent.is("HEAD") || parent.is("BODY")) && lexer.eof());
            if closes {
                self.tags.pop();
                set(lexer, IMPLICIT_END_TAG);
                return true;
            }
        }
        false
    }

    fn scan_start_tag_name(&mut self, lexer: &mut Lexer) -> bool {
        let name = scan_tag_name(lexer);
        if name.is_empty() {
            return false;
        }
        let tag = Tag::for_name(name);
        let symbol = if tag.is("SCRIPT") {
            SCRIPT_START_TAG_NAME
        } else if tag.is("STYLE") {
            STYLE_START_TAG_NAME
        } else {
            START_TAG_NAME
        };
        self.tags.push(tag);
        set(lexer, symbol);
        true
    }

    fn scan_end_tag_name(&mut self, lexer: &mut Lexer) -> bool {
        let name = scan_tag_name(lexer);
        if name.is_empty() {
            return false;
        }
        let tag = Tag::for_name(name);
        if self.tags.last() == Some(&tag) {
            self.tags.pop();
            set(lexer, END_TAG_NAME);
        } else {
            set(lexer, ERRONEOUS_END_TAG_NAME);
        }
        true
    }

    fn scan_self_closing_tag_delimiter(&mut self, lexer: &mut Lexer) -> bool {
        lexer.advance(false);
        if is(lexer.lookahead, '>') {
            lexer.advance(false);
            if !self.tags.is_empty() {
                self.tags.pop();
                set(lexer, SELF_CLOSING_TAG_DELIMITER);
            }
            return true;
        }
        false
    }
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        let v = |i| valid(valid_symbols, i);
        if v(RAW_TEXT) && !v(START_TAG_NAME) && !v(END_TAG_NAME) {
            return self.scan_raw_text(lexer);
        }
        while is_space(lexer.lookahead) {
            lexer.advance(true);
        }
        match lexer.lookahead {
            c if is(c, '<') => {
                lexer.mark_end();
                lexer.advance(false);
                if is(lexer.lookahead, '!') {
                    lexer.advance(false);
                    return scan_comment(lexer);
                }
                if v(IMPLICIT_END_TAG) {
                    return self.scan_implicit_end_tag(lexer);
                }
            }
            0 => {
                if v(IMPLICIT_END_TAG) {
                    return self.scan_implicit_end_tag(lexer);
                }
            }
            c if is(c, '/') => {
                if v(SELF_CLOSING_TAG_DELIMITER) {
                    return self.scan_self_closing_tag_delimiter(lexer);
                }
            }
            _ => {
                if (v(START_TAG_NAME) || v(END_TAG_NAME)) && !v(RAW_TEXT) {
                    return if v(START_TAG_NAME) { self.scan_start_tag_name(lexer) } else { self.scan_end_tag_name(lexer) };
                }
            }
        }
        false
    }

    fn serialize(&self) -> Vec<u8> {
        let tag_count = self.tags.len().min(u16::MAX as usize) as u16;
        let mut buffer = vec![0, 0];
        buffer.extend_from_slice(&tag_count.to_le_bytes());
        let mut serialized: u16 = 0;
        while serialized < tag_count {
            let tag = &self.tags[serialized as usize];
            if tag.kind == CUSTOM {
                let length = tag.name.len().min(u8::MAX as usize);
                if buffer.len() + 2 + length >= BUFFER_SIZE {
                    break;
                }
                buffer.push(tag.kind);
                buffer.push(length as u8);
                buffer.extend_from_slice(&tag.name[..length]);
            } else {
                if buffer.len() + 1 >= BUFFER_SIZE {
                    break;
                }
                buffer.push(tag.kind);
            }
            serialized += 1;
        }
        buffer[0..2].copy_from_slice(&serialized.to_le_bytes());
        buffer
    }

    fn deserialize(&mut self, data: &[u8]) {
        self.tags.clear();
        if data.len() < 4 {
            return;
        }
        let serialized = u16::from_le_bytes([data[0], data[1]]);
        let tag_count = u16::from_le_bytes([data[2], data[3]]);
        let mut at = 4;
        let byte = |at: usize| data.get(at).copied().unwrap_or(0);
        if tag_count == 0 {
            return;
        }
        for _ in 0..serialized {
            let kind = byte(at);
            at += 1;
            let mut name = Vec::new();
            if kind == CUSTOM {
                let length = byte(at) as usize;
                at += 1;
                name = data.get(at..at + length).map_or_else(Vec::new, <[u8]>::to_vec);
                at += length;
            }
            self.tags.push(Tag { kind, name });
        }
        // Tags there was no room to write come back as unknown ones, as in the C.
        for _ in serialized..tag_count {
            self.tags.push(Tag { kind: UNKNOWN, name: Vec::new() });
        }
    }
}

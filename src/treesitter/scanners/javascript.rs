//! The external scanner of tree-sitter-javascript (`src/scanner.c`): automatic semicolons, template text, `?`, HTML
//! comments and JSX text, ported to safe Rust.
//!
//! Original: Copyright (c) 2014 Max Brunsfeld. MIT licence (see data/treesitter/LICENSES.txt).

use super::{is_alpha, is_digit, is_space, valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const AUTOMATIC_SEMICOLON: usize = 0;
const TEMPLATE_CHARS: usize = 1;
const TERNARY_QMARK: usize = 2;
const HTML_COMMENT: usize = 3;
const LOGICAL_OR: usize = 4;
const ESCAPE_SEQUENCE: usize = 5;
const REGEX_PATTERN: usize = 6;
const JSX_TEXT: usize = 7;

pub struct Scanner;

pub fn new() -> Box<dyn ExternalScanner> {
    Box::new(Scanner)
}

fn is(c: i32, ch: char) -> bool {
    c == ch as i32
}

fn is_line_break(c: i32) -> bool {
    is(c, '\n') || c == 0x2028 || c == 0x2029
}

fn set(lexer: &mut Lexer, symbol: usize) {
    lexer.result_symbol = symbol as u16;
}

pub(super) fn scan_template_chars(lexer: &mut Lexer) -> bool {
    set(lexer, TEMPLATE_CHARS);
    let mut has_content = false;
    loop {
        lexer.mark_end();
        let c = lexer.lookahead;
        if is(c, '`') || is(c, '\\') {
            return has_content;
        } else if c == 0 {
            return false;
        } else if is(c, '$') {
            lexer.advance(false);
            if is(lexer.lookahead, '{') {
                return has_content;
            }
        } else {
            lexer.advance(false);
        }
        has_content = true;
    }
}

#[derive(PartialEq)]
enum Whitespace {
    /// A semicolon can't go here: there's a syntax error.
    Reject,
    /// No line break yet: carry on looking.
    NoNewline,
    /// A semicolon can go here.
    Accept,
}

/// With `consume` false, reads only enough to tell whether a comment allows a semicolon.
fn scan_whitespace_and_comments(lexer: &mut Lexer, scanned_comment: &mut bool, consume: bool) -> Whitespace {
    let mut saw_block_newline = false;
    loop {
        while is_space(lexer.lookahead) {
            lexer.advance(true);
        }
        if !is(lexer.lookahead, '/') {
            return Whitespace::Accept;
        }
        lexer.advance(true);
        if is(lexer.lookahead, '/') {
            lexer.advance(true);
            while lexer.lookahead != 0 && !is_line_break(lexer.lookahead) {
                lexer.advance(true);
            }
            *scanned_comment = true;
        } else if is(lexer.lookahead, '*') {
            lexer.advance(true);
            while lexer.lookahead != 0 {
                if is(lexer.lookahead, '*') {
                    lexer.advance(true);
                    if is(lexer.lookahead, '/') {
                        lexer.advance(true);
                        *scanned_comment = true;
                        if !is(lexer.lookahead, '/') && !consume {
                            return if saw_block_newline { Whitespace::Accept } else { Whitespace::NoNewline };
                        }
                        break;
                    }
                } else if is_line_break(lexer.lookahead) {
                    saw_block_newline = true;
                    lexer.advance(true);
                } else {
                    lexer.advance(true);
                }
            }
        } else {
            return Whitespace::Reject;
        }
    }
}

fn scan_automatic_semicolon(lexer: &mut Lexer, comment_condition: bool, scanned_comment: &mut bool) -> bool {
    set(lexer, AUTOMATIC_SEMICOLON);
    lexer.mark_end();
    loop {
        if lexer.lookahead == 0 {
            return true;
        }
        if is(lexer.lookahead, '/') {
            let result = scan_whitespace_and_comments(lexer, scanned_comment, false);
            if result == Whitespace::Reject {
                return false;
            }
            if result == Whitespace::Accept
                && comment_condition
                && !is(lexer.lookahead, ',')
                && !is(lexer.lookahead, '=')
            {
                return true;
            }
        }
        if is(lexer.lookahead, '}') || lexer.is_at_included_range_start() {
            return true;
        }
        if is_line_break(lexer.lookahead) {
            break;
        }
        if !is_space(lexer.lookahead) {
            return false;
        }
        lexer.advance(true);
    }
    lexer.advance(true);
    if scan_whitespace_and_comments(lexer, scanned_comment, true) == Whitespace::Reject {
        return false;
    }
    let Some(c) = char::from_u32(lexer.lookahead as u32) else { return true };
    match c {
        '`' | ',' | ':' | ';' | '*' | '%' | '>' | '<' | '=' | '[' | '(' | '?' | '^' | '|' | '&' | '/' => false,
        // A semicolon goes before a decimal literal, `--`, `++` and a unary `!`, but not a binary `+`, `-` or `!=`.
        '.' => {
            lexer.advance(true);
            is_digit(lexer.lookahead)
        }
        '+' => {
            lexer.advance(true);
            is(lexer.lookahead, '+')
        }
        '-' => {
            lexer.advance(true);
            is(lexer.lookahead, '-')
        }
        '!' => {
            lexer.advance(true);
            !is(lexer.lookahead, '=')
        }
        // Not before `in` or `instanceof`, but before an identifier.
        'i' => {
            lexer.advance(true);
            if !is(lexer.lookahead, 'n') {
                return true;
            }
            lexer.advance(true);
            if !is_alpha(lexer.lookahead) {
                return false;
            }
            for ch in "stanceof".chars() {
                if !is(lexer.lookahead, ch) {
                    return true;
                }
                lexer.advance(true);
            }
            is_alpha(lexer.lookahead)
        }
        _ => true,
    }
}

fn scan_ternary_qmark(lexer: &mut Lexer) -> bool {
    while is_space(lexer.lookahead) {
        lexer.advance(true);
    }
    if !is(lexer.lookahead, '?') {
        return false;
    }
    lexer.advance(false);
    if is(lexer.lookahead, '?') {
        return false;
    }
    lexer.mark_end();
    set(lexer, TERNARY_QMARK);
    if is(lexer.lookahead, '.') {
        lexer.advance(false);
        return is_digit(lexer.lookahead);
    }
    true
}

pub(super) fn scan_html_comment(lexer: &mut Lexer) -> bool {
    while is_space(lexer.lookahead) || lexer.lookahead == 0x2028 || lexer.lookahead == 0x2029 {
        lexer.advance(true);
    }
    let expected = if is(lexer.lookahead, '<') {
        "<!--"
    } else if is(lexer.lookahead, '-') {
        "-->"
    } else {
        return false;
    };
    for ch in expected.chars() {
        if !is(lexer.lookahead, ch) {
            return false;
        }
        lexer.advance(false);
    }
    while lexer.lookahead != 0 && !is_line_break(lexer.lookahead) {
        lexer.advance(false);
    }
    set(lexer, HTML_COMMENT);
    lexer.mark_end();
    true
}

pub(super) fn scan_jsx_text(lexer: &mut Lexer) -> bool {
    // Text is anything but white space at the start of a line (after a line break).
    let mut saw_text = false;
    let mut at_newline = false;
    loop {
        let c = lexer.lookahead;
        if c == 0 || is(c, '<') || is(c, '>') || is(c, '{') || is(c, '}') || is(c, '&') {
            break;
        }
        if is(c, '\n') {
            at_newline = true;
        } else {
            at_newline &= is_space(c);
            if !at_newline {
                saw_text = true;
            }
        }
        lexer.advance(false);
    }
    set(lexer, JSX_TEXT);
    saw_text
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        let v = |i| valid(valid_symbols, i);
        if v(TEMPLATE_CHARS) {
            if v(AUTOMATIC_SEMICOLON) {
                return false;
            }
            return scan_template_chars(lexer);
        }
        if v(JSX_TEXT) && scan_jsx_text(lexer) {
            return true;
        }
        if v(AUTOMATIC_SEMICOLON) {
            let mut scanned_comment = false;
            let found = scan_automatic_semicolon(lexer, !v(LOGICAL_OR), &mut scanned_comment);
            if !found && !scanned_comment && v(TERNARY_QMARK) && is(lexer.lookahead, '?') {
                return scan_ternary_qmark(lexer);
            }
            return found;
        }
        if v(TERNARY_QMARK) {
            return scan_ternary_qmark(lexer);
        }
        if v(HTML_COMMENT) && !v(LOGICAL_OR) && !v(ESCAPE_SEQUENCE) && !v(REGEX_PATTERN) {
            return scan_html_comment(lexer);
        }
        false
    }

    fn serialize(&self) -> Vec<u8> {
        Vec::new()
    }

    fn deserialize(&mut self, _data: &[u8]) {}
}

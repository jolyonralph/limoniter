//! The external scanner of tree-sitter-typescript (`common/scanner.h`, used by both TypeScript and TSX), ported to
//! safe Rust. The template, HTML comment and JSX text parts are the same as JavaScript's and shared with it.
//!
//! Original: Copyright (c) 2017 Max Brunsfeld. MIT licence (see data/treesitter/LICENSES.txt).

use super::javascript::{scan_html_comment, scan_jsx_text, scan_template_chars};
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
const FUNCTION_SIGNATURE_AUTOMATIC_SEMICOLON: usize = 8;

pub struct Scanner;

pub fn new() -> Box<dyn ExternalScanner> {
    Box::new(Scanner)
}

fn is(c: i32, ch: char) -> bool {
    c == ch as i32
}

fn scan_whitespace_and_comments(lexer: &mut Lexer, scanned_comment: &mut bool) -> bool {
    loop {
        while is_space(lexer.lookahead) {
            lexer.advance(true);
        }
        if !is(lexer.lookahead, '/') {
            return true;
        }
        lexer.advance(true);
        if is(lexer.lookahead, '/') {
            lexer.advance(true);
            while lexer.lookahead != 0 && !is(lexer.lookahead, '\n') {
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
                        break;
                    }
                } else {
                    lexer.advance(true);
                }
            }
        } else {
            return false;
        }
    }
}

fn scan_automatic_semicolon(lexer: &mut Lexer, valid_symbols: &[bool], scanned_comment: &mut bool) -> bool {
    let v = |i| valid(valid_symbols, i);
    lexer.result_symbol = AUTOMATIC_SEMICOLON as u16;
    lexer.mark_end();
    loop {
        if lexer.lookahead == 0 {
            return true;
        }
        if is(lexer.lookahead, '}') {
            // No semicolon before a type annotation, as in `type F = ({a}: {a: number}) => number;` (unless `||` is
            // valid, meaning this is a conditional expression).
            loop {
                lexer.advance(true);
                if !is_space(lexer.lookahead) {
                    break;
                }
            }
            if is(lexer.lookahead, ':') {
                return v(LOGICAL_OR);
            }
            return true;
        }
        if !is_space(lexer.lookahead) {
            return false;
        }
        if is(lexer.lookahead, '\n') {
            break;
        }
        lexer.advance(true);
    }
    lexer.advance(true);
    if !scan_whitespace_and_comments(lexer, scanned_comment) {
        return false;
    }
    let Some(c) = char::from_u32(lexer.lookahead as u32) else { return true };
    match c {
        '`' | ',' | '.' | ';' | '*' | '%' | '>' | '<' | '=' | '?' | '^' | '|' | '&' | '/' | ':' => false,
        '{' => !v(FUNCTION_SIGNATURE_AUTOMATIC_SEMICOLON),
        // No semicolon before `[` or `(` in an expression (where `||` would be valid), but one in a type.
        '(' | '[' => !v(LOGICAL_OR),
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
    // Optional chaining.
    if is(lexer.lookahead, '?') || is(lexer.lookahead, '.') {
        return false;
    }
    lexer.mark_end();
    lexer.result_symbol = TERNARY_QMARK as u16;
    // Optional parameters have `?:`, perhaps with space between.
    while is_space(lexer.lookahead) {
        lexer.advance(false);
    }
    if is(lexer.lookahead, ':') || is(lexer.lookahead, ')') || is(lexer.lookahead, ',') {
        return false;
    }
    if is(lexer.lookahead, '.') {
        lexer.advance(false);
        return is_digit(lexer.lookahead);
    }
    true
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
        if v(AUTOMATIC_SEMICOLON) || v(FUNCTION_SIGNATURE_AUTOMATIC_SEMICOLON) {
            let mut scanned_comment = false;
            let found = scan_automatic_semicolon(lexer, valid_symbols, &mut scanned_comment);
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

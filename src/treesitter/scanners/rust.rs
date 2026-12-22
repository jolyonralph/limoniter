//! The external scanner of tree-sitter-rust (`src/scanner.c`), ported to safe Rust.
//!
//! Original: Copyright (c) 2017 Maxim Sokolov. MIT licence (see data/treesitter/LICENSES.txt).

use super::{is_alpha, is_digit, is_space, valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const STRING_CONTENT: usize = 0;
const STRING_CLOSE: usize = 1;
const RAW_STRING_LITERAL_START: usize = 2;
const RAW_STRING_LITERAL_CONTENT: usize = 3;
const RAW_STRING_LITERAL_END: usize = 4;
const FLOAT_LITERAL: usize = 5;
const BLOCK_OUTER_DOC_MARKER: usize = 6;
const BLOCK_INNER_DOC_MARKER: usize = 7;
const BLOCK_COMMENT_CONTENT: usize = 8;
const LINE_DOC_CONTENT: usize = 9;
const ERROR_SENTINEL: usize = 10;

#[derive(Default)]
pub struct Scanner {
    opening_hash_count: u8,
}

pub fn new() -> Box<dyn ExternalScanner> {
    Box::new(Scanner::default())
}

fn is_num_char(c: i32) -> bool {
    c == '_' as i32 || is_digit(c)
}

fn advance(lexer: &mut Lexer) {
    lexer.advance(false);
}

fn is(c: i32, ch: char) -> bool {
    c == ch as i32
}

fn set(lexer: &mut Lexer, symbol: usize) {
    lexer.result_symbol = symbol as u16;
}

fn process_string(lexer: &mut Lexer) -> bool {
    let mut has_content = false;
    loop {
        if is(lexer.lookahead, '"') || is(lexer.lookahead, '\\') {
            break;
        }
        if lexer.eof() {
            return false;
        }
        has_content = true;
        advance(lexer);
    }
    set(lexer, STRING_CONTENT);
    lexer.mark_end();
    has_content
}

impl Scanner {
    fn scan_raw_string_start(&mut self, lexer: &mut Lexer) -> bool {
        if is(lexer.lookahead, 'b') || is(lexer.lookahead, 'c') {
            advance(lexer);
        }
        if !is(lexer.lookahead, 'r') {
            return false;
        }
        advance(lexer);
        let mut count: u8 = 0;
        while is(lexer.lookahead, '#') {
            advance(lexer);
            count = count.wrapping_add(1);
        }
        if !is(lexer.lookahead, '"') {
            return false;
        }
        advance(lexer);
        self.opening_hash_count = count;
        set(lexer, RAW_STRING_LITERAL_START);
        true
    }

    fn scan_raw_string_content(&mut self, lexer: &mut Lexer) -> bool {
        loop {
            if lexer.eof() {
                return false;
            }
            if is(lexer.lookahead, '"') {
                lexer.mark_end();
                advance(lexer);
                let mut hash_count = 0;
                while is(lexer.lookahead, '#') && hash_count < self.opening_hash_count {
                    advance(lexer);
                    hash_count += 1;
                }
                if hash_count == self.opening_hash_count {
                    set(lexer, RAW_STRING_LITERAL_CONTENT);
                    return true;
                }
            } else {
                advance(lexer);
            }
        }
    }

    fn scan_raw_string_end(&mut self, lexer: &mut Lexer) -> bool {
        advance(lexer);
        for _ in 0..self.opening_hash_count {
            advance(lexer);
        }
        set(lexer, RAW_STRING_LITERAL_END);
        true
    }
}

fn process_float_literal(lexer: &mut Lexer) -> bool {
    set(lexer, FLOAT_LITERAL);
    advance(lexer);
    while is_num_char(lexer.lookahead) {
        advance(lexer);
    }
    let mut has_fraction = false;
    let mut has_exponent = false;
    if is(lexer.lookahead, '.') {
        has_fraction = true;
        advance(lexer);
        // A dot followed by a letter, as in `1.max(2)`, is a method call on an integer.
        if is_alpha(lexer.lookahead) || is(lexer.lookahead, '.') {
            return false;
        }
        while is_num_char(lexer.lookahead) {
            advance(lexer);
        }
    }
    lexer.mark_end();
    if is(lexer.lookahead, 'e') || is(lexer.lookahead, 'E') {
        has_exponent = true;
        advance(lexer);
        if is(lexer.lookahead, '+') || is(lexer.lookahead, '-') {
            advance(lexer);
        }
        if !is_num_char(lexer.lookahead) {
            return true;
        }
        advance(lexer);
        while is_num_char(lexer.lookahead) {
            advance(lexer);
        }
        lexer.mark_end();
    }
    if !has_exponent && !has_fraction {
        return false;
    }
    if !is(lexer.lookahead, 'u') && !is(lexer.lookahead, 'i') && !is(lexer.lookahead, 'f') {
        return true;
    }
    advance(lexer);
    if !is_digit(lexer.lookahead) {
        return true;
    }
    while is_digit(lexer.lookahead) {
        advance(lexer);
    }
    lexer.mark_end();
    true
}

fn process_line_doc_content(lexer: &mut Lexer) -> bool {
    set(lexer, LINE_DOC_CONTENT);
    loop {
        if lexer.eof() {
            return true;
        }
        if is(lexer.lookahead, '\n') {
            // The newline belongs to the doc content (useful for Markdown injection).
            advance(lexer);
            return true;
        }
        advance(lexer);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum BlockState {
    LeftForwardSlash,
    LeftAsterisk,
    Continuing,
}

/// C keeps the character in a `char`, so only its low byte is compared.
fn low_byte(c: i32) -> u8 {
    c as u8
}

fn process_block_comment(lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
    let first = low_byte(lexer.lookahead);
    if valid(valid_symbols, BLOCK_INNER_DOC_MARKER) && first == b'!' {
        set(lexer, BLOCK_INNER_DOC_MARKER);
        advance(lexer);
        return true;
    }
    if valid(valid_symbols, BLOCK_OUTER_DOC_MARKER) && first == b'*' {
        advance(lexer);
        lexer.mark_end();
        // `/**/` is an empty comment, and `/***` isn't a doc comment.
        if is(lexer.lookahead, '/') {
            return false;
        }
        if !is(lexer.lookahead, '*') {
            set(lexer, BLOCK_OUTER_DOC_MARKER);
            return true;
        }
    } else {
        advance(lexer);
    }

    if valid(valid_symbols, BLOCK_COMMENT_CONTENT) {
        let mut depth: u32 = 1;
        let mut state = match first {
            b'*' => {
                if is(lexer.lookahead, '/') {
                    // An empty doc comment such as `/*!*/`.
                    return false;
                }
                BlockState::LeftAsterisk
            }
            b'/' => BlockState::LeftForwardSlash,
            _ => BlockState::Continuing,
        };
        // An unclosed comment still counts, so code above the end of one being typed stays coloured.
        while !lexer.eof() && depth != 0 {
            let current = low_byte(lexer.lookahead);
            match state {
                BlockState::LeftForwardSlash => {
                    if current == b'*' {
                        depth += 1;
                    }
                    state = BlockState::Continuing;
                }
                BlockState::LeftAsterisk => {
                    if current == b'*' {
                        lexer.mark_end();
                    } else {
                        if current == b'/' {
                            depth = depth.wrapping_sub(1);
                        }
                        state = BlockState::Continuing;
                    }
                }
                BlockState::Continuing => {
                    lexer.mark_end();
                    match current {
                        b'/' => state = BlockState::LeftForwardSlash,
                        b'*' => state = BlockState::LeftAsterisk,
                        _ => {}
                    }
                }
            }
            advance(lexer);
            if current == b'/' && depth != 0 {
                lexer.mark_end();
            }
        }
        set(lexer, BLOCK_COMMENT_CONTENT);
        return true;
    }
    false
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        // In error recovery every token is valid; this scanner can't help then.
        if valid(valid_symbols, ERROR_SENTINEL) {
            return false;
        }
        if valid(valid_symbols, BLOCK_COMMENT_CONTENT)
            || valid(valid_symbols, BLOCK_INNER_DOC_MARKER)
            || valid(valid_symbols, BLOCK_OUTER_DOC_MARKER)
        {
            return process_block_comment(lexer, valid_symbols);
        }
        if valid(valid_symbols, STRING_CONTENT) && !valid(valid_symbols, FLOAT_LITERAL) && process_string(lexer) {
            return true;
        }
        if valid(valid_symbols, STRING_CLOSE) && is(lexer.lookahead, '"') {
            advance(lexer);
            set(lexer, STRING_CLOSE);
            lexer.mark_end();
            return true;
        }
        if valid(valid_symbols, LINE_DOC_CONTENT) {
            return process_line_doc_content(lexer);
        }
        while is_space(lexer.lookahead) {
            lexer.advance(true);
        }
        let c = lexer.lookahead;
        if valid(valid_symbols, RAW_STRING_LITERAL_START) && (is(c, 'r') || is(c, 'b') || is(c, 'c')) {
            return self.scan_raw_string_start(lexer);
        }
        if valid(valid_symbols, RAW_STRING_LITERAL_CONTENT) {
            return self.scan_raw_string_content(lexer);
        }
        if valid(valid_symbols, RAW_STRING_LITERAL_END) && is(c, '"') {
            return self.scan_raw_string_end(lexer);
        }
        if valid(valid_symbols, FLOAT_LITERAL) && is_digit(c) {
            return process_float_literal(lexer);
        }
        false
    }

    fn serialize(&self) -> Vec<u8> {
        vec![self.opening_hash_count]
    }

    fn deserialize(&mut self, data: &[u8]) {
        self.opening_hash_count = if data.len() == 1 { data[0] } else { 0 };
    }
}

//! The external scanner of tree-sitter-php (`common/scanner.h`, used by its `php` grammar): heredocs, nowdocs and
//! the text of strings with variables in them, ported to safe Rust.
//!
//! Original: Copyright (c) 2017 Josh Vera, GitHub; Copyright (c) 2019 Max Brunsfeld, Amaan Qureshi, Christian
//! Frøystad, Caleb White. MIT licence (see data/treesitter/LICENSES.txt).

use super::{is_alnum, is_digit, is_space, valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const AUTOMATIC_SEMICOLON: usize = 0;
const ENCAPSED_STRING_CHARS: usize = 1;
const ENCAPSED_STRING_CHARS_AFTER_VARIABLE: usize = 2;
const EXECUTION_STRING_CHARS: usize = 3;
const EXECUTION_STRING_CHARS_AFTER_VARIABLE: usize = 4;
const ENCAPSED_STRING_CHARS_HEREDOC: usize = 5;
const ENCAPSED_STRING_CHARS_AFTER_VARIABLE_HEREDOC: usize = 6;
const EOF_TOKEN: usize = 7;
const HEREDOC_START: usize = 8;
const HEREDOC_END: usize = 9;
const NOWDOC_STRING: usize = 10;
const SENTINEL_ERROR: usize = 11;

#[derive(Default, Clone)]
struct Heredoc {
    end_word_indentation_allowed: bool,
    word: Vec<i32>,
}

#[derive(Default)]
pub struct Scanner {
    has_leading_whitespace: bool,
    heredocs: Vec<Heredoc>,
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

fn scan_whitespace(lexer: &mut Lexer) -> bool {
    loop {
        while is_space(lexer.lookahead) {
            lexer.advance(false);
        }
        if !is(lexer.lookahead, '/') {
            return true;
        }
        lexer.advance(false);
        if !is(lexer.lookahead, '/') {
            return false;
        }
        lexer.advance(false);
        while lexer.lookahead != 0 && !is(lexer.lookahead, '\n') {
            lexer.advance(false);
        }
    }
}

fn is_valid_name_char(lexer: &Lexer) -> bool {
    is_alnum(lexer.lookahead) || is(lexer.lookahead, '_') || lexer.lookahead >= 0x80
}

/// Whether a backslash and this character start an escape (keep in step with the grammar's escape_sequence).
fn is_escapable_sequence(lexer: &mut Lexer) -> bool {
    let letter = lexer.lookahead;
    if "nrtvef\\$\"".chars().any(|c| is(letter, c)) {
        return true;
    }
    if is(letter, 'x') {
        lexer.advance(false);
        return char::from_u32(lexer.lookahead as u32).is_some_and(|c| c.is_ascii_hexdigit());
    }
    // `\u` counts; the grammar handles "\u{$a}", where it isn't one.
    if is(letter, 'u') {
        return true;
    }
    is_digit(letter) && letter <= '7' as i32
}

fn scan_heredoc_word(lexer: &mut Lexer) -> Vec<i32> {
    let mut result = Vec::new();
    while is_valid_name_char(lexer) {
        result.push(lexer.lookahead);
        lexer.advance(false);
    }
    result
}

/// Reads past space and the closing tag of the innermost heredoc; true when the tag was there (the string's end).
fn matches_end_tag(lexer: &mut Lexer, tag: &[i32], has_consumed_content: &mut bool) -> bool {
    let mut end_tag_matched = false;
    for (i, &c) in tag.iter().enumerate() {
        if lexer.lookahead != c {
            break;
        }
        lexer.advance(false);
        *has_consumed_content = true;
        end_tag_matched = i == tag.len() - 1 && !is_valid_name_char(lexer);
    }
    end_tag_matched
}

impl Scanner {
    fn scan_nowdoc_string(&mut self, lexer: &mut Lexer) -> bool {
        let mut has_consumed_content = false;
        let Some(heredoc) = self.heredocs.last() else { return false };
        // The end tag must start its line, but space may come before it.
        while is_space(lexer.lookahead) {
            lexer.advance(false);
            has_consumed_content = true;
        }
        if matches_end_tag(lexer, &heredoc.word, &mut has_consumed_content) {
            return false;
        }
        let mut has_content = has_consumed_content;
        loop {
            lexer.mark_end();
            if is(lexer.lookahead, '\n') || is(lexer.lookahead, '\r') {
                return has_content;
            }
            if lexer.eof() {
                return false;
            }
            lexer.advance(false);
            has_content = true;
        }
    }

    fn scan_encapsed_part_string(
        &mut self,
        lexer: &mut Lexer,
        mut is_after_variable: bool,
        is_heredoc: bool,
        is_execution_string: bool,
    ) -> bool {
        let mut has_consumed_content = false;
        if is_heredoc
            && let Some(heredoc) = self.heredocs.last() {
                // Space may come before the end tag, but not a line break.
                while is_space(lexer.lookahead) && !is(lexer.lookahead, '\r') && !is(lexer.lookahead, '\n') {
                    lexer.advance(false);
                    has_consumed_content = true;
                }
                if matches_end_tag(lexer, &heredoc.word, &mut has_consumed_content) {
                    return false;
                }
            }
        let mut has_content = has_consumed_content;
        loop {
            lexer.mark_end();
            let c = lexer.lookahead;
            if is(c, '"') {
                if !is_heredoc && !is_execution_string {
                    return has_content;
                }
                lexer.advance(false);
            } else if is(c, '`') {
                if is_execution_string {
                    return has_content;
                }
                lexer.advance(false);
            } else if is(c, '\n') || is(c, '\r') {
                if is_heredoc {
                    return has_content;
                }
                lexer.advance(false);
            } else if is(c, '\\') {
                lexer.advance(false);
                // `\{` isn't an escape: both characters are plain text.
                if is(lexer.lookahead, '{') {
                    lexer.advance(false);
                } else if is_execution_string && is(lexer.lookahead, '`') {
                    return has_content;
                } else if is_heredoc && is(lexer.lookahead, '\\') {
                    lexer.advance(false);
                } else if is_escapable_sequence(lexer) {
                    return has_content;
                }
            } else if is(c, '$') {
                lexer.advance(false);
                if (is_valid_name_char(lexer) && !is_digit(lexer.lookahead)) || is(lexer.lookahead, '{') {
                    return has_content;
                }
            } else if is(c, '-') && is_after_variable {
                lexer.advance(false);
                if is(lexer.lookahead, '>') {
                    lexer.advance(false);
                    if is_valid_name_char(lexer) {
                        return has_content;
                    }
                }
            } else if is(c, '-') || is(c, '[') {
                // (In C, '-' falls through to the '[' case.)
                if is_after_variable {
                    return has_content;
                }
                lexer.advance(false);
            } else if is(c, '{') {
                lexer.advance(false);
                if is(lexer.lookahead, '$') {
                    return has_content;
                }
            } else {
                if lexer.eof() {
                    return false;
                }
                lexer.advance(false);
            }
            is_after_variable = false;
            has_content = true;
        }
    }
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        let v = |i| valid(valid_symbols, i);
        if v(SENTINEL_ERROR) {
            return false;
        }
        self.has_leading_whitespace = false;
        lexer.mark_end();

        // (token, after a variable, heredoc, execution string)
        let string_kinds = [
            (ENCAPSED_STRING_CHARS_AFTER_VARIABLE, true, false, false),
            (ENCAPSED_STRING_CHARS, false, false, false),
            (EXECUTION_STRING_CHARS_AFTER_VARIABLE, true, false, true),
            (EXECUTION_STRING_CHARS, false, false, true),
            (ENCAPSED_STRING_CHARS_AFTER_VARIABLE_HEREDOC, true, true, false),
            (ENCAPSED_STRING_CHARS_HEREDOC, false, true, false),
        ];
        for (token, after_variable, heredoc, execution) in string_kinds {
            if v(token) {
                set(lexer, token);
                return self.scan_encapsed_part_string(lexer, after_variable, heredoc, execution);
            }
        }

        if v(NOWDOC_STRING) {
            set(lexer, NOWDOC_STRING);
            return self.scan_nowdoc_string(lexer);
        }

        if v(HEREDOC_END) {
            set(lexer, HEREDOC_END);
            let Some(heredoc) = self.heredocs.last() else { return false };
            while is_space(lexer.lookahead) {
                lexer.advance(true);
            }
            if scan_heredoc_word(lexer) != heredoc.word {
                return false;
            }
            lexer.mark_end();
            self.heredocs.pop();
            return true;
        }

        if !scan_whitespace(lexer) {
            return false;
        }

        if v(EOF_TOKEN) && lexer.eof() {
            set(lexer, EOF_TOKEN);
            return true;
        }

        if v(HEREDOC_START) {
            set(lexer, HEREDOC_START);
            while is_space(lexer.lookahead) {
                lexer.advance(true);
            }
            let word = scan_heredoc_word(lexer);
            if word.is_empty() {
                return false;
            }
            lexer.mark_end();
            self.heredocs.push(Heredoc { end_word_indentation_allowed: false, word });
            return true;
        }

        if v(AUTOMATIC_SEMICOLON) {
            set(lexer, AUTOMATIC_SEMICOLON);
            if !is(lexer.lookahead, '?') {
                return false;
            }
            lexer.advance(false);
            return is(lexer.lookahead, '>');
        }
        false
    }

    fn serialize(&self) -> Vec<u8> {
        let mut out = vec![self.heredocs.len() as u8];
        for heredoc in &self.heredocs {
            if out.len() + 5 + heredoc.word.len() * 4 >= 1024 {
                return Vec::new();
            }
            out.push(heredoc.end_word_indentation_allowed as u8);
            out.extend_from_slice(&(heredoc.word.len() as u32).to_le_bytes());
            for c in &heredoc.word {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        out
    }

    fn deserialize(&mut self, data: &[u8]) {
        self.has_leading_whitespace = false;
        self.heredocs.clear();
        if data.is_empty() {
            return;
        }
        let byte = |i: usize| data.get(i).copied().unwrap_or(0);
        let count = byte(0) as usize;
        let mut size = 1;
        for _ in 0..count {
            let end_word_indentation_allowed = byte(size) != 0;
            size += 1;
            let len = u32::from_le_bytes([byte(size), byte(size + 1), byte(size + 2), byte(size + 3)]) as usize;
            size += 4;
            let word = (0..len)
                .map(|k| {
                    let at = size + k * 4;
                    i32::from_le_bytes([byte(at), byte(at + 1), byte(at + 2), byte(at + 3)])
                })
                .collect();
            size += len * 4;
            self.heredocs.push(Heredoc { end_word_indentation_allowed, word });
        }
    }
}

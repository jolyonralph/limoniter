//! The external scanner of tree-sitter-python (`src/scanner.c`): indentation, newlines and strings, ported to safe
//! Rust.
//!
//! Original: Copyright (c) 2016 Max Brunsfeld. MIT licence (see data/treesitter/LICENSES.txt).

use super::{valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const NEWLINE: usize = 0;
const INDENT: usize = 1;
const DEDENT: usize = 2;
const STRING_START: usize = 3;
const STRING_CONTENT: usize = 4;
const ESCAPE_INTERPOLATION: usize = 5;
const STRING_END: usize = 6;
const CLOSE_PAREN: usize = 8;
const CLOSE_BRACKET: usize = 9;
const CLOSE_BRACE: usize = 10;
const EXCEPT: usize = 11;

const SINGLE_QUOTE: u8 = 1;
const DOUBLE_QUOTE: u8 = 2;
const BACK_QUOTE: u8 = 4;
const RAW: u8 = 8;
const FORMAT: u8 = 16;
const TRIPLE: u8 = 32;
const BYTES: u8 = 64;

fn end_character(flags: u8) -> i32 {
    if flags & SINGLE_QUOTE != 0 {
        '\'' as i32
    } else if flags & DOUBLE_QUOTE != 0 {
        '"' as i32
    } else if flags & BACK_QUOTE != 0 {
        '`' as i32
    } else {
        0
    }
}

pub struct Scanner {
    indents: Vec<u16>,
    delimiters: Vec<u8>,
    inside_interpolated_string: bool,
}

pub fn new() -> Box<dyn ExternalScanner> {
    Box::new(Scanner { indents: vec![0], delimiters: Vec::new(), inside_interpolated_string: false })
}

fn is(c: i32, ch: char) -> bool {
    c == ch as i32
}

fn set(lexer: &mut Lexer, symbol: usize) {
    lexer.result_symbol = symbol as u16;
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        let v = |i| valid(valid_symbols, i);
        let error_recovery_mode = v(STRING_CONTENT) && v(INDENT);
        let within_brackets = v(CLOSE_BRACE) || v(CLOSE_PAREN) || v(CLOSE_BRACKET);

        let advanced_once = false;
        if v(ESCAPE_INTERPOLATION)
            && !self.delimiters.is_empty()
            && (is(lexer.lookahead, '{') || is(lexer.lookahead, '}'))
            && !error_recovery_mode
        {
            let delimiter = *self.delimiters.last().expect("not empty");
            if delimiter & FORMAT != 0 {
                lexer.mark_end();
                let is_left_brace = is(lexer.lookahead, '{');
                lexer.advance(false);
                // (C sets advanced_once here, but both ways on return before it's read.)
                if (is(lexer.lookahead, '{') && is_left_brace) || (is(lexer.lookahead, '}') && !is_left_brace) {
                    lexer.advance(false);
                    lexer.mark_end();
                    set(lexer, ESCAPE_INTERPOLATION);
                    return true;
                }
                return false;
            }
        }

        if v(STRING_CONTENT) && !self.delimiters.is_empty() && !error_recovery_mode {
            let delimiter = *self.delimiters.last().expect("not empty");
            let end_char = end_character(delimiter);
            let is_format = delimiter & FORMAT != 0;
            let mut has_content = advanced_once;
            while lexer.lookahead != 0 {
                if (advanced_once || is(lexer.lookahead, '{') || is(lexer.lookahead, '}')) && is_format {
                    lexer.mark_end();
                    set(lexer, STRING_CONTENT);
                    return has_content;
                }
                if is(lexer.lookahead, '\\') {
                    if delimiter & RAW != 0 {
                        // Step over the backslash, an escaped quote or backslash, and a line break.
                        lexer.advance(false);
                        if lexer.lookahead == end_char || is(lexer.lookahead, '\\') {
                            lexer.advance(false);
                        }
                        if is(lexer.lookahead, '\r') {
                            lexer.advance(false);
                            if is(lexer.lookahead, '\n') {
                                lexer.advance(false);
                            }
                        } else if is(lexer.lookahead, '\n') {
                            lexer.advance(false);
                        }
                        continue;
                    }
                    if delimiter & BYTES != 0 {
                        lexer.mark_end();
                        lexer.advance(false);
                        // In bytes, \N{…}, \uXXXX and \UXXXXXXXX aren't escapes.
                        if is(lexer.lookahead, 'N') || is(lexer.lookahead, 'u') || is(lexer.lookahead, 'U') {
                            lexer.advance(false);
                        } else {
                            set(lexer, STRING_CONTENT);
                            return has_content;
                        }
                    } else {
                        lexer.mark_end();
                        set(lexer, STRING_CONTENT);
                        return has_content;
                    }
                } else if lexer.lookahead == end_char {
                    if delimiter & TRIPLE != 0 {
                        lexer.mark_end();
                        lexer.advance(false);
                        if lexer.lookahead == end_char {
                            lexer.advance(false);
                            if lexer.lookahead == end_char {
                                if has_content {
                                    set(lexer, STRING_CONTENT);
                                } else {
                                    lexer.advance(false);
                                    lexer.mark_end();
                                    self.delimiters.pop();
                                    set(lexer, STRING_END);
                                    self.inside_interpolated_string = false;
                                }
                                return true;
                            }
                            lexer.mark_end();
                            set(lexer, STRING_CONTENT);
                            return true;
                        }
                        lexer.mark_end();
                        set(lexer, STRING_CONTENT);
                        return true;
                    }
                    if has_content {
                        set(lexer, STRING_CONTENT);
                    } else {
                        lexer.advance(false);
                        self.delimiters.pop();
                        set(lexer, STRING_END);
                        self.inside_interpolated_string = false;
                    }
                    lexer.mark_end();
                    return true;
                } else if is(lexer.lookahead, '\n') && has_content && delimiter & TRIPLE == 0 {
                    return false;
                }
                lexer.advance(false);
                has_content = true;
            }
        }

        lexer.mark_end();

        let mut found_end_of_line = false;
        let mut indent_length: u16 = 0;
        let mut first_comment_indent_length: i32 = -1;
        loop {
            let c = lexer.lookahead;
            if is(c, '\n') {
                found_end_of_line = true;
                indent_length = 0;
                lexer.advance(true);
            } else if is(c, ' ') {
                indent_length = indent_length.wrapping_add(1);
                lexer.advance(true);
            } else if is(c, '\r') || c == 0x0c {
                indent_length = 0;
                lexer.advance(true);
            } else if is(c, '\t') {
                indent_length = indent_length.wrapping_add(8);
                lexer.advance(true);
            } else if is(c, '#') && (v(INDENT) || v(DEDENT) || v(NEWLINE) || v(EXCEPT)) {
                // A comment after an expression on the same line makes no indent or dedent.
                if !found_end_of_line {
                    return false;
                }
                if first_comment_indent_length == -1 {
                    first_comment_indent_length = indent_length as i32;
                }
                while lexer.lookahead != 0 && !is(lexer.lookahead, '\n') {
                    lexer.advance(true);
                }
                lexer.advance(true);
                indent_length = 0;
            } else if is(c, '\\') {
                lexer.advance(true);
                if is(lexer.lookahead, '\r') {
                    lexer.advance(true);
                }
                if is(lexer.lookahead, '\n') || lexer.eof() {
                    lexer.advance(true);
                } else {
                    return false;
                }
            } else if lexer.eof() {
                indent_length = 0;
                found_end_of_line = true;
                break;
            } else {
                break;
            }
        }

        if found_end_of_line {
            if let Some(&current) = self.indents.last() {
                if v(INDENT) && indent_length > current {
                    self.indents.push(indent_length);
                    set(lexer, INDENT);
                    return true;
                }
                let c = lexer.lookahead;
                let next_is_string_start = is(c, '"') || is(c, '\'') || is(c, '`');
                if (v(DEDENT) || (!v(NEWLINE) && !(v(STRING_START) && next_is_string_start) && !within_brackets))
                    && indent_length < current
                    && !self.inside_interpolated_string
                    // Wait for a dedent until comments indented like the current block have been read.
                    && first_comment_indent_length < current as i32
                {
                    self.indents.pop();
                    set(lexer, DEDENT);
                    return true;
                }
            }
            if v(NEWLINE) && !error_recovery_mode {
                set(lexer, NEWLINE);
                return true;
            }
        }

        if first_comment_indent_length == -1 && v(STRING_START) {
            let mut delimiter: u8 = 0;
            let mut has_flags = false;
            while lexer.lookahead != 0 {
                let c = lexer.lookahead;
                if is(c, 'f') || is(c, 'F') || is(c, 't') || is(c, 'T') {
                    delimiter |= FORMAT;
                } else if is(c, 'r') || is(c, 'R') {
                    delimiter |= RAW;
                } else if is(c, 'b') || is(c, 'B') {
                    delimiter |= BYTES;
                } else if !is(c, 'u') && !is(c, 'U') {
                    break;
                }
                has_flags = true;
                lexer.advance(false);
            }
            let c = lexer.lookahead;
            if is(c, '`') {
                delimiter |= BACK_QUOTE;
                lexer.advance(false);
                lexer.mark_end();
            } else if is(c, '\'') || is(c, '"') {
                delimiter |= if is(c, '\'') { SINGLE_QUOTE } else { DOUBLE_QUOTE };
                lexer.advance(false);
                lexer.mark_end();
                if lexer.lookahead == c {
                    lexer.advance(false);
                    if lexer.lookahead == c {
                        lexer.advance(false);
                        lexer.mark_end();
                        delimiter |= TRIPLE;
                    }
                }
            }
            if end_character(delimiter) != 0 {
                self.delimiters.push(delimiter);
                set(lexer, STRING_START);
                self.inside_interpolated_string = delimiter & FORMAT != 0;
                return true;
            }
            if has_flags {
                return false;
            }
        }
        false
    }

    fn serialize(&self) -> Vec<u8> {
        let mut out = vec![self.inside_interpolated_string as u8];
        let count = self.delimiters.len().min(255);
        out.push(count as u8);
        out.extend_from_slice(&self.delimiters[..count]);
        for &indent in self.indents.iter().skip(1) {
            if out.len() >= 1024 {
                break;
            }
            out.extend_from_slice(&indent.to_le_bytes());
        }
        out
    }

    fn deserialize(&mut self, data: &[u8]) {
        self.delimiters.clear();
        self.indents.clear();
        self.indents.push(0);
        self.inside_interpolated_string = false;
        if data.is_empty() {
            return;
        }
        self.inside_interpolated_string = data[0] != 0;
        let count = data.get(1).copied().unwrap_or(0) as usize;
        let mut size = 2;
        if count > 0 {
            self.delimiters.extend_from_slice(data.get(size..size + count).unwrap_or(&[]));
            size += count;
        }
        while size + 1 < data.len() {
            self.indents.push(u16::from_le_bytes([data[size], data[size + 1]]));
            size += 2;
        }
    }
}

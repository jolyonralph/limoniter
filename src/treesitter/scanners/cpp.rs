//! The external scanner of tree-sitter-cpp (`src/scanner.c`): raw string literals, ported to safe Rust.
//!
//! Original: Copyright (c) 2014 Max Brunsfeld. MIT licence (see data/treesitter/LICENSES.txt).

use super::{is_space, valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const RAW_STRING_DELIMITER: usize = 0;
const RAW_STRING_CONTENT: usize = 1;

/// The standard limits delimiters to 16 characters.
const MAX_DELIMITER_LENGTH: usize = 16;

#[derive(Default)]
pub struct Scanner {
    delimiter: Vec<i32>,
}

pub fn new() -> Box<dyn ExternalScanner> {
    Box::new(Scanner::default())
}

impl Scanner {
    /// The delimiter in R"delimiter(content)delimiter".
    fn scan_raw_string_delimiter(&mut self, lexer: &mut Lexer) -> bool {
        if !self.delimiter.is_empty() {
            // The closing delimiter must match the opening one exactly.
            for &expected in &self.delimiter {
                if lexer.lookahead != expected {
                    return false;
                }
                lexer.advance(false);
            }
            self.delimiter.clear();
            return true;
        }
        loop {
            if self.delimiter.len() >= MAX_DELIMITER_LENGTH
                || lexer.eof()
                || lexer.lookahead == '\\' as i32
                || is_space(lexer.lookahead)
            {
                return false;
            }
            if lexer.lookahead == '(' as i32 {
                // An empty delimiter isn't a token: the grammar has a rule without one.
                return !self.delimiter.is_empty();
            }
            self.delimiter.push(lexer.lookahead);
            lexer.advance(false);
        }
    }

    /// The content in R"delimiter(content)delimiter".
    fn scan_raw_string_content(&mut self, lexer: &mut Lexer) -> bool {
        // How far through the delimiter we are since the last ')' (it can't contain one), or -1.
        let mut index: isize = -1;
        loop {
            // An unclosed raw string ends at the end of the text.
            if lexer.eof() {
                lexer.mark_end();
                return true;
            }
            if index >= 0 {
                if index as usize == self.delimiter.len() {
                    if lexer.lookahead == '"' as i32 {
                        return true;
                    }
                    index = -1;
                } else if lexer.lookahead == self.delimiter[index as usize] {
                    index += 1;
                } else {
                    index = -1;
                }
            }
            if index == -1 && lexer.lookahead == ')' as i32 {
                // The content doesn't include `)delimiter"`.
                lexer.mark_end();
                index = 0;
            }
            lexer.advance(false);
        }
    }
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        if valid(valid_symbols, RAW_STRING_DELIMITER) && valid(valid_symbols, RAW_STRING_CONTENT) {
            // Error recovery.
            return false;
        }
        if valid(valid_symbols, RAW_STRING_DELIMITER) {
            lexer.result_symbol = RAW_STRING_DELIMITER as u16;
            return self.scan_raw_string_delimiter(lexer);
        }
        if valid(valid_symbols, RAW_STRING_CONTENT) {
            lexer.result_symbol = RAW_STRING_CONTENT as u16;
            return self.scan_raw_string_content(lexer);
        }
        false
    }

    fn serialize(&self) -> Vec<u8> {
        self.delimiter.iter().flat_map(|c| c.to_le_bytes()).collect()
    }

    fn deserialize(&mut self, data: &[u8]) {
        self.delimiter = data.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
    }
}

//! The external scanner of tree-sitter-css (`src/scanner.c`): the space between selectors that means "inside"
//! (`div p`), and the colon of a pseudo-class (`a:hover`) told apart from a property's, ported to safe Rust.
//!
//! Original: Copyright (c) 2018 Max Brunsfeld. MIT licence (see data/treesitter/LICENSES.txt).

use super::{is_alnum, is_space, valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const DESCENDANT_OP: usize = 0;
const PSEUDO_CLASS_SELECTOR_COLON: usize = 1;
const ERROR_RECOVERY: usize = 2;

#[derive(Default)]
pub struct Scanner;

pub fn new() -> Box<dyn ExternalScanner> {
    Box::new(Scanner)
}

fn is(c: i32, ch: char) -> bool {
    c == ch as i32
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        if valid(valid_symbols, ERROR_RECOVERY) {
            return false;
        }
        if is_space(lexer.lookahead) && valid(valid_symbols, DESCENDANT_OP) {
            lexer.result_symbol = DESCENDANT_OP as u16;
            lexer.advance(true);
            while is_space(lexer.lookahead) {
                lexer.advance(true);
            }
            lexer.mark_end();
            let c = lexer.lookahead;
            if is(c, '#') || is(c, '.') || is(c, '[') || is(c, '-') || is(c, '*') || is_alnum(c) {
                return true;
            }
            if is(c, ':') {
                lexer.advance(false);
                if is_space(lexer.lookahead) {
                    return false;
                }
                loop {
                    if is(lexer.lookahead, ';') || is(lexer.lookahead, '}') || lexer.eof() {
                        return false;
                    }
                    if is(lexer.lookahead, '{') {
                        return true;
                    }
                    lexer.advance(false);
                }
            }
        }
        if valid(valid_symbols, PSEUDO_CLASS_SELECTOR_COLON) {
            while is_space(lexer.lookahead) {
                lexer.advance(true);
            }
            if is(lexer.lookahead, ':') {
                lexer.advance(false);
                if is(lexer.lookahead, ':') {
                    return false;
                }
                lexer.mark_end();
                lexer.result_symbol = PSEUDO_CLASS_SELECTOR_COLON as u16;
                // A `{` makes it a pseudo-class selector; a `;` means a property, except inside a comment.
                let mut in_comment = false;
                while !is(lexer.lookahead, ';') && !is(lexer.lookahead, '}') && !lexer.eof() {
                    lexer.advance(false);
                    if is(lexer.lookahead, '{') && !in_comment {
                        return true;
                    }
                    if is(lexer.lookahead, '/') && !in_comment {
                        lexer.advance(false);
                        if is(lexer.lookahead, '*') {
                            in_comment = true;
                        }
                    } else if is(lexer.lookahead, '*') && in_comment {
                        lexer.advance(false);
                        if is(lexer.lookahead, '/') {
                            in_comment = false;
                        }
                    }
                }
                // At the end of the text with no `{` found it's still taken as one: malformed code then reads as a
                // faulty pseudo-class rather than a faulty property.
                return lexer.eof();
            }
        }
        false
    }

    fn serialize(&self) -> Vec<u8> {
        Vec::new()
    }

    fn deserialize(&mut self, _data: &[u8]) {}
}

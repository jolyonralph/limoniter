//! The external scanner of tree-sitter-bash (`src/scanner.c`): heredocs, concatenation, variable names, regular
//! expressions, extended globs and expansion words, ported to safe Rust. The C version jumps between its parts
//! with `goto`; here each part is a function, run in the same order from where the jump went.
//!
//! Original: Copyright (c) 2017 Max Brunsfeld. MIT licence (see data/treesitter/LICENSES.txt).

use super::{is_alnum, is_alpha, is_digit, is_space, valid, ExternalScanner};
use crate::treesitter::lexer::Lexer;

const HEREDOC_START: usize = 0;
const SIMPLE_HEREDOC_BODY: usize = 1;
const HEREDOC_BODY_BEGINNING: usize = 2;
const HEREDOC_CONTENT: usize = 3;
const HEREDOC_END: usize = 4;
const FILE_DESCRIPTOR: usize = 5;
const EMPTY_VALUE: usize = 6;
const CONCAT: usize = 7;
const VARIABLE_NAME: usize = 8;
const TEST_OPERATOR: usize = 9;
const REGEX: usize = 10;
const REGEX_NO_SLASH: usize = 11;
const REGEX_NO_SPACE: usize = 12;
const EXPANSION_WORD: usize = 13;
const EXTGLOB_PATTERN: usize = 14;
const BARE_DOLLAR: usize = 15;
const BRACE_START: usize = 16;
const IMMEDIATE_DOUBLE_HASH: usize = 17;
const EXTERNAL_EXPANSION_SYM_HASH: usize = 18;
const EXTERNAL_EXPANSION_SYM_BANG: usize = 19;
const EXTERNAL_EXPANSION_SYM_EQUAL: usize = 20;
const CLOSING_BRACE: usize = 21;
const CLOSING_BRACKET: usize = 22;
const HEREDOC_ARROW: usize = 23;
const HEREDOC_ARROW_DASH: usize = 24;
const NEWLINE: usize = 25;
const OPENING_PAREN: usize = 26;
const ERROR_RECOVERY: usize = 28;

/// A heredoc being read. The delimiter keeps C's layout: bytes ending in a NUL, compared as a C string.
#[derive(Default, Clone)]
struct Heredoc {
    is_raw: bool,
    started: bool,
    allows_indent: bool,
    delimiter: Vec<u8>,
    current_leading_word: Vec<u8>,
}

impl Heredoc {
    fn reset(&mut self) {
        self.is_raw = false;
        self.started = false;
        self.allows_indent = false;
        self.delimiter.clear();
    }
}

#[derive(Default)]
pub struct Scanner {
    last_glob_paren_depth: u8,
    ext_was_in_double_quote: bool,
    ext_saw_outside_quote: bool,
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

/// The part of a C string before its first NUL.
fn c_str(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&b| b == 0) {
        Some(end) => &bytes[..end],
        None => bytes,
    }
}

/// Where the C version's `goto`s go.
enum Next {
    Done(bool),
    Regex,
    ExtglobPattern,
    ExpansionWord,
    BraceStart,
}

/// Reads a POSIX "word" and stores it unquoted (roughly: no substitutions, the default IFS).
fn advance_word(lexer: &mut Lexer, unquoted_word: &mut Vec<u8>) -> bool {
    let mut empty = true;
    let mut quote = 0;
    if is(lexer.lookahead, '\'') || is(lexer.lookahead, '"') {
        quote = lexer.lookahead;
        lexer.advance(false);
    }
    while lexer.lookahead != 0
        && !(if quote != 0 {
            lexer.lookahead == quote || is(lexer.lookahead, '\r') || is(lexer.lookahead, '\n')
        } else {
            is_space(lexer.lookahead)
        })
    {
        if is(lexer.lookahead, '\\') {
            lexer.advance(false);
            if lexer.lookahead == 0 {
                return false;
            }
        }
        empty = false;
        unquoted_word.push(lexer.lookahead as u8);
        lexer.advance(false);
    }
    unquoted_word.push(0);
    if quote != 0 && lexer.lookahead == quote {
        lexer.advance(false);
    }
    !empty
}

fn scan_bare_dollar(lexer: &mut Lexer) -> bool {
    while is_space(lexer.lookahead) && !is(lexer.lookahead, '\n') && !lexer.eof() {
        lexer.advance(true);
    }
    if is(lexer.lookahead, '$') {
        lexer.advance(false);
        set(lexer, BARE_DOLLAR);
        lexer.mark_end();
        return is_space(lexer.lookahead) || lexer.eof() || is(lexer.lookahead, '"');
    }
    false
}

fn scan_heredoc_start(heredoc: &mut Heredoc, lexer: &mut Lexer) -> bool {
    while is_space(lexer.lookahead) {
        lexer.advance(true);
    }
    set(lexer, HEREDOC_START);
    heredoc.is_raw = is(lexer.lookahead, '\'') || is(lexer.lookahead, '"') || is(lexer.lookahead, '\\');
    let found = advance_word(lexer, &mut heredoc.delimiter);
    if !found {
        heredoc.delimiter.clear();
    }
    found
}

/// Whether the start of this line is the heredoc's delimiter.
fn scan_heredoc_end_identifier(heredoc: &mut Heredoc, lexer: &mut Lexer) -> bool {
    heredoc.current_leading_word.clear();
    if !heredoc.delimiter.is_empty() {
        let mut size = 0;
        while lexer.lookahead != 0
            && !is(lexer.lookahead, '\n')
            && heredoc.current_leading_word.len() < heredoc.delimiter.len()
            && heredoc.delimiter[size] as i8 as i32 == lexer.lookahead
        {
            heredoc.current_leading_word.push(lexer.lookahead as u8);
            lexer.advance(false);
            size += 1;
        }
    }
    heredoc.current_leading_word.push(0);
    !heredoc.delimiter.is_empty() && c_str(&heredoc.current_leading_word) == c_str(&heredoc.delimiter)
}

impl Scanner {
    fn scan_heredoc_content(&mut self, lexer: &mut Lexer, middle_type: usize, end_type: usize) -> bool {
        let mut did_advance = false;
        let last = self.heredocs.len() - 1;
        loop {
            let c = lexer.lookahead;
            if c == 0 {
                if lexer.eof() && did_advance {
                    self.heredocs[last].reset();
                    set(lexer, end_type);
                    return true;
                }
                return false;
            } else if is(c, '\\') {
                did_advance = true;
                lexer.advance(false);
                lexer.advance(false);
            } else if is(c, '$') {
                let heredoc = &mut self.heredocs[last];
                if heredoc.is_raw {
                    did_advance = true;
                    lexer.advance(false);
                    continue;
                }
                if did_advance {
                    lexer.mark_end();
                    set(lexer, middle_type);
                    heredoc.started = true;
                    lexer.advance(false);
                    if is_alpha(lexer.lookahead) || is(lexer.lookahead, '{') || is(lexer.lookahead, '(') {
                        return true;
                    }
                    continue;
                }
                if middle_type == HEREDOC_BODY_BEGINNING && lexer.get_column() == 0 {
                    set(lexer, middle_type);
                    heredoc.started = true;
                    return true;
                }
                return false;
            } else if is(c, '\n') {
                lexer.advance(!did_advance);
                did_advance = true;
                let heredoc = &mut self.heredocs[last];
                if heredoc.allows_indent {
                    while is_space(lexer.lookahead) {
                        lexer.advance(false);
                    }
                }
                set(lexer, if heredoc.started { middle_type } else { end_type });
                lexer.mark_end();
                if scan_heredoc_end_identifier(heredoc, lexer) {
                    if lexer.result_symbol as usize == HEREDOC_END {
                        self.heredocs.pop();
                    }
                    return true;
                }
            } else {
                if lexer.get_column() == 0 {
                    // Leading space is allowed before the delimiter.
                    while is_space(lexer.lookahead) {
                        lexer.advance(!did_advance);
                    }
                    let heredoc = &mut self.heredocs[last];
                    if end_type != SIMPLE_HEREDOC_BODY {
                        set(lexer, middle_type);
                        if scan_heredoc_end_identifier(heredoc, lexer) {
                            return true;
                        }
                    }
                    if end_type == SIMPLE_HEREDOC_BODY {
                        set(lexer, end_type);
                        lexer.mark_end();
                        if scan_heredoc_end_identifier(heredoc, lexer) {
                            return true;
                        }
                    }
                }
                did_advance = true;
                lexer.advance(false);
            }
        }
    }

    /// Everything before the C version's `regex:` label.
    fn scan_start(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> Next {
        let v = |i| valid(valid_symbols, i);
        let recovering = v(ERROR_RECOVERY);
        if v(CONCAT) && !recovering {
            let c = lexer.lookahead;
            if !(c == 0
                || is_space(c)
                || is(c, '>')
                || is(c, '<')
                || is(c, ')')
                || is(c, '(')
                || is(c, ';')
                || is(c, '&')
                || is(c, '|')
                || (is(c, '}') && v(CLOSING_BRACE))
                || (is(c, ']') && v(CLOSING_BRACKET)))
            {
                set(lexer, CONCAT);
                // For a`b`, it's a concatenation when the second backtick has space after it.
                if is(c, '`') {
                    lexer.mark_end();
                    lexer.advance(false);
                    while !is(lexer.lookahead, '`') && !lexer.eof() {
                        lexer.advance(false);
                    }
                    if lexer.eof() {
                        return Next::Done(false);
                    }
                    if is(lexer.lookahead, '`') {
                        lexer.advance(false);
                    }
                    return Next::Done(is_space(lexer.lookahead) || lexer.eof());
                }
                // Strings with expansions holding escaped quotes or backslashes need a concatenation.
                if is(c, '\\') {
                    lexer.mark_end();
                    lexer.advance(false);
                    if is(lexer.lookahead, '"') || is(lexer.lookahead, '\'') || is(lexer.lookahead, '\\') {
                        return Next::Done(true);
                    }
                    if lexer.eof() {
                        return Next::Done(false);
                    }
                } else {
                    return Next::Done(true);
                }
            }
            if is_space(lexer.lookahead) && v(CLOSING_BRACE) && !v(EXPANSION_WORD) {
                set(lexer, CONCAT);
                return Next::Done(true);
            }
        }

        if v(IMMEDIATE_DOUBLE_HASH) && !recovering && is(lexer.lookahead, '#') {
            // Two #s not followed by }.
            lexer.mark_end();
            lexer.advance(false);
            if is(lexer.lookahead, '#') {
                lexer.advance(false);
                if !is(lexer.lookahead, '}') {
                    set(lexer, IMMEDIATE_DOUBLE_HASH);
                    lexer.mark_end();
                    return Next::Done(true);
                }
            }
        }

        if v(EXTERNAL_EXPANSION_SYM_HASH)
            && !recovering
            && (is(lexer.lookahead, '#') || is(lexer.lookahead, '=') || is(lexer.lookahead, '!'))
        {
            let symbol = if is(lexer.lookahead, '#') {
                EXTERNAL_EXPANSION_SYM_HASH
            } else if is(lexer.lookahead, '!') {
                EXTERNAL_EXPANSION_SYM_BANG
            } else {
                EXTERNAL_EXPANSION_SYM_EQUAL
            };
            set(lexer, symbol);
            lexer.advance(false);
            lexer.mark_end();
            while is(lexer.lookahead, '#') || is(lexer.lookahead, '=') || is(lexer.lookahead, '!') {
                lexer.advance(false);
            }
            while is_space(lexer.lookahead) {
                lexer.advance(true);
            }
            return Next::Done(is(lexer.lookahead, '}'));
        }

        if v(EMPTY_VALUE)
            && (is_space(lexer.lookahead) || lexer.eof() || is(lexer.lookahead, ';') || is(lexer.lookahead, '&'))
        {
            set(lexer, EMPTY_VALUE);
            return Next::Done(true);
        }

        if (v(HEREDOC_BODY_BEGINNING) || v(SIMPLE_HEREDOC_BODY))
            && self.heredocs.last().is_some_and(|h| !h.started)
            && !recovering
        {
            return Next::Done(self.scan_heredoc_content(lexer, HEREDOC_BODY_BEGINNING, SIMPLE_HEREDOC_BODY));
        }

        if v(HEREDOC_END)
            && let Some(heredoc) = self.heredocs.last_mut()
                && scan_heredoc_end_identifier(heredoc, lexer) {
                    self.heredocs.pop();
                    set(lexer, HEREDOC_END);
                    return Next::Done(true);
                }

        if v(HEREDOC_CONTENT) && self.heredocs.last().is_some_and(|h| h.started) && !recovering {
            return Next::Done(self.scan_heredoc_content(lexer, HEREDOC_CONTENT, HEREDOC_END));
        }

        if v(HEREDOC_START) && !recovering
            && let Some(heredoc) = self.heredocs.last_mut() {
                return Next::Done(scan_heredoc_start(heredoc, lexer));
            }

        if v(TEST_OPERATOR) && !v(EXPANSION_WORD) {
            while is_space(lexer.lookahead) && !is(lexer.lookahead, '\n') {
                lexer.advance(true);
            }
            if is(lexer.lookahead, '\\') {
                if v(EXTGLOB_PATTERN) {
                    return Next::ExtglobPattern;
                }
                if v(REGEX_NO_SPACE) {
                    return Next::Regex;
                }
                lexer.advance(true);
                if lexer.eof() {
                    return Next::Done(false);
                }
                if is(lexer.lookahead, '\r') {
                    lexer.advance(true);
                    if is(lexer.lookahead, '\n') {
                        lexer.advance(true);
                    }
                } else if is(lexer.lookahead, '\n') {
                    lexer.advance(true);
                } else {
                    return Next::Done(false);
                }
                while is_space(lexer.lookahead) {
                    lexer.advance(true);
                }
            }
            if is(lexer.lookahead, '\n') && !v(NEWLINE) {
                lexer.advance(true);
                while is_space(lexer.lookahead) {
                    lexer.advance(true);
                }
            }
            if is(lexer.lookahead, '-') {
                lexer.advance(false);
                let mut advanced_once = false;
                while is_alpha(lexer.lookahead) {
                    advanced_once = true;
                    lexer.advance(false);
                }
                if is_space(lexer.lookahead) && advanced_once {
                    lexer.mark_end();
                    lexer.advance(false);
                    if is(lexer.lookahead, '}') && v(CLOSING_BRACE) {
                        if v(EXPANSION_WORD) {
                            lexer.mark_end();
                            set(lexer, EXPANSION_WORD);
                            return Next::Done(true);
                        }
                        return Next::Done(false);
                    }
                    set(lexer, TEST_OPERATOR);
                    return Next::Done(true);
                }
                if is_space(lexer.lookahead) && v(EXTGLOB_PATTERN) {
                    set(lexer, EXTGLOB_PATTERN);
                    return Next::Done(true);
                }
            }
            if v(BARE_DOLLAR) && !recovering && scan_bare_dollar(lexer) {
                return Next::Done(true);
            }
        }

        if (v(VARIABLE_NAME) || v(FILE_DESCRIPTOR) || v(HEREDOC_ARROW)) && !v(REGEX_NO_SLASH) && !recovering {
            loop {
                let c = lexer.lookahead;
                if (is(c, ' ') || is(c, '\t') || is(c, '\r') || (is(c, '\n') && !v(NEWLINE))) && !v(EXPANSION_WORD) {
                    lexer.advance(true);
                } else if is(c, '\\') {
                    lexer.advance(true);
                    if lexer.eof() {
                        lexer.mark_end();
                        set(lexer, VARIABLE_NAME);
                        return Next::Done(true);
                    }
                    if is(lexer.lookahead, '\r') {
                        lexer.advance(true);
                    }
                    if is(lexer.lookahead, '\n') {
                        lexer.advance(true);
                    } else {
                        if is(lexer.lookahead, '\\') && v(EXPANSION_WORD) {
                            return Next::ExpansionWord;
                        }
                        return Next::Done(false);
                    }
                } else {
                    break;
                }
            }

            // Not '*', '@', '?', '-', '$', '0' or '_'.
            let c = lexer.lookahead;
            if !v(EXPANSION_WORD)
                && (is(c, '*') || is(c, '@') || is(c, '?') || is(c, '-') || is(c, '0') || is(c, '_'))
            {
                lexer.mark_end();
                lexer.advance(false);
                let c = lexer.lookahead;
                if is(c, '=') || is(c, '[') || is(c, ':') || is(c, '-') || is(c, '%') || is(c, '#') || is(c, '/') {
                    return Next::Done(false);
                }
                if v(EXTGLOB_PATTERN) && is_space(c) {
                    lexer.mark_end();
                    set(lexer, EXTGLOB_PATTERN);
                    return Next::Done(true);
                }
            }

            if v(HEREDOC_ARROW) && is(lexer.lookahead, '<') {
                lexer.advance(false);
                if is(lexer.lookahead, '<') {
                    lexer.advance(false);
                    if is(lexer.lookahead, '-') {
                        lexer.advance(false);
                        self.heredocs.push(Heredoc { allows_indent: true, ..Heredoc::default() });
                        set(lexer, HEREDOC_ARROW_DASH);
                    } else if is(lexer.lookahead, '<') || is(lexer.lookahead, '=') {
                        return Next::Done(false);
                    } else {
                        self.heredocs.push(Heredoc::default());
                        set(lexer, HEREDOC_ARROW);
                    }
                    return Next::Done(true);
                }
                return Next::Done(false);
            }

            let mut is_number = true;
            if is_digit(lexer.lookahead) {
                lexer.advance(false);
            } else if is_alpha(lexer.lookahead) || is(lexer.lookahead, '_') {
                is_number = false;
                lexer.advance(false);
            } else {
                if is(lexer.lookahead, '{') {
                    return Next::BraceStart;
                }
                if v(EXPANSION_WORD) {
                    return Next::ExpansionWord;
                }
                if v(EXTGLOB_PATTERN) {
                    return Next::ExtglobPattern;
                }
                return Next::Done(false);
            }
            loop {
                if is_digit(lexer.lookahead) {
                    lexer.advance(false);
                } else if is_alpha(lexer.lookahead) || is(lexer.lookahead, '_') {
                    is_number = false;
                    lexer.advance(false);
                } else {
                    break;
                }
            }
            let c = lexer.lookahead;
            if is_number && v(FILE_DESCRIPTOR) && (is(c, '>') || is(c, '<')) {
                set(lexer, FILE_DESCRIPTOR);
                return Next::Done(true);
            }
            if v(VARIABLE_NAME) {
                if is(c, '+') {
                    lexer.mark_end();
                    lexer.advance(false);
                    if is(lexer.lookahead, '=') || is(lexer.lookahead, ':') || v(CLOSING_BRACE) {
                        set(lexer, VARIABLE_NAME);
                        return Next::Done(true);
                    }
                    return Next::Done(false);
                }
                if is(c, '/') {
                    return Next::Done(false);
                }
                if is(c, '=')
                    || is(c, '[')
                    || (is(c, ':') && !v(CLOSING_BRACE) && !v(OPENING_PAREN))
                    || is(c, '%')
                    || (is(c, '#') && !is_number)
                    || is(c, '@')
                    || (is(c, '-') && v(CLOSING_BRACE))
                {
                    lexer.mark_end();
                    set(lexer, VARIABLE_NAME);
                    return Next::Done(true);
                }
                if is(c, '?') {
                    lexer.mark_end();
                    lexer.advance(false);
                    set(lexer, VARIABLE_NAME);
                    return Next::Done(is_alpha(lexer.lookahead));
                }
            }
            return Next::Done(false);
        }

        if v(BARE_DOLLAR) && !recovering && scan_bare_dollar(lexer) {
            return Next::Done(true);
        }
        Next::Regex
    }

    /// The part at the C version's `regex:` label; None falls through to the next part.
    fn scan_regex(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> Option<bool> {
        let v = |i| valid(valid_symbols, i);
        if !((v(REGEX) || v(REGEX_NO_SLASH) || v(REGEX_NO_SPACE)) && !v(ERROR_RECOVERY)) {
            return None;
        }
        if v(REGEX) || v(REGEX_NO_SPACE) {
            while is_space(lexer.lookahead) {
                lexer.advance(true);
            }
        }
        let c = lexer.lookahead;
        if !((!is(c, '"') && !is(c, '\''))
            || ((is(c, '$') || is(c, '\'')) && v(REGEX_NO_SLASH))
            || (is(c, '\'') && v(REGEX_NO_SPACE)))
        {
            return None;
        }
        if is(lexer.lookahead, '$') && v(REGEX_NO_SLASH) {
            lexer.mark_end();
            lexer.advance(false);
            if is(lexer.lookahead, '(') {
                return Some(false);
            }
        }
        lexer.mark_end();

        let mut done = false;
        let mut advanced_once = false;
        let mut found_non_alnumdollarunderdash = false;
        let mut last_was_escape = false;
        let mut in_single_quote = false;
        let mut paren_depth: u32 = 0;
        let mut bracket_depth: u32 = 0;
        let mut brace_depth: u32 = 0;
        while !done {
            if in_single_quote && is(lexer.lookahead, '\'') {
                in_single_quote = false;
                lexer.advance(false);
                lexer.mark_end();
            }
            let c = lexer.lookahead;
            if is(c, '\\') {
                last_was_escape = true;
            } else if c == 0 {
                return Some(false);
            } else if is(c, '(') {
                paren_depth += 1;
                last_was_escape = false;
            } else if is(c, '[') {
                bracket_depth += 1;
                last_was_escape = false;
            } else if is(c, '{') {
                if !last_was_escape {
                    brace_depth += 1;
                }
                last_was_escape = false;
            } else if is(c, ')') {
                if paren_depth == 0 {
                    done = true;
                }
                paren_depth = paren_depth.wrapping_sub(1);
                last_was_escape = false;
            } else if is(c, ']') {
                if bracket_depth == 0 {
                    done = true;
                }
                bracket_depth = bracket_depth.wrapping_sub(1);
                last_was_escape = false;
            } else if is(c, '}') {
                if brace_depth == 0 {
                    done = true;
                }
                brace_depth = brace_depth.wrapping_sub(1);
                last_was_escape = false;
            } else if is(c, '\'') {
                // Into or out of a single-quoted string.
                in_single_quote = !in_single_quote;
                lexer.advance(false);
                advanced_once = true;
                last_was_escape = false;
                continue;
            } else {
                last_was_escape = false;
            }

            if done {
                continue;
            }
            if v(REGEX) {
                let was_space = !in_single_quote && is_space(lexer.lookahead);
                lexer.advance(false);
                advanced_once = true;
                if !was_space || paren_depth > 0 {
                    lexer.mark_end();
                }
            } else if v(REGEX_NO_SLASH) {
                if is(lexer.lookahead, '/') {
                    lexer.mark_end();
                    set(lexer, REGEX_NO_SLASH);
                    return Some(advanced_once);
                }
                if is(lexer.lookahead, '\\') {
                    lexer.advance(false);
                    advanced_once = true;
                    if !lexer.eof() && !is(lexer.lookahead, '[') && !is(lexer.lookahead, '/') {
                        lexer.advance(false);
                        lexer.mark_end();
                    }
                } else {
                    let was_space = !in_single_quote && is_space(lexer.lookahead);
                    lexer.advance(false);
                    advanced_once = true;
                    if !was_space {
                        lexer.mark_end();
                    }
                }
            } else if v(REGEX_NO_SPACE) {
                if is(lexer.lookahead, '\\') {
                    found_non_alnumdollarunderdash = true;
                    lexer.advance(false);
                    if !lexer.eof() {
                        lexer.advance(false);
                    }
                } else if is(lexer.lookahead, '$') {
                    lexer.mark_end();
                    lexer.advance(false);
                    // Not a command substitution.
                    if is(lexer.lookahead, '(') {
                        return Some(false);
                    }
                    // A $ at the end always means a regular expression, as in 99999999$.
                    if is_space(lexer.lookahead) {
                        set(lexer, REGEX_NO_SPACE);
                        lexer.mark_end();
                        return Some(true);
                    }
                } else {
                    let was_space = !in_single_quote && is_space(lexer.lookahead);
                    if was_space && paren_depth == 0 {
                        lexer.mark_end();
                        set(lexer, REGEX_NO_SPACE);
                        return Some(found_non_alnumdollarunderdash);
                    }
                    let c = lexer.lookahead;
                    if !is_alnum(c) && !is(c, '$') && !is(c, '-') && !is(c, '_') {
                        found_non_alnumdollarunderdash = true;
                    }
                    lexer.advance(false);
                }
            }
        }
        let symbol = if v(REGEX_NO_SLASH) {
            REGEX_NO_SLASH
        } else if v(REGEX_NO_SPACE) {
            REGEX_NO_SPACE
        } else {
            REGEX
        };
        set(lexer, symbol);
        Some(!(v(REGEX) && !advanced_once))
    }

    /// The part at the C version's `extglob_pattern:` label.
    fn scan_extglob(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> Option<bool> {
        if !(valid(valid_symbols, EXTGLOB_PATTERN) && !valid(valid_symbols, ERROR_RECOVERY)) {
            return None;
        }
        // Skip space, then look for ? * + @ !
        while is_space(lexer.lookahead) {
            lexer.advance(true);
        }
        let c = lexer.lookahead;
        if !(is(c, '?')
            || is(c, '*')
            || is(c, '+')
            || is(c, '@')
            || is(c, '!')
            || is(c, '-')
            || is(c, ')')
            || is(c, '\\')
            || is(c, '.')
            || is(c, '[')
            || is_alpha(c))
        {
            self.last_glob_paren_depth = 0;
            return Some(false);
        }
        if is(lexer.lookahead, '\\') {
            lexer.advance(false);
            let c = lexer.lookahead;
            if (is_space(c) || is(c, '"')) && !is(c, '\r') && !is(c, '\n') {
                lexer.advance(false);
            } else {
                return Some(false);
            }
        }
        if is(lexer.lookahead, ')') && self.last_glob_paren_depth == 0 {
            lexer.mark_end();
            lexer.advance(false);
            if is_space(lexer.lookahead) {
                return Some(false);
            }
        }
        lexer.mark_end();
        let was_non_alpha = !is_alpha(lexer.lookahead);
        if !is(lexer.lookahead, '[') {
            // Not `esac`.
            if is(lexer.lookahead, 'e') {
                lexer.mark_end();
                lexer.advance(false);
                if is(lexer.lookahead, 's') {
                    lexer.advance(false);
                    if is(lexer.lookahead, 'a') {
                        lexer.advance(false);
                        if is(lexer.lookahead, 'c') {
                            lexer.advance(false);
                            if is_space(lexer.lookahead) {
                                return Some(false);
                            }
                        }
                    }
                }
            } else {
                lexer.advance(false);
            }
        }
        // -\w is just a word; look for something else special.
        if is(lexer.lookahead, '-') {
            lexer.mark_end();
            lexer.advance(false);
            while is_alnum(lexer.lookahead) {
                lexer.advance(false);
            }
            if is(lexer.lookahead, ')') || is(lexer.lookahead, '\\') || is(lexer.lookahead, '.') {
                return Some(false);
            }
            lexer.mark_end();
        }
        // A case item, -) or *).
        if is(lexer.lookahead, ')') && self.last_glob_paren_depth == 0 {
            lexer.mark_end();
            lexer.advance(false);
            if is_space(lexer.lookahead) {
                set(lexer, EXTGLOB_PATTERN);
                return Some(was_non_alpha);
            }
        }
        if is_space(lexer.lookahead) {
            lexer.mark_end();
            set(lexer, EXTGLOB_PATTERN);
            self.last_glob_paren_depth = 0;
            return Some(true);
        }
        if is(lexer.lookahead, '$') {
            lexer.mark_end();
            lexer.advance(false);
            if is(lexer.lookahead, '{') || is(lexer.lookahead, '(') {
                set(lexer, EXTGLOB_PATTERN);
                return Some(true);
            }
        }
        if is(lexer.lookahead, '|') {
            lexer.mark_end();
            lexer.advance(false);
            set(lexer, EXTGLOB_PATTERN);
            return Some(true);
        }
        let c = lexer.lookahead;
        if !is_alnum(c)
            && !is(c, '(')
            && !is(c, '"')
            && !is(c, '[')
            && !is(c, '?')
            && !is(c, '/')
            && !is(c, '\\')
            && !is(c, '_')
            && !is(c, '*')
        {
            return Some(false);
        }

        let mut done = false;
        let mut saw_non_alphadot = was_non_alpha;
        let mut paren_depth: u32 = self.last_glob_paren_depth as u32;
        let mut bracket_depth: u32 = 0;
        let mut brace_depth: u32 = 0;
        while !done {
            let c = lexer.lookahead;
            if c == 0 {
                return Some(false);
            } else if is(c, '(') {
                paren_depth += 1;
            } else if is(c, '[') {
                bracket_depth += 1;
            } else if is(c, '{') {
                brace_depth += 1;
            } else if is(c, ')') {
                if paren_depth == 0 {
                    done = true;
                }
                paren_depth = paren_depth.wrapping_sub(1);
            } else if is(c, ']') {
                if bracket_depth == 0 {
                    done = true;
                }
                bracket_depth = bracket_depth.wrapping_sub(1);
            } else if is(c, '}') {
                if brace_depth == 0 {
                    done = true;
                }
                brace_depth = brace_depth.wrapping_sub(1);
            }
            if is(lexer.lookahead, '|') {
                lexer.mark_end();
                lexer.advance(false);
                if paren_depth == 0 && bracket_depth == 0 && brace_depth == 0 {
                    set(lexer, EXTGLOB_PATTERN);
                    return Some(true);
                }
            }
            if done {
                continue;
            }
            let was_space = is_space(lexer.lookahead);
            if is(lexer.lookahead, '$') {
                lexer.mark_end();
                // (A `$` is never a letter, so this always counts.)
                saw_non_alphadot = true;
                lexer.advance(false);
                if is(lexer.lookahead, '(') || is(lexer.lookahead, '{') {
                    set(lexer, EXTGLOB_PATTERN);
                    self.last_glob_paren_depth = paren_depth as u8;
                    return Some(saw_non_alphadot);
                }
            }
            if was_space {
                lexer.mark_end();
                set(lexer, EXTGLOB_PATTERN);
                self.last_glob_paren_depth = 0;
                return Some(saw_non_alphadot);
            }
            if is(lexer.lookahead, '"') {
                lexer.mark_end();
                set(lexer, EXTGLOB_PATTERN);
                self.last_glob_paren_depth = 0;
                return Some(saw_non_alphadot);
            }
            if is(lexer.lookahead, '\\') {
                lexer.advance(false);
                if is_space(lexer.lookahead) || is(lexer.lookahead, '"') {
                    lexer.advance(false);
                }
            } else {
                let c = lexer.lookahead;
                if !is_alpha(c) && !is(c, '.') && !is(c, '\\') {
                    saw_non_alphadot = true;
                }
                lexer.advance(false);
            }
            if !was_space {
                lexer.mark_end();
            }
        }
        set(lexer, EXTGLOB_PATTERN);
        self.last_glob_paren_depth = 0;
        Some(saw_non_alphadot)
    }

    /// The part at the C version's `expansion_word:` label.
    fn scan_expansion_word(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> Option<bool> {
        if !valid(valid_symbols, EXPANSION_WORD) {
            return None;
        }
        let mut advanced_once = false;
        let mut advance_once_space = false;
        let starts_expansion =
            |c: i32| is(c, '{') || is(c, '(') || is(c, '\'') || is_alnum(c);
        loop {
            if is(lexer.lookahead, '"') {
                return Some(false);
            }
            if is(lexer.lookahead, '$') {
                lexer.mark_end();
                lexer.advance(false);
                if starts_expansion(lexer.lookahead) {
                    set(lexer, EXPANSION_WORD);
                    return Some(advanced_once);
                }
                advanced_once = true;
            }
            if is(lexer.lookahead, '}') {
                lexer.mark_end();
                set(lexer, EXPANSION_WORD);
                return Some(advanced_once || advance_once_space);
            }
            if is(lexer.lookahead, '(') && !(advanced_once || advance_once_space) {
                lexer.mark_end();
                lexer.advance(false);
                while !is(lexer.lookahead, ')') && !lexer.eof() {
                    // A $( or ${ here is taken as a word joined to an expansion.
                    if is(lexer.lookahead, '$') {
                        lexer.mark_end();
                        lexer.advance(false);
                        if starts_expansion(lexer.lookahead) {
                            set(lexer, EXPANSION_WORD);
                            return Some(advanced_once);
                        }
                        advanced_once = true;
                    } else {
                        advanced_once = advanced_once || !is_space(lexer.lookahead);
                        advance_once_space = advance_once_space || is_space(lexer.lookahead);
                        lexer.advance(false);
                    }
                }
                lexer.mark_end();
                if is(lexer.lookahead, ')') {
                    advanced_once = true;
                    lexer.advance(false);
                    lexer.mark_end();
                    if is(lexer.lookahead, '}') {
                        return Some(false);
                    }
                } else {
                    return Some(false);
                }
            }
            if is(lexer.lookahead, '\'') || lexer.eof() {
                return Some(false);
            }
            advanced_once = advanced_once || !is_space(lexer.lookahead);
            advance_once_space = advance_once_space || is_space(lexer.lookahead);
            lexer.advance(false);
        }
    }

    /// The part at the C version's `brace_start:` label.
    fn scan_brace_start(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        if !(valid(valid_symbols, BRACE_START) && !valid(valid_symbols, ERROR_RECOVERY)) {
            return false;
        }
        while is_space(lexer.lookahead) {
            lexer.advance(true);
        }
        if !is(lexer.lookahead, '{') {
            return false;
        }
        lexer.advance(false);
        lexer.mark_end();
        while is_digit(lexer.lookahead) {
            lexer.advance(false);
        }
        for _ in 0..2 {
            if !is(lexer.lookahead, '.') {
                return false;
            }
            lexer.advance(false);
        }
        while is_digit(lexer.lookahead) {
            lexer.advance(false);
        }
        if !is(lexer.lookahead, '}') {
            return false;
        }
        set(lexer, BRACE_START);
        true
    }
}

impl ExternalScanner for Scanner {
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool {
        let mut next = self.scan_start(lexer, valid_symbols);
        loop {
            next = match next {
                Next::Done(result) => return result,
                Next::Regex => match self.scan_regex(lexer, valid_symbols) {
                    Some(result) => Next::Done(result),
                    None => Next::ExtglobPattern,
                },
                Next::ExtglobPattern => match self.scan_extglob(lexer, valid_symbols) {
                    Some(result) => Next::Done(result),
                    None => Next::ExpansionWord,
                },
                Next::ExpansionWord => match self.scan_expansion_word(lexer, valid_symbols) {
                    Some(result) => Next::Done(result),
                    None => Next::BraceStart,
                },
                Next::BraceStart => Next::Done(self.scan_brace_start(lexer, valid_symbols)),
            };
        }
    }

    fn serialize(&self) -> Vec<u8> {
        let mut out = vec![
            self.last_glob_paren_depth,
            self.ext_was_in_double_quote as u8,
            self.ext_saw_outside_quote as u8,
            self.heredocs.len() as u8,
        ];
        for heredoc in &self.heredocs {
            if out.len() + 3 + 4 + heredoc.delimiter.len() >= 1024 {
                return Vec::new();
            }
            out.push(heredoc.is_raw as u8);
            out.push(heredoc.started as u8);
            out.push(heredoc.allows_indent as u8);
            out.extend_from_slice(&(heredoc.delimiter.len() as u32).to_le_bytes());
            out.extend_from_slice(&heredoc.delimiter);
        }
        out
    }

    fn deserialize(&mut self, data: &[u8]) {
        if data.is_empty() {
            // As in C, the heredocs are reset but kept.
            for heredoc in &mut self.heredocs {
                heredoc.reset();
            }
            return;
        }
        let byte = |i: usize| data.get(i).copied().unwrap_or(0);
        self.last_glob_paren_depth = byte(0);
        self.ext_was_in_double_quote = byte(1) != 0;
        self.ext_saw_outside_quote = byte(2) != 0;
        let count = byte(3) as usize;
        let mut size = 4;
        for i in 0..count {
            if i >= self.heredocs.len() {
                self.heredocs.push(Heredoc::default());
            }
            let heredoc = &mut self.heredocs[i];
            heredoc.is_raw = byte(size) != 0;
            heredoc.started = byte(size + 1) != 0;
            heredoc.allows_indent = byte(size + 2) != 0;
            size += 3;
            let len = u32::from_le_bytes([byte(size), byte(size + 1), byte(size + 2), byte(size + 3)]) as usize;
            size += 4;
            heredoc.delimiter.clear();
            heredoc.delimiter.extend_from_slice(data.get(size..size + len).unwrap_or(&[]));
            size += len;
        }
    }
}

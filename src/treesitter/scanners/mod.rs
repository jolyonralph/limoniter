//! The external scanners: the parts of a grammar's lexer written by hand in C (`src/scanner.c`), for tokens a
//! table can't describe (Python's indentation, heredocs, raw strings). Each is ported by hand into safe Rust here,
//! keeping its original copyright notice.

use super::lexer::Lexer;

pub mod bash;
pub mod cpp;
pub mod css;
pub mod html;
pub mod javascript;
pub mod php;
pub mod python;
pub mod rust;
pub mod typescript;

/// A grammar's external scanner, as the C `tree_sitter_NAME_external_scanner_*` functions.
pub trait ExternalScanner: Send {
    /// Tries to read one of the tokens marked valid; on success sets `lexer.result_symbol` (an index into the
    /// grammar's external tokens) and returns true.
    fn scan(&mut self, lexer: &mut Lexer, valid_symbols: &[bool]) -> bool;
    /// The scanner's state, to be stored on the token it just made (at most 1024 bytes).
    fn serialize(&self) -> Vec<u8>;
    /// Restores a state `serialize` made (empty means the initial state).
    fn deserialize(&mut self, data: &[u8]);
}

/// Whether the external token at `index` is valid here.
pub(crate) fn valid(valid_symbols: &[bool], index: usize) -> bool {
    valid_symbols.get(index).copied().unwrap_or(false)
}

/// Whether a character is Unicode white space, as C's `iswspace`.
pub(crate) fn is_space(c: i32) -> bool {
    char::from_u32(c as u32).is_some_and(char::is_whitespace)
}

/// Whether a character is a letter, as C's `iswalpha`.
pub(crate) fn is_alpha(c: i32) -> bool {
    char::from_u32(c as u32).is_some_and(char::is_alphabetic)
}

/// Whether a character is a letter or digit, as C's `iswalnum`.
pub(crate) fn is_alnum(c: i32) -> bool {
    char::from_u32(c as u32).is_some_and(char::is_alphanumeric)
}

/// Whether a character is an ASCII digit, as C's `iswdigit`.
pub(crate) fn is_digit(c: i32) -> bool {
    (b'0' as i32..=b'9' as i32).contains(&c)
}

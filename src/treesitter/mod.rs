//! Tree-sitter, ported to safe Rust.
//!
//! Tree-sitter (<https://tree-sitter.github.io>) parses source code into a syntax tree that is kept up to date as the
//! text changes: after an edit only the part that changed is parsed again. This is a port of its C runtime
//! (version 0.27.3, MIT licence, Copyright (c) 2018 Max Brunsfeld) into safe Rust, following the C closely so the
//! trees come out the same. The data layouts differ where safe Rust wants them to: subtrees are shared through
//! `Arc`, the parse stack's nodes live in an arena and refer to each other by index, and the lexer reads one
//! contiguous UTF-8 text.
//!
//! The grammars themselves are not code here but tables: `tools/treesitter_convert.py` reads each grammar's
//! generated `parser.c` and writes `data/treesitter/NAME.bin`, which [`language::Language::load`] reads. The few
//! grammars with hand-written external scanners (`scanner.c`) have them ported by hand under `scanners/`.
//! Each grammar's copyright notice is kept in `data/treesitter/LICENSES.txt`.
//!
//! What is left out of the C library: WebAssembly grammars, included ranges (parsing only parts of a file; languages
//! inside other languages are parsed another way, see `injection.rs`), cancelling a parse part-way, logging and dot graphs, and changed-range
//! reports. Queries are a fresh implementation of the same `.scm` pattern language (see `query.rs`), written for
//! highlighting, folding and outlines rather than as a copy of `query.c`.

// The port keeps the C library's API whole (supertypes, aliases, sibling walks and the like), though the editor
// doesn't use all of it yet.
#![allow(dead_code)]

pub mod injection;
pub mod language;
pub mod languages;
pub mod lexer;
pub mod node;
pub mod parser;
pub mod query;
pub mod scanners;
mod stack;
pub mod subtree;

#[cfg(test)]
mod corpus_tests;
#[cfg(test)]
mod tests;

pub use language::Language;
pub use node::Tree;
pub use parser::Parser;
pub use query::Query;

pub type Symbol = u16;
pub type StateId = u16;
pub type FieldId = u16;

/// The symbol for the end of the input.
pub const SYM_END: Symbol = 0;
/// The symbol of an ERROR node.
pub const SYM_ERROR: Symbol = u16::MAX;
/// The hidden symbol that groups the tokens skipped while recovering from an error.
pub const SYM_ERROR_REPEAT: Symbol = u16::MAX - 1;
/// The parse state used while recovering from an error.
pub const ERROR_STATE: StateId = 0;
/// A subtree's parse state when it can't be reused on its own (it was made where the parse was ambiguous).
pub const TREE_STATE_NONE: StateId = u16::MAX;

pub const ERROR_COST_PER_RECOVERY: u32 = 500;
pub const ERROR_COST_PER_MISSING_TREE: u32 = 110;
pub const ERROR_COST_PER_SKIPPED_TREE: u32 = 100;
pub const ERROR_COST_PER_SKIPPED_LINE: u32 = 30;
pub const ERROR_COST_PER_SKIPPED_CHAR: u32 = 1;

/// A row and a column, both counted from zero; columns count bytes, as Tree-sitter's do.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct Point {
    pub row: u32,
    pub column: u32,
}

impl Point {
    pub const fn new(row: u32, column: u32) -> Point {
        Point { row, column }
    }

    pub fn add(self, b: Point) -> Point {
        if b.row > 0 {
            Point::new(self.row + b.row, b.column)
        } else {
            Point::new(self.row, self.column + b.column)
        }
    }

    pub fn sub(self, b: Point) -> Point {
        if self.row > b.row {
            Point::new(self.row - b.row, self.column)
        } else {
            Point::new(0, self.column.saturating_sub(b.column))
        }
    }
}

/// A length in bytes, with the rows and columns it spans.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Hash)]
pub struct Length {
    pub bytes: u32,
    pub extent: Point,
}

impl Length {
    pub const ZERO: Length = Length { bytes: 0, extent: Point::new(0, 0) };
    pub const UNDEFINED: Length = Length { bytes: 0, extent: Point::new(0, 1) };

    pub const fn new(bytes: u32, extent: Point) -> Length {
        Length { bytes, extent }
    }

    pub fn is_undefined(self) -> bool {
        self.bytes == 0 && self.extent.column != 0
    }

    pub fn add(self, b: Length) -> Length {
        Length { bytes: self.bytes.wrapping_add(b.bytes), extent: self.extent.add(b.extent) }
    }

    pub fn sub(self, b: Length) -> Length {
        Length { bytes: self.bytes.saturating_sub(b.bytes), extent: self.extent.sub(b.extent) }
    }

    pub fn saturating_sub(self, b: Length) -> Length {
        if self.bytes > b.bytes {
            self.sub(b)
        } else {
            Length::ZERO
        }
    }
}

/// An edit to the text, as given to [`Tree::edit`]: where it starts, where the old text ended and where the new
/// text ends, in bytes and in rows and columns.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct InputEdit {
    pub start_byte: u32,
    pub old_end_byte: u32,
    pub new_end_byte: u32,
    pub start_point: Point,
    pub old_end_point: Point,
    pub new_end_point: Point,
}

impl InputEdit {
    /// The edit that replaces `old_end - start` bytes at `start` of `old_text` with `new_len` bytes of
    /// `new_text`: works out the rows and columns from the two texts.
    pub fn from_texts(old_text: &[u8], new_text: &[u8], start: usize, old_end: usize, new_end: usize) -> InputEdit {
        InputEdit {
            start_byte: start as u32,
            old_end_byte: old_end as u32,
            new_end_byte: new_end as u32,
            start_point: point_at(old_text, start),
            old_end_point: point_at(old_text, old_end),
            new_end_point: point_at(new_text, new_end),
        }
    }
}

/// The row and column of a byte offset in a text.
pub fn point_at(text: &[u8], offset: usize) -> Point {
    let offset = offset.min(text.len());
    let before = &text[..offset];
    let row = memchr::memchr_iter(b'\n', before).count() as u32;
    let line_start = memchr::memrchr(b'\n', before).map_or(0, |i| i + 1);
    Point::new(row, (offset - line_start) as u32)
}

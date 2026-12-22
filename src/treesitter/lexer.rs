//! The lexer the generated lex tables and the external scanners read characters through. Follows the C runtime's
//! `lexer.c`, for one UTF-8 text read whole (the C version reads chunks from a callback, and can skip between
//! "included ranges"; neither is needed here, so the one range is the whole text).

use super::{Length, Point, Symbol};

const BYTE_ORDER_MARK: i32 = 0xFEFF;
/// The lookahead for bytes that aren't valid UTF-8.
pub const DECODE_ERROR: i32 = -1;

#[derive(Clone, Copy, Default, Debug)]
pub struct ColumnData {
    pub value: u32,
    pub valid: bool,
}

#[derive(Default)]
pub struct Lexer {
    /// The character after the current position (0 at the end of the text).
    pub lookahead: i32,
    /// The token the lexer or scanner found.
    pub result_symbol: Symbol,
    pub(crate) text: Vec<u8>,
    pub(crate) current_position: Length,
    pub(crate) token_start_position: Length,
    pub(crate) token_end_position: Length,
    at_eof: bool,
    has_chunk: bool,
    chunk_start: u32,
    chunk_size: u32,
    lookahead_size: u32,
    pub(crate) did_get_column: bool,
    pub(crate) column_data: ColumnData,
}

/// Decodes one UTF-8 character: its code point and length, or `DECODE_ERROR` and 1.
fn decode_utf8(bytes: &[u8]) -> (i32, u32) {
    let b0 = bytes[0] as u32;
    let (len, min, init) = match b0 {
        0x00..=0x7F => return (b0 as i32, 1),
        0xC2..=0xDF => (2, 0x80, b0 & 0x1F),
        0xE0..=0xEF => (3, 0x800, b0 & 0x0F),
        0xF0..=0xF4 => (4, 0x10000, b0 & 0x07),
        _ => return (DECODE_ERROR, 1),
    };
    if bytes.len() < len {
        return (DECODE_ERROR, 1);
    }
    let mut cp = init;
    for &b in &bytes[1..len] {
        if b & 0xC0 != 0x80 {
            return (DECODE_ERROR, 1);
        }
        cp = (cp << 6) | (b as u32 & 0x3F);
    }
    if cp < min || cp > 0x10FFFF || (0xD800..=0xDFFF).contains(&cp) {
        return (DECODE_ERROR, 1);
    }
    (cp as i32, len as u32)
}

impl Lexer {
    pub fn new() -> Lexer {
        Lexer::default()
    }

    /// Starts reading a new text from its beginning.
    pub(crate) fn set_input(&mut self, text: &[u8]) {
        self.text.clear();
        self.text.extend_from_slice(text);
        self.clear_chunk();
        self.current_position = Length::ZERO;
        self.goto(Length::ZERO);
    }

    fn set_column_data(&mut self, value: u32) {
        self.column_data = ColumnData { value, valid: true };
    }

    fn increment_column_data(&mut self) {
        if self.column_data.valid {
            self.column_data.value += 1;
        }
    }

    fn invalidate_column_data(&mut self) {
        self.column_data = ColumnData::default();
    }

    /// Whether the lexer has reached the end of the text.
    pub fn eof(&self) -> bool {
        self.at_eof
    }

    fn clear_chunk(&mut self) {
        self.has_chunk = false;
        self.chunk_size = 0;
        self.chunk_start = 0;
    }

    fn get_chunk(&mut self) {
        self.chunk_start = self.current_position.bytes;
        let len = self.text.len() as u32;
        self.chunk_size = len.saturating_sub(self.chunk_start);
        self.has_chunk = self.chunk_size > 0;
        if self.chunk_size == 0 {
            self.at_eof = true;
        }
    }

    fn get_lookahead(&mut self) {
        let position_in_chunk = self.current_position.bytes.wrapping_sub(self.chunk_start);
        let size = self.chunk_size.saturating_sub(position_in_chunk);
        if size == 0 || !self.has_chunk {
            self.lookahead_size = 1;
            self.lookahead = 0;
            return;
        }
        let at = self.current_position.bytes as usize;
        let bytes = &self.text[at..at + size as usize];
        let (c, len) = decode_utf8(bytes);
        self.lookahead = c;
        self.lookahead_size = if c == DECODE_ERROR { 1 } else { len };
    }

    fn goto(&mut self, position: Length) {
        if position.bytes != self.current_position.bytes {
            self.invalidate_column_data();
        }
        self.current_position = position;
        // The one included range covers everything, so the position is always inside it.
        self.at_eof = false;
        if self.has_chunk
            && (self.current_position.bytes < self.chunk_start
                || self.current_position.bytes >= self.chunk_start + self.chunk_size)
        {
            self.clear_chunk();
        }
        self.lookahead_size = 0;
        self.lookahead = 0;
    }

    fn do_advance(&mut self, skip: bool) {
        if self.lookahead_size > 0 {
            if self.lookahead == '\n' as i32 {
                self.current_position.extent.row += 1;
                self.current_position.extent.column = 0;
                self.set_column_data(0);
            } else {
                let is_bom = self.current_position.bytes == 0 && self.lookahead == BYTE_ORDER_MARK;
                if !is_bom {
                    self.increment_column_data();
                }
                self.current_position.extent.column += self.lookahead_size;
            }
            self.current_position.bytes += self.lookahead_size;
        }
        if skip {
            self.token_start_position = self.current_position;
        }
        if self.current_position.bytes < self.chunk_start
            || self.current_position.bytes >= self.chunk_start + self.chunk_size
        {
            self.get_chunk();
        }
        self.get_lookahead();
    }

    /// Moves past the lookahead character; `skip` treats it as space before the token rather than part of it.
    pub fn advance(&mut self, skip: bool) {
        if !self.has_chunk {
            return;
        }
        let next_position = self.current_position.bytes + 1;
        if self.lookahead_size == 1
            && self.lookahead != '\n' as i32
            && next_position < self.chunk_start + self.chunk_size
        {
            let next_byte = self.text[next_position as usize];
            if next_byte < 0x80 {
                self.increment_column_data();
                self.current_position.bytes += 1;
                self.current_position.extent.column += 1;
                if skip {
                    self.token_start_position = self.current_position;
                }
                self.lookahead = next_byte as i32;
                return;
            }
        }
        self.do_advance(skip);
    }

    /// Marks the current position as the end of the token (it can be called again to make the token longer).
    pub fn mark_end(&mut self) {
        self.token_end_position = self.current_position;
    }

    /// The column of the current position, in characters.
    pub fn get_column(&mut self) -> u32 {
        self.did_get_column = true;
        if !self.column_data.valid {
            let goal_byte = self.current_position.bytes;
            let start_of_col = Length::new(
                self.current_position.bytes - self.current_position.extent.column,
                Point::new(self.current_position.extent.row, 0),
            );
            self.goto(start_of_col);
            self.set_column_data(0);
            self.get_chunk();
            if !self.eof() {
                self.get_lookahead();
                while self.current_position.bytes < goal_byte && !self.eof() && self.has_chunk {
                    self.do_advance(false);
                    if self.eof() {
                        break;
                    }
                }
            }
        }
        self.column_data.value
    }

    /// Whether the lexer is at the start of an included range: here, the start of the text.
    pub fn is_at_included_range_start(&self) -> bool {
        !self.at_eof && self.current_position.bytes == 0
    }

    pub(crate) fn reset(&mut self, position: Length) {
        if position.bytes != self.current_position.bytes {
            self.goto(position);
        }
    }

    pub(crate) fn start(&mut self) {
        self.token_start_position = self.current_position;
        self.token_end_position = Length::UNDEFINED;
        self.result_symbol = 0;
        self.did_get_column = false;
        if !self.eof() {
            if self.chunk_size == 0 {
                self.get_chunk();
            }
            if self.lookahead_size == 0 {
                self.get_lookahead();
            }
            if self.current_position.bytes == 0 {
                if self.lookahead == BYTE_ORDER_MARK {
                    self.advance(true);
                }
                self.set_column_data(0);
            }
        }
    }

    pub(crate) fn finish(&mut self, lookahead_end_byte: &mut u32) {
        if self.token_end_position.is_undefined() {
            self.mark_end();
        }
        if self.token_end_position.bytes < self.token_start_position.bytes {
            self.token_start_position = self.token_end_position;
        }
        let mut current_lookahead_end_byte = self.current_position.bytes + 1;
        if self.lookahead == DECODE_ERROR {
            current_lookahead_end_byte += 4;
        }
        if current_lookahead_end_byte > *lookahead_end_byte {
            *lookahead_end_byte = current_lookahead_end_byte;
        }
    }
}

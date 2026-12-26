//! Excel's older workbooks (`.xls`): Excel 5 and 95, whose stream is called `Book` (BIFF5), and Excel 97 to 2003, whose
//! stream is `Workbook` (BIFF8), read into tables of data, one to a sheet, as `xlsx` reads the newer ones. The stream is
//! a run of records, each a two-byte code and a two-byte length, followed by its bytes: first the workbook's own (the
//! sheets' names, the number formats, the shared words), then each sheet's. Written from Microsoft's published
//! description ([MS-XLS]) and OpenOffice's of the older format.
//!
//! Formulas show the value Excel last worked out, which is kept beside each; the formulas themselves aren't read.

use crate::compound::Compound;
use crate::data_table::{Cell, DataTable};
use crate::i18n::{tf, tr};
use crate::xlsx::{Shown, shown_by_format, shown_by_id, shown_number, table_of};
use std::collections::HashMap;

/// The most columns a sheet of these has. A row's number can't be more than 65,535.
const MOST_COLUMNS: usize = 256;

pub fn is_xls_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".xls", ".xlt"].iter().any(|e| lower.ends_with(e))
}

/// Whether the bytes are a workbook of these. Files called `.xls` are often something else: a web page or
/// tab-separated text that a program wrote for Excel to open.
pub fn is_workbook(bytes: &[u8]) -> bool {
    Compound::open(bytes).is_some_and(|file| file.has("Workbook") || file.has("Book"))
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?)))
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn real(bytes: &[u8], at: usize) -> Option<f64> {
    Some(f64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// One record: its code, where the next starts, and its bytes.
fn record(stream: &[u8], at: usize) -> Option<(usize, usize, &[u8])> {
    let (code, len) = (word(stream, at)?, word(stream, at + 2)?);
    let from = at + 4;
    Some((code, from + len, stream.get(from..(from + len).min(stream.len()))?))
}

/// A number packed in four bytes: a whole number, or the top of a real one, either perhaps to be divided by 100.
fn packed(rk: u32) -> f64 {
    let value = if rk & 2 != 0 { f64::from((rk as i32) >> 2) } else { f64::from_bits(u64::from(rk & 0xFFFF_FFFC) << 32) };
    if rk & 1 != 0 { value / 100.0 } else { value }
}

fn error_words(code: u8) -> &'static str {
    match code {
        0x00 => "#NULL!",
        0x07 => "#DIV/0!",
        0x0F => "#VALUE!",
        0x17 => "#REF!",
        0x1D => "#NAME?",
        0x24 => "#NUM!",
        0x2A => "#N/A",
        _ => "#ERR",
    }
}

/// Bytes read across a record and the ones that continue it.
struct Joined<'a> {
    parts: Vec<&'a [u8]>,
    part: usize,
    at: usize,
}

impl Joined<'_> {
    /// Moves to the next part when this one is used up. False at the end.
    fn ready(&mut self) -> bool {
        while self.parts.get(self.part).is_some_and(|p| self.at >= p.len()) {
            self.part += 1;
            self.at = 0;
        }
        self.part < self.parts.len()
    }

    fn byte(&mut self) -> Option<u8> {
        self.ready().then(|| {
            self.at += 1;
            self.parts[self.part][self.at - 1]
        })
    }

    fn word(&mut self) -> Option<usize> {
        Some(usize::from(self.byte()?) | usize::from(self.byte()?) << 8)
    }

    fn skip(&mut self, mut n: usize) {
        while n > 0 && self.ready() {
            let step = n.min(self.parts[self.part].len() - self.at);
            self.at += step;
            n -= step;
        }
    }

    /// Excel 97's words, `count` characters of them: a byte of flags (two bytes a character, phonetic guides, runs of
    /// fonts), then the characters. Where they go on in the next record, that starts with a byte of flags of its own.
    fn words(&mut self, count: usize) -> Option<String> {
        let flags = self.byte()?;
        let runs = if flags & 8 != 0 { self.word()? } else { 0 };
        let guides = if flags & 4 != 0 { self.word()? | self.word()? << 16 } else { 0 };
        let mut wide = flags & 1 != 0;
        let mut units: Vec<u16> = Vec::with_capacity(count.min(65_536));
        while units.len() < count {
            if self.parts.get(self.part).is_none_or(|p| self.at >= p.len()) {
                if !self.ready() {
                    break;
                }
                wide = self.byte()? & 1 != 0;
                continue;
            }
            units.push(if wide { self.word()? as u16 } else { u16::from(self.byte()?) });
        }
        self.skip(runs * 4);
        self.skip(guides);
        Some(String::from_utf16_lossy(&units))
    }
}

struct Book<'a> {
    stream: &'a [u8],
    /// Excel 97 or later, with its words in Unicode.
    new: bool,
    set: &'static encoding_rs::Encoding,
    system_1904: bool,
    strings: Vec<String>,
    /// For each cell format, whether its numbers are dates.
    shown: Vec<Shown>,
    /// Each sheet's name and where its records start.
    sheets: Vec<(String, usize)>,
}

fn character_set(code_page: usize) -> &'static encoding_rs::Encoding {
    let label = match code_page {
        10000 | 32768 => "macintosh".to_string(),
        932 => "shift_jis".to_string(),
        936 => "gbk".to_string(),
        949 => "euc-kr".to_string(),
        950 => "big5".to_string(),
        n => format!("windows-{n}"),
    };
    encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

impl<'a> Book<'a> {
    fn old_words(&self, bytes: &[u8]) -> String {
        self.set.decode_without_bom_handling(bytes).0.into_owned()
    }

    /// Words with their length before them, one or two bytes of it, in the form of either format.
    fn sized_words(&self, bytes: &[u8], at: usize, long_count: bool) -> String {
        let count = if long_count { word(bytes, at) } else { bytes.get(at).map(|n| usize::from(*n)) }.unwrap_or(0);
        let rest = bytes.get(at + if long_count { 2 } else { 1 }..).unwrap_or(&[]);
        if self.new { Joined { parts: vec![rest], part: 0, at: 0 }.words(count).unwrap_or_default() } else { self.old_words(&rest[..count.min(rest.len())]) }
    }

    fn open(stream: &'a [u8]) -> Result<Book<'a>, String> {
        let not_one = || tr("This isn't an Excel workbook that can be read: its records don't start as they should.").to_string();
        let (first, mut at, body) = record(stream, 0).ok_or_else(not_one)?;
        let version = word(body, 0).unwrap_or(0);
        if first != 0x809 || !matches!(version, 0x500 | 0x600) {
            return Err(not_one());
        }
        let mut book = Book { stream, new: version == 0x600, set: encoding_rs::WINDOWS_1252, system_1904: false, strings: Vec::new(), shown: Vec::new(), sheets: Vec::new() };
        let (mut formats, mut styles): (HashMap<usize, Shown>, Vec<usize>) = Default::default();
        while let Some((code, next, body)) = record(stream, at) {
            at = next;
            match code {
                0x0A => break,
                0x2F => return Err(tr("This workbook has a password, and can't be read without it.").into()),
                0x22 => book.system_1904 = word(body, 0) == Some(1),
                0x42 => book.set = character_set(word(body, 0).unwrap_or(1252)),
                0x41E => {
                    let code = book.sized_words(body, 2, book.new);
                    formats.insert(word(body, 0).unwrap_or(0), shown_by_format(&code));
                }
                0xE0 => styles.push(word(body, 2).unwrap_or(0)),
                // Sheets of cells only: charts, and the older macros and Visual Basic, are the other kinds.
                0x85 if body.get(5) == Some(&0) => {
                    let name = book.sized_words(body, 6, false);
                    book.sheets.push((name, long(body, 0).unwrap_or(u32::MAX) as usize));
                }
                0xFC => {
                    let mut parts = vec![body];
                    while let Some((0x3C, next, more)) = record(stream, at) {
                        parts.push(more);
                        at = next;
                    }
                    let mut joined = Joined { parts, part: 0, at: 0 };
                    joined.skip(8);
                    while joined.ready() {
                        let Some(words) = joined.word().and_then(|count| joined.words(count)) else { break };
                        book.strings.push(words);
                    }
                }
                _ => {}
            }
        }
        book.shown = styles.into_iter().map(|id| formats.get(&id).copied().unwrap_or_else(|| shown_by_id(id as u32))).collect();
        Ok(book)
    }

    fn number(&self, value: f64, style: usize) -> Cell {
        shown_number(&value.to_string(), self.shown.get(style).copied().unwrap_or(Shown::Plain), self.system_1904)
    }

    /// A sheet's cells as rows, with gaps filled with nothing.
    fn rows(&self, mut at: usize) -> Vec<Vec<Cell>> {
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut put = |row: usize, column: usize, cell: Cell| {
            if column >= MOST_COLUMNS || cell == Cell::Null || cell == Cell::Text(String::new()) {
                return;
            }
            if rows.len() <= row {
                rows.resize(row + 1, Vec::new());
            }
            if rows[row].len() <= column {
                rows[row].resize(column + 1, Cell::Null);
            }
            rows[row][column] = cell;
        };
        // A chart drawn on the sheet has records of its own among the sheet's, between a start and an end.
        let mut depth = 0;
        let mut waiting: Option<(usize, usize)> = None;
        while let Some((code, next, body)) = record(self.stream, at) {
            at = next;
            match code {
                0x809 => depth += 1,
                0x0A => {
                    depth -= 1;
                    if depth <= 0 {
                        break;
                    }
                }
                _ if depth > 1 => {}
                // The words a formula worked out come in the record after it.
                0x207 => {
                    if let Some((row, column)) = waiting.take() {
                        put(row, column, Cell::Text(self.sized_words(body, 0, true)));
                    }
                }
                0x203 | 0x27E | 0xBD | 0x204 | 0xD6 | 0xFD | 0x205 | 0x06 | 0x206 | 0x406 => {
                    let (Some(row), Some(column), Some(style)) = (word(body, 0), word(body, 2), word(body, 4)) else { continue };
                    let cell = match code {
                        0x203 => real(body, 6).map(|v| self.number(v, style)),
                        0x27E => long(body, 6).map(|rk| self.number(packed(rk), style)),
                        0xBD => {
                            // A run of packed numbers, each with its format, then the last one's column.
                            for (i, pair) in body[4..].as_chunks::<6>().0.iter().enumerate() {
                                put(row, column + i, self.number(packed(long(pair, 2).unwrap_or(0)), word(pair, 0).unwrap_or(0)));
                            }
                            None
                        }
                        0x204 | 0xD6 => Some(Cell::Text(self.sized_words(body, 6, true))),
                        0xFD => long(body, 6).and_then(|i| self.strings.get(i as usize)).map(|s| Cell::Text(s.clone())),
                        0x205 => match (body.get(6), body.get(7)) {
                            (Some(value), Some(0)) => Some(Cell::Bool(*value != 0)),
                            (Some(value), _) => Some(Cell::Text(error_words(*value).into())),
                            _ => None,
                        },
                        _ => {
                            // A formula's value: a real number, unless its last two bytes say it's something else.
                            waiting = None;
                            match (word(body, 12), body.get(6), body.get(8)) {
                                (Some(0xFFFF), Some(0), _) => {
                                    waiting = Some((row, column));
                                    None
                                }
                                (Some(0xFFFF), Some(1), Some(value)) => Some(Cell::Bool(*value != 0)),
                                (Some(0xFFFF), Some(2), Some(value)) => Some(Cell::Text(error_words(*value).into())),
                                (Some(0xFFFF), ..) => None,
                                _ => real(body, 6).map(|v| self.number(v, style)),
                            }
                        }
                    };
                    if let Some(cell) = cell {
                        put(row, column, cell);
                    }
                }
                _ => {}
            }
        }
        rows
    }
}

/// Every sheet of a workbook with cells in it, as its name and its table.
pub fn read(bytes: &[u8]) -> Result<Vec<(String, DataTable)>, String> {
    let file = Compound::open(bytes).ok_or_else(|| tr("This isn't an Excel 5 to 2003 workbook.").to_string())?;
    // A workbook saved for both Excel 95 and 97 has both streams; the newer one keeps more.
    let stream = file.stream("Workbook").or_else(|| file.stream("Book")).ok_or_else(|| tr("This isn't an Excel workbook: it has no Workbook or Book inside it.").to_string())?;
    let book = Book::open(&stream)?;
    let out: Vec<(String, DataTable)> = book.sheets.iter().map(|(name, at)| (name.clone(), table_of(book.rows(*at)))).filter(|(_, table)| !table.columns.is_empty()).collect();
    if out.is_empty() {
        return Err(if book.sheets.is_empty() { tr("This workbook has no sheets with cells in them.").into() } else { tf!("None of this workbook's {} sheets has any cells in it.", book.sheets.len()) });
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn rec(out: &mut Vec<u8>, code: u16, body: &[u8]) {
        out.extend_from_slice(&code.to_le_bytes());
        out.extend_from_slice(&(body.len() as u16).to_le_bytes());
        out.extend_from_slice(body);
    }

    fn cell(out: &mut Vec<u8>, code: u16, row: u16, column: u16, style: u16, rest: &[u8]) {
        let mut body: Vec<u8> = [row, column, style].iter().flat_map(|n| n.to_le_bytes()).collect();
        body.extend_from_slice(rest);
        rec(out, code, &body);
    }

    fn words(new: bool, long: bool, text: &str) -> Vec<u8> {
        let mut out = if long { (text.chars().count() as u16).to_le_bytes().to_vec() } else { vec![text.chars().count() as u8] };
        if new {
            out.push(1);
            out.extend(text.encode_utf16().flat_map(|u| u.to_le_bytes()));
        } else {
            out.extend(encoding_rs::WINDOWS_1252.encode(text).0.iter());
        }
        out
    }

    fn start(out: &mut Vec<u8>, new: bool, kind: u16) {
        let body: Vec<u8> = [if new { 0x600 } else { 0x500 }, kind, 0, 0].iter().flat_map(|n: &u16| n.to_le_bytes()).collect();
        rec(out, 0x809, &body);
    }

    /// A workbook of either format with a sheet of each kind of cell, a chart (left out) and a second sheet.
    pub fn sample(new: bool) -> Vec<u8> {
        let mut first = Vec::new();
        start(&mut first, new, 0x10);
        for (i, name) in ["Item", "Price", "Bought", "Note"].iter().enumerate() {
            cell(&mut first, 0x204, 0, i as u16, 0, &words(new, true, name));
        }
        if new {
            cell(&mut first, 0xFD, 1, 0, 0, &1u32.to_le_bytes());
        } else {
            cell(&mut first, 0xD6, 1, 0, 0, &words(new, true, "Caf\u{E9} \u{A3}5"));
        }
        // 12.34 as 1234 over 100, whole.
        cell(&mut first, 0x27E, 1, 1, 0, &((1234u32 << 2) | 3).to_le_bytes());
        cell(&mut first, 0x203, 1, 2, 1, &36200f64.to_le_bytes());
        // A chart on the sheet, whose own numbers aren't the sheet's.
        start(&mut first, new, 0x20);
        cell(&mut first, 0x203, 9, 9, 0, &1f64.to_le_bytes());
        rec(&mut first, 0x0A, &[]);
        let formula = |value: [u8; 8]| [&value[..], &[0; 8]].concat();
        cell(&mut first, 0x06, 1, 3, 0, &formula([0, 0, 0, 0, 0, 0, 0xFF, 0xFF]));
        rec(&mut first, 0x207, &words(new, true, "worked out"));
        cell(&mut first, 0x06, 2, 0, 0, &formula(2.5f64.to_le_bytes()));
        cell(&mut first, 0x06, 2, 1, 0, &formula([2, 0, 7, 0, 0, 0, 0xFF, 0xFF]));
        cell(&mut first, 0x06, 2, 2, 0, &formula([1, 0, 1, 0, 0, 0, 0xFF, 0xFF]));
        cell(&mut first, 0x205, 2, 3, 0, &[0x2A, 1]);
        // Three packed numbers in a run: 7, -8 and 0.5.
        let mut run: Vec<u8> = [3u16, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        for rk in [(7u32 << 2) | 2, ((-8i32 as u32) << 2) | 2, (0.5f64.to_bits() >> 32) as u32] {
            run.extend_from_slice(&0u16.to_le_bytes());
            run.extend_from_slice(&rk.to_le_bytes());
        }
        run.extend_from_slice(&2u16.to_le_bytes());
        rec(&mut first, 0xBD, &run);
        rec(&mut first, 0x0A, &[]);
        let mut second = Vec::new();
        start(&mut second, new, 0x10);
        cell(&mut second, 0x203, 0, 0, 2, &0.75f64.to_le_bytes());
        rec(&mut second, 0x0A, &[]);

        let globals = |places: [u32; 3]| {
            let mut out = Vec::new();
            start(&mut out, new, 5);
            rec(&mut out, 0x42, &(if new { 1200u16 } else { 1252 }).to_le_bytes());
            rec(&mut out, 0x41E, &[&164u16.to_le_bytes()[..], &words(new, new, "dd\\-mmm\\-yy")].concat());
            for format in [0u16, 164, 21] {
                rec(&mut out, 0xE0, &[0u16, format, 0, 0, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>());
            }
            for ((name, kind), place) in [("Costs", 0u8), ("Chart1", 2), ("Times", 0)].iter().zip(places) {
                rec(&mut out, 0x85, &[&place.to_le_bytes()[..], &[0, *kind], &words(new, false, name)].concat());
            }
            if new {
                // The shared words, the second carrying on in the next record, there one byte a character, with a run
                // of fonts after it.
                let mut body: Vec<u8> = [2u32, 2].iter().flat_map(|n| n.to_le_bytes()).collect();
                body.extend(words(true, true, "unused"));
                body.extend_from_slice(&7u16.to_le_bytes());
                body.push(9);
                body.extend_from_slice(&1u16.to_le_bytes());
                body.extend("Caf".encode_utf16().flat_map(|u| u.to_le_bytes()));
                rec(&mut out, 0xFC, &body);
                rec(&mut out, 0x3C, &[0, 0xE9, b' ', 0xA3, b'5', 0, 0, 0, 0]);
            }
            rec(&mut out, 0x0A, &[]);
            out
        };
        let at = globals([0; 3]).len() as u32;
        let mut stream = globals([at, 0, at + first.len() as u32]);
        stream.extend(first);
        stream.extend(second);
        crate::compound::build(&[(if new { "Workbook" } else { "Book" }, stream)])
    }

    #[test]
    fn both_formats_read_with_every_kind_of_cell() {
        for new in [false, true] {
            let bytes = sample(new);
            assert!(is_workbook(&bytes));
            let sheets = read(&bytes).unwrap();
            assert_eq!(sheets.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Costs", "Times"]);
            let table = &sheets[0].1;
            assert_eq!(table.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Item", "Price", "Bought", "Note"]);
            let text = |s: &str| Cell::Text(s.into());
            assert_eq!(table.rows[0], [text("Caf\u{E9} \u{A3}5"), Cell::Real(12.34), text("1999-02-09"), text("worked out")], "new {new}");
            assert_eq!(table.rows[1], [Cell::Real(2.5), text("#DIV/0!"), Cell::Bool(true), text("#N/A")]);
            assert_eq!(table.rows[2], [Cell::Int(7), Cell::Int(-8), Cell::Real(0.5), Cell::Null]);
            assert_eq!(table.rows.len(), 3);
            assert_eq!(sheets[1].1.rows[0], [text("18:00:00")]);
        }
    }

    #[test]
    fn what_isnt_a_workbook_or_has_a_password_says_so() {
        assert!(!is_workbook(b"<html><table>") && read(b"<html><table>").is_err());
        assert!(!is_workbook(&crate::compound::build(&[("WordDocument", vec![0; 600])])));
        let mut stream = Vec::new();
        start(&mut stream, true, 5);
        rec(&mut stream, 0x2F, &[0; 6]);
        let bytes = crate::compound::build(&[("Workbook", stream)]);
        assert!(read(&bytes).unwrap_err().contains("password"));
    }

    #[test]
    fn damage_never_panics() {
        for new in [false, true] {
            let bytes = sample(new);
            for len in (0..bytes.len()).step_by(11) {
                let _ = read(&bytes[..len]);
            }
            let mut seed = 99u32;
            let mut next = || {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (seed >> 8) as usize
            };
            for _ in 0..3000 {
                let mut bad = bytes.clone();
                for _ in 0..4 {
                    let at = 512 + next() % (bad.len() - 512);
                    bad[at] = next() as u8;
                }
                let _ = read(&bad);
            }
        }
    }

    /// The person's own workbooks, in the folder named by LIMONITER_XLS_FOLDER.
    #[test]
    #[ignore = "needs the person's own workbooks"]
    fn real_workbooks_read() {
        let Some(folder) = std::env::var_os("LIMONITER_XLS_FOLDER") else { return };
        for path in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).filter(|p| is_xls_name(&p.to_string_lossy())) {
            let sheets = read(&std::fs::read(&path).unwrap()).unwrap();
            for (name, table) in &sheets {
                let filled = table.rows.iter().flatten().filter(|c| **c != Cell::Null).count();
                println!("{} \u{203A} {name}: {} rows, {} columns, {filled} filled", path.display(), table.rows.len(), table.columns.len());
                if std::env::var_os("LIMONITER_XLS_DUMP").is_some() {
                    println!("{}", table.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join("\u{1F}"));
                    for row in &table.rows {
                        println!("{}", row.iter().map(Cell::text).collect::<Vec<_>>().join("\u{1F}"));
                    }
                }
            }
        }
    }
}

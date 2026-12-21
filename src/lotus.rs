//! Lotus 1-2-3 worksheets (`.wks`, `.wk1`, and Symphony's `.wrk` and `.wr1`) read into tables, and written back as
//! `.wk1`. A worksheet is a run of records, each a two-byte code and a two-byte length, followed by its bytes.
//! Cells come as blanks, whole numbers, real numbers, labels (words) and formulas, which keep the value 1-2-3
//! last worked out beside the formula's own bytes, a little stack program in reverse Polish. The values fill the
//! table; the formulas, written out in 1-2-3's own notation, go in a second sheet beside it.
//!
//! The later three-dimensional files (`.wk3`, `.wk4`) have a different record layout with several sheets in
//! one file, and aren't read.

use crate::data_table::{Cell, ColumnKind, DataColumn, DataTable};
use std::collections::BTreeMap;

/// The most rows and columns the first releases of 1-2-3 have.
const MOST_ROWS: usize = 8192;
const MOST_COLUMNS: usize = 256;

/// Whether a file's name says it is a Lotus worksheet this reads.
pub fn is_lotus_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".wks", ".wk1", ".wrk", ".wr1"].iter().any(|e| lower.ends_with(e))
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

/// How a number is to be shown, from the high bits of a cell's format byte.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shown {
    General,
    Fixed(u8),
    Percent(u8),
    Date,
    Time,
    Hidden,
}

fn shown_by(format: u8) -> Shown {
    let low = format & 0x0F;
    match (format >> 4) & 7 {
        0..=2 | 4 => Shown::Fixed(low.min(15)),
        3 => Shown::Percent(low),
        7 => match low {
            2..=4 | 9 | 10 => Shown::Date,
            7 | 8 | 11 | 12 => Shown::Time,
            6 => Shown::Hidden,
            _ => Shown::General,
        },
        _ => Shown::General,
    }
}

/// What a cell holds before it's laid in the table.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    cell: Cell,
    /// The formula, in 1-2-3's notation, for a formula cell.
    formula: Option<String>,
}

/// The characters 1-2-3 wrote, as its labels use the PC's own set.
fn text_of(bytes: &[u8]) -> String {
    let set = crate::charset::known("cp437");
    bytes.iter().map(|&b| if b < 0x80 { b as char } else { crate::ansi_art::glyph(set, b) }).collect()
}

fn number_cell(value: f64, shown: Shown) -> Cell {
    if !value.is_finite() {
        return Cell::Text(if value.is_nan() { "ERR".into() } else { "NA".into() });
    }
    match shown {
        Shown::Hidden => Cell::Null,
        Shown::Date | Shown::Time if value >= 0.0 => {
            let whole = value.floor();
            let seconds = ((value - whole) * 86_400.0).round() as i64;
            let (days, seconds) = if seconds >= 86_400 { (whole as i64 + 1, 0) } else { (whole as i64, seconds) };
            let clock = format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
            Cell::Text(match shown {
                Shown::Date if seconds == 0 => crate::xlsx::date_text(days, false),
                Shown::Date => format!("{} {clock}", crate::xlsx::date_text(days, false)),
                _ => clock,
            })
        }
        Shown::Percent(places) => Cell::Text(format!("{:.*}%", places as usize, value * 100.0)),
        Shown::Fixed(places) => {
            let scale = 10f64.powi(i32::from(places));
            plain(if places < 15 { (value * scale).round() / scale } else { value })
        }
        _ => plain(value),
    }
}

fn plain(value: f64) -> Cell {
    if value.fract() == 0.0 && value.abs() < 1e15 { Cell::Int(value as i64) } else { Cell::Real(value) }
}

/// A cell's address in 1-2-3's notation: A1, with dollar signs where it doesn't move when copied.
fn address(col: usize, row: usize, col_fixed: bool, row_fixed: bool) -> String {
    format!("{}{}{}{}", if col_fixed { "$" } else { "" }, crate::xlsx::column_letters(col), if row_fixed { "$" } else { "" }, row + 1)
}

/// A reference inside a formula: its two words are absolute, or (high bit set) a signed distance from the cell.
fn reference(col_word: u16, row_word: u16, at: (usize, usize)) -> String {
    let go = |w: u16, base: usize, mask: usize| -> (usize, bool) {
        if w & 0x8000 != 0 {
            let mut off = (w & 0x1FFF) as i32;
            if off & 0x1000 != 0 {
                off -= 0x2000;
            }
            ((base as i32 + off) as usize & mask, false)
        } else {
            (w as usize & mask, true)
        }
    };
    let (c, cf) = go(col_word, at.0, 0xFF);
    let (r, rf) = go(row_word, at.1, 0x1FFF);
    address(c, r, cf, rf)
}

/// The functions from code 0x1F on: their names and how many arguments they take (255 when a count follows).
const FUNCTIONS: &[(&str, u8)] = &[
    ("NA", 0), ("ERR", 0), ("ABS", 1), ("INT", 1), ("SQRT", 1), ("LOG", 1), ("LN", 1), ("PI", 0), ("SIN", 1), ("COS", 1), ("TAN", 1),
    ("ATAN2", 2), ("ATAN", 1), ("ASIN", 1), ("ACOS", 1), ("EXP", 1), ("MOD", 2), ("CHOOSE", 255), ("ISNA", 1), ("ISERR", 1),
    ("FALSE", 0), ("TRUE", 0), ("RAND", 0), ("DATE", 3), ("NOW", 0), ("PMT", 3), ("PV", 3), ("FV", 3), ("IF", 3), ("DAY", 1),
    ("MONTH", 1), ("YEAR", 1), ("ROUND", 2), ("TIME", 3), ("HOUR", 1), ("MINUTE", 1), ("SECOND", 1), ("ISNUMBER", 1),
    ("ISSTRING", 1), ("LENGTH", 1), ("VALUE", 1), ("STRING", 2), ("MID", 3), ("CHAR", 1), ("CODE", 1), ("FIND", 3),
    ("DATEVALUE", 1), ("TIMEVALUE", 1), ("CELLPOINTER", 1), ("SUM", 255), ("AVG", 255), ("COUNT", 255), ("MIN", 255),
    ("MAX", 255), ("VLOOKUP", 3), ("NPV", 2), ("VAR", 255), ("STD", 255), ("IRR", 2), ("HLOOKUP", 3), ("DSUM", 3),
    ("DAVG", 3), ("DCOUNT", 3), ("DMIN", 3), ("DMAX", 3), ("DVAR", 3), ("DSTD", 3), ("INDEX", 3), ("COLS", 1), ("ROWS", 1),
    ("REPEAT", 2), ("UPPER", 1), ("LOWER", 1), ("LEFT", 2), ("RIGHT", 2), ("REPLACE", 4), ("PROPER", 1), ("CELL", 2),
    ("TRIM", 1), ("CLEAN", 1), ("S", 1), ("N", 1), ("EXACT", 2), ("CALL", 255), ("@", 1), ("RATE", 3), ("TERM", 3),
    ("CTERM", 3), ("SLN", 3), ("SOYD", 4), ("DDB", 4),
];

/// A formula's bytes written out as 1-2-3 shows it, or None if it has a code this doesn't know.
fn decode_formula(code: &[u8], at: (usize, usize)) -> Option<String> {
    let mut stack: Vec<String> = Vec::new();
    let mut i = 0;
    while i < code.len() {
        let op = code[i];
        i += 1;
        match op {
            0x00 => {
                let v = f64::from_le_bytes(code.get(i..i + 8)?.try_into().ok()?);
                i += 8;
                stack.push(plain_text(v));
            }
            0x01 => {
                stack.push(reference(word(code, i)?, word(code, i + 2)?, at));
                i += 4;
            }
            0x02 => {
                let first = reference(word(code, i)?, word(code, i + 2)?, at);
                let last = reference(word(code, i + 4)?, word(code, i + 6)?, at);
                i += 8;
                stack.push(format!("{first}..{last}"));
            }
            0x03 => break,
            0x04 => {
                let inner = stack.pop()?;
                stack.push(format!("({inner})"));
            }
            0x05 => {
                stack.push((word(code, i)? as i16).to_string());
                i += 2;
            }
            0x06 => {
                let end = code[i..].iter().position(|&b| b == 0)? + i;
                stack.push(format!("\"{}\"", text_of(&code[i..end])));
                i = end + 1;
            }
            0x08 | 0x17 | 0x16 => {
                let inner = stack.pop()?;
                stack.push(match op {
                    0x08 => format!("-{inner}"),
                    0x17 => format!("+{inner}"),
                    _ => format!("#NOT#{inner}"),
                });
            }
            0x09..=0x15 | 0x18 => {
                let sign = match op {
                    0x09 => "+",
                    0x0A => "-",
                    0x0B => "*",
                    0x0C => "/",
                    0x0D => "^",
                    0x0E => "=",
                    0x0F => "<>",
                    0x10 => "<=",
                    0x11 => ">=",
                    0x12 => "<",
                    0x13 => ">",
                    0x14 => "#AND#",
                    0x15 => "#OR#",
                    _ => "&",
                };
                let right = stack.pop()?;
                let left = stack.pop()?;
                stack.push(format!("{left}{sign}{right}"));
            }
            _ => {
                let (name, mut arity) = *FUNCTIONS.get(usize::from(op.checked_sub(0x1F)?))?;
                if arity == 255 {
                    arity = *code.get(i)?;
                    i += 1;
                }
                if stack.len() < arity as usize {
                    return None;
                }
                let args = stack.split_off(stack.len() - arity as usize);
                stack.push(if args.is_empty() { format!("@{name}") } else { format!("@{name}({})", args.join(",")) });
            }
        }
    }
    let text = stack.pop().filter(|_| stack.is_empty())?;
    // 1-2-3 starts a formula that begins with a reference or a number with a plus, so it isn't taken for a label.
    Some(if text.starts_with(['@', '(', '-', '+']) { text } else { format!("+{text}") })
}

fn plain_text(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

/// Reads a worksheet into its table, and, if it has formulas, a second table listing them.
pub fn read(bytes: &[u8]) -> Result<Vec<(String, DataTable)>, String> {
    if word(bytes, 0) != Some(0) {
        return Err(crate::i18n::tr("This isn't a Lotus 1-2-3 worksheet: it doesn't start with the right record.").to_string());
    }
    let version = word(bytes, 4).unwrap_or(0);
    if (0x1000..0x8000).contains(&version) {
        return Err(crate::i18n::tr("This is a later 1-2-3 worksheet (release 3 or 4), which isn't read yet: only releases 1 and 2 and Symphony's files are.").to_string());
    }
    let mut cells: BTreeMap<(usize, usize), Entry> = BTreeMap::new();
    let mut widths: BTreeMap<usize, usize> = BTreeMap::new();
    let mut last_formula: Option<(usize, usize)> = None;
    let mut at = 0;
    while at + 4 <= bytes.len() {
        let (code, len) = (word(bytes, at).unwrap_or(0), word(bytes, at + 2).unwrap_or(0) as usize);
        let body = bytes.get(at + 4..(at + 4 + len).min(bytes.len())).unwrap_or(&[]);
        at += 4 + len;
        // 0x01 is the end of the file in 1-2-3's own files; older ones just stop.
        if code == 0x01 && cells.is_empty() && at >= bytes.len() {
            break;
        }
        match code {
            0x08 if body.len() >= 3 => {
                widths.insert(word(body, 0).unwrap_or(0) as usize, body[2] as usize);
            }
            0x0C..=0x10 | 0x33 if body.len() >= 5 => {
                let (format, col, row) = (body[0], word(body, 1).unwrap_or(0) as usize, word(body, 3).unwrap_or(0) as usize);
                if col >= MOST_COLUMNS || row >= MOST_ROWS {
                    continue;
                }
                let shown = shown_by(format);
                let rest = &body[5..];
                let entry = match code {
                    0x0C => Entry { cell: Cell::Null, formula: None },
                    0x0D => Entry { cell: number_cell(f64::from(word(rest, 0).unwrap_or(0) as i16), shown), formula: None },
                    0x0E => Entry { cell: number_cell(f64::from_le_bytes(rest.get(..8).and_then(|b| b.try_into().ok()).unwrap_or([0; 8])), shown), formula: None },
                    0x0F | 0x33 => {
                        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
                        let (prefix, text) = match rest.first() {
                            Some(&p) if matches!(p, b'\'' | b'"' | b'^' | b'\\' | b'|') => (p, &rest[1..end.max(1)]),
                            _ => (b'\'', &rest[..end]),
                        };
                        let shown_text = if prefix == b'\\' {
                            // A repeating label fills the column with its characters.
                            let width = widths.get(&col).copied().unwrap_or(9);
                            text_of(text).chars().cycle().take(if text.is_empty() { 0 } else { width }).collect()
                        } else {
                            text_of(text)
                        };
                        if code == 0x33 {
                            // The text a formula worked out goes into the formula's own cell.
                            let formula = last_formula.filter(|p| *p == (col, row)).and_then(|p| cells.get(&p).and_then(|e| e.formula.clone()));
                            cells.insert((col, row), Entry { cell: Cell::Text(shown_text), formula });
                            continue;
                        }
                        Entry { cell: Cell::Text(shown_text), formula: None }
                    }
                    _ => {
                        let value = f64::from_le_bytes(rest.get(..8).and_then(|b| b.try_into().ok()).unwrap_or([0; 8]));
                        let size = word(rest, 8).unwrap_or(0) as usize;
                        let formula = rest.get(10..10 + size).and_then(|c| decode_formula(c, (col, row))).unwrap_or_else(|| "@?".to_string());
                        last_formula = Some((col, row));
                        Entry { cell: number_cell(value, shown), formula: Some(formula) }
                    }
                };
                cells.insert((col, row), entry);
            }
            _ => {}
        }
    }
    if cells.is_empty() {
        return Err(crate::i18n::tr("This worksheet has no cells in it.").to_string());
    }
    let (columns, rows) = (cells.keys().map(|k| k.0).max().unwrap_or(0) + 1, cells.keys().map(|k| k.1).max().unwrap_or(0) + 1);
    let mut grid = vec![vec![Cell::Null; columns]; rows];
    for (&(c, r), entry) in &cells {
        grid[r][c] = entry.cell.clone();
    }
    let mut sheets = vec![("Sheet1".to_string(), crate::xlsx::table_of(grid))];
    let formulas: Vec<Vec<Cell>> = cells
        .iter()
        .filter_map(|(&(c, r), e)| e.formula.as_ref().map(|f| vec![Cell::Text(address(c, r, false, false)), Cell::Text(f.clone()), e.cell.clone()]))
        .collect();
    if !formulas.is_empty() {
        let names = [crate::i18n::tr("Cell").to_string(), crate::i18n::tr("Formula").to_string(), crate::i18n::tr("Value").to_string()];
        sheets.push((crate::i18n::tr("Formulas").to_string(), DataTable { columns: names.into_iter().map(|name| DataColumn { name, kind: ColumnKind::Unknown }).collect(), rows: formulas, note: None }));
    }
    Ok(sheets)
}

/// A table written as a release 2 worksheet: numbers and words, no formulas. The column names are the first row.
pub fn write_wk1(table: &DataTable, rows: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut record = |code: u16, body: &[u8]| {
        out.extend_from_slice(&code.to_le_bytes());
        out.extend_from_slice(&(body.len() as u16).to_le_bytes());
        out.extend_from_slice(body);
    };
    let width = table.columns.len().clamp(1, MOST_COLUMNS);
    let height = (rows.len() + 1).min(MOST_ROWS);
    record(0x00, &0x0406u16.to_le_bytes());
    let mut dimension = Vec::new();
    for v in [0u16, 0, (width - 1) as u16, (height - 1) as u16] {
        dimension.extend_from_slice(&v.to_le_bytes());
    }
    record(0x06, &dimension);
    let head = |col: usize, row: usize| {
        let mut b = vec![0xFFu8];
        b.extend_from_slice(&(col as u16).to_le_bytes());
        b.extend_from_slice(&(row as u16).to_le_bytes());
        b
    };
    let label = |record: &mut dyn FnMut(u16, &[u8]), col: usize, row: usize, text: &str| {
        let mut b = head(col, row);
        b.push(b'\'');
        let set = crate::charset::known("cp437");
        b.extend(text.chars().take(240).map(|c| set.table(0).and_then(|t| t.byte_of(c)).unwrap_or(b'?')));
        b.push(0);
        record(0x0F, &b);
    };
    for (c, column) in table.columns.iter().take(width).enumerate() {
        label(&mut record, c, 0, &column.name);
    }
    for (r, &index) in rows.iter().take(height - 1).enumerate() {
        let Some(row) = table.rows.get(index as usize) else { continue };
        for (c, cell) in row.iter().take(width).enumerate() {
            let number = match cell {
                Cell::Int(n) => Some(*n as f64),
                Cell::Real(x) => Some(*x),
                Cell::Bool(b) => Some(f64::from(u8::from(*b))),
                Cell::Null => continue,
                _ => None,
            };
            match number {
                Some(v) => {
                    let mut b = head(c, r + 1);
                    b.extend_from_slice(&v.to_le_bytes());
                    record(0x0E, &b);
                }
                None => label(&mut record, c, r + 1, &cell.text()),
            }
        }
    }
    record(0x01, &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(out: &mut Vec<u8>, code: u16, body: &[u8]) {
        out.extend_from_slice(&code.to_le_bytes());
        out.extend_from_slice(&(body.len() as u16).to_le_bytes());
        out.extend_from_slice(body);
    }

    fn at(format: u8, col: u16, row: u16) -> Vec<u8> {
        let mut b = vec![format];
        b.extend_from_slice(&col.to_le_bytes());
        b.extend_from_slice(&row.to_le_bytes());
        b
    }

    fn sheet(version: u16) -> Vec<u8> {
        let mut out = Vec::new();
        rec(&mut out, 0, &version.to_le_bytes());
        out
    }

    fn label(f: &mut Vec<u8>, col: u16, row: u16, text: &[u8]) {
        let mut b = at(0xFF, col, row);
        b.extend_from_slice(text);
        b.push(0);
        rec(f, 0x0F, &b);
    }

    fn number(f: &mut Vec<u8>, format: u8, col: u16, row: u16, v: f64) {
        let mut b = at(format, col, row);
        b.extend_from_slice(&v.to_le_bytes());
        rec(f, 0x0E, &b);
    }

    fn formula(f: &mut Vec<u8>, col: u16, row: u16, value: f64, code: &[u8]) {
        let mut b = at(0xFF, col, row);
        b.extend_from_slice(&value.to_le_bytes());
        b.extend_from_slice(&(code.len() as u16).to_le_bytes());
        b.extend_from_slice(code);
        rec(f, 0x10, &b);
    }

    #[test]
    fn labels_numbers_and_dates_are_read_with_their_formats() {
        let mut f = sheet(0x0404);
        label(&mut f, 0, 0, b"'Item");
        label(&mut f, 1, 0, b"^When");
        rec(&mut f, 0x08, &[2, 0, 4]);
        label(&mut f, 2, 0, b"\\-");
        number(&mut f, 0x02, 0, 1, 0.1234);
        // Day 61 is 1 March 1900, and 0x72 is the format "DD-MMM-YY".
        number(&mut f, 0x72, 1, 1, 61.0);
        let mut whole = at(0xFF, 0, 2);
        whole.extend_from_slice(&(-5i16).to_le_bytes());
        rec(&mut f, 0x0D, &whole);
        number(&mut f, 0x31, 1, 2, 0.255);
        number(&mut f, 0x77, 2, 2, 0.5);
        rec(&mut f, 0x01, &[]);
        let sheets = read(&f).unwrap();
        assert_eq!(sheets.len(), 1);
        let t = &sheets[0].1;
        assert_eq!(t.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Item", "When", "----"]);
        assert_eq!(t.rows[0], [Cell::Real(0.12), Cell::Text("1900-03-01".into()), Cell::Null]);
        assert_eq!(t.rows[1], [Cell::Int(-5), Cell::Text("25.5%".into()), Cell::Text("12:00:00".into())]);
    }

    #[test]
    fn formulas_are_written_out_in_lotus_notation_and_keep_their_values() {
        let mut f = sheet(0x0406);
        label(&mut f, 0, 0, b"'A");
        label(&mut f, 1, 0, b"'B");
        number(&mut f, 0xFF, 0, 1, 1.0);
        number(&mut f, 0xFF, 0, 2, 2.0);
        // @SUM($A$2..$A$3): a range of absolute cells, then SUM with one argument.
        let mut sum = vec![0x02];
        for w in [0u16, 1, 0, 2] {
            sum.extend_from_slice(&w.to_le_bytes());
        }
        sum.extend_from_slice(&[0x50, 1, 0x03]);
        formula(&mut f, 1, 1, 3.0, &sum);
        // +A2*2+$A$3, with A2 given as a distance from B3 (one column left, one row up).
        let mut calc = vec![0x01];
        calc.extend_from_slice(&(0x8000u16 | 0x1FFF).to_le_bytes());
        calc.extend_from_slice(&(0x8000u16 | 0x1FFF).to_le_bytes());
        calc.push(0x05);
        calc.extend_from_slice(&2i16.to_le_bytes());
        calc.push(0x0B);
        calc.push(0x01);
        calc.extend_from_slice(&0u16.to_le_bytes());
        calc.extend_from_slice(&2u16.to_le_bytes());
        calc.extend_from_slice(&[0x09, 0x03]);
        formula(&mut f, 1, 2, 4.0, &calc);
        let sheets = read(&f).unwrap();
        assert_eq!(sheets[0].1.rows[0], [Cell::Int(1), Cell::Int(3)]);
        assert_eq!(sheets[0].1.rows[1], [Cell::Int(2), Cell::Int(4)]);
        let list = &sheets[1].1;
        assert_eq!(sheets[1].0, "Formulas");
        assert_eq!(list.rows[0], [Cell::Text("B2".into()), Cell::Text("@SUM($A$2..$A$3)".into()), Cell::Int(3)]);
        assert_eq!(list.rows[1][1], Cell::Text("+A2*2+$A$3".into()));
    }

    #[test]
    fn what_isnt_a_worksheet_or_is_a_later_one_is_refused() {
        assert!(read(b"hello there").is_err());
        assert!(read(&sheet(0x0404)).is_err(), "no cells");
        let mut later = sheet(0x1000);
        label(&mut later, 0, 0, b"'x");
        assert!(read(&later).unwrap_err().contains("later"));
    }

    #[test]
    fn a_table_written_as_wk1_reads_back_the_same() {
        let table = DataTable {
            columns: vec![DataColumn { name: "Name".into(), kind: ColumnKind::Text }, DataColumn { name: "Score".into(), kind: ColumnKind::Real }],
            rows: vec![vec![Cell::Text("Zoë".into()), Cell::Real(2.5)], vec![Cell::Text("Bo".into()), Cell::Int(7)]],
            note: None,
        };
        let bytes = write_wk1(&table, &[0, 1]);
        let back = &read(&bytes).unwrap()[0].1;
        assert_eq!(back.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Name", "Score"]);
        assert_eq!(back.rows, table.rows);
        // And only the rows asked for go.
        assert_eq!(read(&write_wk1(&table, &[1])).unwrap()[0].1.rows.len(), 1);
    }

    /// A real worksheet (the person's own, from an HP 150 disk), named by LIMONITER_LOTUS_SAMPLE.
    #[test]
    #[ignore = "needs the person's own HP 150 worksheet"]
    fn the_real_hp150_worksheet_reads() {
        let Some(path) = std::env::var_os("LIMONITER_LOTUS_SAMPLE") else { return };
        let Ok(bytes) = std::fs::read(path) else { return };
        let sheets = read(&bytes).unwrap();
        let cells = sheets[0].1.rows.iter().flatten().filter(|c| **c != Cell::Null).count();
        assert!(cells >= 500, "{cells} cells");
    }
}

//! Checking a listing read from paper, machine by machine: printed rows joined into program lines (printers wrap
//! at the machine's width, even in the middle of a word), each line tokenised by the machine's own BASIC, line
//! numbers checked to rise, and two readings of the same box compared. Whatever might be wrong becomes a doubt,
//! with the row and column it's at and why, for a person to check beside the scan.
// The Paper tab, which uses these, comes after; until then only the tests do.
#![cfg_attr(not(test), allow(dead_code))]

use crate::basic::{CbmMachine, ZxDialect};
use crate::paper_read::{DOUBT, Machine, Reading};

/// Something a person should check: in which box (`part`, counted from 0 in the order the boxes were given), on
/// which printed row of it, at which column, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Doubt {
    pub part: usize,
    pub row: usize,
    pub column: usize,
    pub why: String,
}

/// A program line made from printed rows: its text, and the rows it came from (`part`, `row`), in order. The
/// first row's text starts the line; each one after it starts `width` characters further on.
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    pub text: String,
    pub rows: Vec<(usize, usize)>,
}

/// The program as text, a line for each program line, and everything doubtful about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub lines: Vec<Joined>,
    pub doubts: Vec<Doubt>,
}

impl Checked {
    /// The program's text, ready for the machine's BASIC.
    pub fn text(&self) -> String {
        self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }
}

/// The line number a printed row starts with, if it starts a program line. The Spectrum prints line numbers
/// right-aligned in four columns with a space after; Commodore machines print them at the left with a space after.
/// Without the right alignment, a row such as `7,12,3` (a DATA line carried on) would look like line 7.
pub fn line_number(row: &str, machine: Machine) -> Option<u32> {
    let chars: Vec<char> = row.chars().collect();
    let (start, end) = match machine {
        Machine::Spectrum => {
            let start = chars.iter().take(4).position(|c| *c != ' ')?;
            (start, 4)
        }
        Machine::C64 => (0, chars.iter().take_while(|c| c.is_ascii_digit()).count()),
    };
    let digits = chars.get(start..end)?;
    if digits.is_empty() || !digits.iter().all(char::is_ascii_digit) || chars.get(end) != Some(&' ') {
        return None;
    }
    digits.iter().collect::<String>().parse().ok()
}

/// Joins printed rows into program lines: a row that doesn't start with a line number carries on the line before,
/// joined with nothing between, after the row before is filled out to the full width with the spaces printed at
/// its end. Each row comes with where it is (`part`, `row`).
pub fn join(rows: &[(usize, usize, String)], machine: Machine, width: usize) -> Vec<Joined> {
    let mut lines: Vec<Joined> = Vec::new();
    for (part, row, text) in rows {
        // A row inside a string that happens to start like a line number (`  500 points.`) carries the string
        // on: a real line has a keyword after its number.
        let in_string = lines.last().is_some_and(|l| l.text.chars().filter(|&c| c == '"').count() % 2 == 1);
        let keyword_after = || text.trim_start().trim_start_matches(|c: char| c.is_ascii_digit()).trim_start().starts_with(|c: char| c.is_ascii_uppercase());
        let starts = line_number(text, machine).is_some() && (!in_string || keyword_after());
        match lines.last_mut() {
            Some(line) if !starts => {
                let filled = (line.rows.len()) * width;
                let have = line.text.chars().count();
                line.text.extend(std::iter::repeat_n(' ', filled.saturating_sub(have)));
                line.text.push_str(text);
                line.rows.push((*part, *row));
            }
            _ => lines.push(Joined { text: text.clone(), rows: vec![(*part, *row)] }),
        }
    }
    for line in &mut lines {
        let kept = line.text.trim_end().len();
        line.text.truncate(kept);
    }
    lines
}

/// Where a character of a joined line was printed: its row (`part`, `row`) and column.
fn place_of(line: &Joined, index: usize, width: usize) -> (usize, usize, usize) {
    let k = (index / width.max(1)).min(line.rows.len() - 1);
    let (part, row) = line.rows[k];
    (part, row, index - k * width.max(1))
}

/// Checks rows of text (each part's rows in order): joins them, tokenises each line with the machine's BASIC, and
/// checks the line numbers.
pub fn check_text(parts: &[Vec<String>], machine: Machine, width: usize) -> Checked {
    let rows: Vec<(usize, usize, String)> = parts.iter().enumerate().flat_map(|(p, rows)| rows.iter().enumerate().map(move |(r, t)| (p, r, t.clone()))).collect();
    let lines = join(&rows, machine, width);
    let mut doubts = Vec::new();
    let mut previous: Option<u32> = None;
    for (index, line) in lines.iter().enumerate() {
        let (part, row, _) = place_of(line, 0, width);
        let Some(number) = line_number(&line.text, machine) else {
            doubts.push(Doubt { part, row, column: 0, why: crate::i18n::tr("This row doesn't start with a line number, and there's no line before it to carry on.").into() });
            continue;
        };
        let column = line.text.find(|c: char| c != ' ').unwrap_or(0);
        match previous {
            Some(p) if number == p => doubts.push(Doubt { part, row, column, why: crate::i18n::tf!("Line {number} is there twice.") }),
            Some(p) if number < p => doubts.push(Doubt { part, row, column, why: crate::i18n::tf!("Line {number} comes after line {p}: line numbers should go up.") }),
            _ => {}
        }
        previous = Some(previous.map_or(number, |p| p.max(number)));
        // Tokenised as the line it is in the program, so the BASIC's message counts lines as the program does.
        let mut alone: Vec<&str> = vec![""; index];
        alone.push(&line.text);
        let result = match machine {
            Machine::Spectrum => crate::basic::tokenise_spectrum(&alone, ZxDialect::Spectrum).map(|_| ()),
            Machine::C64 => crate::basic::tokenise_commodore(&alone, CbmMachine::C64).map(|_| ()),
        };
        match result {
            Err(message) => doubts.push(Doubt { part, row, column, why: message }),
            // The Spectrum's tokeniser takes almost anything; the machine itself checks more as a line is entered.
            Ok(()) => {
                if let Some(at) = crate::paper_fix::unfollowed(&line.text, machine) {
                    let (part, row, column) = place_of(line, at.min(line.text.chars().count().saturating_sub(1)), width);
                    doubts.push(Doubt { part, row, column, why: crate::i18n::tr("From here this line isn't BASIC the machine would take: check it against the scan.").into() });
                }
            }
        }
    }
    Checked { lines, doubts }
}

/// Checks readings of boxes, in order: as `check_text`, and each character read unsurely is a doubt too.
pub fn check(parts: &[Reading], machine: Machine) -> Checked {
    let width = parts.first().map_or(machine.columns(), |p| p.columns).max(1);
    let texts: Vec<Vec<String>> = parts.iter().map(|p| p.lines.iter().map(|l| l.text.clone()).collect()).collect();
    let mut checked = check_text(&texts, machine, width);
    let mut unsure = Vec::new();
    for (part, reading) in parts.iter().enumerate() {
        for (row, line) in reading.lines.iter().enumerate() {
            for (column, read) in line.chars.iter().enumerate() {
                if read.sure < DOUBT {
                    let why = match (read.was, read.second) {
                        (Some(was), _) => crate::i18n::tf!("Read as '{was}' and put right as '{}' to fit the BASIC, but the reading wasn't sure.", read.ch),
                        (None, Some(second)) if second != read.ch => crate::i18n::tf!("Read as '{}', but it might be '{second}'.", read.ch),
                        _ => crate::i18n::tf!("Read as '{}', but not surely.", read.ch),
                    };
                    unsure.push(Doubt { part, row, column, why });
                }
            }
        }
    }
    checked.doubts.extend(unsure);
    checked.doubts.sort_by_key(|d| (d.part, d.row, d.column));
    checked
}

/// The cheapest way to turn one sequence into another, step by step: `Some((i, j))` pairs an item of each (the
/// same or not), `(Some(i), None)` is an item only the first has, `(None, Some(j))` one only the second has.
fn align<T>(a: &[T], b: &[T], cost: impl Fn(&T, &T) -> f32) -> Vec<(Option<usize>, Option<usize>)> {
    let (n, m) = (a.len(), b.len());
    let gap = 1.0;
    let mut table = vec![0.0f32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in 0..=n {
        for j in 0..=m {
            table[at(i, j)] = match (i, j) {
                (0, 0) => 0.0,
                (0, _) => table[at(0, j - 1)] + gap,
                (_, 0) => table[at(i - 1, 0)] + gap,
                _ => (table[at(i - 1, j - 1)] + cost(&a[i - 1], &b[j - 1])).min(table[at(i - 1, j)] + gap).min(table[at(i, j - 1)] + gap),
            };
        }
    }
    let mut steps = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        // Where a gap could go in more than one place (a 0 added to 10), it goes as late as it can.
        if i > 0 && (table[at(i, j)] - (table[at(i - 1, j)] + gap)).abs() < 1e-4 {
            steps.push((Some(i - 1), None));
            i -= 1;
        } else if j > 0 && (table[at(i, j)] - (table[at(i, j - 1)] + gap)).abs() < 1e-4 {
            steps.push((None, Some(j - 1)));
            j -= 1;
        } else {
            steps.push((Some(i - 1), Some(j - 1)));
            (i, j) = (i - 1, j - 1);
        }
    }
    steps.reverse();
    steps
}

/// How unlike two rows are, from 0 (the same) to 1 (nothing in common), by their characters' alignment.
fn unlike(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() {
        return 0.0;
    }
    let steps = align(&a, &b, |x, y| if x == y { 0.0 } else { 1.0 });
    let different = steps.iter().filter(|s| !matches!(s, (Some(i), Some(j)) if a[*i] == b[*j])).count();
    different as f32 / a.len().max(b.len()) as f32
}

/// Compares two readings of the same box, row by row (rows are paired by their text, so a row one reading missed
/// doesn't throw the rest out), and makes a doubt of each character of `ours` that `theirs` reads otherwise.
pub fn compare(ours: &[String], theirs: &[String], part: usize) -> Vec<Doubt> {
    let mut doubts = Vec::new();
    // Pairing a row with an unlike one costs more than leaving both out.
    let rows = align(ours, theirs, |a, b| 2.0 * unlike(a, b));
    for step in rows {
        match step {
            (Some(row), Some(other)) => {
                // Spaces at a row's end aren't printed, so neither reading's count.
                let (a, b): (Vec<char>, Vec<char>) = (ours[row].trim_end().chars().collect(), theirs[other].trim_end().chars().collect());
                let steps = align(&a, &b, |x, y| if x == y { 0.0 } else { 1.0 });
                let mut column = 0;
                for step in steps {
                    match step {
                        (Some(i), Some(j)) => {
                            if a[i] != b[j] {
                                doubts.push(Doubt { part, row, column: i, why: crate::i18n::tf!("The other reading has '{}' here.", b[j]) });
                            }
                            column = i + 1;
                        }
                        (Some(i), None) => {
                            doubts.push(Doubt { part, row, column: i, why: crate::i18n::tr("The other reading has nothing here.").into() });
                            column = i + 1;
                        }
                        (None, Some(j)) => {
                            doubts.push(Doubt { part, row, column, why: crate::i18n::tf!("The other reading has '{}' before this.", b[j]) });
                        }
                        (None, None) => {}
                    }
                }
            }
            (Some(row), None) => doubts.push(Doubt { part, row, column: 0, why: crate::i18n::tr("The other reading doesn't have this row.").into() }),
            (None, Some(other)) => {
                let row = ours.len().min(other);
                doubts.push(Doubt { part, row, column: 0, why: crate::i18n::tf!("The other reading has a row here that this one doesn't: {}", theirs[other].trim_end()) });
            }
            (None, None) => {}
        }
    }
    doubts.sort_by_key(|d| (d.row, d.column));
    doubts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn spectrum_line_numbers_are_right_aligned_in_four_columns() {
        assert_eq!(line_number(" 310 DATA 7", Machine::Spectrum), Some(310));
        assert_eq!(line_number("8000 IF q<15 THEN GO TO 400", Machine::Spectrum), Some(8000));
        assert_eq!(line_number("  10 REM", Machine::Spectrum), Some(10));
        // Rows carrying a line on: a number not right-aligned, or a comma after it.
        assert_eq!(line_number("7,12,3,\"Sword\"", Machine::Spectrum), None);
        assert_eq!(line_number("5", Machine::Spectrum), None);
        assert_eq!(line_number("5 STEP 2", Machine::Spectrum), None);
        assert_eq!(line_number("ET x=40-q+r", Machine::Spectrum), None);
        assert_eq!(line_number("10 PRINT", Machine::C64), Some(10));
        assert_eq!(line_number("7,12", Machine::C64), None);
        assert_eq!(line_number(" 10 PRINT", Machine::C64), None);
    }

    #[test]
    fn wrapped_rows_join_with_nothing_between_and_keep_their_spaces() {
        let wide = format!(" 610 PRINT \"x{}", " ".repeat(19));
        let printed = rows(&[" 100 LET q=a(b): LET r=1-s(t): L", "ET x=40-q+r", " 600 PRINT \"a", "  b\"", wide.as_str(), "y\""]);
        let tagged: Vec<(usize, usize, String)> = printed.iter().enumerate().map(|(r, t)| (0, r, t.trim_end().to_string())).collect();
        let lines = join(&tagged, Machine::Spectrum, 32);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, " 100 LET q=a(b): LET r=1-s(t): LET x=40-q+r", "a word split by the wrap is whole again");
        assert_eq!(lines[0].rows, vec![(0, 0), (0, 1)]);
        assert_eq!(lines[1].text, format!(" 600 PRINT \"a{}  b\"", " ".repeat(19)), "the spaces at the end of the first row are kept");
        assert_eq!(lines[2].text.chars().count(), 34, "a row ending in spaces keeps them");
        // A row of a string that looks like a line number carries the string on.
        let string = vec![(0, 0, " 120 PRINT \"Your score is    ".to_string()), (0, 1, " 500 points.\"".to_string()), (0, 2, " 130 GO TO 10".to_string())];
        let lines = join(&string, Machine::Spectrum, 32);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].text.ends_with("500 points.\""), "{}", lines[0].text);
        // Across boxes, a line carries on into the next box.
        let across = vec![(0, 0, " 100 PRINT \"abcdefghijklmnopqrstu".to_string()), (1, 0, "vw\"".to_string())];
        let lines = join(&across, Machine::Spectrum, 32);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].rows, vec![(0, 0), (1, 0)]);
        assert_eq!(place_of(&lines[0], 33, 32), (1, 0, 1));
    }

    #[test]
    fn a_line_the_basic_cant_tokenise_is_a_doubt_with_its_message() {
        let checked = check_text(&[rows(&["  10 PRINT \"hello\"", "  20 PRINT {AT 99}"])], Machine::Spectrum, 32);
        assert_eq!(checked.lines.len(), 2);
        assert_eq!(checked.doubts.len(), 1, "{:?}", checked.doubts);
        let doubt = &checked.doubts[0];
        assert_eq!((doubt.part, doubt.row, doubt.column), (0, 1, 2));
        let expected = crate::basic::tokenise_spectrum(&["", "  20 PRINT {AT 99}"], ZxDialect::Spectrum).unwrap_err();
        assert_eq!(doubt.why, expected);
        assert!(doubt.why.contains("BASIC line 20"), "{}", doubt.why);
        assert_eq!(checked.text(), "  10 PRINT \"hello\"\n  20 PRINT {AT 99}");
        // The C64's BASIC too.
        let c64 = check_text(&[rows(&["10 PRINT \"HI\"", "20 GOTO 10"])], Machine::C64, 40);
        assert!(c64.doubts.is_empty(), "{:?}", c64.doubts);
    }

    #[test]
    fn line_numbers_that_go_back_or_repeat_are_doubts() {
        let checked = check_text(&[rows(&["  10 CLS", "  30 CLS"]), rows(&["  20 CLS", "  30 CLS", "  40 CLS"])], Machine::Spectrum, 32);
        let whys: Vec<(usize, usize, &str)> = checked.doubts.iter().map(|d| (d.part, d.row, d.why.as_str())).collect();
        assert_eq!(whys.len(), 2, "{whys:?}");
        assert_eq!((whys[0].0, whys[0].1), (1, 0));
        assert!(whys[0].2.contains("20") && whys[0].2.contains("30"), "{}", whys[0].2);
        assert_eq!((whys[1].0, whys[1].1), (1, 1));
        assert!(whys[1].2.contains("twice"), "{}", whys[1].2);
        // A box starting in the middle of a line, with nothing before it.
        let checked = check_text(&[rows(&["ET a=1", "  10 CLS"])], Machine::Spectrum, 32);
        assert_eq!(checked.doubts.len(), 1);
        assert_eq!((checked.doubts[0].row, checked.doubts[0].column), (0, 0));
    }

    #[test]
    fn two_readings_differ_where_their_characters_do() {
        let ours = rows(&["  10 PRINT \"HELLO\"", "  20 GO TO 10"]);
        let same = compare(&ours, &ours, 3);
        assert!(same.is_empty());
        let theirs = rows(&["  10 PRINT \"HELL0\"", "  20 GO TO 10"]);
        let doubts = compare(&ours, &theirs, 3);
        assert_eq!(doubts.len(), 1);
        assert_eq!((doubts[0].part, doubts[0].row, doubts[0].column), (3, 0, 16));
        assert!(doubts[0].why.contains('0'));
        // A character the other reading left out, and one it added.
        let doubts = compare(&rows(&["  20 GO TO 10"]), &rows(&["  20 GOTO 10"]), 0);
        assert_eq!(doubts.len(), 1, "{doubts:?}");
        assert_eq!(doubts[0].column, 7);
        let doubts = compare(&rows(&["  20 GO TO 10"]), &rows(&["  20 GO TO 100"]), 0);
        assert_eq!(doubts.len(), 1, "{doubts:?}");
        assert_eq!(doubts[0].column, 13);
        // A row the other reading missed doesn't make every row after it a doubt.
        let ours = rows(&["  10 CLS", "  20 PRINT \"A\"", "  30 PRINT \"B\"", "  40 STOP"]);
        let theirs = rows(&["  10 CLS", "  30 PRINT \"B\"", "  40 STOP"]);
        let doubts = compare(&ours, &theirs, 0);
        assert_eq!(doubts.len(), 1, "{doubts:?}");
        assert_eq!(doubts[0].row, 1);
    }
}

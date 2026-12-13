//! Learning a printer's own glyphs from the page itself, without the person. A magazine's printer seldom prints
//! exactly the machine's ROM font: its brackets can be small angles, its `$` a solid block, its `1` a bare stroke.
//! Where the machine's BASIC says what a character must be (a keyword's letters, a line number's digits, the colon
//! between statements, a bracket after a function), the cell shows how this printer prints that character; so do
//! cells the reader read surely and the BASIC left alone. Those cells are averaged into glyphs that stand beside
//! the ROM's, and the box is read again with them.
//!
//! Learning from the reader's own guesses drifts (an `o` takes in the `c`s it was mistaken for), so only cells the
//! BASIC is sure of, or the reader was very sure of, are learnt from, and a glyph learnt only from what the reader
//! was sure of must look most like its own character.

use crate::paper_fix::{self, Corrected, Why};
use crate::paper_read::{self, Font, Grey, Machine, Reading, knob};

/// Reads a box, then learns the printer's glyphs from the cells the machine's BASIC is surest of and reads the box
/// again with them beside the font's own.
pub fn read(image: &Grey, font: &Font, machine: Machine) -> Reading {
    let first = paper_read::read(image, font, None);
    let rounds = knob("learn-rounds", 1.0) as usize;
    let Some(grid) = first.grid.clone() else {
        return first;
    };
    let mut reading = first;
    for _ in 0..rounds {
        let rows: Vec<Vec<paper_fix::Cell>> = reading.lines.iter().map(|l| l.chars.iter().map(|c| paper_fix::Cell { read: c.ch, choices: c.choices.clone(), settled: false }).collect()).collect();
        let corrected = paper_fix::correct(&rows, machine, reading.columns);
        let marked = trusted(&reading, &corrected);
        let cells: Vec<(usize, usize, char)> = marked.iter().map(|&(r, c, ch, _)| (r, c, ch)).collect();
        let mut learnt = paper_read::learn(image, &reading, font, &cells);
        // A glyph learnt only from what the reader was sure of, never from what the BASIC needed, must look most like
        // its own character's: an `o` mistaken for `c` time and again would otherwise teach the reader that `c` looks
        // like an `o`.
        let margin = knob("learn-resemble", 1.0);
        if margin > 0.0 {
            learnt.retain(|l| {
                let forced = marked.iter().filter(|m| m.2 == l.ch && m.3).count();
                if forced >= paper_read::LEARN_AT_LEAST as usize {
                    return true;
                }
                let fits = paper_read::resemblance(font, &l.dots);
                let own = fits.iter().filter(|f| f.0 == l.ch).map(|f| f.1).fold(f32::MAX, f32::min);
                let other = fits.iter().filter(|f| f.0 != l.ch).map(|f| f.1).fold(f32::MAX, f32::min);
                own <= margin * other
            });
        }
        if learnt.is_empty() {
            break;
        }
        reading = paper_read::reread(image, &font.with_learnt(&learnt), &grid);
    }
    reading
}

/// The cells to learn from, as `(row, column, character, the BASIC needed it)`: what the BASIC is sure a character
/// must be, and what the reader read surely that the BASIC agrees with.
pub(crate) fn trusted(reading: &Reading, corrected: &Corrected) -> Vec<(usize, usize, char, bool)> {
    let digit_sure = knob("learn-sure-digit", 0.6);
    let text_sure = knob("learn-sure-text", 0.9);
    // Every cell in reading order, with what it was read as, what it is now and why.
    let mut cells: Vec<(usize, usize, char, char, f32, Why, bool)> = Vec::new();
    for (r, line) in reading.lines.iter().enumerate() {
        let (Some(now), Some(whys)) = (corrected.rows.get(r), corrected.whys.get(r)) else { continue };
        for (c, read) in line.chars.iter().enumerate() {
            let (Some(&ch), Some(&why)) = (now.get(c), whys.get(c)) else { continue };
            let alike = paper_fix::alike(read.ch, ch) || read.choices.iter().take(3).any(|x| x.0 == ch);
            cells.push((r, c, read.ch, ch, read.sure, why, alike));
        }
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k < cells.len() {
        let (r, c, read, ch, sure, why, alike) = cells[k];
        if let Why::Keyword(word) = why {
            // A keyword is trusted whole when no more than a third of it had to be changed.
            let end = (k..cells.len()).find(|&j| cells[j].5 != Why::Keyword(word)).unwrap_or(cells.len());
            let changed = cells[k..end].iter().filter(|x| x.2 != x.3).count();
            if changed * 3 <= end - k {
                out.extend(cells[k..end].iter().filter(|x| x.3 != ' ').map(|x| (x.0, x.1, x.3, true)));
            }
            k = end;
            continue;
        }
        k += 1;
        if ch == ' ' {
            continue;
        }
        let same = read == ch;
        // Whether the BASIC needed this character here, and whether to learn from the cell at all.
        let (needed, ok) = match why {
            Why::Number | Why::Binary => (!same, (same && sure >= digit_sure) || (!same && alike)),
            Why::Colon | Why::Sign | Why::Quote => (true, same || alike),
            // A separator the BASIC would take another in place of (PRINT's `;`, `,` and `'`): only what was read
            // surely, as a printer's `;` read as `,` would teach `,` the shape of `;`.
            Why::Choice => (false, same && sure >= text_sure),
            Why::Digit => (false, same && sure >= digit_sure),
            Why::Name | Why::Kept => (false, same && sure >= text_sure),
            _ => (false, false),
        };
        if ok {
            out.push((r, c, ch, needed));
        }
    }
    out
}


/// Learns the printer's glyphs from several boxes of the same print together (a listing's columns and pages), as
/// `read` does from one, and reads each box again with them: a glyph seen a few times in each box is seen many
/// times in all of them. `items` are each box's picture and reading (read with `read`, on its own grid).
pub fn read_together(items: &mut [(Grey, Reading)], font: &Font, machine: Machine) {
    let mut pooled: Vec<paper_read::Learnt> = Vec::new();
    for (image, reading) in items.iter() {
        if reading.grid.is_none() || reading.lines.is_empty() {
            continue;
        }
        let rows: Vec<Vec<paper_fix::Cell>> = reading.lines.iter().map(|l| l.chars.iter().map(|c| paper_fix::Cell { read: c.ch, choices: c.choices.clone(), settled: false }).collect()).collect();
        let corrected = paper_fix::correct(&rows, machine, reading.columns);
        let cells: Vec<(usize, usize, char)> = trusted(reading, &corrected).iter().map(|&(r, c, ch, _)| (r, c, ch)).collect();
        paper_read::merge_learnt(&mut pooled, paper_read::learn(image, reading, font, &cells));
    }
    if pooled.is_empty() {
        return;
    }
    let together = font.with_learnt(&pooled);
    for (image, reading) in items.iter_mut() {
        if let Some(grid) = reading.grid.clone() {
            *reading = paper_read::reread(image, &together, &grid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paper_read::tests::{Print, codes, print};

    /// A printer whose brackets, `$` and `1` aren't the ROM's (as Sinclair Programs' wasn't): reading the page with
    /// what it learns from itself puts most of them right, with nobody's help.
    #[test]
    fn a_printers_own_glyphs_are_learnt_from_its_own_page() {
        let rom = Font::spectrum();
        let mut printer = rom.clone();
        for glyph in &mut printer.glyphs {
            glyph.bits = match glyph.ch {
                '(' => [0x00, 0x0C, 0x18, 0x30, 0x30, 0x18, 0x0C, 0x00],
                ')' => [0x00, 0x30, 0x18, 0x0C, 0x0C, 0x18, 0x30, 0x00],
                '$' => [0x00, 0x7C, 0x7C, 0x7C, 0x7C, 0x7C, 0x7C, 0x00],
                '1' => [0x00, 0x18, 0x08, 0x08, 0x08, 0x08, 0x08, 0x00],
                _ => glyph.bits,
            };
        }
        let lines: Vec<String> = (0..24)
            .map(|k| {
                let n = 10 * (k + 1);
                match k % 4 {
                    0 => format!("{n:>4} LET a$=STR$ (x+{}): PRINT AT {},{};a$", k + 11, k % 20 + 1, k % 28),
                    1 => format!("{n:>4} IF INKEY$=\"{}\" THEN  LET x=INT (x+1)", (b'a' + k as u8) as char),
                    2 => format!("{n:>4} DATA {},{},{},{}", 100 + k, 11 * k, 121, 1 + k),
                    _ => format!("{n:>4} FOR n=1 TO {}: BEEP .1,(n+1): NEXT n", 10 + k),
                }
            })
            .collect();
        let rows: Vec<String> = lines.iter().flat_map(|l| l.chars().collect::<Vec<_>>().chunks(32).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>()).collect();
        let how = Print { dot: [1.2, 1.4], row_pitch: 9.0, blur: 0.5, noise: 4.0, ..Print::default() };
        let image = print(&rows.iter().map(|r| codes(r, &printer)).collect::<Vec<_>>(), &printer, 32, &how, 11);
        let right = |reading: &Reading| -> (usize, usize) {
            let mut counts = (0, 0);
            for (r, row) in rows.iter().enumerate() {
                let got: Vec<char> = reading.lines.get(r).map_or(Vec::new(), |l| l.chars.iter().map(|c| c.ch).collect());
                for (k, want) in row.chars().enumerate() {
                    counts.1 += 1;
                    counts.0 += usize::from(got.get(k) == Some(&want));
                }
            }
            counts
        };
        let (before, total) = right(&paper_read::read(&image, &rom, None));
        let (after, _) = right(&read(&image, &rom, Machine::Spectrum));
        eprintln!("{before} -> {after} of {total}");
        assert!(after >= before + total / 50, "{before} -> {after} of {total}");
        assert!(after * 100 >= total * 97, "{after} of {total}");
    }
}

//! A file's lines together with the ending each one has, so that staging part of a file (or undoing part of it)
//! leaves every other line's ending exactly as it was: a file of mixed CRLF and LF lines stays mixed, and one
//! without a new line at its end stays without. Nothing here runs git or draws anything.

use crate::codec::{self, Decoded, Eol};

/// One version of a file: its lines, without endings, and the ending after each. The last line has none
/// (`Eol::None`), so a file that ends with a new line has an empty last line, as the editor reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub text: Vec<String>,
    pub endings: Vec<Eol>,
    /// Whether the file began with a UTF-8 byte order mark, which the lines don't hold.
    pub bom: bool,
}

/// Which version a line of a mixed file is taken from, and its number there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Old(usize),
    New(usize),
}

/// The bytes an ending is written as. Only UTF-8 and ASCII files are staged a part at a time, so the older
/// computers' endings never turn up here; they'd be written as a new line.
fn bytes_of(eol: Eol) -> &'static [u8] {
    match eol {
        Eol::CrLf => b"\r\n",
        Eol::Cr => b"\r",
        Eol::None => b"",
        _ => b"\n",
    }
}

impl Lines {
    /// From a file read as the editor reads it.
    pub fn from_decoded(decoded: &Decoded, bom: bool) -> Lines {
        let last = decoded.lines.len().saturating_sub(1);
        let endings = (0..decoded.lines.len()).map(|i| if i == last { Eol::None } else { decoded.exceptions.get(&i).copied().unwrap_or(decoded.base) }).collect();
        Lines { text: decoded.lines.clone(), endings, bom }
    }

    /// From the bytes of a UTF-8 or ASCII file, as git holds it. None given (a file that isn't there) is an empty file.
    pub fn from_bytes(bytes: &[u8]) -> Lines {
        let mut format = codec::TextFormat::default();
        let decoded = codec::decode(bytes, &mut format);
        Lines::from_decoded(&decoded, format.has_bom)
    }

    /// From the lines of an open document and the ending each has.
    pub fn from_document(text: &crate::text_buffer::TextBuffer, bom: bool) -> Lines {
        let all = text.all_lines();
        let last = all.len().saturating_sub(1);
        let endings = (0..all.len()).map(|i| if i == last { Eol::None } else { text.terminator(i) }).collect();
        Lines { text: all.iter().map(|line| line.to_string()).collect(), endings, bom }
    }

    /// The file's bytes. A line with no ending that isn't the last takes the ending of the line before it (or
    /// after it, or a plain new line), so lines never run together.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.bom {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        let last = self.text.len().saturating_sub(1);
        let mut before: Option<Eol> = None;
        for (i, line) in self.text.iter().enumerate() {
            out.extend_from_slice(line.as_bytes());
            if i == last {
                out.extend_from_slice(bytes_of(self.endings.get(i).copied().unwrap_or(Eol::None)));
                break;
            }
            let own = self.endings.get(i).copied().filter(|eol| *eol != Eol::None);
            let ending = own.or(before).or_else(|| self.endings[i + 1..].iter().copied().find(|eol| *eol != Eol::None)).unwrap_or(Eol::Lf);
            out.extend_from_slice(bytes_of(ending));
            before = Some(ending);
        }
        out
    }

    /// The lines chosen, each with the ending it has in the version it comes from.
    pub fn picked(picks: &[Pick], old: &Lines, new: &Lines) -> Lines {
        let mut lines = Lines { bom: old.bom, ..Lines::default() };
        for pick in picks {
            let (from, i) = match pick {
                Pick::Old(i) => (old, *i),
                Pick::New(i) => (new, *i),
            };
            lines.text.push(from.text[i].clone());
            lines.endings.push(from.endings.get(i).copied().unwrap_or(Eol::None));
        }
        if lines.text.is_empty() {
            lines.text.push(String::new());
            lines.endings.push(Eol::None);
        }
        lines
    }

    /// For staging: a file that was staged ending with a new line still ends with one when its last line is one
    /// the file's own lines gave without it (a file as read in has an empty last line when it ends with a new line,
    /// but lines made some other way may not).
    pub fn ending_like(mut self, staged: &Lines) -> Lines {
        let staged_ends = staged.text.len() > 1 && staged.text.last().is_some_and(String::is_empty);
        if staged_ends && self.text.last().is_some_and(|line| !line.is_empty()) && self.endings.last().is_none_or(|eol| *eol == Eol::None) {
            let last = self.text.len() - 1;
            self.endings[last] = staged.endings.get(staged.text.len() - 2).copied().unwrap_or(Eol::Lf);
        }
        self
    }
}

/// The picks for staging one stretch of changes: the staged version, with the stretch as the file has it.
pub fn hunk_picks(staged_len: usize, hunk: &crate::git::Hunk) -> Vec<Pick> {
    let after = hunk.old_start + hunk.old_lines.len();
    (0..hunk.old_start).map(Pick::Old).chain((hunk.new_start..hunk.new_start + hunk.new_lines.len()).map(Pick::New)).chain((after..staged_len).map(Pick::Old)).collect()
}

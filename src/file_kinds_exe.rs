//! File properties for program files (`file_kinds`): Amiga hunk executables, DOS .COM and MZ .EXE programs, and the
//! newer executables a DOS stub leads to (NE, PE, LE and LX). Each is told by its bytes, not its ending (a .COM has
//! no marks, so for it the ending counts), and gives an `image_meta::Report`: the summary rows, sections and tables
//! File properties shows for every kind.
//!
//! Only what's needed is read: a header, a section table, the resources of a Windows program, a hunk file's hunks.
//! A file of 64 MB or more is left alone (the large-file mode).
//!
//! To add a format (Atari ST .PRG, C64 .PRG, Mac, ELF, Mach-O...): write a module `file_kinds_exe_NAME` with
//! `pub(crate) fn read(c: &Ctx) -> Option<Report>` that answers `None` unless the bytes are its own, and add it to
//! `READERS` below. `report_bytes` gives the same report for a file chosen inside a disk image or archive.

use crate::file_kinds_disks::size_text;
use crate::i18n::tr;
use crate::image_meta::{Report, Section, Table};
use crate::media::{FileSource, InfoSection, Source};
use std::path::Path;

/// Files this big or bigger are left alone.
pub(crate) const LARGE: u64 = 4 << 30;

/// What a reader is given: the file as a `Source` (read a part at a time), its name, and its first bytes.
pub(crate) struct Ctx<'a> {
    pub src: &'a dyn Source,
    pub name: &'a str,
    pub head: &'a [u8],
    pub len: u64,
}

impl Ctx<'_> {
    /// Up to `n` bytes from `at`, fewer at the end of the file, none if it can't be read.
    pub fn read(&self, at: u64, n: usize) -> Vec<u8> {
        if at >= self.len {
            return Vec::new();
        }
        let n = n.min((self.len - at) as usize);
        self.src.read_vec(at, n).unwrap_or_default()
    }

    /// Whether the name ends in `.ending` (any case).
    pub fn named(&self, ending: &str) -> bool {
        Path::new(self.name).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ending))
    }
}

type Reader = fn(&Ctx) -> Option<Report>;

/// The formats known, tried in turn; the first to know the bytes gives the report.
const READERS: [Reader; 2] = [crate::file_kinds_exe_amiga::read, crate::file_kinds_exe_dos::read];

/// Wraps bytes held in memory (a file read from an image) as a `Source`.
struct Held<'a>(&'a [u8]);

impl Source for Held<'_> {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let from = offset as usize;
        let part = self.0.get(from..from + buf.len()).ok_or_else(|| tr("Past the end of the file.").to_string())?;
        buf.copy_from_slice(part);
        Ok(())
    }
}

/// The report for a program file on disk, or None if it isn't one of the kinds known.
pub fn report(path: &Path, name: &str) -> Option<Report> {
    let source = FileSource::open(path).ok()?;
    from_source(&source, name)
}

/// The same report from a file's bytes, for one chosen inside a disk image or archive.
pub fn report_bytes(bytes: &[u8], name: &str) -> Option<Report> {
    from_source(&Held(bytes), name)
}

/// What File properties shows of a file chosen in an image: the report as plain sections (tables as rows).
pub fn sections_of(bytes: &[u8], name: &str) -> Vec<InfoSection> {
    let Some(report) = report_bytes(bytes, name) else { return Vec::new() };
    let mut out = vec![InfoSection { title: tr("Program").to_string(), rows: report.summary }];
    for section in report.sections {
        let mut rows = section.rows;
        for table in section.tables {
            for cells in table.rows {
                let mut cells = cells.into_iter();
                let label = cells.next().unwrap_or_default();
                rows.push((label, cells.collect::<Vec<_>>().join("  \u{b7}  ")));
            }
        }
        out.push(InfoSection { title: section.title, rows });
    }
    out
}

fn from_source(source: &dyn Source, name: &str) -> Option<Report> {
    let len = source.len();
    if !(2..LARGE).contains(&len) {
        return None;
    }
    let head = source.read_vec(0, len.min(4096) as usize).ok()?;
    let ctx = Ctx { src: source, name, head: &head, len };
    // A reader that meets a file it didn't expect must never take File properties down.
    READERS.iter().find_map(|read| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(&ctx))).ok().flatten())
}

// Small helpers the readers share. Reading past the end gives zero, so a cut-short file is told by its checks.

pub(crate) fn le16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |v| u16::from_le_bytes([v[0], v[1]]))
}

pub(crate) fn le32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}

pub(crate) fn le64(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |v| u64::from_le_bytes(v.try_into().expect("eight")))
}

pub(crate) fn be16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |v| u16::from_be_bytes([v[0], v[1]]))
}

pub(crate) fn be32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |v| u32::from_be_bytes([v[0], v[1], v[2], v[3]]))
}

/// Where `needle` first is in `hay`.
pub(crate) fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The printable text around `at`: back to where it starts and on to where it ends, at most `max` characters.
pub(crate) fn text_around(b: &[u8], at: usize, max: usize) -> String {
    let printable = |c: u8| (0x20..0x7F).contains(&c);
    let mut start = at.min(b.len());
    while start > 0 && at - start < max && printable(b[start - 1]) {
        start -= 1;
    }
    let end = b.get(start..).map_or(start, |rest| start + rest.iter().take(max).take_while(|c| printable(**c)).count());
    String::from_utf8_lossy(&b[start..end.max(start)]).trim().to_string()
}

/// A text of bytes shown as a short hex run: "E9 40 01".
pub(crate) fn hex_run(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02X}")).collect::<Vec<_>>().join(" ")
}

/// A row, added when there's something to say.
pub(crate) fn row(rows: &mut Vec<(String, String)>, label: &str, value: impl Into<String>) {
    let value = value.into();
    if !value.is_empty() {
        rows.push((label.to_string(), value));
    }
}

pub(crate) fn section(title: &str, rows: Vec<(String, String)>, tables: Vec<Table>) -> Section {
    Section { title: title.to_string(), rows, tables }
}

pub(crate) fn table(title: &str, columns: &[&str], rows: Vec<Vec<String>>) -> Table {
    Table { title: title.to_string(), columns: columns.iter().map(|c| c.to_string()).collect(), rows }
}

pub(crate) fn bytes_text(n: u64) -> String {
    size_text(n)
}

/// A joined list, the first `most` and how many more.
pub(crate) fn listed(names: &[String], most: usize) -> String {
    if names.len() <= most {
        return names.join(", ");
    }
    format!("{}{}", names[..most].join(", "), crate::i18n::tf!(", and {} more", names.len() - most))
}

#[cfg(test)]
#[path = "file_kinds_exe_tests.rs"]
mod tests;

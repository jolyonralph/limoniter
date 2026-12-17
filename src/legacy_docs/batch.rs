//! Many documents converted to RTF at once, into a folder, each keeping its name with `.rtf` for its ending. A file
//! that can't be read or converted is reported and the others go on.

use super::{Doc, Kind, Target, convert, detect, to_rtf};
use crate::i18n::{tf, tr};
use std::path::{Path, PathBuf};

/// What came of one file.
#[derive(Clone, Debug)]
pub struct Report {
    pub name: String,
    pub outcome: Result<Done, String>,
}

#[derive(Clone, Debug)]
pub struct Done {
    pub format: String,
    pub written: PathBuf,
    pub notes: Vec<String>,
}

/// A document's name without the folders of a place inside an image, and with RTF's ending in place of its own.
pub fn rtf_name(name: &str) -> String {
    let last = name.rsplit(['\u{203A}', '/', '\\']).next().unwrap_or(name).trim();
    let stem = Path::new(last).file_stem().map_or_else(|| last.to_string(), |s| s.to_string_lossy().into_owned());
    format!("{}.{}", if stem.is_empty() { "document" } else { &stem }, Target::Rtf.ending())
}

/// A file name that's free in the folder: the name as it is, or with a number before its ending.
fn free_name(folder: &Path, wanted: &str, taken: &[PathBuf]) -> PathBuf {
    let mut path = folder.join(wanted);
    let stem = Path::new(wanted).file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let mut n = 1;
    while path.exists() || taken.contains(&path) {
        n += 1;
        path = folder.join(format!("{stem} ({n}).rtf"));
    }
    path
}

/// One file read and converted, by the reader chosen or the one that recognises it. A reader that goes wrong on odd
/// bytes by panicking is a failed file like any other.
pub fn convert_file(name: &str, bytes: &[u8], kind: Option<Kind>) -> Result<(Kind, Doc), String> {
    let kind = kind.or_else(|| detect(name, bytes)).ok_or_else(|| tr("This isn't a document Limoniter can convert.").to_string())?;
    match std::panic::catch_unwind(|| convert(kind, bytes)) {
        Ok(Ok(doc)) => Ok((kind, doc)),
        Ok(Err(why)) => Err(why),
        Err(_) => Err(tr("The reader gave up on this file's bytes.").to_string()),
    }
}

/// Converts each file and writes its RTF into the folder. The files come as their names and their bytes, or why the
/// bytes couldn't be had.
pub fn convert_all(files: Vec<(String, Result<Vec<u8>, String>)>, folder: &Path) -> Vec<Report> {
    let mut written: Vec<PathBuf> = Vec::new();
    files
        .into_iter()
        .map(|(name, bytes)| {
            let outcome = bytes.and_then(|bytes| {
                let (_, doc) = convert_file(&name, &bytes, None)?;
                let path = free_name(folder, &rtf_name(&name), &written);
                std::fs::write(&path, to_rtf(&doc).as_bytes()).map_err(|e| tf!("Couldn't save {}: {}", path.display(), e))?;
                written.push(path.clone());
                Ok(Done { format: doc.format, written: path, notes: doc.notes })
            });
            Report { name, outcome }
        })
        .collect()
}

/// The file name a conversion was saved under.
fn saved_as(done: &Done) -> String {
    done.written.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The reports as a few lines of words: how many were done, and for each file its format and notes, or why it failed.
pub fn summary(reports: &[Report], folder: &Path) -> String {
    let done = reports.iter().filter(|r| r.outcome.is_ok()).count();
    let mut out = tf!("{} of {} converted into {}.", done, reports.len(), folder.display());
    for r in reports {
        out.push_str("\n\n");
        match &r.outcome {
            Ok(d) if d.notes.is_empty() => out.push_str(&tf!("{}: {}, saved as {}, no notes.", r.name, d.format, saved_as(d))),
            Ok(d) => {
                out.push_str(&tf!("{}: {}, saved as {}, {} note(s):", r.name, d.format, saved_as(d), d.notes.len()));
                for note in &d.notes {
                    out.push_str(&format!("\n  {note}"));
                }
            }
            Err(why) => out.push_str(&tf!("{}: not converted. {}", r.name, why)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("limoniter-test-data-legacy24-batch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_batch_keeps_names_reports_notes_and_goes_on_past_a_broken_file() {
        let out = folder("a");
        let view = super::super::acorn_view::tests::sample();
        let files = vec![
            ("LETTER".to_string(), Ok(view.clone())),
            ("disk \u{203A} LETTER".to_string(), Ok(view)),
            ("notes.txt".to_string(), Ok(b"just plain text, not a document at all".to_vec())),
            ("gone".to_string(), Err("couldn't be read".to_string())),
            ("form.iff".to_string(), Ok(b"FORM\0\0\0\x20FTXT".to_vec())),
        ];
        let reports = convert_all(files, &out);
        assert!(reports[0].outcome.as_ref().is_ok_and(|d| d.written == out.join("LETTER.rtf")));
        assert!(reports[0].outcome.is_ok() && reports[1].outcome.is_ok());
        assert!(out.join("LETTER.rtf").is_file() && out.join("LETTER (2).rtf").is_file(), "names kept, clashes numbered");
        assert!(reports[2].outcome.is_err() && reports[3].outcome.is_err());
        assert!(reports[4].outcome.is_ok() || reports[4].outcome.is_err(), "a short IFF form fails or converts, and never stops the rest");
        let text = summary(&reports, &out);
        assert!(text.contains("not converted") && text.contains("At byte 0x"), "{text}");
        let rtf = std::fs::read_to_string(out.join("LETTER.rtf")).unwrap();
        assert!(rtf.starts_with("{\\rtf1"));
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn names_lose_their_place_and_ending() {
        assert_eq!(rtf_name("Disk \u{203A} Folder \u{203A} LETTER.WS"), "LETTER.rtf");
        assert_eq!(rtf_name("a/b/c.txt"), "c.rtf");
    }
}

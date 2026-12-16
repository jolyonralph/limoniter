//! Pictures dropped on the page or pasted into it. A picture goes beside the file (in its folder, named after the file
//! and a number: `notes-1.png`), never over a file that is already there, and `![](notes-1.png)` is put in at the
//! caret. A picture dropped from the file's own folder, or from one below it, is linked where it is and not copied. A
//! file that hasn't been saved has no folder, so it's asked to be saved first.

use crate::text_buffer::TextBuffer;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A picture to be put in.
#[derive(Clone, Debug)]
pub enum Picture {
    /// A picture file that was dropped.
    File(PathBuf),
    /// A picture that was pasted, as the bytes of a PNG.
    Pasted(Vec<u8>),
}

/// The kinds of picture that are looked at as such when they're dropped.
pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "gif", "svg", "bmp", "webp"].contains(&e.to_lowercase().as_str()))
}

/// Where a file is relative to a folder, written with slashes, if it's in it or below it.
fn below(folder: &Path, file: &Path) -> Option<String> {
    let (folder, file) = (folder.canonicalize().ok()?, file.canonicalize().ok()?);
    let relative = file.strip_prefix(&folder).ok()?;
    let parts: Vec<String> = relative.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// What goes in the brackets after a picture's `!`: a plain name as it is, one with spaces or brackets in `<…>`.
pub fn destination(name: &str) -> String {
    if name.chars().any(|c| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>')) { format!("<{name}>") } else { name.to_string() }
}

/// Saves a picture beside the document, or finds that it's already there. Gives the name to link to (from the
/// document's folder) and whether a file was written.
pub fn place(document: &Path, picture: &Picture) -> Result<(String, bool), String> {
    let folder = document.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if let Picture::File(source) = picture
        && let Some(name) = below(folder, source)
    {
        return Ok((name, false));
    }
    let stem = document.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_else(|| "picture".to_string());
    let extension = match picture {
        Picture::File(source) => source.extension().map_or_else(|| "png".to_string(), |e| e.to_string_lossy().to_lowercase()),
        Picture::Pasted(_) => "png".to_string(),
    };
    let bytes = match picture {
        Picture::File(source) => std::fs::read(source).map_err(|e| crate::i18n::tf!("The picture couldn't be read: {e}"))?,
        Picture::Pasted(bytes) => bytes.clone(),
    };
    for number in 1..10_000 {
        let name = format!("{stem}-{number}.{extension}");
        // Made only if it isn't there, so a file that is can't be written over, even by something else at the same moment.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(&name)) {
            Ok(mut file) => {
                file.write_all(&bytes).map_err(|e| crate::i18n::tf!("The picture couldn't be saved: {e}"))?;
                return Ok((name, true));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(crate::i18n::tf!("The picture couldn't be saved: {e}")),
        }
    }
    Err(crate::i18n::tr("There are too many pictures for this file already.").to_string())
}

/// Puts pictures in the text at the caret, each as a paragraph of its own. Gives what to tell the person if it
/// couldn't be done.
pub fn insert(buffer: &mut TextBuffer, document: Option<&Path>, pictures: &[Picture]) -> Result<(), String> {
    let Some(document) = document else {
        return Err(crate::i18n::tr("Save the file first, so that the picture has a folder to go in.").to_string());
    };
    if buffer.read_only {
        return Ok(());
    }
    let mut marks = Vec::new();
    for picture in pictures {
        let (name, _) = place(document, picture)?;
        marks.push(format!("![]({})", destination(&name)));
    }
    if !marks.is_empty() {
        buffer.type_text(&marks.join("\n\n"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("vismd2-pictures").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_pasted_picture_is_saved_beside_the_file_and_never_over_one() {
        let dir = folder("pasted");
        let document = dir.join("notes.md");
        std::fs::write(&document, "text").unwrap();
        std::fs::write(dir.join("notes-1.png"), b"mine").unwrap();
        let (name, written) = place(&document, &Picture::Pasted(vec![1, 2, 3])).unwrap();
        assert_eq!(name, "notes-2.png");
        assert!(written);
        assert_eq!(std::fs::read(dir.join("notes-1.png")).unwrap(), b"mine", "the picture that was there is as it was");
        assert_eq!(std::fs::read(dir.join("notes-2.png")).unwrap(), vec![1, 2, 3]);
        let (name, _) = place(&document, &Picture::Pasted(vec![9])).unwrap();
        assert_eq!(name, "notes-3.png");
    }

    #[test]
    fn a_dropped_file_is_copied_unless_it_is_already_in_the_folder() {
        let dir = folder("dropped");
        let elsewhere = folder("elsewhere");
        let document = dir.join("notes.md");
        std::fs::write(elsewhere.join("holiday.JPG"), b"jpeg bytes").unwrap();
        let (name, written) = place(&document, &Picture::File(elsewhere.join("holiday.JPG"))).unwrap();
        assert_eq!((name.as_str(), written), ("notes-1.jpg", true));
        assert_eq!(std::fs::read(dir.join("notes-1.jpg")).unwrap(), b"jpeg bytes");
        // One that's beside the file, or below it, is linked as it is.
        std::fs::create_dir_all(dir.join("images")).unwrap();
        std::fs::write(dir.join("images").join("a b.png"), b"x").unwrap();
        std::fs::write(dir.join("here.png"), b"x").unwrap();
        assert_eq!(place(&document, &Picture::File(dir.join("here.png"))).unwrap(), ("here.png".to_string(), false));
        assert_eq!(place(&document, &Picture::File(dir.join("images").join("a b.png"))).unwrap(), ("images/a b.png".to_string(), false));
        assert!(!dir.join("notes-2.png").exists());
        assert_eq!(destination("images/a b.png"), "<images/a b.png>");
        assert_eq!(destination("here.png"), "here.png");
    }

    #[test]
    fn the_markdown_goes_in_at_the_caret_and_an_untitled_file_is_asked_to_be_saved() {
        let dir = folder("insert");
        let document = dir.join("My notes.md");
        let mut buffer = TextBuffer::default();
        buffer.set_content(vec!["before  after".to_string()]);
        buffer.move_caret_to_char(0, 7);
        insert(&mut buffer, Some(&document), &[Picture::Pasted(vec![1])]).unwrap();
        assert_eq!(buffer.line(0).to_string(), "before ![](<My notes-1.png>) after");
        assert!(dir.join("My notes-1.png").exists());
        let mut other = TextBuffer::default();
        other.set_content(vec!["x".to_string()]);
        let why = insert(&mut other, None, &[Picture::Pasted(vec![1])]).unwrap_err();
        assert!(why.contains("Save the file first"));
        assert_eq!(other.line(0).to_string(), "x", "nothing is put in");
        // Two at once are two paragraphs.
        insert(&mut buffer, Some(&document), &[Picture::Pasted(vec![1]), Picture::Pasted(vec![2])]).unwrap();
        assert!(buffer.line(0).to_string().contains("![](<My notes-2.png>)"));
        assert!(buffer.line_count() >= 3);
    }

    #[test]
    fn only_pictures_are_taken_as_pictures() {
        assert!(is_picture(Path::new("a.PNG")));
        assert!(is_picture(Path::new("a/b.webp")));
        assert!(!is_picture(Path::new("a.md")));
        assert!(!is_picture(Path::new("png")));
    }
}

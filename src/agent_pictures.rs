//! Pictures that an agent makes or names (a screenshot it has just taken, a chart it drew): found in what it says, so
//! the panel can show each as a link with a small thumbnail under the message, and open it as a tab of its own.
//! Paths from a WSL session reach here already in Windows' form (`agent_wsl::Paths::incoming` turns them), so there's
//! one kind of path to look for either way.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The picture kinds that are looked for.
pub const EXTENSIONS: [&str; 7] = ["png", "webp", "jpg", "jpeg", "gif", "bmp", "svg"];

/// Whether a path's name ends like a picture's.
pub fn is_picture_name(name: &str) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// What can't be part of a path in running text: a space, a quotation mark, a bracket. (A path with a space in it
/// isn't found; the agent nearly always quotes or escapes it, which an editor link can't follow anyway.)
fn ends_word(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '*' | ',' | ';')
}

/// The names in the text that look like pictures' paths, once each, in the order they come: absolute (`/x/a.png`,
/// `C:\x\a.png`, `\\server\x\a.png`) or relative to the session's folder (`shots/a.png`, `./a.png`).
pub fn names_in(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in text.split(ends_word) {
        // A sentence's own full stop or colon isn't the path's.
        let word = word.trim_end_matches(['.', ':', '!', '?']);
        let word = word.strip_prefix("file://").unwrap_or(word);
        if word.len() > 2 && is_picture_name(word) && !word.starts_with("http://") && !word.starts_with("https://") && !found.iter().any(|f| f == word) {
            found.push(word.to_string());
        }
    }
    found
}

/// The named pictures that exist as files, as full paths (a relative one is looked for in `folder`).
pub fn existing(text: &str, folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for name in names_in(text) {
        let path = PathBuf::from(&name);
        let path = if path.is_absolute() || name.starts_with('\\') { path } else { folder.join(path) };
        if path.is_file() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// Every picture in a transcript item that the window hasn't opened yet. `seen` is what has been, kept by the caller.
pub fn unopened(texts: &[String], folder: &Path, seen: &mut HashSet<PathBuf>) -> Vec<PathBuf> {
    let mut fresh = Vec::new();
    for text in texts {
        for path in existing(text, folder) {
            if seen.insert(path.clone()) {
                fresh.push(path);
            }
        }
    }
    fresh
}

/// A small copy of the picture to show under a message, if it can be read (not an SVG here, nor a GIF: those show
/// the link alone).
pub fn thumbnail(ctx: &eframe::egui::Context, path: &Path) -> Option<eframe::egui::TextureHandle> {
    // Pictures the agent makes are small; a huge file isn't read just to be drawn small.
    if std::fs::metadata(path).ok()?.len() > 30_000_000 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let picture = crate::quantise::read_picture(&name, &bytes).ok()?;
    let (width, height, rgba) = crate::agent_prompt::shrink(picture.width, picture.height, &picture.rgba, 160);
    let colours = eframe::egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
    Some(ctx.load_texture(path.display().to_string(), colours, eframe::egui::TextureOptions::LINEAR))
}

#[cfg(test)]
#[path = "agent_pictures_tests.rs"]
mod tests;

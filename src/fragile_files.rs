//! Files whose bytes are compressed, or held together by lengths and checksums: sound, pictures, camera raw photos,
//! video, archives, documents and fonts. A byte changed by hand in one of them would most likely break it, so they
//! open read-only in hex (Settings, Hex mode), and trying to type offers to allow editing. Their own tools (a sound
//! file's tags, a picture's cover in Paint) still change them, as those rewrite them properly.
//!
//! Left out on purpose: what people do change byte by byte (programs, ROMs, disk and tape images, modules and other
//! retro formats), and formats whose bytes are plain samples or pixels (WAV, AIFF, BMP), where a changed byte is a
//! changed sample, not a broken file.

use std::path::Path;

const SOUND: &[&str] = &["mp3", "mp2", "ogg", "oga", "opus", "flac", "m4a", "m4b", "aac", "wma", "ape", "wv", "mpc", "spx", "ac3", "amr"];
const PICTURE: &[&str] = &["jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "avif", "heic", "heif", "jxl", "jp2"];
const RAW_PHOTO: &[&str] = &["nef", "nrw", "cr2", "cr3", "crw", "arw", "srf", "sr2", "dng", "raf", "orf", "rw2", "pef", "srw", "x3f", "3fr", "erf", "kdc", "mrw"];
const VIDEO: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "m2ts", "3gp", "ogv"];
const ARCHIVE: &[&str] = &["zip", "7z", "rar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "lz", "lzma", "cab", "jar", "apk", "dmg", "msi", "deb", "rpm", "whl", "nupkg", "xpi"];
const DOCUMENT: &[&str] = &["pdf", "docx", "xlsx", "pptx", "odt", "ods", "odp", "odg", "epub", "xps", "oxps"];
const FONT: &[&str] = &["ttf", "otf", "ttc", "woff", "woff2"];

/// What a file's ending says it is, if it's one of these, as words for "because it's ___", in English (shown through
/// `tr`).
pub fn kind(path: &Path) -> Option<&'static str> {
    let ending = path.extension()?.to_str()?.to_ascii_lowercase();
    let kinds: [(&[&str], &'static str); 7] = [
        (SOUND, "a sound file"),
        (PICTURE, "a picture"),
        (RAW_PHOTO, "a camera's raw photo"),
        (VIDEO, "a video"),
        (ARCHIVE, "an archive"),
        (DOCUMENT, "a document"),
        (FONT, "a font"),
    ];
    kinds.iter().find(|(endings, _)| endings.contains(&ending.as_str())).map(|(_, kind)| *kind)
}

#[cfg(test)]
mod tests {
    use super::kind;
    use std::path::Path;

    #[test]
    fn packed_formats_are_known_by_their_endings_in_any_case() {
        assert_eq!(kind(Path::new("song.mp3")), Some("a sound file"));
        assert_eq!(kind(Path::new("C:/Photos/_DSC0010.NEF")), Some("a camera's raw photo"));
        assert_eq!(kind(Path::new("holiday.JPG")), Some("a picture"));
        assert_eq!(kind(Path::new("backup.tar.gz")), Some("an archive"));
        assert_eq!(kind(Path::new("report.pdf")), Some("a document"));
        assert_eq!(kind(Path::new("Inter.woff2")), Some("a font"));
    }

    #[test]
    fn what_people_change_byte_by_byte_isnt_one() {
        for name in ["game.prg", "demo.adf", "rom.bin", "tune.mod", "song.sid", "loop.wav", "screen.bmp", "tool.exe", "notes.txt", "Makefile"] {
            assert_eq!(kind(Path::new(name)), None, "{name}");
        }
    }

    #[test]
    fn no_ending_is_in_two_lists() {
        let all: Vec<&str> = [super::SOUND, super::PICTURE, super::RAW_PHOTO, super::VIDEO, super::ARCHIVE, super::DOCUMENT, super::FONT].concat();
        let mut sorted = all.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len());
    }
}

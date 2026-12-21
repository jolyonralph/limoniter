//! The curated archive: one folder where ROMs, disk images and tape images are kept sorted as
//! `<archive>/<machine>/<type>/<name>`. Greaseweazle's Curate option writes into it, and a file opened from
//! Downloads, the Desktop, a temporary folder, a CD-ROM or a USB key is offered a move or a copy into it.
//! This is the logic, with nothing about windows in it.

use crate::deploy::Drive;
use crate::running::{Format, Machine};
use std::path::{Path, PathBuf};

/// The most of a file read to tell what machine it's for.
const LOOK_AT: u64 = 16 * 1024 * 1024;

/// The folder name for a machine.
pub fn machine_folder(machine: Machine) -> &'static str {
    match machine {
        Machine::AtariSt => "atari-st",
        Machine::Cpc => "amstrad-cpc",
        Machine::SpectrumPlus3 => "spectrum-plus3",
        other => other.id(),
    }
}

/// Whether a kind of file is a ROM, a disk image or a tape image (and not a program's text or a snapshot).
fn is_media(format: Format) -> bool {
    matches!(
        format,
        Format::Tap
            | Format::Tzx
            | Format::Dsk
            | Format::Trd
            | Format::Scl
            | Format::T64
            | Format::D64
            | Format::D71
            | Format::D81
            | Format::Crt
            | Format::Ssd
            | Format::Dsd
            | Format::Rom
            | Format::Cas
            | Format::Adf
            | Format::St
            | Format::Msa
            | Format::A26
            | Format::Img
            | Format::VecCart
            | Format::MdRom
            | Format::SmsRom
            | Format::GgRom
            | Format::SgRom
            | Format::ColRom
            | Format::Gb
            | Format::Gbc
            | Format::Mgt
            | Format::Sad
    )
}

/// Endings of flux and other images that Limoniter doesn't run but that belong in the archive.
fn is_other_image(ending: &str) -> bool {
    matches!(ending, "scp" | "ipf" | "hfe" | "raw" | "a2r" | "adz" | "dms" | "woz" | "nib" | "po" | "2mg" | "imd" | "td0" | "dmk" | "d88" | "fdi" | "ima" | "nes" | "sfc" | "smc" | "gba" | "gbc" | "gb" | "sms" | "gg" | "a78")
}

/// The ending in lowercase, if the name has one.
fn ending_of(path: &Path) -> Option<String> {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase())
}

/// A quick look from the name alone: could this be a ROM or an image? Text files and the like are no.
pub fn might_be_media(path: &Path) -> bool {
    ending_of(path).is_some_and(|e| Format::from_ending(&e).is_some_and(is_media) || is_other_image(&e))
}

/// What a file is, from its name and what's in it: the machine's folder (`unknown` when it can't be told) and the
/// type's, or `None` if it isn't a ROM or an image after all (a `.md` that's Markdown, say).
pub fn kind_of(path: &Path, bytes: &[u8]) -> Option<(String, String)> {
    let ending = ending_of(path)?;
    let format = Format::from_ending(&ending).filter(|f| is_media(*f));
    let machine = format.and_then(|f| crate::running::machine_for(f, bytes));
    // A cartridge ending .md that isn't a Mega Drive's is a Markdown file.
    if format == Some(Format::MdRom) && machine.is_none() {
        return None;
    }
    if format.is_none() && !is_other_image(&ending) {
        return None;
    }
    Some((machine.map_or("unknown", machine_folder).to_string(), type_folder(&ending)))
}

/// The folder for a kind of file: "flux" for raw flux, otherwise the ending as it is.
pub fn type_folder(ending: &str) -> String {
    let ending = ending.to_ascii_lowercase();
    if matches!(ending.as_str(), "scp" | "raw" | "a2r" | "ctr") { "flux".into() } else { ending }
}

/// Where in the archive a file goes: its folder, and the name it's to have there (a number is added if the name's
/// taken, so nothing is written over).
pub fn target(archive: &Path, machine: &str, kind: &str, name: &str) -> PathBuf {
    let folder = archive.join(machine).join(kind);
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, ending),
        _ => (name, ""),
    };
    if ending.is_empty() {
        let plain = folder.join(name);
        if !plain.exists() {
            return plain;
        }
        return (2..).map(|n| folder.join(format!("{name} ({n})"))).find(|p| !p.exists()).unwrap_or(plain);
    }
    crate::greaseweazle_identify::free_path(&folder, stem, ending)
}

/// The places a file is likely to have been opened from without being kept: the Desktop, Downloads, and the
/// folders for temporary files.
pub fn temporary_places() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from) {
        out.push(home.join("Desktop"));
        out.push(home.join("Downloads"));
    }
    out.push(std::env::temp_dir());
    for name in ["TEMP", "TMP", "TMPDIR"] {
        if let Some(folder) = std::env::var_os(name).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()) {
            out.push(folder);
        }
    }
    out
}

/// Whether a path is in one of the places, as it's written or as the system names it.
pub fn in_places(path: &Path, places: &[PathBuf]) -> bool {
    let real = std::fs::canonicalize(path).ok();
    places.iter().any(|place| {
        path.starts_with(place) || real.as_ref().is_some_and(|real| std::fs::canonicalize(place).is_ok_and(|place| real.starts_with(place)))
    })
}

/// Whether a path is on a removable drive (a USB key or card).
pub fn on_removable(path: &Path, drives: &[Drive]) -> bool {
    drives.iter().any(|drive| drive.removable && path.starts_with(&drive.root))
}

/// Whether a file can be created in a folder: tried, since a CD-ROM or a locked card says so only that way.
pub fn folder_writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".limoniter-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// What the offer is, once a file is known to be a ROM or an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// A move is possible: the file and its folder can be written.
    pub can_move: bool,
    /// The folders it goes in.
    pub machine: String,
    pub kind: String,
}

/// The facts about where a file is that the decision is made from.
pub struct Where<'a> {
    pub places: &'a [PathBuf],
    pub drives: &'a [Drive],
    pub file_readonly: bool,
    pub folder_writable: bool,
}

/// Whether to offer a file, and whether it can be moved or only copied. Offered from the temporary places, from
/// removable drives, and from anywhere that can't be written (a CD-ROM); only copied when it or its folder can't be
/// written to.
pub fn decide(path: &Path, at: &Where, archive: &Path) -> Option<Offer> {
    if path.starts_with(archive) {
        return None;
    }
    if !(in_places(path, at.places) || on_removable(path, at.drives) || !at.folder_writable) {
        return None;
    }
    Some(Offer { can_move: !at.file_readonly && at.folder_writable, machine: String::new(), kind: String::new() })
}

/// Reads what's needed of a file to place it, and says where it would go in the archive with whether it can be
/// moved, or `None` if it isn't one to offer.
pub fn plan(path: &Path, archive: &Path, places: &[PathBuf], drives: &[Drive]) -> Option<Offer> {
    if !might_be_media(path) || !path.is_file() {
        return None;
    }
    let folder = path.parent()?;
    let at = Where { places, drives, file_readonly: std::fs::metadata(path).ok()?.permissions().readonly(), folder_writable: folder_writable(folder) };
    let mut offer = decide(path, &at, archive)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(path).ok()?, LOOK_AT), &mut bytes).ok()?;
    (offer.machine, offer.kind) = kind_of(path, &bytes)?;
    Some(offer)
}

/// The files beside an image that belong to it: those named as it is with something added, as `Game.adf.missing`.
fn side_files(path: &Path) -> Vec<PathBuf> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{name}.")))).collect()
}

/// Puts a file, and the side files with it, in the archive, moved or copied. Nothing is written over: a taken name
/// gets a number. Says where the file is now.
pub fn transfer(from: &Path, archive: &Path, offer: &Offer, moving: bool) -> Result<PathBuf, String> {
    let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let to = target(archive, &offer.machine, &offer.kind, &name);
    let folder = to.parent().ok_or_else(|| "No folder to put it in.".to_string())?;
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", folder.display()))?;
    let new_name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let sides = side_files(from);
    one(from, &to, moving)?;
    for side in sides {
        let Some(rest) = side.file_name().and_then(|n| n.to_string_lossy().strip_prefix(&name).map(str::to_string)) else { continue };
        let _ = one(&side, &folder.join(format!("{new_name}{rest}")), moving);
    }
    Ok(to)
}

/// One file, renamed where it can be, and otherwise copied and the original removed (across drives).
fn one(from: &Path, to: &Path, moving: bool) -> Result<(), String> {
    if moving && std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to).map_err(|e| crate::i18n::tf!("{} couldn't be copied: {e}", from.display()))?;
    if moving {
        std::fs::remove_file(from).map_err(|e| crate::i18n::tf!("It was copied to {}, but {} couldn't be removed: {e}", to.display(), from.display()))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "curated_archive_tests.rs"]
mod tests;

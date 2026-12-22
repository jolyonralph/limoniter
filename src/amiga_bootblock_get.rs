//! Getting Safe Hex International's boot block brainfile for Settings, Boot block brainfile: it's downloaded from
//! Aminet (the Virus Help Team's site doesn't keep it), checked by its size and SHA-1, and the one file wanted is
//! taken out of the LHA archive. Nothing in the archive but that file is kept, and nothing is run.

use crate::amiga_bootblock_id::Brain;
use crate::media;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where the archive is: "BBBF109u", the version for people who only want to use the brainfile.
pub const ADDRESS: &str = "https://aminet.net/util/virus/BBBF109u.lha";
/// Its size, and SHA-1, as downloaded on 21 December 2026.
pub const SIZE: usize = 18_857;
pub const SHA1: &str = "3a477b5fc360bbf46599976ad70c8379bb21d1a6";
/// The brainfile's place in the archive, and the name it's kept under.
const MEMBER: (&str, &str) = ("l", "Bootblock.brainfile");

/// Where the brainfile is kept once it's got.
pub fn folder() -> Option<PathBuf> {
    crate::settings::data_folder().map(|d| d.join("boot-block-brainfile"))
}

fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the archive, checks it and keeps its brainfile in `folder`; the path of the brainfile.
pub fn fetch(get: &dyn Fn(&str) -> Result<Vec<u8>, String>, folder: &Path) -> Result<PathBuf, String> {
    fetch_checked(get, folder, ADDRESS, SIZE, SHA1)
}

/// As `fetch`, for an archive of the size and SHA-1 given.
pub fn fetch_checked(get: &dyn Fn(&str) -> Result<Vec<u8>, String>, folder: &Path, address: &str, size: usize, sha1: &str) -> Result<PathBuf, String> {
    let bytes = get(address)?;
    if bytes.len() != size || sha1_hex(&bytes) != sha1 {
        return Err(crate::i18n::tr("What was downloaded isn't the archive expected (its size or checksum is different), so it wasn't kept.").into());
    }
    let brainfile = take_out(bytes)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = folder.join(MEMBER.1);
    std::fs::write(&path, &brainfile).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))?;
    Ok(path)
}

/// The brainfile out of an LHA archive, if it reads as one.
pub fn take_out(archive: Vec<u8>) -> Result<Vec<u8>, String> {
    let volume = media::open(Arc::new(archive), "brainfile.lha")?;
    let top = volume.list(None)?;
    let folder = top.iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(MEMBER.0)).ok_or_else(|| crate::i18n::tr("The archive has no brainfile in it.").to_string())?;
    let inside = volume.list(Some(folder))?;
    let file = inside.iter().find(|e| !e.is_dir && e.name.eq_ignore_ascii_case(MEMBER.1)).ok_or_else(|| crate::i18n::tr("The archive has no brainfile in it.").to_string())?;
    let bytes = volume.read(file)?;
    Brain::parse(&bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amiga_bootblock_id::{Kind, identify_with, set_brainfile};

    fn archive_with(path: &str, data: &[u8]) -> Vec<u8> {
        let mut archive = media::lha::tests::stored(path, data);
        archive.push(0);
        archive
    }

    fn brainfile() -> Vec<u8> {
        let mut out = b"BBBF".to_vec();
        out.extend_from_slice(&[0, 0, 0, 0, 0, 1]);
        out.extend_from_slice(&[3, 4, 5, 6, 0, 0, 0, 7]);
        out.extend_from_slice(b"Got One\0$VER: BBBF 1.0\0");
        out
    }

    #[test]
    fn the_brainfile_is_taken_out_of_a_checked_archive_and_kept() {
        let archive = archive_with("l\\Bootblock.brainfile", &brainfile());
        let sha = sha1_hex(&archive);
        let folder = std::env::temp_dir().join(format!("limoniter-bbbf-get-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let seen = std::cell::RefCell::new(Vec::new());
        let get = |address: &str| {
            seen.borrow_mut().push(address.to_string());
            Ok(archive.clone())
        };
        let path = fetch_checked(&get, &folder, "https://example.invalid/b.lha", archive.len(), &sha).unwrap();
        assert_eq!(seen.borrow().as_slice(), ["https://example.invalid/b.lha"]);
        set_brainfile(Some(&path)).unwrap();
        let brain = crate::amiga_bootblock_id::current_brain().unwrap();
        assert_eq!(brain.len(), 1);
        let mut boot = [0u8; 1024];
        boot[..4].copy_from_slice(b"DOS\0");
        boot[15] = 7;
        assert_eq!(identify_with(&boot, Some(&brain)).kind, Kind::Virus);
        set_brainfile(None).unwrap();
        // A different file, a wrong size, an archive without the brainfile, and a brainfile that isn't one.
        assert!(fetch_checked(&get, &folder, "x", archive.len(), &"0".repeat(40)).is_err());
        assert!(fetch_checked(&get, &folder, "x", archive.len() + 1, &sha).is_err());
        assert!(take_out(archive_with("readme.txt", b"hello")).is_err());
        assert!(take_out(archive_with("l\\Bootblock.brainfile", b"\x00\x01\x02not it")).is_err());
        assert!(take_out(b"not an archive at all, not even close".to_vec()).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_address_is_a_secure_one_for_a_file_of_the_known_size() {
        assert!(ADDRESS.starts_with("https://") && ADDRESS.ends_with(".lha"));
        assert_eq!(SHA1.len(), 40);
    }
}

//! `limoniter-relay update`: the newest release fetched from GitHub, checked, and put in place of this program.
//!
//! It's checked as Limoniter checks its own updates (src/self_update.rs) and as the installer checks it: the
//! release's SHA256SUMS.txt must carry a minisign Ed25519 signature made with Limoniter's own update key (the same
//! public key is built in here, and a test keeps the two the same), and the download's SHA-256 must be the one that
//! list gives. Anything else is thrown away, and nothing is changed.

use crate::archive;
use crate::util;
use std::path::{Path, PathBuf};

/// The public half of the key Limoniter's releases are signed with: the same as `PUBLIC_KEY` in src/self_update.rs.
pub const PUBLIC_KEY: &str = "RWTLBCpiN1tUZmN/cf0yGhIS6tK4U8/sREDB9Yso7RPB2+PKW6LNcleY";
pub const REPOSITORY: &str = "jolyonralph/limoniter";
pub const SUMS: &str = "SHA256SUMS.txt";
const ALGORITHM: &[u8; 2] = b"Ed";

/// The release download for this computer: `limoniter-relay-0.22.0-x86_64-linux.tar.gz`.
pub fn download_name(version: &str, arch: &str) -> String {
    format!("limoniter-relay-{version}-{arch}-linux.tar.gz")
}

fn key_line(text: &str) -> &str {
    text.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("untrusted comment:")).unwrap_or("")
}

/// Checks a minisign signature of `data` against a public key: the signature itself, and its trusted comment,
/// which is signed too so it can't be swapped.
pub fn verify(data: &[u8], signature: &str, public_key: &str) -> Result<(), String> {
    let key = util::base64_decode(key_line(public_key)).map_err(|_| "The update key isn't Base64.".to_string())?;
    if key.len() != 42 || &key[..2] != ALGORITHM {
        return Err("The update key isn't a minisign Ed25519 key.".into());
    }
    let wrong = || "The signature file isn't minisign's.".to_string();
    let lines: Vec<&str> = signature.lines().map(|l| l.trim_end_matches('\r')).collect();
    let [_, sig, trusted, global, ..] = lines.as_slice() else { return Err(wrong()) };
    let trusted = trusted.strip_prefix("trusted comment: ").ok_or_else(wrong)?;
    let sig = util::base64_decode(sig).map_err(|_| wrong())?;
    let global = util::base64_decode(global).map_err(|_| wrong())?;
    if sig.len() != 74 || global.len() != 64 || &sig[..2] != ALGORITHM {
        return Err(wrong());
    }
    if sig[2..10] != key[2..10] {
        return Err("The release is signed with a different key from Limoniter's, so it wasn't installed.".into());
    }
    let ed25519 = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &key[10..]);
    ed25519.verify(data, &sig[10..]).map_err(|_| "The release's signature doesn't match it, so it wasn't installed.".to_string())?;
    let mut signed = sig[10..].to_vec();
    signed.extend_from_slice(trusted.as_bytes());
    ed25519.verify(&signed, &global).map_err(|_| "The signature's trusted comment has been changed, so the release wasn't installed.".to_string())
}

/// The SHA-256 SHA256SUMS.txt gives for a file.
pub fn sum_for(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == file).then(|| hash.trim().to_ascii_lowercase())
    })
}

/// Whether version `a` is newer than `b` (numbers compared part by part).
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.trim_start_matches('v').split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}

/// The release's binary, once its download is checked: the signature on the list, then the download's own SHA-256.
pub fn check_download(tarball: &[u8], name: &str, sums: &[u8], signature: &str, public_key: &str) -> Result<Vec<u8>, String> {
    verify(sums, signature, public_key)?;
    let sums = String::from_utf8_lossy(sums);
    let expected = sum_for(&sums, name).ok_or_else(|| format!("The release's list of downloads doesn't have {name}."))?;
    if util::sha256_hex(tarball) != expected {
        return Err(format!("{name} isn't what the release's signed list says it should be, so it wasn't installed."));
    }
    archive::untar(&archive::gunzip(tarball)?)?
        .into_iter()
        .find(|(file, _, _)| file.rsplit('/').next() == Some("limoniter-relay"))
        .map(|(_, _, data)| data)
        .ok_or_else(|| format!("{name} has no limoniter-relay program in it."))
}

/// Puts a new program in place of the one at `path`, keeping the old one beside it as `.previous`.
pub fn replace_program(path: &Path, program: &[u8]) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("The new version couldn't be put in place: {e}");
    let fresh = path.with_extension("new");
    std::fs::write(&fresh, program).map_err(failed)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o755)).map_err(failed)?;
    }
    let previous = path.with_extension("previous");
    let _ = std::fs::remove_file(&previous);
    std::fs::hard_link(path, &previous).or_else(|_| std::fs::copy(path, &previous).map(|_| ())).map_err(failed)?;
    std::fs::rename(&fresh, path).map_err(failed)?;
    Ok(previous)
}

/// The architecture as the release names it.
pub fn arch() -> &'static str {
    std::env::consts::ARCH
}

fn get(address: &str, most: u64) -> Result<Vec<u8>, String> {
    let response = ureq::get(address).header("User-Agent", concat!("limoniter-relay/", env!("CARGO_PKG_VERSION"))).call().map_err(|e| format!("{address} couldn't be fetched: {e}"))?;
    response.into_body().with_config().limit(most).read_to_vec().map_err(|e| format!("{address} couldn't be read: {e}"))
}

/// The newest release's version, from GitHub.
pub fn latest_version() -> Result<String, String> {
    let body = get(&format!("https://api.github.com/repos/{REPOSITORY}/releases/latest"), 1 << 20)?;
    let json: serde_json::Value = serde_json::from_slice(&body).map_err(|e| format!("GitHub's answer couldn't be read: {e}"))?;
    json["tag_name"].as_str().map(|t| t.trim_start_matches('v').to_string()).ok_or_else(|| "GitHub didn't say which release is the newest.".into())
}

/// Fetches and checks a release's program for this computer.
pub fn fetch_release(version: &str) -> Result<Vec<u8>, String> {
    let base = format!("https://github.com/{REPOSITORY}/releases/download/v{version}");
    let name = download_name(version, arch());
    let sums = get(&format!("{base}/{SUMS}"), 1 << 20)?;
    let signature = get(&format!("{base}/{SUMS}.minisig"), 1 << 16).map_err(|e| format!("The release has no signature, so it can't be checked: {e}"))?;
    let tarball = get(&format!("{base}/{name}"), 256 << 20)?;
    check_download(&tarball, &name, &sums, &String::from_utf8_lossy(&signature), PUBLIC_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Limoniter's own test key and signature (src/self_update.rs): made only for tests, never for real releases.
    const TEST_PUBLIC: &str = "RWQBI0VniavN72GlmTltxWhfE2QdGZRUatZQ0XMx54qNtHyK0Dw8h8x+";
    const TEST_SUMS: &str = "7d6141105e0b7d347b5afa9b063343b81410f4ec567c79563ebdefb443969354  Limoniter-Setup-9.9.9.exe\n4ccf66fa2eddb519bb7d5b52a2ea29ef578bf41c74701197c977c414478013f2  Limoniter-9.9.9-x86_64.AppImage\n";
    const TEST_SIGNATURE: &str = "untrusted comment: signature from Limoniter's update key\nRWQBI0VniavN77PzcClItzHlqN25XbzHTQQt0ja4zHgLZgOuWla8FgKyCs+JFcXLN7fnGdmya075ITrByyzQU6QX0rh/OmxJugk=\ntrusted comment: timestamp:1763700000\tfile:SHA256SUMS.txt\n3laSle5NYKUSkdwFDpZe4FUMhzW1/kMyb6Q9lJ06QOINytc9R1VPl8pF22BhwRCooeE8N/nudrFNAutIOlNnBQ==\n";

    #[test]
    fn the_key_is_limoniters_own() {
        let limoniter = include_str!("../../src/self_update.rs");
        assert!(limoniter.contains(&format!("pub const PUBLIC_KEY: &str = \"{PUBLIC_KEY}\";")), "relay/src/update.rs and src/self_update.rs must have the same PUBLIC_KEY");
        let installer = include_str!("../../web/relay/install.sh");
        assert!(installer.contains(&format!("PUBLIC_KEY='{PUBLIC_KEY}'")), "web/relay/install.sh must have the same PUBLIC_KEY");
    }

    #[test]
    fn the_relays_version_is_limoniters() {
        let limoniter = include_str!("../../Cargo.toml");
        let version = limoniter.lines().find_map(|l| l.strip_prefix("version = \"")).and_then(|v| v.strip_suffix('"'));
        assert_eq!(version, Some(crate::VERSION), "relay/Cargo.toml's version must be Limoniter's: change both");
    }

    #[test]
    fn a_signature_is_checked_and_any_change_refused() {
        verify(TEST_SUMS.as_bytes(), TEST_SIGNATURE, TEST_PUBLIC).unwrap();
        assert!(verify(b"changed", TEST_SIGNATURE, TEST_PUBLIC).unwrap_err().contains("doesn't match"));
        assert!(verify(TEST_SUMS.as_bytes(), &TEST_SIGNATURE.replace("file:SHA256SUMS.txt", "file:other.txt"), TEST_PUBLIC).unwrap_err().contains("trusted comment"));
        assert!(verify(TEST_SUMS.as_bytes(), TEST_SIGNATURE, PUBLIC_KEY).unwrap_err().contains("different key"));
        assert!(verify(TEST_SUMS.as_bytes(), "rubbish", TEST_PUBLIC).is_err());
        assert_eq!(sum_for(TEST_SUMS, "Limoniter-9.9.9-x86_64.AppImage").as_deref(), Some("4ccf66fa2eddb519bb7d5b52a2ea29ef578bf41c74701197c977c414478013f2"));
        assert_eq!(sum_for(TEST_SUMS, "missing"), None);
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("0.22.1", "0.22.0") && newer("0.23.0", "0.22.9") && newer("v1.0.0", "0.99.99") && newer("0.22.10", "0.22.9"));
        assert!(!newer("0.22.0", "0.22.0") && !newer("0.21.9", "0.22.0"));
        assert_eq!(download_name("0.22.0", "aarch64"), "limoniter-relay-0.22.0-aarch64-linux.tar.gz");
    }

    #[test]
    fn a_new_program_replaces_the_old_one_which_is_kept() {
        let dir = std::env::temp_dir().join(format!("limoniter-relay-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("limoniter-relay");
        std::fs::write(&program, b"old").unwrap();
        let previous = replace_program(&program, b"new").unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        assert_eq!(std::fs::read(previous).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(dir);
    }
}

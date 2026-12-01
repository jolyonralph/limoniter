//! Encrypting a file with a password (File, This file, Encrypt with a password).
//!
//! The file on disk is laid out like this, all numbers little-endian:
//!
//! | bytes | what                                                                |
//! |-------|---------------------------------------------------------------------|
//! | 14    | the magic, `LIMONITER-ENC1`                                         |
//! | 1     | the version of this layout, now 1                                   |
//! | 4     | Argon2id memory, in KiB                                             |
//! | 4     | Argon2id passes (iterations)                                        |
//! | 4     | Argon2id lanes (parallelism)                                        |
//! | 16    | the salt, random for every save                                     |
//! | 12    | the AES-GCM nonce, random for every save                            |
//! | rest  | AES-256-GCM of the file's bytes, ending in its 16-byte tag          |
//!
//! The key is 32 bytes from Argon2id (version 1.3) over the password's UTF-8 bytes and the salt. Everything before
//! the ciphertext, the header, is given to AES-GCM as associated data, so changing a byte of it (the memory cost, say)
//! is refused just as changing the contents is. The password is never written anywhere.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use std::path::Path;

pub const MAGIC: &[u8; 14] = b"LIMONITER-ENC1";
const VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
/// The header's length: magic, version, three costs, salt and nonce.
pub const HEADER_LEN: usize = MAGIC.len() + 1 + 12 + SALT_LEN + NONCE_LEN;

/// How hard the key is to make: about 64 MiB and three passes, which takes a fraction of a second on a desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

pub const DEFAULT_COST: Cost = Cost { memory_kib: 64 * 1024, passes: 3, lanes: 1 };

/// What the header may ask for. A file from somewhere else could name a cost that would take all the memory.
const MOST_MEMORY_KIB: u32 = 1024 * 1024;
const MOST_PASSES: u32 = 64;
const MOST_LANES: u32 = 16;

/// Why a file couldn't be opened, in words that are shown.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// AES-GCM can't tell a wrong password from a changed file, so one answer covers both.
    WrongPasswordOrChanged,
    /// Not one of ours, or cut short.
    NotEncrypted,
    /// A version of the layout this Limoniter doesn't know.
    NewerVersion,
    /// Asking for more than a sensible key costs.
    TooCostly,
}

impl Failure {
    pub fn said(&self) -> String {
        match self {
            Failure::WrongPasswordOrChanged => crate::i18n::tr("That isn't the right password, or the file has been changed.").to_string(),
            Failure::NotEncrypted => crate::i18n::tr("This isn't a file Limoniter encrypted, or it has been cut short.").to_string(),
            Failure::NewerVersion => crate::i18n::tr("This file was encrypted by a newer Limoniter, which this one can't open.").to_string(),
            Failure::TooCostly => crate::i18n::tr("This file asks for more memory than it's safe to give to its password.").to_string(),
        }
    }
}

/// Whether the bytes start as a file of ours does.
pub fn is_encrypted(bytes: &[u8]) -> bool {
    bytes.len() >= HEADER_LEN + TAG_LEN && bytes.starts_with(MAGIC)
}

/// Whether the file on disk is one of ours, looking only at its start.
pub fn file_is_encrypted(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; HEADER_LEN + TAG_LEN];
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut got = 0;
    while got < head.len() {
        match file.read(&mut head[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    is_encrypted(&head[..got])
}

fn key_for(password: &str, salt: &[u8], cost: Cost) -> Result<[u8; 32], Failure> {
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(32)).map_err(|_| Failure::TooCostly)?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(password.as_bytes(), salt, &mut key).map_err(|_| Failure::TooCostly)?;
    Ok(key)
}

/// Encrypts with the usual cost.
pub fn encrypt(plain: &[u8], password: &str) -> Result<Vec<u8>, String> {
    encrypt_with(plain, password, DEFAULT_COST)
}

/// Encrypts with a cost chosen; a different salt and nonce every time, so saving the same text twice gives different
/// bytes.
pub fn encrypt_with(plain: &[u8], password: &str, cost: Cost) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut salt).map_err(|e| crate::i18n::tf!("Couldn't get random numbers to encrypt with.\n\n{e}"))?;
    getrandom::fill(&mut nonce).map_err(|e| crate::i18n::tf!("Couldn't get random numbers to encrypt with.\n\n{e}"))?;
    let key = key_for(password, &salt, cost).map_err(|f| f.said())?;
    let mut out = Vec::with_capacity(HEADER_LEN + plain.len() + TAG_LEN);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&cost.memory_kib.to_le_bytes());
    out.extend_from_slice(&cost.passes.to_le_bytes());
    out.extend_from_slice(&cost.lanes.to_le_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: &out }).map_err(|_| crate::i18n::tr("Couldn't encrypt the file.").to_string())?;
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Opens what `encrypt` made.
pub fn decrypt(data: &[u8], password: &str) -> Result<Vec<u8>, Failure> {
    if !is_encrypted(data) {
        return Err(Failure::NotEncrypted);
    }
    if data[MAGIC.len()] != VERSION {
        return Err(Failure::NewerVersion);
    }
    let number = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    let base = MAGIC.len() + 1;
    let cost = Cost { memory_kib: number(base), passes: number(base + 4), lanes: number(base + 8) };
    if cost.memory_kib > MOST_MEMORY_KIB || cost.passes > MOST_PASSES || cost.lanes > MOST_LANES {
        return Err(Failure::TooCostly);
    }
    let salt = &data[base + 12..base + 12 + SALT_LEN];
    let nonce = &data[base + 12 + SALT_LEN..HEADER_LEN];
    let key = key_for(password, salt, cost)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| Failure::WrongPasswordOrChanged)?;
    cipher.decrypt(Nonce::from_slice(nonce), Payload { msg: &data[HEADER_LEN..], aad: &data[..HEADER_LEN] }).map_err(|_| Failure::WrongPasswordOrChanged)
}

/// How good a password looks, for the hint beside the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    Empty,
    Weak,
    Fair,
    Good,
    Strong,
}

impl Strength {
    pub fn of(password: &str) -> Strength {
        let length = password.chars().count();
        if length == 0 {
            return Strength::Empty;
        }
        let kinds = [password.chars().any(char::is_lowercase), password.chars().any(char::is_uppercase), password.chars().any(|c| c.is_ascii_digit()), password.chars().any(|c| !c.is_alphanumeric())].iter().filter(|k| **k).count();
        let distinct = password.chars().collect::<std::collections::HashSet<_>>().len();
        // Length matters most; a long run of one letter is no better than a short one.
        let score = length.min(distinct * 2) + kinds * 2;
        match score {
            0..=9 => Strength::Weak,
            10..=15 => Strength::Fair,
            16..=21 => Strength::Good,
            _ => Strength::Strong,
        }
    }

    pub fn hint(self) -> String {
        match self {
            Strength::Empty => String::new(),
            Strength::Weak => crate::i18n::tr("Strength: weak. Longer is better, with a mix of letters, numbers and marks.").to_string(),
            Strength::Fair => crate::i18n::tr("Strength: fair. A few more characters would help.").to_string(),
            Strength::Good => crate::i18n::tr("Strength: good.").to_string(),
            Strength::Strong => crate::i18n::tr("Strength: strong.").to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cheap enough that the tests are quick; the real cost is checked once on its own.
    const LIGHT: Cost = Cost { memory_kib: 64, passes: 1, lanes: 1 };

    #[test]
    fn round_trip() {
        let plain = "Dear diary,\r\nnothing happened. \u{e9}\u{4e16}".as_bytes();
        let sealed = encrypt_with(plain, "correct horse", LIGHT).unwrap();
        assert!(is_encrypted(&sealed));
        assert_eq!(decrypt(&sealed, "correct horse").unwrap(), plain);
        let empty = encrypt_with(b"", "x", LIGHT).unwrap();
        assert_eq!(decrypt(&empty, "x").unwrap(), b"");
    }

    #[test]
    fn the_plain_text_is_not_in_the_file() {
        let plain = b"a very recognisable sentence about lemons";
        let sealed = encrypt_with(plain, "pw", LIGHT).unwrap();
        assert!(!sealed.windows(plain.len()).any(|w| w == plain));
        assert!(!sealed.windows(6).any(|w| w == b"lemons"));
    }

    #[test]
    fn a_wrong_password_is_refused() {
        let sealed = encrypt_with(b"secret", "right", LIGHT).unwrap();
        assert_eq!(decrypt(&sealed, "wrong"), Err(Failure::WrongPasswordOrChanged));
        assert_eq!(decrypt(&sealed, ""), Err(Failure::WrongPasswordOrChanged));
    }

    #[test]
    fn a_changed_byte_is_refused_wherever_it_is() {
        let sealed = encrypt_with(b"secret contents", "pw", LIGHT).unwrap();
        for at in [HEADER_LEN, HEADER_LEN + 3, sealed.len() - 1, MAGIC.len() + 6, MAGIC.len() + 1 + 12 + 2, HEADER_LEN - 1] {
            let mut bad = sealed.clone();
            bad[at] ^= 1;
            assert!(decrypt(&bad, "pw").is_err(), "byte {at}");
        }
        // Cut short.
        assert!(decrypt(&sealed[..sealed.len() - 1], "pw").is_err());
    }

    #[test]
    fn every_save_differs_but_opens_the_same() {
        let a = encrypt_with(b"same", "pw", LIGHT).unwrap();
        let b = encrypt_with(b"same", "pw", LIGHT).unwrap();
        assert_ne!(a, b);
        assert_eq!(decrypt(&a, "pw").unwrap(), decrypt(&b, "pw").unwrap());
    }

    #[test]
    fn the_header_is_recognised_and_other_files_are_not() {
        let sealed = encrypt_with(b"x", "pw", LIGHT).unwrap();
        assert_eq!(&sealed[..14], b"LIMONITER-ENC1");
        assert_eq!(sealed[14], 1);
        assert_eq!(u32::from_le_bytes(sealed[15..19].try_into().unwrap()), 64);
        assert!(is_encrypted(&sealed));
        assert!(!is_encrypted(b"LIMONITER-ENC1 is what this text file starts with, but nothing else"));
        assert!(!is_encrypted(b"Just some text\n"));
        assert!(!is_encrypted(b""));
        assert_eq!(decrypt(b"Just some text\n", "pw"), Err(Failure::NotEncrypted));
        let mut newer = sealed.clone();
        newer[14] = 2;
        assert_eq!(decrypt(&newer, "pw"), Err(Failure::NewerVersion));
    }

    #[test]
    fn a_file_on_disk_is_recognised_from_its_start() {
        let dir = std::env::temp_dir().join(format!("limoniter-enc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (secret, plain) = (dir.join("a.txt"), dir.join("b.txt"));
        std::fs::write(&secret, encrypt_with(b"x", "pw", LIGHT).unwrap()).unwrap();
        std::fs::write(&plain, b"hello").unwrap();
        assert!(file_is_encrypted(&secret));
        assert!(!file_is_encrypted(&plain));
        assert!(!file_is_encrypted(&dir.join("missing")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_header_asking_for_too_much_is_refused_without_trying() {
        let mut sealed = encrypt_with(b"x", "pw", LIGHT).unwrap();
        sealed[15..19].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decrypt(&sealed, "pw"), Err(Failure::TooCostly));
    }

    #[test]
    fn the_usual_cost_works_and_is_quick_enough() {
        let started = std::time::Instant::now();
        let sealed = encrypt(b"hello", "a long enough password").unwrap();
        assert_eq!(decrypt(&sealed, "a long enough password").unwrap(), b"hello");
        // Two key makings; even a slow, shared machine in a test build stays well under this.
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        assert_eq!(u32::from_le_bytes(sealed[15..19].try_into().unwrap()), 64 * 1024);
        assert_eq!(u32::from_le_bytes(sealed[19..23].try_into().unwrap()), 3);
    }

    #[test]
    fn strength_grows_with_length_and_variety() {
        assert_eq!(Strength::of(""), Strength::Empty);
        assert_eq!(Strength::of("abc"), Strength::Weak);
        assert_eq!(Strength::of("aaaaaaaaaaaaaaaaaaaa"), Strength::Weak);
        assert!(Strength::of("lemonade") < Strength::of("Lemonade-42 and lime"));
        assert_eq!(Strength::of("Correct-Horse-Battery-Staple-7"), Strength::Strong);
    }
}

//! Who I am in a team, and the team's own key. Each member has an Ed25519 key pair (to sign what they send); every
//! member shares the team's content key (AES-256-GCM, to encrypt it). Both live in the system's secret store (Windows
//! Credential Manager, the macOS Keychain, the Secret Service), one entry per team, never in a file. Tests keep them in
//! a folder instead, behind the same small trait.
//!
//! Nothing here prints a key: the types that hold one say only that they hold one when debugged.

use crate::conversions::{base64_decode, base64_encode};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use sha2::{Digest, Sha256};

/// Where secrets are kept, by name.
pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Option<String>;
    fn set(&self, account: &str, value: &str) -> Result<(), String>;
    fn remove(&self, account: &str);
}

const SERVICE: &str = "Limoniter team";

/// The system's own secret store, through `keyring`, as passwords for sites and databases are kept.
pub struct SystemSecrets;

impl SecretStore for SystemSecrets {
    fn get(&self, account: &str) -> Option<String> {
        keyring::Entry::new(SERVICE, account).ok()?.get_password().ok()
    }

    fn set(&self, account: &str, value: &str) -> Result<(), String> {
        keyring::Entry::new(SERVICE, account).and_then(|entry| entry.set_password(value)).map_err(|e| e.to_string())
    }

    fn remove(&self, account: &str) {
        if let Ok(entry) = keyring::Entry::new(SERVICE, account) {
            let _ = entry.delete_credential();
        }
    }
}

/// Secrets as files in a folder, one per name: for tests, which mustn't touch the person's own secret store.
#[cfg(test)]
pub struct FolderSecrets(pub std::path::PathBuf);

#[cfg(test)]
impl SecretStore for FolderSecrets {
    fn get(&self, account: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(account)).ok()
    }

    fn set(&self, account: &str, value: &str) -> Result<(), String> {
        std::fs::create_dir_all(&self.0).map_err(|e| e.to_string())?;
        std::fs::write(self.0.join(account), value).map_err(|e| e.to_string())
    }

    fn remove(&self, account: &str) {
        let _ = std::fs::remove_file(self.0.join(account));
    }
}

/// `n` bytes from the system's randomness.
pub fn random(n: usize) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes).map_err(|e| crate::i18n::tf!("Couldn't get random numbers to make keys with.\n\n{e}"))?;
    Ok(bytes)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A member's id: the start of their public key's SHA-256, in hex. It names their ref in Git, so it's kept short.
pub fn fingerprint(public_key: &[u8]) -> String {
    hex(&Sha256::digest(public_key)[..8])
}

/// Whether some text is shaped like an id `fingerprint` (or a team id) makes, so it can go in a ref's name safely.
pub fn is_id(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `signature` is `public_key`'s Ed25519 signature of `message`.
pub fn verify(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    UnparsedPublicKey::new(&ED25519, public_key).verify(message, signature).is_ok()
}

/// Several strings as one unambiguous run of bytes to sign: a JSON array, so no choice of text can make two
/// different lists sign the same.
pub fn canonical(parts: &[&str]) -> Vec<u8> {
    serde_json::to_vec(parts).unwrap_or_default()
}

/// A member's key pair.
pub struct Identity {
    pair: Ed25519KeyPair,
    pkcs8: Vec<u8>,
}

impl Identity {
    pub fn generate() -> Result<Identity, String> {
        let rng = ring::rand::SystemRandom::new();
        let document = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| crate::i18n::tr("Couldn't make a key pair for the team.").to_string())?;
        Identity::from_pkcs8(document.as_ref())
    }

    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Identity, String> {
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8).map_err(|_| crate::i18n::tr("The team's key pair in the secret store is damaged.").to_string())?;
        Ok(Identity { pair, pkcs8: pkcs8.to_vec() })
    }

    pub fn public_key(&self) -> &[u8] {
        self.pair.public_key().as_ref()
    }

    pub fn id(&self) -> String {
        fingerprint(self.public_key())
    }

    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.pair.sign(message).as_ref().to_vec()
    }
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Identity({})", self.id())
    }
}

/// The team's content key, which every member has and no server ever does.
#[derive(Clone, PartialEq, Eq)]
pub struct ContentKey([u8; 32]);

pub const NONCE_LEN: usize = 12;

impl ContentKey {
    pub fn generate() -> Result<ContentKey, String> {
        ContentKey::from_bytes(&random(32)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<ContentKey, String> {
        let key: [u8; 32] = bytes.try_into().map_err(|_| crate::i18n::tr("The team's key is the wrong length.").to_string())?;
        Ok(ContentKey(key))
    }

    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Encrypts `plain` with a fresh random nonce; `aad` is authenticated but not hidden. Gives (nonce, ciphertext).
    pub fn seal(&self, aad: &[u8], plain: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
        let nonce = random(NONCE_LEN)?;
        let cipher = Aes256Gcm::new_from_slice(&self.0).map_err(|e| e.to_string())?;
        let sealed = cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad }).map_err(|_| crate::i18n::tr("Couldn't encrypt for the team.").to_string())?;
        Ok((nonce, sealed))
    }

    /// The plain bytes, if `sealed` was made with this key, this nonce and this `aad`.
    pub fn open(&self, aad: &[u8], nonce: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        if nonce.len() != NONCE_LEN {
            return None;
        }
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        cipher.decrypt(Nonce::from_slice(nonce), Payload { msg: sealed, aad }).ok()
    }
}

impl std::fmt::Debug for ContentKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ContentKey(hidden)")
    }
}

/// Everything secret about my place in one team: my key pair and the team's key, kept as one entry in the store.
#[derive(Debug)]
pub struct TeamSecrets {
    pub identity: Identity,
    pub key: ContentKey,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    identity: String,
    key: String,
}

impl TeamSecrets {
    /// The store's name for a team's entry.
    fn account(team: &str) -> String {
        format!("team {team}")
    }

    pub fn save(&self, store: &dyn SecretStore, team: &str) -> Result<(), String> {
        let stored = Stored { identity: base64_encode(&self.identity.pkcs8, false), key: base64_encode(self.key.bytes(), false) };
        let text = serde_json::to_string(&stored).map_err(|e| e.to_string())?;
        store.set(&Self::account(team), &text).map_err(|e| crate::i18n::tf!("Couldn't keep the team's keys in the system's secret store.\n\n{e}"))
    }

    pub fn load(store: &dyn SecretStore, team: &str) -> Result<TeamSecrets, String> {
        let missing = || crate::i18n::tr("This computer's keys for the team aren't in the system's secret store any more. Ask for a new invite to join again.").to_string();
        let text = store.get(&Self::account(team)).ok_or_else(missing)?;
        let stored: Stored = serde_json::from_str(&text).map_err(|_| missing())?;
        let identity = Identity::from_pkcs8(&base64_decode(&stored.identity).map_err(|_| missing())?)?;
        let key = ContentKey::from_bytes(&base64_decode(&stored.key).map_err(|_| missing())?)?;
        Ok(TeamSecrets { identity, key })
    }

    pub fn forget(store: &dyn SecretStore, team: &str) {
        store.remove(&Self::account(team));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_check_out_only_for_the_signer_and_the_message() {
        let me = Identity::generate().unwrap();
        let other = Identity::generate().unwrap();
        let signature = me.sign(b"hello");
        assert!(verify(me.public_key(), b"hello", &signature));
        assert!(!verify(me.public_key(), b"hellO", &signature));
        assert!(!verify(other.public_key(), b"hello", &signature));
        assert!(is_id(&me.id()));
        assert_ne!(me.id(), other.id());
    }

    #[test]
    fn sealed_bytes_open_only_with_the_same_key_nonce_and_header() {
        let key = ContentKey::generate().unwrap();
        let (nonce, sealed) = key.seal(b"header", b"secret words").unwrap();
        assert_eq!(key.open(b"header", &nonce, &sealed).as_deref(), Some(&b"secret words"[..]));
        assert!(key.open(b"headeR", &nonce, &sealed).is_none(), "the header is checked");
        assert!(ContentKey::generate().unwrap().open(b"header", &nonce, &sealed).is_none());
        let (again, _) = key.seal(b"header", b"secret words").unwrap();
        assert_ne!(nonce, again, "every seal has its own nonce");
    }

    #[test]
    fn keys_go_into_the_store_and_come_back_and_never_show_in_debug() {
        let folder = std::env::temp_dir().join(format!("limoniter-team-keys-{}", std::process::id()));
        let store = FolderSecrets(folder.clone());
        let secrets = TeamSecrets { identity: Identity::generate().unwrap(), key: ContentKey::generate().unwrap() };
        secrets.save(&store, "0123456789abcdef").unwrap();
        let back = TeamSecrets::load(&store, "0123456789abcdef").unwrap();
        assert_eq!(back.identity.id(), secrets.identity.id());
        assert!(back.key == secrets.key);
        let shown = format!("{back:?}");
        assert!(!shown.contains(&base64_encode(back.key.bytes(), false)) && shown.contains("hidden"));
        TeamSecrets::forget(&store, "0123456789abcdef");
        assert!(TeamSecrets::load(&store, "0123456789abcdef").is_err());
        let _ = std::fs::remove_dir_all(folder);
    }
}

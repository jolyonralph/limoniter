//! Signing in to Spotify: the Authorization Code flow with PKCE (RFC 7636), a loopback redirect to one fixed port, and
//! where the refresh token is kept (the system's secret store, never the settings file). There's no client secret:
//! each person makes their own free app at developer.spotify.com and pastes its Client ID into Limoniter.

use crate::spotify_api::{self, Http, Req, TOKEN_URL, decode, encode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::sync::Mutex;

/// The port the loopback redirect listens on, which the guide has each person register. Spotify doesn't take
/// `localhost`, so it's the address itself.
pub const PORT: u16 = 43197;
pub const REDIRECT: &str = "http://127.0.0.1:43197/callback";

/// What Limoniter asks to do: control and read playback, read playlists and the liked songs.
pub const SCOPES: &str = "user-read-playback-state user-modify-playback-state user-read-currently-playing playlist-read-private playlist-read-collaborative user-library-read";

/// Base64 with the URL-safe alphabet and no padding (what PKCE wants).
pub fn base64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for k in 0..=chunk.len() {
            out.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
        }
    }
    out
}

/// The S256 challenge for a verifier.
pub fn challenge_of(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

/// A fresh random string of URL-safe characters, `bytes` of randomness long.
pub fn random_text(bytes: usize) -> String {
    let mut raw = vec![0u8; bytes];
    if getrandom::fill(&mut raw).is_err() {
        // Without the system's randomness, the clock and the process stand in (the sign-in then still can't be replayed).
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        for (i, b) in raw.iter_mut().enumerate() {
            *b = ((t >> (i % 16 * 8)) as u8) ^ (std::process::id() as u8).wrapping_mul(i as u8 | 1);
        }
    }
    base64url(&raw)
}

/// One sign-in being waited for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub verifier: String,
    pub state: String,
    pub url: String,
}

/// The page to open in the browser.
pub fn authorise_url(client_id: &str, challenge: &str, state: &str) -> String {
    format!(
        "{}?client_id={}&response_type=code&redirect_uri={}&code_challenge_method=S256&code_challenge={}&state={}&scope={}",
        spotify_api::AUTHORISE_URL,
        encode(client_id),
        encode(REDIRECT),
        encode(challenge),
        encode(state),
        encode(SCOPES)
    )
}

/// Makes the verifier (86 characters, from 64 random bytes), the state and the address.
pub fn begin(client_id: &str) -> Pending {
    let verifier = random_text(64);
    let state = random_text(16);
    let url = authorise_url(client_id, &challenge_of(&verifier), &state);
    Pending { verifier, state, url }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallbackError {
    /// Not the callback: some other request to the port (a browser asking for the icon).
    NotCallback,
    /// The state isn't the one sent: not our sign-in.
    WrongState,
    /// Spotify sent back an error (`access_denied`, when the person said no).
    Denied(String),
    NoCode,
}

impl CallbackError {
    pub fn words(&self) -> String {
        match self {
            CallbackError::NotCallback | CallbackError::NoCode => crate::i18n::tr("The sign-in page didn't send back what was expected. Try again.").to_string(),
            CallbackError::WrongState => crate::i18n::tr("The sign-in answer wasn't for this sign-in, so it was ignored. Try again.").to_string(),
            CallbackError::Denied(why) if why == "access_denied" => crate::i18n::tr("Spotify sign-in was declined.").to_string(),
            CallbackError::Denied(why) => crate::i18n::tf!("Spotify refused the sign-in: {why}"),
        }
    }
}

/// The code in the browser's request (`GET /callback?code=..&state=.. HTTP/1.1`), if the state is ours.
pub fn parse_callback(request: &str, state: &str) -> Result<String, CallbackError> {
    let line = request.lines().next().unwrap_or_default();
    let mut parts = line.split_whitespace();
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else { return Err(CallbackError::NotCallback) };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return Err(CallbackError::NotCallback);
    }
    let field = |name: &str| query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| decode(v));
    if field("state").as_deref() != Some(state) {
        return Err(CallbackError::WrongState);
    }
    if let Some(error) = field("error") {
        return Err(CallbackError::Denied(error));
    }
    field("code").filter(|c| !c.is_empty()).ok_or(CallbackError::NoCode)
}

const PAGE: &str = "<!doctype html><meta charset=\"utf-8\"><title>Limoniter</title><body style=\"font-family:sans-serif;margin:3em\"><h2>Limoniter</h2><p>You can close this tab and go back to Limoniter.</p></body>";
const PAGE_BAD: &str = "<!doctype html><meta charset=\"utf-8\"><title>Limoniter</title><body style=\"font-family:sans-serif;margin:3em\"><h2>Limoniter</h2><p>The sign-in didn't work. Go back to Limoniter and try again.</p></body>";

/// Reads the browser's request from a connection, answers it with the small page, and says what it held.
pub fn serve_callback<S: Read + Write>(stream: &mut S, state: &str) -> Result<String, CallbackError> {
    let mut buffer = [0u8; 4096];
    let mut got = 0;
    // Until the first line is whole.
    while got < buffer.len() {
        match stream.read(&mut buffer[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
        if buffer[..got].contains(&b'\n') {
            break;
        }
    }
    let request = String::from_utf8_lossy(&buffer[..got]).into_owned();
    let result = parse_callback(&request, state);
    let (status, page) = if result.is_ok() { ("200 OK", PAGE) } else { ("400 Bad Request", PAGE_BAD) };
    let reply = format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.flush();
    result
}

// ---------- Tokens ----------

/// What the token endpoint gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    /// Seconds the access token lasts.
    pub expires_in: u64,
    /// A new refresh token, if Spotify sent one (otherwise the old one stands).
    pub refresh: Option<String>,
}

fn form(fields: &[(&str, &str)]) -> Vec<u8> {
    fields.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&").into_bytes()
}

fn token_request(fields: &[(&str, &str)]) -> Req {
    Req { method: "POST", url: TOKEN_URL.to_string(), headers: vec![("Content-Type".into(), "application/x-www-form-urlencoded".into())], body: form(fields) }
}

pub fn exchange_request(client_id: &str, code: &str, verifier: &str) -> Req {
    token_request(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", REDIRECT), ("client_id", client_id), ("code_verifier", verifier)])
}

pub fn refresh_request(client_id: &str, refresh: &str) -> Req {
    token_request(&[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", client_id)])
}

/// Sends a token request and reads the answer.
pub fn token_call(http: &dyn Http, req: &Req) -> Result<Tokens, spotify_api::Problem> {
    let resp = http.request(req).map_err(spotify_api::Problem::Offline)?;
    let body: Value = resp.json();
    if resp.status == 200
        && let Some(access) = body["access_token"].as_str()
    {
        return Ok(Tokens { access: access.to_string(), expires_in: body["expires_in"].as_u64().unwrap_or(3600), refresh: body["refresh_token"].as_str().map(str::to_string) });
    }
    let (reason, message) = spotify_api::error_of(&body);
    // A refresh token that's been revoked or has lapsed: the sign-in is over.
    if resp.status == 400 && (reason == "invalid_grant" || reason == "invalid_client") && req.body.starts_with(b"grant_type=refresh_token") {
        return Err(spotify_api::Problem::SignInEnded);
    }
    if resp.status == 429 {
        return Err(spotify_api::problem_from(&resp));
    }
    Err(spotify_api::Problem::Other(resp.status, if message.is_empty() { reason } else { message }))
}

// ---------- Where the refresh token is kept ----------

/// The system's secret store, as far as this goes.
pub trait Secrets: Send + Sync {
    fn get(&self) -> Option<String>;
    fn set(&self, value: &str) -> Result<(), String>;
    fn clear(&self);
}

const SERVICE: &str = "Limoniter Spotify";
const ACCOUNT: &str = "refresh token";

/// The real one, through `keyring` (Windows Credential Manager, the macOS Keychain, the Secret Service).
pub struct SystemSecrets;

impl Secrets for SystemSecrets {
    fn get(&self) -> Option<String> {
        keyring::Entry::new(SERVICE, ACCOUNT).ok()?.get_password().ok()
    }

    fn set(&self, value: &str) -> Result<(), String> {
        keyring::Entry::new(SERVICE, ACCOUNT).and_then(|entry| entry.set_password(value)).map_err(|e| e.to_string())
    }

    fn clear(&self) {
        if let Ok(entry) = keyring::Entry::new(SERVICE, ACCOUNT) {
            let _ = entry.delete_credential();
        }
    }
}

/// One that lives in memory, for tests and for the pictures made with the fake.
#[derive(Default)]
pub struct MemorySecrets(pub Mutex<Option<String>>);

impl Secrets for MemorySecrets {
    fn get(&self) -> Option<String> {
        self.0.lock().ok().and_then(|v| v.clone())
    }

    fn set(&self, value: &str) -> Result<(), String> {
        *self.0.lock().map_err(|e| e.to_string())? = Some(value.to_string());
        Ok(())
    }

    fn clear(&self) {
        if let Ok(mut v) = self.0.lock() {
            *v = None;
        }
    }
}

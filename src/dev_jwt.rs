//! Tools, Developer, JWT decoder: a JSON Web Token's header and payload as formatted JSON, its times in words, and
//! its signature checked when it is an HMAC one (HS256, HS384, HS512) and the secret is given. The RSA, ECDSA and
//! EdDSA ones are said not to be checked: they need the sender's public key in a form this doesn't read.

use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::{Sha256, Sha384, Sha512};

/// What a signature check came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signature {
    Valid,
    Invalid,
    /// An HMAC token with no secret given.
    NeedsSecret,
    /// An algorithm this can't check, named.
    NotChecked(String),
    /// "none": the token isn't signed at all.
    Unsigned,
}

#[derive(Debug)]
pub struct Decoded {
    pub header: Value,
    pub payload: Value,
    pub signature: Signature,
}

/// The token in a text: the first run of three dot-joined Base64URL parts, so a line such as
/// `Authorization: Bearer eyJ...` works.
pub fn find_token(text: &str) -> Option<String> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    text.split(|c: char| !(is_part(c) || c == '.' || c == '=')).find(|word| {
        let parts: Vec<&str> = word.split('.').collect();
        parts.len() == 3 && parts[..2].iter().all(|p| p.len() > 3) && word.starts_with("ey")
    }).map(str::to_string)
}

fn part_json(part: &str, name: &str) -> Result<Value, String> {
    let bytes = crate::conversions::base64_decode(part.trim_end_matches('=')).map_err(|e| crate::i18n::tf!("The {name} isn't Base64URL: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| crate::i18n::tf!("The {name} isn't JSON: {}", crate::tools::json_error_text(&e)))
}

/// Takes a token apart. `secret` is for HS256, HS384 and HS512 only.
pub fn decode(token: &str, secret: &str) -> Result<Decoded, String> {
    let token = find_token(token).or_else(|| Some(token.trim().to_string())).unwrap_or_default();
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(crate::i18n::tf!("A JWT has three parts joined by dots (header, payload, signature); this has {}.", parts.len()));
    }
    let header = part_json(parts[0], crate::i18n::tr("header"))?;
    let payload = part_json(parts[1], crate::i18n::tr("payload"))?;
    let alg = header.get("alg").and_then(Value::as_str).unwrap_or("").to_string();
    let signature = match alg.as_str() {
        "HS256" | "HS384" | "HS512" if secret.is_empty() => Signature::NeedsSecret,
        "HS256" | "HS384" | "HS512" => {
            let given = crate::conversions::base64_decode(parts[2]).map_err(|e| crate::i18n::tf!("The signature isn't Base64URL: {e}"))?;
            let signed = format!("{}.{}", parts[0], parts[1]);
            if hmac_matches(&alg, secret.as_bytes(), signed.as_bytes(), &given) { Signature::Valid } else { Signature::Invalid }
        }
        "none" | "None" | "NONE" => Signature::Unsigned,
        other => Signature::NotChecked(other.to_string()),
    };
    Ok(Decoded { header, payload, signature })
}

fn hmac_matches(alg: &str, key: &[u8], message: &[u8], given: &[u8]) -> bool {
    macro_rules! check {
        ($hash:ty) => {{
            let Ok(mut mac) = Hmac::<$hash>::new_from_slice(key) else { return false };
            mac.update(message);
            mac.verify_slice(given).is_ok()
        }};
    }
    match alg {
        "HS256" => check!(Sha256),
        "HS384" => check!(Sha384),
        _ => check!(Sha512),
    }
}

/// An HS256 token for a payload, for the tests.
#[cfg(test)]
pub fn sign_hs256(header_json: &str, payload_json: &str, secret: &str) -> String {
    let url = |bytes: &[u8]| crate::conversions::base64_encode(bytes, false).trim_end_matches('=').replace('+', "-").replace('/', "_");
    let signed = format!("{}.{}", url(header_json.as_bytes()), url(payload_json.as_bytes()));
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(signed.as_bytes());
    format!("{signed}.{}", url(&mac.finalize().into_bytes()))
}

/// The decoded token as the text shown.
pub fn report(decoded: &Decoded, now: i64) -> String {
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    let mut out = crate::i18n::tf!("Header\n{}\n\nPayload\n{}\n", pretty(&decoded.header), pretty(&decoded.payload));
    let mut times = String::new();
    for (key, label) in [("iat", "Issued"), ("nbf", "Not valid before"), ("exp", "Expires")] {
        let Some(secs) = decoded.payload.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))) else { continue };
        let Some(time) = chrono::DateTime::from_timestamp(secs, 0) else { continue };
        let relation = crate::dev_time::relative(time, chrono::DateTime::from_timestamp(now, 0).unwrap_or_default());
        let status = match (key, secs.cmp(&now)) {
            ("exp", std::cmp::Ordering::Less | std::cmp::Ordering::Equal) => format!("  {}", crate::i18n::tr("(expired)")),
            ("nbf", std::cmp::Ordering::Greater) => format!("  {}", crate::i18n::tr("(not valid yet)")),
            _ => String::new(),
        };
        times += &format!("{}: {} ({relation}){status}\n", crate::i18n::tr(label), time.format("%Y-%m-%d %H:%M:%S UTC"));
    }
    if !times.is_empty() {
        out += &format!("\n{times}");
    }
    out += "\n";
    out += &match &decoded.signature {
        Signature::Valid => crate::i18n::tr("Signature: valid for this secret.").to_string(),
        Signature::Invalid => crate::i18n::tr("Signature: does NOT match this secret.").to_string(),
        Signature::NeedsSecret => crate::i18n::tr("Signature: type the secret to check it.").to_string(),
        Signature::Unsigned => crate::i18n::tr("Signature: none (alg is \"none\"): anyone could have made this token.").to_string(),
        Signature::NotChecked(alg) => crate::i18n::tf!("Signature: not checked. {alg} needs the sender's public key, and only the HMAC ones (HS256, HS384, HS512) are checked here."),
    };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // The example token at jwt.io: its secret is "your-256-bit-secret".
    const IO: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c";

    #[test]
    fn the_known_token_checks() {
        let d = decode(IO, "your-256-bit-secret").unwrap();
        assert_eq!(d.signature, Signature::Valid);
        assert_eq!(d.payload["name"], "John Doe");
        assert_eq!(decode(IO, "wrong").unwrap().signature, Signature::Invalid);
        assert_eq!(decode(IO, "").unwrap().signature, Signature::NeedsSecret);
    }

    #[test]
    fn a_token_is_found_in_a_header_line() {
        assert_eq!(find_token(&format!("Authorization: Bearer {IO}\n")).as_deref(), Some(IO));
        assert_eq!(find_token("not a token"), None);
    }

    #[test]
    fn times_are_in_words() {
        let token = sign_hs256(r#"{"alg":"HS256"}"#, r#"{"iat":1000,"exp":4600,"nbf":1000}"#, "k");
        let d = decode(&token, "k").unwrap();
        let text = report(&d, 2800);
        assert!(text.contains("Expires: 1970-01-01 01:16:40 UTC (in 30 minutes)"), "{text}");
        assert!(text.contains("Issued: 1970-01-01 00:16:40 UTC (30 minutes ago)"), "{text}");
        assert!(report(&d, 9000).contains("(expired)"));
        assert!(text.contains("valid for this secret"));
    }

    #[test]
    fn other_algorithms_and_bad_tokens_are_said() {
        let header = crate::conversions::base64_encode(br#"{"alg":"RS256"}"#, false).trim_end_matches('=').to_string();
        let payload = crate::conversions::base64_encode(b"{}", false).trim_end_matches('=').to_string();
        let d = decode(&format!("{header}.{payload}.abc"), "x").unwrap();
        assert_eq!(d.signature, Signature::NotChecked("RS256".into()));
        assert!(report(&d, 0).contains("not checked"));
        assert!(decode("a.b", "").unwrap_err().contains("three parts"));
        assert!(decode("eyJ!.eyJ!.x", "").is_err());
    }
}

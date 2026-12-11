//! Tools, Developer, JWT decoder: a JSON Web Token's header and payload as formatted JSON, its times in words, and
//! its signature checked: the HMAC ones (HS256, HS384, HS512) with a secret, and the RSA, RSA-PSS, ECDSA and EdDSA
//! ones (RS256/384/512, PS256/384/512, ES256, ES384, ES512, EdDSA) with the sender's public key, given as a PEM public key,
//! an X.509 certificate, a JWK or a JWKS. The maths is `ring`'s (and `p521`'s for ES512, which ring lacks); this file reads only the few DER shapes that hold a
//! public key.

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
    /// An RSA, ECDSA or EdDSA token with no key given.
    NeedsKey,
    /// The key given can't be used for this token, said in words.
    KeyProblem(String),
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
        "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" | "ES256" | "ES384" | "ES512" | "EdDSA" if secret.trim().is_empty() => Signature::NeedsKey,
        "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" | "ES256" | "ES384" | "ES512" | "EdDSA" => {
            let given = crate::conversions::base64_decode(parts[2]).map_err(|e| crate::i18n::tf!("The signature isn't Base64URL: {e}"))?;
            let signed = format!("{}.{}", parts[0], parts[1]);
            let kid = header.get("kid").and_then(Value::as_str);
            check_public_key(&alg, secret, kid, signed.as_bytes(), &given)
        }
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

// ---- Public keys ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curve {
    P256,
    P384,
    P521,
}

/// A public key, in the shape `ring` wants it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PublicKey {
    /// An RSAPublicKey in DER (PKCS#1).
    Rsa(Vec<u8>),
    /// An uncompressed point: 0x04, then x, then y.
    Ec(Curve, Vec<u8>),
    Ed25519(Vec<u8>),
}

impl PublicKey {
    fn kind(&self) -> &'static str {
        match self {
            PublicKey::Rsa(_) => "RSA",
            PublicKey::Ec(Curve::P256, _) => "ECDSA P-256",
            PublicKey::Ec(Curve::P384, _) => "ECDSA P-384",
            PublicKey::Ec(Curve::P521, _) => "ECDSA P-521",
            PublicKey::Ed25519(_) => "Ed25519",
        }
    }
}

/// One DER element: its tag, its contents and what follows it.
fn der_element(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = data.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (len, rest) = if first < 0x80 {
        (first as usize, rest)
    } else {
        let count = (first & 0x7f) as usize;
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        (rest[..count].iter().fold(0usize, |n, &b| n << 8 | b as usize), &rest[count..])
    };
    if rest.len() < len {
        return None;
    }
    Some((tag, &rest[..len], &rest[len..]))
}

fn der_expect(data: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (found, inside, rest) = der_element(data)?;
    (found == tag).then_some((inside, rest))
}

const OID_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
const OID_RSA_PSS: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0A];
const OID_EC: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
const OID_P256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
const OID_P384: &[u8] = &[0x2B, 0x81, 0x04, 0x00, 0x22];
const OID_P521: &[u8] = &[0x2B, 0x81, 0x04, 0x00, 0x23];
const OID_ED25519: &[u8] = &[0x2B, 0x65, 0x70];

fn bad_key() -> String {
    crate::i18n::tr("The key isn't a well-formed public key.").into()
}

/// A SubjectPublicKeyInfo (the body of a `PUBLIC KEY` PEM).
fn public_key_from_spki(spki: &[u8]) -> Result<PublicKey, String> {
    let (inside, _) = der_expect(spki, 0x30).ok_or_else(bad_key)?;
    let (algorithm, rest) = der_expect(inside, 0x30).ok_or_else(bad_key)?;
    let (bits, _) = der_expect(rest, 0x03).ok_or_else(bad_key)?;
    let key = bits.split_first().filter(|(unused, _)| **unused == 0).map(|(_, k)| k.to_vec()).ok_or_else(bad_key)?;
    let (oid, params) = der_expect(algorithm, 0x06).ok_or_else(bad_key)?;
    if oid == OID_RSA || oid == OID_RSA_PSS {
        rsa_modulus_bits(&key)?;
        Ok(PublicKey::Rsa(key))
    } else if oid == OID_EC {
        let (curve, _) = der_expect(params, 0x06).ok_or_else(bad_key)?;
        let curve = match curve {
            c if c == OID_P256 => Curve::P256,
            c if c == OID_P384 => Curve::P384,
            c if c == OID_P521 => Curve::P521,
            _ => return Err(crate::i18n::tr("That elliptic curve isn't one this reads (P-256, P-384 and P-521 are).").into()),
        };
        ec_key(curve, key)
    } else if oid == OID_ED25519 {
        if key.len() != 32 {
            return Err(bad_key());
        }
        Ok(PublicKey::Ed25519(key))
    } else {
        Err(crate::i18n::tr("That key is of a kind JWTs don't use (it isn't RSA, ECDSA or Ed25519).").into())
    }
}

fn ec_key(curve: Curve, point: Vec<u8>) -> Result<PublicKey, String> {
    let want = match curve {
        Curve::P256 => 65,
        Curve::P384 => 97,
        Curve::P521 => 133,
    };
    if point.len() != want || point[0] != 4 {
        return Err(bad_key());
    }
    Ok(PublicKey::Ec(curve, point))
}

/// How many bits the modulus of an RSAPublicKey has, which also proves the key is well formed.
fn rsa_modulus_bits(pkcs1: &[u8]) -> Result<usize, String> {
    let (inside, _) = der_expect(pkcs1, 0x30).ok_or_else(bad_key)?;
    let (modulus, rest) = der_expect(inside, 0x02).ok_or_else(bad_key)?;
    der_expect(rest, 0x02).ok_or_else(bad_key)?;
    let digits = modulus.iter().skip_while(|b| **b == 0).collect::<Vec<_>>();
    let Some(first) = digits.first() else { return Err(bad_key()) };
    Ok((digits.len() - 1) * 8 + (8 - first.leading_zeros() as usize))
}

/// The public key inside an X.509 certificate.
fn public_key_from_certificate(cert: &[u8]) -> Result<PublicKey, String> {
    let (inside, _) = der_expect(cert, 0x30).ok_or_else(bad_key)?;
    let (tbs, _) = der_expect(inside, 0x30).ok_or_else(bad_key)?;
    let mut rest = tbs;
    // The optional [0] version, then serial, signature, issuer, validity and subject come before the key.
    if rest.first() == Some(&0xA0) {
        rest = der_element(rest).ok_or_else(bad_key)?.2;
    }
    for _ in 0..5 {
        rest = der_element(rest).ok_or_else(bad_key)?.2;
    }
    let (tag, _, after) = der_element(rest).ok_or_else(bad_key)?;
    if tag != 0x30 {
        return Err(bad_key());
    }
    let whole = &rest[..rest.len() - after.len()];
    public_key_from_spki(whole)
}

/// The blocks of a PEM text: label and bytes of each.
fn pem_blocks(text: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("-----BEGIN ") {
        let after = &rest[start + 11..];
        let label_end = after.find("-----").ok_or_else(bad_key)?;
        let label = after[..label_end].to_string();
        let body = &after[label_end + 5..];
        let end = body.find(&format!("-----END {label}-----")).ok_or_else(|| crate::i18n::tr("The PEM has no -----END line.").to_string())?;
        let bytes = crate::conversions::base64_decode(&body[..end]).map_err(|e| crate::i18n::tf!("The PEM isn't Base64: {e}"))?;
        blocks.push((label, bytes));
        rest = &body[end..];
    }
    Ok(blocks)
}

fn keys_from_pem(text: &str) -> Result<Vec<PublicKey>, String> {
    let blocks = pem_blocks(text)?;
    let mut keys = Vec::new();
    let mut private = false;
    for (label, bytes) in &blocks {
        match label.as_str() {
            "PUBLIC KEY" => keys.push(public_key_from_spki(bytes)?),
            "RSA PUBLIC KEY" => {
                rsa_modulus_bits(bytes)?;
                keys.push(PublicKey::Rsa(bytes.clone()));
            }
            "CERTIFICATE" | "TRUSTED CERTIFICATE" | "X509 CERTIFICATE" => keys.push(public_key_from_certificate(bytes)?),
            l if l.contains("PRIVATE KEY") => private = true,
            _ => {}
        }
    }
    if keys.is_empty() {
        return Err(if private {
            crate::i18n::tr("That's a private key. Paste the public key (or the certificate) instead: a token is checked with the public half.").into()
        } else {
            crate::i18n::tr("There's no public key or certificate in that PEM text.").into()
        });
    }
    Ok(keys)
}

fn jwk_field(jwk: &Value, name: &str) -> Result<Vec<u8>, String> {
    let text = jwk.get(name).and_then(Value::as_str).ok_or_else(|| crate::i18n::tf!("The JWK has no \"{name}\"."))?;
    crate::conversions::base64_decode(text.trim_end_matches('=')).map_err(|e| crate::i18n::tf!("The JWK's \"{name}\" isn't Base64URL: {e}"))
}

/// A length, then the bytes, as DER wants them.
fn der_wrap(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    match body.len() {
        n if n < 0x80 => out.push(n as u8),
        n if n < 0x100 => out.extend([0x81, n as u8]),
        n => out.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend(body);
    out
}

fn der_integer(bytes: &[u8]) -> Vec<u8> {
    let trimmed: Vec<u8> = bytes.iter().copied().skip_while(|b| *b == 0).collect();
    let mut body = Vec::new();
    // A leading zero keeps a number whose top bit is set from reading as negative.
    if trimmed.first().is_none_or(|b| b & 0x80 != 0) {
        body.push(0);
    }
    body.extend(trimmed);
    der_wrap(0x02, &body)
}

fn key_from_jwk(jwk: &Value) -> Result<PublicKey, String> {
    let kty = jwk.get("kty").and_then(Value::as_str).unwrap_or("");
    match kty {
        "RSA" => {
            let n = jwk_field(jwk, "n")?;
            let e = jwk_field(jwk, "e")?;
            let mut body = der_integer(&n);
            body.extend(der_integer(&e));
            let pkcs1 = der_wrap(0x30, &body);
            rsa_modulus_bits(&pkcs1)?;
            Ok(PublicKey::Rsa(pkcs1))
        }
        "EC" => {
            let curve = match jwk.get("crv").and_then(Value::as_str) {
                Some("P-256") => Curve::P256,
                Some("P-384") => Curve::P384,
                Some("P-521") => Curve::P521,
                other => return Err(crate::i18n::tf!("The JWK's curve \"{}\" isn't one this reads (P-256, P-384 and P-521 are).", other.unwrap_or(""))),
            };
            let mut point = vec![4];
            point.extend(jwk_field(jwk, "x")?);
            point.extend(jwk_field(jwk, "y")?);
            ec_key(curve, point)
        }
        "OKP" => {
            if jwk.get("crv").and_then(Value::as_str) != Some("Ed25519") {
                return Err(crate::i18n::tr("Only the Ed25519 curve is read for EdDSA.").into());
            }
            let x = jwk_field(jwk, "x")?;
            if x.len() != 32 {
                return Err(bad_key());
            }
            Ok(PublicKey::Ed25519(x))
        }
        "oct" => Err(crate::i18n::tr("That JWK is a shared secret, not a public key. Paste the secret itself for the HS algorithms.").into()),
        _ => Err(crate::i18n::tr("The JWK has no known \"kty\" (RSA, EC or OKP).").into()),
    }
}

/// The keys a pasted text holds that could have signed a token with this `kid`.
fn candidate_keys(text: &str, kid: Option<&str>) -> Result<Vec<PublicKey>, String> {
    let text = text.trim();
    if !text.starts_with('{') {
        if text.contains("-----BEGIN") {
            return keys_from_pem(text);
        }
        return Err(crate::i18n::tr("That isn't a PEM public key, a certificate, a JWK or a JWKS.").into());
    }
    let value: Value = serde_json::from_str(text).map_err(|e| crate::i18n::tf!("The key isn't JSON: {}", crate::tools::json_error_text(&e)))?;
    let Some(list) = value.get("keys").and_then(Value::as_array) else { return Ok(vec![key_from_jwk(&value)?]) };
    if list.is_empty() {
        return Err(crate::i18n::tr("The JWKS has no keys in it.").into());
    }
    let chosen: Vec<&Value> = match kid {
        Some(kid) if list.iter().any(|k| k.get("kid").and_then(Value::as_str) == Some(kid)) => {
            list.iter().filter(|k| k.get("kid").and_then(Value::as_str) == Some(kid)).collect()
        }
        Some(kid) => return Err(crate::i18n::tf!("No key in the JWKS has the token's kid, \"{kid}\".")),
        None => list.iter().collect(),
    };
    let mut keys = Vec::new();
    let mut first_problem = None;
    for jwk in chosen {
        match key_from_jwk(jwk) {
            Ok(key) => keys.push(key),
            Err(problem) => {
                first_problem.get_or_insert(problem);
            }
        }
    }
    if keys.is_empty() {
        return Err(first_problem.unwrap_or_else(bad_key));
    }
    Ok(keys)
}

/// An ES512 signature (ECDSA on P-521 with SHA-512, r and s as two 66-byte numbers) against an uncompressed point.
fn verify_p521(point: &[u8], message: &[u8], signature: &[u8]) -> bool {
    use p521::ecdsa::{signature::Verifier, Signature, VerifyingKey};
    let Ok(key) = VerifyingKey::from_sec1_bytes(point) else { return false };
    let Ok(signature) = Signature::try_from(signature) else { return false };
    key.verify(message, &signature).is_ok()
}

/// Checks a signature against every candidate key, and says what that came to.
fn check_public_key(alg: &str, key_text: &str, kid: Option<&str>, message: &[u8], signature: &[u8]) -> Signature {
    use ring::signature as s;
    let keys = match candidate_keys(key_text, kid) {
        Ok(keys) => keys,
        Err(problem) => return Signature::KeyProblem(problem),
    };
    let wants_rsa = alg.starts_with("RS") || alg.starts_with("PS");
    let suitable: Vec<&PublicKey> = keys
        .iter()
        .filter(|key| match (alg, key) {
            (_, PublicKey::Rsa(_)) => wants_rsa,
            ("ES256", PublicKey::Ec(curve, _)) => *curve == Curve::P256,
            ("ES384", PublicKey::Ec(curve, _)) => *curve == Curve::P384,
            ("ES512", PublicKey::Ec(curve, _)) => *curve == Curve::P521,
            ("EdDSA", PublicKey::Ed25519(_)) => true,
            _ => false,
        })
        .collect();
    if suitable.is_empty() {
        let kind = keys[0].kind();
        return Signature::KeyProblem(crate::i18n::tf!("The key is {kind}, which can't check a token signed with {alg}."));
    }
    for key in &suitable {
        let ok = match key {
            PublicKey::Rsa(der) => {
                let bits = rsa_modulus_bits(der).unwrap_or(0);
                if !(2048..=8192).contains(&bits) {
                    return Signature::KeyProblem(crate::i18n::tf!("The RSA key has {bits} bits; only keys of 2048 to 8192 bits are checked."));
                }
                let algorithm: &dyn s::VerificationAlgorithm = match alg {
                    "RS256" => &s::RSA_PKCS1_2048_8192_SHA256,
                    "RS384" => &s::RSA_PKCS1_2048_8192_SHA384,
                    "RS512" => &s::RSA_PKCS1_2048_8192_SHA512,
                    "PS256" => &s::RSA_PSS_2048_8192_SHA256,
                    "PS384" => &s::RSA_PSS_2048_8192_SHA384,
                    _ => &s::RSA_PSS_2048_8192_SHA512,
                };
                s::UnparsedPublicKey::new(algorithm, der).verify(message, signature).is_ok()
            }
            // ring has no P-521, so that curve is checked with RustCrypto's pure-Rust `p521`.
            PublicKey::Ec(Curve::P521, point) => verify_p521(point, message, signature),
            PublicKey::Ec(curve, point) => {
                let algorithm: &dyn s::VerificationAlgorithm = if *curve == Curve::P256 { &s::ECDSA_P256_SHA256_FIXED } else { &s::ECDSA_P384_SHA384_FIXED };
                s::UnparsedPublicKey::new(algorithm, point).verify(message, signature).is_ok()
            }
            PublicKey::Ed25519(raw) => s::UnparsedPublicKey::new(&s::ED25519, raw).verify(message, signature).is_ok(),
        };
        if ok {
            return Signature::Valid;
        }
    }
    Signature::Invalid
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
    let is_hmac = decoded.header.get("alg").and_then(Value::as_str).is_some_and(|a| a.starts_with("HS"));
    out += &match &decoded.signature {
        Signature::Valid if is_hmac => crate::i18n::tr("Signature: valid for this secret.").to_string(),
        Signature::Valid => crate::i18n::tr("Signature: valid for this key.").to_string(),
        Signature::Invalid if is_hmac => crate::i18n::tr("Signature: does NOT match this secret.").to_string(),
        Signature::Invalid => crate::i18n::tr("Signature: does NOT match this key. The token was changed, or it was signed with another key.").to_string(),
        Signature::NeedsKey => crate::i18n::tr("Signature: paste the sender's public key (PEM, certificate, JWK or JWKS) to check it.").to_string(),
        Signature::KeyProblem(problem) => crate::i18n::tf!("Signature: not checked. {problem}"),
        Signature::NeedsSecret => crate::i18n::tr("Signature: type the secret to check it.").to_string(),
        Signature::Unsigned => crate::i18n::tr("Signature: none (alg is \"none\"): anyone could have made this token.").to_string(),
        Signature::NotChecked(alg) => crate::i18n::tf!("Signature: not checked. {alg} isn't one this can check (it reads HS256/384/512, RS256/384/512, PS256/384/512, ES256, ES384, ES512 and EdDSA)."),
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
        assert!(matches!(d.signature, Signature::KeyProblem(_)));
        let d = decode(&format!("{header}.{payload}.abc"), "").unwrap();
        assert_eq!(d.signature, Signature::NeedsKey);
        assert!(report(&d, 0).contains("paste the sender's public key"));
        let other = crate::conversions::base64_encode(br#"{"alg":"PS999"}"#, false).trim_end_matches('=').to_string();
        let d = decode(&format!("{other}.{payload}.abc"), "x").unwrap();
        assert_eq!(d.signature, Signature::NotChecked("PS999".into()));
        assert!(report(&d, 0).contains("not checked"));
        assert!(decode("a.b", "").unwrap_err().contains("three parts"));
        assert!(decode("eyJ!.eyJ!.x", "").is_err());
    }

    // ---- Public-key signatures ----
    //
    // THIS IS A TEST KEY, made once with openssl for these tests and used for nothing else. Never use it for anything real.
    const TEST_RSA_PKCS8: &str = "-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC3f2cV17ebrg0z
VA8f0a+xoEISR3NnqyLdng36gpEoJH4V09mDdM9aPtde80NHw9nIiyfi417MVCFq
kYoCeEHgjNc8I44nYk6uc02ebbflLCD5V2nQ/U23uJNcEcpcNONAcO/mljGR9UNu
/9WNRqlHdhILEQztyCk2SFmjnTz14LrhG/ezGo+CwbdLfyKyId2yDXl2mlg4Gu6G
YMM061rk/f9KiEUzi4ln+O5wpog64S92ZEeumEQTvXwP0x6NO6oZf4XZ5GDIBuk0
BvMpvk15zvd0kXbz0/J3yYvlGGsCu2JsyHqOZiBow5xQs6kxOeAu71mxKz+MkE4v
VbLYKSx9AgMBAAECggEAMBR92kdPoMcWRmC8JcY3lv860LdQEdXRqOgFGaKkjjQh
pW6BC+TLgAX/QK3U7zTuF5H+vYB+EmPo7Zd85fDEsiW1L9jRIpirrSIhMGXnTXEm
oq641z3H41/FnNY8g7SH5xawhWbNTkVJiggW2JGvQT46tBOfo55SzhpfAnPsyS/L
ppIEp8ABIlB0GZ3PD5oK4n9EKOHcKdjnLauhTK4xkuZYPQkPPrhNdQmZD1CUf60e
sqoMyoWYY9D3wIxufrmQit4HuhI1JU2QrXou5WH5QIVrXFXMqvi5Bk3akJl4t6Et
FAzHkT7vG/czfk/PrFZaTnAyQBdcraH4+L5o7PJRsQKBgQDfJ8x26+dYHLbVTrDU
/Hxxm+VjGivj8cPOH7FZJ9NN2kgoKl0u6jcKTKfMeXD4COEStd1lO2fSXfaUZKiQ
AwkzA70iihSDK/ThTgw7PTZeg627/9m24K47IRsjnLF8JgZnEsxKMw5nGKm0CA1B
+9dYha7STjhAkcjHc3k4goty3wKBgQDSgVnUtqwTw4WRwG4MJytCRsjBgKhXW42s
rT9hlCr69QFoKOo0C8vvyoea4rskQfUqDZ6vk0uXyzlnnb8N/GQ1iwRcoahmprRC
h+Wprap7DzHuU13ALrx3P64YoziUUwxVBQqgIvQDkjLXcez6UYA/Mk8CV+SsQVgY
UIhuei6IIwKBgQDB9ROP4WaIfRykteqYlIONM1TjGCJB0ya/B2jb9vN/3VOOJZQs
bMI+H3ZRENSRoRYPbybpEAMjIyxoujyQPzNFteA0HxPJFvGWyoFzE7cn2wesOap/
ezW0iwfNoinZoCs8d2g8rbe9AACwS7dKPJxlgnv6qqXV6WA7izA3X6/YvQKBgHlg
FAfOfFG4/x8XMVzYiNziK4dHQ8l7BKl4C3+cC1xAQNtqHAB+fMx6ns3zxawWS+I/
kCv0ZjXT+/l+v1a1HKKy0YUHwS3PGUjzSr0XYaErFcMxVnElgY3QrfWOx2TerdGn
4oSLIt+cQKxxCA8dRzEpNN1JCJU56C284a2xzXq5AoGAaZe1LVs7A1iD7F/3vzc4
f9+aZiWgqjf3DuQGMfl6/ikj0LgCvBedoN0c1Dw2ifw1QX1kEAyDkTcXPdVRvxPv
p8gENXLAQqTyllEldE4zpsX/SuItMt8j1VNaNvGZ8WRRAYcaZg7h8XwK2T0bghGI
Cw7KQe22gyOgob3sFgQpsMI=
-----END PRIVATE KEY-----";
    const TEST_RSA_SPKI: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAt39nFde3m64NM1QPH9Gv
saBCEkdzZ6si3Z4N+oKRKCR+FdPZg3TPWj7XXvNDR8PZyIsn4uNezFQhapGKAnhB
4IzXPCOOJ2JOrnNNnm235Swg+Vdp0P1Nt7iTXBHKXDTjQHDv5pYxkfVDbv/VjUap
R3YSCxEM7cgpNkhZo5089eC64Rv3sxqPgsG3S38isiHdsg15dppYOBruhmDDNOta
5P3/SohFM4uJZ/jucKaIOuEvdmRHrphEE718D9MejTuqGX+F2eRgyAbpNAbzKb5N
ec73dJF289Pyd8mL5RhrArtibMh6jmYgaMOcULOpMTngLu9ZsSs/jJBOL1Wy2Cks
fQIDAQAB
-----END PUBLIC KEY-----";
    const TEST_RSA_PKCS1: &str = "-----BEGIN RSA PUBLIC KEY-----
MIIBCgKCAQEAt39nFde3m64NM1QPH9GvsaBCEkdzZ6si3Z4N+oKRKCR+FdPZg3TP
Wj7XXvNDR8PZyIsn4uNezFQhapGKAnhB4IzXPCOOJ2JOrnNNnm235Swg+Vdp0P1N
t7iTXBHKXDTjQHDv5pYxkfVDbv/VjUapR3YSCxEM7cgpNkhZo5089eC64Rv3sxqP
gsG3S38isiHdsg15dppYOBruhmDDNOta5P3/SohFM4uJZ/jucKaIOuEvdmRHrphE
E718D9MejTuqGX+F2eRgyAbpNAbzKb5Nec73dJF289Pyd8mL5RhrArtibMh6jmYg
aMOcULOpMTngLu9ZsSs/jJBOL1Wy2CksfQIDAQAB
-----END RSA PUBLIC KEY-----";
    // A self-signed certificate holding the same test key.
    const TEST_RSA_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIDATCCAemgAwIBAgIUTK14ytnNSRWY2ven7sd6cabI+aYwDQYJKoZIhvcNAQEL
BQAwDzENMAsGA1UEAwwEdGVzdDAgFw0yNjEyMDgyMDIxMjBaGA8yMTI2MTExNDIw
MjEyMFowDzENMAsGA1UEAwwEdGVzdDCCASIwDQYJKoZIhvcNAQEBBQADggEPADCC
AQoCggEBALd/ZxXXt5uuDTNUDx/Rr7GgQhJHc2erIt2eDfqCkSgkfhXT2YN0z1o+
117zQ0fD2ciLJ+LjXsxUIWqRigJ4QeCM1zwjjidiTq5zTZ5tt+UsIPlXadD9Tbe4
k1wRylw040Bw7+aWMZH1Q27/1Y1GqUd2EgsRDO3IKTZIWaOdPPXguuEb97Maj4LB
t0t/IrIh3bINeXaaWDga7oZgwzTrWuT9/0qIRTOLiWf47nCmiDrhL3ZkR66YRBO9
fA/THo07qhl/hdnkYMgG6TQG8ym+TXnO93SRdvPT8nfJi+UYawK7YmzIeo5mIGjD
nFCzqTE54C7vWbErP4yQTi9VstgpLH0CAwEAAaNTMFEwHQYDVR0OBBYEFNbDyPOw
dGwudoqMb7mpUiPM/T91MB8GA1UdIwQYMBaAFNbDyPOwdGwudoqMb7mpUiPM/T91
MA8GA1UdEwEB/wQFMAMBAf8wDQYJKoZIhvcNAQELBQADggEBAJBQHvSscTXeJQ30
RS9vH9lzykss0lzJfBHvmjEA1MjZiuLamGbN3iL82R3rx/cPXMDxQgC4nMVZnE6z
8q+tv0WcfsqdIcLmHcimEpKyi5+epC0fF93A0bJ/YnR2qsVPmoQ7RLXyLuPAX3rw
FGlos+SqBwT58w3PahPFiMXLgdikVGbJ4xy7nAXXzkMaWgfkpQq/6NiuZOou6Nqj
49Y3lggbWOnQlv1rD7r+azaujJkLNrfn+TlHC45ekmcSw07p2perNpDeujPoEhrx
NyXG6JbnH0e16XR4sA2tzbQ3TDxTMaZB6zRInsR1+039A623sT3tbYVH0lzPBM4R
YN+Iscg=
-----END CERTIFICATE-----";

    fn url(bytes: &[u8]) -> String {
        crate::conversions::base64_encode(bytes, false).trim_end_matches('=').replace('+', "-").replace('/', "_")
    }

    fn token(header: &str, signer: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
        let signed = format!("{}.{}", url(header.as_bytes()), url(br#"{"sub":"a"}"#));
        let signature = signer(signed.as_bytes());
        format!("{signed}.{}", url(&signature))
    }

    fn rsa_token(alg: &str, kid: &str) -> String {
        use ring::signature::{RSA_PKCS1_SHA256, RSA_PKCS1_SHA384, RSA_PKCS1_SHA512, RSA_PSS_SHA256, RSA_PSS_SHA384, RSA_PSS_SHA512};
        let der = &pem_blocks(TEST_RSA_PKCS8).unwrap()[0].1;
        let pair = ring::signature::RsaKeyPair::from_pkcs8(der).unwrap();
        let padding: &'static dyn ring::signature::RsaEncoding = match alg {
            "RS256" => &RSA_PKCS1_SHA256,
            "RS384" => &RSA_PKCS1_SHA384,
            "RS512" => &RSA_PKCS1_SHA512,
            "PS256" => &RSA_PSS_SHA256,
            "PS384" => &RSA_PSS_SHA384,
            _ => &RSA_PSS_SHA512,
        };
        token(&format!(r#"{{"alg":"{alg}","kid":"{kid}"}}"#), |msg| {
            let mut out = vec![0; pair.public().modulus_len()];
            pair.sign(padding, &ring::rand::SystemRandom::new(), msg, &mut out).unwrap();
            out
        })
    }

    fn pem(label: &str, der: &[u8]) -> String {
        format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", crate::conversions::base64_encode(der, false))
    }

    fn rsa_jwk(kid: &str) -> String {
        let pkcs1 = &pem_blocks(TEST_RSA_PKCS1).unwrap()[0].1;
        let (inside, _) = der_expect(pkcs1, 0x30).unwrap();
        let (n, rest) = der_expect(inside, 0x02).unwrap();
        let (e, _) = der_expect(rest, 0x02).unwrap();
        format!(r#"{{"kty":"RSA","kid":"{kid}","n":"{}","e":"{}"}}"#, url(n), url(e))
    }

    #[test]
    fn rsa_tokens_check_with_every_kind_of_key() {
        for alg in ["RS256", "RS384", "RS512", "PS256", "PS384", "PS512"] {
            let t = rsa_token(alg, "k1");
            for key in [TEST_RSA_SPKI, TEST_RSA_PKCS1, TEST_RSA_CERT] {
                assert_eq!(decode(&t, key).unwrap().signature, Signature::Valid, "{alg} {key}");
            }
            assert_eq!(decode(&t, &rsa_jwk("k1")).unwrap().signature, Signature::Valid, "{alg} jwk");
        }
    }

    #[test]
    fn a_jwks_is_picked_by_kid_or_tried_whole() {
        let t = rsa_token("RS256", "mine");
        let other = rsa_jwk("other").replace("\"n\":\"", "\"n\":\"AAAA");
        let jwks = format!(r#"{{"keys":[{other},{}]}}"#, rsa_jwk("mine"));
        assert_eq!(decode(&t, &jwks).unwrap().signature, Signature::Valid);
        let missing = rsa_token("RS256", "gone");
        let Signature::KeyProblem(m) = decode(&missing, &jwks).unwrap().signature else { panic!() };
        assert!(m.contains("\"gone\""), "{m}");
        // With no kid in the token every key is tried.
        let no_kid = token(r#"{"alg":"RS256"}"#, |msg| {
            let der = &pem_blocks(TEST_RSA_PKCS8).unwrap()[0].1;
            let pair = ring::signature::RsaKeyPair::from_pkcs8(der).unwrap();
            let mut out = vec![0; pair.public().modulus_len()];
            pair.sign(&ring::signature::RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), msg, &mut out).unwrap();
            out
        });
        assert_eq!(decode(&no_kid, &jwks).unwrap().signature, Signature::Valid);
    }

    #[test]
    fn a_changed_token_does_not_match() {
        let t = rsa_token("RS256", "k");
        let mut parts: Vec<String> = t.split('.').map(str::to_string).collect();
        parts[1] = url(br#"{"sub":"someone else"}"#);
        let d = decode(&parts.join("."), TEST_RSA_SPKI).unwrap();
        assert_eq!(d.signature, Signature::Invalid);
        assert!(report(&d, 0).contains("does NOT match this key"));
        // The padding matters too: a PKCS#1 signature isn't a PSS one.
        let wrong_alg = t.replacen(&url(br#"{"alg":"RS256","kid":"k"}"#), &url(br#"{"alg":"PS256","kid":"k"}"#), 1);
        assert_eq!(decode(&wrong_alg, TEST_RSA_SPKI).unwrap().signature, Signature::Invalid);
    }

    #[test]
    fn ecdsa_tokens_check() {
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING, ECDSA_P384_SHA384_FIXED_SIGNING};
        let rng = ring::rand::SystemRandom::new();
        for (alg, signing, prefix) in [
            ("ES256", &ECDSA_P256_SHA256_FIXED_SIGNING, "3059301306072a8648ce3d020106082a8648ce3d030107034200"),
            ("ES384", &ECDSA_P384_SHA384_FIXED_SIGNING, "3076301006072a8648ce3d020106052b81040022036200"),
        ] {
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(signing, &rng).unwrap();
            let pair = EcdsaKeyPair::from_pkcs8(signing, pkcs8.as_ref(), &rng).unwrap();
            let t = token(&format!(r#"{{"alg":"{alg}"}}"#), |m| pair.sign(&rng, m).unwrap().as_ref().to_vec());
            let point = pair.public_key().as_ref();
            let mut spki: Vec<u8> = (0..prefix.len() / 2).map(|i| u8::from_str_radix(&prefix[i * 2..i * 2 + 2], 16).unwrap()).collect();
            spki.extend(point);
            assert_eq!(decode(&t, &pem("PUBLIC KEY", &spki)).unwrap().signature, Signature::Valid, "{alg}");
            let half = (point.len() - 1) / 2;
            let crv = if alg == "ES256" { "P-256" } else { "P-384" };
            let jwk = format!(r#"{{"kty":"EC","crv":"{crv}","x":"{}","y":"{}"}}"#, url(&point[1..=half]), url(&point[1 + half..]));
            assert_eq!(decode(&t, &jwk).unwrap().signature, Signature::Valid, "{alg} jwk");
            // Another key of the same curve doesn't match.
            let other = EcdsaKeyPair::from_pkcs8(signing, EcdsaKeyPair::generate_pkcs8(signing, &rng).unwrap().as_ref(), &rng).unwrap();
            let mut spki2: Vec<u8> = spki[..spki.len() - point.len()].to_vec();
            spki2.extend(other.public_key().as_ref());
            assert_eq!(decode(&t, &pem("PUBLIC KEY", &spki2)).unwrap().signature, Signature::Invalid);
        }
    }

    #[test]
    fn es512_tokens_check() {
        use p521::ecdsa::{signature::Signer, Signature as P521Signature, SigningKey};
        // A fixed key made for this test only; it protects nothing.
        let make = |fill: u8| {
            // The top byte stays 0 so that the number is below the curve's order.
            let mut secret = [fill; 66];
            secret[0] = 0;
            SigningKey::from_slice(&secret).unwrap()
        };
        let signer = make(0x11);
        let t = token(r#"{"alg":"ES512"}"#, |m| {
            let sig: P521Signature = signer.sign(m);
            sig.to_bytes().to_vec()
        });
        let point = |k: &SigningKey| k.verifying_key().to_sec1_point(false).as_ref().to_vec();
        let p = point(&signer);
        assert_eq!(p.len(), 133);
        let mut spki: Vec<u8> = vec![0x30, 0x81, 0x9b, 0x30, 0x10, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x05, 0x2b, 0x81, 0x04, 0x00, 0x23, 0x03, 0x81, 0x86, 0x00];
        spki.extend(&p);
        assert_eq!(decode(&t, &pem("PUBLIC KEY", &spki)).unwrap().signature, Signature::Valid);
        let jwk = format!(r#"{{"kty":"EC","crv":"P-521","x":"{}","y":"{}"}}"#, url(&p[1..67]), url(&p[67..]));
        assert_eq!(decode(&t, &jwk).unwrap().signature, Signature::Valid);
        // Another key doesn't match.
        let q = point(&make(0x22));
        let wrong = format!(r#"{{"kty":"EC","crv":"P-521","x":"{}","y":"{}"}}"#, url(&q[1..67]), url(&q[67..]));
        assert_eq!(decode(&t, &wrong).unwrap().signature, Signature::Invalid);
        // A changed payload doesn't match.
        let parts: Vec<&str> = t.split('.').collect();
        let changed = format!("{}.{}.{}", parts[0], url(br#"{"sub":"someone else"}"#), parts[2]);
        assert_eq!(decode(&changed, &jwk).unwrap().signature, Signature::Invalid);
        // A P-384 key can't check it.
        let Signature::KeyProblem(m) = decode(&t, TEST_RSA_SPKI).unwrap().signature else { panic!() };
        assert!(m.contains("can't check"), "{m}");
    }

    #[test]
    fn eddsa_tokens_check() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let t = token(r#"{"alg":"EdDSA"}"#, |m| pair.sign(m).as_ref().to_vec());
        let mut spki = vec![0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];
        spki.extend(pair.public_key().as_ref());
        assert_eq!(decode(&t, &pem("PUBLIC KEY", &spki)).unwrap().signature, Signature::Valid);
        let jwk = format!(r#"{{"kty":"OKP","crv":"Ed25519","x":"{}"}}"#, url(pair.public_key().as_ref()));
        assert_eq!(decode(&t, &jwk).unwrap().signature, Signature::Valid);
        let wrong = format!(r#"{{"kty":"OKP","crv":"Ed25519","x":"{}"}}"#, url(&[7u8; 32]));
        assert_eq!(decode(&t, &wrong).unwrap().signature, Signature::Invalid);
    }

    #[test]
    fn key_mistakes_are_said_plainly() {
        let t = rsa_token("RS256", "k");
        let problem = |key: &str| match decode(&t, key).unwrap().signature {
            Signature::KeyProblem(m) => m,
            other => panic!("{other:?}"),
        };
        assert!(problem("hello").contains("isn't a PEM"));
        assert!(problem(TEST_RSA_PKCS8).contains("private key"));
        assert!(problem("-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----").contains("well-formed"));
        assert!(problem("{not json").contains("isn't JSON"));
        assert!(problem(r#"{"kty":"oct","k":"AAAA"}"#).contains("shared secret"));
        // A key of the wrong kind for the alg.
        let ed = r#"{"kty":"OKP","crv":"Ed25519","x":"11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"}"#;
        assert!(problem(ed).contains("Ed25519, which can't check a token signed with RS256"));
        let es = token(r#"{"alg":"ES256"}"#, |_| vec![0; 64]);
        let Signature::KeyProblem(m) = decode(&es, TEST_RSA_SPKI).unwrap().signature else { panic!() };
        assert!(m.contains("RSA, which can't check"), "{m}");
    }

    #[test]
    fn alg_none_is_flagged_even_with_a_key() {
        let t = token(r#"{"alg":"none"}"#, |_| Vec::new());
        assert_eq!(decode(&t, TEST_RSA_SPKI).unwrap().signature, Signature::Unsigned);
    }

    #[test]
    fn a_small_rsa_key_is_refused_in_words() {
        // 1024-bit modulus: 0x80 then 127 zero bytes; the exponent is 65537.
        let mut n = vec![0x80];
        n.extend([0u8; 127]);
        let mut body = der_integer(&n);
        body.extend(der_integer(&[1, 0, 1]));
        let key = pem("RSA PUBLIC KEY", &der_wrap(0x30, &body));
        let Signature::KeyProblem(m) = decode(&rsa_token("RS256", "k"), &key).unwrap().signature else { panic!() };
        assert!(m.contains("1024 bits"), "{m}");
    }
}

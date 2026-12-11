//! Checking a C2PA claim's signature: the COSE_Sign1 that signs the claim, with the certificate chain it carries.
//! The signature is checked against the public key in the first (signing) certificate, and each certificate in the
//! chain against the one above it. Nothing is checked against a list of certificate authorities to trust: all this can
//! say is who signed, and that the claim hasn't changed since, never that the signer deserves belief.
//!
//! The maths is `ring`'s, and RustCrypto's `p521` for the P-521 curve (ES512), which `ring` doesn't have. The few DER
//! shapes needed are read here.

use super::c2pa::{V, cbor};
use ring::signature as s;

/// What checking the signature came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signature {
    /// The claim is as it was when signed, by the key in the signer's certificate.
    Valid,
    /// The signature doesn't match: the claim was changed, or it was signed with another key.
    Invalid,
    /// This can't check it, and why.
    Unchecked(String),
}

/// What checking the certificate chain came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chain {
    /// There was no certificate in the signature.
    None,
    /// Every certificate is signed by the next, and the last is signed by its own key (a root of its own).
    Complete { certificates: usize, root: String },
    /// Every certificate is signed by the next, but the last names an issuer that isn't in the chain.
    Open { certificates: usize, issuer: String },
    /// A certificate isn't signed by the next one up.
    Broken { at: usize },
    /// A certificate in the chain uses a signature this can't check.
    Unchecked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub signature: Signature,
    pub chain: Chain,
}

/// A DER item: its tag, its whole bytes, and what's inside.
struct Tlv<'a> {
    tag: u8,
    whole: &'a [u8],
    body: &'a [u8],
}

fn tlv<'a>(d: &'a [u8], pos: &mut usize) -> Option<Tlv<'a>> {
    let start = *pos;
    let tag = *d.get(start)?;
    let l0 = *d.get(start + 1)?;
    let (len, hdr) = if l0 < 0x80 {
        (l0 as usize, 2)
    } else {
        let n = (l0 & 0x7F) as usize;
        if n == 0 || n > 4 {
            return None;
        }
        let b = d.get(start + 2..start + 2 + n)?;
        (b.iter().fold(0usize, |a, &x| (a << 8) | x as usize), 2 + n)
    };
    let end = (start + hdr).checked_add(len)?;
    let body = d.get(start + hdr..end)?;
    *pos = end;
    Some(Tlv { tag, whole: &d[start..end], body })
}

const OID_EC: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
const OID_P256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
const OID_P384: &[u8] = &[0x2B, 0x81, 0x04, 0x00, 0x22];
const OID_P521: &[u8] = &[0x2B, 0x81, 0x04, 0x00, 0x23];
const OID_ED25519: &[u8] = &[0x2B, 0x65, 0x70];
const OID_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
const OID_RSA_PSS: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0A];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curve {
    P256,
    P384,
    P521,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Ec(Curve, Vec<u8>),
    Ed25519(Vec<u8>),
    /// An RSAPublicKey in DER.
    Rsa(Vec<u8>),
}

struct Cert<'a> {
    /// The signed part, with its header.
    tbs: &'a [u8],
    /// The signature algorithm the certificate says it was signed with: its OID and parameters.
    sig_oid: &'a [u8],
    sig_params: &'a [u8],
    signature: &'a [u8],
    issuer: &'a [u8],
    subject: &'a [u8],
    key: Option<Key>,
}

fn parse_key(spki: &[u8]) -> Option<Key> {
    let mut p = 0;
    let alg = tlv(spki, &mut p)?;
    let bits = tlv(spki, &mut p)?;
    if bits.tag != 0x03 || bits.body.first() != Some(&0) {
        return None;
    }
    let key = &bits.body[1..];
    let mut q = 0;
    let oid = tlv(alg.body, &mut q)?;
    match oid.body {
        o if o == OID_EC => {
            let curve = tlv(alg.body, &mut q)?;
            let (curve, want) = match curve.body {
                c if c == OID_P256 => (Curve::P256, 65),
                c if c == OID_P384 => (Curve::P384, 97),
                c if c == OID_P521 => (Curve::P521, 133),
                _ => return None,
            };
            (key.len() == want && key[0] == 4).then(|| Key::Ec(curve, key.to_vec()))
        }
        o if o == OID_ED25519 => (key.len() == 32).then(|| Key::Ed25519(key.to_vec())),
        o if o == OID_RSA || o == OID_RSA_PSS => Some(Key::Rsa(key.to_vec())),
        _ => None,
    }
}

fn parse_cert(d: &[u8]) -> Option<Cert<'_>> {
    let mut p = 0;
    let cert = tlv(d, &mut p)?;
    if cert.tag != 0x30 {
        return None;
    }
    let mut q = 0;
    let tbs = tlv(cert.body, &mut q)?;
    let alg = tlv(cert.body, &mut q)?;
    let sig = tlv(cert.body, &mut q)?;
    if tbs.tag != 0x30 || sig.tag != 0x03 || sig.body.first() != Some(&0) {
        return None;
    }
    let mut a = 0;
    let sig_oid = tlv(alg.body, &mut a)?;
    let sig_params = &alg.body[a..];
    // Version (optional, [0]), serial, signature algorithm, issuer, validity, subject, subject public key.
    let mut r = 0;
    let first = tlv(tbs.body, &mut r)?;
    if first.tag == 0xA0 {
        tlv(tbs.body, &mut r)?;
    }
    tlv(tbs.body, &mut r)?;
    let issuer = tlv(tbs.body, &mut r)?;
    tlv(tbs.body, &mut r)?;
    let subject = tlv(tbs.body, &mut r)?;
    let spki = tlv(tbs.body, &mut r)?;
    Some(Cert { tbs: tbs.whole, sig_oid: sig_oid.body, sig_params, signature: &sig.body[1..], issuer: issuer.whole, subject: subject.whole, key: parse_key(spki.body) })
}

/// The common name (or else the organisation) in a certificate's subject, for saying who signed.
fn name_in(name: &[u8]) -> String {
    let (mut cn, mut org) = (None, None);
    // The name is a sequence of sets; the whole item is given.
    let mut top = 0;
    let Some(inner) = tlv(name, &mut top) else { return String::new() };
    let name = inner.body;
    let mut p = 0;
    while let Some(set) = tlv(name, &mut p) {
        let mut q = 0;
        while let Some(seq) = tlv(set.body, &mut q) {
            let mut r = 0;
            let (Some(oid), Some(val)) = (tlv(seq.body, &mut r), tlv(seq.body, &mut r)) else { continue };
            let text = String::from_utf8_lossy(val.body).into_owned();
            match oid.body {
                [0x55, 0x04, 0x03] => cn = Some(text),
                [0x55, 0x04, 0x0A] => org = Some(text),
                _ => {}
            }
        }
    }
    cn.or(org).unwrap_or_default()
}

/// An ECDSA signature in DER (two integers) as the fixed-width r then s that COSE and `p521` use.
fn der_to_fixed(sig: &[u8], width: usize) -> Option<Vec<u8>> {
    let mut p = 0;
    let seq = tlv(sig, &mut p)?;
    let mut q = 0;
    let (r, s) = (tlv(seq.body, &mut q)?, tlv(seq.body, &mut q)?);
    let mut out = vec![0u8; width * 2];
    for (i, int) in [r, s].iter().enumerate() {
        let digits: &[u8] = int.body.iter().position(|b| *b != 0).map_or(&[], |at| &int.body[at..]);
        if digits.len() > width {
            return None;
        }
        out[i * width + width - digits.len()..(i + 1) * width].copy_from_slice(digits);
    }
    Some(out)
}

fn verify_p521(point: &[u8], message: &[u8], fixed: &[u8]) -> bool {
    use p521::ecdsa::{Signature, VerifyingKey, signature::Verifier};
    let (Ok(key), Ok(signature)) = (VerifyingKey::from_sec1_bytes(point), Signature::try_from(fixed)) else { return false };
    key.verify(message, &signature).is_ok()
}

/// How a signature is written and what it was made with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hash {
    Sha256,
    Sha384,
    Sha512,
}

/// Checks `signature` over `message` with `key`. `fixed` says whether an ECDSA signature is the fixed r and s of COSE or
/// the DER of a certificate. Where the answer isn't yes or no, it says why.
fn check(key: &Key, how: Method, fixed: bool, message: &[u8], signature: &[u8]) -> Result<bool, String> {
    match (key, how) {
        (Key::Ec(Curve::P521, point), Method::Ecdsa(Hash::Sha512)) => {
            let sig = if fixed { Some(signature.to_vec()) } else { der_to_fixed(signature, 66) };
            Ok(sig.is_some_and(|sig| verify_p521(point, message, &sig)))
        }
        (Key::Ec(Curve::P521, _), Method::Ecdsa(_)) => Err(crate::i18n::tr("a P-521 key with a hash other than SHA-512").to_string()),
        (Key::Ec(curve, point), Method::Ecdsa(hash)) => {
            let algorithm: &dyn s::VerificationAlgorithm = match (curve, hash, fixed) {
                (Curve::P256, Hash::Sha256, true) => &s::ECDSA_P256_SHA256_FIXED,
                (Curve::P256, Hash::Sha384, true) => return Err(crate::i18n::tr("a P-256 key with SHA-384 in this form").to_string()),
                (Curve::P384, Hash::Sha384, true) => &s::ECDSA_P384_SHA384_FIXED,
                (Curve::P256, Hash::Sha256, false) => &s::ECDSA_P256_SHA256_ASN1,
                (Curve::P256, Hash::Sha384, false) => &s::ECDSA_P256_SHA384_ASN1,
                (Curve::P384, Hash::Sha256, false) => &s::ECDSA_P384_SHA256_ASN1,
                (Curve::P384, Hash::Sha384, false) => &s::ECDSA_P384_SHA384_ASN1,
                _ => return Err(crate::i18n::tr("that mix of curve and hash").to_string()),
            };
            Ok(s::UnparsedPublicKey::new(algorithm, point).verify(message, signature).is_ok())
        }
        (Key::Ed25519(raw), Method::Ed25519) => Ok(s::UnparsedPublicKey::new(&s::ED25519, raw).verify(message, signature).is_ok()),
        (Key::Rsa(der), Method::RsaPkcs1(hash)) => {
            let algorithm: &dyn s::VerificationAlgorithm = match hash {
                Hash::Sha256 => &s::RSA_PKCS1_2048_8192_SHA256,
                Hash::Sha384 => &s::RSA_PKCS1_2048_8192_SHA384,
                Hash::Sha512 => &s::RSA_PKCS1_2048_8192_SHA512,
            };
            Ok(s::UnparsedPublicKey::new(algorithm, der).verify(message, signature).is_ok())
        }
        (Key::Rsa(der), Method::RsaPss(hash)) => {
            let algorithm: &dyn s::VerificationAlgorithm = match hash {
                Hash::Sha256 => &s::RSA_PSS_2048_8192_SHA256,
                Hash::Sha384 => &s::RSA_PSS_2048_8192_SHA384,
                Hash::Sha512 => &s::RSA_PSS_2048_8192_SHA512,
            };
            Ok(s::UnparsedPublicKey::new(algorithm, der).verify(message, signature).is_ok())
        }
        _ => Err(crate::i18n::tr("a key that doesn't fit the signature's algorithm").to_string()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Ecdsa(Hash),
    Ed25519,
    RsaPkcs1(Hash),
    RsaPss(Hash),
}

/// The method a COSE algorithm number names.
fn cose_method(alg: i128) -> Option<Method> {
    Some(match alg {
        -7 => Method::Ecdsa(Hash::Sha256),
        -35 => Method::Ecdsa(Hash::Sha384),
        -36 => Method::Ecdsa(Hash::Sha512),
        -37 => Method::RsaPss(Hash::Sha256),
        -38 => Method::RsaPss(Hash::Sha384),
        -39 => Method::RsaPss(Hash::Sha512),
        -8 => Method::Ed25519,
        _ => return None,
    })
}

/// The method a certificate's signature algorithm names.
fn cert_method(oid: &[u8], params: &[u8]) -> Option<Method> {
    const ECDSA: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03];
    const RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01];
    let hash_of = |n: u8| match n {
        2 | 0x0B => Some(Hash::Sha256),
        3 | 0x0C => Some(Hash::Sha384),
        4 | 0x0D => Some(Hash::Sha512),
        _ => None,
    };
    if let Some(last) = oid.strip_prefix(ECDSA).and_then(|r| r.first()).filter(|_| oid.len() == ECDSA.len() + 1) {
        return hash_of(*last).map(Method::Ecdsa);
    }
    if oid == OID_ED25519 {
        return Some(Method::Ed25519);
    }
    if let Some(last) = oid.strip_prefix(RSA).and_then(|r| r.first()).filter(|_| oid.len() == RSA.len() + 1) {
        if *last == 0x0A {
            // RSASSA-PSS: the hash is named inside its parameters (SHA-256, -384 or -512's OID).
            let named = |n: u8| params.windows(11).any(|w| w[..9] == [0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04] && w[9] == 0x02 && w[10] == n);
            return [(1, Hash::Sha256), (2, Hash::Sha384), (3, Hash::Sha512)].into_iter().find(|(n, _)| named(*n)).map(|(_, h)| Method::RsaPss(h));
        }
        return hash_of(*last).filter(|_| (0x0B..=0x0D).contains(last)).map(Method::RsaPkcs1);
    }
    None
}

/// CBOR's header for a byte string or array of this size.
fn cbor_head(major: u8, len: usize) -> Vec<u8> {
    let m = major << 5;
    match len {
        0..=23 => vec![m | len as u8],
        24..=255 => vec![m | 24, len as u8],
        256..=65535 => vec![m | 25, (len >> 8) as u8, len as u8],
        _ => {
            let mut v = vec![m | 26];
            v.extend((len as u32).to_be_bytes());
            v
        }
    }
}

/// What COSE_Sign1 signs: ["Signature1", protected, external data (none), payload], as CBOR.
fn to_be_signed(protected: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x84, 0x6A];
    out.extend(b"Signature1");
    out.extend(cbor_head(2, protected.len()));
    out.extend(protected);
    out.push(0x40);
    out.extend(cbor_head(2, payload.len()));
    out.extend(payload);
    out
}

/// A header's value by its number (or, as some writers have it, its name).
fn cose_find(m: &V, key: i128) -> Option<V> {
    let name = match key {
        1 => "alg",
        33 => "x5chain",
        _ => "",
    };
    match m {
        V::Map(entries) => entries.iter().find(|(k, _)| matches!(k, V::Int(i) if *i == key) || matches!(k, V::Text(t) if t == name)).map(|(_, v)| v.clone()),
        _ => None,
    }
}

/// Checks the signature of a claim: `sig` is the claim signature's COSE_Sign1 as read, `claim` the claim's bytes.
pub fn verify(sig: &V, claim: &[u8]) -> Verdict {
    let unchecked = |why: String| Verdict { signature: Signature::Unchecked(why), chain: Chain::None };
    let arr = match sig {
        V::Tag(_, inner) => match &**inner {
            V::Arr(a) => a,
            _ => return unchecked(crate::i18n::tr("the signature isn't a COSE_Sign1").to_string()),
        },
        V::Arr(a) => a,
        _ => return unchecked(crate::i18n::tr("the signature isn't a COSE_Sign1").to_string()),
    };
    let (Some(V::Bytes(protected)), Some(unprotected), Some(V::Bytes(signature))) = (arr.first(), arr.get(1), arr.get(3)) else {
        return unchecked(crate::i18n::tr("the signature isn't a COSE_Sign1").to_string());
    };
    let header = cbor(protected);
    let alg = header.as_ref().and_then(|h| cose_find(h, 1)).and_then(|v| if let V::Int(i) = v { Some(i) } else { None });
    let chain_value = cose_find(unprotected, 33).or_else(|| header.as_ref().and_then(|h| cose_find(h, 33)));
    let certs: Vec<Vec<u8>> = match chain_value {
        Some(V::Bytes(b)) => vec![b],
        Some(V::Arr(a)) => a.into_iter().filter_map(|v| if let V::Bytes(b) = v { Some(b) } else { None }).collect(),
        _ => Vec::new(),
    };
    let parsed: Vec<Option<Cert>> = certs.iter().map(|c| parse_cert(c)).collect();
    let chain = check_chain(&parsed);
    let Some(alg) = alg else { return Verdict { signature: Signature::Unchecked(crate::i18n::tr("it names no signature algorithm").to_string()), chain } };
    let Some(method) = cose_method(alg) else {
        return Verdict { signature: Signature::Unchecked(crate::i18n::tf!("signature algorithm {alg} isn't one this can check")), chain };
    };
    let Some(Some(leaf)) = parsed.first() else {
        return Verdict { signature: Signature::Unchecked(crate::i18n::tr("there's no readable signing certificate to take the key from").to_string()), chain };
    };
    let Some(key) = &leaf.key else {
        return Verdict { signature: Signature::Unchecked(crate::i18n::tr("the signing certificate's key is of a kind this can't read").to_string()), chain };
    };
    let message = to_be_signed(protected, claim);
    let signature = match check(key, method, true, &message, signature) {
        Ok(true) => Signature::Valid,
        Ok(false) => Signature::Invalid,
        Err(why) => Signature::Unchecked(why),
    };
    Verdict { signature, chain }
}

fn check_chain(certs: &[Option<Cert>]) -> Chain {
    if certs.is_empty() {
        return Chain::None;
    }
    let mut readable = Vec::new();
    for c in certs {
        match c {
            Some(c) => readable.push(c),
            None => return Chain::Unchecked(crate::i18n::tr("a certificate in the chain can't be read").to_string()),
        }
    }
    for (i, pair) in readable.windows(2).enumerate() {
        match check_link(pair[0], pair[1]) {
            Ok(true) => {}
            Ok(false) => return Chain::Broken { at: i + 1 },
            Err(why) => return Chain::Unchecked(why),
        }
    }
    let last = readable[readable.len() - 1];
    if last.issuer == last.subject {
        return match check_link(last, last) {
            Ok(true) => Chain::Complete { certificates: readable.len(), root: name_in(last.subject) },
            Ok(false) => Chain::Broken { at: readable.len() },
            Err(why) => Chain::Unchecked(why),
        };
    }
    Chain::Open { certificates: readable.len(), issuer: name_in(last.issuer) }
}

/// Whether `cert` was signed with `above`'s key.
fn check_link(cert: &Cert, above: &Cert) -> Result<bool, String> {
    let method = cert_method(cert.sig_oid, cert.sig_params).ok_or_else(|| crate::i18n::tr("a certificate is signed in a way this can't check").to_string())?;
    let key = above.key.as_ref().ok_or_else(|| crate::i18n::tr("a certificate's key is of a kind this can't read").to_string())?;
    check(key, method, false, cert.tbs, cert.signature)
}

/// The signer's name, from the first certificate.
pub fn signer_name(sig: &V) -> String {
    let arr = match sig {
        V::Tag(_, inner) => match &**inner {
            V::Arr(a) => a,
            _ => return String::new(),
        },
        V::Arr(a) => a,
        _ => return String::new(),
    };
    let Some(unprotected) = arr.get(1) else { return String::new() };
    let first = match cose_find(unprotected, 33) {
        Some(V::Bytes(b)) => Some(b),
        Some(V::Arr(a)) => a.into_iter().find_map(|v| if let V::Bytes(b) = v { Some(b) } else { None }),
        _ => None,
    };
    first.as_deref().and_then(parse_cert).map(|c| name_in(c.subject)).unwrap_or_default()
}

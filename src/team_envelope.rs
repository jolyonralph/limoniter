//! Envelopes: how every team message travels. The action is turned into JSON and encrypted with the team's content key
//! (AES-256-GCM, a fresh nonce each time, the header as associated data); the header (version, team, sender, sequence
//! number, time), the nonce and the ciphertext are then signed with the sender's Ed25519 key. An envelope is plain
//! ASCII JSON, so it can sit in a Git tree, a relay's mailbox or a packet alike.
//!
//! Opening one checks it the other way round. What doesn't check out is refused with a reason, which the engine drops
//! silently and counts for the panel.

use crate::conversions::{base64_decode, base64_encode};
use crate::team::Action;
use crate::team_keys::{ContentKey, Identity, canonical, verify};
use crate::team_roster::{Entry, Roster};
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;
/// The largest envelope read: a 50 MB parcel (`team_link::BIG_PARCEL`), in Base64 twice over (once in the action,
/// once more sealed), and room for the rest.
pub const MAX_LEN: usize = 96 * 1024 * 1024;
/// The largest envelope Git carries: a 2 MB parcel the same way. Bigger ones go only by the relay or directly.
pub const GIT_MAX_LEN: usize = 3 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u32,
    pub team: String,
    pub from: String,
    pub seq: u64,
    /// When it was sent, in milliseconds since 1970, by the sender's clock.
    pub time: u64,
    pub nonce: String,
    pub body: String,
    pub sig: String,
}

/// What's inside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Body {
    Act(Action),
    /// Someone joining with an invite: their roster entry, holding the invite's token and its ticket.
    Join(Entry),
}

/// Why an envelope was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Malformed,
    OtherTeam,
    /// From someone outside the team, and not a join.
    NotMember,
    BadSignature,
    /// Not encrypted with this team's key (or changed after it was).
    Undecryptable,
    /// A sequence number no higher than the last seen from that sender.
    Replayed,
    /// A join the roster wouldn't take: a used or forged invite.
    Join(crate::team_roster::Refused),
    /// Found in a place belonging to someone other than its sender.
    WrongPlace,
}

/// An envelope that checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub from: String,
    pub seq: u64,
    pub time: u64,
    pub body: Body,
}

fn header(team: &str, from: &str, seq: u64, time: u64) -> Vec<u8> {
    canonical(&["limoniter-team envelope", &VERSION.to_string(), team, from, &seq.to_string(), &time.to_string()])
}

fn signed_bytes(header: &[u8], nonce: &[u8], body: &[u8]) -> Vec<u8> {
    [header, nonce, body].concat()
}

/// Seals a body from me as envelope JSON.
pub fn seal(team: &str, me: &Identity, key: &ContentKey, seq: u64, time: u64, body: &Body) -> Result<String, String> {
    let from = me.id();
    let header = header(team, &from, seq, time);
    let plain = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    let (nonce, sealed) = key.seal(&header, &plain)?;
    let sig = me.sign(&signed_bytes(&header, &nonce, &sealed));
    let envelope = Envelope { v: VERSION, team: team.to_string(), from, seq, time, nonce: base64_encode(&nonce, false), body: base64_encode(&sealed, false), sig: base64_encode(&sig, false) };
    serde_json::to_string(&envelope).map_err(|e| e.to_string())
}

/// Opens envelope JSON for `team`, checking the signature against the roster (or, for a join, against the joiner's
/// own key). Sequence numbers and the join's invite are for the engine to check, which knows what it has seen.
pub fn open(text: &[u8], team: &str, key: &ContentKey, roster: &Roster) -> Result<Opened, Refusal> {
    if text.len() > MAX_LEN {
        return Err(Refusal::Malformed);
    }
    let envelope: Envelope = serde_json::from_slice(text).map_err(|_| Refusal::Malformed)?;
    if envelope.v != VERSION {
        return Err(Refusal::Malformed);
    }
    if envelope.team != team {
        return Err(Refusal::OtherTeam);
    }
    let decode = |text: &str| base64_decode(text).map_err(|_| Refusal::Malformed);
    let (nonce, sealed, sig) = (decode(&envelope.nonce)?, decode(&envelope.body)?, decode(&envelope.sig)?);
    let header = header(team, &envelope.from, envelope.seq, envelope.time);
    let signed = signed_bytes(&header, &nonce, &sealed);
    let member_key = roster.key_of(&envelope.from);
    if let Some(public_key) = &member_key
        && !verify(public_key, &signed, &sig)
    {
        return Err(Refusal::BadSignature);
    }
    let plain = key.open(&header, &nonce, &sealed).ok_or(Refusal::Undecryptable)?;
    let body: Body = serde_json::from_slice(&plain).map_err(|_| Refusal::Malformed)?;
    if member_key.is_none() {
        // Only a join may come from outside the roster, signed with the key it brings, for the id it claims.
        let Body::Join(entry) = &body else { return Err(Refusal::NotMember) };
        if entry.id != envelope.from {
            return Err(Refusal::NotMember);
        }
        if !verify(&entry.public_key(), &signed, &sig) {
            return Err(Refusal::BadSignature);
        }
    }
    Ok(Opened { from: envelope.from, seq: envelope.seq, time: envelope.time, body })
}

/// The sender, sequence number and time an envelope says it has, unchecked: for sorting before opening.
pub fn peek(text: &[u8]) -> Option<(String, u64, u64)> {
    #[derive(Deserialize)]
    struct Header {
        from: String,
        seq: u64,
        time: u64,
    }
    let header: Header = serde_json::from_slice(text).ok()?;
    Some((header.from, header.seq, header.time))
}

/// Bytes in JSON as Base64 rather than a list of numbers, for parcels.
pub mod base64_bytes {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&crate::conversions::base64_encode(bytes, false))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        crate::conversions::base64_decode(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::{NewMember, ParcelKind};
    use crate::team_roster::ticket;

    const TEAM: &str = "a1b2c3d4e5f60718";

    fn person(name: &str) -> NewMember {
        NewMember { name: name.into(), colour: 0xcc6633, utc_offset: 0 }
    }

    fn setup() -> (Identity, ContentKey, Roster) {
        let me = Identity::generate().unwrap();
        let roster = Roster::founded(TEAM, Entry::signed(TEAM, &me, &person("Jolyon"), None));
        (me, ContentKey::generate().unwrap(), roster)
    }

    #[test]
    fn an_envelope_opens_for_the_team_and_keeps_its_parcel_bytes() {
        let (me, key, roster) = setup();
        let body = Body::Act(Action::Send { to: None, kind: ParcelKind::File, name: "a.bin".into(), path: None, bytes: vec![0, 1, 2, 255] });
        let text = seal(TEAM, &me, &key, 7, 1_000, &body).unwrap();
        assert!(text.is_ascii() && !text.contains("AAEC/w=="), "the parcel is inside the ciphertext");
        let opened = open(text.as_bytes(), TEAM, &key, &roster).unwrap();
        assert_eq!((opened.from, opened.seq, opened.time, opened.body), (me.id(), 7, 1_000, body));
        assert_eq!(peek(text.as_bytes()), Some((me.id(), 7, 1_000)));
    }

    #[test]
    fn tampered_foreign_and_outside_envelopes_are_refused() {
        let (me, key, roster) = setup();
        let body = Body::Act(Action::Unflag { path: "src/a.rs".into() });
        let text = seal(TEAM, &me, &key, 1, 5, &body).unwrap();
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();

        // A later sequence number written in: the signature no longer matches.
        envelope.seq = 99;
        assert_eq!(open(&serde_json::to_vec(&envelope).unwrap(), TEAM, &key, &roster), Err(Refusal::BadSignature));
        envelope.seq = 1;
        // One letter of the ciphertext changed.
        let mut flipped = envelope.clone();
        flipped.body = format!("{}{}", if flipped.body.starts_with('A') { "B" } else { "A" }, &flipped.body[1..]);
        assert_eq!(open(&serde_json::to_vec(&flipped).unwrap(), TEAM, &key, &roster), Err(Refusal::BadSignature));
        // Another team's envelope, and one of ours with another key.
        assert_eq!(open(seal("ffffffffffffffff", &me, &key, 1, 5, &body).unwrap().as_bytes(), TEAM, &key, &roster), Err(Refusal::OtherTeam));
        assert_eq!(open(seal(TEAM, &me, &ContentKey::generate().unwrap(), 1, 5, &body).unwrap().as_bytes(), TEAM, &key, &roster), Err(Refusal::Undecryptable));
        // Someone outside the roster, even with the key, can only knock with a join.
        let stranger = Identity::generate().unwrap();
        assert_eq!(open(seal(TEAM, &stranger, &key, 1, 5, &body).unwrap().as_bytes(), TEAM, &key, &roster), Err(Refusal::NotMember));
        let entry = Entry::signed(TEAM, &stranger, &person("Pavel"), Some((&me.id(), "t", &ticket(TEAM, &me, "t"))));
        let join = open(seal(TEAM, &stranger, &key, 1, 5, &Body::Join(entry.clone())).unwrap().as_bytes(), TEAM, &key, &roster).unwrap();
        assert_eq!(join.body, Body::Join(entry.clone()));
        // A join signed by someone else than the one it's for.
        let impostor = Identity::generate().unwrap();
        let mut sealed: Envelope = serde_json::from_str(&seal(TEAM, &impostor, &key, 1, 5, &Body::Join(entry)).unwrap()).unwrap();
        sealed.from = stranger.id();
        assert!(open(&serde_json::to_vec(&sealed).unwrap(), TEAM, &key, &roster).is_err());
        assert_eq!(open(b"{not json", TEAM, &key, &roster), Err(Refusal::Malformed));
    }
}

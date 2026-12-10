//! Invite codes: `limoniter-team:` and Base64 (URL-safe) of a small JSON object holding the team's id and name, its
//! content key, the inviter's id and public key, the roster, the Git remote's address, the team's relay's address (if
//! it has one: never anyone's pass for it), and a one-time token with the inviter's signature of it. A code is a
//! secret: whoever has it can read everything the team sends, and can join once.

use crate::conversions::{base64_decode, base64_encode};
use crate::spotify_auth::base64url;
use crate::team_keys::{ContentKey, Identity, is_id, random};
use crate::team_roster::{Entry, Roster, ticket};
use serde::{Deserialize, Serialize};

pub const PREFIX: &str = "limoniter-team:";

#[derive(Serialize, Deserialize)]
struct Code {
    v: u32,
    team: String,
    name: String,
    key: String,
    inviter: String,
    inviter_key: String,
    roster: Vec<Entry>,
    remote: String,
    token: String,
    ticket: String,
    #[serde(default, rename = "for")]
    for_name: String,
    /// The team's relay, `limoniter-relay://HOST:PORT/?fp=…`, without a pass.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    relay: String,
}

/// An invite, read and checked.
#[derive(Debug)]
pub struct Invite {
    pub team: String,
    pub name: String,
    pub key: ContentKey,
    pub inviter: String,
    pub roster: Roster,
    pub remote: String,
    pub token: String,
    pub ticket: String,
    /// Who the inviter had in mind, as a suggestion for the name to join under.
    pub for_name: String,
    /// The team's relay's address, for the person joining to use with a pass of their own.
    pub relay: Option<String>,
}

/// A new invite code for `for_name`, from `inviter`, who must be in `roster`.
pub fn make(team: &str, name: &str, key: &ContentKey, inviter: &Identity, roster: &Roster, remote: &str, relay: Option<&str>, for_name: &str) -> Result<String, String> {
    // Only ever the address: a pass that came this far by mistake stays behind.
    let relay = relay.and_then(|text| crate::team_relay::RelayAddress::parse(text).ok()).map(|a| a.to_text()).unwrap_or_default();
    let token = base64url(&random(18)?);
    let code = Code {
        v: 1,
        team: team.to_string(),
        name: name.to_string(),
        key: base64_encode(key.bytes(), false),
        inviter: inviter.id(),
        inviter_key: base64_encode(inviter.public_key(), false),
        roster: roster.list(),
        remote: without_password(remote),
        ticket: ticket(team, inviter, &token),
        token,
        for_name: for_name.to_string(),
        relay,
    };
    let json = serde_json::to_vec(&code).map_err(|e| e.to_string())?;
    Ok(format!("{PREFIX}{}", base64url(&json)))
}

/// Reads an invite code as pasted (spaces and line breaks are passed over) and checks it hangs together.
pub fn read(code: &str) -> Result<Invite, String> {
    let not_one = || crate::i18n::tr("That isn't a Limoniter team invite. An invite starts with \u{201C}limoniter-team:\u{201D}.").to_string();
    let damaged = || crate::i18n::tr("That invite is damaged or cut short. Ask for it again, and copy all of it.").to_string();
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let rest = compact.strip_prefix(PREFIX).ok_or_else(not_one)?;
    let json = base64_decode(rest).map_err(|_| damaged())?;
    let code: Code = serde_json::from_slice(&json).map_err(|_| damaged())?;
    if code.v != 1 {
        return Err(crate::i18n::tr("That invite was made by a newer Limoniter. Update this one to join.").to_string());
    }
    let key = ContentKey::from_bytes(&base64_decode(&code.key).map_err(|_| damaged())?).map_err(|_| damaged())?;
    if !is_id(&code.team) {
        return Err(damaged());
    }
    let roster = Roster::checked(&code.team, code.roster);
    let inviter_in = roster.get(&code.inviter).is_some_and(|e| e.key == code.inviter_key);
    if !inviter_in || !roster.ticket_is_good(&code.inviter, &code.token, &code.ticket) {
        return Err(crate::i18n::tr("That invite doesn't check out: it may have been changed. Ask for a new one.").to_string());
    }
    if roster.used_by(&code.token).is_some() {
        return Err(crate::i18n::tr("That invite has been used already. Ask for a new one.").to_string());
    }
    let relay = Some(code.relay).filter(|r| !r.is_empty());
    Ok(Invite { team: code.team, name: code.name, key, inviter: code.inviter, roster, remote: code.remote, token: code.token, ticket: code.ticket, for_name: code.for_name, relay })
}

/// The team's relay an invite code names, as "host:port", without checking the rest of the code: for the box that
/// joins, which asks for a pass when there's a relay.
pub fn relay_of(code: &str) -> Option<String> {
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let json = base64_decode(compact.strip_prefix(PREFIX)?).ok()?;
    let code: Code = serde_json::from_slice(&json).ok()?;
    crate::team_relay::RelayAddress::parse(&code.relay).ok().map(|a| a.shown())
}

/// A remote's address without a password (or, for web addresses, a user name) in it, which mustn't travel in an
/// invite: the others sign in to the host their own way.
pub fn without_password(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    let Some((user, host)) = authority.rsplit_once('@') else { return url.to_string() };
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let user = user.split(':').next().unwrap_or("");
    if web || user.is_empty() { format!("{scheme}://{host}{path}") } else { format!("{scheme}://{user}@{host}{path}") }
}

/// Two remote addresses that reach the same repository, however each person writes theirs: SSH or HTTPS, with or
/// without `.git` or a user name.
pub fn same_repository(a: &str, b: &str) -> bool {
    fn key(url: &str) -> String {
        let url = url.trim().trim_end_matches('/');
        let url = url.strip_suffix(".git").unwrap_or(url);
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let rest = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
        // `host:path` (scp-like SSH) and `host/path` are the same place; a port number isn't part of the place.
        let (host, path) = match (rest.find(':'), rest.find('/')) {
            (Some(colon), Some(slash)) if colon < slash => {
                let between = &rest[colon + 1..slash];
                let port = !between.is_empty() && between.bytes().all(|b| b.is_ascii_digit());
                (&rest[..colon], if port { &rest[slash + 1..] } else { &rest[colon + 1..] })
            }
            (Some(colon), None) => (&rest[..colon], &rest[colon + 1..]),
            (_, Some(slash)) => (&rest[..slash], &rest[slash + 1..]),
            _ => (rest, ""),
        };
        format!("{}/{}", host.to_ascii_lowercase(), path.trim_start_matches('/'))
    }
    a.trim() == b.trim() || key(a) == key(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::NewMember;

    #[test]
    fn an_invite_reads_back_checked_and_refuses_changes() {
        let team = "0123456789abcdef";
        let maker = Identity::generate().unwrap();
        let roster = Roster::founded(team, Entry::signed(team, &maker, &NewMember { name: "Jolyon".into(), colour: 1, utc_offset: 0 }, None));
        let key = ContentKey::generate().unwrap();
        let code = make(team, "Limoniter", &key, &maker, &roster, "https://jolyon:secret@example.com/team/repo.git", Some("limoniter-relay://relay.example.com:7457/?pass=sneaky&fp=4f1a00000000000000000000000000000000000000000000000000000000009c"), "Pavel").unwrap();
        assert!(code.starts_with(PREFIX));
        let spaced = format!("  {}\n{}  ", &code[..40], &code[40..]);
        let invite = read(&spaced).unwrap();
        assert_eq!((invite.team.as_str(), invite.name.as_str(), invite.for_name.as_str()), (team, "Limoniter", "Pavel"));
        assert!(invite.key == key);
        assert_eq!(invite.remote, "https://example.com/team/repo.git", "no password travels");
        assert_eq!(invite.relay.as_deref(), Some("limoniter-relay://relay.example.com:7457/?fp=4f1a00000000000000000000000000000000000000000000000000000000009c"), "the relay's address travels, never a pass");
        assert!(!String::from_utf8(base64_decode(code.strip_prefix(PREFIX).unwrap()).unwrap()).unwrap().contains("sneaky"));
        assert_eq!(relay_of(&code).as_deref(), Some("relay.example.com:7457"));
        assert_eq!(invite.roster, roster);

        // A token changed by hand no longer matches the inviter's signature of it.
        let json = base64_decode(code.strip_prefix(PREFIX).unwrap()).unwrap();
        let mut value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        value["token"] = "chosen".into();
        let changed = format!("{PREFIX}{}", base64url(&serde_json::to_vec(&value).unwrap()));
        assert!(read(&changed).is_err());
        assert!(read("limoniter-team:@@@").is_err());
        assert!(read("hello").is_err());
    }

    #[test]
    fn remote_addresses_are_matched_however_they_are_written() {
        assert!(same_repository("git@github.com:me/repo.git", "https://github.com/me/repo"));
        assert!(same_repository("ssh://git@github.com:22/me/repo.git", "https://GitHub.com/me/repo/"));
        assert!(!same_repository("git@github.com:me/repo.git", "git@github.com:me/other.git"));
        assert!(same_repository("/srv/git/repo.git", "/srv/git/repo.git"));
        assert_eq!(without_password("ssh://git:pw@host/x"), "ssh://git@host/x");
        assert_eq!(without_password("git@host:x"), "git@host:x");
    }
}

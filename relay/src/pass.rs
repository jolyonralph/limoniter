//! Relay passes: one for each person, which lets their Limoniter use this relay (but read nothing: the team's key is
//! theirs alone).
//!
//! A pass is given as a link, `limoniter-relay://HOST[:PORT]/?pass=PASS[&fp=SHA256HEX]`, where `fp` is the
//! self-signed certificate's fingerprint for Limoniter to check, when there's no domain. The relay keeps only each
//! pass's SHA-256 (in `passes.json`, readable by the relay alone), so the pass itself is shown once, when it's made.
//! A pass is 24 random bytes: far too many to guess, so a plain hash keeps it as safe as a slow one would.
//!
//! Each pass is bound, the first time it posts in a team, to the member it posts as there (`bindings.json`, which the
//! server alone writes): from then on it can't post as anyone else in that team, and nobody else can post as them.

use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SCHEME: &str = "limoniter-relay://";

/// A pass as a link: where the relay is, the pass, and the certificate's fingerprint when it's self-signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassLink {
    pub host: String,
    pub port: u16,
    pub pass: String,
    /// The SHA-256 of the certificate's DER, in lowercase hex, which Limoniter pins instead of asking the web's
    /// authorities.
    pub fp: Option<String>,
}

impl PassLink {
    pub fn parse(text: &str) -> Result<PassLink, String> {
        let text = text.trim();
        let rest = text
            .get(..SCHEME.len())
            .filter(|s| s.eq_ignore_ascii_case(SCHEME))
            .map(|_| &text[SCHEME.len()..])
            .ok_or("A relay pass starts with limoniter-relay://")?;
        let (authority, query) = match rest.find(['/', '?']) {
            Some(i) => (&rest[..i], rest[i..].trim_start_matches('/').trim_start_matches('?')),
            None => (rest, ""),
        };
        let (host, port) = split_host_port(authority)?;
        let mut pass = None;
        let mut fp = None;
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "pass" => pass = Some(percent_decode(value)),
                "fp" => fp = Some(percent_decode(value).replace(':', "").to_ascii_lowercase()),
                _ => {}
            }
        }
        let pass = pass.filter(|p| !p.is_empty()).ok_or("The link has no pass in it.")?;
        if !pass.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Err("The pass in the link has letters a pass never has: it may have been cut short or changed.".into());
        }
        if let Some(fp) = &fp
            && (fp.len() != 64 || !fp.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("The certificate fingerprint in the link isn't a SHA-256 (64 hexadecimal digits).".into());
        }
        Ok(PassLink { host, port, pass, fp })
    }

    /// The relay's address for its API and for iroh: `https://HOST:PORT`.
    pub fn base_url(&self) -> String {
        format!("https://{}:{}", bracketed(&self.host), self.port)
    }
}

impl std::fmt::Display for PassLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{SCHEME}{}", bracketed(&self.host))?;
        if self.port != 443 {
            write!(f, ":{}", self.port)?;
        }
        write!(f, "/?pass={}", self.pass)?;
        if let Some(fp) = &self.fp {
            write!(f, "&fp={fp}")?;
        }
        Ok(())
    }
}

/// An IPv6 address in square brackets, as it goes before a port.
fn bracketed(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_string() }
}

fn split_host_port(authority: &str) -> Result<(String, u16), String> {
    let bad_port = || "The port in the link isn't a number from 1 to 65535.".to_string();
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or("The address in the link is missing its closing ].")?;
        (host.to_string(), after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_string(), Some(port)),
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() {
        return Err("The link has no address for the relay.".into());
    }
    let port = match port {
        Some(p) => p.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(bad_port)?,
        None => 443,
    };
    Ok((host, port))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(v) = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A new pass: 24 random bytes, as 32 web-safe characters.
pub fn new_pass() -> Result<String, String> {
    use ring::rand::SecureRandom;
    let mut bytes = [0u8; 24];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| "This computer couldn't make a random pass.".to_string())?;
    Ok(util::base64url(&bytes))
}

/// What's kept of a pass: its name, its hash, and when it was made and revoked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PassRecord {
    pub name: String,
    pub hash: String,
    pub made: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked: Option<u64>,
}

#[derive(Default, Serialize, Deserialize)]
struct PassesFile {
    passes: Vec<PassRecord>,
}

/// The passes, in `passes.json` in the relay's folder.
#[derive(Clone, Debug, Default)]
pub struct Passes {
    path: PathBuf,
    pub list: Vec<PassRecord>,
}

pub const PASSES_FILE: &str = "passes.json";

impl Passes {
    pub fn load(data: &Path) -> Result<Passes, String> {
        let path = data.join(PASSES_FILE);
        let list = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<PassesFile>(&text).map_err(|e| format!("The passes in {} can't be read: {e}", path.display()))?.passes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("The passes in {} can't be read: {e}", path.display())),
        };
        Ok(Passes { path, list })
    }

    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&PassesFile { passes: self.list.clone() }).unwrap_or_default();
        util::write_atomic(&self.path, text.as_bytes(), true).map_err(|e| format!("The passes couldn't be saved in {}: {e}", self.path.display()))
    }

    pub fn find_name(&self, name: &str) -> Option<&PassRecord> {
        self.list.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim()))
    }

    /// The pass's record, if it's one of these and hasn't been revoked.
    pub fn check(&self, pass: &str) -> Option<&PassRecord> {
        let hash = util::sha256_hex(pass.as_bytes());
        self.list.iter().find(|p| p.revoked.is_none() && p.hash == hash)
    }

    pub fn active(&self) -> impl Iterator<Item = &PassRecord> {
        self.list.iter().filter(|p| p.revoked.is_none())
    }

    /// Makes a pass for someone, replacing theirs if they had one (which then stops working), and gives it: it's
    /// kept only as its hash, so this is the one time it can be shown. Saved at once.
    pub fn make(&mut self, name: &str) -> Result<String, String> {
        let name = check_name(name)?;
        let pass = new_pass()?;
        let record = PassRecord { name: name.clone(), hash: util::sha256_hex(pass.as_bytes()), made: util::now(), revoked: None };
        match self.list.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&name)) {
            Some(old) => *old = record,
            None => self.list.push(record),
        }
        self.save()?;
        Ok(pass)
    }

    /// Stops someone's pass working (at once, on a running relay). Saved at once.
    pub fn revoke(&mut self, name: &str) -> Result<(), String> {
        let record = self.list.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("There's no pass for {}.", name.trim()))?;
        if record.revoked.is_some() {
            return Err(format!("{}'s pass was already revoked.", record.name));
        }
        record.revoked = Some(util::now());
        self.save()
    }
}

/// A person's name for their pass: any text without control characters, up to 64 letters.
pub fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the pass a name: whose it is, such as Jolyon.".into());
    }
    if name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err("A pass's name is up to 64 letters, on one line.".into());
    }
    Ok(name.to_string())
}

/// Which pass (by its name) posts as which member, in each team: `bindings.json`, written by the server alone.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bindings {
    #[serde(skip)]
    path: PathBuf,
    /// Team → member → the name of the pass bound to them.
    teams: BTreeMap<String, BTreeMap<String, String>>,
}

pub const BINDINGS_FILE: &str = "bindings.json";

/// Why a pass may not post as a member.
#[derive(Debug, PartialEq, Eq)]
pub enum NotYours {
    /// This pass already posts as someone else in this team.
    PassIsOther(String),
    /// Someone else's pass posts as this member.
    MemberIsOthers,
}

impl Bindings {
    pub fn load(data: &Path) -> Result<Bindings, String> {
        let path = data.join(BINDINGS_FILE);
        let mut bindings = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Bindings>(&text).map_err(|e| format!("{} can't be read: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Bindings::default(),
            Err(e) => return Err(format!("{} can't be read: {e}", path.display())),
        };
        bindings.path = path;
        Ok(bindings)
    }

    /// Checks that the pass named `name` may post as `member` in `team`, binding them if neither is bound yet
    /// there. Gives whether anything new was bound (and so wants saving).
    pub fn check_or_bind(&mut self, team: &str, member: &str, name: &str) -> Result<bool, NotYours> {
        let members = self.teams.entry(team.to_string()).or_default();
        if let Some(owner) = members.get(member) {
            return if owner.eq_ignore_ascii_case(name) { Ok(false) } else { Err(NotYours::MemberIsOthers) };
        }
        if let Some((other, _)) = members.iter().find(|(_, owner)| owner.eq_ignore_ascii_case(name)) {
            return Err(NotYours::PassIsOther(other.clone()));
        }
        members.insert(member.to_string(), name.to_string());
        Ok(true)
    }

    pub fn forget_team(&mut self, team: &str) -> bool {
        self.teams.remove(team).is_some()
    }

    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).unwrap_or_default();
        util::write_atomic(&self.path, text.as_bytes(), true).map_err(|e| format!("{} couldn't be saved: {e}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-relay-pass-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_pass_link_is_parsed_and_printed() {
        let fp = "4f1a".repeat(16);
        let text = format!("limoniter-relay://203.0.113.7:7457/?pass=k7Qx_9-abc&fp={fp}");
        let link = PassLink::parse(&text).unwrap();
        assert_eq!(link, PassLink { host: "203.0.113.7".into(), port: 7457, pass: "k7Qx_9-abc".into(), fp: Some(fp.clone()) });
        assert_eq!(link.to_string(), text);
        assert_eq!(link.base_url(), "https://203.0.113.7:7457");
        // The default port is 443, and is left out when printed; the fingerprint is optional.
        let link = PassLink::parse("LIMONITER-RELAY://relay.example.com/?pass=abc").unwrap();
        assert_eq!((link.host.as_str(), link.port, link.fp.as_deref()), ("relay.example.com", 443, None));
        assert_eq!(link.to_string(), "limoniter-relay://relay.example.com/?pass=abc");
        // IPv6 in brackets, the query without a slash, a fingerprint with colons and capitals, and other keys.
        let colons = fp.to_uppercase().as_bytes().chunks(2).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(":");
        let link = PassLink::parse(&format!("limoniter-relay://[2001:db8::1]:8443?x=1&pass=p&fp={colons}")).unwrap();
        assert_eq!((link.host.as_str(), link.port, link.fp.as_deref()), ("2001:db8::1", 8443, Some(fp.as_str())));
        assert_eq!(link.to_string(), format!("limoniter-relay://[2001:db8::1]:8443/?pass=p&fp={fp}"));
        assert_eq!(link.base_url(), "https://[2001:db8::1]:8443");
    }

    #[test]
    fn a_broken_pass_link_says_why() {
        for (text, why) in [
            ("https://203.0.113.7/?pass=x", "starts with"),
            ("limoniter-relay://203.0.113.7/", "no pass"),
            ("limoniter-relay://203.0.113.7:99999/?pass=x", "port"),
            ("limoniter-relay://:7457/?pass=x", "no address"),
            ("limoniter-relay://h/?pass=x&fp=abc", "fingerprint"),
            ("limoniter-relay://h/?pass=a%20b", "cut short"),
        ] {
            let error = PassLink::parse(text).unwrap_err();
            assert!(error.contains(why), "{text}: {error}");
        }
    }

    #[test]
    fn passes_are_kept_hashed_and_can_be_revoked() {
        let dir = temp("passes");
        let mut passes = Passes::load(&dir).unwrap();
        let jolyon = passes.make("Jolyon").unwrap();
        let pavel = passes.make("Pavel").unwrap();
        assert_eq!(jolyon.len(), 32);
        assert_ne!(jolyon, pavel);
        let text = std::fs::read_to_string(dir.join(PASSES_FILE)).unwrap();
        assert!(!text.contains(&jolyon) && text.contains(&util::sha256_hex(jolyon.as_bytes())), "only the hash is kept");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(PASSES_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let mut passes = Passes::load(&dir).unwrap();
        assert_eq!(passes.check(&jolyon).map(|p| p.name.as_str()), Some("Jolyon"));
        assert!(passes.check("not a pass").is_none());
        passes.revoke("jolyon").unwrap();
        assert!(passes.check(&jolyon).is_none(), "revoked");
        assert!(passes.revoke("Jolyon").unwrap_err().contains("already"));
        assert!(passes.revoke("Nobody").unwrap_err().contains("no pass"));
        // A new pass for the same person replaces the old one.
        let again = passes.make("JOLYON").unwrap();
        let passes = Passes::load(&dir).unwrap();
        assert_eq!(passes.list.len(), 2);
        assert!(passes.check(&again).is_some() && passes.check(&jolyon).is_none());
        assert!(check_name("").is_err() && check_name("a\nb").is_err() && check_name(&"x".repeat(65)).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pass_is_bound_to_one_member_in_each_team() {
        let dir = temp("bindings");
        let mut bindings = Bindings::load(&dir).unwrap();
        assert_eq!(bindings.check_or_bind("team1", "aaaa", "Jolyon"), Ok(true));
        assert_eq!(bindings.check_or_bind("team1", "aaaa", "Jolyon"), Ok(false));
        assert_eq!(bindings.check_or_bind("team1", "bbbb", "Jolyon"), Err(NotYours::PassIsOther("aaaa".into())));
        assert_eq!(bindings.check_or_bind("team1", "aaaa", "Pavel"), Err(NotYours::MemberIsOthers));
        assert_eq!(bindings.check_or_bind("team1", "bbbb", "Pavel"), Ok(true));
        // Another team is bound afresh.
        assert_eq!(bindings.check_or_bind("team2", "cccc", "Jolyon"), Ok(true));
        bindings.save().unwrap();
        let mut bindings = Bindings::load(&dir).unwrap();
        assert_eq!(bindings.check_or_bind("team1", "aaaa", "Pavel"), Err(NotYours::MemberIsOthers), "kept");
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! The relay's settings: `/etc/limoniter-relay/config.toml` on a server, made by the installer (through
//! `limoniter-relay setup`), with each line explained, so it can be changed by hand. In a container, settings can also
//! come from the environment (`LIMONITER_RELAY_ADDRESS` and the rest), which win over the file.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The port it's on when there's no domain: one that's rarely used by anything else. 7457 spells "RLAY" on a phone.
pub const DEFAULT_PORT: u16 = 7457;
/// iroh's own port for QUIC address discovery, which iroh's Limoniter side asks on unless told otherwise.
pub const DEFAULT_QUIC_PORT: u16 = 7842;
/// Where the program looks for its settings, unless told otherwise.
pub const DEFAULT_CONFIG: &str = "/etc/limoniter-relay/config.toml";
pub const DEFAULT_DATA: &str = "/var/lib/limoniter-relay";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The name or address people reach the relay by, which goes in each pass. With a domain, the domain.
    pub address: String,
    /// The TCP port for the mailbox and the iroh relay, both with TLS.
    pub port: u16,
    /// Which of this computer's addresses to listen on: empty for all of them.
    pub listen: String,
    /// The UDP port for iroh's address discovery; 0 for none.
    pub quic_port: u16,
    /// A domain name for a Let's Encrypt certificate; empty for a self-signed one, whose fingerprint goes in each
    /// pass so Limoniter can check it.
    pub domain: String,
    /// An e-mail address Let's Encrypt may write to about the certificate (optional).
    pub contact: String,
    /// Let's Encrypt's staging service, for trying things without its limits (its certificates aren't trusted).
    pub staging: bool,
    /// Where the passes, the mailbox and the certificate are kept.
    pub data: PathBuf,
    /// The largest envelope, in bytes.
    pub envelope_limit: u64,
    /// How much each pass may have waiting in the mailbox, in bytes; its oldest envelopes go first to make room.
    pub pass_limit: u64,
    /// How long envelopes are kept, in days.
    pub days: u64,
    /// How long a team with nothing new is kept (its members' joins with it), in days.
    pub team_days: u64,
    /// Whether the program prints its address and a first pass the first time it starts with no passes at all (in
    /// a container, where that's the only place to see them). Off for the installed service, whose log is kept.
    pub first_start_summary: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            address: String::new(),
            port: DEFAULT_PORT,
            listen: String::new(),
            quic_port: DEFAULT_QUIC_PORT,
            domain: String::new(),
            contact: String::new(),
            staging: false,
            data: PathBuf::from(DEFAULT_DATA),
            envelope_limit: 16 * 1024 * 1024,
            pass_limit: 256 * 1024 * 1024,
            days: 14,
            team_days: 60,
            first_start_summary: false,
        }
    }
}

impl Settings {
    /// Reads the settings file (none is the same as an empty one), then the environment's.
    pub fn load(path: &Path) -> Result<Settings, String> {
        let mut settings = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("The settings in {} can't be read: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(e) => return Err(format!("The settings in {} can't be read: {e}", path.display())),
        };
        settings.from_environment(|name| std::env::var(name).ok());
        Ok(settings)
    }

    /// Settings given in the environment, as a container is given them.
    pub fn from_environment(&mut self, var: impl Fn(&str) -> Option<String>) {
        let text = |name: &str| var(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let number = |name: &str| text(name).and_then(|v| v.parse::<u64>().ok());
        if let Some(v) = text("LIMONITER_RELAY_ADDRESS") {
            self.address = v;
        }
        if let Some(v) = text("LIMONITER_RELAY_DOMAIN") {
            self.domain = v;
        }
        if let Some(v) = text("LIMONITER_RELAY_CONTACT") {
            self.contact = v;
        }
        if let Some(v) = text("LIMONITER_RELAY_DATA") {
            self.data = PathBuf::from(v);
        }
        if let Some(v) = number("LIMONITER_RELAY_PORT").and_then(|v| u16::try_from(v).ok()) {
            self.port = v;
        }
        if let Some(v) = number("LIMONITER_RELAY_QUIC_PORT").and_then(|v| u16::try_from(v).ok()) {
            self.quic_port = v;
        }
        if let Some(v) = text("LIMONITER_RELAY_FIRST_START_SUMMARY") {
            self.first_start_summary = matches!(v.as_str(), "1" | "true" | "yes");
        }
    }

    /// The name that goes in passes: the domain if there is one, else the address.
    pub fn public_host(&self) -> String {
        if self.domain.is_empty() { self.address.clone() } else { self.domain.clone() }
    }

    /// The relay's address with its domain, as iroh is given it (and as its newest protocol signs it).
    pub fn domain_relay_url(&self) -> String {
        if self.port == 443 { format!("https://{}", self.domain) } else { format!("https://{}:{}", self.domain, self.port) }
    }

    /// The settings file's text, each line explained.
    pub fn to_file_text(&self) -> String {
        let s = |v: &str| toml::Value::String(v.to_string()).to_string();
        format!(
            "# Limoniter team relay settings. After changing them: sudo systemctl restart limoniter-relay\n\
             \n\
             # The name or address people reach this relay by. It goes in each pass, so passes made before a change\n\
             # keep the old one (make them again with: sudo limoniter-relay pass NAME).\n\
             address = {address}\n\
             \n\
             # The TCP port for Limoniter's mailbox and the iroh relay, both with TLS.\n\
             port = {port}\n\
             \n\
             # Which of this server's addresses to listen on; empty for all of them.\n\
             listen = {listen}\n\
             \n\
             # The UDP port for iroh's address discovery, which helps members' computers reach each other directly.\n\
             # 0 turns it off.\n\
             quic_port = {quic_port}\n\
             \n\
             # A domain name pointing here, for a Let's Encrypt certificate (it needs port 443). Empty for a\n\
             # self-signed certificate, whose fingerprint goes in each pass so Limoniter can check it.\n\
             domain = {domain}\n\
             # An e-mail address Let's Encrypt may write to about the certificate (optional).\n\
             contact = {contact}\n\
             # Let's Encrypt's staging service, for trying things out (its certificates aren't trusted).\n\
             staging = {staging}\n\
             \n\
             # Where the passes, the mailbox and the certificate are kept.\n\
             data = {data}\n\
             \n\
             # The largest envelope, in bytes, and how much each pass may have waiting, in bytes (its oldest go first).\n\
             envelope_limit = {envelope_limit}\n\
             pass_limit = {pass_limit}\n\
             \n\
             # How long envelopes are kept, in days, and how long a team with nothing new is kept.\n\
             days = {days}\n\
             team_days = {team_days}\n\
             \n\
             # Print the address and a first pass when it first starts with no passes (for containers).\n\
             first_start_summary = {first}\n",
            address = s(&self.address),
            port = self.port,
            listen = s(&self.listen),
            quic_port = self.quic_port,
            domain = s(&self.domain),
            contact = s(&self.contact),
            staging = self.staging,
            data = s(&self.data.to_string_lossy()),
            envelope_limit = self.envelope_limit,
            pass_limit = self.pass_limit,
            days = self.days,
            team_days = self.team_days,
            first = self.first_start_summary,
        )
    }

    /// The name for Let's Encrypt from an address, through sslip.io, whose DNS gives back the address written in the
    /// name: 203.0.113.7 is 203-0-113-7.sslip.io. Let's Encrypt issues certificates for these names.
    pub fn sslip_name(address: &str) -> Option<String> {
        match address.trim().trim_matches(['[', ']']).parse::<std::net::IpAddr>().ok()? {
            std::net::IpAddr::V4(v4) => Some(format!("{}.sslip.io", v4.to_string().replace('.', "-"))),
            // sslip.io writes IPv6 with dashes for colons, and a leading or trailing "::" as "--" with a 0 beside it.
            std::net::IpAddr::V6(v6) => {
                let text = v6.to_string();
                let text = if text.starts_with("::") { format!("0{text}") } else { text };
                let text = if text.ends_with("::") { format!("{text}0") } else { text };
                Some(format!("{}.sslip.io", text.replace(':', "-")))
            }
        }
    }
}

/// Whether an address is one only a local network can reach (so the internet can't, without forwarding).
pub fn is_private(address: &str) -> bool {
    match address.trim().trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => {
            let [a, b, ..] = v4.octets();
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        Ok(std::net::IpAddr::V6(v6)) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => false,
    }
}

/// This computer's address on the way out to the internet, found by asking the system which it would use (a UDP
/// "connection", which sends nothing). On a cloud server behind its provider's address translation, this is the
/// private one, so the installer asks.
pub fn outward_address() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_file_reads_back_the_same() {
        let settings = Settings { address: "203.0.113.7".into(), domain: "relay.example.com".into(), contact: "a \"quoted\" one".into(), port: 443, ..Settings::default() };
        let text = settings.to_file_text();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back, settings);
        assert!(text.contains("# The TCP port"), "each line is explained");
        // An empty file is the defaults, and a missing line keeps its default.
        assert_eq!(toml::from_str::<Settings>("").unwrap(), Settings::default());
        assert_eq!(toml::from_str::<Settings>("port = 9000").unwrap().quic_port, DEFAULT_QUIC_PORT);
    }

    #[test]
    fn the_environment_wins_over_the_file() {
        let mut settings = Settings::default();
        let env = [("LIMONITER_RELAY_ADDRESS", "198.51.100.4"), ("LIMONITER_RELAY_PORT", "443"), ("LIMONITER_RELAY_FIRST_START_SUMMARY", "1"), ("LIMONITER_RELAY_QUIC_PORT", "nonsense")];
        settings.from_environment(|name| env.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string()));
        assert_eq!((settings.address.as_str(), settings.port, settings.first_start_summary), ("198.51.100.4", 443, true));
        assert_eq!(settings.quic_port, DEFAULT_QUIC_PORT, "nonsense is ignored");
    }

    #[test]
    fn an_address_gives_its_sslip_name() {
        assert_eq!(Settings::sslip_name("203.0.113.7").as_deref(), Some("203-0-113-7.sslip.io"));
        assert_eq!(Settings::sslip_name("2a01:4f8:c17:b8f::2").as_deref(), Some("2a01-4f8-c17-b8f--2.sslip.io"));
        assert_eq!(Settings::sslip_name("relay.example.com"), None);
        assert!(is_private("10.1.2.3") && is_private("192.168.1.9") && is_private("100.72.0.1") && is_private("fd00::1"));
        assert!(!is_private("203.0.113.7") && !is_private("relay.example.com"));
    }
}

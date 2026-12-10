//! What the relay says about itself once it's installed (and in a container, the first time it starts): where it
//! is, its certificate, a first pass, and how to make more. A pass is printed as a link and as a QR code made of
//! text characters, for a phone to read off the screen.

use crate::certs;
use crate::pass::PassLink;
use crate::qr_code::{self, Ecc};

/// A QR code in text: each character is two modules, one above the other, so it's roughly square on screen. On a
/// dark terminal (the usual), the code's light modules are drawn, so it reads dark on light as a scanner wants;
/// `light_background` turns that round.
pub fn qr_text(text: &str, light_background: bool) -> Result<String, String> {
    let qr = qr_code::encode(text.as_bytes(), Ecc::M, 1, None)?;
    let margin = 2isize;
    let size = qr.size() as isize;
    let filled = |x: isize, y: isize| {
        let dark = x >= 0 && y >= 0 && x < size && y < size && qr.dark(x as usize, y as usize);
        dark == light_background
    };
    let mut out = String::new();
    let mut y = -margin;
    while y < size + margin {
        out.push_str("  ");
        for x in -margin..size + margin {
            out.push(match (filled(x, y), filled(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push('\n');
        y += 2;
    }
    Ok(out)
}

/// A new pass, as it's shown to whoever made it.
pub fn pass_text(name: &str, link: &PassLink, light_background: bool) -> String {
    let code = qr_text(&link.to_string(), light_background).unwrap_or_default();
    format!(
        "A relay pass for {name}:\n\n  {link}\n\n{code}\n\
         Give it to {name} privately: anyone who has it can use this relay (though not read anything on it).\n\
         In Limoniter: Team › Join a relay…, then paste it, or scan the code with a phone and send it to yourself.\n"
    )
}

/// What the summary needs to know.
pub struct About<'a> {
    pub host: &'a str,
    pub port: u16,
    pub quic_port: u16,
    pub fingerprint: Option<&'a str>,
    pub domain: &'a str,
    /// How the commands are run here: "sudo limoniter-relay", or "docker exec CONTAINER limoniter-relay".
    pub command: &'a str,
    pub config: &'a str,
    pub data: &'a str,
    /// The names of the passes already made.
    pub passes: Vec<String>,
    /// Whether it's running now (on a system without systemd, the installer leaves it to be started).
    pub running: bool,
}

/// The summary: where the relay is, its certificate, the first pass if one was just made, and how to make more.
pub fn summary(about: &About<'_>, first: Option<(&str, &PassLink)>, light_background: bool) -> String {
    let host = if about.host.contains(':') { format!("[{}]", about.host) } else { about.host.to_string() };
    let state = if about.running { "is running" } else { "is installed, to run" };
    let mut out = format!("Limoniter team relay {} {state} on {host}:{}.\n\n", crate::VERSION, about.port);
    match about.fingerprint {
        Some(fp) => out.push_str(&format!("  Certificate:  SHA-256 {}\n                (self-signed: each pass carries this, and Limoniter checks it; no domain needed)\n", certs::fingerprint_for_people(fp))),
        None => out.push_str(&format!("  Certificate:  from Let's Encrypt, for {}\n", about.domain)),
    }
    if about.quic_port == 0 {
        out.push_str(&format!("  Ports:        TCP {} for Limoniter (iroh's address discovery is off)\n", about.port));
    } else {
        out.push_str(&format!("  Ports:        TCP {} for Limoniter, UDP {} for iroh's address discovery\n", about.port, about.quic_port));
    }
    out.push_str(&format!("  Settings:     {}\n  Its data:     {} (passes, kept only as hashes, and the mailbox)\n", about.config, about.data));
    out.push_str(&format!("  Manage it:    {} status | pass NAME | revoke NAME | logs | update | backup | uninstall\n\n", about.command));
    out.push_str("Give each person their own relay pass (Team › Join a relay… in Limoniter):\n\n");
    if let Some((name, link)) = first {
        out.push_str(&format!("  {name}   {link}\n\n"));
        out.push_str(&qr_text(&link.to_string(), light_background).unwrap_or_default());
        out.push('\n');
    } else if !about.passes.is_empty() {
        out.push_str(&format!("  Passes made already: {}. Each was shown when it was made; a new one replaces it.\n", about.passes.join(", ")));
    }
    out.push_str(&format!("  (more)   {} pass \"Pavel\"\n\n", about.command));
    out.push_str(
        "A pass lets someone use this relay; it can't read anything. The team itself, and its key, is made in Limoniter\n\
         (Team › New team), and its invites are sent from there.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_qr_code_in_text_is_square_and_has_its_finders() {
        let text = qr_text("limoniter-relay://203.0.113.7:7457/?pass=abc", false).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let width = lines[0].chars().count() - 2;
        // Two modules to a line, so half as many lines as columns (rounded up).
        assert_eq!(lines.len(), width.div_ceil(2));
        assert!(lines.iter().all(|l| l.chars().count() == width + 2));
        // The quiet margin is drawn light (filled, on a dark terminal), and the top-left finder's dark square isn't.
        assert!(lines[0].trim_start_matches("  ").chars().all(|c| c == '█'));
        assert_eq!(lines[1].chars().nth(4), Some(' '), "the finder's dark corner");
        let light = qr_text("x", true).unwrap();
        assert!(light.lines().next().unwrap().trim().is_empty(), "turned round for a light background");
    }

    #[test]
    fn the_summary_says_where_it_is_and_how_to_make_passes() {
        let fp = "4f1a".repeat(16);
        let about = About { host: "203.0.113.7", port: 7457, quic_port: 7842, fingerprint: Some(&fp), domain: "", command: "sudo limoniter-relay", config: "/etc/limoniter-relay/config.toml", data: "/var/lib/limoniter-relay", passes: vec![], running: true };
        let link = PassLink { host: "203.0.113.7".into(), port: 7457, pass: "k7Qx".into(), fp: Some(fp.clone()) };
        let text = summary(&about, Some(("Jolyon", &link)), false);
        assert!(text.starts_with(&format!("Limoniter team relay {} is running on 203.0.113.7:7457.", crate::VERSION)));
        assert!(text.contains("SHA-256 4F:1A:4F:1A"));
        assert!(text.contains(&format!("  Jolyon   {link}")));
        assert!(text.contains("sudo limoniter-relay pass \"Pavel\""));
        assert!(text.contains('█'), "with its QR code");
        let again = summary(&About { passes: vec!["Jolyon".into()], ..about }, None, false);
        assert!(again.contains("Passes made already: Jolyon") && !again.contains('█'));
    }
}

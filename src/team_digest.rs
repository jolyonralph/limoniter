//! "While you were away": a few lines on what the team did since the person last touched the window, shown when they
//! come back after an hour or more (`team_host.rs`). Made from what has arrived, by counting and quoting: no AI.

use crate::i18n::tf;
use crate::team::TeamState;
use std::collections::BTreeMap;
use std::time::SystemTime;

/// The longest quote from a message.
const QUOTE: usize = 70;

fn quote(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() > QUOTE { format!("{}\u{2026}", line.chars().take(QUOTE).collect::<String>()) } else { line.to_string() }
}

/// What the others did since `since`, a line each: messages by who sent them (with the latest quoted), files sent to
/// me, files flagged, changes that overlap mine, tasks waiting for me (`waiting`, as the window counts them), and
/// who's online now. Empty if nothing happened.
pub fn digest(state: &TeamState, since: SystemTime, waiting: usize) -> Vec<String> {
    let me = state.me.as_str();
    let name = |id: &str| state.member(id).map_or_else(|| id.to_string(), |m| m.name.clone());
    let mut lines = Vec::new();

    // Messages, the team's and those to me, by sender (an agent's apart from its person's).
    let mut by_sender: BTreeMap<(String, bool), (usize, usize, String)> = BTreeMap::new();
    for message in state.messages.iter().filter(|m| m.from != me && m.sent >= since && m.to.as_deref().is_none_or(|to| to == me)) {
        let entry = by_sender.entry((message.from.clone(), message.agent.is_some())).or_insert((0, 0, String::new()));
        entry.0 += 1;
        if message.to.is_some() {
            entry.1 += 1;
        }
        entry.2 = quote(&message.text);
    }
    for ((from, agent), (count, to_me, latest)) in by_sender {
        let who = if agent { tf!("{}'s agent", name(&from)) } else { name(&from) };
        let mut line = match (count, to_me) {
            (1, 1) => tf!("{who} sent you a message"),
            (1, _) => tf!("{who} wrote to the team"),
            (n, 0) => tf!("{who} wrote {n} messages to the team"),
            (n, m) => tf!("{who} sent {n} messages, {m} of them to you"),
        };
        if !latest.is_empty() {
            line.push_str(&format!(": \u{201C}{latest}\u{201D}"));
        }
        lines.push(line);
    }

    for parcel in state.parcels.iter().filter(|p| p.from != me && p.sent >= since && p.to.as_deref().is_none_or(|to| to == me)) {
        lines.push(tf!("{} sent {}", name(&parcel.from), parcel.name));
    }

    let mut flagged: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for flag in state.flags.iter().filter(|f| f.by != me && !f.automatic && f.since >= since) {
        flagged.entry(flag.by.clone()).or_default().push(if flag.note.is_empty() { flag.path.clone() } else { format!("{} ({})", flag.path, flag.note) });
    }
    for (by, files) in flagged {
        lines.push(tf!("{} flagged {}", name(&by), files.join(", ")));
    }

    let mut overlapping: Vec<String> = state.changed.iter().filter(|c| c.by == me).map(|c| c.path.clone()).filter(|path| !state.overlaps(path).is_empty()).collect();
    overlapping.dedup();
    for path in overlapping {
        let who: Vec<String> = state.overlaps(&path).into_iter().map(|(who, ..)| name(&who)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        lines.push(tf!("Your changes to {path} overlap {}'s", who.join(", ")));
    }

    if waiting > 0 {
        lines.push(tf!("{waiting} task(s) given to you are waiting."));
    }
    if !lines.is_empty() {
        let online: Vec<String> = state.presence.iter().filter(|(id, p)| id.as_str() != me && p.online).map(|(id, _)| name(id)).collect();
        if !online.is_empty() {
            lines.push(tf!("Online now: {}", online.join(", ")));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::{Action, Changed, Member, Presence, Team};
    use std::time::Duration;

    fn member(id: &str, name: &str) -> Member {
        Member { id: id.into(), name: name.into(), colour: 0x3366cc, utc_offset: 0 }
    }

    #[test]
    fn what_arrived_while_away_is_summed_up_by_who_and_what() {
        let mut team = Team::loopback("Limoniter", member("j", "Jolyon"), vec![member("p", "Pavel"), member("d", "Dana")]);
        team.pretend("p", Action::Message { to: None, text: "Old news".into(), links: Vec::new(), agent: None });
        let since = SystemTime::now() + Duration::from_millis(5);
        std::thread::sleep(Duration::from_millis(20));
        assert!(digest(&team.state, since, 0).is_empty(), "nothing new, nothing said");

        team.pretend("p", Action::Message { to: None, text: "The parser builds again".into(), links: Vec::new(), agent: None });
        team.pretend("p", Action::Message { to: Some("j".into()), text: "Can you look at line 12?\nIt's odd.".into(), links: Vec::new(), agent: None });
        team.pretend("p", Action::Message { to: Some("d".into()), text: "Not for Jolyon".into(), links: Vec::new(), agent: None });
        team.pretend("d", Action::Message { to: None, text: "x".repeat(100), links: Vec::new(), agent: Some("Claude".into()) });
        team.pretend("d", Action::Send { to: Some("j".into()), kind: crate::team::ParcelKind::File, name: "render.rs".into(), path: None, bytes: Vec::new() });
        team.pretend("p", Action::Flag { path: "src/app.rs".into(), note: "refactoring".into(), until: None });
        team.act(Action::Changed(vec![Changed { path: "src/app.rs".into(), by: String::new(), lines: vec![(10, 20)], base: "abc".into() }]));
        team.pretend("p", Action::Changed(vec![Changed { path: "src/app.rs".into(), by: String::new(), lines: vec![(15, 30)], base: "abc".into() }]));
        team.pretend("d", Action::Presence(Presence { online: false, ..Presence::default() }));

        let lines = digest(&team.state, since, 1);
        assert!(lines.contains(&"Pavel sent 2 messages, 1 of them to you: \u{201C}Can you look at line 12?\u{201D}".to_string()), "{lines:#?}");
        assert!(lines.iter().any(|l| l.starts_with("Dana's agent wrote to the team: \u{201C}xxx") && l.ends_with("x\u{2026}\u{201D}")), "{lines:#?}");
        assert!(lines.contains(&"Dana sent render.rs".to_string()));
        assert!(lines.contains(&"Pavel flagged src/app.rs (refactoring)".to_string()));
        assert!(lines.contains(&"Your changes to src/app.rs overlap Pavel's".to_string()));
        assert_eq!(lines[lines.len() - 2], "1 task(s) given to you are waiting.");
        assert_eq!(lines.last().map(String::as_str), Some("Online now: Pavel"));
        assert!(!lines.iter().any(|l| l.contains("Not for Jolyon") || l.contains("Old news")));
    }
}
